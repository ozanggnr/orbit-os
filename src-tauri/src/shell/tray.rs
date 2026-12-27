//! Tray icon: show or hide, window mode, safe mode, quit. It belongs to the Rust side alone,
//! so it works while the webview is broken or still loading.

use std::sync::Arc;

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};
use tauri_specta::Event;

use super::controller::{Shell, ShellStatus};
use super::platform;
use super::safe_mode::SafeModeReason;
use super::window_state::{Input, ShellState};
use super::WindowModeChoice;
use crate::core::Core;
use crate::ipc::commands::apply_setting;
use crate::ipc::events::SettingsChanged;
use crate::store::settings::{SettingChange, Settings};

const ICON_ID: &str = "main";
const VISIBILITY: &str = "visibility";
const SAFE_MODE: &str = "safe-mode";
const QUIT: &str = "quit";

const WINDOW_MODES: [(&str, &str, WindowModeChoice); 4] = [
    ("window-auto", "Automatic", WindowModeChoice::Auto),
    (
        "window-bottom",
        "On the desktop",
        WindowModeChoice::DesktopBottom,
    ),
    (
        "window-workerw",
        "Behind the icons (experimental)",
        WindowModeChoice::DesktopWorkerw,
    ),
    (
        "window-floating",
        "Normal window",
        WindowModeChoice::Floating,
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Command {
    ToggleVisibility,
    Change(SettingChange),
    ToggleSafeMode,
    Quit,
}

fn command(id: &str) -> Option<Command> {
    let window_mode = WINDOW_MODES
        .iter()
        .find(|(item, ..)| *item == id)
        .map(|(.., choice)| Command::Change(SettingChange::WindowMode(*choice)));
    window_mode.or(match id {
        VISIBILITY => Some(Command::ToggleVisibility),
        SAFE_MODE => Some(Command::ToggleSafeMode),
        QUIT => Some(Command::Quit),
        _ => None,
    })
}

/// The items whose text or check mark changes.
struct Items {
    visibility: MenuItem<Wry>,
    safe_mode: CheckMenuItem<Wry>,
    window_modes: Vec<(CheckMenuItem<Wry>, WindowModeChoice)>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let check =
        |id: &str, text: &str| CheckMenuItem::with_id(app, id, text, true, false, None::<&str>);
    let items = Items {
        visibility: item(VISIBILITY, "Show Orbit OS")?,
        safe_mode: check(SAFE_MODE, "Safe mode")?,
        window_modes: WINDOW_MODES
            .iter()
            .map(|(id, text, choice)| Ok((check(id, text)?, *choice)))
            .collect::<tauri::Result<_>>()?,
    };
    let window = Submenu::new(app, "Window", true)?;
    for (item, _) in &items.window_modes {
        window.append(item)?;
    }
    let menu = Menu::with_items(
        app,
        &[
            &items.visibility,
            &PredefinedMenuItem::separator(app)?,
            &window,
            &items.safe_mode,
            &PredefinedMenuItem::separator(app)?,
            &item(QUIT, "Quit Orbit OS")?,
        ],
    )?;
    let mut builder = TrayIconBuilder::with_id(ICON_ID)
        .tooltip("Orbit OS")
        .menu(&menu)
        .on_menu_event(|app, event| {
            if let Some(command) = command(event.id().as_ref()) {
                run(app, command);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    app.manage(items);
    Ok(())
}

fn run(app: &AppHandle, command: Command) {
    let shell = app.state::<Arc<Shell>>();
    tracing::info!(?command, "tray");
    match command {
        Command::ToggleVisibility if shell.state() == ShellState::Hidden => {
            shell.input(Input::Show);
        }
        Command::ToggleVisibility => shell.input(Input::Hide),
        Command::ToggleSafeMode if shell.is_safe_mode() => shell.leave_safe_mode(),
        Command::ToggleSafeMode => shell.enter_safe_mode(SafeModeReason::Tray),
        Command::Change(change) => {
            // Saving can wait for the database, and this thread also serves the hotkeys and Quit.
            let app = app.clone();
            tauri::async_runtime::spawn_blocking(move || change_setting(&app, &change));
        }
        Command::Quit => platform::quit(app),
    }
    // Windows toggles a check mark by itself on every click.
    show_status(app, &shell.status());
}

fn change_setting(app: &AppHandle, change: &SettingChange) {
    let shell = app.state::<Arc<Shell>>();
    let Some(core) = app.try_state::<Arc<Core>>() else {
        return;
    };
    let snapshot = apply_setting(&core, &shell, change).or_else(|error| {
        tracing::error!(%error, "the setting could not be saved");
        core.settings()
    });
    let Ok(snapshot) = snapshot else {
        return;
    };
    show_settings(app, &snapshot.values);
    if let Err(error) = SettingsChanged(snapshot).emit(app) {
        tracing::warn!(%error, "the settings could not be sent");
    }
}

pub fn show_status(app: &AppHandle, status: &ShellStatus) {
    let Some(items) = app.try_state::<Items>() else {
        return;
    };
    let text = if status.state == ShellState::Hidden {
        "Show Orbit OS"
    } else {
        "Hide Orbit OS"
    };
    let results = [
        items.visibility.set_text(text),
        items.safe_mode.set_checked(status.safe_mode.is_some()),
    ];
    log_failures(results);
}

pub fn show_settings(app: &AppHandle, settings: &Settings) {
    let Some(items) = app.try_state::<Items>() else {
        return;
    };
    let window_modes = items
        .window_modes
        .iter()
        .map(|(item, choice)| item.set_checked(*choice == settings.window_mode));
    log_failures(window_modes);
}

fn log_failures(results: impl IntoIterator<Item = tauri::Result<()>>) {
    for error in results.into_iter().filter_map(Result::err) {
        tracing::warn!(%error, "a tray item could not be changed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_item_has_its_command() {
        assert_eq!(command(QUIT), Some(Command::Quit));
        assert_eq!(command(SAFE_MODE), Some(Command::ToggleSafeMode));
        assert_eq!(command(VISIBILITY), Some(Command::ToggleVisibility));
        for (id, _, choice) in WINDOW_MODES {
            let expected = Command::Change(SettingChange::WindowMode(choice));
            assert_eq!(command(id), Some(expected));
        }
        assert_eq!(command("other"), None);
    }
}

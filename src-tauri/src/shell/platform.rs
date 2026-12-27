//! Connects the shell controller to Tauri and to the desktop of this operating system.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;
use std::thread::{self, Thread};
use std::time::Duration;

use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_specta::Event;

use super::autostart::AutostartEntry;
use super::controller::{Placement, Platform, Shell, ShellStatus};
use super::desktop::{self, Desktop};
use super::dock::DockRuntime;
use super::exit::{self, ExitSteps};
use super::hotkeys::{HotkeyAction, Registrar};
use super::island::IslandRuntime;
use super::monitors::{rehome, Area};
use super::taskbar_service::TaskbarService;
use super::tray;
use super::visibility::{Visibility, WindowFacts};
use super::window_state::ShellState;
use super::DesktopError;
use crate::core::Core;
use crate::feeds::service::FeedsService;
use crate::google::GoogleService;
use crate::ipc::commands::refresh_in_background;
use crate::ipc::events::ShellStateChanged;

pub const MAIN_WINDOW: &str = "main";

/// Foreground changes arrive as events. This is for what has none: fullscreen apps and covering
/// windows. The thread sleeps while the shell is hidden.
const OBSERVE_INTERVAL: Duration = Duration::from_secs(1);
/// How often due providers are looked for. Their own intervals are longer.
const POLL_TICK: Duration = Duration::from_secs(5);
/// A webview that hangs must not keep the app from ending.
const QUIT_TIMEOUT: Duration = Duration::from_secs(3);

pub struct TauriPlatform(pub AppHandle);

struct Observer(Thread);

impl TauriPlatform {
    fn window(&self) -> Option<WebviewWindow> {
        self.0.get_webview_window(MAIN_WINDOW)
    }

    /// `None` where the desktop is not supported. The window is then a normal window.
    fn on_desktop(
        &self,
        placement: Placement,
        action: impl FnOnce(&Desktop, Placement) -> Result<(), DesktopError>,
    ) {
        let result = match self.0.try_state::<Desktop>() {
            Some(desktop) => action(&desktop, placement),
            None => Err(DesktopError::Unsupported),
        };
        if let Err(error) = result {
            tracing::warn!(%error, ?placement, "the window could not be placed");
            self.place_without_desktop(placement.state);
        }
    }

    fn place_without_desktop(&self, state: ShellState) {
        let Some(window) = self.window() else {
            return;
        };
        let result = match state {
            ShellState::Hidden => window.hide(),
            ShellState::Resting => window.show(),
            ShellState::Overlay => window.show().and_then(|()| window.set_focus()),
        };
        if let Err(error) = result {
            tracing::error!(%error, "the window could not be shown or hidden");
        }
    }
}

impl Registrar for TauriPlatform {
    fn register(&self, hotkey: &str, action: HotkeyAction) -> Result<(), String> {
        self.0
            .global_shortcut()
            .on_shortcut(hotkey, move |app, _, event| {
                if event.state == ShortcutState::Pressed {
                    app.state::<Arc<Shell>>().hotkey_pressed(action);
                }
            })
            .map_err(|error| error.to_string())
    }

    fn unregister(&self, hotkey: &str) -> Result<(), String> {
        self.0
            .global_shortcut()
            .unregister(hotkey)
            .map_err(|error| error.to_string())
    }
}

/// The per-user Run entry (`shell::run_key`). Windows only; elsewhere the entry is never available.
#[cfg(windows)]
fn run_key_entry() -> Result<super::run_key::RunKeyEntry<super::run_key::WindowsRunRegistry>, String>
{
    use super::run_key::{RunKeyEntry, WindowsRunRegistry, RUN_SUBKEY};
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    Ok(RunKeyEntry::new(
        WindowsRunRegistry::new(RUN_SUBKEY),
        super::autostart::ENTRY_NAME,
        exe,
    ))
}

#[cfg(windows)]
impl AutostartEntry for TauriPlatform {
    fn enable(&self) -> Result<(), String> {
        run_key_entry()?.enable()
    }

    fn disable(&self) -> Result<(), String> {
        run_key_entry()?.disable()
    }

    fn is_enabled(&self) -> Result<bool, String> {
        run_key_entry()?.is_enabled()
    }
}

/// Linux: the XDG autostart file (`shell::xdg_autostart`), under the same consent rules as the Run entry.
#[cfg(not(windows))]
impl AutostartEntry for TauriPlatform {
    fn enable(&self) -> Result<(), String> {
        super::xdg_autostart::from_environment()?.enable()
    }

    fn disable(&self) -> Result<(), String> {
        super::xdg_autostart::from_environment()?.disable()
    }

    fn is_enabled(&self) -> Result<bool, String> {
        super::xdg_autostart::from_environment()?.is_enabled()
    }
}

impl Platform for TauriPlatform {
    fn request_sync(&self) {
        let app = self.0.clone();
        let result = self.0.run_on_main_thread(move || {
            app.state::<Arc<Shell>>().sync();
        });
        if let Err(error) = result {
            tracing::warn!(%error, "the app is closing");
        }
    }

    fn place(&self, placement: Placement) {
        self.on_desktop(placement, Desktop::place);
    }

    fn restore(&self, placement: Placement) {
        self.on_desktop(placement, Desktop::restore);
    }

    fn facts(&self, state: ShellState) -> WindowFacts {
        self.0
            .try_state::<Desktop>()
            .map(|desktop| desktop.facts(state))
            .unwrap_or_default()
    }

    fn set_webview_active(&self, is_active: bool) {
        if let Some(window) = self.window() {
            desktop::set_webview_active(&window, is_active);
        }
    }

    fn set_webview_memory_low(&self, is_low: bool) {
        let app = self.0.clone();
        let _ = self.0.run_on_main_thread(move || {
            if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
                desktop::set_webview_memory_low(&window, is_low);
            }
        });
    }

    fn pointer_over_window(&self) -> bool {
        self.0
            .try_state::<Desktop>()
            .is_some_and(|desktop| desktop.is_pointer_over())
    }

    fn set_providers_suspended(&self, is_suspended: bool) {
        let Some(core) = self.0.try_state::<Arc<Core>>() else {
            return;
        };
        let has_changed = core.set_providers_suspended(is_suspended);
        let core = Arc::clone(&core);
        tauri::async_runtime::spawn_blocking(move || {
            refresh_in_background(&core, core.announce_suspension(has_changed));
        });
    }

    fn toggle_island(&self) {
        if let Some(island) = self.0.try_state::<Arc<IslandRuntime>>() {
            island.toggle_from_hotkey();
        }
    }

    fn set_taskbar_hidden(&self, hidden: bool) {
        if let Some(service) = self.0.try_state::<Arc<TaskbarService>>() {
            service.set_hidden(hidden);
        }
    }

    fn quit(&self) {
        quit(&self.0);
    }

    fn reconcile_monitors(&self) {
        // Explorer may have restarted: its new taskbar can have forgotten the auto-hide setting.
        if let Some(service) = self.0.try_state::<Arc<TaskbarService>>() {
            service.reapply();
        }
        rehome_main_window(&self.0);
        if let Some(island) = self.0.try_state::<Arc<IslandRuntime>>() {
            island.reposition();
        }
        if let Some(dock) = self.0.try_state::<Arc<DockRuntime>>() {
            dock.reposition();
        }
    }

    fn refresh_after_wake(&self) {
        if let Some(reminders) = self.0.try_state::<Arc<crate::reminders::ReminderService>>() {
            reminders.rearm(crate::reminders::Cause::Catchup);
        }
        if let Some(feeds) = self.0.try_state::<Arc<FeedsService>>() {
            let feeds = Arc::clone(&feeds);
            tauri::async_runtime::spawn(async move {
                // Returns at once when no feed is added.
                feeds.refresh_after_wake().await;
            });
        }
        let Some(google) = self.0.try_state::<Arc<GoogleService>>() else {
            return;
        };
        let google = Arc::clone(&google);
        tauri::async_runtime::spawn(async move {
            // Stale only: a fresh account is left alone, and the back-off of a failing one is kept.
            let _ = google.refresh_after_wake().await;
        });
    }

    fn activate_dock_slot(&self, slot: u8) {
        if let Some(dock) = self.0.try_state::<Arc<DockRuntime>>() {
            dock.activate_slot(slot);
        }
    }

    fn publish(&self, status: &ShellStatus) {
        if status.safe_mode.is_some() {
            if let Some(island) = self.0.try_state::<Arc<IslandRuntime>>() {
                island.disable_for_safe_mode();
            }
            if let Some(dock) = self.0.try_state::<Arc<DockRuntime>>() {
                dock.disable_for_safe_mode();
            }
        }
        tray::show_status(&self.0, status);
        if let Some(observer) = self.0.try_state::<Observer>() {
            observer.0.unpark();
        }
        // Lost while nobody listens; the frontend calls `shell_status` after it subscribed.
        if let Err(error) = ShellStateChanged(status.clone()).emit(&self.0) {
            tracing::warn!(%error, "the shell state could not be sent");
        }
    }
}

/// Moves the main window to the primary monitor if the monitor it was on is gone.
fn rehome_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let area_of = |monitor: &tauri::Monitor| Area {
        x: monitor.position().x,
        y: monitor.position().y,
        width: i32::try_from(monitor.size().width).unwrap_or(i32::MAX),
        height: i32::try_from(monitor.size().height).unwrap_or(i32::MAX),
    };
    let (Ok(position), Ok(size), Ok(monitors), Ok(Some(primary))) = (
        window.outer_position(),
        window.outer_size(),
        window.available_monitors(),
        window.primary_monitor(),
    ) else {
        return;
    };
    let current = Area {
        x: position.x,
        y: position.y,
        width: i32::try_from(size.width).unwrap_or(i32::MAX),
        height: i32::try_from(size.height).unwrap_or(i32::MAX),
    };
    let monitors: Vec<Area> = monitors.iter().map(area_of).collect();
    let Some(target) = rehome(current, &monitors, area_of(&primary)) else {
        return;
    };
    tracing::info!(
        "the main window was on a monitor that is gone; it moved to the primary monitor"
    );
    let _ = window.set_position(tauri::PhysicalPosition::new(target.x, target.y));
    let _ = window.set_size(tauri::PhysicalSize::new(
        u32::try_from(target.width).unwrap_or(0),
        u32::try_from(target.height).unwrap_or(0),
    ));
}

/// Connects the new main window with the desktop and starts watching both.
pub fn attach(app: &AppHandle, window: &WebviewWindow) {
    let desktop = match Desktop::attach(window) {
        Ok(desktop) => desktop,
        Err(error) => {
            tracing::warn!(%error, "no desktop integration; the window stays a normal window");
            return;
        }
    };
    let shell = Arc::clone(&app.state::<Arc<Shell>>());
    let listener = {
        let shell = Arc::clone(&shell);
        Box::new(move |event| shell.desktop_event(event))
    };
    if let Err(error) = desktop.watch(listener) {
        tracing::error!(%error, "desktop events are not available");
    }
    app.manage(desktop);
    let observer = thread::Builder::new()
        .name("desktop-observer".to_owned())
        .spawn(move || loop {
            if shell.state() == ShellState::Hidden {
                thread::park();
            } else {
                thread::park_timeout(OBSERVE_INTERVAL);
            }
            // This thread also notices fullscreen apps and Win+D, so it has to survive a panic.
            let _ = catch_unwind(AssertUnwindSafe(|| shell.observe()));
        });
    match observer {
        Ok(handle) => {
            app.manage(Observer(handle.thread().clone()));
        }
        Err(error) => tracing::error!(%error, "the desktop is not observed"),
    }
}

/// Refreshes providers on their intervals, only while the shell can be seen. Safe mode has no
/// due providers. The first refresh comes from the first `sync` of the shell.
pub fn start_polling(app: &AppHandle) {
    let app = app.clone();
    let thread = thread::Builder::new()
        .name("provider-poll".to_owned())
        .spawn(move || loop {
            thread::sleep(POLL_TICK);
            let status = app.state::<Arc<Shell>>().status();
            let Some(core) = app.try_state::<Arc<Core>>() else {
                continue;
            };
            if status.visibility == Visibility::Visible {
                refresh_in_background(&core, core.due_providers());
            }
            if status.safe_mode.is_none() {
                let island_visible = app
                    .try_state::<Arc<IslandRuntime>>()
                    .is_some_and(|i| i.is_visible());
                if status.visibility == Visibility::Visible || island_visible {
                    if let Some(feeds) = app.try_state::<Arc<FeedsService>>() {
                        if feeds.is_refresh_due() {
                            let feeds = Arc::clone(&feeds);
                            tauri::async_runtime::spawn(async move {
                                feeds.refresh_due().await;
                            });
                        }
                    }
                    if let Some(google) = app.try_state::<Arc<GoogleService>>() {
                        if google.is_refresh_due() {
                            let google = Arc::clone(&google);
                            tauri::async_runtime::spawn(async move {
                                let _ = google.refresh_now(false).await;
                            });
                        }
                    }
                }
            }
        });
    if let Err(error) = thread {
        tracing::error!(%error, "providers are not refreshed on their intervals");
    }
}

/// Ends the app. Does not need the webview, and does not wait for it longer than `QUIT_TIMEOUT`. Every way
/// out (the tray, closing a normal window, `--quit`, the exit hotkey, the Exit button) comes here, so the
/// taskbar is always put back first (ADR-0039).
pub fn quit(app: &AppHandle) {
    tracing::info!("quit");
    exit::run_exit(&TauriExit(app.clone()));
}

/// The real shutdown steps. Each one copes with a missing part: safe mode or the watchdog may have switched
/// the island or the dock off, and a test app has none of them.
struct TauriExit(AppHandle);

impl ExitSteps for TauriExit {
    fn restore_taskbar(&self) {
        if let Some(service) = self.0.try_state::<Arc<TaskbarService>>() {
            service.restore_now();
        }
    }

    fn unregister_hotkeys(&self) {
        if let Err(error) = self.0.global_shortcut().unregister_all() {
            tracing::warn!(%error, "the hotkeys were not released");
        }
    }

    fn close_windows(&self) {
        if let Some(island) = self.0.try_state::<Arc<IslandRuntime>>() {
            island.close_all();
        }
        if let Some(dock) = self.0.try_state::<Arc<DockRuntime>>() {
            dock.close_all();
        }
    }

    fn checkpoint_database(&self) {
        if let Some(core) = self.0.try_state::<Arc<Core>>() {
            core.checkpoint_database();
        }
    }

    fn stop_services(&self) {
        if let Some(google) = self.0.try_state::<Arc<GoogleService>>() {
            google.shutdown();
        }
        // Lyrics live in memory only; switching the service off empties them before the process ends.
        if let Some(lyrics) = self.0.try_state::<Arc<crate::lyrics::LyricsService>>() {
            lyrics.set_enabled(false);
        }
    }

    fn arm_watchdog(&self) {
        let watchdog = thread::Builder::new().spawn(|| {
            thread::sleep(QUIT_TIMEOUT);
            tracing::error!("the app did not end in time");
            desktop::terminate();
        });
        if let Err(error) = watchdog {
            tracing::error!(%error, "nothing watches the end of the app");
        }
    }

    fn finish(&self) {
        self.0.exit(0);
    }
}

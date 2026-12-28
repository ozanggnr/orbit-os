//! Connects the watchdog policy (`watchdog.rs`) to the real windows: listens for WebView2 process
//! failures and carries out the answer. The decisions are tested in `watchdog.rs`; this file only
//! acts on them.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_specta::Event;

use super::dock::DockRuntime;
use super::island::IslandRuntime;
use super::safe_mode::SafeModeReason;
use super::watchdog::{Action, Failure, Watchdog, WatchedWindow};
use super::Shell;
use crate::ipc::events::AuxWindowDisabled;

/// The one watchdog of the app, kept in Tauri's state.
#[derive(Default)]
pub struct WatchdogRuntime {
    watchdog: Mutex<Watchdog>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

fn label(window: WatchedWindow) -> &'static str {
    match window {
        WatchedWindow::Main => "main",
        WatchedWindow::Island => "island",
        WatchedWindow::Dock => "dock",
    }
}

/// Whether the browser's own right-click menu may show in a window. It copies the whole canvas as an image,
/// so it is off in every window of a release build; a debug build keeps it so the developer tools stay
/// reachable. Orbit draws its own menu (UI-9a).
pub fn default_context_menu_allowed(_which: WatchedWindow, is_debug_build: bool) -> bool {
    is_debug_build
}

/// Starts watching `window` and applies the webview policy. A failure of its webview runs [`handle`].
#[cfg(windows)]
pub fn attach(app: &AppHandle, window: &WebviewWindow, which: WatchedWindow) {
    let app = app.clone();
    let result = window.with_webview(move |webview| {
        let allowed = default_context_menu_allowed(which, cfg!(debug_assertions));
        if let Err(error) = super::win32::set_default_context_menus(&webview.controller(), allowed) {
            tracing::warn!(%error, window = label(which), "the right-click menu setting was not applied");
        }
        let watched = app.clone();
        let started = super::win32::watch_process_failures(&webview.controller(), move |failure| {
            handle(&watched, which, failure);
        });
        if let Err(error) = started {
            tracing::warn!(%error, window = label(which), "process failures are not watched");
        }
    });
    if let Err(error) = result {
        tracing::warn!(%error, window = label(which), "the webview is gone");
    }
}

#[cfg(not(windows))]
pub fn attach(_app: &AppHandle, _window: &WebviewWindow, _which: WatchedWindow) {}

/// Decides and acts. Called on the thread that owns the webview.
pub fn handle(app: &AppHandle, which: WatchedWindow, failure: Failure) {
    let Some(runtime) = app.try_state::<Arc<WatchdogRuntime>>() else {
        return;
    };
    let now = now_ms();
    let verdict = runtime
        .watchdog
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .on_failure(which, failure, now);
    // Only the window name and the decision: no page content, no titles.
    tracing::warn!(window = label(which), ?failure, action = ?verdict.action, "a webview process failed");
    if which == WatchedWindow::Main {
        if let Some(updates) = app.try_state::<Arc<crate::update::runtime::UpdateRuntime>>() {
            updates.record(&crate::update::health::HealthEvent::MainWindowFailure);
        }
    }
    if verdict.counts_toward_crash_loop {
        if let Some(shell) = app.try_state::<Arc<Shell>>() {
            shell.main_window_failed(now);
        }
    }
    match verdict.action {
        Action::Reload => reload(app, which),
        Action::Recreate { after_ms } => recreate_later(app, which, after_ms),
        Action::Disable { notify } => disable(app, which, notify),
        Action::SafeMode => {
            if let Some(shell) = app.try_state::<Arc<Shell>>() {
                shell.enter_safe_mode(SafeModeReason::CrashLoop);
            }
        }
        Action::Ignore => {}
    }
}

fn reload(app: &AppHandle, which: WatchedWindow) {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window(label(which)) {
        let result = window.with_webview(|webview| {
            if let Err(error) = super::win32::reload_webview(&webview.controller()) {
                tracing::warn!(%error, "the page could not be reloaded");
            }
        });
        if let Err(error) = result {
            tracing::warn!(%error, "the webview is gone");
        }
    }
    #[cfg(not(windows))]
    let _ = (app, which);
}

/// How long a destroyed window may take to leave Tauri's list before the rebuild gives up.
const DESTROY_WAIT: Duration = Duration::from_secs(3);
const DESTROY_POLL: Duration = Duration::from_millis(25);

fn recreate_later(app: &AppHandle, which: WatchedWindow, after_ms: u64) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("window-recreate".to_owned())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(after_ms));
            recreate(&app, which);
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "a window could not be recreated");
    }
}

/// Runs on its own thread: it waits for the old window to be gone, which only the main thread can bring about.
fn recreate(app: &AppHandle, which: WatchedWindow) {
    if which == WatchedWindow::Main {
        // The browser process of the main webview is gone, and so is everything the page held.
        // Everything that matters is stored, so a restart is the safe way back.
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || handle.restart());
        return;
    }
    let for_destroy = app.clone();
    let destroyed = app.run_on_main_thread(move || {
        if let Some(window) = for_destroy.get_webview_window(label(which)) {
            let _ = window.destroy();
        }
    });
    if let Err(error) = destroyed {
        tracing::warn!(%error, "a window could not be destroyed");
        return;
    }
    // `destroy` returns before the window leaves the list, and a rebuild that still finds the old window
    // would only move it (found by the real check in M10c-1b).
    let deadline = std::time::Instant::now() + DESTROY_WAIT;
    while app.get_webview_window(label(which)).is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(DESTROY_POLL);
    }
    let for_build = app.clone();
    let built = app.run_on_main_thread(move || match which {
        WatchedWindow::Island => {
            if let Some(island) = for_build.try_state::<Arc<IslandRuntime>>() {
                island.rebuild();
            }
        }
        WatchedWindow::Dock => {
            if let Some(dock) = for_build.try_state::<Arc<DockRuntime>>() {
                dock.rebuild();
            }
        }
        WatchedWindow::Main => {}
    });
    if let Err(error) = built {
        tracing::warn!(%error, "a window could not be rebuilt");
    }
}

fn disable(app: &AppHandle, which: WatchedWindow, notify: bool) {
    match which {
        WatchedWindow::Island => {
            if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
                island.disable_for_safe_mode();
            }
        }
        WatchedWindow::Dock => {
            if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
                dock.disable_for_safe_mode();
            }
        }
        WatchedWindow::Main => return,
    }
    tracing::warn!(
        window = label(which),
        "this window is off for the rest of the session"
    );
    if notify {
        let _ = AuxWindowDisabled {
            window: label(which).to_owned(),
        }
        .emit(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_menu_is_off_in_every_window_of_a_release_build() {
        for which in [
            WatchedWindow::Main,
            WatchedWindow::Island,
            WatchedWindow::Dock,
        ] {
            assert!(!default_context_menu_allowed(which, false));
        }
    }

    #[test]
    fn a_debug_build_keeps_the_menu_so_the_developer_tools_work() {
        for which in [
            WatchedWindow::Main,
            WatchedWindow::Island,
            WatchedWindow::Dock,
        ] {
            assert!(default_context_menu_allowed(which, true));
        }
    }
}

//! Desktop integration (the project plan §1.5): window modes and states, hotkeys, tray, autostart, safe mode.
//!
//! `controller` decides and knows no window system. `desktop_win` and `desktop_linux` carry out the
//! decisions, and only `win32` contains unsafe code.

pub mod autostart;
pub mod controller;
pub mod desktop_mode;
pub mod dock;
pub mod exit;
pub mod flags;
pub mod hotkeys;
pub mod island;
#[cfg(target_os = "linux")]
pub(crate) mod logind;
pub mod monitors;
pub mod platform;
pub mod proc_stat;
pub mod resting_trim;
pub mod run_key;
pub mod safe_mode;
pub mod session;
pub mod taskbar;
pub mod taskbar_service;
#[cfg(windows)]
pub mod taskbar_win;
pub mod tray;
pub mod visibility;
pub mod watchdog;
pub mod watchdog_runtime;
pub mod window_state;
#[cfg(target_os = "linux")]
pub mod x11;
pub mod xdg_autostart;

#[cfg(not(windows))]
#[path = "desktop_linux.rs"]
pub mod desktop;
#[cfg(windows)]
#[path = "desktop_win.rs"]
pub mod desktop;
#[cfg(windows)]
pub mod win32;

use serde::{Deserialize, Serialize};
use specta::Type;

pub use controller::{Shell, ShellStatus};

/// How the shell window sits on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum WindowMode {
    /// Below every other window, above the desktop icons.
    DesktopBottom,
    /// Experimental: inside the desktop window, behind the icons (docs/adr/0001).
    DesktopWorkerw,
    /// A normal window. Used by dev builds and by safe mode.
    Floating,
}

impl WindowMode {
    /// The same spelling as in the settings and on the command line.
    pub fn from_name(name: &str) -> Option<Self> {
        serde_json::from_value(name.into()).ok()
    }
}

/// The `windowMode` setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum WindowModeChoice {
    Auto,
    DesktopBottom,
    DesktopWorkerw,
    Floating,
}

/// The owner's answer to "Use Orbit as your desktop?" (ADR-0039).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum DesktopChoice {
    /// Not answered yet (a new install before the first-run screen is done).
    Unset,
    /// Orbit covers the primary monitor and sits at the bottom of the window stack.
    Desktop,
    /// A normal window with a title bar.
    Window,
}

/// What `Auto` means in a release build. Decided by the M6 spike (docs/adr/0001).
#[cfg(windows)]
pub const RELEASE_WINDOW_MODE: WindowMode = WindowMode::DesktopBottom;
/// Linux (ADR-0034): a normal window. `desktop-bottom` stays available as an experimental setting.
#[cfg(not(windows))]
pub const RELEASE_WINDOW_MODE: WindowMode = WindowMode::Floating;

/// The mode to use. `auto_is_desktop` is the answer of `desktop_mode::auto_is_desktop`. Safe mode always floats. A dev build floats unless the flag says otherwise, so
/// a stored setting can never put a half-finished build on the desktop.
pub fn resolve_window_mode(
    is_safe_mode: bool,
    flag: Option<WindowMode>,
    is_dev_build: bool,
    choice: WindowModeChoice,
    auto_is_desktop: bool,
) -> WindowMode {
    if is_safe_mode {
        return WindowMode::Floating;
    }
    if let Some(mode) = flag {
        return mode;
    }
    if is_dev_build {
        return WindowMode::Floating;
    }
    match choice {
        WindowModeChoice::Auto if auto_is_desktop => RELEASE_WINDOW_MODE,
        WindowModeChoice::Auto => WindowMode::Floating,
        WindowModeChoice::DesktopBottom => WindowMode::DesktopBottom,
        WindowModeChoice::DesktopWorkerw => WindowMode::DesktopWorkerw,
        WindowModeChoice::Floating => WindowMode::Floating,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    /// This platform has no implementation yet.
    #[error("not supported on this platform")]
    Unsupported,
    #[error("{0}")]
    System(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_names_match_the_command_line_spelling() {
        let names = ["desktop-bottom", "desktop-workerw", "floating"].map(WindowMode::from_name);
        assert_eq!(
            names,
            [
                Some(WindowMode::DesktopBottom),
                Some(WindowMode::DesktopWorkerw),
                Some(WindowMode::Floating)
            ]
        );
        assert_eq!(WindowMode::from_name("auto"), None);
    }

    #[test]
    fn safe_mode_wins_then_the_flag_then_the_build_then_the_setting() {
        let workerw = Some(WindowMode::DesktopWorkerw);
        let bottom = WindowModeChoice::DesktopBottom;
        assert_eq!(
            resolve_window_mode(true, workerw, false, bottom, true),
            WindowMode::Floating
        );
        assert_eq!(
            resolve_window_mode(false, workerw, true, bottom, true),
            WindowMode::DesktopWorkerw
        );
        assert_eq!(
            resolve_window_mode(false, None, true, bottom, true),
            WindowMode::Floating
        );
        assert_eq!(
            resolve_window_mode(false, None, false, bottom, true),
            WindowMode::DesktopBottom
        );
        assert_eq!(
            resolve_window_mode(false, None, false, WindowModeChoice::Auto, true),
            RELEASE_WINDOW_MODE
        );
        assert_eq!(
            resolve_window_mode(false, None, false, WindowModeChoice::Auto, false),
            WindowMode::Floating
        );
    }
}

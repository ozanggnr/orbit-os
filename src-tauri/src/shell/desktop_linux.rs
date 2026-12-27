//! Carries out placements on Linux (ADR-0034). The main window is a normal window by default (`floating`);
//! `desktop-bottom` is experimental and only keeps the window below the others. Only Tauri's window API is used,
//! so this file is safe code and works under X11 and under XWayland.

use std::sync::{Arc, Mutex, PoisonError};

use tauri::{LogicalSize, WebviewWindow, WindowEvent};

use super::controller::{DesktopEvent, Placement};
use super::logind;
use super::monitors::FLOATING_SIZE;
use super::visibility::WindowFacts;
use super::window_state::ShellState;
use super::x11::{RootEvent, RootWatcher};
use super::{DesktopError, WindowMode};

pub struct Desktop {
    window: WebviewWindow,
    /// The mode of the last placement that was shown, so the first show in a mode can size the window.
    mode: Mutex<Option<WindowMode>>,
    /// Tells of RandR and work-area changes while the shell lives.
    display_watcher: Mutex<Option<RootWatcher>>,
}

fn system(error: tauri::Error) -> DesktopError {
    DesktopError::System(error.to_string())
}

impl Desktop {
    pub fn attach(window: &WebviewWindow) -> Result<Self, DesktopError> {
        Ok(Self {
            window: window.clone(),
            mode: Mutex::new(None),
            display_watcher: Mutex::new(None),
        })
    }

    /// A scale change is a display change; a focus change may change what the window shows.
    pub fn watch(
        &self,
        listener: Box<dyn Fn(DesktopEvent) + Send + Sync>,
    ) -> Result<(), DesktopError> {
        let listener: Arc<dyn Fn(DesktopEvent) + Send + Sync> = Arc::from(listener);
        let on_window = Arc::clone(&listener);
        self.window.on_window_event(move |event| match event {
            WindowEvent::ScaleFactorChanged { .. } => on_window(DesktopEvent::DesktopChanged),
            WindowEvent::Focused(_) => on_window(DesktopEvent::ForegroundChanged),
            _ => {}
        });
        // A resized screen, a monitor plugged in or a panel that moved the work area: place everything again.
        let on_display = Arc::clone(&listener);
        let watcher = RootWatcher::start(move |event| {
            if event == RootEvent::Display {
                on_display(DesktopEvent::DesktopChanged);
            }
        });
        *self
            .display_watcher
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = watcher;
        // Lock, unlock and sleep from logind slow the island and dock polls; no bus means no slowing.
        if !logind::spawn(move |event| listener(event)) {
            tracing::info!("no logind on the system bus; session lock and sleep are not tracked");
        }
        Ok(())
    }

    pub fn place(&self, placement: Placement) -> Result<(), DesktopError> {
        let Placement { mode, state } = placement;
        if state == ShellState::Hidden {
            return self.window.hide().map_err(system);
        }
        let is_first_in_mode = self
            .mode
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(mode)
            != Some(mode);
        if is_first_in_mode {
            self.prepare(mode)?;
        }
        self.window.show().map_err(system)?;
        if state == ShellState::Overlay {
            self.window.unminimize().map_err(system)?;
            self.window.set_focus().map_err(system)?;
        }
        Ok(())
    }

    /// The window and monitor layout can have changed: place the window again.
    pub fn restore(&self, placement: Placement) -> Result<(), DesktopError> {
        self.place(placement)
    }

    fn prepare(&self, mode: WindowMode) -> Result<(), DesktopError> {
        let is_bottom = mode != WindowMode::Floating;
        self.window.set_decorations(!is_bottom).map_err(system)?;
        self.window.set_skip_taskbar(is_bottom).map_err(system)?;
        self.window
            .set_always_on_bottom(is_bottom)
            .map_err(system)?;
        if !is_bottom {
            // The owner may move the window later: only its first position is ours.
            self.window
                .set_size(LogicalSize::new(FLOATING_SIZE.0, FLOATING_SIZE.1))
                .map_err(system)?;
            self.window.center().map_err(system)?;
        }
        Ok(())
    }

    pub fn is_pointer_over(&self) -> bool {
        let (Ok(cursor), Ok(position), Ok(size)) = (
            self.window.cursor_position(),
            self.window.outer_position(),
            self.window.outer_size(),
        ) else {
            return false;
        };
        let (x, y) = (cursor.x, cursor.y);
        x >= f64::from(position.x)
            && y >= f64::from(position.y)
            && x < f64::from(position.x) + f64::from(size.width)
            && y < f64::from(position.y) + f64::from(size.height)
    }

    pub fn facts(&self, _state: ShellState) -> WindowFacts {
        WindowFacts {
            is_foreground: self.window.is_focused().unwrap_or(false),
            is_minimized: self.window.is_minimized().unwrap_or(false),
            ..WindowFacts::default()
        }
    }
}

/// Shift at start is a Windows-only safe-mode route; on Linux use `--safe` or the hotkey.
pub fn is_shift_held() -> bool {
    false
}

/// The effective user id is read from `/proc/self/status` (`Uid:\treal\teffective\t...`).
fn is_root(status: &str) -> bool {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .and_then(|rest| rest.split_whitespace().nth(1))
        .is_some_and(|effective| effective == "0")
}

/// A root process would write the autostart file of root, so autostart treats it as elevated.
pub fn is_elevated() -> bool {
    std::fs::read_to_string("/proc/self/status").is_ok_and(|status| is_root(&status))
}

pub fn terminate() {
    std::process::exit(0);
}

/// Memory trim and webview suspension are Windows-only (WebView2).
pub fn set_webview_active(_: &WebviewWindow, _: bool) {}

pub fn set_webview_memory_low(_: &WebviewWindow, _: bool) {}

#[cfg(test)]
mod tests {
    use super::is_root;

    #[test]
    fn root_is_the_effective_user_id_not_the_real_one() {
        assert!(is_root(
            "Name:\tx\nUid:\t1000\t0\t0\t0\nGid:\t1000\t1000\t1000\t1000\n"
        ));
        assert!(!is_root("Uid:\t0\t1000\t1000\t1000\n"));
        assert!(!is_root("Uid:\t1000\t1000\t1000\t1000\n"));
        assert!(!is_root("nothing useful"));
    }
}

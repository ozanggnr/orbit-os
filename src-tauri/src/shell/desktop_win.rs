//! Carries out placements on Windows (docs/adr/0001). Safe code only: the calls are in `win32`.

use std::sync::{Mutex, PoisonError};

use super::controller::{DesktopEvent, Placement};
use super::desktop_mode::blocks_minimise;
use super::monitors::{Area, FLOATING_SIZE};
use super::visibility::WindowFacts;
use super::win32::{self, Layer, Style, WindowHandle};
use super::window_state::ShellState;
use super::{DesktopError, WindowMode};

pub use win32::{is_elevated, is_shift_held, terminate};

pub struct Desktop {
    window: WindowHandle,
    memory: Mutex<Memory>,
}

#[derive(Default)]
struct Memory {
    /// Mode of the last placement that was shown.
    mode: Option<WindowMode>,
    /// The window sits above a desktop that "Show desktop" has lifted.
    is_above_desktop: bool,
    /// Where the window sits inside the desktop window (`desktop-workerw`).
    embedded_bounds: Option<Area>,
    /// The app that was active before the window was raised.
    previous_app: Option<WindowHandle>,
}

impl Desktop {
    pub fn attach(window: &tauri::WebviewWindow) -> Result<Self, DesktopError> {
        let hwnd = window
            .hwnd()
            .map_err(|error| DesktopError::System(error.to_string()))?;
        Ok(Self {
            window: WindowHandle::new(hwnd),
            memory: Mutex::default(),
        })
    }

    pub fn watch(
        &self,
        listener: Box<dyn Fn(DesktopEvent) + Send + Sync>,
    ) -> Result<(), DesktopError> {
        win32::watch(self.window, listener)
    }

    pub fn place(&self, placement: Placement) -> Result<(), DesktopError> {
        let Placement { mode, state } = placement;
        let was_foreground = win32::is_foreground(self.window);
        if state == ShellState::Overlay && !was_foreground {
            self.memory().previous_app = win32::foreground_app();
        }
        if state == ShellState::Hidden {
            win32::hide(self.window);
        } else {
            self.show(mode, state)?;
        }
        if state == ShellState::Overlay {
            if !win32::activate(self.window) {
                // `observe` notices the missing focus and goes back to Resting.
                tracing::warn!("Windows refused to activate the window");
                if mode == WindowMode::Floating {
                    // Safe mode must be seen, even behind a busy desktop.
                    win32::raise_without_focus(self.window);
                }
            }
        } else if was_foreground {
            let previous = self.memory().previous_app.take();
            win32::give_focus_to(previous);
        }
        Ok(())
    }

    /// After "Show desktop", a display change or a restart of `explorer.exe`.
    pub fn restore(&self, placement: Placement) -> Result<(), DesktopError> {
        let is_desktop_mode = placement.mode != WindowMode::Floating;
        match placement.state {
            ShellState::Resting if is_desktop_mode => self.rest(placement.mode),
            ShellState::Overlay if is_desktop_mode => {
                win32::show(self.window, monitor_bounds(), Layer::Unchanged)
            }
            _ => Ok(()),
        }
    }

    pub fn is_pointer_over(&self) -> bool {
        win32::is_pointer_over(self.window)
    }

    pub fn facts(&self, state: ShellState) -> WindowFacts {
        let is_resting = state == ShellState::Resting;
        // The taskbar always covers its own part, so the work area decides.
        let work_area = win32::primary_monitor().map(|(_, work_area)| work_area);
        WindowFacts {
            is_foreground: win32::is_foreground(self.window),
            is_minimized: win32::is_minimized(self.window),
            is_fullscreen_app_active: is_resting && win32::is_fullscreen_app_active(),
            is_covered: is_resting
                && !win32::is_embedded(self.window)
                && work_area.is_some_and(|area| win32::is_covered(self.window, area)),
            is_behind_desktop: is_resting
                && !win32::is_embedded(self.window)
                && win32::is_desktop_above(self.window),
        }
    }

    fn show(&self, mode: WindowMode, state: ShellState) -> Result<(), DesktopError> {
        let is_first_in_mode = self.memory().mode.replace(mode) != Some(mode);
        win32::set_minimise_blocked(blocks_minimise(mode));
        let is_resting = state == ShellState::Resting;
        if mode == WindowMode::Floating {
            if is_first_in_mode {
                win32::detach(self.window);
                win32::set_style(
                    self.window,
                    Style {
                        has_chrome: true,
                        is_activatable: true,
                    },
                );
            }
            if !should_show_floating(is_first_in_mode, state) {
                return Ok(());
            }
            // The owner may have moved the window: only its first position is ours.
            let bounds = floating_bounds(self.window).filter(|_| is_first_in_mode);
            let layer = if is_resting {
                Layer::Unchanged
            } else {
                Layer::Top
            };
            return win32::show(self.window, bounds, layer);
        }
        if is_resting {
            self.rest(mode)
        } else {
            self.lift()
        }
    }

    fn rest(&self, mode: WindowMode) -> Result<(), DesktopError> {
        let bounds = monitor_bounds();
        if mode == WindowMode::DesktopWorkerw {
            // Embedding asks Explorer and waits for it, so do it only when something changed.
            if win32::is_embedded(self.window) && self.memory().embedded_bounds == bounds {
                return Ok(());
            }
            win32::detach(self.window);
            set_desktop_style(self.window, false);
            match bounds.map(|bounds| win32::embed_behind_icons(self.window, bounds)) {
                Some(Ok(())) => {
                    self.memory().embedded_bounds = bounds;
                    return Ok(());
                }
                result => tracing::warn!(?result, "WorkerW failed; using the bottom layer"),
            }
        }
        win32::detach(self.window);
        set_desktop_style(self.window, false);
        let is_lifted = win32::is_desktop_active()
            && (self.memory().is_above_desktop || win32::is_desktop_above(self.window));
        self.memory().is_above_desktop = is_lifted;
        if is_lifted {
            win32::show(self.window, bounds, Layer::Unchanged)?;
            win32::raise_without_focus(self.window);
            return Ok(());
        }
        win32::show(self.window, bounds, Layer::Bottom)
    }

    fn lift(&self) -> Result<(), DesktopError> {
        win32::detach(self.window);
        self.memory().is_above_desktop = false;
        set_desktop_style(self.window, true);
        win32::show(self.window, monitor_bounds(), Layer::Top)
    }

    fn memory(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn set_desktop_style(window: WindowHandle, is_activatable: bool) {
    win32::set_style(
        window,
        Style {
            has_chrome: false,
            is_activatable,
        },
    );
}

/// In floating mode, dropping from Overlay to Resting (focus loss or minimize) must not call
/// `ShowWindow`, or minimizing the window would immediately pop it back up (FIX-2).
fn should_show_floating(is_first_in_mode: bool, state: ShellState) -> bool {
    is_first_in_mode || state == ShellState::Overlay
}

fn monitor_bounds() -> Option<Area> {
    win32::primary_monitor().map(|(bounds, _)| bounds)
}

fn floating_bounds(window: WindowHandle) -> Option<Area> {
    let scale_factor = win32::scale_factor(window);
    win32::primary_monitor().map(|(_, work_area)| work_area.centered(FLOATING_SIZE, scale_factor))
}

pub fn set_webview_memory_low(window: &tauri::WebviewWindow, is_low: bool) {
    let result = window.with_webview(move |webview| {
        if let Err(error) = win32::set_webview_memory_low(&webview.controller(), is_low) {
            tracing::warn!(%error, is_low, "the webview memory level could not be changed");
        }
    });
    if let Err(error) = result {
        tracing::warn!(%error, "the webview is gone");
    }
}

pub fn set_webview_active(window: &tauri::WebviewWindow, is_active: bool) {
    let result = window.with_webview(move |webview| {
        if let Err(error) = win32::set_webview_active(&webview.controller(), is_active) {
            tracing::warn!(%error, is_active, "the webview could not be suspended or resumed");
        }
    });
    if let Err(error) = result {
        tracing::warn!(%error, "the webview is gone");
    }
}

#[cfg(test)]
mod tests {
    use super::should_show_floating;
    use crate::shell::window_state::ShellState;

    #[test]
    fn floating_resting_after_first_show_does_not_unminimize_window() {
        assert!(should_show_floating(true, ShellState::Resting));
        assert!(should_show_floating(true, ShellState::Overlay));
        assert!(should_show_floating(false, ShellState::Overlay));
        assert!(!should_show_floating(false, ShellState::Resting));
    }
}

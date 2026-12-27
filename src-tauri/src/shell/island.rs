//! Option A topmost island window runtime (UI-3, ADR-0024, ADR-0025). Pure state machine and
//! geometry live in `island_logic.rs`; OS-specific Win32 calls live behind `cfg(windows)` in
//! `island_win.rs` with safe no-op stubs in `island_linux.rs`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_specta::Event;

#[path = "island_logic.rs"]
mod island_logic;
#[cfg(not(windows))]
#[path = "island_linux.rs"]
pub(crate) mod platform_island;
#[cfg(windows)]
#[path = "island_win.rs"]
pub(crate) mod platform_island;

pub use island_logic::*;

use super::monitors::Area;
use crate::ipc::events::IslandStateChanged;

pub const ISLAND_WINDOW: &str = "island";

struct RuntimeState {
    enabled: bool,
    safe_mode: bool,
    data_dir: Option<PathBuf>,
    machine: IslandMachine,
    last_payload: Option<IslandStatePayload>,
    last_monitor: Option<MonitorRect>,
    suspended: bool,
    loop_running: bool,
    ignore_island: Option<bool>,
    previous_foreground: Option<isize>,
    trim: MemoryTrim,
}

struct TickEffects {
    state: IslandVisualState,
    monitor_changed: bool,
    became_hidden: bool,
    became_visible: bool,
    lost_input_focus: bool,
    emit: Option<IslandStatePayload>,
    next_poll_ms: u64,
    trim: Option<bool>,
}

/// Manages the topmost `island` window, adaptive hover polling, click-through, and focus transfer.
pub struct IslandRuntime {
    app: AppHandle,
    state: Mutex<RuntimeState>,
}

impl IslandRuntime {
    pub fn start(
        app: AppHandle,
        enabled: bool,
        safe_mode: bool,
        data_dir: Option<PathBuf>,
    ) -> Arc<Self> {
        let runtime = Arc::new(Self {
            app,
            state: Mutex::new(RuntimeState {
                enabled,
                safe_mode,
                data_dir,
                machine: IslandMachine::default(),
                last_payload: None,
                last_monitor: None,
                suspended: false,
                loop_running: false,
                ignore_island: None,
                previous_foreground: None,
                trim: MemoryTrim::default(),
            }),
        });
        runtime.sync_window();
        if enabled && !safe_mode {
            Self::ensure_loop(&runtime);
        }
        runtime
    }

    pub fn set_enabled(self: &Arc<Self>, enabled: bool) {
        let should_run = match self.state.lock() {
            Ok(mut guard) => {
                if guard.safe_mode || guard.enabled == enabled {
                    return;
                }
                guard.enabled = enabled;
                guard.last_payload = None;
                guard.ignore_island = None;
                guard.machine = IslandMachine::default();
                enabled
            }
            Err(_) => return,
        };
        self.sync_window();
        if should_run {
            Self::ensure_loop(self);
        }
    }

    pub fn disable_for_safe_mode(&self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.safe_mode = true;
            guard.enabled = false;
            guard.last_payload = None;
            guard.machine = IslandMachine::default();
        }
        self.close_all();
    }

    fn is_session_idle(&self) -> bool {
        self.app
            .try_state::<Arc<super::Shell>>()
            .is_some_and(|shell| shell.is_session_idle())
    }

    /// Builds the window again after the watchdog destroyed a failed one.
    pub fn rebuild(&self) {
        self.sync_window();
    }

    /// After a display change: picks the monitor again and puts the window there.
    pub fn reposition(&self) {
        self.sync_window();
    }

    pub fn close_all(&self) {
        if let Some(win) = self.app.get_webview_window(ISLAND_WINDOW) {
            let _ = win.close();
        }
    }

    /// True when the island is enabled, outside safe mode, and not hidden by fullscreen.
    pub fn is_visible(&self) -> bool {
        self.state
            .lock()
            .map(|g| {
                g.enabled && !g.safe_mode && g.machine.payload().presence != IslandPresence::Hidden
            })
            .unwrap_or(false)
    }

    /// Global island hotkey: opens and focuses the island, or collapses and restores previous focus.
    pub fn toggle_from_hotkey(&self) {
        let (focused_now, prev, payload) = {
            let Ok(mut g) = self.state.lock() else { return };
            if g.safe_mode || !g.enabled {
                return;
            }
            let was_expanded = g.machine.visual_state() == IslandVisualState::Expanded;
            if !was_expanded {
                g.previous_foreground = platform_island::capture_external_foreground();
            }
            let focused_now = g.machine.toggle_hotkey();
            let prev = (!focused_now)
                .then(|| g.previous_foreground.take())
                .flatten();
            let payload = g.machine.payload();
            g.last_payload = Some(payload.clone());
            (focused_now, prev, payload)
        };
        self.apply_focus_change(focused_now, prev);
        self.emit_state(payload);
    }

    /// Pill click: expands without stealing keyboard focus.
    pub fn expand_from_click(&self) {
        let payload = {
            let Ok(mut g) = self.state.lock() else { return };
            if g.safe_mode || !g.enabled {
                return;
            }
            g.machine.expand_click();
            let payload = g.machine.payload();
            g.last_payload = Some(payload.clone());
            payload
        };
        self.emit_state(payload);
    }

    /// User clicked into a text field (Search, Notes, Todo): makes the island activatable & focused.
    pub fn focus_input(&self) {
        let payload = {
            let Ok(mut g) = self.state.lock() else { return };
            if g.safe_mode || !g.enabled {
                return;
            }
            if !g.machine.is_input_focused() {
                g.previous_foreground = platform_island::capture_external_foreground();
            }
            if !g.machine.focus_input() {
                return;
            }
            let payload = g.machine.payload();
            g.last_payload = Some(payload.clone());
            payload
        };
        self.apply_focus_change(true, None);
        self.emit_state(payload);
    }

    /// Esc or close: collapses, restores non-activating style, and returns focus to previous app.
    pub fn collapse(&self) {
        let cursor = platform_island::cursor_pos();
        let (prev, payload) = {
            let Ok(mut g) = self.state.lock() else { return };
            let inside = g.last_monitor.is_some_and(|mon| {
                let hit = island_hit_rect(mon.monitor, mon.scale, g.machine.visual_state());
                cursor.is_some_and(|(x, y)| point_in_area(x, y, hit))
            });
            g.machine.collapse(inside);
            let prev = g.previous_foreground.take();
            let payload = g.machine.payload();
            g.last_payload = Some(payload.clone());
            g.ignore_island = None;
            (prev, payload)
        };
        self.apply_focus_change(false, prev);
        self.emit_state(payload);
    }

    fn apply_focus_change(&self, focus: bool, previous_hwnd: Option<isize>) {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(ISLAND_WINDOW) {
                if focus {
                    platform_island::activate_for_input(&w);
                } else {
                    platform_island::restore_non_activating(&w, previous_hwnd);
                }
            }
        });
    }

    fn ensure_loop(runtime: &Arc<Self>) {
        let start_now = match runtime.state.lock() {
            Ok(mut guard) if !guard.loop_running => {
                guard.loop_running = true;
                true
            }
            _ => false,
        };
        if !start_now {
            return;
        }
        let cloned = Arc::clone(runtime);
        let _ = thread::Builder::new()
            .name("island-observer".to_owned())
            .spawn(move || {
                let start = Instant::now();
                let mut wait_ms = POLL_IDLE_MS;
                loop {
                    thread::sleep(Duration::from_millis(wait_ms));
                    match cloned.tick(start.elapsed().as_millis() as u64) {
                        Some(next_ms) => wait_ms = next_ms,
                        None => break,
                    }
                }
                if let Ok(mut guard) = cloned.state.lock() {
                    guard.loop_running = false;
                }
            });
    }

    fn sync_window(&self) {
        let (enabled, safe_mode, data_dir) = match self.state.lock() {
            Ok(g) => (g.enabled, g.safe_mode, g.data_dir.clone()),
            Err(_) => return,
        };
        if safe_mode || !enabled {
            self.close_all();
            self.emit_state(IslandStatePayload {
                presence: IslandPresence::Hidden,
                state: IslandVisualState::Hidden,
                expanded: false,
                input_focused: false,
            });
            return;
        }
        let Some(mon) = pick_monitor_for_cursor(
            platform_island::cursor_pos(),
            &platform_island::all_monitors(),
        ) else {
            return;
        };
        self.ensure_window(
            island_window_rect(mon.monitor, mon.scale),
            data_dir.as_deref(),
        );
        self.emit_state(IslandStatePayload {
            presence: IslandPresence::Normal,
            state: IslandVisualState::Idle,
            expanded: false,
            input_focused: false,
        });
    }

    fn ensure_window(&self, rect: Area, data_dir: Option<&Path>) {
        if let Some(existing) = self.app.get_webview_window(ISLAND_WINDOW) {
            platform_island::position_topmost(&existing, rect);
            return;
        }
        let builder = WebviewWindowBuilder::new(
            &self.app,
            ISLAND_WINDOW,
            WebviewUrl::App(PathBuf::from("/?surface=island")),
        )
        .title(ISLAND_WINDOW)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .visible(false)
        .shadow(false);
        let builder = match data_dir {
            Some(dir) => builder.data_directory(dir.join("webview")),
            None => builder,
        };
        match builder.build() {
            Ok(window) => {
                super::watchdog_runtime::attach(
                    &self.app,
                    &window,
                    super::watchdog::WatchedWindow::Island,
                );
                platform_island::configure_overlay(&window, rect);
                platform_island::set_click_through(&window, true);
            }
            Err(error) => tracing::warn!(%error, "island window could not be built"),
        }
    }

    fn tick(&self, now_ms: u64) -> Option<u64> {
        let (enabled, safe_mode) = match self.state.lock() {
            Ok(g) => (g.enabled, g.safe_mode),
            Err(_) => return None,
        };
        if safe_mode || !enabled {
            return None;
        }
        let cursor = platform_island::cursor_pos();
        let monitors = platform_island::all_monitors();
        let Some(mon) = pick_monitor_for_cursor(cursor, &monitors) else {
            return Some(POLL_IDLE_MS);
        };
        let fg = platform_island::foreground_facts(mon.monitor);
        let presence = decide_presence(&PresenceInput {
            enabled: true,
            safe_mode,
            foreground_rect: fg.rect,
            monitor_rect: mon.monitor,
            is_fullscreen_state: fg.is_fullscreen_state,
            is_foreground_maximized: fg.is_maximized,
            is_foreground_desktop: fg.is_desktop,
        });
        let effects = self.step_state(mon, cursor, presence, now_ms)?;
        let delay = super::session::throttled_poll_ms(effects.next_poll_ms, self.is_session_idle());
        self.apply_effects(mon, cursor, effects);
        Some(delay)
    }

    fn step_state(
        &self,
        mon: MonitorRect,
        cursor: Option<(i32, i32)>,
        presence: IslandPresence,
        now_ms: u64,
    ) -> Option<TickEffects> {
        let mut g = self.state.lock().ok()?;
        let was_focused = g.machine.is_input_focused();
        let current = g.machine.visual_state();
        let hit = island_hit_rect(mon.monitor, mon.scale, current);
        let inside = cursor.is_some_and(|(x, y)| point_in_area(x, y, hit));
        let next_state = g.machine.tick(presence, inside, now_ms);
        let lost_input_focus = was_focused && !g.machine.is_input_focused();
        let monitor_changed = g.last_monitor != Some(mon);
        g.last_monitor = Some(mon);
        let payload = g.machine.payload();
        let emit = (g.last_payload.as_ref() != Some(&payload)).then(|| payload.clone());
        g.last_payload = Some(payload);
        let hidden_now = presence == IslandPresence::Hidden;
        let became_hidden = hidden_now && !g.suspended;
        let became_visible = !hidden_now && g.suspended;
        g.suspended = hidden_now;
        let next_poll_ms = next_poll_ms(cursor, mon, next_state);
        let trim = g
            .trim
            .step(next_state, next_poll_ms == POLL_ACTIVE_MS, now_ms);
        Some(TickEffects {
            state: next_state,
            monitor_changed,
            became_hidden,
            became_visible,
            lost_input_focus,
            emit,
            next_poll_ms,
            trim,
        })
    }

    fn apply_effects(&self, mon: MonitorRect, cursor: Option<(i32, i32)>, effects: TickEffects) {
        if effects.monitor_changed {
            self.reposition_window(mon);
        }
        if effects.lost_input_focus {
            let prev = self
                .state
                .lock()
                .ok()
                .and_then(|mut g| g.previous_foreground.take());
            self.apply_focus_change(false, prev);
        }
        if effects.became_hidden {
            self.set_window_active(false);
        } else if effects.became_visible {
            self.set_window_active(true);
        }
        self.update_click_through(mon, cursor, effects.state);
        if let Some(low) = effects.trim {
            self.set_memory_low(low);
        }
        if let Some(payload) = effects.emit {
            self.emit_state(payload);
        }
    }

    fn reposition_window(&self, mon: MonitorRect) {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(ISLAND_WINDOW) {
                platform_island::position_topmost(&w, island_window_rect(mon.monitor, mon.scale));
            }
        });
    }

    fn set_window_active(&self, active: bool) {
        let app = self.app.clone();
        let dispatched_at = Instant::now();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(ISLAND_WINDOW) {
                apply_active(&w, active);
            }
            if active {
                tracing::info!(
                    restore_ms = dispatched_at.elapsed().as_millis() as u64,
                    "island restore from fullscreen"
                );
            } else {
                tracing::info!("island suspended for fullscreen");
            }
        });
    }

    fn set_memory_low(&self, low: bool) {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(ISLAND_WINDOW) {
                super::desktop::set_webview_memory_low(&w, low);
                tracing::info!(low, "island webview memory level");
            }
        });
    }

    fn update_click_through(
        &self,
        mon: MonitorRect,
        cursor: Option<(i32, i32)>,
        state: IslandVisualState,
    ) {
        if state == IslandVisualState::Hidden {
            return;
        }
        let hit = island_hit_rect(mon.monitor, mon.scale, state);
        let inside = cursor.is_some_and(|(x, y)| point_in_area(x, y, hit));
        let Ok(mut g) = self.state.lock() else {
            return;
        };
        let ignore = !inside && !g.machine.is_input_focused();
        if g.ignore_island == Some(ignore) {
            return;
        }
        if let Some(w) = self.app.get_webview_window(ISLAND_WINDOW) {
            platform_island::set_click_through(&w, ignore);
            g.ignore_island = Some(ignore);
        }
    }

    fn emit_state(&self, payload: IslandStatePayload) {
        tracing::info!(state = ?payload.state, "island state");
        let _ = IslandStateChanged(payload).emit(&self.app);
    }
}

fn apply_active(window: &WebviewWindow, active: bool) {
    if active {
        super::desktop::set_webview_active(window, true);
        platform_island::show_no_activate(window);
    } else {
        platform_island::hide_window(window);
        super::desktop::set_webview_active(window, false);
    }
}

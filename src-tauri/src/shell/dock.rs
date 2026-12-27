//! Option A topmost bottom dock window runtime (UI-4, ADR-0024, ADR-0026).
//! Pure visibility, geometry, grouping, and opaque-ID logic live in `dock_logic.rs`; Win32 calls
//! live behind `cfg(windows)` in `dock_win.rs` with Linux stubs in `dock_linux.rs`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_specta::Event;

#[path = "dock_logic.rs"]
mod dock_logic;
#[cfg(not(windows))]
#[path = "dock_linux.rs"]
mod platform_dock;
#[cfg(windows)]
#[path = "dock_win.rs"]
mod platform_dock;

#[path = "dock_active_app.rs"]
mod active_app;

pub use dock_logic::*;

use super::island::platform_island;
use super::island::{pick_monitor_for_cursor, point_in_area, MonitorRect};
use super::monitors::Area;
use crate::core::{Core, CoreError};
use crate::ipc::events::{DockSnapshotChanged, DockStateChanged, SettingsChanged};
use crate::providers::PlanetId;
use crate::store::settings::{DockVisibility, Settings};

pub const DOCK_WINDOW: &str = "dock";
const WIN_EVENT_DEBOUNCE_MS: u64 = 150;
const BATTERY_POLL_MS: u64 = 60_000;

struct RuntimeState {
    enabled: bool,
    safe_mode: bool,
    mode: DockVisibility,
    show_running: bool,
    show_battery: bool,
    data_dir: Option<PathBuf>,
    machine: DockMachine,
    registry: SnapshotRegistry,
    last_snapshot: DockSnapshot,
    last_state: Option<DockStatePayload>,
    last_monitor: Option<MonitorRect>,
    last_taskbar: TaskbarFacts,
    content_width_dip: f64,
    card_open: bool,
    suspended: bool,
    memory_low: bool,
    resting_since_ms: Option<u64>,
    loop_running: bool,
    ignore_dock: Option<bool>,
    previous_foreground: Option<isize>,
    watcher: Option<platform_dock::WinEventWatcher>,
    last_win_refresh_ms: u64,
    last_battery_ms: Option<u64>,
    cached_battery: Option<DockBatteryInfo>,
}

struct TickEffects {
    state: DockVisualState,
    work_area_width_dip: u32,
    rect_changed: bool,
    became_hidden: bool,
    became_visible: bool,
    refresh_windows: bool,
    emit_state: Option<DockStatePayload>,
    memory_low: Option<bool>,
    next_poll_ms: u64,
}

/// Manages the topmost `dock` Option A window, WinEvent watcher, opaque snapshot IDs, and battery.
pub struct DockRuntime {
    app: AppHandle,
    core: Arc<Core>,
    state: Mutex<RuntimeState>,
}

impl DockRuntime {
    pub fn start(
        app: AppHandle,
        core: Arc<Core>,
        settings: &Settings,
        safe_mode: bool,
        data_dir: Option<PathBuf>,
    ) -> Arc<Self> {
        let enabled =
            settings.dock_enabled && !safe_mode && cfg!(any(windows, target_os = "linux"));
        if enabled {
            let _ = core.dock_pins_seed();
        }
        let runtime = Arc::new(Self {
            app,
            core,
            state: Mutex::new(RuntimeState {
                enabled,
                safe_mode,
                mode: settings.dock_visibility,
                show_running: settings.dock_show_running,
                show_battery: settings.dock_show_battery,
                data_dir,
                machine: DockMachine::default(),
                registry: SnapshotRegistry::default(),
                last_snapshot: DockSnapshot::default(),
                last_state: None,
                last_monitor: None,
                last_taskbar: TaskbarFacts::default(),
                content_width_dip: 420.0,
                card_open: false,
                suspended: false,
                memory_low: false,
                resting_since_ms: None,
                loop_running: false,
                ignore_dock: None,
                previous_foreground: None,
                watcher: None,
                last_win_refresh_ms: 0,
                last_battery_ms: None,
                cached_battery: None,
            }),
        });
        active_app::apply_setting(&runtime.app, settings.island_active_app && !safe_mode);
        runtime.sync_window();
        if enabled {
            runtime.refresh_snapshot(true);
            Self::ensure_loop(&runtime);
        }
        runtime
    }

    pub fn apply_settings(self: &Arc<Self>, settings: &Settings) {
        let mode_changed;
        let (should_run, was_enabled, enabled_now) = {
            let Ok(mut g) = self.state.lock() else { return };
            let was = g.enabled;
            let was_mode = g.mode;
            g.mode = settings.dock_visibility;
            mode_changed = was_mode != g.mode;
            g.show_running = settings.dock_show_running;
            g.show_battery = settings.dock_show_battery;
            g.enabled =
                settings.dock_enabled && !g.safe_mode && cfg!(any(windows, target_os = "linux"));
            if !g.show_battery {
                g.cached_battery = None;
            }
            if was != g.enabled {
                g.last_state = None;
                g.ignore_dock = None;
                g.machine = DockMachine::default();
            }
            (g.enabled, was, g.enabled)
        };
        if enabled_now && !was_enabled {
            let _ = self.core.dock_pins_seed();
            self.sync_window();
            Self::ensure_loop(self);
        } else if !enabled_now && was_enabled {
            self.sync_window();
        }
        if mode_changed {
            self.sync_reserved_space();
        }
        active_app::apply_setting(&self.app, settings.island_active_app);
        if should_run {
            self.refresh_snapshot(true);
        }
    }

    /// In "always" mode the dock reserves its strip so maximized windows stop above it; in any other mode (or
    /// when the dock is off) the space is given back. Only Linux acts on this; Windows keeps its taskbar.
    fn sync_reserved_space(&self) {
        let strip = match self.state.lock() {
            Ok(g) if g.enabled && !g.safe_mode && g.mode == DockVisibility::Always => {
                g.last_monitor.map(|mon| {
                    let window = dock_window_rect(mon, g.last_taskbar);
                    let bar = dock_bar_rect(mon, g.last_taskbar, g.content_width_dip);
                    Area {
                        x: window.x,
                        y: bar.y,
                        width: window.width,
                        height: bar.height,
                    }
                })
            }
            _ => None,
        };
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(DOCK_WINDOW) {
                platform_dock::set_reserved_space(&w, strip);
            }
        });
    }

    pub fn disable_for_safe_mode(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.safe_mode = true;
            g.enabled = false;
            g.last_state = None;
            g.machine = DockMachine::default();
            if let Some(mut w) = g.watcher.take() {
                w.stop();
            }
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
        if let Ok(mut g) = self.state.lock() {
            if let Some(mut w) = g.watcher.take() {
                w.stop();
            }
        }
        if let Some(win) = self.app.get_webview_window(DOCK_WINDOW) {
            platform_dock::set_reserved_space(&win, None);
            let _ = win.close();
        }
    }

    pub fn snapshot(&self) -> DockSnapshot {
        let cached = self
            .state
            .lock()
            .ok()
            .map(|g| g.last_snapshot.clone())
            .unwrap_or_default();
        if !cached.items.is_empty() {
            return cached;
        }
        self.refresh_snapshot(false)
    }

    pub fn refresh_snapshot(&self, emit: bool) -> DockSnapshot {
        let (enabled, show_running, show_battery, cached_battery) = match self.state.lock() {
            Ok(g) => (
                g.enabled,
                g.show_running,
                g.show_battery,
                g.cached_battery.clone(),
            ),
            Err(_) => return DockSnapshot::default(),
        };
        if !enabled {
            return DockSnapshot::default();
        }
        let pins = self.core.dock_pins_list().unwrap_or_default();
        let known_apps = self.core.dock_known_apps();
        let windows = if show_running || !pins.is_empty() {
            platform_dock::enumerate_windows(&self.core.icon_store())
        } else {
            Vec::new()
        };
        let battery = if show_battery { cached_battery } else { None };
        let snapshot = {
            let Ok(mut g) = self.state.lock() else {
                return DockSnapshot::default();
            };
            let snap = build_dock_snapshot(
                &pins,
                &known_apps,
                &windows,
                show_running,
                battery,
                &mut g.registry,
            );
            let changed = g.last_snapshot != snap;
            g.last_snapshot = snap.clone();
            if !changed && !emit {
                return snap;
            }
            snap
        };
        if emit {
            let _ = DockSnapshotChanged(snapshot.clone()).emit(&self.app);
        }
        snapshot
    }

    pub fn focus_window(&self, opaque_id: &str) -> Result<(), &'static str> {
        let id = {
            let Ok(g) = self.state.lock() else {
                return Err("dock is unavailable");
            };
            g.registry
                .resolve_and_validate(opaque_id, platform_dock::check_live_window)
                .ok_or("window is no longer available")?
        };
        if !platform_dock::focus_window(id.hwnd) {
            return Err("window could not be focused");
        }
        self.refresh_snapshot(true);
        Ok(())
    }

    pub fn close_window(&self, opaque_id: &str) -> Result<(), &'static str> {
        let id = {
            let Ok(g) = self.state.lock() else {
                return Err("dock is unavailable");
            };
            g.registry
                .resolve_and_validate(opaque_id, platform_dock::check_live_window)
                .ok_or("window is no longer available")?
        };
        if !platform_dock::close_window_graceful(id.hwnd) {
            return Err("window could not be closed");
        }
        Ok(())
    }

    pub fn close_app(&self, group_key: &str) -> Result<u32, &'static str> {
        let targets: Vec<WindowIdentity> = {
            let Ok(g) = self.state.lock() else {
                return Err("dock is unavailable");
            };
            g.registry
                .window_ids_for_group(group_key)
                .into_iter()
                .filter_map(|wid| {
                    g.registry
                        .resolve_and_validate(&wid, platform_dock::check_live_window)
                })
                .collect()
        };
        let mut sent = 0u32;
        for id in targets {
            if platform_dock::close_window_graceful(id.hwnd) {
                sent += 1;
            }
        }
        Ok(sent)
    }

    pub fn launch_app(&self, group_key: &str) -> Result<(), CoreError> {
        if !group_key.starts_with("apps:") {
            return Err(CoreError::Store(crate::store::StoreError::Invalid(
                "only apps-provider items can be launched from the dock",
            )));
        }
        let pid = PlanetId::from(group_key);
        let core = Arc::clone(&self.core);
        tauri::async_runtime::spawn(async move {
            let _ = core.activate(&pid, None).await;
        });
        Ok(())
    }

    pub fn pin(&self, key: &str) -> Result<DockSnapshot, CoreError> {
        self.core.dock_pin(key)?;
        self.emit_settings_sync();
        Ok(self.refresh_snapshot(true))
    }

    pub fn unpin(&self, key: &str) -> Result<DockSnapshot, CoreError> {
        self.core.dock_unpin(key)?;
        self.emit_settings_sync();
        Ok(self.refresh_snapshot(true))
    }

    pub fn reorder(&self, keys: &[String]) -> Result<DockSnapshot, CoreError> {
        self.core.dock_reorder(keys)?;
        self.emit_settings_sync();
        Ok(self.refresh_snapshot(true))
    }

    pub fn set_interaction(&self, card_open: bool, dragging: bool, content_width_dip: f64) {
        if let Ok(mut g) = self.state.lock() {
            g.card_open = card_open;
            g.content_width_dip = content_width_dip.clamp(140.0, DOCK_MAX_WIDTH_DIP);
            g.machine.set_interaction(card_open, dragging);
        }
    }

    pub fn focus_input(&self) {
        let emit = {
            let Ok(mut g) = self.state.lock() else { return };
            if !g.enabled || g.safe_mode {
                return;
            }
            if !g.machine.is_input_focused() {
                g.previous_foreground = platform_island::capture_external_foreground();
            }
            g.machine.set_input_focused(true);
            let width = g
                .last_monitor
                .map(|m| (m.work_area.width as f64 / m.scale).round() as u32)
                .unwrap_or(1280);
            let payload = DockStatePayload {
                state: DockVisualState::Visible,
                input_focused: true,
                work_area_width_dip: width,
            };
            g.last_state = Some(payload.clone());
            payload
        };
        self.apply_focus_change(true, None);
        let _ = DockStateChanged(emit).emit(&self.app);
    }

    pub fn blur_input(&self) {
        let (prev, emit) = {
            let Ok(mut g) = self.state.lock() else { return };
            g.machine.set_input_focused(false);
            let prev = g.previous_foreground.take();
            let width = g
                .last_monitor
                .map(|m| (m.work_area.width as f64 / m.scale).round() as u32)
                .unwrap_or(1280);
            let payload = DockStatePayload {
                state: g.machine.state(),
                input_focused: false,
                work_area_width_dip: width,
            };
            g.last_state = Some(payload.clone());
            g.ignore_dock = None;
            (prev, payload)
        };
        self.apply_focus_change(false, prev);
        let _ = DockStateChanged(emit).emit(&self.app);
    }

    /// Global optional dock slot hotkey. Slot 0 moves the keyboard into the dock toolbar (a keyboard user has no
    /// other way in, because the dock window never takes focus by itself). Slots 1..=9 focus a running app or
    /// launch a pinned one.
    pub fn activate_slot(&self, slot_1_based: u8) {
        if slot_1_based == 0 {
            self.focus_input();
            return;
        }
        let item = {
            let Ok(g) = self.state.lock() else { return };
            if !g.enabled || g.safe_mode {
                return;
            }
            g.last_snapshot
                .items
                .get((slot_1_based - 1) as usize)
                .cloned()
        };
        let Some(group) = item else { return };
        if let Some(first) = group.windows.first() {
            let _ = self.focus_window(&first.id);
        } else if group.planet_id.is_some() {
            let _ = self.launch_app(&group.key);
        }
    }

    fn emit_settings_sync(&self) {
        if let Ok(snap) = self.core.settings() {
            let _ = SettingsChanged(snap).emit(&self.app);
        }
    }

    fn apply_focus_change(&self, focus: bool, previous_hwnd: Option<isize>) {
        let app = self.app.clone();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(DOCK_WINDOW) {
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
            Ok(mut g) if !g.loop_running => {
                g.loop_running = true;
                true
            }
            _ => false,
        };
        if !start_now {
            return;
        }
        let cloned = Arc::clone(runtime);
        let _ = thread::Builder::new()
            .name("dock-observer".to_owned())
            .spawn(move || {
                let start = Instant::now();
                let mut wait_ms = DOCK_POLL_IDLE_MS;
                loop {
                    thread::sleep(Duration::from_millis(wait_ms));
                    match cloned.tick(start.elapsed().as_millis() as u64) {
                        Some(next_ms) => wait_ms = next_ms,
                        None => break,
                    }
                }
                if let Ok(mut g) = cloned.state.lock() {
                    g.loop_running = false;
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
            return;
        }
        let Some(mon) = pick_monitor_for_cursor(
            platform_island::cursor_pos(),
            &platform_island::all_monitors(),
        ) else {
            return;
        };
        let taskbar = platform_dock::taskbar_facts();
        let rect = dock_window_rect(mon, taskbar);
        self.ensure_window(rect, data_dir.as_deref());
        if let Ok(mut g) = self.state.lock() {
            g.last_monitor = Some(mon);
            g.last_taskbar = taskbar;
            if g.watcher.is_none() {
                g.watcher = Some(platform_dock::WinEventWatcher::start());
            }
        }
        self.sync_reserved_space();
    }

    fn ensure_window(&self, rect: Area, data_dir: Option<&Path>) {
        if let Some(existing) = self.app.get_webview_window(DOCK_WINDOW) {
            platform_island::position_topmost(&existing, rect);
            return;
        }
        let builder = WebviewWindowBuilder::new(
            &self.app,
            DOCK_WINDOW,
            WebviewUrl::App(PathBuf::from("/?surface=dock")),
        )
        .title(DOCK_WINDOW)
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
                    super::watchdog::WatchedWindow::Dock,
                );
                platform_island::configure_overlay(&window, rect);
                platform_island::set_click_through(&window, true);
            }
            Err(error) => tracing::warn!(%error, "dock window could not be built"),
        }
    }

    fn tick(&self, now_ms: u64) -> Option<u64> {
        let (enabled, safe_mode, mode, show_battery) = match self.state.lock() {
            Ok(g) => (g.enabled, g.safe_mode, g.mode, g.show_battery),
            Err(_) => return None,
        };
        if safe_mode || !enabled {
            return None;
        }
        active_app::on_tick(&self.app);
        let cursor = platform_island::cursor_pos();
        let monitors = platform_island::all_monitors();
        let Some(mon) = pick_monitor_for_cursor(cursor, &monitors) else {
            return Some(DOCK_POLL_IDLE_MS);
        };
        let taskbar = platform_dock::taskbar_facts();
        let fg = platform_island::foreground_facts(mon.monitor);
        let is_fullscreen = fg.is_fullscreen_state
            || (!fg.is_desktop
                && !fg.is_maximized
                && fg.rect.is_some_and(|r| r.contains(mon.monitor)));
        let effects = self.step_state(mon, taskbar, cursor, mode, is_fullscreen, fg, now_ms)?;
        let delay = super::session::throttled_poll_ms(effects.next_poll_ms, self.is_session_idle());
        self.apply_effects(mon, taskbar, cursor, show_battery, now_ms, effects);
        Some(delay)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_state(
        &self,
        mon: MonitorRect,
        taskbar: TaskbarFacts,
        cursor: Option<(i32, i32)>,
        mode: DockVisibility,
        is_fullscreen: bool,
        fg: platform_island::ForegroundFacts,
        now_ms: u64,
    ) -> Option<TickEffects> {
        let mut g = self.state.lock().ok()?;
        let bar = dock_bar_rect(mon, taskbar, g.content_width_dip);
        let edge = dock_edge_strip_rect(mon, taskbar);
        let hit = dock_hit_rect(
            mon,
            taskbar,
            g.machine.state(),
            g.card_open,
            g.content_width_dip,
        );
        let in_edge = cursor.is_some_and(|(x, y)| point_in_area(x, y, edge));
        let in_dock = cursor.is_some_and(|(x, y)| point_in_area(x, y, hit));
        let presence_in = DockPresenceInput {
            enabled: g.enabled,
            safe_mode: g.safe_mode,
            mode,
            is_fullscreen,
            is_foreground_maximized: fg.is_maximized,
            is_foreground_desktop: fg.is_desktop,
            foreground_rect: fg.rect,
            dock_bar_rect: bar,
        };
        let next_state = g.machine.tick(&presence_in, in_edge, in_dock, now_ms);
        let rect_changed = g.last_monitor != Some(mon) || g.last_taskbar != taskbar;
        g.last_monitor = Some(mon);
        g.last_taskbar = taskbar;
        let width_dip = (mon.work_area.width as f64 / mon.scale).round().max(320.0) as u32;
        let payload = DockStatePayload {
            state: next_state,
            input_focused: g.machine.is_input_focused(),
            work_area_width_dip: width_dip,
        };
        let emit_state = (g.last_state.as_ref() != Some(&payload)).then(|| payload.clone());
        g.last_state = Some(payload);

        let hidden_now = next_state == DockVisualState::Hidden;
        let became_hidden = hidden_now && !g.suspended;
        let became_visible = !hidden_now && g.suspended;
        g.suspended = hidden_now;
        if became_hidden {
            // The active-app pill keeps listening for foreground changes while the dock rests.
            if !platform_dock::active_app_wanted() {
                if let Some(mut w) = g.watcher.take() {
                    w.stop();
                }
            }
        } else if became_visible && g.watcher.is_none() {
            g.watcher = Some(platform_dock::WinEventWatcher::start());
        }

        let zone = dock_approach_zone(mon, taskbar, next_state, g.card_open, g.content_width_dip);
        let poll_ms = dock_next_poll_ms(cursor, zone, next_state, g.card_open);
        let approaching = poll_ms == DOCK_POLL_ACTIVE_MS;
        let want_low =
            if !hidden_now && !approaching && !g.card_open && !g.machine.is_input_focused() {
                let since = *g.resting_since_ms.get_or_insert(now_ms);
                now_ms.saturating_sub(since) >= DOCK_TRIM_AFTER_MS
            } else {
                g.resting_since_ms = None;
                false
            };
        let memory_low = (!hidden_now && want_low != g.memory_low).then(|| {
            g.memory_low = want_low;
            want_low
        });

        let dirty = !hidden_now
            && g.watcher
                .as_ref()
                .is_some_and(platform_dock::WinEventWatcher::take_dirty);
        let refresh_windows =
            dirty && now_ms.saturating_sub(g.last_win_refresh_ms) >= WIN_EVENT_DEBOUNCE_MS;
        if refresh_windows {
            g.last_win_refresh_ms = now_ms;
        }
        Some(TickEffects {
            state: next_state,
            work_area_width_dip: width_dip,
            rect_changed,
            became_hidden,
            became_visible,
            refresh_windows,
            emit_state,
            memory_low,
            next_poll_ms: poll_ms,
        })
    }

    fn apply_effects(
        &self,
        mon: MonitorRect,
        taskbar: TaskbarFacts,
        cursor: Option<(i32, i32)>,
        show_battery: bool,
        now_ms: u64,
        effects: TickEffects,
    ) {
        let _ = effects.work_area_width_dip;
        if effects.rect_changed {
            let app = self.app.clone();
            let rect = dock_window_rect(mon, taskbar);
            let _ = self.app.run_on_main_thread(move || {
                if let Some(w) = app.get_webview_window(DOCK_WINDOW) {
                    platform_island::position_topmost(&w, rect);
                }
            });
            self.sync_reserved_space();
        }
        if effects.became_hidden {
            self.set_window_active(false);
        } else if effects.became_visible {
            self.set_window_active(true);
        }
        self.update_click_through(mon, taskbar, cursor, effects.state);
        if let Some(low) = effects.memory_low {
            let app = self.app.clone();
            let _ = self.app.run_on_main_thread(move || {
                if let Some(w) = app.get_webview_window(DOCK_WINDOW) {
                    super::desktop::set_webview_memory_low(&w, low);
                    tracing::info!(low, "dock webview memory level");
                }
            });
        }
        if let Some(payload) = effects.emit_state {
            tracing::info!(state = ?payload.state, "dock state");
            let _ = DockStateChanged(payload).emit(&self.app);
        }
        let battery_changed = show_battery
            && effects.state == DockVisualState::Visible
            && self.poll_battery_if_due(now_ms);
        if effects.refresh_windows || effects.became_visible || battery_changed {
            self.refresh_snapshot(true);
        }
    }

    fn poll_battery_if_due(&self, now_ms: u64) -> bool {
        let due = self.state.lock().ok().is_some_and(|g| {
            g.last_battery_ms
                .is_none_or(|t| now_ms.saturating_sub(t) >= BATTERY_POLL_MS)
        });
        if !due {
            return false;
        }
        let fresh = platform_dock::battery_status();
        let Ok(mut g) = self.state.lock() else {
            return false;
        };
        g.last_battery_ms = Some(now_ms);
        let changed = g.cached_battery != fresh;
        g.cached_battery = fresh;
        changed
    }

    fn set_window_active(&self, active: bool) {
        let app = self.app.clone();
        let dispatched_at = Instant::now();
        let _ = self.app.run_on_main_thread(move || {
            if let Some(w) = app.get_webview_window(DOCK_WINDOW) {
                apply_active(&w, active);
            }
            if active {
                tracing::info!(
                    restore_ms = dispatched_at.elapsed().as_millis() as u64,
                    "dock restore from fullscreen"
                );
            } else {
                tracing::info!("dock suspended for fullscreen");
            }
        });
    }

    fn update_click_through(
        &self,
        mon: MonitorRect,
        taskbar: TaskbarFacts,
        cursor: Option<(i32, i32)>,
        state: DockVisualState,
    ) {
        if state == DockVisualState::Hidden {
            return;
        }
        let Ok(mut g) = self.state.lock() else { return };
        let hit = dock_hit_rect(mon, taskbar, state, g.card_open, g.content_width_dip);
        let inside = cursor.is_some_and(|(x, y)| point_in_area(x, y, hit));
        let ignore = !inside && !g.machine.is_input_focused();
        if g.ignore_dock == Some(ignore) {
            return;
        }
        if let Some(w) = self.app.get_webview_window(DOCK_WINDOW) {
            platform_island::set_click_through(&w, ignore);
            g.ignore_dock = Some(ignore);
        }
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

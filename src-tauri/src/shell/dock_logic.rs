//! Pure logic for the UI-4 bottom dock (ADR-0026):
//! visibility state machine (smart/always/autohide with injected clock), taskbar/work-area geometry,
//! adaptive cursor polling, running-window grouping, pin ordering, and opaque snapshot ID
//! revalidation. Zero OS or Tauri calls.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::icons::stable_hash;
use crate::shell::island::{point_in_area, MonitorRect};
use crate::shell::monitors::Area;
use crate::store::settings::DockVisibility;

/// Bottom dock dimensions in logical DIPs.
pub const DOCK_BAR_THICKNESS_DIP: f64 = 48.0;
pub const DOCK_BOTTOM_GAP_DIP: f64 = 8.0;
pub const DOCK_EDGE_MARGIN_DIP: f64 = 16.0;
pub const DOCK_MAX_WIDTH_DIP: f64 = 960.0;
/// Window height holds the 48 DIP bar + 10 DIP magnification swell + 162 DIP window-list card room.
pub const DOCK_WINDOW_HEIGHT_DIP: f64 = 228.0;
pub const DOCK_THIN_WIDTH_DIP: f64 = 128.0;
pub const DOCK_THIN_HIT_HEIGHT_DIP: f64 = 10.0;
/// Margin around the dock bar (or its edge strip when tucked) that counts as "approaching".
pub const DOCK_APPROACH_MARGIN_DIP: f64 = 120.0;
pub const DOCK_DEFAULT_TASKBAR_REVEAL_DIP: f64 = 48.0;

pub const DOCK_EDGE_REVEAL_MS: u64 = 120;
pub const DOCK_AWAY_HIDE_MS: u64 = 350;
pub const DOCK_POLL_ACTIVE_MS: u64 = 50;
pub const DOCK_POLL_IDLE_MS: u64 = 250;
pub const DOCK_TRIM_AFTER_MS: u64 = 15_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskbarEdge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskbarFacts {
    /// Orbit (or the user) has the taskbar window hidden, so nothing reveals at the screen edge and the dock
    /// can sit flush at the bottom (UI-9a).
    pub is_hidden: bool,
    pub auto_hide: bool,
    pub edge: TaskbarEdge,
    pub rect: Area,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum DockVisualState {
    #[default]
    Hidden,
    Thin,
    Visible,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DockStatePayload {
    pub state: DockVisualState,
    pub input_focused: bool,
    pub work_area_width_dip: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DockBatteryInfo {
    pub percent: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DockWindowEntry {
    /// Opaque snapshot-scoped ID minted by Rust (never a raw HWND or path).
    pub id: String,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DockAppGroup {
    /// Stable pin key (`apps:<slug>` or `exe:<16-hex>`).
    pub key: String,
    pub planet_id: Option<String>,
    pub label: String,
    pub icon_key: Option<String>,
    pub pinned: bool,
    pub running: bool,
    pub active: bool,
    pub windows: Vec<DockWindowEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DockSnapshot {
    pub items: Vec<DockAppGroup>,
    /// Index where unpinned running apps start (for rendering a separator), or null.
    pub separator_index: Option<u32>,
    pub battery: Option<DockBatteryInfo>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DockPresenceInput {
    pub enabled: bool,
    pub safe_mode: bool,
    pub mode: DockVisibility,
    pub is_fullscreen: bool,
    pub is_foreground_maximized: bool,
    pub is_foreground_desktop: bool,
    pub foreground_rect: Option<Area>,
    pub dock_bar_rect: Area,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DockMachine {
    state: DockVisualState,
    summoned: bool,
    input_focused: bool,
    card_open: bool,
    dragging: bool,
    edge_since_ms: Option<u64>,
    away_since_ms: Option<u64>,
}

impl DockMachine {
    pub fn state(&self) -> DockVisualState {
        self.state
    }

    pub fn is_input_focused(&self) -> bool {
        self.input_focused
    }

    pub fn is_holding_open(&self) -> bool {
        self.card_open || self.dragging || self.input_focused
    }

    pub fn set_interaction(&mut self, card_open: bool, dragging: bool) {
        self.card_open = card_open;
        self.dragging = dragging;
        if card_open || dragging {
            self.away_since_ms = None;
        }
    }

    pub fn set_input_focused(&mut self, focused: bool) {
        self.input_focused = focused;
        if focused {
            self.summoned = true;
            self.away_since_ms = None;
        }
    }

    pub fn tick(
        &mut self,
        input: &DockPresenceInput,
        pointer_in_edge: bool,
        pointer_in_dock: bool,
        now_ms: u64,
    ) -> DockVisualState {
        if !input.enabled || input.safe_mode || input.is_fullscreen {
            self.reset_hidden();
            return self.state;
        }
        let should_tuck = should_tuck_by_mode(input);
        if !should_tuck {
            self.summoned = false;
            self.edge_since_ms = None;
            self.away_since_ms = None;
            self.state = DockVisualState::Visible;
            return self.state;
        }
        if self.summoned {
            if pointer_in_dock || pointer_in_edge || self.is_holding_open() {
                self.away_since_ms = None;
            } else {
                let since = *self.away_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= DOCK_AWAY_HIDE_MS {
                    self.summoned = false;
                    self.away_since_ms = None;
                }
            }
        } else if self.is_holding_open() {
            self.summoned = true;
            self.edge_since_ms = None;
        } else if pointer_in_edge {
            let since = *self.edge_since_ms.get_or_insert(now_ms);
            if now_ms.saturating_sub(since) >= DOCK_EDGE_REVEAL_MS {
                self.summoned = true;
                self.edge_since_ms = None;
            }
        } else {
            self.edge_since_ms = None;
        }
        self.state = if self.summoned {
            DockVisualState::Visible
        } else {
            DockVisualState::Thin
        };
        self.state
    }

    fn reset_hidden(&mut self) {
        self.state = DockVisualState::Hidden;
        self.summoned = false;
        self.input_focused = false;
        self.card_open = false;
        self.dragging = false;
        self.edge_since_ms = None;
        self.away_since_ms = None;
    }
}

fn should_tuck_by_mode(input: &DockPresenceInput) -> bool {
    match input.mode {
        DockVisibility::Always => false,
        DockVisibility::Autohide => true,
        DockVisibility::Smart => {
            !input.is_foreground_desktop
                && input.is_foreground_maximized
                && input
                    .foreground_rect
                    .is_some_and(|fg| areas_intersect(fg, input.dock_bar_rect))
        }
    }
}

fn areas_intersect(a: Area, b: Area) -> bool {
    a.width > 0
        && a.height > 0
        && b.width > 0
        && b.height > 0
        && a.x < b.x + b.width
        && a.x + a.width > b.x
        && a.y < b.y + b.height
        && a.y + a.height > b.y
}

fn px(dip: f64, scale: f64) -> i32 {
    (dip * scale).round() as i32
}

/// Computes the extra bottom clearance when the Windows taskbar is set to auto-hide on the bottom
/// edge so the dock sits above the taskbar's reveal height and never overlaps it. A taskbar whose window is
/// hidden reveals nothing, so there is no clearance: the dock sits at the bottom of the work area.
pub fn taskbar_autohide_lift_px(mon: MonitorRect, taskbar: TaskbarFacts) -> i32 {
    let bottom_touches_edge =
        mon.work_area.y + mon.work_area.height >= mon.monitor.y + mon.monitor.height - 2;
    if taskbar.is_hidden
        || !taskbar.auto_hide
        || taskbar.edge != TaskbarEdge::Bottom
        || !bottom_touches_edge
    {
        return 0;
    }
    let measured = taskbar.rect.height;
    let min_px = px(32.0, mon.scale);
    let max_px = px(96.0, mon.scale);
    if measured >= min_px && measured <= max_px {
        measured
    } else {
        px(DOCK_DEFAULT_TASKBAR_REVEAL_DIP, mon.scale)
    }
}

/// Pre-sized transparent window rect anchored at the bottom of `work_area` (never covering the
/// taskbar, lifted above an auto-hidden bottom taskbar, capped inside `work_area`).
pub fn dock_window_rect(mon: MonitorRect, taskbar: TaskbarFacts) -> Area {
    let margin = px(DOCK_EDGE_MARGIN_DIP, mon.scale);
    let max_w = (mon.work_area.width - margin).max(px(160.0, mon.scale));
    let w = px(DOCK_MAX_WIDTH_DIP, mon.scale).min(max_w);
    let h = px(DOCK_WINDOW_HEIGHT_DIP, mon.scale).min(mon.work_area.height.max(1));
    let lift = taskbar_autohide_lift_px(mon, taskbar);
    let bottom = (mon.work_area.y + mon.work_area.height - lift).max(mon.work_area.y + h);
    Area {
        x: mon.work_area.x + (mon.work_area.width - w) / 2,
        y: (bottom - h).max(mon.work_area.y),
        width: w,
        height: h,
    }
}

/// The twelve values of the EWMH property `_NET_WM_STRUT_PARTIAL` that keep maximized windows off a strip
/// at the bottom of the screen: left, right, top, bottom, then the start and end of each side. Only the
/// bottom side is used, and only across the width of the strip (ADR-0034, "always" mode).
pub fn bottom_strut(screen_height: i32, strip: Area) -> [u32; 12] {
    let bottom = (screen_height - strip.y).clamp(0, screen_height.max(0));
    let start = strip.x.max(0);
    let end = (strip.x + strip.width - 1).max(start);
    let mut values = [0u32; 12];
    values[3] = bottom as u32;
    values[10] = start as u32;
    values[11] = end as u32;
    values
}

/// Screen-pixel rect of the visible dock bar (used for smart-mode overlap & hit testing).
pub fn dock_bar_rect(mon: MonitorRect, taskbar: TaskbarFacts, content_width_dip: f64) -> Area {
    let win = dock_window_rect(mon, taskbar);
    let w = px(content_width_dip, mon.scale).clamp(px(140.0, mon.scale), win.width);
    let h = px(DOCK_BAR_THICKNESS_DIP + 12.0, mon.scale).min(win.height);
    let gap = px(DOCK_BOTTOM_GAP_DIP, mon.scale);
    Area {
        x: win.x + (win.width - w) / 2,
        y: (win.y + win.height - gap - h).max(win.y),
        width: w,
        height: h + gap,
    }
}

/// Screen-pixel edge summon strip at the bottom of the dock window when tucked in `Thin` state.
pub fn dock_edge_strip_rect(mon: MonitorRect, taskbar: TaskbarFacts) -> Area {
    let win = dock_window_rect(mon, taskbar);
    let w = px(DOCK_THIN_WIDTH_DIP + 48.0, mon.scale).min(win.width);
    let h = px(DOCK_THIN_HIT_HEIGHT_DIP, mon.scale).max(6);
    Area {
        x: win.x + (win.width - w) / 2,
        y: win.y + win.height - h,
        width: w,
        height: h,
    }
}

/// Active interactive hit region inside the dock window (expands upward when a card is open).
pub fn dock_hit_rect(
    mon: MonitorRect,
    taskbar: TaskbarFacts,
    state: DockVisualState,
    card_open: bool,
    content_width_dip: f64,
) -> Area {
    match state {
        DockVisualState::Hidden => Area::default(),
        DockVisualState::Thin => dock_edge_strip_rect(mon, taskbar),
        DockVisualState::Visible if card_open => dock_window_rect(mon, taskbar),
        DockVisualState::Visible => dock_bar_rect(mon, taskbar, content_width_dip),
    }
}

/// Screen-pixel zone around what the pointer can interact with now: the bar when visible, the
/// edge strip when tucked. A pointer elsewhere along the bottom edge is not approaching.
pub fn dock_approach_zone(
    mon: MonitorRect,
    taskbar: TaskbarFacts,
    state: DockVisualState,
    card_open: bool,
    content_width_dip: f64,
) -> Area {
    let hit = match state {
        DockVisualState::Hidden => return Area::default(),
        DockVisualState::Thin => dock_edge_strip_rect(mon, taskbar),
        DockVisualState::Visible if card_open => dock_window_rect(mon, taskbar),
        DockVisualState::Visible => dock_bar_rect(mon, taskbar, content_width_dip),
    };
    hit.inflated(px(DOCK_APPROACH_MARGIN_DIP, mon.scale))
}

/// Adaptive cursor poll cadence for the bottom dock (50 ms in the approach zone or active, 250 ms
/// idle). `zone` comes from `dock_approach_zone`.
pub fn dock_next_poll_ms(
    cursor: Option<(i32, i32)>,
    zone: Area,
    state: DockVisualState,
    card_open: bool,
) -> u64 {
    if card_open {
        return DOCK_POLL_ACTIVE_MS;
    }
    if state == DockVisualState::Hidden {
        return DOCK_POLL_IDLE_MS;
    }
    if cursor.is_some_and(|(x, y)| point_in_area(x, y, zone)) {
        DOCK_POLL_ACTIVE_MS
    } else {
        DOCK_POLL_IDLE_MS
    }
}

/// Minimal known-app entry from the `apps` provider for matching running windows to planets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownApp {
    pub planet_id: String,
    pub title: String,
    pub icon_key: Option<String>,
    pub match_tokens: Vec<String>,
}

/// What identifies the process and window behind a window handle, beyond the pid. A recycled
/// handle or pid cannot match all of it: the process creation time (FILETIME ticks), the hash of
/// the full image path and the hash of the window class. Only hashes are kept, never names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowFingerprint {
    pub start_time: u64,
    pub image_hash: String,
    pub class_hash: String,
}

impl WindowFingerprint {
    /// A fingerprint with a missing part cannot prove identity.
    pub fn is_complete(&self) -> bool {
        self.start_time != 0 && !self.image_hash.is_empty() && !self.class_hash.is_empty()
    }
}

/// Raw running-window fact collected by `dock_win.rs` (never persisted or logged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawWindowInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub exe_name: String,
    pub exe_hash: String,
    pub fingerprint: WindowFingerprint,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
    pub icon_key: Option<String>,
}

/// Revalidation identity stored exclusively inside Rust (`SnapshotRegistry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowIdentity {
    pub hwnd: isize,
    pub pid: u32,
    pub exe_hash: String,
    pub fingerprint: WindowFingerprint,
}

/// Live window check result returned by the OS layer during action-time revalidation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWindowCheck {
    pub exists: bool,
    pub pid: u32,
    pub exe_hash: String,
    pub fingerprint: WindowFingerprint,
}

/// Mints snapshot-scoped opaque IDs (`win:<gen>-<idx>`) and revalidates them at action time so
/// raw HWNDs never cross IPC and spoofed or stale IDs are rejected.
#[derive(Debug, Default)]
pub struct SnapshotRegistry {
    generation: u64,
    windows: HashMap<String, WindowIdentity>,
    group_windows: HashMap<String, Vec<String>>,
}

impl SnapshotRegistry {
    pub fn next_generation(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.windows.clear();
        self.group_windows.clear();
        self.generation
    }

    pub fn register_window(&mut self, group_key: &str, idx: usize, id: WindowIdentity) -> String {
        let opaque = format!("win:{}-{idx}", self.generation);
        self.windows.insert(opaque.clone(), id);
        self.group_windows
            .entry(group_key.to_owned())
            .or_default()
            .push(opaque.clone());
        opaque
    }

    pub fn window_ids_for_group(&self, group_key: &str) -> Vec<String> {
        self.group_windows
            .get(group_key)
            .cloned()
            .unwrap_or_default()
    }

    /// Resolves and revalidates an opaque window ID against live OS state.
    pub fn resolve_and_validate(
        &self,
        opaque_id: &str,
        probe: impl FnOnce(isize) -> Option<LiveWindowCheck>,
    ) -> Option<WindowIdentity> {
        let recorded = self.windows.get(opaque_id)?;
        let live = probe(recorded.hwnd)?;
        let same = live.exists
            && live.pid == recorded.pid
            && live.exe_hash == recorded.exe_hash
            && recorded.fingerprint.is_complete()
            && live.fingerprint == recorded.fingerprint;
        if same {
            Some(recorded.clone())
        } else {
            None
        }
    }
}

/// Normalized exe pin key (`exe:<16-hex>`), opaque so raw process names are never persisted.
pub fn exe_pin_key(exe_name: &str) -> String {
    format!("exe:{}", stable_hash(&exe_name.to_ascii_lowercase()))
}

fn match_known_app<'a>(exe_name: &str, apps: &'a [KnownApp]) -> Option<&'a KnownApp> {
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name)
        .to_ascii_lowercase();
    if stem.is_empty() {
        return None;
    }
    apps.iter().find(|app| {
        app.match_tokens.iter().any(|tok| tok == &stem)
            || app.title.to_ascii_lowercase().replace(' ', "") == stem.replace(' ', "")
    })
}

fn display_label_from_exe(exe_name: &str) -> String {
    let stem = exe_name
        .strip_suffix(".exe")
        .or_else(|| exe_name.strip_suffix(".EXE"))
        .unwrap_or(exe_name);
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => "App".to_owned(),
    }
}

/// Groups running windows by exe/app, merges with ordered `pins`, mints fresh opaque window IDs,
/// and computes the separator index between pinned and unpinned-running items.
pub fn build_dock_snapshot(
    pins: &[String],
    known_apps: &[KnownApp],
    windows: &[RawWindowInfo],
    show_running: bool,
    battery: Option<DockBatteryInfo>,
    registry: &mut SnapshotRegistry,
) -> DockSnapshot {
    let _gen = registry.next_generation();
    let app_by_id: HashMap<&str, &KnownApp> = known_apps
        .iter()
        .map(|a| (a.planet_id.as_str(), a))
        .collect();

    let mut grouped_order: Vec<String> = Vec::new();
    let mut grouped: HashMap<String, DockAppGroup> = HashMap::new();

    for (idx, win) in windows.iter().enumerate() {
        let matched = match_known_app(&win.exe_name, known_apps);
        let key = matched
            .map(|a| a.planet_id.clone())
            .unwrap_or_else(|| exe_pin_key(&win.exe_name));
        let opaque_id = registry.register_window(
            &key,
            idx,
            WindowIdentity {
                hwnd: win.hwnd,
                pid: win.pid,
                exe_hash: win.exe_hash.clone(),
                fingerprint: win.fingerprint.clone(),
            },
        );
        let entry = grouped.entry(key.clone()).or_insert_with(|| {
            grouped_order.push(key.clone());
            DockAppGroup {
                key: key.clone(),
                planet_id: matched.map(|a| a.planet_id.clone()),
                label: matched
                    .map(|a| a.title.clone())
                    .unwrap_or_else(|| display_label_from_exe(&win.exe_name)),
                icon_key: matched
                    .and_then(|a| a.icon_key.clone())
                    .or_else(|| win.icon_key.clone()),
                pinned: false,
                running: true,
                active: false,
                windows: Vec::new(),
            }
        });
        entry.active |= win.active;
        entry.windows.push(DockWindowEntry {
            id: opaque_id,
            title: win.title.clone(),
            active: win.active,
            minimized: win.minimized,
        });
    }

    let mut items = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for pin_key in pins {
        if !seen_keys.insert(pin_key.clone()) {
            continue;
        }
        if let Some(mut running_group) = grouped.remove(pin_key) {
            running_group.pinned = true;
            items.push(running_group);
        } else if let Some(app) = app_by_id.get(pin_key.as_str()) {
            items.push(DockAppGroup {
                key: pin_key.clone(),
                planet_id: Some(app.planet_id.clone()),
                label: app.title.clone(),
                icon_key: app.icon_key.clone(),
                pinned: true,
                running: false,
                active: false,
                windows: Vec::new(),
            });
        }
    }

    let pinned_count = items.len();
    let mut unpinned_added = 0usize;
    if show_running {
        for key in grouped_order {
            if seen_keys.contains(&key) {
                continue;
            }
            if let Some(group) = grouped.remove(&key) {
                items.push(group);
                unpinned_added += 1;
            }
        }
    }

    let separator_index = (pinned_count > 0 && unpinned_added > 0).then_some(pinned_count as u32);
    DockSnapshot {
        items,
        separator_index,
        battery,
    }
}

#[cfg(test)]
#[path = "dock_logic_tests.rs"]
mod tests;

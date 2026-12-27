//! Pure logic for the UI-3 top island window (ADR-0024, ADR-0025):
//! full interaction state machine (injected clock), visibility/fullscreen/thin-mode rules,
//! DPI-scaled geometry, adaptive cursor poll cadence, and monitor picking. Zero OS or Tauri calls.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::shell::monitors::Area;

/// Spec sizes in logical DIPs (from the PixelPerch study).
pub const ISLAND_IDLE_W: f64 = 148.0;
pub const ISLAND_IDLE_H: f64 = 30.0;
pub const ISLAND_COLLAPSED_W: f64 = 200.0;
pub const ISLAND_COLLAPSED_H: f64 = 34.0;
pub const ISLAND_EXPANDED_W: f64 = 560.0;
pub const ISLAND_EXPANDED_H: f64 = 260.0;
pub const ISLAND_THIN_W: f64 = 120.0;
pub const ISLAND_THIN_H: f64 = 6.0;

pub const HOVER_DWELL_IN_MS: u64 = 250;
pub const HOVER_DWELL_OUT_MS: u64 = 350;
/// Adaptive poll cadence: 50 ms when the pointer is in the approach zone around the pill or the
/// island is active, 250 ms at rest.
pub const POLL_ACTIVE_MS: u64 = 50;
pub const POLL_IDLE_MS: u64 = 250;
/// Margin around the collapsed pill that counts as "approaching". It is sized for a pointer moving
/// about 1000 px/s: one slow poll (250 ms) never skips from outside the zone onto the pill.
pub const APPROACH_MARGIN_DIP: f64 = 120.0;

/// Pure presence decision for the top island.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum IslandPresence {
    #[default]
    Hidden,
    Thin,
    Normal,
}

/// Pure visual state of the top island pill/panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum IslandVisualState {
    #[default]
    Hidden,
    Thin,
    Idle,
    Collapsed,
    Expanded,
}

/// State pushed over `island:state` so the island webview never polls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IslandStatePayload {
    pub presence: IslandPresence,
    pub state: IslandVisualState,
    pub expanded: bool,
    pub input_focused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    pub monitor: Area,
    pub work_area: Area,
    pub scale: f64,
    pub is_primary: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PresenceInput {
    pub enabled: bool,
    pub safe_mode: bool,
    pub foreground_rect: Option<Area>,
    pub monitor_rect: Area,
    pub is_fullscreen_state: bool,
    pub is_foreground_maximized: bool,
    pub is_foreground_desktop: bool,
}

/// Pure fullscreen and thin-mode presence decision.
pub fn decide_presence(input: &PresenceInput) -> IslandPresence {
    if !input.enabled || input.safe_mode || input.is_fullscreen_state {
        return IslandPresence::Hidden;
    }
    if !input.is_foreground_desktop {
        if let Some(fg) = input.foreground_rect {
            if fg.contains(input.monitor_rect) && !input.is_foreground_maximized {
                return IslandPresence::Hidden;
            }
        }
    }
    if input.is_foreground_maximized {
        return IslandPresence::Thin;
    }
    IslandPresence::Normal
}

fn px(dip: f64, scale: f64) -> i32 {
    (dip * scale).round() as i32
}

/// Pre-sized transparent window rect for the top island (`560x260` DIP, centered at `monitor.y`).
/// Never resized on hover expand; CSS transforms animate inside it.
pub fn island_window_rect(monitor: Area, scale: f64) -> Area {
    let w = px(ISLAND_EXPANDED_W, scale).min(monitor.width.max(1));
    let h = px(ISLAND_EXPANDED_H, scale).min(monitor.height.max(1));
    Area {
        x: monitor.x + (monitor.width - w) / 2,
        y: monitor.y,
        width: w,
        height: h,
    }
}

/// Screen-pixel hit region for the island pill/panel in its current state.
pub fn island_hit_rect(monitor: Area, scale: f64, state: IslandVisualState) -> Area {
    let (w_dip, h_dip) = match state {
        IslandVisualState::Hidden => return Area::default(),
        IslandVisualState::Expanded => (ISLAND_EXPANDED_W, ISLAND_EXPANDED_H),
        IslandVisualState::Thin => (ISLAND_THIN_W, ISLAND_THIN_H.max(12.0)),
        IslandVisualState::Collapsed => (ISLAND_COLLAPSED_W, ISLAND_COLLAPSED_H),
        IslandVisualState::Idle => (ISLAND_IDLE_W, ISLAND_IDLE_H),
    };
    let w = px(w_dip, scale).min(monitor.width.max(1));
    let h = px(h_dip, scale).min(monitor.height.max(1));
    Area {
        x: monitor.x + (monitor.width - w) / 2,
        y: monitor.y,
        width: w,
        height: h,
    }
}

/// Screen-pixel zone around the collapsed pill. Only a pointer inside it speeds up the poll and
/// keeps the island's memory level normal; the rest of the screen, including the whole top edge,
/// does not (SEC-1 follow-up, M10b).
pub fn island_approach_zone(monitor: Area, scale: f64) -> Area {
    island_hit_rect(monitor, scale, IslandVisualState::Collapsed)
        .inflated(px(APPROACH_MARGIN_DIP, scale))
}

/// Adaptive cursor poll interval: fast when the pointer is in the approach zone or the island is
/// active, slow (4 Hz) when the pointer is anywhere else so resting CPU stays well under 1%.
pub fn next_poll_ms(cursor: Option<(i32, i32)>, mon: MonitorRect, state: IslandVisualState) -> u64 {
    if matches!(
        state,
        IslandVisualState::Collapsed | IslandVisualState::Expanded
    ) {
        return POLL_ACTIVE_MS;
    }
    let zone = island_approach_zone(mon.monitor, mon.scale);
    if cursor.is_some_and(|(x, y)| point_in_area(x, y, zone)) {
        POLL_ACTIVE_MS
    } else {
        POLL_IDLE_MS
    }
}

pub fn point_in_area(x: i32, y: i32, area: Area) -> bool {
    area.width > 0
        && area.height > 0
        && x >= area.x
        && x < area.x + area.width
        && y >= area.y
        && y < area.y + area.height
}

/// Picks the monitor containing `cursor`, falling back to primary or first monitor.
pub fn pick_monitor_for_cursor(
    cursor: Option<(i32, i32)>,
    monitors: &[MonitorRect],
) -> Option<MonitorRect> {
    if let Some((cx, cy)) = cursor {
        if let Some(found) = monitors.iter().find(|m| point_in_area(cx, cy, m.monitor)) {
            return Some(*found);
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .copied()
}

/// Pure island interaction state machine with injected monotonic clock (`now_ms`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct IslandMachine {
    presence: IslandPresence,
    expanded: bool,
    hovering: bool,
    input_focused: bool,
    reenter_required: bool,
    enter_since_ms: Option<u64>,
    leave_since_ms: Option<u64>,
}

impl IslandMachine {
    pub fn visual_state(&self) -> IslandVisualState {
        match self.presence {
            IslandPresence::Hidden => IslandVisualState::Hidden,
            IslandPresence::Thin if self.expanded => IslandVisualState::Expanded,
            IslandPresence::Thin => IslandVisualState::Thin,
            IslandPresence::Normal if self.expanded => IslandVisualState::Expanded,
            IslandPresence::Normal if self.hovering => IslandVisualState::Collapsed,
            IslandPresence::Normal => IslandVisualState::Idle,
        }
    }

    pub fn payload(&self) -> IslandStatePayload {
        IslandStatePayload {
            presence: self.presence,
            state: self.visual_state(),
            expanded: self.expanded && self.presence != IslandPresence::Hidden,
            input_focused: self.input_focused && self.expanded,
        }
    }

    pub fn is_input_focused(&self) -> bool {
        self.input_focused
    }

    pub fn tick(
        &mut self,
        presence: IslandPresence,
        inside: bool,
        now_ms: u64,
    ) -> IslandVisualState {
        self.presence = presence;
        if presence == IslandPresence::Hidden {
            self.reset_hidden();
            return self.visual_state();
        }
        if !inside {
            self.reenter_required = false;
        }
        self.hovering = inside && !self.reenter_required;
        if self.hovering {
            self.leave_since_ms = None;
            if !self.expanded {
                let since = *self.enter_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= HOVER_DWELL_IN_MS {
                    self.expanded = true;
                }
            }
        } else {
            self.enter_since_ms = None;
            if self.expanded && !self.input_focused {
                let since = *self.leave_since_ms.get_or_insert(now_ms);
                if now_ms.saturating_sub(since) >= HOVER_DWELL_OUT_MS {
                    self.expanded = false;
                    self.leave_since_ms = None;
                }
            }
        }
        self.visual_state()
    }

    /// Click on pill: expands if collapsed/idle/thin.
    pub fn expand_click(&mut self) -> IslandVisualState {
        if self.presence == IslandPresence::Hidden {
            return IslandVisualState::Hidden;
        }
        self.expanded = true;
        self.reenter_required = false;
        self.enter_since_ms = None;
        self.leave_since_ms = None;
        self.visual_state()
    }

    /// Global island hotkey: toggles expanded + keyboard-focused state.
    /// Returns `true` when transitioning into focused input mode, `false` when collapsing.
    pub fn toggle_hotkey(&mut self) -> bool {
        if self.presence == IslandPresence::Hidden {
            return false;
        }
        if self.expanded {
            self.collapse(false);
            false
        } else {
            self.expanded = true;
            self.input_focused = true;
            self.reenter_required = false;
            self.enter_since_ms = None;
            self.leave_since_ms = None;
            true
        }
    }

    /// User clicked into a text input (Search, Notes, Todo): keeps open until Esc/collapse.
    pub fn focus_input(&mut self) -> bool {
        if self.presence == IslandPresence::Hidden {
            return false;
        }
        self.expanded = true;
        self.input_focused = true;
        self.leave_since_ms = None;
        true
    }

    /// Collapses immediately (Esc or explicit close). Requires pointer exit before hover re-opens.
    pub fn collapse(&mut self, pointer_inside: bool) -> IslandVisualState {
        self.expanded = false;
        self.input_focused = false;
        self.hovering = false;
        self.reenter_required = pointer_inside;
        self.enter_since_ms = None;
        self.leave_since_ms = None;
        self.visual_state()
    }

    fn reset_hidden(&mut self) {
        self.expanded = false;
        self.hovering = false;
        self.input_focused = false;
        self.reenter_required = false;
        self.enter_since_ms = None;
        self.leave_since_ms = None;
    }
}

/// UI-4 Step 0: after this long resting (idle/thin pill, pointer away), the island webview is asked
/// to use less memory (`MemoryUsageTargetLevel::Low`). It stays visible, so the pill keeps drawing.
pub const ISLAND_TRIM_AFTER_MS: u64 = 15_000;

/// Pure low-memory decision with an injected clock. `approaching` is true while the pointer is in
/// the approach zone around the pill, so the level returns to normal before the dwell expands the island.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MemoryTrim {
    resting_since_ms: Option<u64>,
    low: bool,
}

impl MemoryTrim {
    pub fn is_low(&self) -> bool {
        self.low
    }

    /// Returns `Some(low)` only when the requested level changes.
    pub fn step(
        &mut self,
        state: IslandVisualState,
        approaching: bool,
        now_ms: u64,
    ) -> Option<bool> {
        let resting =
            matches!(state, IslandVisualState::Idle | IslandVisualState::Thin) && !approaching;
        let want_low = if resting {
            let since = *self.resting_since_ms.get_or_insert(now_ms);
            now_ms.saturating_sub(since) >= ISLAND_TRIM_AFTER_MS
        } else {
            self.resting_since_ms = None;
            false
        };
        (want_low != self.low).then(|| {
            self.low = want_low;
            want_low
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MON_1080: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    const WORK_BOTTOM: Area = Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1032,
    };

    #[test]
    fn presence_hides_in_safe_mode_disabled_or_fullscreen_and_thins_when_maximized() {
        let base = PresenceInput {
            enabled: true,
            safe_mode: false,
            foreground_rect: Some(Area {
                x: 100,
                y: 100,
                width: 800,
                height: 600,
            }),
            monitor_rect: MON_1080,
            is_fullscreen_state: false,
            is_foreground_maximized: false,
            is_foreground_desktop: false,
        };
        assert_eq!(decide_presence(&base), IslandPresence::Normal);
        assert_eq!(
            decide_presence(&PresenceInput {
                safe_mode: true,
                ..base
            }),
            IslandPresence::Hidden
        );
        assert_eq!(
            decide_presence(&PresenceInput {
                enabled: false,
                ..base
            }),
            IslandPresence::Hidden
        );
        assert_eq!(
            decide_presence(&PresenceInput {
                is_fullscreen_state: true,
                ..base
            }),
            IslandPresence::Hidden
        );
        assert_eq!(
            decide_presence(&PresenceInput {
                foreground_rect: Some(MON_1080),
                ..base
            }),
            IslandPresence::Hidden
        );
        assert_eq!(
            decide_presence(&PresenceInput {
                foreground_rect: Some(MON_1080),
                is_foreground_desktop: true,
                ..base
            }),
            IslandPresence::Normal
        );
        assert_eq!(
            decide_presence(&PresenceInput {
                foreground_rect: Some(WORK_BOTTOM),
                is_foreground_maximized: true,
                ..base
            }),
            IslandPresence::Thin
        );
    }

    #[test]
    fn machine_transitions_idle_collapsed_expanded_and_handles_boundary_jitter() {
        let mut m = IslandMachine::default();
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 0),
            IslandVisualState::Idle
        );
        // Entering immediately transitions Idle -> Collapsed; expands at 250ms.
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 100),
            IslandVisualState::Collapsed
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 349),
            IslandVisualState::Collapsed
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 350),
            IslandVisualState::Expanded
        );

        // Pointer jitter outside for 200ms (< 350ms) and back inside stays Expanded.
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 400),
            IslandVisualState::Expanded
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 600),
            IslandVisualState::Expanded
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 650),
            IslandVisualState::Expanded
        );

        // Staying outside >= 350ms collapses back to Idle.
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 700),
            IslandVisualState::Expanded
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 1049),
            IslandVisualState::Expanded
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 1050),
            IslandVisualState::Idle
        );
    }

    #[test]
    fn collapse_blocks_oscillation_until_pointer_leaves_and_reenters() {
        let mut m = IslandMachine::default();
        m.tick(IslandPresence::Normal, true, 0);
        m.tick(IslandPresence::Normal, true, 250);
        assert_eq!(m.visual_state(), IslandVisualState::Expanded);

        // Esc while pointer is still inside collapses and requires re-entry.
        assert_eq!(m.collapse(true), IslandVisualState::Idle);
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 600),
            IslandVisualState::Idle
        );
        // Leaving clears the latch; re-entering expands after 250ms again.
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 700),
            IslandVisualState::Idle
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 800),
            IslandVisualState::Collapsed
        );
        assert_eq!(
            m.tick(IslandPresence::Normal, true, 1050),
            IslandVisualState::Expanded
        );
    }

    #[test]
    fn hotkey_and_text_focus_hold_island_open_until_collapsed_or_fullscreen() {
        let mut m = IslandMachine::default();
        m.tick(IslandPresence::Normal, false, 0);
        assert!(m.toggle_hotkey());
        assert_eq!(m.visual_state(), IslandVisualState::Expanded);
        assert!(m.is_input_focused());

        // Pointer outside does not collapse while typing.
        assert_eq!(
            m.tick(IslandPresence::Normal, false, 5000),
            IslandVisualState::Expanded
        );

        // Second hotkey collapses and clears focus.
        assert!(!m.toggle_hotkey());
        assert_eq!(m.visual_state(), IslandVisualState::Idle);
        assert!(!m.is_input_focused());

        // Focus input holds open, fullscreen forces hidden & clears focus.
        assert!(m.focus_input());
        assert_eq!(
            m.tick(IslandPresence::Hidden, false, 6000),
            IslandVisualState::Hidden
        );
        assert!(!m.is_input_focused());
    }

    fn mon_125() -> MonitorRect {
        MonitorRect {
            monitor: MON_1080,
            work_area: WORK_BOTTOM,
            scale: 1.25,
            is_primary: true,
        }
    }

    #[test]
    fn adaptive_poll_is_fast_only_near_the_pill_or_when_expanded() {
        let mon = mon_125();
        let slow = |c: (i32, i32)| next_poll_ms(Some(c), mon, IslandVisualState::Idle);
        // Far from the pill: screen centre, bottom, and the top edge corners and thirds.
        for far in [
            (960, 800),
            (960, 540),
            (5, 5),
            (1915, 5),
            (400, 3),
            (1500, 3),
            (5, 700),
        ] {
            assert_eq!(slow(far), POLL_IDLE_MS, "{far:?}");
        }
        // On and just around the pill (centre x = 960).
        for near in [(960, 5), (960, 40), (900, 60), (1020, 100), (960, 190)] {
            assert_eq!(slow(near), POLL_ACTIVE_MS, "{near:?}");
        }
        assert_eq!(
            next_poll_ms(Some((960, 800)), mon, IslandVisualState::Expanded),
            POLL_ACTIVE_MS
        );
        assert_eq!(
            next_poll_ms(None, mon, IslandVisualState::Idle),
            POLL_IDLE_MS
        );
    }

    #[test]
    fn a_pointer_sweeping_the_whole_top_edge_is_only_near_inside_the_zone() {
        let mon = mon_125();
        let zone = island_approach_zone(mon.monitor, mon.scale);
        let fast: Vec<i32> = (0..1920)
            .step_by(8)
            .filter(|x| next_poll_ms(Some((*x, 2)), mon, IslandVisualState::Idle) == POLL_ACTIVE_MS)
            .collect();
        assert!(!fast.is_empty());
        assert!(fast
            .iter()
            .all(|x| *x >= zone.x && *x < zone.x + zone.width));
        // The zone is a small share of the screen width (pill 250 px + 2 x 150 px margin).
        assert!(zone.width <= 1920 / 3, "zone is {} px wide", zone.width);
        assert_eq!(zone.y, -150);
    }

    #[test]
    fn the_zone_follows_the_monitor_origin_and_scale() {
        let second = Area {
            x: 1920,
            y: 0,
            width: 2560,
            height: 1440,
        };
        let zone = island_approach_zone(second, 1.5);
        let centre = second.x + second.width / 2;
        assert_eq!(zone.x + zone.width / 2, centre);
    }

    #[test]
    fn island_rects_and_multi_monitor_scale_across_dpi() {
        for (scale, exp_w, exp_h) in [
            (1.0, 560, 260),
            (1.25, 700, 325),
            (1.5, 840, 390),
            (2.0, 1120, 520),
        ] {
            let isl = island_window_rect(MON_1080, scale);
            assert_eq!((isl.width, isl.height, isl.y), (exp_w, exp_h, 0));
            assert_eq!(isl.x, (1920 - exp_w) / 2);
        }
        let thin = island_hit_rect(MON_1080, 1.0, IslandVisualState::Thin);
        assert_eq!(thin.width, 120);
        let idle = island_hit_rect(MON_1080, 1.0, IslandVisualState::Idle);
        assert_eq!((idle.width, idle.height), (148, 30));

        let m1 = MonitorRect {
            monitor: MON_1080,
            work_area: WORK_BOTTOM,
            scale: 1.0,
            is_primary: true,
        };
        let m2 = MonitorRect {
            monitor: Area {
                x: 1920,
                y: 0,
                width: 2560,
                height: 1440,
            },
            work_area: Area {
                x: 1920,
                y: 0,
                width: 2560,
                height: 1392,
            },
            scale: 1.5,
            is_primary: false,
        };
        assert_eq!(
            pick_monitor_for_cursor(Some((2100, 300)), &[m1, m2]),
            Some(m2)
        );
        assert_eq!(pick_monitor_for_cursor(None, &[m2, m1]), Some(m1));
    }

    #[test]
    fn memory_trim_goes_low_after_resting_and_back_on_approach_or_expand() {
        let mut t = MemoryTrim::default();
        let after = ISLAND_TRIM_AFTER_MS;
        assert_eq!(t.step(IslandVisualState::Idle, false, 0), None);
        assert_eq!(t.step(IslandVisualState::Idle, false, after - 1), None);
        assert_eq!(t.step(IslandVisualState::Idle, false, after), Some(true));
        assert!(t.is_low());
        // Repeated resting ticks emit nothing.
        assert_eq!(t.step(IslandVisualState::Thin, false, 40_000), None);
        // Approaching the band restores normal at once, and the resting clock restarts.
        assert_eq!(t.step(IslandVisualState::Idle, true, 41_000), Some(false));
        assert_eq!(t.step(IslandVisualState::Idle, false, 42_000), None);
        assert_eq!(
            t.step(IslandVisualState::Idle, false, 42_000 + after),
            Some(true)
        );
        assert_eq!(
            t.step(IslandVisualState::Expanded, false, 60_000),
            Some(false)
        );
        // Hidden (fullscreen) is handled by suspend, not by the trim.
        assert_eq!(t.step(IslandVisualState::Hidden, false, 61_000), None);
        assert_eq!(t.step(IslandVisualState::Hidden, false, 90_000), None);
    }
}

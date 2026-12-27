//! The shell state machine (the project plan §1.5). Pure: no window, no thread, and the clock is injected.
//! `runtime` feeds it inputs and carries out the resulting state.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use super::WindowMode;

/// A held hotkey repeats. Presses closer together than this count as one.
pub const TOGGLE_DEBOUNCE: Duration = Duration::from_millis(200);
/// While the window is being raised, focus moves between the window and its webview, and a stale
/// focus loss can still arrive. The runtime checks the real foreground window again after this.
pub const RAISE_GRACE: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ShellState {
    /// Bottom-most, never activated, mouse only. In floating mode: a normal window without focus.
    Resting,
    /// Raised and focused. The only state with keyboard navigation.
    Overlay,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The frontend drew its first frame.
    Ready,
    ToggleHotkey,
    /// Click on empty orbit space, or a second launch of the app.
    Raise,
    /// Esc.
    Dismiss,
    /// A planet's action ran.
    Activated,
    FocusGained,
    FocusLost,
    Hide,
    /// Tray, or safe mode. Works before `Ready`, so a broken webview cannot keep the window away.
    Show,
}

pub trait Clock: Send {
    fn now(&self) -> Instant;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

#[derive(Debug)]
pub struct Machine<C> {
    clock: C,
    mode: WindowMode,
    state: ShellState,
    ready: bool,
    /// State to enter once the first frame is there.
    on_ready: Option<ShellState>,
    last_toggle: Option<Instant>,
    raised_at: Option<Instant>,
}

impl<C: Clock> Machine<C> {
    /// Starts hidden: the window appears only when its first frame is ready.
    pub fn new(mode: WindowMode, clock: C) -> Self {
        Self {
            clock,
            mode,
            state: ShellState::Hidden,
            ready: false,
            on_ready: None,
            last_toggle: None,
            raised_at: None,
        }
    }

    pub fn state(&self) -> ShellState {
        self.state
    }

    pub fn mode(&self) -> WindowMode {
        self.mode
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// Changes the window mode. Moving from a floating window into a desktop layer drops an open
    /// overlay back to resting, matching a fresh start in desktop mode (FIX-1, ADR-0039 addendum).
    pub fn set_mode(&mut self, mode: WindowMode) {
        let was_floating = self.mode == WindowMode::Floating;
        self.mode = mode;
        if was_floating && mode != WindowMode::Floating && self.state == ShellState::Overlay {
            self.state = ShellState::Resting;
            self.raised_at = None;
        }
    }

    /// Refreshes the raise grace timestamp when an explicit raise arrives while already in Overlay
    /// (for example a second launch in floating mode before focus-loss observation ran).
    pub fn refresh_raise(&mut self) {
        if self.state == ShellState::Overlay {
            self.raised_at = Some(self.clock.now());
        }
    }

    /// Returns the new state, or `None` when nothing changes.
    pub fn handle(&mut self, input: Input) -> Option<ShellState> {
        if input == Input::ToggleHotkey && !self.accept_toggle() {
            return None;
        }
        let next = if self.is_waiting() && !matches!(input, Input::Ready | Input::Show) {
            self.remember_for_ready(input);
            self.state
        } else {
            self.next(input)
        };
        if input == Input::Ready {
            self.ready = true;
        }
        if next == self.state {
            return None;
        }
        if next == ShellState::Overlay {
            self.raised_at = Some(self.clock.now());
        }
        self.state = next;
        Some(next)
    }

    /// Nothing was shown yet, because the first frame is missing.
    fn is_waiting(&self) -> bool {
        !self.ready && self.state == ShellState::Hidden
    }

    fn remember_for_ready(&mut self, input: Input) {
        match input {
            Input::ToggleHotkey | Input::Raise => self.on_ready = Some(ShellState::Overlay),
            Input::Hide => self.on_ready = Some(ShellState::Hidden),
            _ => {}
        }
    }

    fn next(&mut self, input: Input) -> ShellState {
        use ShellState::{Hidden, Overlay, Resting};
        let is_floating = self.mode == WindowMode::Floating;
        let shown = if is_floating { Overlay } else { Resting };
        match (input, self.state) {
            (Input::Ready, Hidden) if !self.ready => self.on_ready.take().unwrap_or(shown),
            (Input::ToggleHotkey, Overlay) => Resting,
            (Input::ToggleHotkey | Input::Raise, _) => Overlay,
            (Input::Show, Hidden) => shown,
            (Input::Hide, _) => Hidden,
            // A floating window has nothing to go back to: it stays a normal, focused window.
            (Input::Dismiss | Input::Activated, Overlay) if !is_floating => Resting,
            (Input::FocusLost, Overlay) if !self.is_being_raised() => Resting,
            (Input::FocusGained, Resting) if is_floating => Overlay,
            (_, state) => state,
        }
    }

    fn accept_toggle(&mut self) -> bool {
        let now = self.clock.now();
        let is_repeat = self
            .last_toggle
            .is_some_and(|last| now.duration_since(last) < TOGGLE_DEBOUNCE);
        self.last_toggle = Some(now);
        !is_repeat
    }

    fn is_being_raised(&self) -> bool {
        self.raised_at
            .is_some_and(|at| self.clock.now().duration_since(at) < RAISE_GRACE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use ShellState::{Hidden, Overlay, Resting};

    #[derive(Clone)]
    struct ManualClock(Arc<Mutex<Instant>>);

    impl ManualClock {
        fn advance(&self, by: Duration) {
            *self.0.lock().unwrap() += by;
        }
    }

    impl Clock for ManualClock {
        fn now(&self) -> Instant {
            *self.0.lock().unwrap()
        }
    }

    const LONG: Duration = Duration::from_secs(5);

    fn new_machine(mode: WindowMode) -> (Machine<ManualClock>, ManualClock) {
        let clock = ManualClock(Arc::new(Mutex::new(Instant::now())));
        (Machine::new(mode, clock.clone()), clock)
    }

    fn ready(mode: WindowMode) -> (Machine<ManualClock>, ManualClock) {
        let (mut machine, clock) = new_machine(mode);
        machine.handle(Input::Ready);
        clock.advance(LONG);
        (machine, clock)
    }

    #[test]
    fn the_window_stays_hidden_until_the_first_frame() {
        let (mut machine, _) = new_machine(WindowMode::DesktopBottom);
        assert_eq!(machine.state(), Hidden);
        assert_eq!(machine.handle(Input::FocusGained), None);
        assert_eq!(machine.handle(Input::Ready), Some(Resting));

        let (mut floating, _) = new_machine(WindowMode::Floating);
        assert_eq!(floating.handle(Input::Ready), Some(Overlay));
    }

    #[test]
    fn inputs_before_the_first_frame_decide_the_first_state() {
        for (input, expected) in [
            (Input::ToggleHotkey, Some(Overlay)),
            (Input::Raise, Some(Overlay)),
            (Input::Hide, None),
        ] {
            let (mut machine, _) = new_machine(WindowMode::DesktopBottom);
            assert_eq!(machine.handle(input), None);
            assert_eq!(machine.handle(Input::Ready), expected, "{input:?}");
        }
    }

    #[test]
    fn show_works_without_a_first_frame_and_a_late_one_changes_nothing() {
        let (mut machine, _) = new_machine(WindowMode::Floating);
        assert_eq!(machine.handle(Input::Show), Some(Overlay));
        assert_eq!(machine.handle(Input::Ready), None);
    }

    #[test]
    fn a_reloaded_frontend_does_not_show_a_hidden_window() {
        let (mut machine, _) = ready(WindowMode::DesktopBottom);
        machine.handle(Input::Hide);
        assert_eq!(machine.handle(Input::Ready), None);
        assert_eq!(machine.state(), Hidden);
    }

    #[test]
    fn the_hotkey_toggles_and_brings_back_a_hidden_window() {
        let (mut machine, clock) = ready(WindowMode::DesktopBottom);
        for expected in [Overlay, Resting, Overlay] {
            assert_eq!(machine.handle(Input::ToggleHotkey), Some(expected));
            clock.advance(LONG);
        }
        machine.handle(Input::Hide);
        assert_eq!(machine.handle(Input::ToggleHotkey), Some(Overlay));
    }

    #[test]
    fn a_held_hotkey_counts_once() {
        let (mut machine, clock) = ready(WindowMode::DesktopBottom);
        assert_eq!(machine.handle(Input::ToggleHotkey), Some(Overlay));
        for _ in 0..10 {
            clock.advance(TOGGLE_DEBOUNCE / 4);
            assert_eq!(machine.handle(Input::ToggleHotkey), None);
        }
        clock.advance(TOGGLE_DEBOUNCE);
        assert_eq!(machine.handle(Input::ToggleHotkey), Some(Resting));
    }

    #[test]
    fn esc_blur_and_activation_return_to_resting() {
        for input in [Input::Dismiss, Input::FocusLost, Input::Activated] {
            let (mut machine, clock) = ready(WindowMode::DesktopBottom);
            machine.handle(Input::Raise);
            clock.advance(LONG);
            assert_eq!(machine.handle(input), Some(Resting), "{input:?}");
            assert_eq!(machine.handle(input), None, "{input:?}");
        }
    }

    #[test]
    fn a_focus_loss_while_raising_is_ignored_until_the_grace_time_is_over() {
        let (mut machine, clock) = ready(WindowMode::DesktopBottom);
        machine.handle(Input::ToggleHotkey);
        clock.advance(RAISE_GRACE / 2);
        assert_eq!(machine.handle(Input::FocusLost), None);
        clock.advance(RAISE_GRACE);
        assert_eq!(machine.handle(Input::FocusLost), Some(Resting));
    }

    #[test]
    fn focus_never_raises_a_desktop_window() {
        let (mut machine, _) = ready(WindowMode::DesktopBottom);
        assert_eq!(machine.handle(Input::FocusGained), None);
        assert_eq!(machine.state(), Resting);
    }

    #[test]
    fn a_floating_window_follows_its_focus_and_ignores_esc() {
        let (mut machine, _) = ready(WindowMode::Floating);
        assert_eq!(machine.handle(Input::Dismiss), None);
        assert_eq!(machine.handle(Input::Activated), None);
        assert_eq!(machine.handle(Input::FocusLost), Some(Resting));
        assert_eq!(machine.handle(Input::FocusGained), Some(Overlay));
    }

    #[test]
    fn the_tray_hides_and_shows_from_every_state() {
        let (mut machine, clock) = ready(WindowMode::DesktopBottom);
        assert_eq!(machine.handle(Input::Show), None);
        assert_eq!(machine.handle(Input::Hide), Some(Hidden));
        assert_eq!(machine.handle(Input::FocusLost), None);
        assert_eq!(machine.handle(Input::Dismiss), None);
        assert_eq!(machine.handle(Input::Show), Some(Resting));
        machine.handle(Input::Raise);
        clock.advance(LONG);
        assert_eq!(machine.handle(Input::Hide), Some(Hidden));
    }

    #[test]
    fn safe_mode_can_switch_a_desktop_window_to_floating() {
        let (mut machine, _) = ready(WindowMode::DesktopBottom);
        machine.set_mode(WindowMode::Floating);
        assert_eq!(machine.handle(Input::Raise), Some(Overlay));
        assert_eq!(machine.handle(Input::Dismiss), None);
    }

    #[test]
    fn switching_from_floating_to_desktop_drops_overlay_to_resting() {
        let (mut machine, _) = ready(WindowMode::Floating);
        assert_eq!(machine.state(), Overlay);
        machine.set_mode(WindowMode::DesktopBottom);
        assert_eq!(machine.mode(), WindowMode::DesktopBottom);
        assert_eq!(machine.state(), Resting);
    }
}

//! Policy for a locked or sleeping session (ADR-0031): nobody can use the island or the dock, so
//! their hover polls slow down instead of running at 20 Hz for nothing. Pure, so it is tested
//! without a desktop.

use super::controller::DesktopEvent;

/// What logind says about the session on Linux (M12a-2): the same three facts that Windows session
/// notifications give. Kept apart from the bus code so it is tested with a fake source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSignal {
    /// `PrepareForSleep(true)` before the computer sleeps, `PrepareForSleep(false)` after it woke.
    PrepareForSleep(bool),
    Lock,
    Unlock,
}

pub fn desktop_event(signal: SessionSignal) -> DesktopEvent {
    match signal {
        SessionSignal::PrepareForSleep(true) => DesktopEvent::Suspending,
        SessionSignal::PrepareForSleep(false) => DesktopEvent::Resumed,
        SessionSignal::Lock => DesktopEvent::SessionLocked,
        SessionSignal::Unlock => DesktopEvent::SessionUnlocked,
    }
}

/// A blocking stream of session signals. `None` ends the stream (the bus went away).
pub trait SignalSource {
    fn next_signal(&mut self) -> Option<SessionSignal>;
}

/// Forwards every signal of `source` as a desktop event until the source ends.
pub fn pump(source: &mut impl SignalSource, emit: impl Fn(DesktopEvent)) {
    while let Some(signal) = source.next_signal() {
        emit(desktop_event(signal));
    }
}

/// While locked or asleep, a poll is not more frequent than this.
pub const IDLE_POLL_MS: u64 = 2_000;

/// The wait until the next poll: the wanted one, or at least [`IDLE_POLL_MS`] when the session
/// is idle. The poll that follows an unlock or a resume is one idle wait away at most, and it
/// re-reads the monitors, the taskbar and the foreground window.
pub fn throttled_poll_ms(wanted_ms: u64, is_session_idle: bool) -> u64 {
    if is_session_idle {
        wanted_ms.max(IDLE_POLL_MS)
    } else {
        wanted_ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<SessionSignal>);

    impl SignalSource for Fake {
        fn next_signal(&mut self) -> Option<SessionSignal> {
            (!self.0.is_empty()).then(|| self.0.remove(0))
        }
    }

    #[test]
    fn logind_signals_become_the_desktop_events_windows_sends() {
        use std::cell::RefCell;
        let seen = RefCell::new(Vec::new());
        let mut source = Fake(vec![
            SessionSignal::Lock,
            SessionSignal::Unlock,
            SessionSignal::PrepareForSleep(true),
            SessionSignal::PrepareForSleep(false),
        ]);
        pump(&mut source, |event| seen.borrow_mut().push(event));
        assert_eq!(
            seen.into_inner(),
            vec![
                DesktopEvent::SessionLocked,
                DesktopEvent::SessionUnlocked,
                DesktopEvent::Suspending,
                DesktopEvent::Resumed,
            ]
        );
    }

    #[test]
    fn an_active_session_polls_as_wanted() {
        assert_eq!(throttled_poll_ms(50, false), 50);
        assert_eq!(throttled_poll_ms(1_000, false), 1_000);
    }

    #[test]
    fn a_locked_or_sleeping_session_polls_slowly() {
        assert_eq!(throttled_poll_ms(50, true), IDLE_POLL_MS);
        assert_eq!(throttled_poll_ms(500, true), IDLE_POLL_MS);
    }

    #[test]
    fn a_poll_that_was_slow_already_is_not_made_faster() {
        assert_eq!(throttled_poll_ms(5_000, true), 5_000);
    }
}

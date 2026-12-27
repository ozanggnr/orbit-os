//! "Exit Orbit OS" (UI-8b, ADR-0039): the two-step confirmation and the shutdown order.
//!
//! The IPC commands `app_exit_request` and `app_exit_confirm` (main window and island only) hand out a
//! one-time token that is valid for [`TOKEN_TTL`]; `confirm` runs [`run_exit`]. Other quit paths (tray, closing a
//! normal window, `--quit`, the exit hotkey) call [`run_exit`] directly: they are deliberate actions that
//! do not come from a webview. The gate holds no clock: callers pass `now`, so every rule is tested
//! without sleeping.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

pub const TOKEN_TTL: Duration = Duration::from_secs(5);
/// Requests closer together than this are refused, so a script cannot spin on the command.
pub const MIN_REQUEST_GAP: Duration = Duration::from_secs(1);
/// The global hotkey that exits without the two steps. A chord this long is not pressed by accident.
pub const EXIT_HOTKEY: &str = "Ctrl+Alt+Shift+Q";

/// What a request or a confirmation came to. Refusals are values so the UI can say what happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ExitOutcome {
    NeedsConfirm { token: String },
    Exiting,
    RateLimited,
    Expired,
    Invalid,
}

#[derive(Debug)]
struct Pending {
    token: String,
    window: String,
    issued: Instant,
}

#[derive(Debug, Default)]
pub struct ExitGate {
    pending: Option<Pending>,
    last_request: Option<Instant>,
}

/// 128 random bits as hex. A failing system random source refuses the request instead of weakening the token.
fn new_token() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl ExitGate {
    pub fn request(&mut self, window: &str, now: Instant) -> ExitOutcome {
        let is_too_soon = self
            .last_request
            .is_some_and(|last| now.saturating_duration_since(last) < MIN_REQUEST_GAP);
        if is_too_soon {
            return ExitOutcome::RateLimited;
        }
        self.last_request = Some(now);
        let Some(token) = new_token() else {
            return ExitOutcome::Invalid;
        };
        self.pending = Some(Pending {
            token: token.clone(),
            window: window.to_owned(),
            issued: now,
        });
        ExitOutcome::NeedsConfirm { token }
    }

    /// A token that matches is spent whatever the verdict (expired, wrong window), so it cannot be tried
    /// again. A token that does not match changes nothing. Returns `Exiting` when the app may end now.
    pub fn confirm(&mut self, token: &str, window: &str, now: Instant) -> ExitOutcome {
        if !self.pending.as_ref().is_some_and(|p| p.token == token) {
            return ExitOutcome::Invalid;
        }
        let Some(pending) = self.pending.take() else {
            return ExitOutcome::Invalid;
        };
        if pending.window != window {
            return ExitOutcome::Invalid;
        }
        if now.saturating_duration_since(pending.issued) > TOKEN_TTL {
            return ExitOutcome::Expired;
        }
        ExitOutcome::Exiting
    }
}

/// The managed state behind the two commands. `run` is the real shutdown (`platform::quit`), set at startup so
/// the commands stay generic over the Tauri runtime.
pub struct ExitService {
    gate: Mutex<ExitGate>,
    run: Box<dyn Fn() + Send + Sync>,
}

impl ExitService {
    pub fn new(run: Box<dyn Fn() + Send + Sync>) -> Self {
        Self {
            gate: Mutex::new(ExitGate::default()),
            run,
        }
    }

    /// Starts the shutdown. Does not return in the real app.
    pub fn run_now(&self) {
        (self.run)();
    }

    fn gate(&self) -> MutexGuard<'_, ExitGate> {
        self.gate.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn request(&self, window: &str, now: Instant) -> ExitOutcome {
        self.gate().request(window, now)
    }

    pub fn confirm(&self, token: &str, window: &str, now: Instant) -> ExitOutcome {
        self.gate().confirm(token, window, now)
    }
}

/// The parts of a shutdown. Each step runs even when an earlier one found nothing to do (safe mode, the
/// watchdog, or a disabled island or dock). Real code: `platform::TauriExit`.
pub trait ExitSteps {
    /// Before everything else: if any later step hangs, the process still ends.
    fn arm_watchdog(&self);
    /// Then, so a hang later on can never leave the owner without a taskbar.
    fn restore_taskbar(&self);
    fn unregister_hotkeys(&self);
    fn close_windows(&self);
    fn checkpoint_database(&self);
    /// Providers, timers and background threads.
    fn stop_services(&self);
    /// Ends the process with code 0.
    fn finish(&self);
}

pub fn run_exit(steps: &dyn ExitSteps) {
    steps.arm_watchdog();
    steps.restore_taskbar();
    steps.unregister_hotkeys();
    steps.close_windows();
    steps.checkpoint_database();
    steps.stop_services();
    steps.finish();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const MAIN: &str = "main";
    const ISLAND: &str = "island";

    fn token_of(outcome: ExitOutcome) -> String {
        match outcome {
            ExitOutcome::NeedsConfirm { token } => token,
            other => panic!("expected a token, got {other:?}"),
        }
    }

    #[test]
    fn a_request_and_a_confirmation_from_the_same_window_exit() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(ISLAND, now));
        assert_eq!(token.len(), 32);
        assert_eq!(gate.confirm(&token, ISLAND, now), ExitOutcome::Exiting);
    }

    #[test]
    fn a_token_works_once() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(MAIN, now));
        assert_eq!(gate.confirm(&token, MAIN, now), ExitOutcome::Exiting);
        assert_eq!(gate.confirm(&token, MAIN, now), ExitOutcome::Invalid);
    }

    #[test]
    fn a_token_expires_after_five_seconds() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(MAIN, now));
        let late = now + TOKEN_TTL + Duration::from_millis(1);
        assert_eq!(gate.confirm(&token, MAIN, late), ExitOutcome::Expired);
        // Spent: a second try, even with a fresh clock, is refused.
        assert_eq!(gate.confirm(&token, MAIN, now), ExitOutcome::Invalid);
    }

    #[test]
    fn a_token_at_exactly_five_seconds_still_counts() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(MAIN, now));
        assert_eq!(
            gate.confirm(&token, MAIN, now + TOKEN_TTL),
            ExitOutcome::Exiting
        );
    }

    #[test]
    fn another_window_cannot_use_the_token() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(ISLAND, now));
        assert_eq!(gate.confirm(&token, MAIN, now), ExitOutcome::Invalid);
        // The token is spent by the wrong window as well.
        assert_eq!(gate.confirm(&token, ISLAND, now), ExitOutcome::Invalid);
    }

    #[test]
    fn a_wrong_token_changes_nothing() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(MAIN, now));
        assert_eq!(gate.confirm("nope", MAIN, now), ExitOutcome::Invalid);
        assert_eq!(gate.confirm(&token, MAIN, now), ExitOutcome::Exiting);
    }

    #[test]
    fn a_newer_request_replaces_the_older_token() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        let first = token_of(gate.request(MAIN, now));
        let later = now + MIN_REQUEST_GAP;
        let second = token_of(gate.request(MAIN, later));
        assert_ne!(first, second);
        assert_eq!(gate.confirm(&first, MAIN, later), ExitOutcome::Invalid);
        assert_eq!(gate.confirm(&second, MAIN, later), ExitOutcome::Exiting);
    }

    #[test]
    fn requests_in_quick_succession_are_rate_limited() {
        let mut gate = ExitGate::default();
        let now = Instant::now();
        token_of(gate.request(MAIN, now));
        assert_eq!(
            gate.request(MAIN, now + Duration::from_millis(100)),
            ExitOutcome::RateLimited
        );
        assert!(matches!(
            gate.request(MAIN, now + MIN_REQUEST_GAP),
            ExitOutcome::NeedsConfirm { .. }
        ));
    }

    #[test]
    fn a_confirmation_without_a_request_is_invalid() {
        let mut gate = ExitGate::default();
        assert_eq!(
            gate.confirm("anything", MAIN, Instant::now()),
            ExitOutcome::Invalid
        );
    }

    #[derive(Default)]
    struct Recorder(RefCell<Vec<&'static str>>);

    impl Recorder {
        fn note(&self, step: &'static str) {
            self.0.borrow_mut().push(step);
        }
    }

    impl ExitSteps for Recorder {
        fn arm_watchdog(&self) {
            self.note("watchdog");
        }
        fn restore_taskbar(&self) {
            self.note("taskbar");
        }
        fn unregister_hotkeys(&self) {
            self.note("hotkeys");
        }
        fn close_windows(&self) {
            self.note("windows");
        }
        fn checkpoint_database(&self) {
            self.note("database");
        }
        fn stop_services(&self) {
            self.note("services");
        }
        fn finish(&self) {
            self.note("exit");
        }
    }

    #[test]
    fn the_shutdown_runs_in_the_documented_order() {
        let steps = Recorder::default();
        run_exit(&steps);
        assert_eq!(
            *steps.0.borrow(),
            ["watchdog", "taskbar", "hotkeys", "windows", "database", "services", "exit"]
        );
    }
}

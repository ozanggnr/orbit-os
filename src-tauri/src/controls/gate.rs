//! Confirmation tokens for the power actions of the island's Quick Controls tab (ADR-0035).
//!
//! Lock and sleep run on a single click. Sign out, restart and shut down take two steps: `request` hands out a
//! one-time token that is valid for [`TOKEN_TTL`], `confirm` executes. A token is bound to the action and to
//! the window that asked, it works once, and at most one power action runs per [`MIN_GAP`]. The gate holds no
//! clock of its own: callers pass `now`, so every rule is tested without sleeping.

use std::time::{Duration, Instant};

use super::PowerAction;

pub const TOKEN_TTL: Duration = Duration::from_secs(5);
pub const MIN_GAP: Duration = Duration::from_secs(10);

/// Why the gate refused. The texts of the IPC errors are fixed elsewhere; nothing here is shown to a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateError {
    /// The caller is not the window the token was issued to.
    WrongWindow,
    /// No such token: never issued, already used, replaced by a newer one, or the action is not two-step.
    Unknown,
    /// The token was issued more than [`TOKEN_TTL`] ago.
    Expired,
    /// Another power action ran less than [`MIN_GAP`] ago.
    RateLimited,
}

/// What `request` decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requested {
    /// The action may run now (lock, sleep). The caller executes it and calls [`PowerGate::mark_ran`].
    RunNow,
    /// The action needs a second step with this token.
    Confirm(String),
}

#[derive(Debug)]
struct Pending {
    token: String,
    action: PowerAction,
    window: String,
    issued: Instant,
}

#[derive(Debug, Default)]
pub struct PowerGate {
    pending: Option<Pending>,
    last_ran: Option<Instant>,
}

/// 128 random bits as hex. A failing system random source refuses the request instead of weakening the token.
fn new_token() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl PowerGate {
    fn rate_limited(&self, now: Instant) -> bool {
        self.last_ran
            .is_some_and(|ran| now.saturating_duration_since(ran) < MIN_GAP)
    }

    pub fn request(
        &mut self,
        action: PowerAction,
        window: &str,
        now: Instant,
    ) -> Result<Requested, GateError> {
        if self.rate_limited(now) {
            return Err(GateError::RateLimited);
        }
        if !action.needs_confirmation() {
            return Ok(Requested::RunNow);
        }
        let token = new_token().ok_or(GateError::Unknown)?;
        self.pending = Some(Pending {
            token: token.clone(),
            action,
            window: window.to_owned(),
            issued: now,
        });
        Ok(Requested::Confirm(token))
    }

    /// Checks the token and returns the action to run. A token that matches is spent whatever the verdict
    /// (expired, wrong window), so it cannot be tried again. A token that does not match changes nothing.
    pub fn confirm(
        &mut self,
        token: &str,
        window: &str,
        now: Instant,
    ) -> Result<PowerAction, GateError> {
        let matches = self.pending.as_ref().is_some_and(|p| p.token == token);
        if !matches {
            return Err(GateError::Unknown);
        }
        let pending = self.pending.take().ok_or(GateError::Unknown)?;
        if pending.window != window {
            return Err(GateError::WrongWindow);
        }
        if now.saturating_duration_since(pending.issued) > TOKEN_TTL {
            return Err(GateError::Expired);
        }
        if self.rate_limited(now) {
            return Err(GateError::RateLimited);
        }
        Ok(pending.action)
    }

    /// Records that an action ran, which starts the quiet period. Returns the earlier mark so a failed action
    /// can put it back with [`PowerGate::restore_ran`].
    pub fn mark_ran(&mut self, now: Instant) -> Option<Instant> {
        self.last_ran.replace(now)
    }

    pub fn restore_ran(&mut self, earlier: Option<Instant>) {
        self.last_ran = earlier;
    }

    /// Drops an open token, for example when the island collapses.
    pub fn cancel(&mut self) {
        self.pending = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISLAND: &str = "island";

    fn token_of(requested: Result<Requested, GateError>) -> String {
        match requested {
            Ok(Requested::Confirm(token)) => token,
            other => panic!("expected a token, got {other:?}"),
        }
    }

    #[test]
    fn lock_and_sleep_run_without_a_token() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        assert_eq!(
            gate.request(PowerAction::Lock, ISLAND, now),
            Ok(Requested::RunNow)
        );
        assert_eq!(
            gate.request(PowerAction::Sleep, ISLAND, now),
            Ok(Requested::RunNow)
        );
    }

    #[test]
    fn the_three_destructive_actions_need_a_token() {
        let now = Instant::now();
        for action in [
            PowerAction::SignOut,
            PowerAction::Restart,
            PowerAction::ShutDown,
        ] {
            let mut gate = PowerGate::default();
            let token = token_of(gate.request(action, ISLAND, now));
            assert_eq!(token.len(), 32);
            assert_eq!(gate.confirm(&token, ISLAND, now), Ok(action));
        }
    }

    #[test]
    fn a_token_works_once() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        assert_eq!(gate.confirm(&token, ISLAND, now), Ok(PowerAction::Restart));
        assert_eq!(gate.confirm(&token, ISLAND, now), Err(GateError::Unknown));
    }

    #[test]
    fn a_token_expires_after_five_seconds() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::ShutDown, ISLAND, now));
        let late = now + TOKEN_TTL + Duration::from_millis(1);
        assert_eq!(gate.confirm(&token, ISLAND, late), Err(GateError::Expired));
        // An expired token is spent too.
        assert_eq!(gate.confirm(&token, ISLAND, now), Err(GateError::Unknown));
    }

    #[test]
    fn a_token_at_exactly_five_seconds_still_counts() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::SignOut, ISLAND, now));
        assert_eq!(
            gate.confirm(&token, ISLAND, now + TOKEN_TTL),
            Ok(PowerAction::SignOut)
        );
    }

    #[test]
    fn another_window_cannot_use_the_token() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        assert_eq!(
            gate.confirm(&token, "main", now),
            Err(GateError::WrongWindow)
        );
        // The attempt spent it: the right window cannot use it afterwards either.
        assert_eq!(gate.confirm(&token, ISLAND, now), Err(GateError::Unknown));
    }

    #[test]
    fn a_wrong_token_changes_nothing() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        assert_eq!(
            gate.confirm("00000000000000000000000000000000", ISLAND, now),
            Err(GateError::Unknown)
        );
        assert_eq!(gate.confirm(&token, ISLAND, now), Ok(PowerAction::Restart));
    }

    #[test]
    fn a_newer_request_replaces_the_older_token() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let first = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        let second = token_of(gate.request(PowerAction::ShutDown, ISLAND, now));
        assert_ne!(first, second);
        assert_eq!(gate.confirm(&first, ISLAND, now), Err(GateError::Unknown));
        assert_eq!(
            gate.confirm(&second, ISLAND, now),
            Ok(PowerAction::ShutDown)
        );
    }

    #[test]
    fn one_action_per_ten_seconds() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        gate.mark_ran(now);
        let soon = now + Duration::from_secs(9);
        assert_eq!(
            gate.request(PowerAction::Lock, ISLAND, soon),
            Err(GateError::RateLimited)
        );
        assert_eq!(
            gate.request(PowerAction::Restart, ISLAND, soon),
            Err(GateError::RateLimited)
        );
        let later = now + MIN_GAP;
        assert_eq!(
            gate.request(PowerAction::Lock, ISLAND, later),
            Ok(Requested::RunNow)
        );
    }

    #[test]
    fn the_quiet_period_also_stops_a_token_issued_before_it() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        gate.mark_ran(now + Duration::from_secs(1));
        assert_eq!(
            gate.confirm(&token, ISLAND, now + Duration::from_secs(2)),
            Err(GateError::RateLimited)
        );
    }

    #[test]
    fn cancel_drops_the_token() {
        let mut gate = PowerGate::default();
        let now = Instant::now();
        let token = token_of(gate.request(PowerAction::Restart, ISLAND, now));
        gate.cancel();
        assert_eq!(gate.confirm(&token, ISLAND, now), Err(GateError::Unknown));
    }
}

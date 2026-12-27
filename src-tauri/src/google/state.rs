//! Pure Google account state machine, backoff policy, and wire-safe snapshots (M9, ADR-0027).
//!
//! Zero tokens, client secrets, authorization codes, or raw URLs appear in any wire type here.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Minimum backoff delay on transient network / 5xx errors (15 seconds).
pub const BASE_BACKOFF_MS: u64 = 15_000;
/// Maximum backoff delay (30 minutes).
pub const MAX_BACKOFF_MS: u64 = 30 * 60 * 1_000;
/// Regular refresh cadence while visible (15 minutes).
pub const REFRESH_INTERVAL_MS: u64 = 15 * 60 * 1_000;
/// Cache stale-after threshold (30 minutes).
pub const STALE_AFTER_MS: i64 = 30 * 60 * 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum GoogleAccountState {
    NotConfigured,
    Disconnected,
    Connecting,
    Connected,
    ReauthNeeded,
    Error,
}

/// Closed, sanitized error classification. Raw Google responses never cross IPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum GoogleErrorKind {
    AccessDenied,
    Timeout,
    PortInUse,
    Network,
    Server,
    RateLimited,
    InvalidGrant,
    /// Google refused the client id or secret.
    InvalidClient,
    /// The Google Calendar API is not enabled in the user's project.
    ApiNotEnabledCalendar,
    /// The Google Tasks API is not enabled in the user's project.
    ApiNotEnabledTasks,
    BrowserFailed,
    Cancelled,
    KeychainUnavailable,
    /// Disconnect purged everything it could, but the credential store refused to delete the
    /// refresh token. The account stays marked for cleanup until a later Disconnect succeeds.
    KeychainCleanupFailed,
    InvalidResponse,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleCalendarInfo {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
    pub primary: bool,
}

/// Wire-safe calendar event metadata. Holds NO raw URLs (Join runs via `planet_activate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleEventItem {
    pub id: String,
    pub planet_id: String,
    pub calendar_id: String,
    pub calendar_name: String,
    pub title: String,
    pub location: Option<String>,
    pub all_day: bool,
    /// ISO `YYYY-MM-DD` for all-day events, or local start epoch ms for timed events.
    pub start_date: Option<String>,
    /// For an all-day event: the first day it no longer covers (exclusive, as iCalendar and Google write it).
    /// `None` means one day. Always later than `start_date` when present.
    pub end_date: Option<String>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub starts_at: Option<f64>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub ends_at: Option<f64>,
    pub declined: bool,
    pub joinable: bool,
    /// The feed named a time zone that could not be resolved; the time shown is a guess in the viewer's zone.
    pub time_zone_unknown: bool,
}

/// Wire-safe read-only Google Task item. Holds NO raw URLs (open runs via `planet_activate`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTaskItem {
    pub id: String,
    pub planet_id: String,
    pub list_id: String,
    pub list_title: String,
    pub title: String,
    pub due: Option<String>,
    pub notes: Option<String>,
    pub done: bool,
    pub openable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleStatusSnapshot {
    pub state: GoogleAccountState,
    pub error: Option<GoogleErrorKind>,
    pub account_label: Option<String>,
    pub calendars: Vec<GoogleCalendarInfo>,
    pub selected_calendar_ids: Vec<String>,
    pub show_declined: bool,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_updated_ms: Option<f64>,
    pub stale: bool,
    /// Google granted the Tasks write scope. Read from the token answer, never assumed.
    pub tasks_write_granted: bool,
    /// The user turned on "Allow editing tasks". Writing needs this and `tasks_write_granted`.
    pub task_editing: bool,
}

/// One Google task list (UI-7b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTaskList {
    pub id: String,
    pub title: String,
}

/// One task of a Google task list, as the Tasks tab shows it (UI-7b).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleTaskRow {
    pub id: String,
    pub list_id: String,
    pub title: String,
    pub notes: Option<String>,
    /// Due day, `YYYY-MM-DD`. Google keeps no time of day for tasks.
    pub due: Option<String>,
    pub done: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleDataSnapshot {
    pub events: Vec<GoogleEventItem>,
    pub tasks: Vec<GoogleTaskItem>,
    #[specta(type = Option<specta_typescript::Number>)]
    pub last_updated_ms: Option<f64>,
    pub stale: bool,
}

/// The client the user saved, as the page may see it. The secret is never part of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GoogleClientInfo {
    pub client_id: Option<String>,
    pub has_secret: bool,
    pub source: super::config::ClientSource,
}

/// Allows at most `max` attempts in any `window_ms`. Used for connect attempts, so a script or a stuck
/// button cannot open the browser in a loop.
#[derive(Debug, Default)]
pub struct AttemptLimiter {
    attempts: Vec<i64>,
}

impl AttemptLimiter {
    pub const MAX: usize = 5;
    pub const WINDOW_MS: i64 = 60_000;

    pub fn allow(&mut self, now_ms: i64) -> bool {
        self.attempts
            .retain(|t| now_ms.saturating_sub(*t) < Self::WINDOW_MS);
        if self.attempts.len() >= Self::MAX {
            return false;
        }
        self.attempts.push(now_ms);
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateEvent {
    StartConnect,
    CancelConnect,
    ConnectSucceeded,
    ConnectFailed(GoogleErrorKind),
    InvalidGrant,
    RefreshSucceeded,
    RefreshFailed(GoogleErrorKind),
    Disconnect,
    DisconnectFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountMachine {
    pub state: GoogleAccountState,
    pub error: Option<GoogleErrorKind>,
}

impl AccountMachine {
    pub fn initial(configured: bool, has_refresh_token: bool) -> Self {
        let state = if !configured {
            GoogleAccountState::NotConfigured
        } else if has_refresh_token {
            GoogleAccountState::Connected
        } else {
            GoogleAccountState::Disconnected
        };
        Self { state, error: None }
    }

    pub fn transition(self, event: StateEvent) -> Self {
        if self.state == GoogleAccountState::NotConfigured {
            return self;
        }
        match event {
            StateEvent::StartConnect => Self {
                state: GoogleAccountState::Connecting,
                error: None,
            },
            StateEvent::CancelConnect => Self {
                state: GoogleAccountState::Disconnected,
                error: None,
            },
            StateEvent::ConnectSucceeded | StateEvent::RefreshSucceeded => Self {
                state: GoogleAccountState::Connected,
                error: None,
            },
            StateEvent::ConnectFailed(GoogleErrorKind::Cancelled) => Self {
                state: GoogleAccountState::Disconnected,
                error: None,
            },
            StateEvent::ConnectFailed(kind) => Self {
                state: GoogleAccountState::Error,
                error: Some(kind),
            },
            StateEvent::InvalidGrant => Self {
                state: GoogleAccountState::ReauthNeeded,
                error: Some(GoogleErrorKind::InvalidGrant),
            },
            StateEvent::RefreshFailed(kind) => {
                // Keep Connected when transient network/server errors hit; cache becomes stale.
                let next_state = if self.state == GoogleAccountState::Connected {
                    GoogleAccountState::Connected
                } else {
                    GoogleAccountState::Error
                };
                Self {
                    state: next_state,
                    error: Some(kind),
                }
            }
            StateEvent::Disconnect => Self {
                state: GoogleAccountState::Disconnected,
                error: None,
            },
            StateEvent::DisconnectFailed => Self {
                state: GoogleAccountState::Error,
                error: Some(GoogleErrorKind::KeychainCleanupFailed),
            },
        }
    }
}

/// Computes exponential backoff with deterministic jitter (0..=25%) and optional `Retry-After`.
pub fn compute_backoff_ms(attempt: u32, retry_after_secs: Option<u64>, jitter_byte: u8) -> u64 {
    let shift = attempt.saturating_sub(1).min(8);
    let exp = BASE_BACKOFF_MS
        .saturating_mul(1u64 << shift)
        .min(MAX_BACKOFF_MS);
    let retry_ms = retry_after_secs
        .map(|s| s.saturating_mul(1_000))
        .unwrap_or(0);
    let base = exp.max(retry_ms).min(MAX_BACKOFF_MS);
    let jitter_pct = u64::from(jitter_byte) % 26;
    base.saturating_add(base.saturating_mul(jitter_pct) / 100)
        .min(MAX_BACKOFF_MS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_covers_every_lifecycle_transition() {
        let unconfigured = AccountMachine::initial(false, false);
        assert_eq!(unconfigured.state, GoogleAccountState::NotConfigured);
        assert_eq!(
            unconfigured.transition(StateEvent::StartConnect).state,
            GoogleAccountState::NotConfigured
        );

        let mut m = AccountMachine::initial(true, false);
        assert_eq!(m.state, GoogleAccountState::Disconnected);

        m = m.transition(StateEvent::StartConnect);
        assert_eq!(m.state, GoogleAccountState::Connecting);

        m = m.transition(StateEvent::CancelConnect);
        assert_eq!(m.state, GoogleAccountState::Disconnected);

        m = m.transition(StateEvent::StartConnect);
        m = m.transition(StateEvent::ConnectFailed(GoogleErrorKind::AccessDenied));
        assert_eq!(m.state, GoogleAccountState::Error);
        assert_eq!(m.error, Some(GoogleErrorKind::AccessDenied));

        m = m.transition(StateEvent::StartConnect);
        m = m.transition(StateEvent::ConnectSucceeded);
        assert_eq!(m.state, GoogleAccountState::Connected);
        assert_eq!(m.error, None);

        // Network error while connected keeps Connected (stale cache), clears on recovery.
        m = m.transition(StateEvent::RefreshFailed(GoogleErrorKind::Network));
        assert_eq!(m.state, GoogleAccountState::Connected);
        assert_eq!(m.error, Some(GoogleErrorKind::Network));
        m = m.transition(StateEvent::RefreshSucceeded);
        assert_eq!(m.error, None);

        // Revoked token transitions cleanly to ReauthNeeded.
        m = m.transition(StateEvent::InvalidGrant);
        assert_eq!(m.state, GoogleAccountState::ReauthNeeded);
        assert_eq!(m.error, Some(GoogleErrorKind::InvalidGrant));

        // Disconnect resets cleanly.
        m = m.transition(StateEvent::Disconnect);
        assert_eq!(m.state, GoogleAccountState::Disconnected);
        assert_eq!(m.error, None);

        // A failed credential delete is an error state, never a silent disconnect.
        m = m.transition(StateEvent::DisconnectFailed);
        assert_eq!(m.state, GoogleAccountState::Error);
        assert_eq!(m.error, Some(GoogleErrorKind::KeychainCleanupFailed));
    }

    #[test]
    fn connect_attempts_are_limited_per_minute() {
        let mut limiter = AttemptLimiter::default();
        for n in 0..AttemptLimiter::MAX as i64 {
            assert!(limiter.allow(1_000 + n));
        }
        assert!(!limiter.allow(2_000));
        assert!(limiter.allow(1_000 + AttemptLimiter::WINDOW_MS + 5));
    }

    #[test]
    fn backoff_grows_exponentially_honors_retry_after_and_caps() {
        let a1 = compute_backoff_ms(1, None, 0);
        let a2 = compute_backoff_ms(2, None, 0);
        let a3 = compute_backoff_ms(3, None, 0);
        assert_eq!(a1, BASE_BACKOFF_MS);
        assert_eq!(a2, BASE_BACKOFF_MS * 2);
        assert_eq!(a3, BASE_BACKOFF_MS * 4);

        let with_jitter = compute_backoff_ms(1, None, 20);
        assert_eq!(with_jitter, BASE_BACKOFF_MS + BASE_BACKOFF_MS * 20 / 100);

        let with_retry = compute_backoff_ms(1, Some(120), 0);
        assert_eq!(with_retry, 120_000);

        let capped = compute_backoff_ms(20, Some(99_999), 25);
        assert_eq!(capped, MAX_BACKOFF_MS);
    }
}

//! What to do when a window's WebView2 process fails (ADR-0031). Pure policy: the caller passes
//! the time in, and acts on the answer.
//!
//! - **Island and dock** are optional. A failure recreates only that window, after a backoff. Three
//!   failures of the same window within a minute turn that window off for the rest of the session,
//!   with a single notice. None of this counts toward the whole-app crash loop, so a broken island
//!   can never push the app into safe mode.
//! - **Main** is the app. A failed renderer is reloaded; if the browser process itself exited, the
//!   window is recreated. Every main failure counts toward the crash loop, and the third within a
//!   minute asks for safe mode.

use std::collections::VecDeque;

/// Failures inside this window of time count together.
pub const FAILURE_WINDOW_MS: u64 = 60_000;
/// This many failures of one window inside [`FAILURE_WINDOW_MS`] is "too many".
pub const FAILURE_LIMIT: usize = 3;
/// First wait before recreating an auxiliary window; it doubles with each failure.
pub const BACKOFF_BASE_MS: u64 = 250;
/// The backoff never exceeds this.
pub const BACKOFF_MAX_MS: u64 = 4_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchedWindow {
    Main,
    Island,
    Dock,
}

/// The WebView2 failure, reduced to what the policy needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The page's renderer process ended or stopped responding. The browser process is fine.
    Renderer,
    /// The browser process of the webview ended. Nothing in that webview works any more.
    Browser,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Reload the page in the same window (main only).
    Reload,
    /// Close and build the window again after `after_ms`.
    Recreate { after_ms: u64 },
    /// Leave this auxiliary window off for the session. `notify` is true exactly once.
    Disable { notify: bool },
    /// Main failed too often: enter safe mode (reason: crash loop).
    SafeMode,
    /// The window is already off for this session.
    Ignore,
}

/// The answer for one failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    pub action: Action,
    /// True for main failures: the caller also counts it in the boot file.
    pub counts_toward_crash_loop: bool,
}

#[derive(Debug, Default)]
struct History {
    failures_ms: VecDeque<u64>,
    is_disabled: bool,
}

impl History {
    /// Records a failure and returns how many are inside the window, this one included.
    fn record(&mut self, now_ms: u64) -> usize {
        while self
            .failures_ms
            .front()
            .is_some_and(|&at| now_ms.saturating_sub(at) >= FAILURE_WINDOW_MS)
        {
            self.failures_ms.pop_front();
        }
        self.failures_ms.push_back(now_ms);
        self.failures_ms.len()
    }
}

#[derive(Debug, Default)]
pub struct Watchdog {
    main: History,
    island: History,
    dock: History,
}

fn backoff_ms(failures: usize) -> u64 {
    let doublings = u32::try_from(failures.saturating_sub(1))
        .unwrap_or(u32::MAX)
        .min(16);
    BACKOFF_BASE_MS
        .saturating_mul(1_u64 << doublings)
        .min(BACKOFF_MAX_MS)
}

impl Watchdog {
    pub fn on_failure(&mut self, window: WatchedWindow, failure: Failure, now_ms: u64) -> Verdict {
        match window {
            WatchedWindow::Main => self.main_failed(failure, now_ms),
            WatchedWindow::Island => Self::auxiliary_failed(&mut self.island, now_ms),
            WatchedWindow::Dock => Self::auxiliary_failed(&mut self.dock, now_ms),
        }
    }

    /// True once an auxiliary window was switched off. The session keeps it off.
    pub fn is_disabled(&self, window: WatchedWindow) -> bool {
        match window {
            WatchedWindow::Main => false,
            WatchedWindow::Island => self.island.is_disabled,
            WatchedWindow::Dock => self.dock.is_disabled,
        }
    }

    fn main_failed(&mut self, failure: Failure, now_ms: u64) -> Verdict {
        let count = self.main.record(now_ms);
        let action = if count >= FAILURE_LIMIT {
            Action::SafeMode
        } else if failure == Failure::Browser {
            Action::Recreate { after_ms: 0 }
        } else {
            Action::Reload
        };
        Verdict {
            action,
            counts_toward_crash_loop: true,
        }
    }

    fn auxiliary_failed(history: &mut History, now_ms: u64) -> Verdict {
        let action = if history.is_disabled {
            Action::Ignore
        } else {
            let count = history.record(now_ms);
            if count >= FAILURE_LIMIT {
                history.is_disabled = true;
                Action::Disable { notify: true }
            } else {
                Action::Recreate {
                    after_ms: backoff_ms(count),
                }
            }
        };
        Verdict {
            action,
            counts_toward_crash_loop: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use Failure::{Browser, Renderer};
    use WatchedWindow::{Dock, Island, Main};

    fn action(dog: &mut Watchdog, window: WatchedWindow, failure: Failure, at: u64) -> Action {
        dog.on_failure(window, failure, at).action
    }

    #[test]
    fn an_island_failure_recreates_only_the_island_with_a_growing_backoff() {
        let mut dog = Watchdog::default();
        assert_eq!(
            action(&mut dog, Island, Renderer, 0),
            Action::Recreate { after_ms: 250 }
        );
        assert_eq!(
            action(&mut dog, Island, Browser, 1_000),
            Action::Recreate { after_ms: 500 }
        );
        assert!(!dog.is_disabled(Island));
        assert!(!dog.is_disabled(Dock));
        assert!(!dog.is_disabled(Main));
    }

    #[test]
    fn three_failures_in_a_minute_turn_the_window_off_with_one_notice() {
        let mut dog = Watchdog::default();
        action(&mut dog, Dock, Renderer, 0);
        action(&mut dog, Dock, Renderer, 10_000);
        assert_eq!(
            action(&mut dog, Dock, Renderer, 59_999),
            Action::Disable { notify: true }
        );
        assert!(dog.is_disabled(Dock));
        // Later failures are ignored: no second notice, no recreation.
        assert_eq!(action(&mut dog, Dock, Renderer, 60_500), Action::Ignore);
        assert_eq!(action(&mut dog, Dock, Browser, 400_000), Action::Ignore);
        // The island is not affected by the dock.
        assert_eq!(
            action(&mut dog, Island, Renderer, 60_000),
            Action::Recreate { after_ms: 250 }
        );
    }

    #[test]
    fn failures_older_than_a_minute_do_not_add_up() {
        let mut dog = Watchdog::default();
        action(&mut dog, Island, Renderer, 0);
        action(&mut dog, Island, Renderer, 30_000);
        // The first one is exactly 60 s old and drops out.
        assert_eq!(
            action(&mut dog, Island, Renderer, 60_000),
            Action::Recreate { after_ms: 500 }
        );
        assert!(!dog.is_disabled(Island));
    }

    #[test]
    fn the_backoff_has_a_ceiling() {
        assert_eq!(backoff_ms(1), 250);
        assert_eq!(backoff_ms(2), 500);
        assert_eq!(backoff_ms(5), 4_000);
        assert_eq!(backoff_ms(500), 4_000);
        assert_eq!(backoff_ms(0), 250);
    }

    #[test]
    fn auxiliary_failures_never_count_toward_the_crash_loop() {
        let mut dog = Watchdog::default();
        for at in [0, 1, 2, 3, 4] {
            assert!(
                !dog.on_failure(Island, Renderer, at)
                    .counts_toward_crash_loop
            );
            assert!(!dog.on_failure(Dock, Browser, at).counts_toward_crash_loop);
        }
    }

    #[test]
    fn auxiliary_failures_never_lead_to_safe_mode() {
        let mut dog = Watchdog::default();
        for at in 0..20 {
            assert_ne!(
                action(&mut dog, Island, Renderer, at * 100),
                Action::SafeMode
            );
            assert_ne!(action(&mut dog, Dock, Browser, at * 100), Action::SafeMode);
        }
    }

    #[test]
    fn a_failed_main_renderer_is_reloaded_and_a_dead_browser_recreates_the_window() {
        let mut dog = Watchdog::default();
        let first = dog.on_failure(Main, Renderer, 0);
        assert_eq!(first.action, Action::Reload);
        assert!(first.counts_toward_crash_loop);
        let second = dog.on_failure(Main, Browser, 5_000);
        assert_eq!(second.action, Action::Recreate { after_ms: 0 });
        assert!(second.counts_toward_crash_loop);
    }

    #[test]
    fn the_third_main_failure_in_a_minute_asks_for_safe_mode() {
        let mut dog = Watchdog::default();
        dog.on_failure(Main, Renderer, 0);
        dog.on_failure(Main, Renderer, 20_000);
        let third = dog.on_failure(Main, Renderer, 40_000);
        assert_eq!(third.action, Action::SafeMode);
        assert!(third.counts_toward_crash_loop);
    }

    #[test]
    fn spread_out_main_failures_do_not_trigger_safe_mode() {
        let mut dog = Watchdog::default();
        for round in 0..6_u64 {
            assert_eq!(
                action(&mut dog, Main, Renderer, round * 61_000),
                Action::Reload
            );
        }
    }

    #[test]
    fn main_is_never_reported_as_disabled() {
        let mut dog = Watchdog::default();
        for at in 0..5 {
            dog.on_failure(Main, Renderer, at);
        }
        assert!(!dog.is_disabled(Main));
    }

    #[test]
    fn a_clock_that_goes_backwards_does_not_panic_or_forget_failures() {
        let mut dog = Watchdog::default();
        dog.on_failure(Island, Renderer, 100_000);
        dog.on_failure(Island, Renderer, 50_000);
        assert_eq!(
            action(&mut dog, Island, Renderer, 40_000),
            Action::Disable { notify: true }
        );
    }
}

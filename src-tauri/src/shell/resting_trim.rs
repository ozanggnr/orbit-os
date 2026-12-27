//! When the main webview may ask WebView2 to use less memory (ADR-0030).
//!
//! The island and the dock already do this (`MemoryTrim`, `DOCK_TRIM_AFTER_MS`). The main window did not, so
//! its renderer and the GPU process kept every cache while nobody looked at the orbit. This is the same
//! decision for the main window: pure, with the clock passed in, so that it can be tested without waiting.

/// How long the window must rest before the webview is asked to use less memory. Equal to the island's and
/// the dock's, and the same 15 s after which the orbit stops drawing (`RESTING_FREEZE_MS`).
pub const MAIN_TRIM_AFTER_MS: u64 = 15_000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RestingTrim {
    resting_since_ms: Option<u64>,
    low: bool,
}

impl RestingTrim {
    pub fn is_low(&self) -> bool {
        self.low
    }

    /// `resting` is true while nobody can use the window: it is not in front, the pointer is not over it and
    /// the shell is not hidden. Returns `Some(low)` only when the requested level changes. Leaving the
    /// resting state returns the level to normal at once, so that the next interaction never waits.
    pub fn step(&mut self, resting: bool, now_ms: u64) -> Option<bool> {
        let want_low = if resting {
            let since = *self.resting_since_ms.get_or_insert(now_ms);
            now_ms.saturating_sub(since) >= MAIN_TRIM_AFTER_MS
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

    #[test]
    fn it_waits_for_the_whole_resting_time_before_asking_for_less_memory() {
        let mut trim = RestingTrim::default();
        assert_eq!(trim.step(true, 1_000), None);
        assert_eq!(trim.step(true, 1_000 + MAIN_TRIM_AFTER_MS - 1), None);
        assert!(!trim.is_low());
        assert_eq!(trim.step(true, 1_000 + MAIN_TRIM_AFTER_MS), Some(true));
        assert!(trim.is_low());
    }

    #[test]
    fn it_reports_a_level_only_once() {
        let mut trim = RestingTrim::default();
        trim.step(true, 0);
        assert_eq!(trim.step(true, MAIN_TRIM_AFTER_MS), Some(true));
        assert_eq!(trim.step(true, MAIN_TRIM_AFTER_MS + 1_000), None);
        assert_eq!(trim.step(true, MAIN_TRIM_AFTER_MS + 60_000), None);
    }

    #[test]
    fn any_interaction_returns_to_normal_at_once_and_restarts_the_wait() {
        let mut trim = RestingTrim::default();
        trim.step(true, 0);
        assert_eq!(trim.step(true, MAIN_TRIM_AFTER_MS), Some(true));
        let back = MAIN_TRIM_AFTER_MS + 5_000;
        assert_eq!(trim.step(false, back), Some(false));
        assert_eq!(trim.step(false, back + 1_000), None);
        // The wait starts again from the moment that resting began once more.
        assert_eq!(trim.step(true, back + 2_000), None);
        assert_eq!(trim.step(true, back + 2_000 + MAIN_TRIM_AFTER_MS - 1), None);
        assert_eq!(
            trim.step(true, back + 2_000 + MAIN_TRIM_AFTER_MS),
            Some(true)
        );
    }

    #[test]
    fn a_short_interruption_cancels_the_wait() {
        let mut trim = RestingTrim::default();
        trim.step(true, 0);
        assert_eq!(trim.step(false, MAIN_TRIM_AFTER_MS - 1_000), None);
        assert_eq!(trim.step(true, MAIN_TRIM_AFTER_MS), None);
        assert!(!trim.is_low());
    }

    #[test]
    fn a_clock_that_goes_back_does_not_trim() {
        let mut trim = RestingTrim::default();
        trim.step(true, 50_000);
        assert_eq!(trim.step(true, 10_000), None);
    }
}

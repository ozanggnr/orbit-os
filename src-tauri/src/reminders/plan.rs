//! The reminder scheduler's decisions (UI-8a, ADR-0038). Pure: it takes the time and the waiting reminders and
//! answers what to deliver and how long to wait. The clock, the database, the timer and the toast live elsewhere, so
//! every rule here is tested with plain numbers (DST changes, clock jumps, sleep and resume, snooze, past times).
//!
//! Times are UTC milliseconds. A change of time zone or of daylight saving time moves the clock on the wall but not
//! these instants, so a reminder set for 18:00 stays the same instant. A manual change of the clock does move "now",
//! which is why the service re-plans on a clock change and on a wake.

use crate::store::todos::WaitingReminder;

/// A reminder that comes due while the app is running and awake is delivered on its own if it is at most this late.
/// A later one is "missed": it is counted in one summary instead of being shown as a stale toast.
pub const GRACE_MS: i64 = 2 * 60 * 1_000;
/// At most this many alerts are shown at once. Any more due at the same moment join one summary.
pub const MAX_ALERTS: usize = 5;
/// The longest the service sleeps in one piece. A manual change of the clock has no event on every platform, so the
/// single timer is never armed for longer than this: it is a safety net, not polling (one wake an hour at most).
pub const MAX_SLEEP_MS: i64 = 60 * 60 * 1_000;

/// Why the plan is made. `Catchup` is a start, a wake from sleep or an unlock, or a change of the clock: the moment
/// the timer may have been late by far more than usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The timer fired, or the list of reminders changed. Everything due is delivered.
    Timer,
    /// Anything that was due long ago is reported once, in a summary, and not one by one.
    Catchup,
}

/// What to tell the person about reminders that were not shown one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Summary {
    /// "N reminders were missed", after a start, a wake or a clock change.
    Missed(usize),
    /// "N more reminders are due", when more than [`MAX_ALERTS`] came due together.
    More(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Reminders to show one by one, soonest first. Never more than [`MAX_ALERTS`].
    pub alerts: Vec<WaitingReminder>,
    pub summary: Option<Summary>,
    /// Every id handled now (alerted, missed or coalesced), to be recorded as delivered.
    pub handled: Vec<String>,
    /// How long to wait for the next reminder, capped by [`MAX_SLEEP_MS`]. `None` when nothing waits.
    pub wait_ms: Option<i64>,
}

fn split_due(
    now_ms: i64,
    waiting: &[WaitingReminder],
) -> (Vec<&WaitingReminder>, Vec<&WaitingReminder>) {
    let mut due: Vec<&WaitingReminder> = waiting
        .iter()
        .filter(|reminder| reminder.remind_at_ms <= now_ms)
        .collect();
    due.sort_by_key(|reminder| (reminder.remind_at_ms, reminder.id.clone()));
    let later: Vec<&WaitingReminder> = waiting
        .iter()
        .filter(|reminder| reminder.remind_at_ms > now_ms)
        .collect();
    (due, later)
}

pub fn plan(now_ms: i64, waiting: &[WaitingReminder], cause: Cause) -> Plan {
    let (due, later) = split_due(now_ms, waiting);
    let (missed, on_time): (Vec<_>, Vec<_>) = match cause {
        Cause::Timer => (Vec::new(), due),
        Cause::Catchup => due
            .into_iter()
            .partition(|reminder| now_ms - reminder.remind_at_ms > GRACE_MS),
    };
    let alerts: Vec<WaitingReminder> = on_time
        .iter()
        .take(MAX_ALERTS)
        .map(|r| (*r).clone())
        .collect();
    let extra = on_time.len().saturating_sub(MAX_ALERTS);
    // One summary at most: missed reminders come first, coalesced ones join it.
    let summary = match (missed.len() + extra, missed.is_empty()) {
        (0, _) => None,
        (count, false) => Some(Summary::Missed(count)),
        (count, true) => Some(Summary::More(count)),
    };
    let handled = missed
        .iter()
        .chain(on_time.iter())
        .map(|reminder| reminder.id.clone())
        .collect();
    let wait_ms = later
        .iter()
        .map(|reminder| reminder.remind_at_ms - now_ms)
        .min()
        .map(|ms| ms.min(MAX_SLEEP_MS));
    Plan {
        alerts,
        summary,
        handled,
        wait_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60 * 1_000;
    const HOUR: i64 = 60 * MIN;
    /// 2026-03-28 22:00 UTC, the evening before daylight saving time starts in much of Europe.
    const BASE: i64 = 1_774_735_200_000;

    fn reminder(id: &str, at: i64) -> WaitingReminder {
        WaitingReminder {
            id: id.to_owned(),
            text: format!("text of {id}"),
            remind_at_ms: at,
        }
    }

    fn ids(plan: &Plan) -> Vec<&str> {
        plan.alerts.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn nothing_waiting_means_no_timer() {
        let p = plan(BASE, &[], Cause::Timer);
        assert_eq!((p.alerts.len(), p.summary, p.wait_ms), (0, None, None));
    }

    #[test]
    fn the_timer_is_armed_for_the_soonest_reminder_only() {
        let waiting = [reminder("b", BASE + 3 * MIN), reminder("a", BASE + MIN)];
        let p = plan(BASE, &waiting, Cause::Timer);
        assert_eq!(p.wait_ms, Some(MIN));
        assert!(p.handled.is_empty());
    }

    #[test]
    fn a_due_reminder_is_delivered_once_and_the_next_one_arms_the_timer() {
        let waiting = [reminder("a", BASE), reminder("b", BASE + 10 * MIN)];
        let p = plan(BASE, &waiting, Cause::Timer);
        assert_eq!(ids(&p), ["a"]);
        assert_eq!(p.handled, ["a"]);
        assert_eq!(p.wait_ms, Some(10 * MIN));
    }

    #[test]
    fn the_wait_is_capped_so_a_clock_change_without_an_event_is_caught_within_an_hour() {
        let p = plan(
            BASE,
            &[reminder("far", BASE + 30 * 24 * HOUR)],
            Cause::Timer,
        );
        assert_eq!(p.wait_ms, Some(MAX_SLEEP_MS));
    }

    #[test]
    fn a_timer_that_fires_a_little_late_still_shows_the_reminder() {
        let p = plan(BASE + MIN, &[reminder("a", BASE)], Cause::Catchup);
        assert_eq!(ids(&p), ["a"]);
        assert_eq!(p.summary, None);
    }

    #[test]
    fn after_a_long_sleep_old_reminders_become_one_summary_not_a_burst() {
        let waiting = [
            reminder("a", BASE),
            reminder("b", BASE + 5 * MIN),
            reminder("c", BASE + 9 * HOUR),
        ];
        let p = plan(BASE + 10 * HOUR, &waiting, Cause::Catchup);
        assert!(p.alerts.is_empty());
        assert_eq!(p.summary, Some(Summary::Missed(3)));
        assert_eq!(p.handled, ["a", "b", "c"]);
        assert_eq!(p.wait_ms, None);
    }

    #[test]
    fn a_fresh_reminder_beside_missed_ones_is_still_shown_on_its_own() {
        let waiting = [
            reminder("old", BASE),
            reminder("fresh", BASE + 9 * HOUR + 59 * MIN),
        ];
        let p = plan(BASE + 10 * HOUR, &waiting, Cause::Catchup);
        assert_eq!(ids(&p), ["fresh"]);
        assert_eq!(p.summary, Some(Summary::Missed(1)));
    }

    #[test]
    fn a_timer_fire_never_calls_a_reminder_missed() {
        let p = plan(BASE + 3 * HOUR, &[reminder("a", BASE)], Cause::Timer);
        assert_eq!(ids(&p), ["a"]);
        assert_eq!(p.summary, None);
    }

    #[test]
    fn more_than_five_at_once_are_coalesced() {
        let waiting: Vec<_> = (0..8)
            .map(|i| reminder(&format!("r{i}"), BASE + i))
            .collect();
        let p = plan(BASE + 100, &waiting, Cause::Timer);
        assert_eq!(p.alerts.len(), MAX_ALERTS);
        assert_eq!(p.summary, Some(Summary::More(3)));
        assert_eq!(p.handled.len(), 8);
    }

    #[test]
    fn the_clock_moving_back_re_arms_for_the_new_distance() {
        let waiting = [reminder("a", BASE + 2 * HOUR)];
        let before = plan(BASE, &waiting, Cause::Timer);
        let after_jump_back = plan(BASE - 3 * HOUR, &waiting, Cause::Catchup);
        assert_eq!(before.wait_ms, Some(MAX_SLEEP_MS));
        assert_eq!(after_jump_back.wait_ms, Some(MAX_SLEEP_MS));
        let closer = plan(BASE + 2 * HOUR - 30 * MIN, &waiting, Cause::Catchup);
        assert_eq!(closer.wait_ms, Some(30 * MIN));
    }

    #[test]
    fn the_clock_jumping_forward_past_a_reminder_reports_it_once() {
        let waiting = [reminder("a", BASE + HOUR)];
        let p = plan(BASE + 6 * HOUR, &waiting, Cause::Catchup);
        assert_eq!(p.summary, Some(Summary::Missed(1)));
        assert!(p.alerts.is_empty());
    }

    #[test]
    fn daylight_saving_changes_do_not_move_an_instant() {
        // 18:00 local the day after the change is a fixed UTC instant; the wall clock around it shifts by an hour, the
        // distance in milliseconds does not. The plan only ever sees the instant.
        let at = BASE + 20 * HOUR;
        let p = plan(BASE, &[reminder("a", at)], Cause::Timer);
        assert_eq!(p.wait_ms, Some(MAX_SLEEP_MS));
        let near = plan(at - 5 * MIN, &[reminder("a", at)], Cause::Timer);
        assert_eq!(near.wait_ms, Some(5 * MIN));
    }

    #[test]
    fn a_snoozed_reminder_waits_again_from_its_new_moment() {
        let snoozed = reminder("a", BASE + 10 * MIN);
        let p = plan(BASE, &[snoozed], Cause::Timer);
        assert!(p.alerts.is_empty());
        assert_eq!(p.wait_ms, Some(10 * MIN));
    }

    #[test]
    fn a_reminder_in_the_past_is_due_at_once() {
        let p = plan(BASE, &[reminder("a", BASE - 1)], Cause::Timer);
        assert_eq!(ids(&p), ["a"]);
    }
}

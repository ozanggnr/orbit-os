//! Runs the reminder plan: reads the waiting reminders, delivers what is due, records it, and arms ONE timer for the
//! next one. Nothing polls. The timer is re-armed when the list changes, after a wake or an unlock, and after a change
//! of the clock; a safety cap in the plan keeps a clock change without an event from going unseen for more than an hour.
//!
//! The clock, the database and the notifier are injected, so the tests run with a fake clock and no real toast.
//! Logs carry counts only, never a task's text.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::Notify;

use super::notifier::{Delivery, Notifier};
use super::plan::{plan, Cause, Summary};
use crate::store::todos::{mark_notified, waiting_reminders};
use crate::store::{Db, StoreError};

/// The time source. The real one reads the system clock; tests move a fake one.
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> i64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
            .unwrap_or(0)
    }
}

/// What one run did, for the caller to tell the windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    /// Reminders recorded as delivered (alerts, missed and coalesced).
    pub handled: usize,
    /// Alerts and summaries the notifier accepted.
    pub toasts: usize,
    /// How long to wait for the next reminder.
    pub wait_ms: Option<i64>,
}

/// Called after a run that handled something.
pub type HandledCallback = Arc<dyn Fn(Outcome) + Send + Sync>;

pub struct ReminderService {
    db: Db,
    notifier: Arc<dyn Notifier>,
    clock: Arc<dyn Clock>,
    wake: Notify,
    catchup: AtomicBool,
    /// Called after a run that handled something, so the windows reload their tasks.
    on_handled: Mutex<Option<HandledCallback>>,
}

impl ReminderService {
    pub fn new(db: Db, notifier: Arc<dyn Notifier>, clock: Arc<dyn Clock>) -> Self {
        Self {
            db,
            notifier,
            clock,
            wake: Notify::new(),
            catchup: AtomicBool::new(true),
            on_handled: Mutex::new(None),
        }
    }

    pub fn on_handled(&self, callback: HandledCallback) {
        *self
            .on_handled
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(callback);
    }

    /// Re-plans soon. `Cause::Catchup` for a wake, an unlock or a clock change; `Cause::Timer` when only the list changed.
    pub fn rearm(&self, cause: Cause) {
        if cause == Cause::Catchup {
            self.catchup.store(true, Ordering::SeqCst);
        }
        self.wake.notify_one();
    }

    /// One pass: plan, deliver, record. Public for the tests; the loop calls it.
    pub fn run_once(&self, cause: Cause) -> Result<Outcome, StoreError> {
        let now = self.clock.now_ms();
        let waiting = self.db.transaction(waiting_reminders)?;
        let decision = plan(now, &waiting, cause);
        let mut toasts = 0;
        for reminder in &decision.alerts {
            let delivery = Delivery::Alert {
                text: reminder.text.clone(),
            };
            if self.notifier.show(&delivery).is_ok() {
                toasts += 1;
            }
        }
        if let Some(summary) = decision.summary {
            if self.notifier.show(&Delivery::Summary(summary)).is_ok() {
                toasts += 1;
            }
        }
        if !decision.handled.is_empty() {
            self.db
                .transaction(|c| mark_notified(c, &decision.handled, now))?;
        }
        let outcome = Outcome {
            handled: decision.handled.len(),
            toasts,
            wait_ms: decision.wait_ms,
        };
        if outcome.handled > 0 {
            tracing::info!(
                handled = outcome.handled,
                toasts = outcome.toasts,
                summary = matches!(
                    decision.summary,
                    Some(Summary::Missed(_) | Summary::More(_))
                ),
                "reminders delivered"
            );
        }
        Ok(outcome)
    }

    fn handle(&self, cause: Cause) -> Option<i64> {
        match self.run_once(cause) {
            Ok(outcome) => {
                if outcome.handled > 0 {
                    let callback = self
                        .on_handled
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .clone();
                    if let Some(callback) = callback {
                        callback(outcome);
                    }
                }
                outcome.wait_ms
            }
            Err(error) => {
                tracing::warn!(%error, "reminders could not be planned");
                None
            }
        }
    }

    /// The loop: one pass, then one wait that ends at the next reminder or when something calls `rearm`. Never returns.
    pub async fn run(self: Arc<Self>) {
        let mut cause = Cause::Catchup;
        loop {
            let wait_ms = self.handle(cause);
            let notified = match wait_ms {
                Some(ms) => tokio::time::timeout(
                    Duration::from_millis(u64::try_from(ms.max(1)).unwrap_or(1)),
                    self.wake.notified(),
                )
                .await
                .is_ok(),
                None => {
                    self.wake.notified().await;
                    true
                }
            };
            cause = if self.catchup.swap(false, Ordering::SeqCst) {
                Cause::Catchup
            } else if notified {
                Cause::Timer
            } else {
                // The timer ran out. If the machine slept through it, the plan's grace period reports it as missed.
                Cause::Catchup
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicI64;

    use super::super::notifier::FakeNotifier;
    use super::*;
    use crate::store::todos::{create_with_reminder, list, set_reminder, snooze, toggle};

    const MIN: i64 = 60_000;
    const T0: i64 = 1_800_000_000_000;

    struct FakeClock(AtomicI64);

    impl FakeClock {
        fn at(ms: i64) -> Arc<Self> {
            Arc::new(Self(AtomicI64::new(ms)))
        }

        fn set(&self, ms: i64) {
            self.0.store(ms, Ordering::SeqCst);
        }
    }

    impl Clock for FakeClock {
        fn now_ms(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    struct Harness {
        db: Db,
        clock: Arc<FakeClock>,
        notifier: Arc<FakeNotifier>,
        service: ReminderService,
    }

    fn harness() -> Harness {
        let db = Db::open_in_memory().unwrap();
        let clock = FakeClock::at(T0);
        let notifier = Arc::new(FakeNotifier::default());
        let service = ReminderService::new(db.clone(), notifier.clone(), clock.clone());
        Harness {
            db,
            clock,
            notifier,
            service,
        }
    }

    fn add(h: &Harness, text: &str, in_ms: i64) -> String {
        let now = h.clock.now_ms();
        h.db.transaction(|c| create_with_reminder(c, text, None, Some(now + in_ms), now))
            .unwrap()
            .id
    }

    #[test]
    fn a_reminder_is_delivered_once_when_it_comes_due() {
        let h = harness();
        add(&h, "Call Sam", 10 * MIN);
        let early = h.service.run_once(Cause::Timer).unwrap();
        assert_eq!((early.handled, early.wait_ms), (0, Some(10 * MIN)));
        h.clock.set(T0 + 10 * MIN);
        let due = h.service.run_once(Cause::Timer).unwrap();
        assert_eq!((due.handled, due.toasts), (1, 1));
        assert_eq!(
            h.notifier.shown(),
            [Delivery::Alert {
                text: "Call Sam".to_owned()
            }]
        );
        let again = h.service.run_once(Cause::Timer).unwrap();
        assert_eq!(again.handled, 0);
        assert_eq!(h.notifier.shown().len(), 1);
        let item = &h.db.transaction(list).unwrap()[0];
        assert!(item.notified_at.is_some());
    }

    #[test]
    fn after_a_long_sleep_the_missed_reminders_come_as_one_summary() {
        let h = harness();
        for i in 0..4 {
            add(&h, &format!("task {i}"), (i + 1) * MIN);
        }
        h.clock.set(T0 + 8 * 60 * MIN);
        h.service.run_once(Cause::Catchup).unwrap();
        assert_eq!(h.notifier.shown(), [Delivery::Summary(Summary::Missed(4))]);
    }

    #[test]
    fn a_quit_and_restart_reports_what_was_missed_once() {
        let h = harness();
        add(&h, "a", MIN);
        add(&h, "b", 2 * MIN);
        // The app is not running; a new service starts three hours later on the same database.
        h.clock.set(T0 + 180 * MIN);
        let restarted = ReminderService::new(h.db.clone(), h.notifier.clone(), h.clock.clone());
        restarted.run_once(Cause::Catchup).unwrap();
        restarted.run_once(Cause::Catchup).unwrap();
        assert_eq!(h.notifier.shown(), [Delivery::Summary(Summary::Missed(2))]);
    }

    #[test]
    fn a_refused_toast_still_records_the_reminder_for_the_island() {
        let h = harness();
        add(&h, "Water the plants", MIN);
        h.notifier.set_refusing(true);
        h.clock.set(T0 + MIN);
        let outcome = h.service.run_once(Cause::Timer).unwrap();
        assert_eq!((outcome.handled, outcome.toasts), (1, 0));
        assert!(h.notifier.shown().is_empty());
    }

    #[test]
    fn six_reminders_at_one_moment_show_five_alerts_and_one_summary() {
        let h = harness();
        for i in 0..6 {
            add(&h, &format!("task {i}"), MIN);
        }
        h.clock.set(T0 + MIN);
        h.service.run_once(Cause::Timer).unwrap();
        let shown = h.notifier.shown();
        assert_eq!(shown.len(), 6);
        assert_eq!(shown[5], Delivery::Summary(Summary::More(1)));
    }

    #[test]
    fn snooze_moves_the_reminder_ten_minutes_and_it_is_delivered_again() {
        let h = harness();
        let id = add(&h, "Stand up", MIN);
        h.clock.set(T0 + MIN);
        h.service.run_once(Cause::Timer).unwrap();
        let now = h.clock.now_ms();
        let item = h.db.transaction(|c| snooze(c, &id, now)).unwrap();
        assert_eq!(item.remind_at, Some((now + 10 * MIN) as f64));
        assert_eq!(item.notified_at, None);
        h.clock.set(now + 10 * MIN);
        h.service.run_once(Cause::Timer).unwrap();
        assert_eq!(h.notifier.shown().len(), 2);
    }

    #[test]
    fn a_completed_or_cleared_reminder_is_never_delivered() {
        let h = harness();
        let done = add(&h, "done soon", MIN);
        let cleared = add(&h, "cleared soon", MIN);
        let now = h.clock.now_ms();
        h.db.transaction(|c| toggle(c, &done, true)).unwrap();
        h.db.transaction(|c| set_reminder(c, &cleared, None, now))
            .unwrap();
        h.clock.set(T0 + 5 * MIN);
        let outcome = h.service.run_once(Cause::Timer).unwrap();
        assert_eq!(outcome.handled, 0);
        assert!(h.notifier.shown().is_empty());
    }

    #[test]
    fn the_clock_moving_back_re_arms_and_delivers_nothing_early() {
        let h = harness();
        add(&h, "later", 30 * MIN);
        h.clock.set(T0 - 2 * 60 * MIN);
        let outcome = h.service.run_once(Cause::Catchup).unwrap();
        assert_eq!(outcome.handled, 0);
        assert_eq!(outcome.wait_ms, Some(60 * MIN));
    }
}

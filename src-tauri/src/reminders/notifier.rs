//! How a reminder reaches the person outside the app: a system toast. The service only knows this trait, so tests use
//! a fake and no test can fire a real notification. The island shows the same reminders on its own, so a toast that is
//! hidden by Focus Assist or refused by the system loses nothing.

use std::sync::Mutex;

use super::plan::Summary;

/// What to show. The text of an alert is the task's own text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    Alert { text: String },
    Summary(Summary),
}

/// Fixed texts only, so an error can be logged without leaking a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotifyError {
    #[error("notifications are not supported here")]
    Unsupported,
    #[error("the system refused the notification")]
    Refused,
}

pub trait Notifier: Send + Sync {
    fn show(&self, delivery: &Delivery) -> Result<(), NotifyError>;
}

/// The title and body of a delivery, shared by every notifier so the wording is the same everywhere.
pub fn texts(delivery: &Delivery) -> (String, String) {
    match delivery {
        Delivery::Alert { text } => ("Reminder".to_owned(), text.clone()),
        Delivery::Summary(Summary::Missed(1)) => {
            ("Orbit OS".to_owned(), "1 reminder was missed".to_owned())
        }
        Delivery::Summary(Summary::Missed(count)) => (
            "Orbit OS".to_owned(),
            format!("{count} reminders were missed"),
        ),
        Delivery::Summary(Summary::More(count)) => (
            "Orbit OS".to_owned(),
            format!("{count} more reminders are due"),
        ),
    }
}

/// For systems with no toast support yet. The reminders still show in the island.
pub struct UnsupportedNotifier;

impl Notifier for UnsupportedNotifier {
    fn show(&self, _delivery: &Delivery) -> Result<(), NotifyError> {
        Err(NotifyError::Unsupported)
    }
}

/// Records what it was asked to show. Used by the tests; shows nothing.
#[derive(Default)]
pub struct FakeNotifier {
    shown: Mutex<Vec<Delivery>>,
    refuse: Mutex<bool>,
}

impl FakeNotifier {
    pub fn shown(&self) -> Vec<Delivery> {
        self.shown
            .lock()
            .map(|shown| shown.clone())
            .unwrap_or_default()
    }

    pub fn set_refusing(&self, refuse: bool) {
        if let Ok(mut flag) = self.refuse.lock() {
            *flag = refuse;
        }
    }
}

impl Notifier for FakeNotifier {
    fn show(&self, delivery: &Delivery) -> Result<(), NotifyError> {
        if self.refuse.lock().map(|flag| *flag).unwrap_or(false) {
            return Err(NotifyError::Refused);
        }
        if let Ok(mut shown) = self.shown.lock() {
            shown.push(delivery.clone());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wording_is_plain_and_counts_agree() {
        let missed_one = texts(&Delivery::Summary(Summary::Missed(1)));
        let missed_two = texts(&Delivery::Summary(Summary::Missed(2)));
        let more = texts(&Delivery::Summary(Summary::More(3)));
        assert_eq!(missed_one.1, "1 reminder was missed");
        assert_eq!(missed_two.1, "2 reminders were missed");
        assert_eq!(more.1, "3 more reminders are due");
        let alert = texts(&Delivery::Alert {
            text: "Call Sam".to_owned(),
        });
        assert_eq!(alert, ("Reminder".to_owned(), "Call Sam".to_owned()));
    }
}

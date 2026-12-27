//! Local task reminders (UI-8a, ADR-0038): a pure plan, a notifier behind a trait, and one timer.
//!
//! The private text of a task may appear in a toast and in the island, never in a log line.

pub mod notifier;
pub mod plan;
pub mod service;

pub use notifier::{Delivery, Notifier, NotifyError};
pub use plan::{Cause, Plan, Summary};
pub use service::{Clock, Outcome, ReminderService, SystemClock};

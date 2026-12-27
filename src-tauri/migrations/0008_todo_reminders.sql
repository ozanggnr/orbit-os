-- UI-8a: a local task can carry a reminder. `remind_at` is a moment in UTC milliseconds, so a change of the clock's
-- zone or of daylight saving time never moves it. `notified_at` is when the reminder was delivered (a toast, or the
-- missed-reminders summary); a reminder that was delivered is not delivered again. Both are nullable, so the upgrade
-- needs no table rebuild and existing tasks keep no reminder.

ALTER TABLE todos ADD COLUMN remind_at INTEGER CHECK (remind_at IS NULL OR remind_at > 0);
ALTER TABLE todos ADD COLUMN notified_at INTEGER CHECK (notified_at IS NULL OR notified_at > 0);

-- The scheduler reads only the reminders that wait: open, local, not yet delivered.
CREATE INDEX todos_waiting_reminders ON todos (remind_at) WHERE remind_at IS NOT NULL AND notified_at IS NULL AND done = 0;

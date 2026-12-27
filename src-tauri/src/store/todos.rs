//! Local-first todo repository (UI-3, ADR-0025). Never logs todo text.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::StoreError;

pub const MAX_TODOS: usize = 500;
pub const MAX_TODO_TEXT_CHARS: usize = 200;
/// A reminder further away than this is refused: it is a typo, not a plan.
pub const MAX_REMINDER_AHEAD_MS: i64 = 5 * 366 * 24 * 60 * 60 * 1_000;
/// How far a reminder moves when the person snoozes it.
pub const SNOOZE_MS: i64 = 10 * 60 * 1_000;
const MAX_ID_LEN: usize = 64;

static COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum TodoSource {
    Local,
    Google,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TodoItem {
    pub id: String,
    pub text: String,
    pub done: bool,
    pub created_at: f64,
    pub source: TodoSource,
    /// Due day, `YYYY-MM-DD`, or `None`.
    pub due: Option<String>,
    /// When to remind, in UTC milliseconds, or `None` (UI-8a).
    pub remind_at: Option<f64>,
    /// When the reminder was delivered, or `None` while it waits.
    pub notified_at: Option<f64>,
}

/// A reminder that waits to be delivered. Holds the task text because a toast shows it; it is never logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingReminder {
    pub id: String,
    pub text: String,
    pub remind_at_ms: i64,
}

const SELECT: &str =
    "SELECT id, text, done, created_at, source, due, remind_at, notified_at FROM todos";

fn map_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TodoItem> {
    let done_int: i64 = row.get(2)?;
    let source_raw: String = row.get(4)?;
    Ok(TodoItem {
        id: row.get(0)?,
        text: row.get(1)?,
        done: done_int != 0,
        created_at: row.get::<_, i64>(3)? as f64,
        source: parse_source(&source_raw),
        due: row.get(5)?,
        remind_at: row.get::<_, Option<i64>>(6)?.map(|ms| ms as f64),
        notified_at: row.get::<_, Option<i64>>(7)?.map(|ms| ms as f64),
    })
}

/// A reminder time must lie ahead of `now_ms` and within [`MAX_REMINDER_AHEAD_MS`].
fn validate_remind_at(remind_at: Option<i64>, now_ms: i64) -> Result<Option<i64>, StoreError> {
    let Some(at) = remind_at else {
        return Ok(None);
    };
    if at <= now_ms {
        return Err(StoreError::Invalid("reminder time is in the past"));
    }
    if at - now_ms > MAX_REMINDER_AHEAD_MS {
        return Err(StoreError::Invalid("reminder time is too far ahead"));
    }
    Ok(Some(at))
}

/// A due day must be a real calendar date; anything else is refused instead of stored.
fn validate_due(due: Option<&str>) -> Result<Option<String>, StoreError> {
    let Some(text) = due else {
        return Ok(None);
    };
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let format = time::format_description::parse_borrowed::<2>("[year]-[month]-[day]")
        .map_err(|_| StoreError::Invalid("due day is not a valid date"))?;
    if text.len() == 10 && time::Date::parse(text, &format).is_ok() {
        Ok(Some(text.to_owned()))
    } else {
        Err(StoreError::Invalid("due day is not a valid date"))
    }
}

fn validate_id(id: &str) -> Result<(), StoreError> {
    let ok = !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok {
        Ok(())
    } else {
        Err(StoreError::Invalid("todo id is not valid"))
    }
}

fn validate_text(text: &str) -> Result<String, StoreError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(StoreError::Invalid("todo text cannot be empty"));
    }
    if trimmed.chars().count() > MAX_TODO_TEXT_CHARS {
        return Err(StoreError::Invalid("todo text exceeds 200 characters"));
    }
    Ok(trimmed.to_owned())
}

fn next_id(now_ms: i64) -> String {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("todo-{now_ms}-{seq}")
}

fn parse_source(raw: &str) -> TodoSource {
    match raw {
        "google" => TodoSource::Google,
        _ => TodoSource::Local,
    }
}

/// Lists todos sorted open-first (`done ASC`), newest first (`created_at DESC`).
pub fn list(connection: &Connection) -> Result<Vec<TodoItem>, StoreError> {
    let mut stmt = connection.prepare(&format!(
        "{SELECT} ORDER BY done ASC, created_at DESC, id DESC"
    ))?;
    let rows = stmt
        .query_map([], map_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create(
    connection: &Connection,
    text: &str,
    due: Option<&str>,
    now_ms: i64,
) -> Result<TodoItem, StoreError> {
    create_with_reminder(connection, text, due, None, now_ms)
}

/// Like [`create`], with a reminder moment (UTC milliseconds, ahead of `now_ms`).
pub fn create_with_reminder(
    connection: &Connection,
    text: &str,
    due: Option<&str>,
    remind_at: Option<i64>,
    now_ms: i64,
) -> Result<TodoItem, StoreError> {
    let clean = validate_text(text)?;
    let due = validate_due(due)?;
    let remind_at = validate_remind_at(remind_at, now_ms)?;
    let count: i64 = connection.query_row("SELECT count(*) FROM todos", [], |row| row.get(0))?;
    if count as usize >= MAX_TODOS {
        return Err(StoreError::Invalid("maximum of 500 todos reached"));
    }
    let id = next_id(now_ms);
    connection.execute(
        "INSERT INTO todos (id, text, done, created_at, source, due, remind_at) VALUES (?1, ?2, 0, ?3, 'local', ?4, ?5)",
        params![id, clean, now_ms, due, remind_at],
    )?;
    Ok(TodoItem {
        id,
        text: clean,
        done: false,
        created_at: now_ms as f64,
        source: TodoSource::Local,
        due,
        remind_at: remind_at.map(|ms| ms as f64),
        notified_at: None,
    })
}

/// Sets, moves or clears the reminder of a local task. A moved reminder is waiting again.
pub fn set_reminder(
    connection: &Connection,
    id: &str,
    remind_at: Option<i64>,
    now_ms: i64,
) -> Result<TodoItem, StoreError> {
    validate_id(id)?;
    let remind_at = validate_remind_at(remind_at, now_ms)?;
    let changed = connection.execute(
        "UPDATE todos SET remind_at = ?1, notified_at = NULL WHERE id = ?2 AND source = 'local'",
        params![remind_at, id],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("todo was not found"));
    }
    Ok(connection.query_row(&format!("{SELECT} WHERE id = ?1"), params![id], map_row)?)
}

/// Moves the reminder of a local task to `now_ms + SNOOZE_MS`; it waits again and the task is open again.
pub fn snooze(connection: &Connection, id: &str, now_ms: i64) -> Result<TodoItem, StoreError> {
    set_reminder_open(connection, id, now_ms + SNOOZE_MS)
}

fn set_reminder_open(connection: &Connection, id: &str, at: i64) -> Result<TodoItem, StoreError> {
    validate_id(id)?;
    let changed = connection.execute(
        "UPDATE todos SET remind_at = ?1, notified_at = NULL, done = 0 WHERE id = ?2 AND source = 'local'",
        params![at, id],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("todo was not found"));
    }
    Ok(connection.query_row(&format!("{SELECT} WHERE id = ?1"), params![id], map_row)?)
}

/// The reminders that wait: local, open, with a moment, not yet delivered. Soonest first.
pub fn waiting_reminders(connection: &Connection) -> Result<Vec<WaitingReminder>, StoreError> {
    let mut stmt = connection.prepare(
        "SELECT id, text, remind_at FROM todos
         WHERE source = 'local' AND done = 0 AND remind_at IS NOT NULL AND notified_at IS NULL
         ORDER BY remind_at ASC, id ASC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(WaitingReminder {
                id: row.get(0)?,
                text: row.get(1)?,
                remind_at_ms: row.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Records that these reminders were delivered, so they are not delivered again.
pub fn mark_notified(
    connection: &Connection,
    ids: &[String],
    now_ms: i64,
) -> Result<(), StoreError> {
    let mut stmt = connection.prepare("UPDATE todos SET notified_at = ?1 WHERE id = ?2")?;
    for id in ids {
        stmt.execute(params![now_ms, id])?;
    }
    Ok(())
}

/// Changes the text and the due day of a task. `None` clears the day.
pub fn update(
    connection: &Connection,
    id: &str,
    text: &str,
    due: Option<&str>,
) -> Result<TodoItem, StoreError> {
    validate_id(id)?;
    let clean = validate_text(text)?;
    let due = validate_due(due)?;
    let changed = connection.execute(
        "UPDATE todos SET text = ?1, due = ?2 WHERE id = ?3",
        params![clean, due, id],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("todo was not found"));
    }
    Ok(connection.query_row(&format!("{SELECT} WHERE id = ?1"), params![id], map_row)?)
}

pub fn toggle(connection: &Connection, id: &str, done: bool) -> Result<TodoItem, StoreError> {
    validate_id(id)?;
    let changed = connection.execute(
        "UPDATE todos SET done = ?1 WHERE id = ?2",
        params![i64::from(done), id],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("todo was not found"));
    }
    Ok(connection.query_row(&format!("{SELECT} WHERE id = ?1"), params![id], map_row)?)
}

pub fn delete(connection: &Connection, id: &str) -> Result<(), StoreError> {
    validate_id(id)?;
    connection.execute("DELETE FROM todos WHERE id = ?1", params![id])?;
    Ok(())
}

pub fn clear_completed(connection: &Connection) -> Result<usize, StoreError> {
    Ok(connection.execute("DELETE FROM todos WHERE done = 1", [])?)
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;

    #[test]
    fn todos_sort_open_first_toggle_delete_and_clear_completed() {
        let db = Db::open_in_memory().unwrap();
        let t1 = db
            .transaction(|c| create(c, "  Ship UI-3  ", None, 100))
            .unwrap();
        let t2 = db
            .transaction(|c| create(c, "Write ADR-0025", None, 200))
            .unwrap();
        assert_eq!(t1.text, "Ship UI-3");
        assert_eq!(t1.source, TodoSource::Local);
        assert!(!t1.done);

        // Toggle t2 done -> t1 (open) sorts ahead of t2 (done).
        let toggled = db.transaction(|c| toggle(c, &t2.id, true)).unwrap();
        assert!(toggled.done);
        let items = db.transaction(list).unwrap();
        assert_eq!(
            items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            [t1.id.as_str(), t2.id.as_str()]
        );

        let cleared = db.transaction(clear_completed).unwrap();
        assert_eq!(cleared, 1);
        let items = db.transaction(list).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, t1.id);

        db.transaction(|c| delete(c, &t1.id)).unwrap();
        assert!(db.transaction(list).unwrap().is_empty());
    }

    #[test]
    fn a_due_day_is_validated_stored_changed_and_cleared() {
        let db = Db::open_in_memory().unwrap();
        let t = db
            .transaction(|c| create(c, "Pay rent", Some("2026-12-24"), 1))
            .unwrap();
        assert_eq!(t.due.as_deref(), Some("2026-12-24"));
        // A made-up date, a time, and junk are refused; an empty day means none.
        for bad in ["2026-02-30", "2026-12-24T10:00", "soon", "26-1-1"] {
            assert!(
                db.transaction(|c| create(c, "x", Some(bad), 2)).is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            db.transaction(|c| create(c, "y", Some("  "), 3))
                .unwrap()
                .due,
            None
        );
        let moved = db
            .transaction(|c| update(c, &t.id, "Pay the rent", Some("2027-01-02")))
            .unwrap();
        assert_eq!(
            (moved.text.as_str(), moved.due.as_deref()),
            ("Pay the rent", Some("2027-01-02"))
        );
        let cleared = db
            .transaction(|c| update(c, &t.id, "Pay the rent", None))
            .unwrap();
        assert_eq!(cleared.due, None);
        assert!(db
            .transaction(|c| update(c, "missing-id", "x", None))
            .is_err());
        assert!(db.transaction(|c| update(c, "bad id!", "x", None)).is_err());
        assert!(db.transaction(|c| update(c, &t.id, "  ", None)).is_err());
    }

    #[test]
    fn todos_enforce_200_char_cap_and_500_item_limit() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.transaction(|c| create(c, "   ", None, 1)).is_err());

        let exact = "x".repeat(MAX_TODO_TEXT_CHARS);
        let ok = db.transaction(|c| create(c, &exact, None, 1)).unwrap();
        assert_eq!(ok.text.chars().count(), MAX_TODO_TEXT_CHARS);

        let too_long = "x".repeat(MAX_TODO_TEXT_CHARS + 1);
        assert!(db.transaction(|c| create(c, &too_long, None, 2)).is_err());

        for i in 1..MAX_TODOS {
            db.transaction(|c| create(c, "item", None, 10 + i as i64))
                .unwrap();
        }
        assert_eq!(db.transaction(list).unwrap().len(), MAX_TODOS);
        assert!(db
            .transaction(|c| create(c, "overflow", None, 9999))
            .is_err());
    }
}

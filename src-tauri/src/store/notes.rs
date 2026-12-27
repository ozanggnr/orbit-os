//! Plain-text local notes repository (UI-3, ADR-0025). Never logs note bodies.

use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::StoreError;

pub const MAX_NOTES: usize = 200;
pub const MAX_NOTE_BODY_CHARS: usize = 20_000;
const MAX_ID_LEN: usize = 64;

static COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub id: String,
    pub body: String,
    pub created_at: f64,
    pub updated_at: f64,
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
        Err(StoreError::Invalid("note id is not valid"))
    }
}

fn validate_body(body: &str) -> Result<(), StoreError> {
    if body.chars().count() > MAX_NOTE_BODY_CHARS {
        return Err(StoreError::Invalid("note body exceeds 20,000 characters"));
    }
    Ok(())
}

fn next_id(now_ms: i64) -> String {
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("note-{now_ms}-{seq}")
}

pub fn list(connection: &Connection) -> Result<Vec<Note>, StoreError> {
    let mut stmt = connection.prepare(
        "SELECT id, body, created_at, updated_at FROM notes ORDER BY updated_at DESC, id DESC",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Note {
                id: row.get(0)?,
                body: row.get(1)?,
                created_at: row.get::<_, i64>(2)? as f64,
                updated_at: row.get::<_, i64>(3)? as f64,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create(connection: &Connection, body: &str, now_ms: i64) -> Result<Note, StoreError> {
    if body.trim().is_empty() {
        return Err(StoreError::Invalid("note body cannot be empty"));
    }
    validate_body(body)?;
    let count: i64 = connection.query_row("SELECT count(*) FROM notes", [], |row| row.get(0))?;
    if count as usize >= MAX_NOTES {
        return Err(StoreError::Invalid("maximum of 200 notes reached"));
    }
    let id = next_id(now_ms);
    connection.execute(
        "INSERT INTO notes (id, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
        params![id, body, now_ms, now_ms],
    )?;
    Ok(Note {
        id,
        body: body.to_owned(),
        created_at: now_ms as f64,
        updated_at: now_ms as f64,
    })
}

/// Updates an existing note. If `body` is blank/whitespace-only, the note is deleted and `None` is returned.
pub fn update(
    connection: &Connection,
    id: &str,
    body: &str,
    now_ms: i64,
) -> Result<Option<Note>, StoreError> {
    validate_id(id)?;
    validate_body(body)?;
    if body.trim().is_empty() {
        delete(connection, id)?;
        return Ok(None);
    }
    let changed = connection.execute(
        "UPDATE notes SET body = ?1, updated_at = ?2 WHERE id = ?3",
        params![body, now_ms, id],
    )?;
    if changed == 0 {
        return Err(StoreError::Invalid("note was not found"));
    }
    let note = connection.query_row(
        "SELECT id, body, created_at, updated_at FROM notes WHERE id = ?1",
        params![id],
        |row| {
            Ok(Note {
                id: row.get(0)?,
                body: row.get(1)?,
                created_at: row.get::<_, i64>(2)? as f64,
                updated_at: row.get::<_, i64>(3)? as f64,
            })
        },
    )?;
    Ok(Some(note))
}

pub fn delete(connection: &Connection, id: &str) -> Result<(), StoreError> {
    validate_id(id)?;
    connection.execute("DELETE FROM notes WHERE id = ?1", params![id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;

    #[test]
    fn notes_crud_ordering_and_empty_auto_delete() {
        let db = Db::open_in_memory().unwrap();
        let n1 = db
            .transaction(|c| create(c, "First note\nbody", 100))
            .unwrap();
        let n2 = db.transaction(|c| create(c, "Second note", 200)).unwrap();
        let items = db.transaction(list).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, n2.id);

        // Updating n1 moves it to the top.
        let updated = db
            .transaction(|c| update(c, &n1.id, "Updated first", 300))
            .unwrap()
            .unwrap();
        assert_eq!(updated.updated_at, 300.0);
        let items = db.transaction(list).unwrap();
        assert_eq!(items[0].id, n1.id);

        // Clearing body deletes the note automatically.
        let cleared = db
            .transaction(|c| update(c, &n1.id, "   \n  ", 400))
            .unwrap();
        assert!(cleared.is_none());
        let items = db.transaction(list).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, n2.id);

        db.transaction(|c| delete(c, &n2.id)).unwrap();
        assert!(db.transaction(list).unwrap().is_empty());
    }

    #[test]
    fn notes_enforce_character_cap_and_200_note_limit() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.transaction(|c| create(c, "   ", 1)).is_err());

        let exact = "a".repeat(MAX_NOTE_BODY_CHARS);
        let created = db.transaction(|c| create(c, &exact, 1)).unwrap();
        assert_eq!(created.body.chars().count(), MAX_NOTE_BODY_CHARS);

        let too_long = "a".repeat(MAX_NOTE_BODY_CHARS + 1);
        assert!(db.transaction(|c| create(c, &too_long, 2)).is_err());
        assert!(db
            .transaction(|c| update(c, &created.id, &too_long, 3))
            .is_err());

        for i in 1..MAX_NOTES {
            db.transaction(|c| create(c, "ok", 10 + i as i64)).unwrap();
        }
        assert_eq!(db.transaction(list).unwrap().len(), MAX_NOTES);
        assert!(db.transaction(|c| create(c, "one too many", 999)).is_err());
    }
}

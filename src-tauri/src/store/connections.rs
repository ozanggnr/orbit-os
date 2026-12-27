//! Non-secret Connections data (migration 0006, ADR-0036): the Google client id and token fingerprint,
//! the calendar feed list and the expanded-event cache. Feed URLs and the client secret are never here;
//! they live in the credential store.

use rusqlite::{params, Connection, OptionalExtension};

use super::StoreError;

pub const MAX_FEEDS: usize = 5;
pub const MAX_FEED_NAME_CHARS: usize = 60;

pub const KEY_GOOGLE_CLIENT_ID: &str = "google_client_id";
pub const KEY_GOOGLE_TOKEN_CLIENT: &str = "google_token_client";

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT value FROM connection_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO connection_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn delete_setting(conn: &Connection, key: &str) -> Result<(), StoreError> {
    conn.execute("DELETE FROM connection_settings WHERE key = ?1", [key])?;
    Ok(())
}

/// One feed row. The URL is not part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRow {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub position: u32,
    pub added_at: i64,
    pub last_ok_at: Option<i64>,
    pub last_error: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub event_count: u32,
}

/// Trims, collapses inner whitespace and caps the length. `None` when nothing is left.
pub fn clean_feed_name(raw: &str) -> Option<String> {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = collapsed
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_FEED_NAME_CHARS)
        .collect();
    (!name.trim().is_empty()).then_some(name)
}

fn row_to_feed(row: &rusqlite::Row<'_>) -> rusqlite::Result<FeedRow> {
    Ok(FeedRow {
        id: row.get(0)?,
        name: row.get(1)?,
        enabled: row.get::<_, i64>(2)? != 0,
        position: row.get(3)?,
        added_at: row.get(4)?,
        last_ok_at: row.get(5)?,
        last_error: row.get(6)?,
        etag: row.get(7)?,
        last_modified: row.get(8)?,
        event_count: row.get(9)?,
    })
}

const FEED_COLUMNS: &str =
    "id, name, enabled, position, added_at, last_ok_at, last_error, etag, last_modified, event_count";

pub fn list_feeds(conn: &Connection) -> Result<Vec<FeedRow>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {FEED_COLUMNS} FROM calendar_feeds ORDER BY position ASC, added_at ASC"
    ))?;
    let rows = stmt
        .query_map([], row_to_feed)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get_feed(conn: &Connection, id: &str) -> Result<Option<FeedRow>, StoreError> {
    Ok(conn
        .query_row(
            &format!("SELECT {FEED_COLUMNS} FROM calendar_feeds WHERE id = ?1"),
            [id],
            row_to_feed,
        )
        .optional()?)
}

/// Adds a feed at the end of the list. Refuses a sixth feed and an empty name.
pub fn insert_feed(
    conn: &Connection,
    id: &str,
    name: &str,
    now_secs: i64,
) -> Result<FeedRow, StoreError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM calendar_feeds", [], |r| r.get(0))?;
    if count as usize >= MAX_FEEDS {
        return Err(StoreError::Invalid("at most 5 calendar feeds"));
    }
    let name = clean_feed_name(name).ok_or(StoreError::Invalid("feed name is empty"))?;
    conn.execute(
        "INSERT INTO calendar_feeds (id, name, enabled, position, added_at)
         VALUES (?1, ?2, 1, ?3, ?4)",
        params![id, name, count, now_secs],
    )?;
    get_feed(conn, id)?.ok_or(StoreError::Invalid("feed was not saved"))
}

pub fn rename_feed(conn: &Connection, id: &str, name: &str) -> Result<bool, StoreError> {
    let name = clean_feed_name(name).ok_or(StoreError::Invalid("feed name is empty"))?;
    Ok(conn.execute(
        "UPDATE calendar_feeds SET name = ?2 WHERE id = ?1",
        params![id, name],
    )? > 0)
}

pub fn set_feed_enabled(conn: &Connection, id: &str, enabled: bool) -> Result<bool, StoreError> {
    Ok(conn.execute(
        "UPDATE calendar_feeds SET enabled = ?2 WHERE id = ?1",
        params![id, i64::from(enabled)],
    )? > 0)
}

/// Success: stores the validators and the event count, clears the error.
pub fn record_feed_ok(
    conn: &Connection,
    id: &str,
    now_secs: i64,
    etag: Option<&str>,
    last_modified: Option<&str>,
    event_count: u32,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE calendar_feeds SET last_ok_at = ?2, last_error = NULL, etag = ?3,
                last_modified = ?4, event_count = ?5 WHERE id = ?1",
        params![id, now_secs, etag, last_modified, event_count],
    )?;
    Ok(())
}

/// Failure: keeps the last good data and validators, stores only the closed error kind.
pub fn record_feed_error(conn: &Connection, id: &str, kind: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE calendar_feeds SET last_error = ?2 WHERE id = ?1",
        params![id, kind],
    )?;
    Ok(())
}

/// Removes the feed row and its cache.
pub fn delete_feed(conn: &Connection, id: &str) -> Result<bool, StoreError> {
    conn.execute("DELETE FROM feed_cache WHERE feed_id = ?1", [id])?;
    let removed = conn.execute("DELETE FROM calendar_feeds WHERE id = ?1", [id])? > 0;
    if removed {
        // Keep positions dense so the next insert never collides with the ordering.
        conn.execute(
            "UPDATE calendar_feeds SET position = (
                 SELECT COUNT(*) FROM calendar_feeds AS o
                 WHERE o.position < calendar_feeds.position
                    OR (o.position = calendar_feeds.position AND o.added_at < calendar_feeds.added_at))",
            [],
        )?;
    }
    Ok(removed)
}

pub fn delete_all_feeds(conn: &Connection) -> Result<(), StoreError> {
    conn.execute("DELETE FROM feed_cache", [])?;
    conn.execute("DELETE FROM calendar_feeds", [])?;
    Ok(())
}

pub fn load_cache(conn: &Connection, id: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT json FROM feed_cache WHERE feed_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn save_cache(conn: &Connection, id: &str, json: &str) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO feed_cache (feed_id, json) VALUES (?1, ?2)
         ON CONFLICT(feed_id) DO UPDATE SET json = excluded.json",
        params![id, json],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Db;

    fn db() -> Db {
        Db::open_in_memory().unwrap()
    }

    #[test]
    fn settings_round_trip_and_delete() {
        let db = db();
        db.transaction(|c| {
            assert_eq!(get_setting(c, KEY_GOOGLE_CLIENT_ID)?, None);
            set_setting(c, KEY_GOOGLE_CLIENT_ID, "one")?;
            set_setting(c, KEY_GOOGLE_CLIENT_ID, "two")?;
            assert_eq!(
                get_setting(c, KEY_GOOGLE_CLIENT_ID)?.as_deref(),
                Some("two")
            );
            delete_setting(c, KEY_GOOGLE_CLIENT_ID)?;
            assert_eq!(get_setting(c, KEY_GOOGLE_CLIENT_ID)?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn feeds_are_capped_ordered_renamed_and_removed() {
        let db = db();
        db.transaction(|c| {
            for n in 0..MAX_FEEDS {
                insert_feed(
                    c,
                    &format!("{n:016x}"),
                    &format!("Feed {n}"),
                    100 + n as i64,
                )?;
            }
            assert!(insert_feed(c, &format!("{:016x}", 99), "Sixth", 1).is_err());
            assert!(insert_feed(c, "abcdefabcdefabcd", "   ", 1).is_err());
            assert!(rename_feed(c, &format!("{:016x}", 1), "  Work   cal ")?);
            assert_eq!(
                get_feed(c, &format!("{:016x}", 1))?.unwrap().name,
                "Work cal"
            );
            assert!(delete_feed(c, &format!("{:016x}", 0))?);
            let rows = list_feeds(c)?;
            assert_eq!(rows.len(), 4);
            assert_eq!(
                rows.iter().map(|r| r.position).collect::<Vec<_>>(),
                [0, 1, 2, 3]
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn status_cache_and_cascade() {
        let db = db();
        db.transaction(|c| {
            let id = "0123456789abcdef";
            insert_feed(c, id, "Work", 1)?;
            record_feed_error(c, id, "network")?;
            assert_eq!(
                get_feed(c, id)?.unwrap().last_error.as_deref(),
                Some("network")
            );
            record_feed_ok(c, id, 50, Some("\"v1\""), Some("Mon"), 3)?;
            let row = get_feed(c, id)?.unwrap();
            assert_eq!(
                (row.last_ok_at, row.last_error, row.event_count),
                (Some(50), None, 3)
            );
            save_cache(c, id, "[]")?;
            assert_eq!(load_cache(c, id)?.as_deref(), Some("[]"));
            assert!(set_feed_enabled(c, id, false)?);
            assert!(!get_feed(c, id)?.unwrap().enabled);
            delete_feed(c, id)?;
            assert_eq!(load_cache(c, id)?, None);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_feed_name("  a \n b ").as_deref(), Some("a b"));
        assert_eq!(
            clean_feed_name(&"x".repeat(200)).unwrap().chars().count(),
            60
        );
        assert_eq!(clean_feed_name("\u{7}\u{8}"), None);
    }
}

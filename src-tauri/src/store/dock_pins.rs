//! Bottom dock pinned apps repository (migration 0005, ADR-0026).
//! Stores only validated `apps:<slug>` planet IDs or `exe:<16-hex>` opaque hashes — never raw
//! filesystem paths or process names.

use rusqlite::{params, Connection};

use super::StoreError;

pub const MAX_DOCK_PINS: usize = 24;
pub const MAX_SEED_FAVORITES: usize = 8;

/// Validates a dock pin key (`apps:<slug>` or `exe:<16-hex>`). Refuses paths, spaces, or control chars.
pub fn is_valid_pin_key(key: &str) -> bool {
    if key.len() > 256
        || key
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }
    if let Some(slug) = key.strip_prefix("apps:") {
        return !slug.is_empty()
            && slug
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
    }
    if let Some(hex) = key.strip_prefix("exe:") {
        return hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    false
}

/// Lists pinned keys in display order (`position ASC`).
pub fn list(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt = conn.prepare("SELECT pin_key FROM dock_pins ORDER BY position ASC")?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Replaces the entire ordered pin list after validating uniqueness, key format, and max cap.
pub fn replace_all(conn: &Connection, keys: &[String]) -> Result<Vec<String>, StoreError> {
    if keys.len() > MAX_DOCK_PINS {
        return Err(StoreError::Invalid("dock supports at most 24 pinned apps"));
    }
    for (idx, key) in keys.iter().enumerate() {
        if !is_valid_pin_key(key) {
            return Err(StoreError::Invalid("dock pin key is not valid"));
        }
        if keys[..idx].iter().any(|prev| prev == key) {
            return Err(StoreError::Invalid("duplicate dock pin key"));
        }
    }
    conn.execute("DELETE FROM dock_pins", [])?;
    for (pos, key) in keys.iter().enumerate() {
        conn.execute(
            "INSERT INTO dock_pins (pin_key, position) VALUES (?1, ?2)",
            params![key, pos as i64],
        )?;
    }
    conn.execute("UPDATE dock_meta SET seeded = 1 WHERE id = 1", [])?;
    Ok(keys.to_vec())
}

/// Appends `key` to the end of `dock_pins` if not already pinned.
pub fn pin(conn: &Connection, key: &str) -> Result<Vec<String>, StoreError> {
    if !is_valid_pin_key(key) {
        return Err(StoreError::Invalid("dock pin key is not valid"));
    }
    let mut current = list(conn)?;
    if current.iter().any(|existing| existing == key) {
        return Ok(current);
    }
    if current.len() >= MAX_DOCK_PINS {
        return Err(StoreError::Invalid("dock supports at most 24 pinned apps"));
    }
    current.push(key.to_owned());
    replace_all(conn, &current)
}

/// Removes `key` from `dock_pins` and compacts positions.
pub fn unpin(conn: &Connection, key: &str) -> Result<Vec<String>, StoreError> {
    if !is_valid_pin_key(key) {
        return Err(StoreError::Invalid("dock pin key is not valid"));
    }
    let mut current = list(conn)?;
    current.retain(|existing| existing != key);
    replace_all(conn, &current)
}

/// On first enable (when `dock_meta.seeded == 0`), seeds up to 8 apps from `app_favorites`.
pub fn seed_from_favorites_if_needed(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let seeded: i64 = conn
        .query_row("SELECT seeded FROM dock_meta WHERE id = 1", [], |r| {
            r.get(0)
        })
        .unwrap_or(1);
    if seeded != 0 {
        return list(conn);
    }
    let existing = list(conn)?;
    if !existing.is_empty() {
        conn.execute("UPDATE dock_meta SET seeded = 1 WHERE id = 1", [])?;
        return Ok(existing);
    }
    let mut stmt = conn.prepare(
        "SELECT planet_id FROM app_favorites ORDER BY added_at ASC, planet_id ASC LIMIT ?1",
    )?;
    let favs: Vec<String> = stmt
        .query_map(params![MAX_SEED_FAVORITES as i64], |r| {
            r.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|id| is_valid_pin_key(id))
        .collect();
    if favs.is_empty() {
        // Leave seeded = 0 until Favorites exist or the user explicitly edits pins.
        return Ok(Vec::new());
    }
    replace_all(conn, &favs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Db;

    #[test]
    fn validates_pin_keys_and_rejects_paths_and_junk() {
        assert!(is_valid_pin_key("apps:vscode"));
        assert!(is_valid_pin_key("apps:ms_edge-1.2"));
        assert!(is_valid_pin_key("exe:0123456789abcdef"));

        for bad in [
            "",
            "apps:",
            "apps:../etc",
            "git:repo",
            "exe:not-hex",
            "exe:1234",
            r"C:\Windows\notepad.exe",
            "apps:has space",
        ] {
            assert!(!is_valid_pin_key(bad), "expected reject for {bad}");
        }
    }

    #[test]
    fn seeds_at_most_8_favorites_once_and_does_not_reseed_after_clear() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| {
            for i in 0..12 {
                c.execute(
                    "INSERT INTO app_favorites (planet_id, added_at) VALUES (?1, ?2)",
                    params![format!("apps:app-{i:02}"), 1000 + i],
                )?;
            }
            let seeded = seed_from_favorites_if_needed(c)?;
            assert_eq!(seeded.len(), 8);
            assert_eq!(seeded[0], "apps:app-00");
            assert_eq!(seeded[7], "apps:app-07");

            // User clears all pins; seeding must NOT re-populate on next call.
            replace_all(c, &[])?;
            assert!(seed_from_favorites_if_needed(c)?.is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn pin_unpin_reorder_and_enforce_24_cap() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| {
            for i in 0..MAX_DOCK_PINS {
                pin(c, &format!("apps:p{i}"))?;
            }
            assert!(pin(c, "apps:overflow").is_err());
            let after_unpin = unpin(c, "apps:p0")?;
            assert_eq!(after_unpin.len(), MAX_DOCK_PINS - 1);
            assert_eq!(after_unpin[0], "apps:p1");

            // Reorder first two
            let mut reordered = after_unpin.clone();
            reordered.swap(0, 1);
            let saved = replace_all(c, &reordered)?;
            assert_eq!(saved[0], "apps:p2");
            assert_eq!(saved[1], "apps:p1");
            assert_eq!(list(c)?, saved);
            Ok(())
        })
        .unwrap();
    }
}

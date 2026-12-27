//! Tests for `store::open`: upgrades from every older schema, backups, a newer database, a
//! corrupt file and a locked file. Each test works in its own temporary folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use rusqlite::Connection;

use super::*;
use crate::store::db::{migrate, user_version, MIGRATIONS};
use crate::store::{dock_pins, notes, orbit_apps, pins, todos, usage};

fn quick() -> OpenPolicy {
    OpenPolicy {
        attempts: 3,
        delay: Duration::ZERO,
        busy_timeout: Duration::from_millis(20),
        sleep: |_| {},
    }
}

fn files_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Rows for every table that exists at `version`. The statements use no column that a later
/// migration adds, so the same text works at every version.
fn seed(connection: &Connection, version: usize) {
    let mut statements = vec![
        "INSERT INTO settings (key, value_json) VALUES ('theme', '\"dark\"')",
        "INSERT INTO planet_pins (planet_id, orbit, slot) VALUES ('apps:pinned', 'inner', 3)",
        "INSERT INTO planet_pins (planet_id, orbit, hidden) VALUES ('apps:hidden', 'inner', 1)",
        "INSERT INTO usage (planet_id, last_used, count) VALUES ('apps:used', 500, 4)",
        "INSERT INTO provider_state (provider_id, enabled) VALUES ('apps', 1)",
        "INSERT INTO provider_cache (provider_id, planet_id, spec_json, fetched_at) \
         VALUES ('apps', 'apps:cached', '{}', 7)",
    ];
    if version >= 3 {
        statements.extend([
            "INSERT INTO app_favorites (planet_id, added_at) VALUES ('apps:fav', 11)",
            "INSERT INTO app_launches (planet_id, launched_at) VALUES ('apps:fav', 12)",
            "INSERT INTO app_auto_added (planet_id, added_at) VALUES ('apps:auto', 13)",
        ]);
    }
    if version >= 4 {
        statements.extend([
            "INSERT INTO notes (id, body, created_at, updated_at) VALUES ('n1', 'Title', 1, 2)",
            "INSERT INTO todos (id, text, done, created_at) VALUES ('t1', 'Write tests', 1, 3)",
        ]);
    }
    if version >= 5 {
        statements.push("INSERT INTO dock_pins (pin_key, position) VALUES ('apps:dock', 0)");
        statements.push("UPDATE dock_meta SET seeded = 1");
    }
    for statement in statements {
        connection.execute(statement, []).unwrap();
    }
}

/// A database file as an older build of the app left it: real migrations up to `version`.
fn fixture(folder: &Path, version: usize) -> PathBuf {
    let path = folder.join("orbit.db");
    let mut connection = Connection::open(&path).unwrap();
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .unwrap();
    migrate(&mut connection, &MIGRATIONS[..version]).unwrap();
    assert_eq!(user_version(&connection).unwrap(), version as u32);
    seed(&connection, version);
    path
}

fn names_of_indexes(db: &Db) -> Vec<String> {
    db.transaction(|c| {
        let mut statement = c.prepare(
            "SELECT name FROM sqlite_schema WHERE type = 'index' AND name LIKE 'idx_%' ORDER BY name",
        )?;
        let names = statement
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(names)
    })
    .unwrap()
}

#[test]
fn every_older_schema_upgrades_with_its_data_its_indexes_and_working_queries() {
    for version in 1..=MIGRATIONS.len() {
        let folder = tempfile::tempdir().unwrap();
        let path = fixture(folder.path(), version);

        let opened = open_safely(&path, 1_000, &quick()).unwrap();
        let db = opened.db;

        assert_eq!(opened.notice, None, "v{version}");
        let head = db.transaction(|c| Ok(user_version(c)?)).unwrap();
        assert_eq!(head, MIGRATIONS.len() as u32, "v{version}");
        assert_eq!(
            names_of_indexes(&db),
            [
                "idx_app_launches_planet_time",
                "idx_calendar_feeds_position",
                "idx_dock_pins_position",
                "idx_notes_updated_at",
                "idx_todos_order"
            ],
            "v{version}"
        );
        db.transaction(|c| {
            // Rows that existed since version 1.
            let all_pins = pins::list(c)?;
            assert_eq!(all_pins.len(), 2, "v{version}");
            let all_usage = usage::all(c)?;
            assert_eq!(all_usage.len(), 1, "v{version}");
            let theme: String = c.query_row(
                "SELECT value_json FROM settings WHERE key = 'theme'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(theme, "\"dark\"", "v{version}");
            // The column version 2 added is readable. Migration 2 fills it from the old data; a row
            // written after that migration keeps its default.
            let last_seen: i64 = c.query_row(
                "SELECT last_seen FROM usage WHERE planet_id = 'apps:used'",
                [],
                |row| row.get(0),
            )?;
            assert_eq!(last_seen, if version == 1 { 500 } else { 0 }, "v{version}");
            // Tables a later version adds exist, and hold the seeded rows only if they could.
            let favorites = orbit_apps::list_favorites(c)?.len();
            let auto = orbit_apps::list_auto_added(c)?.len();
            let notes = notes::list(c)?.len();
            let todo_items = todos::list(c)?.len();
            let pinned = dock_pins::list(c)?.len();
            assert_eq!(favorites, usize::from(version >= 3), "v{version}");
            assert_eq!(auto, usize::from(version >= 3), "v{version}");
            assert_eq!(notes, usize::from(version >= 4), "v{version}");
            assert_eq!(todo_items, usize::from(version >= 4), "v{version}");
            assert_eq!(pinned, usize::from(version >= 5), "v{version}");
            // Version 6 adds the Connections tables, empty.
            let feeds = crate::store::connections::list_feeds(c)?.len();
            assert_eq!(feeds, 0, "v{version}");
            // A write through the same repository functions works on the migrated file.
            notes::create(c, "after the upgrade", 9)?;
            todos::create(c, "after the upgrade", None, 9)?;
            Ok(())
        })
        .unwrap();

        let backups: Vec<String> = files_in(folder.path())
            .into_iter()
            .filter(|name| name.starts_with("orbit.db.bak-"))
            .collect();
        if version < MIGRATIONS.len() {
            assert_eq!(backups, [format!("orbit.db.bak-000000001000-v{version}")]);
        } else {
            assert!(backups.is_empty(), "no backup when nothing is pending");
        }
    }
}

#[test]
fn the_backup_is_a_complete_snapshot_even_before_the_log_was_folded_in() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), 2);
    // The fixture connection is still open and its rows may live only in the log file.
    let opened = open_safely(&path, 42, &quick()).unwrap();
    drop(opened);

    let backup = Connection::open(folder.path().join("orbit.db.bak-000000000042-v2")).unwrap();
    assert_eq!(user_version(&backup).unwrap(), 2);
    let rows: i64 = backup
        .query_row("SELECT count(*) FROM planet_pins", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 2);
}

#[test]
fn only_the_newest_two_backups_stay_and_other_files_are_never_touched() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), 3);
    fs::write(folder.path().join("orbit.db.bak-notes.txt"), "mine").unwrap();
    fs::write(folder.path().join("other.db.bak-000000000001-v1"), "theirs").unwrap();
    for stamp in [10, 20, 30] {
        back_up(&path, 3, stamp, Duration::from_millis(20)).unwrap();
    }

    let names = files_in(folder.path());
    assert!(!names.contains(&"orbit.db.bak-000000000010-v3".to_owned()));
    assert!(names.contains(&"orbit.db.bak-000000000020-v3".to_owned()));
    assert!(names.contains(&"orbit.db.bak-000000000030-v3".to_owned()));
    assert!(names.contains(&"orbit.db.bak-notes.txt".to_owned()));
    assert!(names.contains(&"other.db.bak-000000000001-v1".to_owned()));
}

#[test]
fn a_backup_that_cannot_be_written_stops_the_migration() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), 1);
    // A folder where the snapshot file has to go.
    fs::create_dir(folder.path().join("orbit.db.bak-000000000005-v1")).unwrap();

    let refused = open_safely(&path, 5, &quick());

    assert!(refused.is_err());
    let connection = Connection::open(&path).unwrap();
    assert_eq!(
        user_version(&connection).unwrap(),
        1,
        "the file was not migrated"
    );
}

#[test]
fn a_database_from_a_newer_app_is_refused_and_left_byte_for_byte() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), MIGRATIONS.len());
    {
        let connection = Connection::open(&path).unwrap();
        connection.pragma_update(None, "user_version", 99).unwrap();
    }
    let before = fs::read(&path).unwrap();
    let names_before = files_in(folder.path());

    let refused = open_safely(&path, 7, &quick());

    assert!(matches!(
        refused,
        Err(StoreError::SchemaTooNew { found: 99, supported }) if supported == MIGRATIONS.len() as u32
    ));
    assert_eq!(fs::read(&path).unwrap(), before, "the file was modified");
    let created: Vec<String> = files_in(folder.path())
        .into_iter()
        .filter(|name| !names_before.contains(name))
        .collect();
    assert!(
        created
            .iter()
            .all(|name| name.ends_with("-shm") || name.ends_with("-wal")),
        "unexpected new files: {created:?}"
    );
    assert!(!files_in(folder.path())
        .iter()
        .any(|n| n.contains("bak") || n.contains("corrupt")));
}

#[test]
fn a_garbage_file_is_moved_aside_and_a_fresh_database_starts() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("orbit.db");
    let garbage = vec![0xAB_u8; 5000];
    fs::write(&path, &garbage).unwrap();
    fs::write(folder.path().join("orbit.db-wal"), b"stale log").unwrap();

    let opened = open_safely(&path, 1234, &quick()).unwrap();

    assert_eq!(opened.notice, Some(OpenNotice::RecoveredFromCorruption));
    assert_eq!(
        fs::read(folder.path().join("orbit.db.corrupt-1234")).unwrap(),
        garbage
    );
    assert_eq!(
        fs::read(folder.path().join("orbit.db.corrupt-1234-wal")).unwrap(),
        b"stale log"
    );
    let head = opened.db.transaction(|c| Ok(user_version(c)?)).unwrap();
    assert_eq!(head, MIGRATIONS.len() as u32);
    let notes = opened.db.transaction(notes::list).unwrap();
    assert!(notes.is_empty());
}

#[test]
fn a_database_broken_in_the_middle_is_detected_too() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), MIGRATIONS.len());
    {
        // Fold the log in and close, so the damage below hits the real pages.
        let connection = Connection::open(&path).unwrap();
        connection
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .unwrap();
    }
    let mut bytes = fs::read(&path).unwrap();
    assert!(
        bytes.len() > 4096 * 4,
        "the fixture is bigger than the damage"
    );
    for byte in &mut bytes[4096..4096 * 4] {
        *byte = 0xFF;
    }
    fs::write(&path, bytes).unwrap();

    let opened = open_safely(&path, 9, &quick()).unwrap();

    assert_eq!(opened.notice, Some(OpenNotice::RecoveredFromCorruption));
    assert!(folder.path().join("orbit.db.corrupt-9").exists());
}

#[test]
fn two_recoveries_in_the_same_second_keep_both_files() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("orbit.db");
    for round in 0..2_u8 {
        fs::write(&path, vec![round + 1; 3000]).unwrap();
        open_safely(&path, 5, &quick()).unwrap();
        fs::remove_file(&path).unwrap();
        let _ = fs::remove_file(folder.path().join("orbit.db-wal"));
        let _ = fs::remove_file(folder.path().join("orbit.db-shm"));
    }
    assert_eq!(
        fs::read(folder.path().join("orbit.db.corrupt-5")).unwrap(),
        vec![1; 3000]
    );
    assert_eq!(
        fs::read(folder.path().join("orbit.db.corrupt-5-1")).unwrap(),
        vec![2; 3000]
    );
}

#[test]
fn a_first_start_makes_no_backup_and_no_notice() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("data").join("orbit.db");

    let opened = open_safely(&path, 1, &quick()).unwrap();

    assert_eq!(opened.notice, None);
    assert!(!files_in(path.parent().unwrap())
        .iter()
        .any(|n| n.contains(".bak-")));
}

static SLEEPS: AtomicU32 = AtomicU32::new(0);

#[test]
fn a_locked_database_is_retried_a_bounded_number_of_times_and_then_reported() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), MIGRATIONS.len());
    let holder = Connection::open(&path).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    let policy = OpenPolicy {
        sleep: |_| {
            SLEEPS.fetch_add(1, Ordering::SeqCst);
        },
        ..quick()
    };

    let refused = open_safely(&path, 1, &policy);

    assert!(matches!(refused, Err(StoreError::Locked)));
    assert_eq!(SLEEPS.load(Ordering::SeqCst), policy.attempts - 1);
    drop(holder);
}

static HOLDER: Mutex<Option<Connection>> = Mutex::new(None);

#[test]
fn a_lock_that_goes_away_between_tries_lets_the_start_succeed() {
    let folder = tempfile::tempdir().unwrap();
    let path = fixture(folder.path(), MIGRATIONS.len());
    let holder = Connection::open(&path).unwrap();
    holder.execute_batch("BEGIN IMMEDIATE").unwrap();
    *HOLDER.lock().unwrap() = Some(holder);
    let policy = OpenPolicy {
        sleep: |_| {
            // The other program lets go while we wait.
            drop(HOLDER.lock().unwrap().take());
        },
        ..quick()
    };

    let opened = open_safely(&path, 1, &policy).unwrap();

    assert_eq!(count_rows(&opened.db, "settings"), 1);
}

fn count_rows(db: &Db, table: &str) -> i64 {
    db.transaction(|c| {
        Ok(
            c.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                row.get(0)
            })?,
        )
    })
    .unwrap()
}

#[test]
fn a_clean_exit_folds_the_log_into_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("orbit.db");
    let db = open_safely(&path, 1, &quick()).unwrap().db;
    db.transaction(|c| {
        notes::create(c, "kept", 1)?;
        Ok(())
    })
    .unwrap();
    let log = folder.path().join("orbit.db-wal");
    assert!(
        fs::metadata(&log).unwrap().len() > 0,
        "the write is in the log"
    );

    db.checkpoint();

    assert_eq!(fs::metadata(&log).map_or(0, |meta| meta.len()), 0);
    let alone =
        Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let rows: i64 = alone
        .query_row("SELECT count(*) FROM notes", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 1);
}

#[test]
fn backup_names_are_recognised_exactly() {
    let prefix = "orbit.db.bak-";
    assert!(is_backup_name("orbit.db.bak-000000001000-v3", prefix));
    assert!(!is_backup_name("orbit.db.bak-1000-v3", prefix));
    assert!(!is_backup_name("orbit.db.bak-000000001000-v", prefix));
    assert!(!is_backup_name("orbit.db.bak-00000000100x-v3", prefix));
    assert!(!is_backup_name("orbit.db.bak-000000001000", prefix));
    assert!(!is_backup_name("orbit.db.corrupt-5", prefix));
}

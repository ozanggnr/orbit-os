//! Connection setup and numbered migrations.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};

use super::StoreError;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Migration `n` (1-based position) brings the database to `user_version = n`. Append only.
pub(super) const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_init.sql"),
    include_str!("../../migrations/0002_last_seen.sql"),
    include_str!("../../migrations/0003_orbit_apps.sql"),
    include_str!("../../migrations/0004_island.sql"),
    include_str!("../../migrations/0005_dock.sql"),
    include_str!("../../migrations/0006_connections.sql"),
    include_str!("../../migrations/0007_todo_due.sql"),
    include_str!("../../migrations/0008_todo_reminders.sql"),
];

/// The application database: one connection, shared behind an `Arc<Mutex<_>>`.
#[derive(Clone)]
pub struct Db {
    connection: Arc<Mutex<Connection>>,
}

impl Db {
    /// Opens (or creates) the database file in WAL mode and runs pending migrations.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        Self::open_with(path, BUSY_TIMEOUT)
    }

    /// Like [`Db::open`], with a shorter wait for a lock held by another program. The normal wait
    /// is restored once the database is ready. Startup goes through `store::open::open_safely`.
    pub fn open_with(path: &Path, open_timeout: Duration) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::prepare(Connection::open(path)?, open_timeout)
    }

    /// For tests, and as a stand-in while the real database cannot be opened.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::prepare(Connection::open_in_memory()?, BUSY_TIMEOUT)
    }

    fn prepare(mut connection: Connection, open_timeout: Duration) -> Result<Self, StoreError> {
        connection.busy_timeout(open_timeout)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        migrate(&mut connection, MIGRATIONS)?;
        connection.busy_timeout(BUSY_TIMEOUT)?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    /// Folds the write-ahead log into the database file and truncates it. Called on a clean exit,
    /// so the file on disk is complete by itself. A failure is logged, never fatal.
    pub fn checkpoint(&self) {
        let connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let done = connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            row.get::<_, i64>(0)
        });
        match done {
            Ok(0) => {}
            Ok(_) => tracing::warn!("the database log could not be fully folded in on exit"),
            Err(error) => tracing::warn!(%error, "the database log could not be checkpointed"),
        }
    }

    /// Runs `work` in one transaction. It commits on `Ok` and rolls back on `Err` or panic,
    /// so a poisoned mutex still guards a consistent connection.
    ///
    /// It takes the write lock at once. A deferred transaction that reads and then writes would fail
    /// with `SQLITE_BUSY` without waiting if a second app process wrote in between.
    pub fn transaction<T>(
        &self,
        work: impl FnOnce(&Connection) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut connection = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let value = work(&transaction)?;
        transaction.commit()?;
        Ok(value)
    }
}

pub(super) fn user_version(connection: &Connection) -> Result<u32, rusqlite::Error> {
    connection.pragma_query_value(None, "user_version", |row| row.get(0))
}

/// The newest schema version this build knows.
pub(super) fn supported_version() -> u32 {
    MIGRATIONS.len() as u32
}

fn has_foreign_key_violations(connection: &Connection) -> Result<bool, rusqlite::Error> {
    connection.prepare("PRAGMA foreign_key_check")?.exists([])
}

/// Applies pending migrations. Each one runs in its own immediate transaction together with its
/// version bump, so a failure leaves the database at the last complete version.
///
/// Foreign keys are off meanwhile, because dropping a parent table in a table rebuild would delete
/// its children. They are checked before each commit, and switched on at the end.
pub(super) fn migrate(connection: &mut Connection, migrations: &[&str]) -> Result<(), StoreError> {
    let supported = migrations.len() as u32;
    connection.pragma_update(None, "foreign_keys", false)?;
    for (version, sql) in (1u32..).zip(migrations) {
        let failed = |source| StoreError::Migration { version, source };
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(failed)?;
        // Read inside the write lock: another process may have migrated meanwhile.
        if user_version(&transaction).map_err(failed)? >= version {
            continue;
        }
        transaction.execute_batch(sql).map_err(failed)?;
        if has_foreign_key_violations(&transaction).map_err(failed)? {
            return Err(StoreError::ForeignKeys { version });
        }
        transaction
            .pragma_update(None, "user_version", version)
            .map_err(failed)?;
        transaction.commit().map_err(failed)?;
    }
    let found = user_version(connection)?;
    if found > supported {
        return Err(StoreError::SchemaTooNew { found, supported });
    }
    connection.pragma_update(None, "foreign_keys", true)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(db: &Db, table: &str) -> i64 {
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
    fn fresh_database_gets_every_table_in_wal_mode() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(&dir.path().join("nested").join("orbit.db")).unwrap();
        let connection = db.connection.lock().unwrap();

        let tables: Vec<String> = connection
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            tables,
            [
                "app_auto_added",
                "app_favorites",
                "app_launches",
                "calendar_feeds",
                "connection_settings",
                "dock_meta",
                "dock_pins",
                "feed_cache",
                "meta",
                "notes",
                "planet_pins",
                "provider_cache",
                "provider_state",
                "settings",
                "sqlite_sequence",
                "todos",
                "usage"
            ]
        );
        assert_eq!(user_version(&connection).unwrap(), MIGRATIONS.len() as u32);
        let mode: String = connection
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(mode, "wal");
        let foreign_keys: bool = connection
            .pragma_query_value(None, "foreign_keys", |row| row.get(0))
            .unwrap();
        assert!(foreign_keys);
    }

    #[test]
    fn reopening_runs_no_migration_again_and_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orbit.db");
        let first = Db::open(&path).unwrap();
        first
            .transaction(|c| {
                c.execute(
                    "INSERT INTO usage (planet_id, last_used, count) VALUES ('a:1', 5, 1)",
                    [],
                )?;
                Ok(())
            })
            .unwrap();
        drop(first);

        let second = Db::open(&path).unwrap();

        assert_eq!(count(&second, "usage"), 1);
        assert_eq!(count(&second, "meta"), 1);
    }

    #[test]
    fn migration_0002_upgrades_from_0001_and_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..1]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 1);
        connection
            .execute(
                "INSERT INTO planet_pins (planet_id, orbit, slot, hidden) VALUES ('apps:a', 'tools', 3, 0)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO usage (planet_id, last_used, count) VALUES ('apps:a', 12345, 2)",
                [],
            )
            .unwrap();

        migrate(&mut connection, &MIGRATIONS[..2]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 2);
        // Re-running is idempotent.
        migrate(&mut connection, &MIGRATIONS[..2]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 2);

        let pin_seen: i64 = connection
            .query_row(
                "SELECT last_seen FROM planet_pins WHERE planet_id = 'apps:a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let usage_seen: i64 = connection
            .query_row(
                "SELECT last_seen FROM usage WHERE planet_id = 'apps:a'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pin_seen, 0);
        assert_eq!(usage_seen, 12345);
    }

    #[test]
    fn migration_0003_upgrades_from_0002_and_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..2]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 2);
        migrate(&mut connection, &MIGRATIONS[..3]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 3);
        migrate(&mut connection, &MIGRATIONS[..3]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 3);
        connection
            .execute(
                "INSERT INTO app_favorites (planet_id, added_at, last_seen) VALUES ('apps:a', 10, 10)",
                [],
            )
            .unwrap();
        assert!(connection
            .execute(
                "INSERT INTO app_favorites (planet_id, added_at, last_seen) VALUES ('git:repo', 10, 10)",
                [],
            )
            .is_err());
    }

    #[test]
    fn migration_0004_upgrades_from_0003_and_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..3]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 3);
        migrate(&mut connection, &MIGRATIONS[..4]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 4);
        migrate(&mut connection, &MIGRATIONS[..4]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 4);
        connection
            .execute(
                "INSERT INTO notes (id, body, created_at, updated_at) VALUES ('n1', 'hello', 1, 1)",
                [],
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO todos (id, text, created_at) VALUES ('t1', 'task', 1)",
                [],
            )
            .unwrap();
        let source: String = connection
            .query_row("SELECT source FROM todos WHERE id = 't1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(source, "local");
        assert!(connection
            .execute(
                "INSERT INTO todos (id, text, created_at, source) VALUES ('t2', 'bad', 1, 'other')",
                [],
            )
            .is_err());
    }

    #[test]
    fn migration_0005_upgrades_from_0004_and_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..4]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 4);
        migrate(&mut connection, &MIGRATIONS[..5]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 5);
        migrate(&mut connection, &MIGRATIONS[..5]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 5);
        let seeded: i64 = connection
            .query_row("SELECT seeded FROM dock_meta WHERE id = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(seeded, 0);
    }

    #[test]
    fn migration_0006_upgrades_from_0005_and_is_idempotent() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..5]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 5);
        connection
            .execute(
                "INSERT INTO dock_pins (pin_key, position) VALUES ('apps:keep', 0)",
                [],
            )
            .unwrap();
        migrate(&mut connection, &MIGRATIONS[..6]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 6);
        migrate(&mut connection, &MIGRATIONS[..6]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 6);
        // Existing data survives and the new tables start empty.
        let pins: i64 = connection
            .query_row("SELECT COUNT(*) FROM dock_pins", [], |r| r.get(0))
            .unwrap();
        let feeds: i64 = connection
            .query_row("SELECT COUNT(*) FROM calendar_feeds", [], |r| r.get(0))
            .unwrap();
        assert_eq!((pins, feeds), (1, 0));
        // Constraints: id length, enabled flag, name length.
        let bad = |sql: &str| connection.execute(sql, []).is_err();
        assert!(bad(
            "INSERT INTO calendar_feeds (id, name, position, added_at) VALUES ('short', 'n', 0, 1)"
        ));
        assert!(bad("INSERT INTO calendar_feeds (id, name, enabled, position, added_at) VALUES ('0123456789abcdef', 'n', 2, 0, 1)"));
        assert!(bad("INSERT INTO calendar_feeds (id, name, position, added_at) VALUES ('0123456789abcdef', ' ', 0, 1)"));
    }

    #[test]
    fn migration_0007_adds_the_due_day_and_keeps_existing_tasks() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..6]).unwrap();
        connection
            .execute(
                "INSERT INTO todos (id, text, done, created_at, source) VALUES ('t1', 'Old task', 1, 5, 'local')",
                [],
            )
            .unwrap();
        migrate(&mut connection, &MIGRATIONS[..7]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 7);
        migrate(&mut connection, &MIGRATIONS[..7]).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 7);
        let (text, done, due): (String, i64, Option<String>) = connection
            .query_row(
                "SELECT text, done, due FROM todos WHERE id = 't1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!((text.as_str(), done, due), ("Old task", 1, None));
        let bad = |due: &str| {
            connection
                .execute(
                    "INSERT INTO todos (id, text, created_at, source, due) VALUES (?1, 'x', 1, 'local', ?2)",
                    rusqlite::params![format!("id-{due}"), due],
                )
                .is_err()
        };
        assert!(bad("tomorrow"));
        assert!(bad("2026-1-5"));
        assert!(!bad("2026-12-24"));
    }

    #[test]
    fn migration_0008_adds_reminders_and_keeps_existing_tasks() {
        let mut connection = Connection::open_in_memory().unwrap();
        migrate(&mut connection, &MIGRATIONS[..7]).unwrap();
        connection
            .execute(
                "INSERT INTO todos (id, text, done, created_at, source, due) VALUES ('t1', 'Old task', 0, 5, 'local', '2026-12-24')",
                [],
            )
            .unwrap();
        migrate(&mut connection, MIGRATIONS).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 8);
        migrate(&mut connection, MIGRATIONS).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 8);
        let (text, due, remind_at, notified_at): (
            String,
            Option<String>,
            Option<i64>,
            Option<i64>,
        ) = connection
            .query_row(
                "SELECT text, due, remind_at, notified_at FROM todos WHERE id = 't1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            (text.as_str(), due.as_deref(), remind_at, notified_at),
            ("Old task", Some("2026-12-24"), None, None)
        );
        let bad = |column: &str, value: i64| {
            connection
                .execute(
                    &format!("UPDATE todos SET {column} = ?1 WHERE id = 't1'"),
                    rusqlite::params![value],
                )
                .is_err()
        };
        assert!(bad("remind_at", 0));
        assert!(bad("notified_at", -5));
        assert!(!bad("remind_at", 1_800_000_000_000));
    }

    #[test]
    fn failed_migration_rolls_back_completely() {
        let mut connection = Connection::open_in_memory().unwrap();
        let broken = [
            "CREATE TABLE a (x)",
            "CREATE TABLE b (x); CREATE TABLE a (x);",
        ];

        let error = migrate(&mut connection, &broken).unwrap_err();

        assert!(matches!(error, StoreError::Migration { version: 2, .. }));
        assert_eq!(user_version(&connection).unwrap(), 1);
        let tables: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
            .unwrap();
        assert_eq!(tables, 1);

        let repaired = ["CREATE TABLE a (x)", "CREATE TABLE b (x)"];
        migrate(&mut connection, &repaired).unwrap();
        assert_eq!(user_version(&connection).unwrap(), 2);
    }

    #[test]
    fn rebuilding_a_parent_table_keeps_its_children() {
        let mut connection = Connection::open_in_memory().unwrap();
        let create = "CREATE TABLE p (id INTEGER PRIMARY KEY);
            CREATE TABLE c (p REFERENCES p (id) ON DELETE CASCADE);
            INSERT INTO p VALUES (1); INSERT INTO c VALUES (1);";
        let rebuild =
            "CREATE TABLE p2 (id INTEGER PRIMARY KEY, x); INSERT INTO p2 (id) SELECT id FROM p;
            DROP TABLE p; ALTER TABLE p2 RENAME TO p;";
        migrate(&mut connection, &[create, rebuild]).unwrap();
        let children: i64 = connection
            .query_row("SELECT count(*) FROM c", [], |row| row.get(0))
            .unwrap();
        assert_eq!(children, 1);

        let orphan = "DELETE FROM p";
        assert!(matches!(
            migrate(&mut connection, &[create, rebuild, orphan]),
            Err(StoreError::ForeignKeys { version: 3 })
        ));
    }

    #[test]
    fn two_processes_that_read_then_write_wait_for_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orbit.db");
        Db::open(&path).unwrap();
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let db = Db::open(&path).unwrap();
                std::thread::spawn(move || {
                    for _ in 0..50 {
                        db.transaction(|c| {
                            c.query_row("SELECT count(*) FROM usage", [], |_| Ok(()))?;
                            c.execute(
                                "INSERT INTO usage (planet_id, last_used, count) VALUES ('a:1', 1, 1)
                                 ON CONFLICT DO UPDATE SET count = count + 1",
                                [],
                            )?;
                            Ok(())
                        })
                        .unwrap();
                    }
                })
            })
            .collect();
        workers.into_iter().for_each(|w| w.join().unwrap());
        let total: i64 = Db::open(&path)
            .unwrap()
            .transaction(|c| Ok(c.query_row("SELECT count FROM usage", [], |row| row.get(0))?))
            .unwrap();
        assert_eq!(total, 100);
    }

    #[test]
    fn newer_database_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orbit.db");
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert!(matches!(
            Db::open(&path),
            Err(StoreError::SchemaTooNew { found: 99, .. })
        ));
    }

    #[test]
    fn failed_transaction_changes_nothing() {
        let db = Db::open_in_memory().unwrap();
        let result: Result<(), _> = db.transaction(|c| {
            c.execute("INSERT INTO usage VALUES ('a:1', 5, 1)", [])?;
            Err(StoreError::Invalid("stop"))
        });
        assert!(result.is_err());
        assert_eq!(count(&db, "usage"), 0);
    }
}

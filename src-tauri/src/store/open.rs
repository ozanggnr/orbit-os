//! Opening the database safely (ADR-0031).
//!
//! `Db::open` migrates whatever it finds. This module decides first, by looking at the file
//! through a read-only connection:
//!
//! - **Newer than the app** (`user_version` above the last migration): refuse. The file is not
//!   opened for writing, so it is left exactly as it was.
//! - **Unreadable or corrupt** (not a database, or `quick_check` fails): move it aside as
//!   `<name>.corrupt-<timestamp>` (with its `-wal` and `-shm` files), start a fresh database and
//!   report a notice so the interface can say so once.
//! - **Older than the app**: copy a consistent snapshot to `<name>.bak-<timestamp>-v<n>` before the
//!   first pending migration runs. The newest two backups are kept.
//! - **Locked** by another program: retry a bounded number of times, then fail with
//!   [`StoreError::Locked`].
//!
//! Time and sleeping are inputs, so every branch is tested without waiting.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags};

use super::db::supported_version;
use super::{Db, StoreError};

/// How many snapshots from before a migration stay on disk.
pub const BACKUPS_KEPT: usize = 2;

/// What the interface should tell the user once after this start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenNotice {
    /// The old file could not be read. It was moved aside and a fresh database was created.
    RecoveredFromCorruption,
}

/// An open database and, if something happened on the way, what to tell the user.
pub struct Opened {
    pub db: Db,
    pub notice: Option<OpenNotice>,
}

/// Retry and timeout settings. `Default` is the production value.
#[derive(Debug, Clone, Copy)]
pub struct OpenPolicy {
    /// Tries before giving up on a locked file.
    pub attempts: u32,
    /// Wait between two tries.
    pub delay: Duration,
    /// How long one try waits for a lock inside SQLite.
    pub busy_timeout: Duration,
    /// Replaces `thread::sleep` in tests.
    pub sleep: fn(Duration),
}

impl Default for OpenPolicy {
    fn default() -> Self {
        Self {
            attempts: 3,
            delay: Duration::from_millis(500),
            busy_timeout: Duration::from_millis(1500),
            sleep: std::thread::sleep,
        }
    }
}

enum Peek {
    /// No file, or an empty one.
    Missing,
    Healthy {
        version: u32,
    },
    Corrupt,
}

/// Opens `path`, applying the rules in the module documentation. `now_unix` (seconds) names the
/// backup and the moved-aside file.
pub fn open_safely(path: &Path, now_unix: u64, policy: &OpenPolicy) -> Result<Opened, StoreError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut notice = None;
    match retry_while_locked(policy, || peek(path, policy.busy_timeout))? {
        Peek::Missing => {}
        Peek::Corrupt => {
            let moved = move_aside(path, now_unix)?;
            tracing::warn!("the database could not be read; a new one was started");
            tracing::debug!(moved = %moved.display(), "corrupt database moved aside");
            notice = Some(OpenNotice::RecoveredFromCorruption);
        }
        Peek::Healthy { version } => {
            let supported = supported_version();
            if version > supported {
                return Err(StoreError::SchemaTooNew {
                    found: version,
                    supported,
                });
            }
            if version >= 1 && version < supported {
                back_up(path, version, now_unix, policy.busy_timeout)?;
            }
        }
    }
    let db = retry_while_locked(policy, || Db::open_with(path, policy.busy_timeout))?;
    Ok(Opened { db, notice })
}

fn is_busy(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

fn is_unreadable(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

fn is_locked(error: &StoreError) -> bool {
    match error {
        StoreError::Locked => true,
        StoreError::Sqlite(source) | StoreError::Migration { source, .. } => is_busy(source),
        _ => false,
    }
}

fn retry_while_locked<T>(
    policy: &OpenPolicy,
    mut attempt: impl FnMut() -> Result<T, StoreError>,
) -> Result<T, StoreError> {
    for remaining in (0..policy.attempts.max(1)).rev() {
        match attempt() {
            Err(error) if is_locked(&error) => {
                if remaining == 0 {
                    break;
                }
                (policy.sleep)(policy.delay);
            }
            other => return other,
        }
    }
    Err(StoreError::Locked)
}

/// Reads the version and runs `quick_check` without writing anything.
fn peek(path: &Path, busy_timeout: Duration) -> Result<Peek, StoreError> {
    let is_empty = fs::metadata(path).map_or(true, |meta| meta.len() == 0);
    if is_empty {
        return Ok(Peek::Missing);
    }
    let connection = match Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) {
        Ok(connection) => connection,
        Err(error) if is_unreadable(&error) => return Ok(Peek::Corrupt),
        Err(error) => return Err(error.into()),
    };
    connection.busy_timeout(busy_timeout)?;
    let read = || -> Result<Peek, rusqlite::Error> {
        let version: u32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let verdict: String =
            connection.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        Ok(if verdict == "ok" {
            Peek::Healthy { version }
        } else {
            Peek::Corrupt
        })
    };
    match read() {
        Ok(peeked) => Ok(peeked),
        Err(error) if is_unreadable(&error) => Ok(Peek::Corrupt),
        Err(error) => Err(error.into()),
    }
}

/// `<file name>` plus a suffix, in the same folder.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Renames the file and its `-wal` and `-shm` companions. Never deletes anything.
fn move_aside(path: &Path, now_unix: u64) -> Result<PathBuf, StoreError> {
    let mut target = sibling(path, &format!(".corrupt-{now_unix}"));
    let mut counter = 1;
    while target.exists() {
        target = sibling(path, &format!(".corrupt-{now_unix}-{counter}"));
        counter += 1;
    }
    fs::rename(path, &target)?;
    for extension in ["-wal", "-shm"] {
        let companion = sibling(path, extension);
        if companion.exists() {
            let mut moved = target.clone().into_os_string();
            moved.push(extension);
            fs::rename(&companion, PathBuf::from(moved))?;
        }
    }
    Ok(target)
}

fn backup_prefix(path: &Path) -> String {
    format!(
        "{}.bak-",
        path.file_name().unwrap_or_default().to_string_lossy()
    )
}

/// A consistent snapshot (`VACUUM INTO` reads through the write-ahead log), then prune.
fn back_up(path: &Path, version: u32, now_unix: u64, busy: Duration) -> Result<(), StoreError> {
    let target = sibling(path, &format!(".bak-{now_unix:012}-v{version}"));
    if target.exists() {
        fs::remove_file(&target)?;
    }
    let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.busy_timeout(busy)?;
    let snapshot = target.to_string_lossy().into_owned();
    if let Err(error) = source.execute("VACUUM INTO ?1", [snapshot]) {
        // A half-written snapshot would look like a good backup later.
        let _ = fs::remove_file(&target);
        return Err(if is_busy(&error) {
            StoreError::Locked
        } else {
            StoreError::Backup(error.to_string())
        });
    }
    prune_backups(path, BACKUPS_KEPT);
    Ok(())
}

/// Keeps the `keep` newest backups. Only names of the exact shape this module writes count.
fn prune_backups(path: &Path, keep: usize) {
    let Some(folder) = path.parent() else { return };
    let prefix = backup_prefix(path);
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| is_backup_name(name, &prefix))
        .collect();
    // The timestamp is zero-padded, so name order is time order.
    names.sort();
    let excess = names.len().saturating_sub(keep);
    for name in names.into_iter().take(excess) {
        if fs::remove_file(folder.join(&name)).is_err() {
            tracing::warn!("an old database backup could not be removed");
        }
    }
}

fn is_backup_name(name: &str, prefix: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix) else {
        return false;
    };
    let Some((stamp, version)) = rest.split_once("-v") else {
        return false;
    };
    stamp.len() == 12
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && !version.is_empty()
        && version.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
#[path = "open_tests.rs"]
mod tests;

//! Persistence: rusqlite, migrations and typed repositories (the project plan §1.4). Secrets never go here.

pub mod cache;
pub mod connections;
pub mod db;
pub mod dock_pins;
pub mod notes;
pub mod open;
pub mod orbit_apps;
pub mod pins;
pub mod provider_state;
pub mod settings;
pub mod todos;
pub mod usage;

pub use db::Db;

/// Errors of the store. The text is for developers; `ipc` maps it to a generic message.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cannot create the data directory: {0}")]
    Io(#[from] std::io::Error),
    #[error("stored JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("migration {version} failed: {source}")]
    Migration {
        version: u32,
        source: rusqlite::Error,
    },
    #[error("migration {version} breaks foreign keys")]
    ForeignKeys { version: u32 },
    #[error("database schema {found} is newer than the supported {supported}")]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("settings schema {found} is not supported (expected {supported})")]
    SettingsSchema { found: u32, supported: u32 },
    #[error("the database is locked by another program")]
    Locked,
    #[error("the database could not be backed up before a migration: {0}")]
    Backup(String),
    #[error("invalid value: {0}")]
    Invalid(&'static str),
}

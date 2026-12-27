//! Per-provider state: enabled flag, non-secret configuration and sync position.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{Map, Value};

use super::StoreError;
use crate::providers::ProviderId;

/// Configuration keys and values that look like credentials are refused; those belong in
/// `secrets.rs`. This catches mistakes. It cannot recognize every secret.
const SECRET_KEY_HINTS: [&str; 14] = [
    "token",
    "secret",
    "password",
    "passwd",
    "apikey",
    "credential",
    "privatekey",
    "accesskey",
    "authorization",
    "bearer",
    "cookie",
    "jwt",
    "pwd",
    "signature",
];
const SECRET_VALUE_PREFIXES: [&str; 8] = [
    "bearer ",
    "basic ",
    "ghp_",
    "github_pat_",
    "sk-",
    "xox",
    "ya29.",
    "eyj",
];

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderRecord {
    pub enabled: bool,
    pub config: Map<String, Value>,
    /// Unix milliseconds of the last successful sync.
    pub last_sync: Option<i64>,
    pub cursor: Option<String>,
}

/// Creates the row with defaults if it is missing, then returns it.
pub fn ensure(
    connection: &Connection,
    provider_id: &ProviderId,
) -> Result<ProviderRecord, StoreError> {
    connection.execute(
        "INSERT INTO provider_state (provider_id) VALUES (?1) ON CONFLICT DO NOTHING",
        [provider_id.as_str()],
    )?;
    get(connection, provider_id)?.ok_or(StoreError::Invalid("the provider has no state"))
}

pub fn get(
    connection: &Connection,
    provider_id: &ProviderId,
) -> Result<Option<ProviderRecord>, StoreError> {
    let row: Option<(bool, String, Option<i64>, Option<String>)> = connection
        .query_row(
            "SELECT enabled, config_json, last_sync, cursor
             FROM provider_state WHERE provider_id = ?1",
            [provider_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    row.map(|(enabled, config_json, last_sync, cursor)| {
        Ok(ProviderRecord {
            enabled,
            config: serde_json::from_str(&config_json)?,
            last_sync,
            cursor,
        })
    })
    .transpose()
}

fn expect_one(changed: usize) -> Result<(), StoreError> {
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::Invalid("the provider is not registered"))
    }
}

pub fn set_enabled(
    connection: &Connection,
    provider_id: &ProviderId,
    enabled: bool,
) -> Result<(), StoreError> {
    expect_one(connection.execute(
        "UPDATE provider_state SET enabled = ?2 WHERE provider_id = ?1",
        params![provider_id.as_str(), enabled],
    )?)
}

pub fn set_config(
    connection: &Connection,
    provider_id: &ProviderId,
    config: &Map<String, Value>,
) -> Result<(), StoreError> {
    if has_secret_key(config) {
        return Err(StoreError::Invalid(
            "secrets must not be stored in provider configuration",
        ));
    }
    expect_one(connection.execute(
        "UPDATE provider_state SET config_json = ?2 WHERE provider_id = ?1",
        params![provider_id.as_str(), serde_json::to_string(config)?],
    )?)
}

/// Records a successful sync. The cursor is kept as it is.
pub fn set_last_sync(
    connection: &Connection,
    provider_id: &ProviderId,
    last_sync_ms: i64,
) -> Result<(), StoreError> {
    expect_one(connection.execute(
        "UPDATE provider_state SET last_sync = ?2 WHERE provider_id = ?1",
        params![provider_id.as_str(), last_sync_ms],
    )?)
}

pub fn set_cursor(
    connection: &Connection,
    provider_id: &ProviderId,
    cursor: Option<&str>,
) -> Result<(), StoreError> {
    if cursor.is_some_and(is_secret_text) {
        return Err(StoreError::Invalid("the cursor looks like a credential"));
    }
    expect_one(connection.execute(
        "UPDATE provider_state SET cursor = ?2 WHERE provider_id = ?1",
        params![provider_id.as_str(), cursor],
    )?)
}

fn is_secret_key(key: &str) -> bool {
    let normalized: String = key
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    SECRET_KEY_HINTS
        .iter()
        .any(|hint| normalized.contains(hint))
}

fn is_secret_text(text: &str) -> bool {
    let text = text.trim_start().to_ascii_lowercase();
    SECRET_VALUE_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
}

fn has_secret_key(map: &Map<String, Value>) -> bool {
    map.iter()
        .any(|(key, value)| is_secret_key(key) || contains_secret(value))
}

fn contains_secret(value: &Value) -> bool {
    match value {
        Value::Object(map) => has_secret_key(map),
        Value::Array(items) => items.iter().any(contains_secret),
        Value::String(text) => is_secret_text(text),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::Db;
    use super::*;
    use serde_json::json;

    fn id() -> ProviderId {
        ProviderId::from("skills")
    }

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn ensure_creates_defaults_once_and_keeps_later_changes() {
        let db = Db::open_in_memory().unwrap();
        let created = db.transaction(|c| ensure(c, &id())).unwrap();
        assert!(created.enabled && created.config.is_empty() && created.last_sync.is_none());

        let config = object(json!({ "path": "C:/cache.json" }));
        db.transaction(|c| {
            set_enabled(c, &id(), false)?;
            set_config(c, &id(), &config)?;
            set_cursor(c, &id(), Some("page-2"))?;
            set_last_sync(c, &id(), 42)
        })
        .unwrap();

        assert_eq!(
            db.transaction(|c| ensure(c, &id())).unwrap(),
            ProviderRecord {
                enabled: false,
                config,
                last_sync: Some(42),
                cursor: Some("page-2".to_owned()),
            }
        );
    }

    #[test]
    fn updating_an_unknown_provider_is_an_error() {
        let db = Db::open_in_memory().unwrap();
        assert!(db.transaction(|c| set_enabled(c, &id(), true)).is_err());
        assert_eq!(db.transaction(|c| get(c, &id())).unwrap(), None);
    }

    #[test]
    fn configuration_with_secret_looking_keys_is_refused() {
        let db = Db::open_in_memory().unwrap();
        db.transaction(|c| ensure(c, &id())).unwrap();
        for config in [
            json!({ "access_token": "x" }),
            json!({ "nested": { "clientSecret": "x" } }),
            json!({ "list": [{ "API-Key": "x" }] }),
            json!({ "header": "Bearer abc" }),
            json!({ "values": ["ghp_abc"] }),
        ] {
            let result = db.transaction(|c| set_config(c, &id(), &object(config)));
            assert!(matches!(result, Err(StoreError::Invalid(_))));
        }
        assert!(db
            .transaction(|c| set_cursor(c, &id(), Some("ya29.abc")))
            .is_err());
    }
}

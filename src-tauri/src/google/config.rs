//! The user's own Google OAuth client (ADR-0036): where it comes from, how it is saved and removed, and how
//! a stored refresh token is matched to the client that issued it.
//!
//! Release builds carry no client. The client id is not a secret and lives in the settings table; the
//! client secret lives in the credential store (`OrbitOS:google:client_secret`) and the UI can never read
//! it back. Debug builds fall back to the gitignored `.env.local` as a developer convenience.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use super::token::GoogleClientConfig;
use crate::secrets::{google_client_secret_key, SecretStore, SecretValue};
use crate::store::connections::{
    delete_setting, get_setting, set_setting, KEY_GOOGLE_CLIENT_ID, KEY_GOOGLE_TOKEN_CLIENT,
};
use crate::store::Db;

/// Where the active client came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ClientSource {
    /// No client: Google is off.
    None,
    /// Saved by the user in Settings.
    Saved,
    /// Debug builds only: `.env.local`.
    Developer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigError {
    InvalidClientId,
    InvalidSecret,
    /// No secure storage: the secret is never written anywhere else.
    NoSecureStorage,
    Store,
}

const MIN_CLIENT_ID: usize = 20;
const MAX_CLIENT_ID: usize = 256;
const MIN_SECRET: usize = 8;
const MAX_SECRET: usize = 256;
const CLIENT_ID_SUFFIX: &str = ".apps.googleusercontent.com";

/// Trims and checks the shape of a client id. Nothing is sent to Google.
pub fn validate_client_id(raw: &str) -> Result<String, ConfigError> {
    let id = raw.trim();
    let ok = (MIN_CLIENT_ID..=MAX_CLIENT_ID).contains(&id.len())
        && id.ends_with(CLIENT_ID_SUFFIX)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'));
    if ok {
        Ok(id.to_owned())
    } else {
        Err(ConfigError::InvalidClientId)
    }
}

/// Trims and checks the length and characters of a client secret.
pub fn validate_secret(raw: &str) -> Result<String, ConfigError> {
    let secret = raw.trim();
    let ok = (MIN_SECRET..=MAX_SECRET).contains(&secret.len())
        && secret.bytes().all(|b| b.is_ascii_graphic());
    if ok {
        Ok(secret.to_owned())
    } else {
        Err(ConfigError::InvalidSecret)
    }
}

/// A short, non-reversible tag of a client id: 16 hex characters of its SHA-256.
pub fn fingerprint(client_id: &str) -> String {
    let digest = Sha256::digest(client_id.as_bytes());
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The client to use: the user's saved one, else (debug builds) the developer's `.env.local`.
pub fn resolve(db: &Db, secrets: &dyn SecretStore) -> (Option<GoogleClientConfig>, ClientSource) {
    let saved_id = db
        .transaction(|c| get_setting(c, KEY_GOOGLE_CLIENT_ID))
        .ok()
        .flatten();
    if let Some(client_id) = saved_id {
        if let Ok(Some(secret)) = secrets.get(&google_client_secret_key()) {
            let config = GoogleClientConfig {
                client_id,
                client_secret: secret,
            };
            return (Some(config), ClientSource::Saved);
        }
    }
    match GoogleClientConfig::from_dev_env() {
        Some(config) => (Some(config), ClientSource::Developer),
        None => (None, ClientSource::None),
    }
}

/// Saves the user's client. The secret goes to the credential store first; if that is refused nothing
/// is stored anywhere. Returns the config to use from now on.
pub fn save(
    db: &Db,
    secrets: &dyn SecretStore,
    raw_id: &str,
    raw_secret: &str,
) -> Result<GoogleClientConfig, ConfigError> {
    let client_id = validate_client_id(raw_id)?;
    let secret = validate_secret(raw_secret)?;
    secrets
        .set(
            &google_client_secret_key(),
            SecretValue::new(secret.clone()),
        )
        .map_err(|_| ConfigError::NoSecureStorage)?;
    if db
        .transaction(|c| set_setting(c, KEY_GOOGLE_CLIENT_ID, &client_id))
        .is_err()
    {
        // Keep id and secret in step: do not leave the new secret beside the old id.
        let _ = secrets.delete(&google_client_secret_key());
        return Err(ConfigError::Store);
    }
    Ok(GoogleClientConfig {
        client_id,
        client_secret: SecretValue::new(secret),
    })
}

/// Removes the saved client id and secret. A refused secret delete is an error: the user must not be told
/// the secret is gone while it is not.
pub fn remove(db: &Db, secrets: &dyn SecretStore) -> Result<(), ConfigError> {
    secrets
        .delete(&google_client_secret_key())
        .map_err(|_| ConfigError::NoSecureStorage)?;
    db.transaction(|c| {
        delete_setting(c, KEY_GOOGLE_CLIENT_ID)?;
        delete_setting(c, KEY_GOOGLE_TOKEN_CLIENT)
    })
    .map_err(|_| ConfigError::Store)
}

/// Remembers which client issued the stored refresh token.
pub fn record_token_client(db: &Db, client_id: &str) {
    let tag = fingerprint(client_id);
    let _ = db.transaction(|c| set_setting(c, KEY_GOOGLE_TOKEN_CLIENT, &tag));
}

pub fn forget_token_client(db: &Db) {
    let _ = db.transaction(|c| delete_setting(c, KEY_GOOGLE_TOKEN_CLIENT));
}

/// Does the stored refresh token belong to the active client? Decided locally, with no network call.
///
/// - No token: nothing to match.
/// - A recorded tag: it must equal the active client's.
/// - No recorded tag (a token from before UI-7a, issued to the old build-time client): a developer
///   `.env.local` client is the same client, so the tag is adopted; a client the user saved is not, so the
///   user is asked to reconnect.
pub fn token_matches_client(
    db: &Db,
    has_token: bool,
    config: Option<&GoogleClientConfig>,
    source: ClientSource,
) -> bool {
    let (true, Some(config)) = (has_token, config) else {
        return true;
    };
    let stored = db
        .transaction(|c| get_setting(c, KEY_GOOGLE_TOKEN_CLIENT))
        .ok()
        .flatten();
    match stored {
        Some(tag) => tag == fingerprint(&config.client_id),
        None if source == ClientSource::Saved => false,
        None => {
            record_token_client(db, &config.client_id);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::test_support::InMemorySecretStore;

    const ID: &str = "123456789012-abcdefabcdefabcdefabcdefabcdef.apps.googleusercontent.com";
    const OTHER: &str = "999999999999-fedcbafedcbafedcbafedcbafedcba.apps.googleusercontent.com";

    #[test]
    fn client_id_and_secret_shapes_are_checked() {
        assert_eq!(validate_client_id(&format!("  {ID} ")).unwrap(), ID);
        for bad in [
            "",
            "abc",
            "no-suffix-but-long-enough-text",
            "a b.apps.googleusercontent.com",
        ] {
            assert_eq!(
                validate_client_id(bad),
                Err(ConfigError::InvalidClientId),
                "{bad}"
            );
        }
        assert!(validate_secret("short").is_err());
        assert!(validate_secret("has space inside value").is_err());
        assert_eq!(
            validate_secret(" fake-secret-0001 ").unwrap(),
            "fake-secret-0001"
        );
    }

    #[test]
    fn save_stores_the_secret_in_the_store_and_the_id_in_settings() {
        let (db, store) = (
            Db::open_in_memory().unwrap(),
            InMemorySecretStore::default(),
        );
        let config = save(&db, &store, ID, "fake-secret-0001").unwrap();
        assert_eq!(config.client_id, ID);
        let (resolved, source) = resolve(&db, &store);
        assert_eq!(source, ClientSource::Saved);
        assert_eq!(resolved.unwrap().client_secret.expose(), "fake-secret-0001");
        assert_eq!(
            db.transaction(|c| get_setting(c, KEY_GOOGLE_CLIENT_ID))
                .unwrap()
                .as_deref(),
            Some(ID)
        );
    }

    #[test]
    fn saving_without_secure_storage_is_refused_and_leaves_nothing_behind() {
        let (db, store) = (
            Db::open_in_memory().unwrap(),
            InMemorySecretStore::default(),
        );
        store.set_unavailable(true);
        assert_eq!(
            save(&db, &store, ID, "fake-secret-0001").err(),
            Some(ConfigError::NoSecureStorage)
        );
        assert_eq!(
            db.transaction(|c| get_setting(c, KEY_GOOGLE_CLIENT_ID))
                .unwrap(),
            None
        );
    }

    #[test]
    fn remove_deletes_both_halves_and_reports_a_refused_delete() {
        let (db, store) = (
            Db::open_in_memory().unwrap(),
            InMemorySecretStore::default(),
        );
        save(&db, &store, ID, "fake-secret-0001").unwrap();
        store.fail_next_deletes(1);
        assert_eq!(remove(&db, &store), Err(ConfigError::NoSecureStorage));
        assert!(db
            .transaction(|c| get_setting(c, KEY_GOOGLE_CLIENT_ID))
            .unwrap()
            .is_some());
        remove(&db, &store).unwrap();
        assert!(store.get(&google_client_secret_key()).unwrap().is_none());
        // A developer's .env.local may still supply a client in debug builds; the saved one is gone.
        assert_ne!(resolve(&db, &store).1, ClientSource::Saved);
    }

    #[test]
    fn a_token_from_another_client_is_not_matched() {
        let (db, store) = (
            Db::open_in_memory().unwrap(),
            InMemorySecretStore::default(),
        );
        let config = save(&db, &store, ID, "fake-secret-0001").unwrap();
        // Legacy token (no tag) with a saved client: reconnect.
        assert!(!token_matches_client(
            &db,
            true,
            Some(&config),
            ClientSource::Saved
        ));
        // The same legacy token with a developer client is adopted.
        assert!(token_matches_client(
            &db,
            true,
            Some(&config),
            ClientSource::Developer
        ));
        assert!(token_matches_client(
            &db,
            true,
            Some(&config),
            ClientSource::Saved
        ));
        // A different client id no longer matches.
        let other = GoogleClientConfig {
            client_id: OTHER.to_owned(),
            client_secret: SecretValue::new("x".repeat(10)),
        };
        assert!(!token_matches_client(
            &db,
            true,
            Some(&other),
            ClientSource::Saved
        ));
        // No token, nothing to match.
        assert!(token_matches_client(
            &db,
            false,
            Some(&other),
            ClientSource::Saved
        ));
    }

    #[test]
    fn fingerprint_is_short_stable_and_differs_per_client() {
        assert_eq!(fingerprint(ID).len(), 16);
        assert_eq!(fingerprint(ID), fingerprint(ID));
        assert_ne!(fingerprint(ID), fingerprint(OTHER));
        assert!(!fingerprint(ID).contains("googleusercontent"));
    }

    /// A release build never reads a client from the environment, even when `.env.local` exists.
    #[cfg(not(debug_assertions))]
    #[test]
    fn release_builds_have_no_embedded_client() {
        assert!(GoogleClientConfig::from_dev_env().is_none());
    }
}

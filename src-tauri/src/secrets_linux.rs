//! Linux secret storage: the Secret Service of the desktop (GNOME Keyring, KWallet, KeePassXC).
//!
//! The mapping from a `SecretKey` to the service is here and is tested on every platform with a fake
//! backend. The real backend (`keyring` over the Secret Service D-Bus API) is compiled on Linux only.
//! There is no fallback: when no secret service answers, every call says `Unavailable` and the Google
//! connect flow stays off. A token is never written to a file.

use crate::secrets::{SecretError, SecretKey, SecretStore, SecretValue};

/// The label under which the desktop shows the entries.
const SERVICE: &str = "Orbit OS";

/// What the store needs from a secret service. `Ok(None)` means the entry does not exist.
pub trait Backend: Send + Sync {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, BackendError>;
    fn set(&self, service: &str, user: &str, value: &str) -> Result<(), BackendError>;
    /// Succeeds when the entry does not exist.
    fn delete(&self, service: &str, user: &str) -> Result<(), BackendError>;
}

/// No detail on purpose: the real errors can carry the entry name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendError;

pub struct SecretServiceStore<B: Backend> {
    backend: B,
}

impl<B: Backend> SecretServiceStore<B> {
    pub fn new(backend: B) -> Self {
        Self { backend }
    }
}

impl<B: Backend> SecretStore for SecretServiceStore<B> {
    fn get(&self, key: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
        let user = key.target_name()?;
        self.backend
            .get(SERVICE, &user)
            .map(|value| value.map(SecretValue::new))
            .map_err(|_| SecretError::Unavailable)
    }

    fn set(&self, key: &SecretKey, value: SecretValue) -> Result<(), SecretError> {
        let user = key.target_name()?;
        self.backend
            .set(SERVICE, &user, value.expose())
            .map_err(|_| SecretError::Unavailable)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
        let user = key.target_name()?;
        self.backend
            .delete(SERVICE, &user)
            .map_err(|_| SecretError::Unavailable)
    }
}

/// The real Secret Service, through the `keyring` crate. Compiled on Linux only.
#[cfg(target_os = "linux")]
pub struct KeyringBackend;

#[cfg(target_os = "linux")]
impl Backend for KeyringBackend {
    fn get(&self, service: &str, user: &str) -> Result<Option<String>, BackendError> {
        let entry = keyring::Entry::new(service, user).map_err(|_| BackendError)?;
        match entry.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(BackendError),
        }
    }

    fn set(&self, service: &str, user: &str, value: &str) -> Result<(), BackendError> {
        let entry = keyring::Entry::new(service, user).map_err(|_| BackendError)?;
        entry.set_password(value).map_err(|_| BackendError)
    }

    fn delete(&self, service: &str, user: &str) -> Result<(), BackendError> {
        let entry = keyring::Entry::new(service, user).map_err(|_| BackendError)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(BackendError),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderId;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeService {
        entries: Mutex<BTreeMap<(String, String), String>>,
        is_down: bool,
    }

    impl Backend for FakeService {
        fn get(&self, service: &str, user: &str) -> Result<Option<String>, BackendError> {
            if self.is_down {
                return Err(BackendError);
            }
            let entries = self.entries.lock().map_err(|_| BackendError)?;
            Ok(entries.get(&(service.to_owned(), user.to_owned())).cloned())
        }

        fn set(&self, service: &str, user: &str, value: &str) -> Result<(), BackendError> {
            if self.is_down {
                return Err(BackendError);
            }
            let mut entries = self.entries.lock().map_err(|_| BackendError)?;
            entries.insert((service.to_owned(), user.to_owned()), value.to_owned());
            Ok(())
        }

        fn delete(&self, service: &str, user: &str) -> Result<(), BackendError> {
            if self.is_down {
                return Err(BackendError);
            }
            let mut entries = self.entries.lock().map_err(|_| BackendError)?;
            entries.remove(&(service.to_owned(), user.to_owned()));
            Ok(())
        }
    }

    fn key() -> SecretKey {
        SecretKey {
            provider_id: ProviderId::from("google"),
            name: "oauth_refresh_token".to_owned(),
        }
    }

    #[test]
    fn a_value_round_trips_and_is_stored_under_the_fixed_target_name() {
        let store = SecretServiceStore::new(FakeService::default());
        store
            .set(&key(), SecretValue::new("value-1".to_owned()))
            .expect("set");
        let read = store.get(&key()).expect("get").expect("present");
        assert_eq!(read.expose(), "value-1");
        let entries = store.backend.entries.lock().expect("lock");
        assert!(entries.contains_key(&(
            SERVICE.to_owned(),
            "OrbitOS:google:oauth_refresh_token".to_owned()
        )));
    }

    #[test]
    fn a_missing_entry_is_none_and_deleting_it_succeeds() {
        let store = SecretServiceStore::new(FakeService::default());
        assert!(store.get(&key()).expect("get").is_none());
        store.delete(&key()).expect("delete of a missing entry");
    }

    #[test]
    fn delete_removes_the_entry() {
        let store = SecretServiceStore::new(FakeService::default());
        store
            .set(&key(), SecretValue::new("x".to_owned()))
            .expect("set");
        store.delete(&key()).expect("delete");
        assert!(store.get(&key()).expect("get").is_none());
    }

    #[test]
    fn without_a_secret_service_every_call_is_unavailable_and_nothing_is_kept() {
        let store = SecretServiceStore::new(FakeService {
            is_down: true,
            ..FakeService::default()
        });
        assert!(matches!(store.get(&key()), Err(SecretError::Unavailable)));
        assert!(matches!(
            store.set(&key(), SecretValue::new("never".to_owned())),
            Err(SecretError::Unavailable)
        ));
        assert!(matches!(
            store.delete(&key()),
            Err(SecretError::Unavailable)
        ));
        assert!(store.backend.entries.lock().expect("lock").is_empty());
    }
}

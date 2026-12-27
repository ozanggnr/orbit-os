//! Secret storage port (the project plan D7) and Windows Credential Manager adapter (M9, ADR-0027).
//!
//! Secrets never go to SQLite, settings, logs or the frontend.

use std::fmt;
use std::sync::Arc;

use crate::providers::ProviderId;

/// A secret value. `Debug` hides it, it does not implement `Display` or `Serialize`, and its
/// buffer is overwritten with zeroes on drop.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: String) -> Self {
        Self(value)
    }

    /// The only way to read the value. Keep the result out of logs and errors.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl Drop for SecretValue {
    fn drop(&mut self) {
        // SAFETY: zeroing every byte keeps valid UTF-8 (all NULs) before deallocation.
        unsafe {
            for byte in self.0.as_bytes_mut() {
                std::ptr::write_volatile(byte, 0);
            }
        }
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValue(hidden)")
    }
}

/// Secrets are separated by provider, so one provider cannot address another one's entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SecretKey {
    pub provider_id: ProviderId,
    pub name: String,
}

impl SecretKey {
    /// Fixed OS keychain target name: `OrbitOS:{provider_id}:{name}`.
    pub fn target_name(&self) -> Result<String, SecretError> {
        let provider = self.provider_id.as_str();
        let name = self.name.as_str();
        let ok = !provider.is_empty()
            && !name.is_empty()
            && provider.len() <= 64
            && name.len() <= 64
            && provider
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return Err(SecretError::Unavailable);
        }
        Ok(format!("OrbitOS:{provider}:{name}"))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// Deliberately without details: keychain errors can contain the entry name or value.
    #[error("the secret store is not available")]
    Unavailable,
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &SecretKey) -> Result<Option<SecretValue>, SecretError>;
    fn set(&self, key: &SecretKey, value: SecretValue) -> Result<(), SecretError>;
    /// Succeeds when the entry does not exist.
    fn delete(&self, key: &SecretKey) -> Result<(), SecretError>;
    /// Every Orbit OS entry the backend can enumerate (target starts with `OrbitOS:`). A backend that
    /// cannot list entries returns an empty list; callers then delete the keys they know by name.
    fn list_keys(&self) -> Result<Vec<SecretKey>, SecretError> {
        Ok(Vec::new())
    }
}

/// Target prefix shared by every entry this app writes.
pub const TARGET_PREFIX: &str = "OrbitOS:";

impl SecretKey {
    /// Inverse of `target_name`. `None` for anything that is not an Orbit OS entry.
    pub fn from_target(target: &str) -> Option<Self> {
        let rest = target.strip_prefix(TARGET_PREFIX)?;
        let (provider, name) = rest.split_once(':')?;
        let key = Self {
            provider_id: ProviderId::from(provider),
            name: name.to_owned(),
        };
        key.target_name().ok()?;
        Some(key)
    }
}

/// The user's Google OAuth client secret (the client id is not a secret and lives in the settings table).
pub fn google_client_secret_key() -> SecretKey {
    SecretKey {
        provider_id: ProviderId::from("google"),
        name: "client_secret".to_owned(),
    }
}

/// The URL of one calendar feed. The URL is a bearer link, so it is a secret.
pub fn ics_feed_key(feed_id: &str) -> SecretKey {
    SecretKey {
        provider_id: ProviderId::from("ics"),
        name: feed_id.to_owned(),
    }
}

/// Deletes every Orbit OS entry: whatever the backend lists plus `known` (for backends that cannot list).
/// Every delete is tried; returns how many failed.
pub fn remove_all(store: &dyn SecretStore, known: &[SecretKey]) -> usize {
    let mut keys = store.list_keys().unwrap_or_default();
    for key in known {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    keys.iter().filter(|key| store.delete(key).is_err()).count()
}

/// Native OS keychain adapter: Windows Credential Manager on Windows, the Secret Service on Linux.
pub fn native_secret_store() -> Arc<dyn SecretStore> {
    #[cfg(windows)]
    {
        Arc::new(windows_cred::WindowsCredentialStore)
    }
    #[cfg(target_os = "linux")]
    {
        // The Secret Service only. When none is running every call says "unavailable"; nothing goes to a file.
        Arc::new(crate::secrets_linux::SecretServiceStore::new(
            crate::secrets_linux::KeyringBackend,
        ))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Arc::new(UnsupportedSecretStore)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
struct UnsupportedSecretStore;

#[cfg(not(any(windows, target_os = "linux")))]
impl SecretStore for UnsupportedSecretStore {
    fn get(&self, _: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
        Err(SecretError::Unavailable)
    }

    fn set(&self, _: &SecretKey, _: SecretValue) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }

    fn delete(&self, _: &SecretKey) -> Result<(), SecretError> {
        Err(SecretError::Unavailable)
    }
}

#[cfg(windows)]
mod windows_cred {
    use super::{SecretError, SecretKey, SecretStore, SecretValue};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW, CREDENTIALW,
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    const MAX_SECRET_BYTES: usize = 2_048;

    pub struct WindowsCredentialStore;

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn is_not_found(err: &windows::core::Error) -> bool {
        err.code() == ERROR_NOT_FOUND.to_hresult()
    }

    impl SecretStore for WindowsCredentialStore {
        fn get(&self, key: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
            let target = wide(&key.target_name()?);
            let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: `target` is NUL-terminated UTF-16 and `ptr` is freed via `CredFree`.
            let result =
                unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut ptr) };
            match result {
                Ok(()) => {
                    if ptr.is_null() {
                        return Ok(None);
                    }
                    // SAFETY: `CredReadW` succeeded and initialized `ptr`; freed immediately after copy.
                    let extracted = unsafe {
                        let cred = &*ptr;
                        let size = cred.CredentialBlobSize as usize;
                        let out = if cred.CredentialBlob.is_null()
                            || size == 0
                            || size > MAX_SECRET_BYTES
                        {
                            Err(SecretError::Unavailable)
                        } else {
                            let bytes = std::slice::from_raw_parts(cred.CredentialBlob, size);
                            String::from_utf8(bytes.to_vec())
                                .map(|s| Some(SecretValue::new(s)))
                                .map_err(|_| SecretError::Unavailable)
                        };
                        CredFree(ptr.cast());
                        out
                    };
                    extracted
                }
                Err(err) if is_not_found(&err) => Ok(None),
                Err(_) => Err(SecretError::Unavailable),
            }
        }

        fn set(&self, key: &SecretKey, value: SecretValue) -> Result<(), SecretError> {
            let mut target = wide(&key.target_name()?);
            let mut user = wide("OrbitOS");
            let mut blob = value.expose().as_bytes().to_vec();
            if blob.is_empty() || blob.len() > MAX_SECRET_BYTES {
                return Err(SecretError::Unavailable);
            }
            let blob_len = u32::try_from(blob.len()).map_err(|_| SecretError::Unavailable)?;
            let cred = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(target.as_mut_ptr()),
                UserName: PWSTR(user.as_mut_ptr()),
                CredentialBlobSize: blob_len,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            // SAFETY: all pointers in `cred` live for the duration of `CredWriteW`.
            let result = unsafe { CredWriteW(&cred, 0) };
            // Zero temporary copy before returning.
            for byte in &mut blob {
                // SAFETY: `byte` is a valid mutable reference.
                unsafe { std::ptr::write_volatile(byte, 0) };
            }
            result.map_err(|_| SecretError::Unavailable)
        }

        fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
            let target = wide(&key.target_name()?);
            // SAFETY: `target` is NUL-terminated UTF-16.
            let result = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
            match result {
                Ok(()) => Ok(()),
                Err(err) if is_not_found(&err) => Ok(()),
                Err(_) => Err(SecretError::Unavailable),
            }
        }

        fn list_keys(&self) -> Result<Vec<SecretKey>, SecretError> {
            let filter = wide("OrbitOS:*");
            let mut count: u32 = 0;
            let mut list: *mut *mut CREDENTIALW = std::ptr::null_mut();
            // SAFETY: `filter` is NUL-terminated UTF-16; `count` and `list` are valid out pointers.
            let result =
                unsafe { CredEnumerateW(PCWSTR(filter.as_ptr()), None, &mut count, &mut list) };
            match result {
                Ok(()) => {}
                Err(err) if is_not_found(&err) => return Ok(Vec::new()),
                Err(_) => return Err(SecretError::Unavailable),
            }
            let mut keys = Vec::new();
            // SAFETY: on success `list` points at `count` valid credential pointers until `CredFree`.
            unsafe {
                for index in 0..count as usize {
                    let cred = &**list.add(index);
                    if cred.Type != CRED_TYPE_GENERIC || cred.TargetName.is_null() {
                        continue;
                    }
                    if let Ok(target) = cred.TargetName.to_string() {
                        keys.extend(SecretKey::from_target(&target));
                    }
                }
                CredFree(list.cast());
            }
            Ok(keys)
        }
    }
}

#[cfg(test)]
pub mod test_support {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct InMemorySecretStore {
        entries: Mutex<BTreeMap<SecretKey, SecretValue>>,
        fail_all: Mutex<bool>,
        fail_deletes: Mutex<u32>,
    }

    impl InMemorySecretStore {
        pub fn set_unavailable(&self, unavailable: bool) {
            *self.fail_all.lock().unwrap() = unavailable;
        }

        /// The next `count` delete calls fail, then deletes work again.
        pub fn fail_next_deletes(&self, count: u32) {
            *self.fail_deletes.lock().unwrap() = count;
        }
    }

    impl SecretStore for InMemorySecretStore {
        fn get(&self, key: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
            if *self.fail_all.lock().unwrap() {
                return Err(SecretError::Unavailable);
            }
            Ok(self.entries.lock().unwrap().get(key).cloned())
        }

        fn set(&self, key: &SecretKey, value: SecretValue) -> Result<(), SecretError> {
            if *self.fail_all.lock().unwrap() {
                return Err(SecretError::Unavailable);
            }
            self.entries.lock().unwrap().insert(key.clone(), value);
            Ok(())
        }

        fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
            if *self.fail_all.lock().unwrap() {
                return Err(SecretError::Unavailable);
            }
            {
                let mut remaining = self.fail_deletes.lock().unwrap();
                if *remaining > 0 {
                    *remaining -= 1;
                    return Err(SecretError::Unavailable);
                }
            }
            self.entries.lock().unwrap().remove(key);
            Ok(())
        }

        fn list_keys(&self) -> Result<Vec<SecretKey>, SecretError> {
            if *self.fail_all.lock().unwrap() {
                return Err(SecretError::Unavailable);
            }
            Ok(self.entries.lock().unwrap().keys().cloned().collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::InMemorySecretStore;
    use super::*;

    fn key(provider: &str) -> SecretKey {
        SecretKey {
            provider_id: ProviderId::from(provider),
            name: "refresh".to_owned(),
        }
    }

    #[test]
    fn entries_are_separated_by_provider() {
        let store: Box<dyn SecretStore> = Box::<InMemorySecretStore>::default();
        store
            .set(&key("calendar"), SecretValue::new("s3cret".to_owned()))
            .unwrap();
        let value = store.get(&key("calendar")).unwrap().unwrap();
        assert_eq!(value.expose(), "s3cret");
        assert!(store.get(&key("tasks")).unwrap().is_none());
        store.delete(&key("calendar")).unwrap();
        store.delete(&key("calendar")).unwrap();
        assert!(store.get(&key("calendar")).unwrap().is_none());
    }

    #[test]
    fn debug_output_hides_the_value() {
        let value = SecretValue::new("s3cret".to_owned());
        assert!(!format!("{value:?}").contains("s3cret"));
    }

    #[test]
    fn from_target_round_trips_and_rejects_foreign_entries() {
        let key = ics_feed_key("0123456789abcdef");
        assert_eq!(key.target_name().unwrap(), "OrbitOS:ics:0123456789abcdef");
        assert_eq!(
            SecretKey::from_target("OrbitOS:ics:0123456789abcdef"),
            Some(key)
        );
        assert_eq!(
            SecretKey::from_target("OrbitOS:google:client_secret"),
            Some(google_client_secret_key())
        );
        assert!(SecretKey::from_target("Other:google:x").is_none());
        assert!(SecretKey::from_target("OrbitOS:nope").is_none());
        assert!(SecretKey::from_target("OrbitOS:bad/key:x").is_none());
    }

    #[test]
    fn remove_all_deletes_every_orbit_entry_and_counts_failures() {
        let store = InMemorySecretStore::default();
        let keys = [
            google_client_secret_key(),
            crate::google::token::refresh_token_key(),
            ics_feed_key("aaaaaaaaaaaaaaaa"),
            ics_feed_key("bbbbbbbbbbbbbbbb"),
        ];
        for key in &keys {
            store.set(key, SecretValue::new("v".to_owned())).unwrap();
        }
        assert_eq!(remove_all(&store, &[]), 0);
        for key in &keys {
            assert!(store.get(key).unwrap().is_none());
        }
    }

    #[test]
    fn remove_all_also_deletes_known_keys_a_backend_cannot_list() {
        struct NoList(InMemorySecretStore);
        impl SecretStore for NoList {
            fn get(&self, k: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
                self.0.get(k)
            }
            fn set(&self, k: &SecretKey, v: SecretValue) -> Result<(), SecretError> {
                self.0.set(k, v)
            }
            fn delete(&self, k: &SecretKey) -> Result<(), SecretError> {
                self.0.delete(k)
            }
        }
        let store = NoList(InMemorySecretStore::default());
        let feed = ics_feed_key("cccccccccccccccc");
        store.set(&feed, SecretValue::new("v".to_owned())).unwrap();
        assert_eq!(remove_all(&store, std::slice::from_ref(&feed)), 0);
        assert!(store.get(&feed).unwrap().is_none());
    }

    #[test]
    fn remove_all_reports_failed_deletes() {
        let store = InMemorySecretStore::default();
        store
            .set(
                &ics_feed_key("dddddddddddddddd"),
                SecretValue::new("v".to_owned()),
            )
            .unwrap();
        store.fail_next_deletes(1);
        assert_eq!(remove_all(&store, &[]), 1);
    }

    /// Real Credential Manager, throwaway target names that no real feed uses (`zz-test`).
    #[cfg(windows)]
    #[test]
    fn windows_store_lists_and_removes_by_prefix() {
        let store = native_secret_store();
        let key = SecretKey {
            provider_id: ProviderId::from("zz-test"),
            name: format!("run{}", std::process::id()),
        };
        store
            .set(&key, SecretValue::new("throwaway".to_owned()))
            .unwrap();
        assert!(store.list_keys().unwrap().contains(&key));
        store.delete(&key).unwrap();
        assert!(!store.list_keys().unwrap().contains(&key));
        assert!(store.get(&key).unwrap().is_none());
    }

    #[test]
    fn target_name_validates_key_parts() {
        assert_eq!(
            key("google").target_name().unwrap(),
            "OrbitOS:google:refresh"
        );
        let bad = SecretKey {
            provider_id: ProviderId::from("bad/key"),
            name: "refresh".to_owned(),
        };
        assert!(bad.target_name().is_err());
    }
}

//! App icons as PNG files: extracted on first use, then kept in memory and on disk (the project plan §2).

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::platform::IconSource;

/// Icon keys are this many hex digits, so a key can never be a path.
const KEY_LENGTH: usize = 16;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("no such icon")]
pub struct NoIcon;

/// FNV-1a 64: stable across builds, unlike the standard hasher, so disk files stay valid.
pub fn stable_hash(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

pub struct IconStore {
    source: Arc<dyn IconSource>,
    /// `None`: nothing is kept on disk.
    directory: Option<PathBuf>,
    apps: Mutex<HashMap<String, String>>,
    images: Mutex<HashMap<String, Arc<Vec<u8>>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl IconStore {
    pub fn new(source: Arc<dyn IconSource>, directory: Option<PathBuf>) -> Self {
        Self {
            source,
            directory,
            apps: Mutex::default(),
            images: Mutex::default(),
        }
    }

    /// A store with the same source that never writes to disk. The active-app pill uses it, so the apps that were
    /// in front leave no files behind.
    pub fn memory_only(&self) -> Self {
        Self::new(Arc::clone(&self.source), None)
    }

    /// Forgets every registered app and every decoded icon.
    pub fn clear(&self) {
        lock(&self.apps).clear();
        lock(&self.images).clear();
    }

    /// Notes which app a key stands for and returns the key.
    pub fn register(&self, app_id: &str) -> String {
        let key = stable_hash(app_id);
        lock(&self.apps).insert(key.clone(), app_id.to_owned());
        key
    }

    /// The icon of a registered app, or one that an earlier run saved. May take long: not for the
    /// main thread.
    pub fn get(&self, key: &str) -> Result<Arc<Vec<u8>>, NoIcon> {
        let is_key = key.len() == KEY_LENGTH && key.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_key {
            return Err(NoIcon);
        }
        if let Some(image) = lock(&self.images).get(key) {
            return Ok(Arc::clone(image));
        }
        let file = self
            .directory
            .as_ref()
            .map(|d| d.join(format!("{key}.png")));
        let saved = file.as_ref().and_then(|file| fs::read(file).ok());
        let image = match saved {
            Some(bytes) => bytes,
            None => self.extract(key, file)?,
        };
        let image = Arc::new(image);
        lock(&self.images).insert(key.to_owned(), Arc::clone(&image));
        Ok(image)
    }

    fn extract(&self, key: &str, file: Option<PathBuf>) -> Result<Vec<u8>, NoIcon> {
        let app_id = lock(&self.apps).get(key).cloned().ok_or(NoIcon)?;
        let bytes = self.source.png(&app_id).map_err(|_| NoIcon)?;
        if let Some(file) = file {
            let written = file
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&file, &bytes));
            if let Err(error) = written {
                tracing::warn!(kind = %error.kind(), "an icon could not be saved");
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::PlatformError;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Counting(AtomicUsize);

    impl IconSource for Counting {
        fn png(&self, app_id: &str) -> Result<Vec<u8>, PlatformError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(app_id.as_bytes().to_vec())
        }
    }

    #[test]
    fn an_icon_is_extracted_once_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(Counting::default());
        let store = IconStore::new(source.clone(), Some(dir.path().join("icons")));
        let key = store.register("some.app");

        assert_eq!(*store.get(&key).unwrap(), b"some.app");
        assert_eq!(*store.get(&key).unwrap(), b"some.app");
        let restarted = IconStore::new(source.clone(), Some(dir.path().join("icons")));
        assert_eq!(*restarted.get(&key).unwrap(), b"some.app");
        assert_eq!(source.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unknown_keys_and_paths_are_refused() {
        let store = IconStore::new(Arc::new(Counting::default()), None);
        for key in ["", "0000000000000000", "../../../../etc/pa", r"C:\x"] {
            assert_eq!(store.get(key), Err(NoIcon), "{key}");
        }
    }

    #[test]
    fn the_hash_is_fixed() {
        assert_eq!(stable_hash("a"), "af63dc4c8601ec8c");
    }
}

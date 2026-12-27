//! Providers built by the app's factory: registration, enabling and their paths.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use specta::Type;

use super::{remembered, Core, CoreError, CoreEvent, EventSink, Outputs};
use crate::icons::IconStore;
use crate::platform::Host;
use crate::providers::registry::Remembered;
use crate::providers::{
    check_paths, Observer, PathKind, ProviderFactory, ProviderId, Registry, RegistryError,
};
use crate::store::{cache, provider_state, Db, StoreError};

const PATHS_KEY: &str = "paths";

/// What the settings screen shows of one provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSettings {
    pub id: ProviderId,
    pub name: String,
    pub enabled: bool,
    pub path_kind: PathKind,
    pub paths: Vec<String>,
}

fn configured_paths(db: &Db, id: &ProviderId) -> Result<Vec<String>, StoreError> {
    let record = db.transaction(|c| provider_state::get(c, id))?;
    let paths = record.and_then(|record| record.config.get(PATHS_KEY).cloned());
    Ok(paths
        .and_then(|paths| serde_json::from_value(paths).ok())
        .unwrap_or_default())
}

/// The stored paths that still pass the checks. A folder that was deleted is left out.
fn usable_paths(kind: PathKind, stored: &[String]) -> Vec<PathBuf> {
    stored
        .iter()
        .filter_map(|path| check_paths(kind, std::slice::from_ref(path)).ok())
        .flatten()
        .collect()
}

impl Core {
    /// Registers every provider of `factory` with its stored configuration. One that cannot be
    /// built is left out and logged: it must not keep the shell from starting.
    pub fn with_factory(
        db: Db,
        events: Box<dyn EventSink>,
        host: Arc<Host>,
        factory: Arc<dyn ProviderFactory>,
        icons: Arc<IconStore>,
    ) -> Result<Self, CoreError> {
        let registry = Registry::new(host);
        for id in factory.ids() {
            let stored = remembered(&db, &id)?;
            let kind = factory.path_kind(&id);
            let paths = usable_paths(kind, &configured_paths(&db, &id)?);
            let Some((provider, grant)) = factory.build(&id, &paths) else {
                continue;
            };
            if let Err(error) = registry.register(provider, &grant, |_| stored) {
                tracing::error!(provider = id.as_str(), %error, "a provider was not registered");
            }
        }
        Ok(Self {
            registry,
            outputs: Outputs { db, events },
            factory: Some(factory),
            icons,
            configuring: Mutex::new(()),
        })
    }

    pub fn provider_settings(&self) -> Result<Vec<ProviderSettings>, CoreError> {
        let Some(factory) = &self.factory else {
            return Ok(Vec::new());
        };
        factory
            .ids()
            .into_iter()
            .filter_map(|id| {
                let (name, state) = self.registry.snapshot(&id)?;
                Some((id, name, state.enabled))
            })
            .map(|(id, name, enabled)| {
                Ok(ProviderSettings {
                    path_kind: factory.path_kind(&id),
                    paths: configured_paths(&self.outputs.db, &id)?,
                    id,
                    name,
                    enabled,
                })
            })
            .collect()
    }

    /// Returns the providers to refresh now.
    pub fn set_provider_enabled(
        &self,
        id: &ProviderId,
        enabled: bool,
    ) -> Result<Vec<ProviderId>, CoreError> {
        let _one = self
            .configuring
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (_, state) = self.known(id)?;
        self.outputs
            .db
            .transaction(|c| provider_state::set_enabled(c, id, enabled))?;
        let planets = state.planets;
        self.rebuild(id, Remembered { enabled, planets })
    }

    pub fn provider_path_kind(&self, id: &ProviderId) -> Result<PathKind, CoreError> {
        let (factory, _) = self.known(id)?;
        Ok(factory.path_kind(id))
    }

    /// Validates and adds a folder (for `Folders`) or replaces the file (for `JsonFile`) chosen
    /// via a native OS picker. The page never supplies a path string directly.
    pub fn add_provider_path(
        &self,
        id: &ProviderId,
        path: &std::path::Path,
    ) -> Result<Vec<ProviderId>, CoreError> {
        let _one = self
            .configuring
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (factory, state) = self.known(id)?;
        let kind = factory.path_kind(id);
        let text = path.to_string_lossy().into_owned();
        let next = match kind {
            PathKind::None => return Err(StoreError::Invalid("provider takes no paths").into()),
            PathKind::Folders => {
                let mut current = configured_paths(&self.outputs.db, id)?;
                current.push(text);
                current
            }
            PathKind::JsonFile => vec![text],
        };
        self.store_paths(id, kind, state.enabled, &next)
    }

    /// Removes the configured path at `index`. Used so the page never sends a path string.
    pub fn remove_provider_path(
        &self,
        id: &ProviderId,
        index: usize,
    ) -> Result<Vec<ProviderId>, CoreError> {
        let _one = self
            .configuring
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (factory, state) = self.known(id)?;
        let kind = factory.path_kind(id);
        let mut current = configured_paths(&self.outputs.db, id)?;
        if index >= current.len() {
            return Err(StoreError::Invalid("path index out of range").into());
        }
        current.remove(index);
        self.store_paths(id, kind, state.enabled, &current)
    }

    fn store_paths(
        &self,
        id: &ProviderId,
        kind: PathKind,
        enabled: bool,
        paths: &[String],
    ) -> Result<Vec<ProviderId>, CoreError> {
        let checked = check_paths(kind, paths).map_err(StoreError::Invalid)?;
        let texts: Vec<Value> = checked
            .iter()
            .map(|path| Value::String(path.to_string_lossy().into_owned()))
            .collect();
        let config = Map::from_iter([(PATHS_KEY.to_owned(), Value::Array(texts))]);
        self.outputs.db.transaction(|c| {
            provider_state::set_config(c, id, &config)?;
            // The planets of the old paths are wrong now.
            cache::replace(c, id, &[], super::now_ms())
        })?;
        self.rebuild(
            id,
            Remembered {
                enabled,
                planets: Vec::new(),
            },
        )
    }

    fn known(&self, id: &ProviderId) -> Result<(&Arc<dyn ProviderFactory>, Remembered), CoreError> {
        let factory = self.factory.as_ref().ok_or(RegistryError::NotFound)?;
        let (_, state) = self.registry.snapshot(id).ok_or(RegistryError::NotFound)?;
        Ok((factory, state))
    }

    fn rebuild(&self, id: &ProviderId, next: Remembered) -> Result<Vec<ProviderId>, CoreError> {
        let (factory, _) = self.known(id)?;
        let stored = configured_paths(&self.outputs.db, id)?;
        let paths = usable_paths(factory.path_kind(id), &stored);
        let (provider, grant) = factory.build(id, &paths).ok_or(RegistryError::NotFound)?;
        let is_enabled = next.enabled;
        self.registry.replace(provider, &grant, next)?;
        for entry in self.registry.statuses() {
            if entry.provider_id == *id {
                self.outputs.status_changed(entry);
            }
        }
        self.outputs
            .events
            .send(CoreEvent::PlanetsChanged(vec![id.clone()]));
        let is_active = is_enabled && self.active_providers()?.contains(id);
        Ok(is_active.then(|| id.clone()).into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::RecordedEvents;
    use super::*;
    use crate::providers::fake::{grant, FakeProvider};
    use crate::providers::{Permissions, Provider};
    use tauri::async_runtime::block_on;

    struct FakeFactory;

    impl ProviderFactory for FakeFactory {
        fn ids(&self) -> Vec<ProviderId> {
            vec![ProviderId::from("apps")]
        }

        fn path_kind(&self, _: &ProviderId) -> PathKind {
            PathKind::Folders
        }

        fn build(
            &self,
            id: &ProviderId,
            _: &[PathBuf],
        ) -> Option<(Arc<dyn Provider>, Permissions)> {
            Some((FakeProvider::new(id.as_str()), grant()))
        }
    }

    fn core(db: Db) -> Core {
        let host = Arc::new(Host::default());
        let icons = Arc::new(IconStore::new(Arc::clone(&host.icons), None));
        let events = Box::new(RecordedEvents::default());
        Core::with_factory(db, events, host, Arc::new(FakeFactory), icons).unwrap()
    }

    fn id() -> ProviderId {
        ProviderId::from("apps")
    }

    #[test]
    fn a_disabled_provider_stays_disabled_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("orbit.db");
        let first = core(Db::open(&file).unwrap());
        block_on(first.refresh(&id())).unwrap();
        assert_eq!(first.set_provider_enabled(&id(), false).unwrap(), []);
        assert!(first.list_planets().unwrap().planets.is_empty());
        drop(first);

        let second = core(Db::open(&file).unwrap());
        assert!(!second.provider_settings().unwrap()[0].enabled);
        assert_eq!(second.set_provider_enabled(&id(), true).unwrap(), [id()]);
        assert_eq!(second.list_planets().unwrap().planets.len(), 1);
    }

    #[test]
    fn paths_are_checked_added_and_removed_by_index() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(Db::open_in_memory().unwrap());

        let refused = core.add_provider_path(&id(), std::path::Path::new("relative"));
        assert!(matches!(
            refused,
            Err(CoreError::Store(StoreError::Invalid(_)))
        ));
        assert!(core.provider_settings().unwrap()[0].paths.is_empty());

        block_on(core.refresh(&id())).unwrap();
        core.add_provider_path(&id(), dir.path()).unwrap();
        assert_eq!(core.provider_settings().unwrap()[0].paths.len(), 1);
        assert!(core.list_planets().unwrap().planets.is_empty());

        assert!(core.remove_provider_path(&id(), 5).is_err());
        core.remove_provider_path(&id(), 0).unwrap();
        assert!(core.provider_settings().unwrap()[0].paths.is_empty());

        let other = ProviderId::from("nope");
        assert!(core.add_provider_path(&other, dir.path()).is_err());
    }
}

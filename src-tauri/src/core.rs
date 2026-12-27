//! Use cases of the app. Connects the provider registry, the store and the event port.
//! Knows nothing about Tauri: `ipc` adapts commands and events to it.

mod configure;
mod island_items;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::icons::{IconStore, NoIcon};
use crate::platform::Host;
use crate::providers::registry::Remembered;
use crate::providers::{
    ActionId, Observer, Permissions, PlanetId, PlanetSpec, Provider, ProviderError,
    ProviderFactory, ProviderId, ProviderStatusEntry, Registry, RegistryError, SaveFailed,
};
use crate::store::orbit_apps::{self, OrbitAppsInfo, RankInput};
use crate::store::pins::{self, PlanetPin};
use crate::store::settings::{self, SettingChange, SettingsSnapshot};
use crate::store::{cache, provider_state, usage, Db, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Registry(#[from] RegistryError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreEvent {
    /// The planets of these providers may differ; the receiver lists them again.
    PlanetsChanged(Vec<ProviderId>),
    ProviderStatus(ProviderStatusEntry),
}

/// Outbound port for push events. `send` must not call back into `Core`.
pub trait EventSink: Send + Sync {
    fn send(&self, event: CoreEvent);
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanetList {
    pub planets: Vec<PlanetSpec>,
    /// Pins of the listed planets only.
    pub pins: Vec<PlanetPin>,
    /// App-only orbit membership: Favorites and auto-added Frequent apps (ADR-0022).
    pub orbit_apps: OrbitAppsInfo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activation {
    pub message: Option<String>,
    /// False when the action ran but its usage could not be saved.
    pub usage_recorded: bool,
    /// Set when the provider has to be refreshed after this action.
    pub refresh: Option<ProviderId>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HiddenPlanet {
    pub planet_id: PlanetId,
    pub orbit: String,
    pub title: String,
}

/// The store and the event port. The registry reports to it, so memory, cache and events change
/// in the same order.
struct Outputs {
    db: Db,
    events: Box<dyn EventSink>,
}

impl Observer for Outputs {
    fn save(&self, id: &ProviderId, planets: &[PlanetSpec]) -> Result<(), SaveFailed> {
        let now = now_ms();
        let present: Vec<PlanetId> = planets.iter().map(|p| p.id.clone()).collect();
        self.db
            .transaction(|c| {
                cache::replace(c, id, planets, now)?;
                provider_state::set_last_sync(c, id, now)?;
                pins::touch_and_prune(c, id, &present, now)?;
                usage::touch_and_prune(c, id, &present, now)?;
                if id.as_str() == "apps" {
                    orbit_apps::touch_and_prune(c, &present, now)?;
                }
                Ok(())
            })
            .map_err(|_| SaveFailed)
    }

    fn planets_changed(&self, id: &ProviderId) {
        self.events
            .send(CoreEvent::PlanetsChanged(vec![id.clone()]));
    }

    fn status_changed(&self, entry: ProviderStatusEntry) {
        self.events.send(CoreEvent::ProviderStatus(entry));
    }
}

pub use configure::ProviderSettings;

pub struct Core {
    registry: Registry,
    outputs: Outputs,
    /// `None` in tests with fake providers: their configuration cannot change.
    factory: Option<Arc<dyn ProviderFactory>>,
    icons: Arc<IconStore>,
    /// One configuration change at a time, so the stored and the running provider agree.
    configuring: Mutex<()>,
}

impl Core {
    /// Registers `providers`, each with the most it may declare. Fails on the first bad one:
    /// the list is compiled in, so a rejected manifest is a programming error.
    pub fn new(
        db: Db,
        events: Box<dyn EventSink>,
        providers: Vec<(Arc<dyn Provider>, Permissions)>,
    ) -> Result<Self, CoreError> {
        let registry = Registry::default();
        for (provider, grant) in providers {
            let mut store_result = Ok(());
            registry.register(provider, &grant, |id| match remembered(&db, id) {
                Ok(remembered) => remembered,
                Err(error) => {
                    store_result = Err(error);
                    Remembered::default()
                }
            })?;
            store_result?;
        }
        Ok(Self {
            registry,
            outputs: Outputs { db, events },
            factory: None,
            icons: Arc::new(IconStore::new(Host::default().icons, None)),
            configuring: Mutex::new(()),
        })
    }

    pub fn list_planets(&self) -> Result<PlanetList, CoreError> {
        let now = now_ms();
        let mut planets = self.registry.planets();
        let (pins, used, favorites, auto_added, launches_14d, settings_snap) =
            self.outputs.db.transaction(|c| {
                let since = now.saturating_sub(orbit_apps::AUTO_ADD_WINDOW_MS);
                Ok((
                    pins::list(c)?,
                    usage::all(c)?,
                    orbit_apps::list_favorites(c)?,
                    orbit_apps::list_auto_added(c)?,
                    orbit_apps::launch_counts_since(c, since)?,
                    settings::load(c)?,
                ))
            })?;
        let hidden: HashSet<PlanetId> = pins
            .iter()
            .filter(|pin| pin.hidden)
            .map(|pin| pin.planet_id.clone())
            .collect();
        let orbit_apps = orbit_apps::select_orbit_apps(&RankInput {
            planets: &planets,
            favorites: &favorites,
            auto_added: &auto_added,
            launch_counts_14d: &launches_14d,
            usage: &used,
            hidden: &hidden,
            max_planets: settings_snap.values.max_planets,
            auto_add: settings_snap.values.auto_add,
            now_ms: now,
        });
        apply_weights_and_orbits(&mut planets, &used, &orbit_apps, now);
        let pins = pins
            .into_iter()
            .filter(|pin| planets.iter().any(|planet| planet.id == pin.planet_id))
            .collect();
        Ok(PlanetList {
            planets,
            pins,
            orbit_apps,
        })
    }

    /// Runs an action of a listed planet; without `action`, the primary one.
    pub async fn activate(
        &self,
        planet_id: &PlanetId,
        action: Option<ActionId>,
    ) -> Result<Activation, CoreError> {
        let (provider_id, outcome) = self
            .registry
            .perform(planet_id, action, &self.outputs)
            .await?;
        let now = now_ms();
        // The action already ran, so a storage error must not look like a failed action.
        let usage_recorded = self
            .outputs
            .db
            .transaction(|c| {
                usage::record(c, planet_id, now)?;
                if provider_id.as_str() == "apps" {
                    let auto_add = settings::load(c)?.values.auto_add;
                    orbit_apps::record_launch(c, planet_id, now, auto_add)?;
                }
                Ok(())
            })
            .is_ok();
        if usage_recorded {
            // The weight or auto-added membership of the planet changed.
            let changed = vec![provider_id.clone()];
            self.outputs.events.send(CoreEvent::PlanetsChanged(changed));
        }
        Ok(Activation {
            message: outcome.message,
            usage_recorded,
            refresh: outcome.refresh.then_some(provider_id),
        })
    }

    /// The actions of a listed planet, as id and title.
    pub async fn actions(
        &self,
        planet_id: &PlanetId,
    ) -> Result<Vec<(ActionId, String)>, CoreError> {
        Ok(self.registry.actions(planet_id).await?)
    }

    /// The icon of an app. May take long: not for the main thread.
    pub fn icon(&self, key: &str) -> Result<Arc<Vec<u8>>, NoIcon> {
        self.icons.get(key)
    }

    /// Enabled providers whose refresh interval has passed.
    pub fn due_providers(&self) -> Vec<ProviderId> {
        self.registry.due(std::time::Instant::now())
    }

    /// On a clean exit: folds the database log into the file.
    pub fn checkpoint_database(&self) {
        self.outputs.db.checkpoint();
    }

    pub fn settings(&self) -> Result<SettingsSnapshot, CoreError> {
        Ok(self.outputs.db.transaction(settings::load)?)
    }

    pub fn change_setting(&self, change: &SettingChange) -> Result<SettingsSnapshot, CoreError> {
        let after = self.outputs.db.transaction(|c| {
            settings::set(c, change)?;
            settings::load(c)
        })?;
        if matches!(
            change,
            SettingChange::MaxPlanets(_) | SettingChange::AutoAdd(_)
        ) {
            self.outputs
                .events
                .send(CoreEvent::PlanetsChanged(vec![ProviderId::from("apps")]));
        }
        Ok(after)
    }

    /// Removes all pins and the layout settings (safe mode: "Reset layout").
    pub fn reset_layout(&self) -> Result<SettingsSnapshot, CoreError> {
        let snapshot = self.outputs.db.transaction(|c| {
            pins::clear(c)?;
            settings::reset_layout(c)?;
            settings::load(c)
        })?;
        let ids = self.registry.active_ids();
        self.outputs.events.send(CoreEvent::PlanetsChanged(ids));
        Ok(snapshot)
    }

    /// Pins a planet to a specific slot on its orbit.
    pub fn pin_planet(&self, planet_id: &PlanetId, orbit: &str, slot: u8) -> Result<(), CoreError> {
        let now = now_ms();
        self.outputs.db.transaction(|c| {
            let hidden = pins::get(c, planet_id)?.is_some_and(|p| p.hidden);
            pins::upsert_at(
                c,
                &PlanetPin {
                    planet_id: planet_id.clone(),
                    orbit: orbit.to_owned(),
                    slot: Some(slot),
                    hidden,
                },
                now,
            )
        })?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Removes the pinned slot of a planet (keeps hidden flag if hidden).
    pub fn unpin_planet(&self, planet_id: &PlanetId) -> Result<(), CoreError> {
        if !planet_id.is_well_formed() {
            return Err(StoreError::Invalid("the planet id is not valid").into());
        }
        let now = now_ms();
        self.outputs.db.transaction(|c| {
            let Some(existing) = pins::get(c, planet_id)? else {
                return Ok(());
            };
            if existing.hidden {
                pins::upsert_at(
                    c,
                    &PlanetPin {
                        slot: None,
                        ..existing
                    },
                    now,
                )
            } else {
                pins::remove(c, planet_id)?;
                Ok(())
            }
        })?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Hides a planet (keeps any existing pinned slot so unhiding restores it).
    pub fn hide_planet(&self, planet_id: &PlanetId, orbit: &str) -> Result<(), CoreError> {
        let now = now_ms();
        self.outputs.db.transaction(|c| {
            let existing = pins::get(c, planet_id)?;
            let slot = existing.as_ref().and_then(|p| p.slot);
            pins::upsert_at(
                c,
                &PlanetPin {
                    planet_id: planet_id.clone(),
                    orbit: orbit.to_owned(),
                    slot,
                    hidden: true,
                },
                now,
            )
        })?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Unhides a planet (keeps its pinned slot if it had one, otherwise deletes the row).
    pub fn unhide_planet(&self, planet_id: &PlanetId) -> Result<(), CoreError> {
        if !planet_id.is_well_formed() {
            return Err(StoreError::Invalid("the planet id is not valid").into());
        }
        let now = now_ms();
        self.outputs.db.transaction(|c| {
            let Some(existing) = pins::get(c, planet_id)? else {
                return Ok(());
            };
            if existing.slot.is_some() {
                pins::upsert_at(
                    c,
                    &PlanetPin {
                        hidden: false,
                        ..existing
                    },
                    now,
                )
            } else {
                pins::remove(c, planet_id)?;
                Ok(())
            }
        })?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Lists all hidden planets with a display title (from live planets if available, else id).
    pub fn hidden_planets(&self) -> Result<Vec<HiddenPlanet>, CoreError> {
        let all_pins = self.outputs.db.transaction(pins::list)?;
        let live = self.registry.planets();
        Ok(all_pins
            .into_iter()
            .filter(|pin| pin.hidden)
            .map(|pin| {
                let title = live
                    .iter()
                    .find(|p| p.id == pin.planet_id)
                    .map(|p| p.title.clone())
                    .unwrap_or_else(|| pin.planet_id.as_str().to_owned());
                HiddenPlanet {
                    planet_id: pin.planet_id,
                    orbit: pin.orbit,
                    title,
                }
            })
            .collect())
    }

    /// Marks an apps-provider planet as a Favorite.
    pub fn favorite_planet(&self, planet_id: &PlanetId) -> Result<(), CoreError> {
        let now = now_ms();
        self.outputs
            .db
            .transaction(|c| orbit_apps::add_favorite(c, planet_id, now))?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Removes an apps-provider planet from Favorites.
    pub fn unfavorite_planet(&self, planet_id: &PlanetId) -> Result<(), CoreError> {
        self.outputs
            .db
            .transaction(|c| orbit_apps::remove_favorite(c, planet_id))?;
        self.emit_planet_owner(planet_id);
        Ok(())
    }

    /// Replaces the Favorites set (used by the first-run app picker).
    pub fn set_favorite_planets(&self, planet_ids: &[PlanetId]) -> Result<(), CoreError> {
        let now = now_ms();
        self.outputs
            .db
            .transaction(|c| orbit_apps::set_favorites(c, planet_ids, now))?;
        self.outputs
            .events
            .send(CoreEvent::PlanetsChanged(vec![ProviderId::from("apps")]));
        Ok(())
    }

    /// Clears all auto-added apps and their launch history while keeping Favorites intact.
    pub fn reset_auto_apps(&self) -> Result<(), CoreError> {
        self.outputs.db.transaction(orbit_apps::reset_auto_added)?;
        self.outputs
            .events
            .send(CoreEvent::PlanetsChanged(vec![ProviderId::from("apps")]));
        Ok(())
    }

    /// Clears the one-time "new" marker on a newly auto-added app planet after its first hover.
    pub fn mark_planet_seen(&self, planet_id: &PlanetId) -> Result<(), CoreError> {
        let changed = self
            .outputs
            .db
            .transaction(|c| orbit_apps::mark_seen(c, planet_id))?;
        if changed {
            self.emit_planet_owner(planet_id);
        }
        Ok(())
    }

    fn emit_planet_owner(&self, planet_id: &PlanetId) {
        if let Some((provider, _)) = planet_id.as_str().split_once(':') {
            self.outputs
                .events
                .send(CoreEvent::PlanetsChanged(vec![ProviderId::from(provider)]));
        }
    }

    /// Safe mode: stops or starts all providers at once, without the database. Returns whether
    /// that changed anything. `announce_suspension` does the slow part.
    pub fn set_providers_suspended(&self, is_suspended: bool) -> bool {
        self.registry.set_suspended(is_suspended) != is_suspended
    }

    /// Tells the frontend about a suspension and returns the providers to refresh now. May wait
    /// for the database; if that fails, the frontend is told anyway.
    pub fn announce_suspension(&self, has_changed: bool) -> Vec<ProviderId> {
        let ids = self.active_providers().unwrap_or_else(|error| {
            tracing::error!(%error, "the providers could not be listed");
            Vec::new()
        });
        if has_changed {
            for entry in self.registry.statuses() {
                self.outputs.events.send(CoreEvent::ProviderStatus(entry));
            }
            self.outputs
                .events
                .send(CoreEvent::PlanetsChanged(ids.clone()));
        }
        ids
    }

    pub fn provider_statuses(&self) -> Vec<ProviderStatusEntry> {
        self.registry.statuses()
    }

    /// Enabled providers.
    pub fn active_providers(&self) -> Result<Vec<ProviderId>, CoreError> {
        Ok(self.registry.active_ids())
    }

    /// Refreshes one provider, saves its planets, and announces what changed. Provider failures
    /// are not errors here: they show up as a degraded status.
    pub async fn refresh(&self, id: &ProviderId) -> Result<(), CoreError> {
        Ok(self.registry.refresh(id, &self.outputs).await?)
    }
}

fn remembered(db: &Db, id: &ProviderId) -> Result<Remembered, StoreError> {
    let record = db.transaction(|c| provider_state::ensure(c, id))?;
    let planets = match db.transaction(|c| cache::load(c, id)) {
        Ok(planets) => planets,
        // Written by an older version. It is only a cache: start empty, the next refresh fills it.
        Err(StoreError::Json(_)) => Vec::new(),
        Err(error) => return Err(error),
    };
    Ok(Remembered {
        enabled: record.enabled,
        planets,
    })
}

fn apply_weights_and_orbits(
    planets: &mut [PlanetSpec],
    used: &std::collections::HashMap<PlanetId, usage::Usage>,
    orbit_apps: &OrbitAppsInfo,
    now: i64,
) {
    let fav_ids: HashSet<&PlanetId> = orbit_apps.favorites.iter().collect();
    let freq_ids: HashSet<&PlanetId> = orbit_apps.frequent.iter().collect();
    for planet in planets {
        if let Some(entry) = used.get(&planet.id) {
            planet.weight = usage::weight(planet.weight, *entry, now);
        }
        if fav_ids.contains(&planet.id) {
            planet.orbit = "favorites".to_owned();
        } else if freq_ids.contains(&planet.id) {
            planet.orbit = "frequent".to_owned();
        }
    }
}

/// Unix milliseconds; 0 if the system clock is before 1970.
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

impl CoreError {
    pub fn provider_error(&self) -> Option<&ProviderError> {
        match self {
            Self::Registry(RegistryError::Provider(error)) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::providers::fake::{grant, planet, Behavior, FakeProvider};
    use crate::providers::{DegradedReason, ProviderStatus};
    use std::path::Path;
    use std::sync::Mutex;
    use tauri::async_runtime::block_on;

    #[derive(Clone, Default)]
    pub struct RecordedEvents(Arc<Mutex<Vec<CoreEvent>>>);

    impl RecordedEvents {
        fn take(&self) -> Vec<CoreEvent> {
            std::mem::take(&mut self.0.lock().unwrap())
        }
    }

    impl EventSink for RecordedEvents {
        fn send(&self, event: CoreEvent) {
            self.0.lock().unwrap().push(event);
        }
    }

    pub fn core_with(db: Db, provider: &Arc<FakeProvider>) -> (Core, RecordedEvents) {
        let events = RecordedEvents::default();
        let providers: Vec<(Arc<dyn Provider>, Permissions)> = vec![(provider.clone(), grant())];
        let core = Core::new(db, Box::new(events.clone()), providers).unwrap();
        (core, events)
    }

    fn open(path: &Path) -> Db {
        Db::open(&path.join("orbit.db")).unwrap()
    }

    fn apps() -> ProviderId {
        ProviderId::from("apps")
    }

    #[test]
    fn a_refresh_is_announced_cached_and_listed_with_its_pin() {
        let (core, events) = core_with(Db::open_in_memory().unwrap(), &FakeProvider::new("apps"));
        let pin = |id: &str| PlanetPin {
            planet_id: PlanetId::from(id),
            orbit: "tools".to_owned(),
            slot: Some(3),
            hidden: false,
        };
        core.outputs
            .db
            .transaction(|c| {
                pins::upsert(c, &pin("apps:one"))?;
                pins::upsert(c, &pin("apps:gone"))
            })
            .unwrap();

        block_on(core.refresh(&apps())).unwrap();

        assert_eq!(
            core.list_planets().unwrap(),
            PlanetList {
                planets: vec![planet("apps", "one")],
                pins: vec![pin("apps:one")],
                orbit_apps: OrbitAppsInfo::default(),
            }
        );
        assert_eq!(events.take(), [CoreEvent::PlanetsChanged(vec![apps()])]);
        let cached = core
            .outputs
            .db
            .transaction(|c| cache::load(c, &apps()))
            .unwrap();
        assert_eq!(cached, [planet("apps", "one")]);
    }

    #[test]
    fn stale_planets_survive_a_restart_while_the_provider_fails() {
        let dir = tempfile::tempdir().unwrap();
        let provider = FakeProvider::new("apps");
        let (first, _) = core_with(open(dir.path()), &provider);
        block_on(first.refresh(&apps())).unwrap();
        drop(first);

        provider.set(Behavior::Fail);
        let (second, events) = core_with(open(dir.path()), &provider);
        block_on(second.refresh(&apps())).unwrap();

        assert_eq!(
            second.list_planets().unwrap().planets,
            [planet("apps", "one")]
        );
        let degraded = ProviderStatusEntry {
            provider_id: apps(),
            name: "Fake apps".to_owned(),
            status: ProviderStatus::Degraded(DegradedReason::Unavailable),
        };
        assert_eq!(events.take(), [CoreEvent::ProviderStatus(degraded.clone())]);
        // The same failure again is not news.
        block_on(second.refresh(&apps())).unwrap();
        assert!(events.take().is_empty());
        assert_eq!(second.provider_statuses(), [degraded]);
    }

    #[test]
    fn an_unreadable_cache_row_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let db = open(dir.path());
        db.transaction(|c| {
            provider_state::ensure(c, &apps())?;
            c.execute(
                "INSERT INTO provider_cache VALUES ('apps', 'apps:x', '{\"old\":1}', 1)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        let (core, _) = core_with(db, &FakeProvider::new("apps"));
        assert!(core.list_planets().unwrap().planets.is_empty());
    }

    #[test]
    fn a_failed_cache_write_keeps_planets_and_degrades() {
        let (core, _) = core_with(Db::open_in_memory().unwrap(), &FakeProvider::new("apps"));
        core.outputs
            .db
            .transaction(|c| {
                c.execute("DROP TABLE provider_cache", [])?;
                Ok(())
            })
            .unwrap();
        block_on(core.refresh(&apps())).unwrap();
        assert_eq!(core.list_planets().unwrap().planets.len(), 1);
        assert_eq!(
            core.provider_statuses()[0].status,
            ProviderStatus::Degraded(DegradedReason::CacheFailed)
        );
    }

    #[test]
    fn activation_records_usage_and_asks_for_a_refresh() {
        let (core, _) = core_with(Db::open_in_memory().unwrap(), &FakeProvider::new("apps"));
        block_on(core.refresh(&apps())).unwrap();
        let id = PlanetId::from("apps:one");

        let activation = block_on(core.activate(&id, None)).unwrap();

        assert_eq!(activation.refresh, Some(apps()));
        assert!(activation.usage_recorded);
        let usage = core.outputs.db.transaction(|c| usage::get(c, &id)).unwrap();
        assert_eq!(usage.map(|usage| usage.count), Some(1));
    }

    #[test]
    fn a_failed_activation_records_no_usage() {
        let provider = FakeProvider::new("apps");
        let (core, events) = core_with(Db::open_in_memory().unwrap(), &provider);
        block_on(core.refresh(&apps())).unwrap();
        events.take();
        provider.set(Behavior::NeedsAuth);
        let id = PlanetId::from("apps:one");

        let error = block_on(core.activate(&id, None)).unwrap_err();

        assert_eq!(error.provider_error(), Some(&ProviderError::NeedsAuth));
        assert!(matches!(
            events.take()[..],
            [CoreEvent::ProviderStatus(ProviderStatusEntry {
                status: ProviderStatus::NeedsAuth,
                ..
            })]
        ));
        assert_eq!(
            core.outputs.db.transaction(|c| usage::get(c, &id)).unwrap(),
            None
        );
    }

    #[test]
    fn resetting_the_layout_removes_pins_and_layout_settings_only() {
        let (core, events) = core_with(Db::open_in_memory().unwrap(), &FakeProvider::new("apps"));
        let pin = PlanetPin {
            planet_id: PlanetId::from("apps:one"),
            orbit: "tools".to_owned(),
            slot: Some(3),
            hidden: false,
        };
        core.outputs
            .db
            .transaction(|c| pins::upsert(c, &pin))
            .unwrap();
        let floating = SettingChange::WindowMode(crate::shell::WindowModeChoice::Floating);
        core.change_setting(&floating).unwrap();
        let hotkey = SettingChange::Hotkey("Ctrl+Shift+K".to_owned());
        core.change_setting(&hotkey).unwrap();

        let values = core.reset_layout().unwrap().values;

        assert_eq!(values.window_mode, crate::shell::WindowModeChoice::Auto);
        assert_eq!(values.hotkey, "Ctrl+Shift+K");
        assert!(core.outputs.db.transaction(pins::list).unwrap().is_empty());
        assert_eq!(events.take(), [CoreEvent::PlanetsChanged(vec![apps()])]);
    }

    #[test]
    fn suspending_the_providers_is_announced_once() {
        let (core, events) = core_with(Db::open_in_memory().unwrap(), &FakeProvider::new("apps"));
        assert!(!core.set_providers_suspended(false));
        assert_eq!(core.announce_suspension(false), [apps()]);
        assert!(events.take().is_empty());

        assert!(core.set_providers_suspended(true));
        assert!(core.announce_suspension(true).is_empty());
        let events = events.take();
        assert!(matches!(events[0], CoreEvent::ProviderStatus(_)));
        assert_eq!(events[1..], [CoreEvent::PlanetsChanged(Vec::new())]);
        assert!(block_on(core.refresh(&apps())).is_err());
    }
}

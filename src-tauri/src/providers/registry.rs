//! Owns the providers. Validates manifests, checks permissions before every call, contains
//! failures and panics, and keeps the last good planets of a failing provider.

use std::collections::BTreeMap;
use std::future::{poll_fn, Future};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, Weak};
use std::task::Poll;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::ctx::{Ctx, Permissions};
use super::manifest::{ProviderManifest, RefreshPolicy};
use super::planet::{validate_planets, ActionId, ActionOutcome, PlanetId, PlanetSpec, ProviderId};
use super::r#trait::{DegradedReason, Provider, ProviderError, ProviderStatus};
use crate::platform::Host;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RegistryError {
    #[error("the manifest is invalid: {0}")]
    InvalidManifest(String),
    #[error("the manifest asks for more than the provider was granted")]
    ExceedsGrant,
    #[error("the provider id is already registered")]
    Duplicate,
    #[error("no such provider, planet or action")]
    NotFound,
    #[error("providers are off in safe mode")]
    Suspended,
    #[error(transparent)]
    Provider(#[from] ProviderError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatusEntry {
    pub provider_id: ProviderId,
    pub name: String,
    pub status: ProviderStatus,
}

/// What the store remembers about a provider from earlier runs.
#[derive(Debug, Clone, Default)]
pub struct Remembered {
    pub enabled: bool,
    /// Last good planets. Dropped if they no longer pass validation.
    pub planets: Vec<PlanetSpec>,
}

/// Receives what a refresh or an action changed. It is called while the provider's state is
/// locked, so saves and announcements happen in the order of the changes. An implementation must
/// not call back into the registry.
pub trait Observer: Send + Sync {
    /// Saves the new planets for the next start.
    fn save(&self, id: &ProviderId, planets: &[PlanetSpec]) -> Result<(), SaveFailed>;
    fn planets_changed(&self, id: &ProviderId);
    /// Called only when the status differs from the one before.
    fn status_changed(&self, entry: ProviderStatusEntry);
}

/// The planets could not be saved. The provider is then shown as `CacheFailed`.
#[derive(Debug)]
pub struct SaveFailed;

struct State {
    status: ProviderStatus,
    planets: Vec<PlanetSpec>,
    /// Number of the last refresh that started, and of the last one whose result was kept.
    started: u64,
    committed: u64,
    /// When the last refresh started.
    started_at: Option<Instant>,
}

struct Entry {
    provider: Arc<dyn Provider>,
    /// Frozen at registration; every later check uses this copy.
    manifest: ProviderManifest,
    ctx: Ctx,
    enabled: bool,
    state: Mutex<State>,
    /// Set when the entry was replaced: results of calls that are still running are dropped.
    is_retired: AtomicBool,
    /// Alive while the work of a list is still running, also after its time limit.
    listing: Mutex<Weak<()>>,
}

impl Entry {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn listing(&self) -> MutexGuard<'_, Weak<()>> {
        self.listing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_active(&self) -> bool {
        self.enabled
    }

    /// Runs before every call. A provider whose manifest changed is not called at all.
    fn check_manifest(&self) -> Result<(), ProviderError> {
        if contain(|| self.provider.manifest())? == self.manifest {
            Ok(())
        } else {
            Err(ProviderError::PermissionDenied(
                "the manifest changed after registration".to_owned(),
            ))
        }
    }

    async fn list_fast(&self) -> Option<Result<Vec<PlanetSpec>, ProviderError>> {
        if let Err(error) = self.check_manifest() {
            return Some(Err(error));
        }
        let lease = Arc::new(());
        *self.listing() = Arc::downgrade(&lease);
        let ctx = self.ctx.with_lease(lease);
        let call = contain_async(self.provider.list_fast(&ctx));
        let outcome = within(self.manifest.timeouts.list, call).await;
        match outcome {
            Ok(Ok(Some(Ok(planets)))) => match validate_planets(&self.manifest.id, &planets) {
                Ok(()) => Some(Ok(planets)),
                Err(reason) => Some(Err(ProviderError::InvalidData(reason.to_owned()))),
            },
            Ok(Ok(Some(Err(error)))) => Some(Err(error)),
            Ok(Ok(None)) => None,
            Ok(Err(error)) | Err(error) => Some(Err(error)),
        }
    }

    async fn list(&self) -> Result<(Vec<PlanetSpec>, ProviderStatus), ProviderError> {
        self.check_manifest()?;
        let lease = Arc::new(());
        *self.listing() = Arc::downgrade(&lease);
        let ctx = self.ctx.with_lease(lease);
        let call = contain_async(self.provider.list(&ctx));
        let planets = within(self.manifest.timeouts.list, call).await???;
        validate_planets(&self.manifest.id, &planets)
            .map_err(|reason| ProviderError::InvalidData(reason.to_owned()))?;
        let status = contain(|| self.provider.status())?;
        Ok((planets, status))
    }

    fn set_status(&self, state: &mut State, status: ProviderStatus, observer: &dyn Observer) {
        if state.status != status {
            state.status = status;
            observer.status_changed(self.status_entry(status));
        }
    }

    fn status_entry(&self, status: ProviderStatus) -> ProviderStatusEntry {
        ProviderStatusEntry {
            provider_id: self.manifest.id.clone(),
            name: self.manifest.name.clone(),
            status,
        }
    }

    fn current_status(&self) -> ProviderStatusEntry {
        let status = self.state().status;
        self.status_entry(status)
    }
}

#[derive(Default)]
pub struct Registry {
    entries: RwLock<BTreeMap<ProviderId, Arc<Entry>>>,
    /// Safe mode: no provider is called, and no planet is listed.
    is_suspended: AtomicBool,
    host: Arc<Host>,
}

impl Registry {
    pub fn new(host: Arc<Host>) -> Self {
        Self {
            host,
            ..Self::default()
        }
    }

    /// Adds a provider. `grant` is the most it may declare; the app decides it, not the provider.
    pub fn register(
        &self,
        provider: Arc<dyn Provider>,
        grant: &Permissions,
        remember: impl FnOnce(&ProviderId) -> Remembered,
    ) -> Result<ProviderId, RegistryError> {
        let manifest = checked_manifest(&*provider, grant)?;
        let id = manifest.id.clone();
        if self.entry(&id).is_some() {
            return Err(RegistryError::Duplicate);
        }
        let entry = self.new_entry(provider, manifest, remember(&id))?;
        self.write().insert(id.clone(), Arc::new(entry));
        Ok(id)
    }

    /// Swaps a registered provider for a new one, after its configuration or enabled flag changed.
    pub fn replace(
        &self,
        provider: Arc<dyn Provider>,
        grant: &Permissions,
        remembered: Remembered,
    ) -> Result<ProviderId, RegistryError> {
        let manifest = checked_manifest(&*provider, grant)?;
        let id = manifest.id.clone();
        let entry = self.new_entry(provider, manifest, remembered)?;
        let mut entries = self.write();
        let old = entries.get_mut(&id).ok_or(RegistryError::NotFound)?;
        {
            // Under the old lock, so a running refresh cannot commit afterwards.
            let _state = old.state();
            old.is_retired.store(true, Ordering::Release);
        }
        *old = Arc::new(entry);
        Ok(id)
    }

    fn new_entry(
        &self,
        provider: Arc<dyn Provider>,
        manifest: ProviderManifest,
        remembered: Remembered,
    ) -> Result<Entry, RegistryError> {
        let ctx = Ctx::new(manifest.permissions.clone(), Arc::clone(&self.host))
            .map_err(RegistryError::InvalidManifest)?;
        let Remembered { enabled, planets } = remembered;
        let is_usable = validate_planets(&manifest.id, &planets).is_ok();
        Ok(Entry {
            ctx,
            provider,
            manifest,
            enabled,
            is_retired: AtomicBool::new(false),
            listing: Mutex::default(),
            state: Mutex::new(State {
                status: if enabled {
                    ProviderStatus::Ready
                } else {
                    ProviderStatus::Disabled
                },
                planets: if is_usable { planets } else { Vec::new() },
                started: 0,
                committed: 0,
                started_at: None,
            }),
        })
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<ProviderId, Arc<Entry>>> {
        self.entries.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn entry(&self, id: &ProviderId) -> Option<Arc<Entry>> {
        self.entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    fn all(&self) -> Vec<Arc<Entry>> {
        self.entries
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    /// Name, enabled flag and current planets of a provider.
    pub fn snapshot(&self, id: &ProviderId) -> Option<(String, Remembered)> {
        let entry = self.entry(id)?;
        let remembered = Remembered {
            enabled: entry.enabled,
            planets: entry.state().planets.clone(),
        };
        Some((entry.manifest.name.clone(), remembered))
    }

    /// Active providers whose refresh interval has passed at `now`.
    pub fn due(&self, now: Instant) -> Vec<ProviderId> {
        if self.is_suspended() {
            return Vec::new();
        }
        self.all()
            .iter()
            .filter(|entry| entry.is_active())
            .filter(|entry| entry.listing().strong_count() == 0)
            .filter(|entry| match entry.manifest.refresh {
                RefreshPolicy::OnDemand => false,
                RefreshPolicy::Interval { seconds } => {
                    let interval = Duration::from_secs(u64::from(seconds));
                    entry
                        .state()
                        .started_at
                        .is_none_or(|at| now.saturating_duration_since(at) >= interval)
                }
            })
            .map(|entry| entry.manifest.id.clone())
            .collect()
    }

    /// Returns the previous value.
    pub fn set_suspended(&self, is_suspended: bool) -> bool {
        self.is_suspended.swap(is_suspended, Ordering::AcqRel)
    }

    pub fn is_suspended(&self) -> bool {
        self.is_suspended.load(Ordering::Acquire)
    }

    fn ensure_running(&self) -> Result<(), RegistryError> {
        if self.is_suspended() {
            Err(RegistryError::Suspended)
        } else {
            Ok(())
        }
    }

    /// Ids of the enabled providers.
    pub fn active_ids(&self) -> Vec<ProviderId> {
        self.all()
            .iter()
            .filter(|entry| !self.is_suspended() && entry.is_active())
            .map(|entry| entry.manifest.id.clone())
            .collect()
    }

    /// Current planets of enabled providers, stale ones included. Calls no provider, so it never blocks.
    pub fn planets(&self) -> Vec<PlanetSpec> {
        self.all()
            .iter()
            .filter(|entry| !self.is_suspended() && entry.is_active())
            .flat_map(|entry| entry.state().planets.clone())
            .collect()
    }

    pub fn statuses(&self) -> Vec<ProviderStatusEntry> {
        self.all()
            .iter()
            .map(|entry| {
                if self.is_suspended() {
                    entry.status_entry(ProviderStatus::Disabled)
                } else {
                    entry.current_status()
                }
            })
            .collect()
    }

    pub fn status(&self, id: &ProviderId) -> Option<ProviderStatusEntry> {
        self.entry(id).map(|entry| entry.current_status())
    }

    /// Asks one provider for its planets. On failure the old planets stay and the status changes.
    pub async fn refresh(
        &self,
        id: &ProviderId,
        observer: &dyn Observer,
    ) -> Result<(), RegistryError> {
        self.ensure_running()?;
        let entry = self.entry(id).ok_or(RegistryError::NotFound)?;
        if !entry.enabled {
            return Ok(());
        }
        let ticket = {
            let mut state = entry.state();
            state.started += 1;
            state.started_at = Some(Instant::now());
            state.started
        };

        let began = Instant::now();
        if ticket == 1 {
            if let Some(Ok(fast)) = entry.list_fast().await {
                if !fast.is_empty() && !self.is_suspended() {
                    let count = fast.len();
                    let elapsed_ms = began.elapsed().as_millis();
                    tracing::info!(provider = id.as_str(), count, elapsed_ms, "first planets");
                    let mut state = entry.state();
                    if ticket >= state.committed
                        && !entry.is_retired.load(Ordering::Acquire)
                        && state.planets.is_empty()
                    {
                        state.planets = fast;
                        observer.planets_changed(id);
                    }
                }
            }
        }
        let result = entry.list().await;
        if ticket == 1 {
            // Numbers only: what was listed never goes into the log.
            let count = result.as_ref().map_or(0, |(planets, _)| planets.len());
            let elapsed_ms = began.elapsed().as_millis();
            tracing::info!(provider = id.as_str(), count, elapsed_ms, "first list");
        }

        self.ensure_running()?; // Safe mode started in between: the result is dropped.
        let mut state = entry.state();
        if ticket < state.committed || entry.is_retired.load(Ordering::Acquire) {
            return Ok(()); // A later refresh has finished, or the provider was replaced.
        }
        state.committed = ticket;
        let status = match result {
            Ok((planets, status)) => {
                let is_unsaved =
                    state.status == ProviderStatus::Degraded(DegradedReason::CacheFailed);
                if state.planets == planets && !is_unsaved {
                    status // Nothing new: nobody has to list or save again.
                } else {
                    let saved = observer.save(id, &planets);
                    state.planets = planets;
                    observer.planets_changed(id);
                    saved.map_or(
                        ProviderStatus::Degraded(DegradedReason::CacheFailed),
                        |()| status,
                    )
                }
            }
            Err(error) => ProviderStatus::from(&error),
        };
        entry.set_status(&mut state, status, observer);
        Ok(())
    }

    /// Runs an action of a planet that is currently listed; without `action`, the
    /// primary one. The id comes from the frontend, so it is only used to look the planet up.
    pub async fn perform(
        &self,
        planet_id: &PlanetId,
        action: Option<ActionId>,
        observer: &dyn Observer,
    ) -> Result<(ProviderId, ActionOutcome), RegistryError> {
        self.ensure_running()?;
        let (entry, planet) = self.find_planet(planet_id).ok_or(RegistryError::NotFound)?;
        let action = action.unwrap_or(planet.primary_action);

        entry.check_manifest()?;
        let limit = entry.manifest.timeouts.perform;
        let call = async {
            let actions = contain_async(entry.provider.actions(planet_id)).await?;
            let spec = actions
                .iter()
                .find(|spec| spec.id == action)
                .ok_or(RegistryError::NotFound)?;
            let ctx = entry.ctx.narrowed_to(&spec.requires)?;
            let call = entry
                .provider
                .perform(&ctx, planet_id, &action, Value::Null);
            Ok::<_, RegistryError>(contain_async(call).await??)
        };
        let outcome = within(limit, call)
            .await
            .unwrap_or_else(|error| Err(error.into()));
        if let Err(RegistryError::Provider(
            error @ (ProviderError::NeedsAuth | ProviderError::Crashed | ProviderError::Timeout),
        )) = &outcome
        {
            entry.set_status(&mut entry.state(), ProviderStatus::from(error), observer);
        }
        Ok((entry.manifest.id.clone(), outcome?.with_bounded_message()))
    }

    /// The actions of a listed planet, as id and title.
    pub async fn actions(
        &self,
        planet_id: &PlanetId,
    ) -> Result<Vec<(ActionId, String)>, RegistryError> {
        self.ensure_running()?;
        let (entry, _) = self.find_planet(planet_id).ok_or(RegistryError::NotFound)?;
        entry.check_manifest()?;
        let call = contain_async(entry.provider.actions(planet_id));
        let actions = within(entry.manifest.timeouts.perform, call).await??;
        Ok(actions
            .into_iter()
            .map(|spec| (spec.id, spec.title))
            .collect())
    }

    fn find_planet(&self, planet_id: &PlanetId) -> Option<(Arc<Entry>, PlanetSpec)> {
        self.all()
            .into_iter()
            .filter(|entry| entry.is_active())
            .find_map(|entry| {
                let planet = entry
                    .state()
                    .planets
                    .iter()
                    .find(|planet| planet.id == *planet_id)
                    .cloned();
                planet.map(|planet| (entry, planet))
            })
    }
}

/// The manifest, checked against what the app grants.
fn checked_manifest(
    provider: &dyn Provider,
    grant: &Permissions,
) -> Result<ProviderManifest, RegistryError> {
    let manifest = contain(|| provider.manifest())?;
    manifest
        .validate()
        .map_err(RegistryError::InvalidManifest)?;
    if !manifest.permissions.is_within(grant) {
        return Err(RegistryError::ExceedsGrant);
    }
    Ok(manifest)
}

/// Stops waiting after `limit`. Blocking work that a provider started may still finish later.
async fn within<T>(limit: Duration, call: impl Future<Output = T>) -> Result<T, ProviderError> {
    tokio::time::timeout(limit, call)
        .await
        .map_err(|_| ProviderError::Timeout)
}

/// Turns a panic into `ProviderError::Crashed`.
fn contain<T>(call: impl FnOnce() -> T) -> Result<T, ProviderError> {
    catch_unwind(AssertUnwindSafe(call)).map_err(|_| ProviderError::Crashed)
}

/// Same as `contain`, for a future. After a panic the future is dropped and never polled again.
async fn contain_async<T>(future: impl Future<Output = T> + Send) -> Result<T, ProviderError> {
    let mut future = Box::pin(future);
    poll_fn(move |cx| match contain(|| future.as_mut().poll(cx)) {
        Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
        Ok(Poll::Pending) => Poll::Pending,
        Err(error) => Poll::Ready(Err(error)),
    })
    .await
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;

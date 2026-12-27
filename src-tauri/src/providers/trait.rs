//! The `Provider` trait (the project plan §1.2) and its status and error types.

use std::any::Any;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use super::ctx::Ctx;
use super::manifest::ProviderManifest;
use super::planet::{ActionId, ActionOutcome, ActionSpec, PlanetId, PlanetSpec, ProviderId};

/// A source of planets and their actions. Implementations reach files, hosts and programs only
/// after `Ctx` allowed it, return errors instead of panicking, and never log user content.
#[async_trait]
pub trait Provider: Send + Sync {
    /// Must return the same value on every call. The registry refuses a provider that changes it.
    fn manifest(&self) -> ProviderManifest;

    /// Optional fast first phase before `list` (e.g. Start Menu shortcuts before AppsFolder).
    async fn list_fast(&self, _ctx: &Ctx) -> Option<Result<Vec<PlanetSpec>, ProviderError>> {
        None
    }

    async fn list(&self, ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError>;

    async fn actions(&self, planet: &PlanetId) -> Vec<ActionSpec>;

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        args: Value,
    ) -> Result<ActionOutcome, ProviderError>;

    /// Optional push updates. Watching stops when the handle is dropped. Wired in M7.
    fn watch(&self, _ctx: &Ctx, _changes: ChangeSender) -> Option<WatchHandle> {
        None
    }

    fn status(&self) -> ProviderStatus;
}

/// Tells the shell that a provider has new data.
pub type ChangeSender = Arc<dyn Fn(ProviderId) + Send + Sync>;

/// Keeps a watcher alive. Dropping it stops the watcher.
pub struct WatchHandle(#[allow(dead_code)] Box<dyn Any + Send>);

impl WatchHandle {
    pub fn new(guard: impl Any + Send) -> Self {
        Self(Box::new(guard))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "state", content = "reason", rename_all = "camelCase")]
pub enum ProviderStatus {
    Ready,
    NeedsAuth,
    Degraded(DegradedReason),
    Disabled,
}

/// Why a provider is degraded. A closed list, so no path or message can leak to the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DegradedReason {
    PermissionDenied,
    Unavailable,
    InvalidData,
    Crashed,
    /// The planets are current, but they could not be saved for the next start.
    CacheFailed,
    /// The provider did not answer in time.
    Timeout,
    /// The source has not been updated for a long time.
    Stale,
}

/// Provider failures. The text is for developers and never crosses the IPC boundary.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    #[error("sign-in is required")]
    NeedsAuth,
    #[error("unavailable: {0}")]
    Unavailable(String),
    #[error("invalid data: {0}")]
    InvalidData(String),
    #[error("the provider crashed")]
    Crashed,
    #[error("the provider did not answer in time")]
    Timeout,
}

impl From<&ProviderError> for ProviderStatus {
    fn from(error: &ProviderError) -> Self {
        match error {
            ProviderError::NeedsAuth => Self::NeedsAuth,
            ProviderError::PermissionDenied(_) => Self::Degraded(DegradedReason::PermissionDenied),
            ProviderError::Unavailable(_) => Self::Degraded(DegradedReason::Unavailable),
            ProviderError::InvalidData(_) => Self::Degraded(DegradedReason::InvalidData),
            ProviderError::Crashed => Self::Degraded(DegradedReason::Crashed),
            ProviderError::Timeout => Self::Degraded(DegradedReason::Timeout),
        }
    }
}

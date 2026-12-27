//! Google Calendar read-only provider (M9, ADR-0027).
//!
//! Declares exact Google API hosts and `Capability::OpenHttpsUrl` through `Ctx`. Feeds Day-ring
//! arcs, Hub next-meeting readout, and Island Agenda; never draws planets on app orbits.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;

use crate::google::state::GoogleAccountState;
use crate::google::{google_permissions, GoogleService};
use crate::providers::ctx::{AccessRequest, Capability, Ctx, Permissions};
use crate::providers::{
    ActionId, ActionOutcome, ActionSpec, DegradedReason, PlanetId, PlanetSpec, Provider,
    ProviderError, ProviderId, ProviderManifest, ProviderStatus, RefreshPolicy, Timeouts,
};

pub fn permissions() -> Permissions {
    google_permissions()
}

pub struct CalendarProvider {
    google: Arc<GoogleService>,
}

impl CalendarProvider {
    pub fn new(google: Arc<GoogleService>) -> Self {
        Self { google }
    }
}

#[async_trait]
impl Provider for CalendarProvider {
    fn manifest(&self) -> ProviderManifest {
        ProviderManifest {
            id: ProviderId::from("calendar"),
            name: "Google Calendar".to_owned(),
            category: "day".to_owned(),
            permissions: permissions(),
            refresh: RefreshPolicy::OnDemand,
            timeouts: Timeouts::default(),
        }
    }

    async fn list(&self, _ctx: &Ctx) -> Result<Vec<PlanetSpec>, ProviderError> {
        Ok(self.google.calendar_planets())
    }

    async fn actions(&self, planet: &PlanetId) -> Vec<ActionSpec> {
        if self.google.has_action_url(planet) {
            vec![ActionSpec {
                id: ActionId::from("join"),
                title: "Join meeting".to_owned(),
                requires: vec![AccessRequest::Capability(Capability::OpenHttpsUrl)],
            }]
        } else {
            Vec::new()
        }
    }

    async fn perform(
        &self,
        ctx: &Ctx,
        planet: &PlanetId,
        action: &ActionId,
        _args: Value,
    ) -> Result<ActionOutcome, ProviderError> {
        if action.as_str() != "join" {
            return Err(ProviderError::Unavailable("unsupported action".to_owned()));
        }
        self.google.open_planet_url(ctx, planet, false)?;
        Ok(ActionOutcome::default())
    }

    fn status(&self) -> ProviderStatus {
        let st = self.google.status();
        match st.state {
            GoogleAccountState::Connected => {
                if st.stale {
                    ProviderStatus::Degraded(DegradedReason::Stale)
                } else {
                    ProviderStatus::Ready
                }
            }
            GoogleAccountState::ReauthNeeded => ProviderStatus::NeedsAuth,
            GoogleAccountState::Error => ProviderStatus::Degraded(DegradedReason::Unavailable),
            GoogleAccountState::NotConfigured
            | GoogleAccountState::Disconnected
            | GoogleAccountState::Connecting => ProviderStatus::Disabled,
        }
    }
}

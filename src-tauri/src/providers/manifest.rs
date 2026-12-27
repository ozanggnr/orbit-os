//! Provider manifest: identity, declared permissions and refresh policy.

use std::time::Duration;

use super::ctx::Permissions;
use super::planet::{is_slug, ProviderId};

const MIN_REFRESH_SECONDS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshPolicy {
    /// Refreshed at startup and on request only.
    OnDemand,
    Interval {
        seconds: u32,
    },
}

/// Longest a call may take before the registry stops waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub list: Duration,
    pub perform: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            list: Duration::from_secs(5),
            perform: Duration::from_secs(10),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderManifest {
    pub id: ProviderId,
    pub name: String,
    /// Default orbit of this provider's planets.
    pub category: String,
    pub permissions: Permissions,
    pub refresh: RefreshPolicy,
    pub timeouts: Timeouts,
}

impl ProviderManifest {
    pub(super) fn validate(&self) -> Result<(), String> {
        if !is_slug(self.id.as_str()) || !is_slug(&self.category) {
            return Err("the id and the category must be slugs".to_owned());
        }
        if self.name.trim().is_empty() {
            return Err("the name is empty".to_owned());
        }
        if matches!(self.refresh, RefreshPolicy::Interval { seconds } if seconds < MIN_REFRESH_SECONDS)
        {
            return Err(format!(
                "the refresh interval is under {MIN_REFRESH_SECONDS} seconds"
            ));
        }
        if self.timeouts.list.is_zero() || self.timeouts.perform.is_zero() {
            return Err("a time limit is zero".to_owned());
        }
        self.permissions.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::manifest;
    use super::*;

    #[test]
    fn rejects_incomplete_manifests() {
        assert!(manifest("apps").validate().is_ok());
        let changes: [fn(&mut ProviderManifest); 5] = [
            |m| m.id = ProviderId::from("Apps:1"),
            |m| m.category = String::new(),
            |m| m.name = " ".to_owned(),
            |m| m.refresh = RefreshPolicy::Interval { seconds: 1 },
            |m| m.permissions.hosts = vec!["*".to_owned()],
        ];
        for change in changes {
            let mut broken = manifest("apps");
            change(&mut broken);
            assert!(broken.validate().is_err(), "{broken:?}");
        }
    }
}

//! Small helpers that the providers share.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};

use super::planet::{
    ActionId, ActionSpec, IconRef, PlanetId, PlanetSpec, ProviderId, Urgency, MAX_TEXT_LENGTH,
};
use super::r#trait::ProviderError;
use super::{AccessRequest, Capability};

/// One line that fits a planet label, or `None` when nothing is left of the text.
pub fn label(text: &str) -> Option<String> {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let short: String = clean.trim().chars().take(MAX_TEXT_LENGTH).collect();
    (!short.is_empty()).then_some(short)
}

/// A planet with the usual defaults. `external` is unique inside the provider.
pub fn planet(
    provider: &str,
    external: &str,
    title: String,
    glyph: &str,
    action: &str,
) -> PlanetSpec {
    PlanetSpec {
        id: PlanetId::from(format!("{provider}:{external}")),
        provider_id: ProviderId::from(provider),
        orbit: "tools".to_owned(),
        title,
        subtitle: None,
        icon: IconRef::Glyph(glyph.to_owned()),
        weight: 0.4,
        urgency: Urgency::None,
        badge: None,
        primary_action: ActionId::from(action),
        starts_at: None,
        ends_at: None,
    }
}

pub fn action(id: &str, title: &str, capability: Capability) -> ActionSpec {
    ActionSpec {
        id: ActionId::from(id),
        title: title.to_owned(),
        requires: vec![AccessRequest::Capability(capability)],
    }
}

/// What the last list knew about each planet. Actions take paths and ids from here only.
#[derive(Debug)]
pub struct Known<T>(Mutex<HashMap<PlanetId, T>>);

impl<T> Default for Known<T> {
    fn default() -> Self {
        Self(Mutex::new(HashMap::new()))
    }
}

impl<T: Clone> Known<T> {
    pub fn replace(&self, entries: impl IntoIterator<Item = (PlanetId, T)>) {
        let next = entries.into_iter().collect();
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = next;
    }

    pub fn get(&self, planet: &PlanetId) -> Result<T, ProviderError> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(planet)
            .cloned()
            .ok_or_else(|| ProviderError::Unavailable("the item is not listed".to_owned()))
    }
}

/// Keeps the first of each key.
pub fn unique_by<T, K: Eq + Hash>(items: Vec<T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut seen = HashSet::new();
    items
        .into_iter()
        .filter(|item| seen.insert(key(item)))
        .collect()
}

pub fn unknown_action() -> ProviderError {
    ProviderError::Unavailable("unknown action".to_owned())
}

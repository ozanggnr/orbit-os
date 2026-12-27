//! Planet and action types. `PlanetSpec` is the wire format (exported to `src/ipc/generated.ts`).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::ctx::AccessRequest;

const MAX_PLANETS: usize = 2_000;
const MAX_PLANET_ID_LENGTH: usize = 512;
pub(super) const MAX_TEXT_LENGTH: usize = 256;
const MAX_ID_LENGTH: usize = 64;

macro_rules! string_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $name {
            fn from(value: &str) -> Self {
                Self(value.to_owned())
            }
        }

        impl From<String> for $name {
            fn from(value: String) -> Self {
                Self(value)
            }
        }
    };
}

string_id!(
    /// Slug of a provider, for example `apps`.
    ProviderId
);
string_id!(
    /// Stable planet id: `{providerId}:{externalId}`.
    PlanetId
);
string_id!(
    /// Slug of an action, for example `open`.
    ActionId
);

impl PlanetId {
    /// `{provider}:{external}` with both parts present.
    pub(crate) fn is_well_formed(&self) -> bool {
        self.0.len() <= MAX_PLANET_ID_LENGTH
            && self
                .0
                .split_once(':')
                .is_some_and(|(provider, external)| is_slug(provider) && !external.is_empty())
    }
}

/// Lowercase letters, digits, `-` and `_`, 1 to 64 characters.
pub(crate) fn is_slug(value: &str) -> bool {
    (1..=MAX_ID_LENGTH).contains(&value.len())
        && value
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    None,
    Soon,
    Now,
}

/// Opaque icon reference. It never holds a file path or a URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", content = "id", rename_all = "lowercase")]
pub enum IconRef {
    /// Key in the app icon cache (M7).
    App(String),
    /// Name in the UI icon set.
    Glyph(String),
    /// Key in the image cache (M7).
    Image(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum Badge {
    Count(u32),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlanetSpec {
    pub id: PlanetId,
    pub provider_id: ProviderId,
    /// Orbit id; a category is an orbit.
    pub orbit: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: IconRef,
    /// 0..=1. Drives size and proximity.
    #[specta(type = specta_typescript::Number)]
    pub weight: f64,
    pub urgency: Urgency,
    pub badge: Option<Badge>,
    pub primary_action: ActionId,
    /// Optional start time (Unix epoch ms) for clock-positioned orbits.
    #[serde(default)]
    #[specta(type = Option<specta_typescript::Number>)]
    pub starts_at: Option<f64>,
    /// Optional end time (Unix epoch ms) for clock-positioned orbits.
    #[serde(default)]
    #[specta(type = Option<specta_typescript::Number>)]
    pub ends_at: Option<f64>,
}

/// One thing a planet can do. It stays in Rust: `requires` is checked before `perform` runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionSpec {
    pub id: ActionId,
    pub title: String,
    pub requires: Vec<AccessRequest>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionOutcome {
    /// Short text for the user, if there is something to say.
    pub message: Option<String>,
    /// The action changed what the provider lists, so its planets are refreshed.
    pub refresh: bool,
}

fn is_text(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= MAX_TEXT_LENGTH
}

/// Opaque icon keys only: no separators, so neither a path nor a URL fits.
fn is_icon_key(icon: &IconRef) -> bool {
    let (IconRef::App(key) | IconRef::Glyph(key) | IconRef::Image(key)) = icon;
    (1..=MAX_TEXT_LENGTH).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

impl ActionOutcome {
    /// Bounds the only free text that an action can send to the frontend.
    pub(super) fn with_bounded_message(self) -> Self {
        let clean = |message: String| {
            message
                .chars()
                .filter(|character| !character.is_control())
                .take(MAX_TEXT_LENGTH)
                .collect()
        };
        Self {
            message: self.message.map(clean),
            ..self
        }
    }
}

fn is_valid_timestamp(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

fn validate_planet(provider_id: &ProviderId, planet: &PlanetSpec) -> Result<(), &'static str> {
    let external_id = planet
        .id
        .as_str()
        .strip_prefix(provider_id.as_str())
        .and_then(|rest| rest.strip_prefix(':'));
    if planet.provider_id != *provider_id || external_id.is_none_or(str::is_empty) {
        return Err("a planet id does not belong to the provider");
    }
    if planet.id.as_str().len() > MAX_PLANET_ID_LENGTH {
        return Err("a planet id is too long");
    }
    if !is_slug(&planet.orbit) || !is_slug(planet.primary_action.as_str()) {
        return Err("an orbit or action id is not a slug");
    }
    if !is_text(&planet.title)
        || planet
            .subtitle
            .as_deref()
            .is_some_and(|text| !is_text(text))
    {
        return Err("a title or subtitle is empty or too long");
    }
    if !is_icon_key(&planet.icon) {
        return Err("an icon key is not valid");
    }
    if matches!(&planet.badge, Some(Badge::Text(text)) if !is_text(text)) {
        return Err("a badge text is empty or too long");
    }
    if !(0.0..=1.0).contains(&planet.weight) {
        return Err("a weight is outside 0..=1");
    }
    if planet.starts_at.is_some_and(|v| !is_valid_timestamp(v))
        || planet.ends_at.is_some_and(|v| !is_valid_timestamp(v))
    {
        return Err("a timestamp is not finite or is negative");
    }
    if let (Some(start), Some(end)) = (planet.starts_at, planet.ends_at) {
        if end < start {
            return Err("endsAt is before startsAt");
        }
    }
    Ok(())
}

/// Checks everything a provider returned. One bad planet rejects the list, so the previous good
/// list stays on screen.
pub(super) fn validate_planets(
    provider_id: &ProviderId,
    planets: &[PlanetSpec],
) -> Result<(), &'static str> {
    if planets.len() > MAX_PLANETS {
        return Err("too many planets");
    }
    planets
        .iter()
        .try_for_each(|planet| validate_planet(provider_id, planet))?;
    let unique: BTreeSet<_> = planets.iter().map(|planet| &planet.id).collect();
    if unique.len() != planets.len() {
        return Err("duplicate planet ids");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::fake::planet;
    use super::*;

    fn check(change: impl FnOnce(&mut PlanetSpec)) -> Result<(), &'static str> {
        let mut spec = planet("apps", "code");
        change(&mut spec);
        validate_planets(&ProviderId::from("apps"), &[spec])
    }

    #[test]
    fn accepts_a_valid_planet() {
        assert_eq!(check(|_| {}), Ok(()));
    }

    #[test]
    fn rejects_bad_planets() {
        assert!(check(|p| p.id = PlanetId::from("other:code")).is_err());
        assert!(check(|p| p.id = PlanetId::from("apps:")).is_err());
        assert!(check(|p| p.id = PlanetId::from("apps2:code")).is_err());
        assert!(check(|p| p.provider_id = ProviderId::from("other")).is_err());
        assert!(check(|p| p.orbit = "../x".to_owned()).is_err());
        assert!(check(|p| p.title = " ".to_owned()).is_err());
        assert!(check(|p| p.subtitle = Some("x".repeat(257))).is_err());
        for key in ["", "C:/x.png", "https://a.b/c", "a b"] {
            assert!(check(|p| p.icon = IconRef::Image(key.to_owned())).is_err());
        }
        assert!(check(|p| p.badge = Some(Badge::Text("x".repeat(257)))).is_err());
        for weight in [f64::NAN, -0.1, 1.1, f64::INFINITY] {
            assert!(check(|p| p.weight = weight).is_err(), "{weight}");
        }
        assert!(check(|p| p.starts_at = Some(-1.0)).is_err());
        assert!(check(|p| p.starts_at = Some(f64::NAN)).is_err());
        assert!(check(|p| {
            p.starts_at = Some(2_000.0);
            p.ends_at = Some(1_000.0);
        })
        .is_err());
        assert!(check(|p| {
            p.starts_at = Some(1_000.0);
            p.ends_at = Some(2_000.0);
        })
        .is_ok());
        let twice = [planet("apps", "code"), planet("apps", "code")];
        assert!(validate_planets(&ProviderId::from("apps"), &twice).is_err());
    }

    #[test]
    fn action_messages_are_bounded() {
        let outcome = ActionOutcome {
            message: Some(format!("a\u{1b}\n{}", "x".repeat(1_000))),
            refresh: true,
        };
        let message = outcome.with_bounded_message().message.unwrap();
        assert!(message.starts_with("axx") && message.len() == MAX_TEXT_LENGTH);
    }

    #[test]
    fn slugs_are_strict() {
        assert!(is_slug("claude-sessions_2"));
        for value in ["", "A", "a b", "a:b", "é", &"a".repeat(65)] {
            assert!(!is_slug(value), "{value}");
        }
    }
}

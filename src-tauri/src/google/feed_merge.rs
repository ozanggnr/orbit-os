//! Calendar-feed events merged into the Google data that Agenda and the hub already read (UI-7a, ADR-0036).
//!
//! The feeds service hands over ready items; this module only decides what is shown. An event that Google
//! also returned (same iCalendar UID and start) is shown once, from Google.

use std::collections::BTreeSet;

use super::state::GoogleEventItem;
use crate::providers::{PlanetId, PlanetSpec};

/// One feed event ready to show.
#[derive(Debug, Clone)]
pub struct FeedItem {
    pub key: String,
    pub event: GoogleEventItem,
    pub planet: PlanetSpec,
    /// Near enough to now to be a planet of the orbit; the month view reads every item.
    pub orbit: bool,
    /// Allowlisted https meeting link for the planet's Join action.
    pub url: Option<String>,
}

#[derive(Debug, Default)]
pub(super) struct FeedSlot {
    items: Vec<FeedItem>,
}

impl FeedSlot {
    pub(super) fn set(&mut self, items: Vec<FeedItem>) {
        self.items = items;
    }

    fn visible<'a>(
        &'a self,
        google_keys: &'a BTreeSet<String>,
    ) -> impl Iterator<Item = &'a FeedItem> {
        self.items
            .iter()
            .filter(|item| !google_keys.contains(&item.key))
    }

    pub(super) fn events(&self, google_keys: &BTreeSet<String>) -> Vec<GoogleEventItem> {
        self.visible(google_keys).map(|i| i.event.clone()).collect()
    }

    pub(super) fn planets(&self, google_keys: &BTreeSet<String>) -> Vec<PlanetSpec> {
        self.visible(google_keys)
            .filter(|i| i.orbit)
            .map(|i| i.planet.clone())
            .collect()
    }

    pub(super) fn url_for(&self, planet_id: &PlanetId) -> Option<String> {
        self.items
            .iter()
            .find(|i| i.planet.id == *planet_id)
            .and_then(|i| i.url.clone())
    }
}

fn start_order(a: &Option<f64>, b: &Option<f64>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.total_cmp(y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

/// Google events first merged with feed events, in the order Agenda expects (all-day first, then by start).
pub(super) fn merged_events(
    google: &[GoogleEventItem],
    slot: &FeedSlot,
    google_keys: &BTreeSet<String>,
) -> Vec<GoogleEventItem> {
    let mut all: Vec<GoogleEventItem> = google.to_vec();
    all.extend(slot.events(google_keys));
    all.sort_by(|a, b| {
        b.all_day
            .cmp(&a.all_day)
            .then_with(|| start_order(&a.starts_at, &b.starts_at))
            .then_with(|| a.title.cmp(&b.title))
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{ActionId, IconRef, ProviderId, Urgency};

    fn item(key: &str, title: &str, start: f64, url: Option<&str>) -> FeedItem {
        let planet_id = PlanetId::from(format!("calendar:{key}"));
        FeedItem {
            key: key.to_owned(),
            event: GoogleEventItem {
                id: key.to_owned(),
                planet_id: planet_id.as_str().to_owned(),
                calendar_id: "feed-1".to_owned(),
                calendar_name: "Work".to_owned(),
                title: title.to_owned(),
                location: None,
                all_day: false,
                start_date: None,
                end_date: None,
                starts_at: Some(start),
                ends_at: None,
                declined: false,
                joinable: url.is_some(),
                time_zone_unknown: false,
            },
            planet: PlanetSpec {
                id: planet_id,
                provider_id: ProviderId::from("calendar"),
                orbit: "day".to_owned(),
                title: title.to_owned(),
                subtitle: None,
                icon: IconRef::Glyph("calendar".to_owned()),
                weight: 0.8,
                urgency: Urgency::None,
                badge: None,
                primary_action: ActionId::from("noop"),
                starts_at: Some(start),
                ends_at: None,
            },
            orbit: true,
            url: url.map(str::to_owned),
        }
    }

    #[test]
    fn a_feed_copy_of_a_google_event_is_shown_once_and_the_rest_is_merged_in_order() {
        let mut slot = FeedSlot::default();
        slot.set(vec![
            item("u1|1000", "Dup", 1_000.0, None),
            item(
                "u2|500",
                "Early",
                500.0,
                Some("https://meet.google.com/abc-defg-hij"),
            ),
        ]);
        let keys: BTreeSet<String> = ["u1|1000".to_owned()].into();
        let titles: Vec<String> = merged_events(&[], &slot, &keys)
            .into_iter()
            .map(|e| e.title)
            .collect();
        assert_eq!(titles, ["Early"]);
        assert_eq!(slot.planets(&keys).len(), 1);
        let early = PlanetId::from("calendar:u2|500");
        assert!(slot.url_for(&early).is_some());
        assert!(slot.url_for(&PlanetId::from("calendar:u1|1000")).is_none());
        assert_eq!(merged_events(&[], &slot, &BTreeSet::new()).len(), 2);
    }
}

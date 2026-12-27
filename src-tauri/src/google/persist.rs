//! Persistence of the Google cache blob and planet cache (schema-versioned, ADR-0027).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::state::{GoogleCalendarInfo, GoogleEventItem, GoogleTaskItem};
use super::GOOGLE_CACHE_SCHEMA_VERSION;
use crate::providers::{PlanetSpec, ProviderId};
use crate::store::{cache, provider_state, Db};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PersistedGoogleState {
    pub(super) schema_version: u32,
    pub(super) calendars: Vec<GoogleCalendarInfo>,
    pub(super) selected_calendar_ids: Vec<String>,
    pub(super) show_declined: bool,
    pub(super) last_updated_ms: Option<i64>,
    pub(super) calendar_list_etag: Option<String>,
    pub(super) events: Vec<GoogleEventItem>,
    pub(super) tasks: Vec<GoogleTaskItem>,
    /// `uid|start` keys of the events Google returned, so a calendar-feed copy is not shown twice.
    #[serde(default)]
    pub(super) event_keys: Vec<String>,
}

impl Default for PersistedGoogleState {
    fn default() -> Self {
        Self {
            schema_version: GOOGLE_CACHE_SCHEMA_VERSION,
            calendars: Vec::new(),
            selected_calendar_ids: Vec::new(),
            show_declined: false,
            last_updated_ms: None,
            calendar_list_etag: None,
            events: Vec::new(),
            tasks: Vec::new(),
            event_keys: Vec::new(),
        }
    }
}

pub(super) fn load_persisted(db: &Db) -> PersistedGoogleState {
    let id = ProviderId::from("calendar");
    let record = db
        .transaction(|c| provider_state::get(c, &id))
        .ok()
        .flatten();
    let Some(val) = record.and_then(|r| r.config.get("googleCache").cloned()) else {
        return PersistedGoogleState::default();
    };
    match serde_json::from_value::<PersistedGoogleState>(val) {
        Ok(state) if state.schema_version == GOOGLE_CACHE_SCHEMA_VERSION => state,
        _ => PersistedGoogleState::default(),
    }
}

pub(super) fn save_persisted(db: &Db, state: &PersistedGoogleState) {
    let id = ProviderId::from("calendar");
    let Ok(val) = serde_json::to_value(state) else {
        return;
    };
    let _ = db.transaction(|c| {
        let mut record = provider_state::ensure(c, &id)?;
        record.config.insert("googleCache".to_owned(), val);
        provider_state::set_config(c, &id, &record.config)
    });
}

pub(super) fn load_cached_planets(db: &Db, provider: &str) -> Vec<PlanetSpec> {
    let id = ProviderId::from(provider);
    db.transaction(|c| cache::load(c, &id)).unwrap_or_default()
}

pub(super) fn save_cached_planets(db: &Db, provider: &str, planets: &[PlanetSpec], now: i64) {
    let id = ProviderId::from(provider);
    let _ = db.transaction(|c| {
        provider_state::ensure(c, &id)?;
        cache::replace(c, &id, planets, now)?;
        provider_state::set_last_sync(c, &id, now)
    });
}

pub(super) fn purge_db_cache(db: &Db) {
    let _ = db.transaction(|c| {
        for slug in ["calendar", "tasks"] {
            let id = ProviderId::from(slug);
            provider_state::ensure(c, &id)?;
            cache::replace(c, &id, &[], 0)?;
            provider_state::set_config(c, &id, &Map::<String, Value>::new())?;
            provider_state::set_cursor(c, &id, None)?;
            c.execute(
                "UPDATE provider_state SET last_sync = NULL WHERE provider_id = ?1",
                [id.as_str()],
            )?;
        }
        Ok(())
    });
}

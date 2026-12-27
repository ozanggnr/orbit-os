//! The calendar feeds service (UI-7a, ADR-0036): add, rename, enable, remove, and keep the feeds fresh.
//!
//! A feed URL is a secret. It is written to the credential store only (`OrbitOS:ics:<feed id>`); the
//! database holds the name, the state and the expanded events. Nothing here runs on a timer: the shell's
//! existing poll tick asks `is_refresh_due`, and a wake or unlock asks `refresh_after_wake`. With no feed
//! added, both are a single atomic read. Logs carry counts only, never a name, a URL or an event title.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use time::UtcOffset;
use tokio::sync::Mutex as AsyncMutex;

use super::expand::{expand_calendar, FeedEvent};
use super::ics::{parse_calendar, IcsError};
use super::net::{Conditional, FetchError, FetchOutcome, Fetcher};
use super::types::{FeedErrorKind, FeedInfo};
use super::url::{parse_feed_url, FeedUrlError};
use super::zones::{platform_zones, ZoneSource};
use crate::google::feed_merge::FeedItem;
use crate::google::mapping::map_events;
use crate::google::state::AttemptLimiter;
use crate::google::GoogleService;
use crate::secrets::{ics_feed_key, SecretError, SecretStore, SecretValue};
use crate::store::connections::{self as rows, FeedRow, MAX_FEEDS};
use crate::store::{Db, StoreError};

/// Time between refreshes of a healthy feed.
pub const REFRESH_INTERVAL_MS: i64 = 15 * 60 * 1_000;
const BACKOFF_BASE_MS: i64 = 5 * 60 * 1_000;
const BACKOFF_CAP_MS: i64 = 2 * 60 * 60 * 1_000;
/// Agenda shows one day back and two weeks ahead, like the Google events beside it.
const SHOW_BACK_MS: i64 = crate::google::mapping::WINDOW_BACK_DAYS * 86_400_000;
const SHOW_AHEAD_MS: i64 = crate::google::mapping::WINDOW_AHEAD_DAYS * 86_400_000;
const FEED_ID_BYTES: usize = 8;

#[derive(Debug, Default, Clone, Copy)]
struct Schedule {
    next_at_ms: i64,
    failures: u32,
    refreshing: bool,
}

#[derive(Default)]
struct Inner {
    schedule: BTreeMap<String, Schedule>,
    events: BTreeMap<String, Vec<FeedEvent>>,
    /// Site names for the masked address, read once from the credential store.
    hosts: BTreeMap<String, String>,
    add_limiter: AttemptLimiter,
}

pub struct FeedsService {
    db: Db,
    secrets: Arc<dyn SecretStore>,
    fetcher: Arc<Fetcher>,
    google: Arc<GoogleService>,
    zones: Arc<dyn ZoneSource>,
    inner: Mutex<Inner>,
    flight: AsyncMutex<()>,
    /// Number of enabled feeds. Zero means no work at all on the poll tick.
    enabled: AtomicUsize,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// The all-day dates of an event are exact `YYYY-MM-DD` strings, so the offset the mapping gets only orders
/// planets; it is UTC. Zones for the times themselves come from `zones` (see `super::zones`).
const MAP_OFFSET: UtcOffset = UtcOffset::UTC;

fn store_error(_: StoreError) -> FeedErrorKind {
    FeedErrorKind::Storage
}

fn secret_error(_: SecretError) -> FeedErrorKind {
    FeedErrorKind::NoSecureStorage
}

fn url_error(error: FeedUrlError) -> FeedErrorKind {
    match error {
        FeedUrlError::Invalid => FeedErrorKind::InvalidUrl,
        FeedUrlError::NotHttps => FeedErrorKind::NotHttps,
        FeedUrlError::Userinfo => FeedErrorKind::CredentialsInUrl,
        FeedUrlError::Port => FeedErrorKind::UnsupportedPort,
        FeedUrlError::Forbidden => FeedErrorKind::NotPublic,
    }
}

fn fetch_error(error: FetchError) -> FeedErrorKind {
    match error {
        FetchError::InvalidUrl(e) => url_error(e),
        FetchError::Forbidden => FeedErrorKind::NotPublic,
        FetchError::Network => FeedErrorKind::Network,
        FetchError::Timeout => FeedErrorKind::Timeout,
        FetchError::TooLarge => FeedErrorKind::TooLarge,
        FetchError::TooManyRedirects => FeedErrorKind::TooManyRedirects,
        FetchError::NotFound => FeedErrorKind::NotFound,
        FetchError::Denied => FeedErrorKind::Denied,
        FetchError::BadStatus => FeedErrorKind::BadResponse,
    }
}

fn new_feed_id() -> Result<String, FeedErrorKind> {
    let mut bytes = [0u8; FEED_ID_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| FeedErrorKind::Storage)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn backoff_ms(failures: u32) -> i64 {
    let shift = failures.saturating_sub(1).min(8);
    (BACKOFF_BASE_MS << shift).min(BACKOFF_CAP_MS)
}

/// `host/••••`: enough to recognise the site, nothing of the secret path or query.
fn mask(host: &str) -> String {
    format!("{host}/••••")
}

impl FeedsService {
    pub fn new(
        db: Db,
        secrets: Arc<dyn SecretStore>,
        fetcher: Arc<Fetcher>,
        google: Arc<GoogleService>,
    ) -> Arc<Self> {
        Self::with_zones(db, secrets, fetcher, google, platform_zones())
    }

    /// Like `new`, with the source of time-zone rules named (tests use a fake one).
    pub fn with_zones(
        db: Db,
        secrets: Arc<dyn SecretStore>,
        fetcher: Arc<Fetcher>,
        google: Arc<GoogleService>,
        zones: Arc<dyn ZoneSource>,
    ) -> Arc<Self> {
        let service = Arc::new(Self {
            db,
            secrets,
            fetcher,
            google,
            zones,
            inner: Mutex::new(Inner::default()),
            flight: AsyncMutex::new(()),
            enabled: AtomicUsize::new(0),
        });
        service.load_from_disk();
        service
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn feed_rows(&self) -> Vec<FeedRow> {
        self.db.transaction(rows::list_feeds).unwrap_or_default()
    }

    /// Cold start: reads the cached events, so Agenda has them before any network call, and sets each feed's
    /// first refresh time (now if it is older than the interval).
    fn load_from_disk(&self) {
        let now = now_ms();
        let feed_rows = self.feed_rows();
        let mut inner = self.lock();
        for row in &feed_rows {
            let cached = self
                .db
                .transaction(|c| rows::load_cache(c, &row.id))
                .ok()
                .flatten()
                .and_then(|json| serde_json::from_str::<Vec<FeedEvent>>(&json).ok())
                .unwrap_or_default();
            inner.events.insert(row.id.clone(), cached);
            let last_ok = row.last_ok_at.map_or(0, |s| s * 1_000);
            let failures = u32::from(row.last_error.is_some());
            let next = if row.last_ok_at.is_none() {
                0
            } else {
                last_ok + REFRESH_INTERVAL_MS
            };
            inner.schedule.insert(
                row.id.clone(),
                Schedule {
                    next_at_ms: next.max(if failures > 0 { now } else { 0 }),
                    failures,
                    refreshing: false,
                },
            );
        }
        drop(inner);
        self.enabled.store(
            feed_rows.iter().filter(|r| r.enabled).count(),
            Ordering::Relaxed,
        );
        self.publish();
    }

    /// Rebuilds the items Agenda shows from the cached events and hands them to the Google service.
    fn publish(&self) {
        let now = now_ms();
        let rows = self.feed_rows();
        let offset = MAP_OFFSET;
        let mut items: Vec<FeedItem> = Vec::new();
        {
            let inner = self.lock();
            for row in rows.iter().filter(|r| r.enabled) {
                let Some(events) = inner.events.get(&row.id) else {
                    continue;
                };
                let calendar_id = format!("feed-{}", row.id);
                for event in events {
                    let end = event.ends_at.unwrap_or(event.starts_at);
                    if end < now - SHOW_BACK_MS || event.starts_at > now + SHOW_AHEAD_MS {
                        continue;
                    }
                    let mut mapped = map_events(
                        &calendar_id,
                        &row.name,
                        vec![event.to_raw()],
                        true,
                        now,
                        offset,
                        1,
                    );
                    let (Some(item), Some(planet)) = (mapped.events.pop(), mapped.planets.pop())
                    else {
                        continue;
                    };
                    let url = mapped.action_urls.remove(&planet.id);
                    items.push(FeedItem {
                        key: event.dedupe_key(),
                        event: item,
                        planet,
                        orbit: crate::google::mapping::near_now(Some(event.starts_at), now),
                        url,
                    });
                }
            }
        }
        self.google.set_feed_items(items);
    }

    pub fn list(&self) -> Vec<FeedInfo> {
        let rows = self.feed_rows();
        let mut inner = self.lock();
        rows.into_iter()
            .map(|row| {
                let host = inner
                    .hosts
                    .entry(row.id.clone())
                    .or_insert_with(|| self.host_of(&row.id))
                    .clone();
                let refreshing = inner.schedule.get(&row.id).is_some_and(|s| s.refreshing);
                FeedInfo {
                    masked_url: mask(&host),
                    last_updated_ms: row.last_ok_at.map(|s| (s * 1_000) as f64),
                    last_error: row.last_error.as_deref().and_then(FeedErrorKind::from_code),
                    id: row.id,
                    name: row.name,
                    enabled: row.enabled,
                    event_count: row.event_count,
                    refreshing,
                }
            })
            .collect()
    }

    fn host_of(&self, id: &str) -> String {
        self.secrets
            .get(&ics_feed_key(id))
            .ok()
            .flatten()
            .and_then(|v| parse_feed_url(v.expose()).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "•••".to_owned())
    }

    /// Adds a feed: checks the address, stores it in the credential store, saves the row, then reads it once.
    /// A feed that cannot be read yet stays in the list with its error so the user can retry or remove it.
    pub async fn add(&self, name: &str, raw_url: &str) -> Result<FeedInfo, FeedErrorKind> {
        let name = rows::clean_feed_name(name).ok_or(FeedErrorKind::InvalidName)?;
        let url = parse_feed_url(raw_url).map_err(url_error)?;
        if self.feed_rows().len() >= MAX_FEEDS {
            return Err(FeedErrorKind::LimitReached);
        }
        // Only attempts that would touch the credential store and the network count against the limit.
        if !self.lock().add_limiter.allow(now_ms()) {
            return Err(FeedErrorKind::RateLimited);
        }
        let id = new_feed_id()?;
        let key = ics_feed_key(&id);
        self.secrets
            .set(&key, SecretValue::new(url.to_string()))
            .map_err(secret_error)?;
        let saved = self
            .db
            .transaction(|c| rows::insert_feed(c, &id, &name, now_ms() / 1_000));
        if saved.is_err() {
            let _ = self.secrets.delete(&key);
            return Err(FeedErrorKind::Storage);
        }
        {
            let mut inner = self.lock();
            inner.schedule.insert(id.clone(), Schedule::default());
            inner
                .hosts
                .insert(id.clone(), url.host_str().unwrap_or("•••").to_owned());
        }
        self.enabled.fetch_add(1, Ordering::Relaxed);
        self.refresh_one(&id).await;
        self.list()
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(FeedErrorKind::Storage)
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), FeedErrorKind> {
        let name = rows::clean_feed_name(name).ok_or(FeedErrorKind::InvalidName)?;
        let changed = self
            .db
            .transaction(|c| rows::rename_feed(c, id, &name))
            .map_err(store_error)?;
        if !changed {
            return Err(FeedErrorKind::Storage);
        }
        self.publish();
        Ok(())
    }

    pub async fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), FeedErrorKind> {
        let changed = self
            .db
            .transaction(|c| rows::set_feed_enabled(c, id, enabled))
            .map_err(store_error)?;
        if !changed {
            return Err(FeedErrorKind::Storage);
        }
        self.enabled.store(
            self.feed_rows().iter().filter(|r| r.enabled).count(),
            Ordering::Relaxed,
        );
        if enabled {
            self.refresh_one(id).await;
        } else {
            self.publish();
        }
        Ok(())
    }

    /// Deletes the stored address first. If that fails the feed stays, so no secret is left behind unseen.
    pub fn remove(&self, id: &str) -> Result<(), FeedErrorKind> {
        self.secrets
            .delete(&ics_feed_key(id))
            .map_err(secret_error)?;
        self.db
            .transaction(|c| rows::delete_feed(c, id))
            .map_err(store_error)?;
        {
            let mut inner = self.lock();
            inner.schedule.remove(id);
            inner.events.remove(id);
            inner.hosts.remove(id);
        }
        self.enabled.store(
            self.feed_rows().iter().filter(|r| r.enabled).count(),
            Ordering::Relaxed,
        );
        self.publish();
        Ok(())
    }

    /// Removes every feed. Returns how many stored addresses could not be deleted.
    pub fn remove_all(&self) -> usize {
        let ids: Vec<String> = self.feed_rows().into_iter().map(|r| r.id).collect();
        let failed = ids
            .iter()
            .filter(|id| self.secrets.delete(&ics_feed_key(id)).is_err())
            .count();
        if failed == 0 {
            let _ = self.db.transaction(rows::delete_all_feeds);
            *self.lock() = Inner::default();
            self.enabled.store(0, Ordering::Relaxed);
            self.publish();
        }
        failed
    }

    /// Deletes every Orbit OS entry of the credential store (the Google sign-in and client secret, the feed
    /// addresses). Returns how many deletions failed.
    pub fn sweep_credentials(&self) -> usize {
        crate::secrets::remove_all(
            self.secrets.as_ref(),
            &[
                crate::google::token::refresh_token_key(),
                crate::secrets::google_client_secret_key(),
            ],
        )
    }

    /// Cheap check for the poll tick: false at once when no feed is enabled.
    pub fn is_refresh_due(&self) -> bool {
        self.is_refresh_due_at(now_ms())
    }

    pub fn is_refresh_due_at(&self, now: i64) -> bool {
        self.enabled.load(Ordering::Relaxed) > 0
            && self
                .lock()
                .schedule
                .values()
                .any(|s| !s.refreshing && s.next_at_ms <= now)
    }

    /// Refreshes the feeds whose time has come.
    pub async fn refresh_due(&self) {
        let now = now_ms();
        let due: Vec<String> = {
            let inner = self.lock();
            inner
                .schedule
                .iter()
                .filter(|(_, s)| !s.refreshing && s.next_at_ms <= now)
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in due {
            self.refresh_one(&id).await;
        }
    }

    /// After a wake or unlock the network may have changed: refresh feeds older than the interval, and
    /// forget the back-off of failed ones.
    pub async fn refresh_after_wake(&self) {
        if self.enabled.load(Ordering::Relaxed) == 0 {
            return;
        }
        let now = now_ms();
        {
            let mut inner = self.lock();
            for s in inner.schedule.values_mut() {
                if s.failures > 0 {
                    s.failures = 0;
                    s.next_at_ms = now;
                }
            }
        }
        self.refresh_due().await;
    }

    /// The "Retry" button: refreshes one feed now, whatever its back-off.
    pub async fn retry(&self, id: &str) -> Result<FeedInfo, FeedErrorKind> {
        // A feed that failed waits out its back-off; pressing Retry does not skip it.
        if self.backoff_active(id, now_ms()) {
            return Err(FeedErrorKind::RateLimited);
        }
        self.refresh_one(id).await;
        self.list()
            .into_iter()
            .find(|f| f.id == id)
            .ok_or(FeedErrorKind::Storage)
    }

    async fn refresh_one(&self, id: &str) {
        let _flight = self.flight.lock().await;
        let Some(row) = self
            .db
            .transaction(|c| rows::get_feed(c, id))
            .ok()
            .flatten()
        else {
            return;
        };
        if !row.enabled {
            return;
        }
        self.set_refreshing(id, true);
        let outcome = self.fetch_events(&row).await;
        let now = now_ms();
        let failed = outcome.is_err();
        match outcome {
            Ok(Fetched::Events {
                events,
                etag,
                last_modified,
            }) => {
                let json = serde_json::to_string(&events).unwrap_or_default();
                let count = u32::try_from(events.len()).unwrap_or(u32::MAX);
                let _ = self.db.transaction(|c| {
                    rows::save_cache(c, id, &json)?;
                    rows::record_feed_ok(
                        c,
                        id,
                        now / 1_000,
                        etag.as_deref(),
                        last_modified.as_deref(),
                        count,
                    )
                });
                self.lock().events.insert(id.to_owned(), events);
            }
            Ok(Fetched::Unchanged) => {
                let _ = self.db.transaction(|c| {
                    rows::record_feed_ok(
                        c,
                        id,
                        now / 1_000,
                        row.etag.as_deref(),
                        row.last_modified.as_deref(),
                        row.event_count,
                    )
                });
            }
            Err(kind) => {
                let _ = self
                    .db
                    .transaction(|c| rows::record_feed_error(c, id, kind.code()));
            }
        }
        {
            let mut inner = self.lock();
            if let Some(s) = inner.schedule.get_mut(id) {
                s.refreshing = false;
                s.failures = if failed {
                    s.failures.saturating_add(1)
                } else {
                    0
                };
                s.next_at_ms = now
                    + if failed {
                        backoff_ms(s.failures)
                    } else {
                        REFRESH_INTERVAL_MS
                    };
            }
        }
        tracing::info!(failed, "calendar feed refreshed");
        self.publish();
    }

    /// True while a failed feed's back-off has not run out.
    fn backoff_active(&self, id: &str, now: i64) -> bool {
        self.lock()
            .schedule
            .get(id)
            .is_some_and(|s| s.failures > 0 && s.next_at_ms > now)
    }

    fn set_refreshing(&self, id: &str, value: bool) {
        if let Some(s) = self.lock().schedule.get_mut(id) {
            s.refreshing = value;
        }
    }

    async fn fetch_events(&self, row: &FeedRow) -> Result<Fetched, FeedErrorKind> {
        let secret = self
            .secrets
            .get(&ics_feed_key(&row.id))
            .map_err(secret_error)?
            .ok_or(FeedErrorKind::CredentialMissing)?;
        let url = parse_feed_url(secret.expose()).map_err(url_error)?;
        let conditional = Conditional {
            etag: row.etag.clone(),
            last_modified: row.last_modified.clone(),
        };
        match self
            .fetcher
            .fetch(&url, &conditional)
            .await
            .map_err(fetch_error)?
        {
            FetchOutcome::NotModified => Ok(Fetched::Unchanged),
            FetchOutcome::Fresh {
                body,
                etag,
                last_modified,
            } => {
                let now = now_ms();
                let zones = Arc::clone(&self.zones);
                let events = tokio::task::spawn_blocking(move || {
                    let calendar = parse_calendar(&body)?;
                    Ok::<_, IcsError>(expand_calendar(&calendar, now, zones.as_ref()))
                })
                .await
                .map_err(|_| FeedErrorKind::BadResponse)?
                .map_err(|_| FeedErrorKind::NotCalendar)?;
                Ok(Fetched::Events {
                    events,
                    etag,
                    last_modified,
                })
            }
        }
    }
}

enum Fetched {
    Events {
        events: Vec<FeedEvent>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
    Unchanged,
}

#[cfg(test)]
mod tests;

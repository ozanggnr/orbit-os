//! Google OAuth, Calendar, and Tasks coordinator (M9, ADR-0027).
//!
//! Owns the account state machine, keychain-backed `TokenManager`, active one-shot loopback flow,
//! single-flight refresh + backoff state, schema-versioned cache persistence, and allowlisted
//! action URL map (never sent to the frontend).

pub mod callback;
pub mod client;
pub mod config;
pub mod console;
pub mod feed_merge;
pub mod mapping;
mod persist;
pub mod pkce;
pub mod state;
pub mod tasks_write;
pub mod token;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::{watch, Mutex as AsyncMutex};

use crate::platform::Host;
use crate::providers::ctx::{
    Capability, Ctx, HostRule, Permissions, MEETING_LINK_HOSTS, OAUTH_BROWSER_HOSTS,
    TASKS_LINK_HOSTS,
};
use crate::providers::{PlanetId, PlanetSpec};
use crate::secrets::SecretStore;
use crate::store::Db;

use self::callback::{CallbackOutcome, LoopbackServer, CALLBACK_TIMEOUT};
use self::client::{fetch_calendars, fetch_events, fetch_tasks, ApiError};
use self::config::{ClientSource, ConfigError};
use self::feed_merge::{merged_events, FeedItem, FeedSlot};
use self::persist::{
    load_cached_planets, load_persisted, purge_db_cache, save_cached_planets, save_persisted,
    PersistedGoogleState,
};
use self::pkce::{build_auth_url, generate_pkce, generate_state, grants_tasks_write, known_scopes};
use self::state::{
    compute_backoff_ms, AccountMachine, AttemptLimiter, GoogleAccountState, GoogleClientInfo,
    GoogleDataSnapshot, GoogleErrorKind, GoogleStatusSnapshot, StateEvent, REFRESH_INTERVAL_MS,
    STALE_AFTER_MS,
};
use self::tasks_write::WriteLimiter;
use self::token::{GoogleClientConfig, TokenManager};

/// `connection_settings` keys: the scopes Google granted, and the user's "Allow editing tasks".
pub(crate) const SETTING_SCOPES: &str = "google_scopes";
pub(crate) const SETTING_TASK_EDITING: &str = "google_task_editing";

fn read_setting(db: &Db, key: &str) -> Option<String> {
    db.transaction(|c| crate::store::connections::get_setting(c, key))
        .ok()
        .flatten()
}

/// Stores a setting, or removes it for `None`. A failed write only means the choice is not remembered.
pub(crate) fn save_setting(db: &Db, key: &str, value: Option<String>) {
    let _ = db.transaction(|c| match value.as_deref() {
        Some(text) => crate::store::connections::set_setting(c, key, text),
        None => crate::store::connections::delete_setting(c, key),
    });
}

/// Manifest-declared exact hosts for Google OAuth, Calendar, and Tasks.
pub const GOOGLE_ALLOWED_HOSTS: [&str; 3] = [
    "accounts.google.com",
    "oauth2.googleapis.com",
    "www.googleapis.com",
];
/// Schema version for the structured Google data blob stored in `provider_state`.
pub const GOOGLE_CACHE_SCHEMA_VERSION: u32 = 1;
const MAX_SELECTED_CALENDARS: usize = 25;

pub fn google_permissions() -> Permissions {
    Permissions {
        capabilities: vec![Capability::OpenHttpsUrl],
        hosts: GOOGLE_ALLOWED_HOSTS.map(str::to_owned).to_vec(),
        ..Permissions::default()
    }
}

/// Outbound notifications emitted when Google status or data changes.
pub trait GoogleEventSink: Send + Sync {
    fn status_changed(&self, status: GoogleStatusSnapshot);
    fn data_changed(&self, data: GoogleDataSnapshot);
    fn planets_changed(&self);
}

#[derive(Default)]
pub struct NoopGoogleEvents;

impl GoogleEventSink for NoopGoogleEvents {
    fn status_changed(&self, _: GoogleStatusSnapshot) {}
    fn data_changed(&self, _: GoogleDataSnapshot) {}
    fn planets_changed(&self) {}
}

struct InnerState {
    machine: AccountMachine,
    persisted: PersistedGoogleState,
    stale: bool,
    calendar_planets: Vec<PlanetSpec>,
    task_planets: Vec<PlanetSpec>,
    action_urls: BTreeMap<PlanetId, String>,
    backoff_attempts: u32,
    next_allowed_refresh_ms: i64,
    active_cancel: Option<watch::Sender<bool>>,
    source: ClientSource,
    connect_limiter: AttemptLimiter,
    feed: FeedSlot,
    /// Google granted the Tasks write scope (from the token answer).
    tasks_write_granted: bool,
    /// The user turned on "Allow editing tasks".
    task_editing: bool,
    write_limiter: WriteLimiter,
    /// No Tasks call before this time, after a 429 or a 5xx.
    task_pause_until_ms: i64,
}

pub struct GoogleService {
    db: Db,
    secrets: Arc<dyn SecretStore>,
    tokens: TokenManager,
    ctx: Ctx,
    events: Arc<dyn GoogleEventSink>,
    inner: Mutex<InnerState>,
    /// Single-flight mutex so scheduled and manual refreshes never overlap.
    refresh_flight: AsyncMutex<()>,
    /// One refresh is already waiting to follow a burst of task writes.
    #[cfg_attr(test, allow(dead_code))]
    refresh_after_write: std::sync::atomic::AtomicBool,
}

impl GoogleService {
    pub fn new(
        db: Db,
        config: Option<GoogleClientConfig>,
        secrets: Arc<dyn SecretStore>,
        host: Arc<Host>,
        events: Arc<dyn GoogleEventSink>,
    ) -> Self {
        let ctx = Ctx::new(google_permissions(), host)
            .expect("static google permissions are always valid");
        let source = if config.is_some() {
            ClientSource::Developer
        } else {
            ClientSource::None
        };
        Self::with_ctx(db, config, source, secrets, ctx, events)
    }

    /// The real constructor: the client comes from the user's saved settings and the credential store
    /// (and, in debug builds only, from `.env.local`). Release builds carry no client.
    pub fn new_resolved(
        db: Db,
        secrets: Arc<dyn SecretStore>,
        host: Arc<Host>,
        events: Arc<dyn GoogleEventSink>,
    ) -> Self {
        let (config, source) = config::resolve(&db, secrets.as_ref());
        let ctx = Ctx::new(google_permissions(), host)
            .expect("static google permissions are always valid");
        Self::with_ctx(db, config, source, secrets, ctx, events)
    }

    pub fn with_ctx(
        db: Db,
        config: Option<GoogleClientConfig>,
        source: ClientSource,
        secrets: Arc<dyn SecretStore>,
        ctx: Ctx,
        events: Arc<dyn GoogleEventSink>,
    ) -> Self {
        // Skip the OS secret store when Google is not configured: on Linux a headless or locked
        // Secret Service can block startup for tens of seconds (or prompt to unlock the keyring).
        let has_token = config.is_some()
            && secrets
                .get(&token::refresh_token_key())
                .map(|opt| opt.is_some())
                .unwrap_or(false);
        let matches = config::token_matches_client(&db, has_token, config.as_ref(), source);
        let tokens = TokenManager::new(config, Arc::clone(&secrets));
        let machine = machine_for(tokens.is_configured(), has_token, matches);
        let persisted = load_persisted(&db);
        let calendar_planets = load_cached_planets(&db, "calendar");
        let task_planets = load_cached_planets(&db, "tasks");
        let stale = is_cache_stale(persisted.last_updated_ms, now_ms());
        let tasks_write_granted =
            has_token && read_setting(&db, SETTING_SCOPES).is_some_and(|s| grants_tasks_write(&s));
        let task_editing =
            tasks_write_granted && read_setting(&db, SETTING_TASK_EDITING).as_deref() == Some("1");

        Self {
            db,
            secrets,
            tokens,
            ctx,
            events,
            inner: Mutex::new(InnerState {
                machine,
                persisted,
                stale,
                calendar_planets,
                task_planets,
                action_urls: BTreeMap::new(),
                backoff_attempts: 0,
                next_allowed_refresh_ms: 0,
                active_cancel: None,
                source,
                connect_limiter: AttemptLimiter::default(),
                feed: FeedSlot::default(),
                tasks_write_granted,
                task_editing,
                write_limiter: WriteLimiter::default(),
                task_pause_until_ms: 0,
            }),
            refresh_flight: AsyncMutex::new(()),
            refresh_after_write: std::sync::atomic::AtomicBool::new(false),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, InnerState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> GoogleStatusSnapshot {
        let guard = self.lock();
        let stale = guard.stale || is_cache_stale(guard.persisted.last_updated_ms, now_ms());
        snapshot_status(&guard, stale)
    }

    pub fn data(&self) -> GoogleDataSnapshot {
        let guard = self.lock();
        let stale = guard.stale || is_cache_stale(guard.persisted.last_updated_ms, now_ms());
        snapshot_data(&guard, stale)
    }

    pub fn calendar_planets(&self) -> Vec<PlanetSpec> {
        let guard = self.lock();
        let mut planets = guard.calendar_planets.clone();
        planets.extend(guard.feed.planets(&google_keys(&guard)));
        planets
    }

    /// Replaces the calendar-feed events that are shown next to the Google ones.
    pub fn set_feed_items(&self, items: Vec<FeedItem>) {
        let data = {
            let mut guard = self.lock();
            guard.feed.set(items);
            let stale = guard.stale || is_cache_stale(guard.persisted.last_updated_ms, now_ms());
            snapshot_data(&guard, stale)
        };
        self.events.data_changed(data);
        self.events.planets_changed();
    }

    pub fn task_planets(&self) -> Vec<PlanetSpec> {
        self.lock().task_planets.clone()
    }

    pub fn has_action_url(&self, planet_id: &PlanetId) -> bool {
        let guard = self.lock();
        guard.action_urls.contains_key(planet_id) || guard.feed.url_for(planet_id).is_some()
    }

    /// Opens the stored allowlisted meeting or task URL for `planet_id`. Frontend supplies id only.
    pub fn open_planet_url(
        &self,
        ctx: &Ctx,
        planet_id: &PlanetId,
        is_task: bool,
    ) -> Result<(), crate::providers::ProviderError> {
        let url = {
            let guard = self.lock();
            guard
                .action_urls
                .get(planet_id)
                .cloned()
                .or_else(|| guard.feed.url_for(planet_id))
        }
        .ok_or_else(|| crate::providers::ProviderError::Unavailable("no link".to_owned()))?;
        let hosts: &[HostRule] = if is_task {
            &TASKS_LINK_HOSTS
        } else {
            &MEETING_LINK_HOSTS
        };
        ctx.open_https_url(&url, hosts)
    }

    /// Opens one page of the setup guide in the browser. The frontend only names the page.
    pub fn open_console_page(
        &self,
        page: console::ConsolePage,
    ) -> Result<(), crate::providers::ProviderError> {
        self.ctx
            .open_https_url(page.url(), &crate::providers::ctx::CONSOLE_HOSTS)
    }

    /// Starts the desktop PKCE OAuth flow: cancels any prior in-flight flow, binds a one-shot
    /// `127.0.0.1:0` loopback listener, opens `accounts.google.com` in the default browser, and
    /// spawns the callback/token-exchange task.
    pub async fn connect_start(self: &Arc<Self>) -> Result<GoogleStatusSnapshot, GoogleErrorKind> {
        self.connect_start_with_timeout(CALLBACK_TIMEOUT).await
    }

    pub(crate) async fn connect_start_with_timeout(
        self: &Arc<Self>,
        timeout: std::time::Duration,
    ) -> Result<GoogleStatusSnapshot, GoogleErrorKind> {
        self.connect_flow(timeout, false).await
    }

    /// Turns "Allow editing tasks" on or off. Turning it on asks Google for the Tasks write scope with an
    /// incremental authorization (the user sees one consent screen); turning it off stops all writes at once
    /// and leaves the sign-in as it is.
    pub async fn set_task_editing(
        self: &Arc<Self>,
        enabled: bool,
    ) -> Result<GoogleStatusSnapshot, GoogleErrorKind> {
        if !enabled {
            let status = {
                let mut guard = self.lock();
                guard.task_editing = false;
                snapshot_status(&guard, guard.stale)
            };
            save_setting(&self.db, SETTING_TASK_EDITING, None);
            self.events.status_changed(status.clone());
            return Ok(status);
        }
        if self.lock().machine.state != GoogleAccountState::Connected {
            return Err(GoogleErrorKind::InvalidGrant);
        }
        let granted = self.lock().tasks_write_granted;
        if granted {
            let status = {
                let mut guard = self.lock();
                guard.task_editing = true;
                snapshot_status(&guard, guard.stale)
            };
            save_setting(&self.db, SETTING_TASK_EDITING, Some("1".to_owned()));
            self.events.status_changed(status.clone());
            return Ok(status);
        }
        self.connect_flow(CALLBACK_TIMEOUT, true).await
    }

    async fn connect_flow(
        self: &Arc<Self>,
        timeout: std::time::Duration,
        edit_tasks: bool,
    ) -> Result<GoogleStatusSnapshot, GoogleErrorKind> {
        let client_id = self
            .tokens
            .client_id()
            .ok_or(GoogleErrorKind::BrowserFailed)?;
        // No secure storage (for example no Secret Service on Linux): refuse before the browser opens, so a
        // sign-in can never end with a token that has nowhere safe to go.
        if self.tokens.has_refresh_token().is_err() {
            return Err(GoogleErrorKind::KeychainUnavailable);
        }
        if !self.lock().connect_limiter.allow(now_ms()) {
            return Err(GoogleErrorKind::RateLimited);
        }
        let pkce = generate_pkce().map_err(|_| GoogleErrorKind::InvalidResponse)?;
        let expected_state = generate_state().map_err(|_| GoogleErrorKind::InvalidResponse)?;

        let server = LoopbackServer::bind()
            .await
            .map_err(|_| GoogleErrorKind::PortInUse)?;
        let port = server.port();
        let auth_url = build_auth_url(
            &client_id,
            port,
            &expected_state,
            &pkce.challenge,
            edit_tasks,
        )
        .map_err(|_| GoogleErrorKind::InvalidResponse)?;

        // Cancel any previous concurrent flow before registering the new one.
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let status = {
            let mut guard = self.lock();
            if let Some(prev) = guard.active_cancel.replace(cancel_tx) {
                let _ = prev.send(true);
            }
            guard.machine = guard.machine.transition(StateEvent::StartConnect);
            snapshot_status(&guard, guard.stale)
        };
        self.events.status_changed(status.clone());

        if self
            .ctx
            .open_https_url(&auth_url, &OAUTH_BROWSER_HOSTS)
            .is_err()
        {
            drop(server);
            self.finish_connect_error(GoogleErrorKind::BrowserFailed);
            return Err(GoogleErrorKind::BrowserFailed);
        }

        let service = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let outcome = server.wait_once(expected_state, timeout, cancel_rx).await;
            service
                .complete_callback(outcome, pkce.verifier, port, edit_tasks)
                .await;
        });
        Ok(status)
    }

    async fn complete_callback(
        self: &Arc<Self>,
        outcome: CallbackOutcome,
        verifier: String,
        port: u16,
        edit_tasks: bool,
    ) {
        match outcome {
            CallbackOutcome::Code(code) => {
                // Read before the exchange: a client swapped meanwhile must not be credited with this token.
                let issued_to = self.tokens.client_id();
                match self
                    .tokens
                    .exchange_code(&self.ctx, &code, &verifier, port)
                    .await
                {
                    Ok(scope) => {
                        if let Some(client_id) = issued_to {
                            config::record_token_client(&self.db, &client_id);
                        }
                        // What Google granted is the truth: the user may have unticked the Tasks scope.
                        let granted = grants_tasks_write(&scope);
                        let editing = granted && (edit_tasks || self.lock().task_editing);
                        save_setting(&self.db, SETTING_SCOPES, Some(known_scopes(&scope)));
                        save_setting(
                            &self.db,
                            SETTING_TASK_EDITING,
                            editing.then(|| "1".to_owned()),
                        );
                        let status = {
                            let mut guard = self.lock();
                            guard.tasks_write_granted = granted;
                            guard.task_editing = editing;
                            guard.active_cancel = None;
                            guard.backoff_attempts = 0;
                            guard.next_allowed_refresh_ms = 0;
                            guard.machine = guard.machine.transition(StateEvent::ConnectSucceeded);
                            snapshot_status(&guard, false)
                        };
                        self.events.status_changed(status);
                        let _ = self.refresh_now(true).await;
                    }
                    Err(err) => {
                        self.finish_connect_error(GoogleErrorKind::from(err));
                    }
                }
            }
            CallbackOutcome::Denied => self.finish_connect_error(GoogleErrorKind::AccessDenied),
            CallbackOutcome::Timeout => self.finish_connect_error(GoogleErrorKind::Timeout),
            CallbackOutcome::Cancelled => {
                let status = {
                    let mut guard = self.lock();
                    if guard.machine.state == GoogleAccountState::Connecting {
                        guard.machine = guard.machine.transition(StateEvent::CancelConnect);
                    }
                    snapshot_status(&guard, guard.stale)
                };
                self.events.status_changed(status);
            }
            CallbackOutcome::Invalid => self.finish_connect_error(GoogleErrorKind::InvalidResponse),
        }
    }

    fn finish_connect_error(&self, kind: GoogleErrorKind) {
        let status = {
            let mut guard = self.lock();
            guard.active_cancel = None;
            guard.machine = guard.machine.transition(StateEvent::ConnectFailed(kind));
            snapshot_status(&guard, guard.stale)
        };
        self.events.status_changed(status);
    }

    /// Cancels an in-flight OAuth flow and closes its loopback listener immediately.
    pub fn connect_cancel(&self) -> GoogleStatusSnapshot {
        let status = {
            let mut guard = self.lock();
            if let Some(cancel) = guard.active_cancel.take() {
                let _ = cancel.send(true);
            }
            if guard.machine.state == GoogleAccountState::Connecting {
                guard.machine = guard.machine.transition(StateEvent::CancelConnect);
            }
            snapshot_status(&guard, guard.stale)
        };
        self.events.status_changed(status.clone());
        status
    }

    /// Called on app shutdown to guarantee no loopback listener port stays open.
    pub fn shutdown(&self) {
        let mut guard = self.lock();
        if let Some(cancel) = guard.active_cancel.take() {
            let _ = cancel.send(true);
        }
    }

    /// Revokes token (best effort online), deletes keychain entry, purges cached Google data and
    /// per-account settings. Idempotent and works offline.
    pub async fn disconnect(&self) -> GoogleStatusSnapshot {
        self.shutdown();
        let _flight = self.refresh_flight.lock().await;
        let cleared = self.tokens.revoke_and_clear(&self.ctx).await;

        let (status, data) = {
            let mut guard = self.lock();
            // Everything else is purged either way; only a refused credential delete changes
            // the outcome, so the page never sees "disconnected" while a token remains stored.
            let event = if cleared.is_ok() {
                StateEvent::Disconnect
            } else {
                StateEvent::DisconnectFailed
            };
            guard.machine = guard.machine.transition(event);
            guard.persisted = PersistedGoogleState::default();
            guard.stale = false;
            guard.calendar_planets.clear();
            guard.task_planets.clear();
            guard.action_urls.clear();
            guard.backoff_attempts = 0;
            guard.next_allowed_refresh_ms = 0;
            guard.tasks_write_granted = false;
            guard.task_editing = false;
            (snapshot_status(&guard, false), snapshot_data(&guard, false))
        };
        save_setting(&self.db, SETTING_SCOPES, None);
        save_setting(&self.db, SETTING_TASK_EDITING, None);
        purge_db_cache(&self.db);
        if cleared.is_ok() {
            config::forget_token_client(&self.db);
        }
        self.events.status_changed(status.clone());
        self.events.data_changed(data);
        self.events.planets_changed();
        status
    }

    /// The saved client for the page: the id and whether a secret exists, never the secret.
    pub fn client_info(&self) -> GoogleClientInfo {
        let guard = self.lock();
        GoogleClientInfo {
            client_id: self.tokens.client_id(),
            has_secret: self.tokens.is_configured(),
            source: guard.source,
        }
    }

    /// Saves the user's own client (id in settings, secret in the credential store) and switches to it at
    /// once. A token that another client issued turns the account into "Reconnect needed" without a
    /// network call.
    pub async fn save_client(
        &self,
        client_id: &str,
        client_secret: &str,
    ) -> Result<GoogleStatusSnapshot, ConfigError> {
        let config = config::save(&self.db, self.secrets.as_ref(), client_id, client_secret)?;
        self.shutdown();
        self.tokens.invalidate_access_token().await;
        Ok(self.apply_client(Some(config), ClientSource::Saved))
    }

    /// Disconnects, then deletes the saved client id and secret. If the sign-in could not be deleted from
    /// the credential store nothing else is removed.
    pub async fn remove_client(&self) -> Result<GoogleStatusSnapshot, ConfigError> {
        let status = self.disconnect().await;
        if status.error == Some(GoogleErrorKind::KeychainCleanupFailed) {
            return Err(ConfigError::NoSecureStorage);
        }
        config::remove(&self.db, self.secrets.as_ref())?;
        self.tokens.invalidate_access_token().await;
        let (config, source) = config::resolve(&self.db, self.secrets.as_ref());
        Ok(self.apply_client(config, source))
    }

    fn apply_client(
        &self,
        config: Option<GoogleClientConfig>,
        source: ClientSource,
    ) -> GoogleStatusSnapshot {
        let configured = config.is_some();
        let has_token = configured && self.tokens.has_refresh_token().unwrap_or(false);
        let matches = config::token_matches_client(&self.db, has_token, config.as_ref(), source);
        self.tokens.set_config(config);
        let status = {
            let mut guard = self.lock();
            guard.source = source;
            guard.machine = machine_for(configured, has_token, matches);
            snapshot_status(&guard, guard.stale)
        };
        self.events.status_changed(status.clone());
        status
    }

    /// Updates selected calendars and `show_declined`, then refreshes if connected.
    pub async fn set_calendars(
        &self,
        calendar_ids: Vec<String>,
        show_declined: bool,
    ) -> Result<GoogleStatusSnapshot, &'static str> {
        if calendar_ids.len() > MAX_SELECTED_CALENDARS
            || calendar_ids
                .iter()
                .any(|id| id.trim().is_empty() || id.len() > 256)
        {
            return Err("invalid calendar selection");
        }
        let (status, should_refresh) = {
            let mut guard = self.lock();
            guard.persisted.selected_calendar_ids = calendar_ids;
            guard.persisted.show_declined = show_declined;
            save_persisted(&self.db, &guard.persisted);
            (
                snapshot_status(&guard, guard.stale),
                guard.machine.state == GoogleAccountState::Connected,
            )
        };
        self.events.status_changed(status.clone());
        if should_refresh {
            let _ = self.refresh_now(true).await;
            return Ok(self.status());
        }
        Ok(status)
    }

    /// Returns true if a scheduled 15-minute refresh is due (respecting backoff).
    pub fn is_refresh_due(&self) -> bool {
        self.is_refresh_due_at(now_ms())
    }

    /// After a sleep or an unlock: refreshes once if the data is older than its normal interval.
    /// Returns true if it asked Google. A fresh account, a failing one that is backing off, and an
    /// account that is not connected are left alone.
    pub async fn refresh_after_wake(&self) -> bool {
        self.refresh_after_wake_at(now_ms()).await
    }

    /// Same, with the time given, so that a test can jump the clock.
    pub async fn refresh_after_wake_at(&self, now: i64) -> bool {
        if !self.is_refresh_due_at(now) {
            return false;
        }
        self.refresh_now(false).await;
        true
    }

    /// Same as `is_refresh_due`, with the time given.
    pub fn is_refresh_due_at(&self, now: i64) -> bool {
        let guard = self.lock();
        if guard.machine.state != GoogleAccountState::Connected {
            return false;
        }
        if now < guard.next_allowed_refresh_ms {
            return false;
        }
        match guard.persisted.last_updated_ms {
            None => true,
            Some(last) => now.saturating_sub(last) >= REFRESH_INTERVAL_MS as i64,
        }
    }

    /// Single-flight refresh of calendars, events, and tasks. When `manual` is false, respects
    /// exponential backoff. Never overlaps with another refresh.
    pub async fn refresh_now(&self, manual: bool) -> GoogleStatusSnapshot {
        let _flight = self.refresh_flight.lock().await;
        let now = now_ms();
        let (state, selected, show_declined, cal_etag, prev_calendars) = {
            let guard = self.lock();
            if !manual && now < guard.next_allowed_refresh_ms {
                return snapshot_status(&guard, guard.stale);
            }
            (
                guard.machine.state,
                guard.persisted.selected_calendar_ids.clone(),
                guard.persisted.show_declined,
                guard.persisted.calendar_list_etag.clone(),
                guard.persisted.calendars.clone(),
            )
        };
        if state != GoogleAccountState::Connected {
            return self.status();
        }

        let (calendars, new_etag) =
            match fetch_calendars(&self.ctx, &self.tokens, cal_etag.as_deref()).await {
                Ok(res) => res,
                Err(ApiError::NotModified) => (prev_calendars, cal_etag),
                Err(err) => return self.handle_refresh_error(err, now),
            };
        let effective_selected = if selected.is_empty() {
            calendars
                .iter()
                .find(|c| c.primary)
                .map(|c| vec![c.id.clone()])
                .unwrap_or_default()
        } else {
            selected
        };
        let cal_data = match fetch_events(
            &self.ctx,
            &self.tokens,
            &calendars,
            &effective_selected,
            show_declined,
            now,
        )
        .await
        {
            Ok(data) => data,
            Err(err) => return self.handle_refresh_error(err, now),
        };
        let task_data = match fetch_tasks(&self.ctx, &self.tokens).await {
            Ok(data) => data,
            Err(err) => return self.handle_refresh_error(err, now),
        };

        let (status, data_snap, cal_planets, task_planets) = {
            let mut guard = self.lock();
            guard.machine = guard.machine.transition(StateEvent::RefreshSucceeded);
            guard.stale = false;
            guard.backoff_attempts = 0;
            guard.next_allowed_refresh_ms = 0;
            guard.persisted.calendars = calendars;
            guard.persisted.selected_calendar_ids = effective_selected;
            guard.persisted.calendar_list_etag = new_etag;
            guard.persisted.last_updated_ms = Some(now);
            guard.persisted.events = cal_data.events;
            guard.persisted.tasks = task_data.tasks;
            guard.persisted.event_keys = cal_data.event_keys;
            guard.calendar_planets = cal_data.planets.clone();
            guard.task_planets = task_data.planets.clone();
            guard.action_urls.clear();
            guard.action_urls.extend(cal_data.action_urls);
            guard.action_urls.extend(task_data.action_urls);
            save_persisted(&self.db, &guard.persisted);
            (
                snapshot_status(&guard, false),
                snapshot_data(&guard, false),
                cal_data.planets,
                task_data.planets,
            )
        };
        save_cached_planets(&self.db, "calendar", &cal_planets, now);
        save_cached_planets(&self.db, "tasks", &task_planets, now);
        tracing::info!(
            events = data_snap.events.len(),
            tasks = data_snap.tasks.len(),
            "google refresh complete"
        );
        self.events.status_changed(status.clone());
        self.events.data_changed(data_snap);
        self.events.planets_changed();
        status
    }

    fn handle_refresh_error(&self, err: ApiError, now: i64) -> GoogleStatusSnapshot {
        let (status, data_snap) = {
            let mut guard = self.lock();
            match err {
                ApiError::InvalidGrant => {
                    guard.machine = guard.machine.transition(StateEvent::InvalidGrant);
                    guard.stale = true;
                }
                other => {
                    guard.backoff_attempts = guard.backoff_attempts.saturating_add(1);
                    let retry = match other {
                        ApiError::RateLimited(r) => r,
                        _ => None,
                    };
                    let jitter = (now & 0xff) as u8;
                    let delay = compute_backoff_ms(guard.backoff_attempts, retry, jitter);
                    guard.next_allowed_refresh_ms = now.saturating_add(delay as i64);
                    guard.stale = true;
                    guard.machine = guard
                        .machine
                        .transition(StateEvent::RefreshFailed(GoogleErrorKind::from(other)));
                }
            }
            (
                snapshot_status(&guard, guard.stale),
                snapshot_data(&guard, guard.stale),
            )
        };
        tracing::warn!(error = ?status.error, "google refresh failed");
        self.events.status_changed(status.clone());
        self.events.data_changed(data_snap);
        status
    }

    /// Test helper: installs a test-only `GoogleService` with mock HTTP endpoints.
    #[cfg(test)]
    pub fn test_instance(
        db: Db,
        config: Option<GoogleClientConfig>,
        secrets: Arc<dyn SecretStore>,
        host: Arc<Host>,
        endpoints: BTreeMap<String, String>,
        events: Arc<dyn GoogleEventSink>,
    ) -> Arc<Self> {
        let ctx = Ctx::new(google_permissions(), host)
            .unwrap()
            .with_test_endpoints(endpoints);
        let source = if config.is_some() {
            ClientSource::Developer
        } else {
            ClientSource::None
        };
        Arc::new(Self::with_ctx(db, config, source, secrets, ctx, events))
    }
}

/// The account state for a client and a stored token. A token that another client issued needs a reconnect.
fn machine_for(configured: bool, has_token: bool, token_matches: bool) -> AccountMachine {
    if configured && has_token && !token_matches {
        return AccountMachine {
            state: GoogleAccountState::ReauthNeeded,
            error: Some(GoogleErrorKind::InvalidGrant),
        };
    }
    AccountMachine::initial(configured, has_token)
}

fn snapshot_status(guard: &InnerState, stale: bool) -> GoogleStatusSnapshot {
    let account_label = if guard.machine.state == GoogleAccountState::Connected {
        Some("Connected".to_owned())
    } else {
        None
    };
    GoogleStatusSnapshot {
        state: guard.machine.state,
        error: guard.machine.error,
        account_label,
        calendars: guard.persisted.calendars.clone(),
        selected_calendar_ids: guard.persisted.selected_calendar_ids.clone(),
        show_declined: guard.persisted.show_declined,
        last_updated_ms: guard.persisted.last_updated_ms.map(|v| v as f64),
        stale,
        tasks_write_granted: guard.tasks_write_granted,
        task_editing: guard.task_editing,
    }
}

fn google_keys(guard: &InnerState) -> BTreeSet<String> {
    guard.persisted.event_keys.iter().cloned().collect()
}

fn snapshot_data(guard: &InnerState, stale: bool) -> GoogleDataSnapshot {
    GoogleDataSnapshot {
        events: merged_events(&guard.persisted.events, &guard.feed, &google_keys(guard)),
        tasks: guard.persisted.tasks.clone(),
        last_updated_ms: guard.persisted.last_updated_ms.map(|v| v as f64),
        stale,
    }
}

fn is_cache_stale(last_updated_ms: Option<i64>, now: i64) -> bool {
    match last_updated_ms {
        None => false,
        Some(last) => now.saturating_sub(last) > STALE_AFTER_MS,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tasks_tests;
#[cfg(test)]
mod tests;

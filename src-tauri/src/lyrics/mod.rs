//! Opt-in synced lyrics (UI-8c, ADR-0040).
//!
//! `LyricsService` decides whether a request may happen at all (the setting, a debounce, one request in flight,
//! a rate limit with backoff) and remembers answers in RAM. What a request looks like is in `client`, and the
//! network itself sits behind `LyricsTransport`, so the tests here never touch a real server.
//!
//! Track data and lyrics are never logged: this module has no logging, and `LyricsOutcome` prints only its
//! variant name.

pub mod cache;
pub mod client;
pub mod link;
pub mod lrc;
pub mod transport;

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;

use cache::{cache_key, Lru, Misses};
pub use client::Track;
use client::{lookup, Found, LyricsTransport};
pub use lrc::Line;

/// How the service paces itself. The defaults are the product values; tests use short ones.
#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// A track change waits this long before anything is sent, so skipping through songs sends nothing.
    pub debounce: Duration,
    pub cache_capacity: usize,
    /// How long "no lyrics for this track" is remembered.
    pub negative_ttl: Duration,
    /// Lookups per minute. One lookup is at most two requests (exact match, then search).
    pub max_per_minute: usize,
    pub backoff_base: Duration,
    pub backoff_max: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(800),
            cache_capacity: 50,
            negative_ttl: Duration::from_secs(10 * 60),
            max_per_minute: 10,
            backoff_base: Duration::from_secs(5),
            backoff_max: Duration::from_secs(5 * 60),
        }
    }
}

/// What the Music tab gets back.
#[derive(Clone, PartialEq, Eq)]
pub enum LyricsOutcome {
    Synced(Vec<Line>),
    Plain(String),
    Instrumental,
    NotFound,
    /// The service could not be reached, is backing off, or the rate limit is used up.
    Offline,
    Disabled,
    /// A newer track took over before this one was sent. The caller ignores it.
    Superseded,
}

impl fmt::Debug for LyricsOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Synced(_) => "Synced",
            Self::Plain(_) => "Plain",
            Self::Instrumental => "Instrumental",
            Self::NotFound => "NotFound",
            Self::Offline => "Offline",
            Self::Disabled => "Disabled",
            Self::Superseded => "Superseded",
        })
    }
}

impl From<Found> for LyricsOutcome {
    fn from(found: Found) -> Self {
        match found {
            Found::Synced(lines) => Self::Synced(lines),
            Found::Plain(text) => Self::Plain(text),
            Found::Instrumental => Self::Instrumental,
        }
    }
}

type Waiters = Vec<oneshot::Sender<LyricsOutcome>>;

struct Inner {
    cache: Lru<Found>,
    misses: Misses,
    waiting: HashMap<String, Waiters>,
    requests: VecDeque<Instant>,
    failures: u32,
    backoff_until: Option<Instant>,
}

pub struct LyricsService {
    transport: Arc<dyn LyricsTransport>,
    config: Config,
    enabled: AtomicBool,
    /// Set in safe mode: the service can then never be turned on.
    locked_off: AtomicBool,
    /// Bumped by every new lookup and on disable; a lookup that finds a newer number gives up quietly.
    ticket: AtomicU64,
    inner: Mutex<Inner>,
    /// Held while a request is on the wire: at most one at a time.
    gate: tokio::sync::Mutex<()>,
}

/// Removes a lookup's waiting entry even when its future is dropped half way.
struct Pending<'a> {
    service: &'a LyricsService,
    key: &'a str,
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        self.service.lock().waiting.remove(self.key);
    }
}

enum Begin {
    Done(LyricsOutcome),
    Wait(oneshot::Receiver<LyricsOutcome>),
    Own(u64),
}

impl LyricsService {
    pub fn new(transport: Arc<dyn LyricsTransport>, config: Config) -> Self {
        Self {
            transport,
            config,
            enabled: AtomicBool::new(false),
            locked_off: AtomicBool::new(false),
            ticket: AtomicU64::new(0),
            inner: Mutex::new(Inner {
                cache: Lru::new(config.cache_capacity),
                misses: Misses::default(),
                waiting: HashMap::new(),
                requests: VecDeque::new(),
                failures: 0,
                backoff_until: None,
            }),
            gate: tokio::sync::Mutex::new(()),
        }
    }

    /// The real service: LRCLIB over the hardened client, off until the owner turns it on.
    pub fn system() -> Self {
        Self::new(Arc::new(transport::ReqwestTransport), Config::default())
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Turning it off empties the cache and cancels waiting lookups.
    /// Safe mode: turns the service off for the rest of the run, whatever the setting says.
    pub fn lock_off(&self) {
        self.locked_off.store(true, Ordering::SeqCst);
        self.set_enabled(false);
    }

    pub fn set_enabled(&self, enabled: bool) {
        let enabled = enabled && !self.locked_off.load(Ordering::SeqCst);
        self.enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.ticket.fetch_add(1, Ordering::SeqCst);
            self.clear();
        }
    }

    /// Empties the cache and the "not found" memory and resets the backoff. Used on disable, on the Clear
    /// button and on exit.
    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.cache.clear();
        inner.misses.clear();
        inner.failures = 0;
        inner.backoff_until = None;
    }

    /// The lyrics for one track. Zero network calls unless the setting is on.
    pub async fn lyrics_for(&self, track: Track) -> LyricsOutcome {
        if !self.is_enabled() {
            return LyricsOutcome::Disabled;
        }
        let key = cache_key(&track);
        let ticket = loop {
            match self.begin(&key) {
                Begin::Done(outcome) => return outcome,
                // The owner of this lookup may have been overtaken by another track (A, B, A within the
                // debounce). Its "superseded" is not ours: try again, which makes this call the owner.
                Begin::Wait(receiver) => match receiver.await {
                    Ok(LyricsOutcome::Superseded) | Err(_) => {
                        if !self.is_enabled() {
                            return LyricsOutcome::Disabled;
                        }
                    }
                    Ok(outcome) => return outcome,
                },
                Begin::Own(ticket) => break ticket,
            }
        };
        let pending = Pending {
            service: self,
            key: &key,
        };
        let outcome = self.fetch(&track, &key, ticket).await;
        let waiters = self.lock().waiting.remove(&key).unwrap_or_default();
        for waiter in waiters {
            let _ = waiter.send(outcome.clone());
        }
        drop(pending);
        outcome
    }

    fn begin(&self, key: &str) -> Begin {
        let mut inner = self.lock();
        if let Some(found) = inner.cache.get(key) {
            return Begin::Done(found.into());
        }
        if inner.misses.is_recent(key, self.config.negative_ttl) {
            return Begin::Done(LyricsOutcome::NotFound);
        }
        if let Some(waiters) = inner.waiting.get_mut(key) {
            let (sender, receiver) = oneshot::channel();
            waiters.push(sender);
            return Begin::Wait(receiver);
        }
        inner.waiting.insert(key.to_owned(), Vec::new());
        Begin::Own(self.ticket.fetch_add(1, Ordering::SeqCst) + 1)
    }

    fn check_current(&self, ticket: u64) -> Result<(), LyricsOutcome> {
        if !self.is_enabled() {
            return Err(LyricsOutcome::Disabled);
        }
        if self.ticket.load(Ordering::SeqCst) != ticket {
            return Err(LyricsOutcome::Superseded);
        }
        Ok(())
    }

    async fn fetch(&self, track: &Track, key: &str, ticket: u64) -> LyricsOutcome {
        tokio::time::sleep(self.config.debounce).await;
        if let Err(outcome) = self.check_current(ticket) {
            return outcome;
        }
        let _in_flight = self.gate.lock().await;
        if let Err(outcome) = self.check_current(ticket) {
            return outcome;
        }
        if !self.admit() {
            return LyricsOutcome::Offline;
        }
        let result = lookup(&*self.transport, track).await;
        self.finish(key, result)
    }

    /// Rate limit and backoff. A refused lookup sends nothing.
    fn admit(&self) -> bool {
        let mut inner = self.lock();
        let now = Instant::now();
        if inner.backoff_until.is_some_and(|until| until > now) {
            return false;
        }
        while inner
            .requests
            .front()
            .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
        {
            inner.requests.pop_front();
        }
        if inner.requests.len() >= self.config.max_per_minute {
            return false;
        }
        inner.requests.push_back(now);
        true
    }

    fn finish(
        &self,
        key: &str,
        result: Result<Option<Found>, client::Unavailable>,
    ) -> LyricsOutcome {
        if !self.is_enabled() {
            return LyricsOutcome::Disabled;
        }
        let mut inner = self.lock();
        match result {
            Ok(Some(found)) => {
                inner.failures = 0;
                inner.cache.insert(key.to_owned(), found.clone());
                found.into()
            }
            Ok(None) => {
                inner.failures = 0;
                inner.misses.insert(key.to_owned());
                LyricsOutcome::NotFound
            }
            Err(client::Unavailable) => {
                inner.failures = inner.failures.saturating_add(1);
                let doublings = inner.failures.saturating_sub(1).min(16);
                let wait = self
                    .config
                    .backoff_base
                    .saturating_mul(2u32.saturating_pow(doublings))
                    .min(self.config.backoff_max);
                inner.backoff_until = Some(Instant::now() + wait);
                LyricsOutcome::Offline
            }
        }
    }
}

#[cfg(test)]
mod tests;

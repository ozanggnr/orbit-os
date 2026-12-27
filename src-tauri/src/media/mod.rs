//! Media sessions for the island's Music tab (UI-3b, ADR-0035). The system backend (Windows: the global media
//! transport controls) sits behind a trait, so tests run on a fake and never touch a real player.
//!
//! Privacy rules, enforced here and tested: track data (title, artist, album art) goes to the island window in
//! one event and nowhere else. It is never logged, stored, cached past the visible tab or sent over the network.
//! The service watches the system only while the island's Music tab is subscribed.

use std::sync::{Arc, Mutex, PoisonError};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use specta::Type;

#[cfg(any(not(windows), test))]
mod unsupported;

/// Album art is scaled down to at most this many pixels on its longer side before it leaves the backend.
pub const THUMBNAIL_MAX_PX: u32 = 96;
/// A thumbnail that is still bigger than this after scaling is dropped, not sent.
const THUMBNAIL_MAX_BYTES: usize = 48 * 1024;
const MAX_TEXT_CHARS: usize = 200;
const MAX_SESSIONS: usize = 8;
/// A track longer than this (a day) is treated as having no known length.
const MAX_DURATION_MS: u64 = 24 * 60 * 60 * 1000;
/// Playback speed in thousandths (1000 = normal). Rates outside this range count as normal: a broken player
/// must not make lyrics race.
const MIN_RATE_PERMILLE: u32 = 250;
const MAX_RATE_PERMILLE: u32 = 4_000;
pub const NORMAL_RATE_PERMILLE: u32 = 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum MediaCommand {
    PlayPause,
    Next,
    Previous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MediaError {
    #[error("media sessions are not available here")]
    Unavailable,
    #[error("no such session")]
    NoSession,
    #[error("the player refused")]
    Refused,
}

/// What a backend reports for one session. The thumbnail is already scaled PNG data.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RawSession {
    pub id: String,
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Length of the track in milliseconds, when the player reports one.
    pub duration_ms: Option<u64>,
    /// Where playback is right now (already moved forward by the age of the player's last update).
    pub position_ms: Option<u64>,
    pub rate_permille: Option<u32>,
    pub state: Option<PlaybackState>,
    pub is_current: bool,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub thumbnail_png: Option<Vec<u8>>,
}

/// Called by the backend with the complete list of sessions, once at the start and again after every change.
pub type SessionSink = Arc<dyn Fn(Vec<RawSession>) + Send + Sync>;

pub trait MediaBackend: Send + Sync {
    fn available(&self) -> bool;
    /// Starts watching. Change events only; the backend never polls.
    fn start(&self, sink: SessionSink) -> Result<(), MediaError>;
    /// Stops watching and drops everything the backend kept.
    fn stop(&self);
    fn command(&self, id: &str, command: MediaCommand) -> Result<(), MediaError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MediaSession {
    /// Opaque to the frontend: it is sent back to pick a session for a command.
    pub id: String,
    /// The app that owns the session, for the picker ("Spotify"). Shown only in the island.
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Length of the track in milliseconds, or `None` when the player does not say.
    pub duration_ms: Option<u32>,
    /// Playback position in milliseconds at the moment this snapshot was made, or `None`. The island
    /// continues from it with its own monotonic clock; it never compares it to a wall clock.
    pub position_ms: Option<u32>,
    /// Playback speed in thousandths: 1000 is normal.
    pub rate_permille: u32,
    pub state: PlaybackState,
    pub can_play_pause: bool,
    pub can_next: bool,
    pub can_previous: bool,
    /// `data:image/png;base64,...` of at most 96 px, or `None` when the session has no art.
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MediaSnapshot {
    pub sessions: Vec<MediaSession>,
    /// The session the system treats as current, when there is one.
    pub current: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MediaStatus {
    pub available: bool,
}

fn clip(text: &str) -> String {
    text.chars().take(MAX_TEXT_CHARS).collect()
}

fn clamp_ms(value: u64) -> Option<u32> {
    if value > MAX_DURATION_MS {
        return None;
    }
    u32::try_from(value).ok()
}

pub fn clamp_rate(rate_permille: Option<u32>) -> u32 {
    match rate_permille {
        Some(value) if (MIN_RATE_PERMILLE..=MAX_RATE_PERMILLE).contains(&value) => value,
        _ => NORMAL_RATE_PERMILLE,
    }
}

/// A floating point rate from the player, as thousandths. Not a number, zero or negative gives `None`.
pub fn rate_to_permille(rate: f64) -> Option<u32> {
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    Some((rate * 1_000.0).round().min(f64::from(u32::MAX)) as u32)
}

/// Moves a position the player reported `age_ms` ago forward to now. Only a playing session advances, and a
/// stale stamp (more than an hour old) is not trusted to extrapolate.
pub fn extrapolate_position(
    position_ms: u64,
    age_ms: u64,
    state: Option<PlaybackState>,
    rate_permille: Option<u32>,
) -> u64 {
    const MAX_AGE_MS: u64 = 60 * 60 * 1000;
    if state != Some(PlaybackState::Playing) || age_ms > MAX_AGE_MS {
        return position_ms;
    }
    let moved = age_ms.saturating_mul(u64::from(clamp_rate(rate_permille))) / 1_000;
    position_ms.saturating_add(moved)
}

fn thumbnail_url(png: &[u8]) -> Option<String> {
    if png.is_empty() || png.len() > THUMBNAIL_MAX_BYTES {
        return None;
    }
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png)))
}

/// Shapes what the backend reported into what the island receives: limited text, limited count, at most one
/// session marked current, no thumbnail that is too big.
pub fn build_snapshot(raw: Vec<RawSession>) -> MediaSnapshot {
    let current = raw.iter().find(|s| s.is_current).map(|s| s.id.clone());
    let sessions = raw
        .into_iter()
        .take(MAX_SESSIONS)
        .map(|s| MediaSession {
            id: s.id,
            source: clip(&s.source),
            title: clip(&s.title),
            artist: clip(&s.artist),
            album: clip(&s.album),
            duration_ms: s.duration_ms.filter(|ms| *ms > 0).and_then(clamp_ms),
            position_ms: s.position_ms.and_then(clamp_ms),
            rate_permille: clamp_rate(s.rate_permille),
            state: s.state.unwrap_or(PlaybackState::Other),
            can_play_pause: s.can_play_pause,
            can_next: s.can_next,
            can_previous: s.can_previous,
            thumbnail: s.thumbnail_png.as_deref().and_then(thumbnail_url),
        })
        .collect();
    MediaSnapshot { sessions, current }
}

pub type SnapshotEmitter = Arc<dyn Fn(MediaSnapshot) + Send + Sync>;

struct Watch {
    /// The last snapshot sent, kept only to skip identical ones. Dropped with the subscription.
    last: Option<MediaSnapshot>,
}

/// Owns the subscription. One subscriber at a time: the island window.
pub struct MediaService {
    backend: Arc<dyn MediaBackend>,
    emit: SnapshotEmitter,
    watch: Arc<Mutex<Option<Watch>>>,
    lifecycle: Mutex<()>,
}

impl MediaService {
    pub fn new(backend: Arc<dyn MediaBackend>, emit: SnapshotEmitter) -> Self {
        Self {
            backend,
            emit,
            watch: Arc::new(Mutex::new(None)),
            lifecycle: Mutex::new(()),
        }
    }

    /// The real backend of this platform.
    pub fn system(emit: SnapshotEmitter) -> Self {
        #[cfg(windows)]
        let backend: Arc<dyn MediaBackend> =
            Arc::new(crate::platform::windows::media::SessionManager::new());
        #[cfg(not(windows))]
        let backend: Arc<dyn MediaBackend> = Arc::new(unsupported::NoMedia);
        Self::new(backend, emit)
    }

    pub fn status(&self) -> MediaStatus {
        MediaStatus {
            available: self.backend.available(),
        }
    }

    pub fn is_subscribed(&self) -> bool {
        self.watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// Starts watching. Calling it again while watching does nothing.
    pub fn subscribe(&self) -> Result<MediaStatus, MediaError> {
        // One subscribe or unsubscribe at a time, so a late stop can not end a newer worker.
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !self.backend.available() {
            return Err(MediaError::Unavailable);
        }
        {
            let mut guard = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.is_some() {
                return Ok(self.status());
            }
            *guard = Some(Watch { last: None });
        }
        let watch = Arc::clone(&self.watch);
        let emit = Arc::clone(&self.emit);
        let sink: SessionSink = Arc::new(move |raw| {
            let snapshot = build_snapshot(raw);
            let mut guard = watch.lock().unwrap_or_else(PoisonError::into_inner);
            // After unsubscribe a late event from the backend is dropped here.
            let Some(state) = guard.as_mut() else { return };
            if state.last.as_ref() == Some(&snapshot) {
                return;
            }
            state.last = Some(snapshot.clone());
            drop(guard);
            emit(snapshot);
        });
        if let Err(error) = self.backend.start(sink) {
            *self.watch.lock().unwrap_or_else(PoisonError::into_inner) = None;
            return Err(error);
        }
        Ok(self.status())
    }

    /// Stops watching and forgets the last snapshot.
    pub fn unsubscribe(&self) {
        let _lifecycle = self
            .lifecycle
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let was_watching = self
            .watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
            .is_some();
        if was_watching {
            self.backend.stop();
        }
    }

    /// One session of the last snapshot, for the lyrics lookup. The track text never travels over IPC twice.
    pub fn session(&self, id: &str) -> Option<MediaSession> {
        let guard = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = guard.as_ref()?.last.as_ref()?;
        snapshot.sessions.iter().find(|s| s.id == id).cloned()
    }

    pub fn command(&self, id: &str, command: MediaCommand) -> Result<(), MediaError> {
        if !self.is_subscribed() {
            return Err(MediaError::NoSession);
        }
        self.backend.command(id, command)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// A backend the tests drive by hand: they push session lists, it records starts, stops and commands.
    #[derive(Default)]
    struct FakeMedia {
        sink: Mutex<Option<SessionSink>>,
        starts: AtomicUsize,
        stops: AtomicUsize,
        commands: Mutex<Vec<(String, MediaCommand)>>,
        unavailable: bool,
    }

    impl FakeMedia {
        fn push(&self, sessions: Vec<RawSession>) {
            let sink = self.sink.lock().unwrap().clone();
            if let Some(sink) = sink {
                sink(sessions);
            }
        }
    }

    impl MediaBackend for FakeMedia {
        fn available(&self) -> bool {
            !self.unavailable
        }
        fn start(&self, sink: SessionSink) -> Result<(), MediaError> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            *self.sink.lock().unwrap() = Some(sink);
            Ok(())
        }
        fn stop(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
        fn command(&self, id: &str, command: MediaCommand) -> Result<(), MediaError> {
            self.commands.lock().unwrap().push((id.to_owned(), command));
            Ok(())
        }
    }

    fn session(id: &str, title: &str) -> RawSession {
        RawSession {
            id: id.to_owned(),
            source: "Player".to_owned(),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            state: Some(PlaybackState::Playing),
            can_play_pause: true,
            ..RawSession::default()
        }
    }

    fn service(fake: &Arc<FakeMedia>) -> (MediaService, Arc<Mutex<Vec<MediaSnapshot>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let emit: SnapshotEmitter = Arc::new(move |snapshot| log.lock().unwrap().push(snapshot));
        (
            MediaService::new(Arc::clone(fake) as Arc<dyn MediaBackend>, emit),
            seen,
        )
    }

    #[test]
    fn a_playing_position_moves_forward_by_the_age_and_rate() {
        let playing = Some(PlaybackState::Playing);
        assert_eq!(
            extrapolate_position(10_000, 500, playing, Some(1_000)),
            10_500
        );
        assert_eq!(
            extrapolate_position(10_000, 500, playing, Some(2_000)),
            11_000
        );
        assert_eq!(extrapolate_position(10_000, 500, playing, None), 10_500);
        // A silly rate counts as normal; a paused session and a stale stamp do not move.
        assert_eq!(extrapolate_position(10_000, 500, playing, Some(0)), 10_500);
        assert_eq!(rate_to_permille(f64::NAN), None);
        assert_eq!(rate_to_permille(-1.0), None);
        assert_eq!(rate_to_permille(1.25), Some(1_250));
        let paused = Some(PlaybackState::Paused);
        assert_eq!(
            extrapolate_position(10_000, 500, paused, Some(1_000)),
            10_000
        );
        assert_eq!(
            extrapolate_position(10_000, 4_000_000, playing, Some(1_000)),
            10_000
        );
    }

    #[test]
    fn the_snapshot_carries_timeline_data_within_limits() {
        let mut raw = session("a", "T");
        raw.album = "Album".to_owned();
        raw.duration_ms = Some(200_000);
        raw.position_ms = Some(5_000);
        raw.rate_permille = Some(1_500);
        let snapshot = build_snapshot(vec![raw]);
        let shown = &snapshot.sessions[0];
        assert_eq!(shown.album, "Album");
        assert_eq!(shown.duration_ms, Some(200_000));
        assert_eq!(shown.position_ms, Some(5_000));
        assert_eq!(shown.rate_permille, 1_500);
        let mut odd = session("b", "T");
        odd.duration_ms = Some(0);
        odd.position_ms = Some(u64::MAX);
        odd.rate_permille = Some(99_000);
        let snapshot = build_snapshot(vec![odd]);
        assert_eq!(snapshot.sessions[0].duration_ms, None);
        assert_eq!(snapshot.sessions[0].position_ms, None);
        assert_eq!(snapshot.sessions[0].rate_permille, 1_000);
    }

    #[test]
    fn a_session_can_be_looked_up_after_the_first_snapshot() {
        let fake = Arc::new(FakeMedia::default());
        let (media, _) = service(&fake);
        media.subscribe().unwrap();
        assert!(media.session("a").is_none());
        fake.push(vec![session("a", "One")]);
        assert_eq!(media.session("a").map(|s| s.title), Some("One".to_owned()));
        assert!(media.session("zzz").is_none());
        media.unsubscribe();
        assert!(media.session("a").is_none());
    }

    #[test]
    fn watching_starts_on_subscribe_and_stops_on_unsubscribe() {
        let fake = Arc::new(FakeMedia::default());
        let (media, _) = service(&fake);
        assert!(!media.is_subscribed());
        media.subscribe().unwrap();
        media.subscribe().unwrap();
        assert_eq!(
            fake.starts.load(Ordering::SeqCst),
            1,
            "a second subscribe is a no-op"
        );
        media.unsubscribe();
        media.unsubscribe();
        assert_eq!(fake.stops.load(Ordering::SeqCst), 1);
        assert!(!media.is_subscribed());
    }

    #[test]
    fn a_change_event_reaches_the_island_and_an_identical_one_does_not() {
        let fake = Arc::new(FakeMedia::default());
        let (media, seen) = service(&fake);
        media.subscribe().unwrap();
        fake.push(vec![session("a", "One")]);
        fake.push(vec![session("a", "One")]);
        fake.push(vec![session("a", "Two")]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].sessions[0].title, "Two");
    }

    #[test]
    fn several_sessions_are_listed_and_the_current_one_is_marked() {
        let fake = Arc::new(FakeMedia::default());
        let (media, seen) = service(&fake);
        media.subscribe().unwrap();
        let mut second = session("b", "Two");
        second.is_current = true;
        fake.push(vec![session("a", "One"), second]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].sessions.len(), 2);
        assert_eq!(seen[0].current.as_deref(), Some("b"));
    }

    #[test]
    fn a_session_that_ends_leaves_the_list() {
        let fake = Arc::new(FakeMedia::default());
        let (media, seen) = service(&fake);
        media.subscribe().unwrap();
        fake.push(vec![session("a", "One"), session("b", "Two")]);
        fake.push(vec![session("b", "Two")]);
        fake.push(vec![]);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[1].sessions.len(), 1);
        assert!(seen[2].sessions.is_empty());
        assert_eq!(seen[2].current, None);
    }

    /// Track data must never reach a log. The simplest durable guard: the media code has no logging calls at all.
    #[test]
    fn the_media_code_has_no_logging_calls() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("unsupported.rs"),
            include_str!("../platform/windows/media.rs"),
            include_str!("../ipc/media_commands.rs"),
        ];
        for source in sources {
            let code = source.split("#[cfg(test)]").next().unwrap_or(source);
            for banned in ["tracing::", "println!", "eprintln!", "dbg!", "log::"] {
                assert!(!code.contains(banned), "media code must not use {banned}");
            }
        }
    }

    #[test]
    fn a_session_without_art_has_no_thumbnail() {
        let snapshot = build_snapshot(vec![session("a", "One")]);
        assert_eq!(snapshot.sessions[0].thumbnail, None);
    }

    #[test]
    fn art_becomes_a_small_data_url_and_oversized_art_is_dropped() {
        let mut small = session("a", "One");
        small.thumbnail_png = Some(vec![1, 2, 3]);
        let mut big = session("b", "Two");
        big.thumbnail_png = Some(vec![0; THUMBNAIL_MAX_BYTES + 1]);
        let snapshot = build_snapshot(vec![small, big]);
        assert!(snapshot.sessions[0]
            .thumbnail
            .as_deref()
            .is_some_and(|url| url.starts_with("data:image/png;base64,")));
        assert_eq!(snapshot.sessions[1].thumbnail, None);
    }

    #[test]
    fn text_and_session_count_are_limited() {
        let mut long = session("a", &"x".repeat(1000));
        long.artist = "y".repeat(1000);
        let many: Vec<RawSession> = (0..20).map(|n| session(&format!("s{n}"), "T")).collect();
        let snapshot = build_snapshot([vec![long], many].concat());
        assert_eq!(snapshot.sessions.len(), MAX_SESSIONS);
        assert_eq!(snapshot.sessions[0].title.chars().count(), MAX_TEXT_CHARS);
        assert_eq!(snapshot.sessions[0].artist.chars().count(), MAX_TEXT_CHARS);
    }

    #[test]
    fn after_unsubscribe_a_late_event_is_dropped_and_commands_are_refused() {
        let fake = Arc::new(FakeMedia::default());
        let (media, seen) = service(&fake);
        media.subscribe().unwrap();
        media.unsubscribe();
        fake.push(vec![session("a", "Late")]);
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(
            media.command("a", MediaCommand::Next),
            Err(MediaError::NoSession)
        );
        assert!(fake.commands.lock().unwrap().is_empty());
    }

    #[test]
    fn a_new_subscription_sends_the_same_tracks_again() {
        let fake = Arc::new(FakeMedia::default());
        let (media, seen) = service(&fake);
        media.subscribe().unwrap();
        fake.push(vec![session("a", "One")]);
        media.unsubscribe();
        media.subscribe().unwrap();
        fake.push(vec![session("a", "One")]);
        assert_eq!(
            seen.lock().unwrap().len(),
            2,
            "nothing is remembered between subscriptions"
        );
    }

    #[test]
    fn commands_reach_the_backend_with_the_session_id() {
        let fake = Arc::new(FakeMedia::default());
        let (media, _) = service(&fake);
        media.subscribe().unwrap();
        media.command("a", MediaCommand::PlayPause).unwrap();
        media.command("b", MediaCommand::Previous).unwrap();
        assert_eq!(
            *fake.commands.lock().unwrap(),
            [
                ("a".to_owned(), MediaCommand::PlayPause),
                ("b".to_owned(), MediaCommand::Previous)
            ]
        );
    }

    #[test]
    fn an_unavailable_platform_refuses_to_subscribe() {
        let fake = Arc::new(FakeMedia {
            unavailable: true,
            ..FakeMedia::default()
        });
        let (media, _) = service(&fake);
        assert_eq!(media.subscribe(), Err(MediaError::Unavailable));
        assert!(!media.is_subscribed());
        assert!(!media.status().available);
    }

    #[test]
    fn the_unsupported_backend_reports_unavailable() {
        let media = MediaService::new(Arc::new(unsupported::NoMedia), Arc::new(|_| {}));
        assert!(!media.status().available);
        assert_eq!(media.subscribe(), Err(MediaError::Unavailable));
    }
}

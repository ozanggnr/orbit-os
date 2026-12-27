//! Windows media sessions through the system media transport controls (the same list the volume flyout shows).
//!
//! One worker thread owns the COM apartment, the session manager and every event registration. The system
//! tells it when sessions or tracks change; it never polls. Changes arrive in bursts, so the worker waits a
//! short moment for quiet before it reads. It keeps album art only for the sessions it currently reports, and
//! drops everything when the island stops watching. Track data is never logged.
#![deny(clippy::undocumented_unsafe_blocks)]

use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::core::Interface;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs, SessionsChangedEventArgs,
    TimelinePropertiesChangedEventArgs,
};
use windows::Storage::Streams::{IRandomAccessStream, IRandomAccessStreamReference};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

use crate::media::{
    extrapolate_position, rate_to_permille, MediaBackend, MediaCommand, MediaError, PlaybackState,
    RawSession, SessionSink, THUMBNAIL_MAX_PX,
};

/// How long the worker waits for quiet after a change before it reads.
const QUIET: Duration = Duration::from_millis(120);
/// Album art with more pixels than this is not decoded.
const MAX_ART_PIXELS: u64 = 64 * 1024 * 1024;

enum Msg {
    Changed,
    Command(String, MediaCommand, Sender<Result<(), MediaError>>),
    Stop,
}

struct Worker {
    tx: Sender<Msg>,
    handle: JoinHandle<()>,
}

pub struct SessionManager {
    worker: Mutex<Option<Worker>>,
}

impl SessionManager {
    pub fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }
}

/// How long `stop` waits for the worker thread.
const STOP_DEADLINE: Duration = Duration::from_secs(2);

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaBackend for SessionManager {
    fn available(&self) -> bool {
        true
    }

    fn start(&self, sink: SessionSink) -> Result<(), MediaError> {
        self.stop();
        let (tx, rx) = mpsc::channel::<Msg>();
        let own_tx = tx.clone();
        let handle = thread::Builder::new()
            .name("orbit-media".to_owned())
            .spawn(move || run(&rx, &own_tx, &sink))
            .map_err(|_| MediaError::Unavailable)?;
        *self.worker.lock().unwrap_or_else(PoisonError::into_inner) = Some(Worker { tx, handle });
        Ok(())
    }

    fn stop(&self) {
        let worker = self
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(worker) = worker {
            let _ = worker.tx.send(Msg::Stop);
            // Wait for the worker so no late event reaches a newer subscription, but not forever: a player whose
            // thumbnail stream hangs must not block the island. A worker that is still stuck after the deadline is
            // left to finish alone; the service drops its events once the subscription is gone.
            let deadline = std::time::Instant::now() + STOP_DEADLINE;
            while !worker.handle.is_finished() && std::time::Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            if worker.handle.is_finished() {
                let _ = worker.handle.join();
            }
        }
    }

    fn command(&self, id: &str, command: MediaCommand) -> Result<(), MediaError> {
        let tx = self
            .worker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|worker| worker.tx.clone())
            .ok_or(MediaError::NoSession)?;
        let (reply, answer) = mpsc::channel();
        tx.send(Msg::Command(id.to_owned(), command, reply))
            .map_err(|_| MediaError::NoSession)?;
        answer
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or(Err(MediaError::Refused))
    }
}

// ------------------------------------------------------------------------------------------ naming helpers

/// "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" and "chrome.exe" become "Spotify" and "Chrome".
pub fn display_source(app_id: &str) -> String {
    let after_bang = app_id.rsplit('!').next().unwrap_or(app_id);
    let no_exe = after_bang
        .strip_suffix(".exe")
        .or_else(|| after_bang.strip_suffix(".EXE"))
        .unwrap_or(after_bang);
    let no_package = no_exe.split('_').next().unwrap_or(no_exe);
    let last = no_package.rsplit('.').next().unwrap_or(no_package);
    let mut chars = last.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Two sessions can report the same app id; the second gets a suffix so each id is unique and stable.
pub fn unique_ids(app_ids: &[String]) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    app_ids
        .iter()
        .map(|id| {
            let count = seen.entry(id.as_str()).or_insert(0);
            *count += 1;
            if *count == 1 {
                id.clone()
            } else {
                format!("{id}~{count}")
            }
        })
        .collect()
}

/// The size that fits `width` x `height` inside `max` pixels on the longer side. Never enlarges.
pub fn fit(width: u32, height: u32, max: u32) -> (u32, u32) {
    let longest = width.max(height);
    if width == 0 || height == 0 || longest <= max {
        return (width, height);
    }
    let scale = |side: u32| (u64::from(side) * u64::from(max) / u64::from(longest)).max(1) as u32;
    (scale(width), scale(height))
}

fn encode_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

// -------------------------------------------------------------------------------------------- the worker

/// Leaves the apartment of the worker when the worker ends.
struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful `CoInitializeEx` of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// The handlers on one session, so they can be removed again.
struct SessionHooks {
    session: Session,
    properties: i64,
    playback: i64,
    timeline: i64,
}

struct Hooks {
    manager: Manager,
    sessions_changed: i64,
    current_changed: i64,
    per_session: Vec<SessionHooks>,
}

impl Hooks {
    fn attach(manager: &Manager, tx: &Sender<Msg>) -> Option<Self> {
        let on_sessions = tx.clone();
        let sessions_changed = manager
            .SessionsChanged(
                &TypedEventHandler::<Manager, SessionsChangedEventArgs>::new(move |_, _| {
                    let _ = on_sessions.send(Msg::Changed);
                    Ok(())
                }),
            )
            .ok()?;
        let on_current = tx.clone();
        let current_changed = manager
            .CurrentSessionChanged(
                &TypedEventHandler::<Manager, CurrentSessionChangedEventArgs>::new(move |_, _| {
                    let _ = on_current.send(Msg::Changed);
                    Ok(())
                }),
            )
            .ok()?;
        Some(Self {
            manager: manager.clone(),
            sessions_changed,
            current_changed,
            per_session: Vec::new(),
        })
    }

    /// Replaces the per-session handlers after the list of sessions changed.
    fn follow(&mut self, sessions: &[Session], tx: &Sender<Msg>) {
        self.detach_sessions();
        for session in sessions {
            let on_props = tx.clone();
            let properties = session.MediaPropertiesChanged(&TypedEventHandler::<
                Session,
                MediaPropertiesChangedEventArgs,
            >::new(move |_, _| {
                let _ = on_props.send(Msg::Changed);
                Ok(())
            }));
            let on_playback = tx.clone();
            let playback = session.PlaybackInfoChanged(&TypedEventHandler::<
                Session,
                PlaybackInfoChangedEventArgs,
            >::new(move |_, _| {
                let _ = on_playback.send(Msg::Changed);
                Ok(())
            }));
            let on_timeline = tx.clone();
            let timeline = session.TimelinePropertiesChanged(&TypedEventHandler::<
                Session,
                TimelinePropertiesChangedEventArgs,
            >::new(move |_, _| {
                let _ = on_timeline.send(Msg::Changed);
                Ok(())
            }));
            if let (Ok(properties), Ok(playback), Ok(timeline)) = (properties, playback, timeline) {
                self.per_session.push(SessionHooks {
                    session: session.clone(),
                    properties,
                    playback,
                    timeline,
                });
            }
        }
    }

    fn detach_sessions(&mut self) {
        for hooks in self.per_session.drain(..) {
            let _ = hooks.session.RemoveMediaPropertiesChanged(hooks.properties);
            let _ = hooks.session.RemovePlaybackInfoChanged(hooks.playback);
            let _ = hooks
                .session
                .RemoveTimelinePropertiesChanged(hooks.timeline);
        }
    }

    fn detach_all(&mut self) {
        self.detach_sessions();
        let _ = self.manager.RemoveSessionsChanged(self.sessions_changed);
        let _ = self
            .manager
            .RemoveCurrentSessionChanged(self.current_changed);
    }
}

fn list_sessions(manager: &Manager) -> Vec<Session> {
    let Ok(view) = manager.GetSessions() else {
        return Vec::new();
    };
    view.into_iter().collect()
}

fn app_id(session: &Session) -> String {
    session
        .SourceAppUserModelId()
        .map(|id| id.to_string())
        .unwrap_or_default()
}

fn playback_state(status: Status) -> PlaybackState {
    if status == Status::Playing {
        PlaybackState::Playing
    } else if status == Status::Paused {
        PlaybackState::Paused
    } else if status == Status::Stopped {
        PlaybackState::Stopped
    } else {
        PlaybackState::Other
    }
}

/// Decodes and scales album art, then encodes it as a small PNG. Any failure means "no art".
fn decode_thumbnail(reference: &IRandomAccessStreamReference) -> Option<Vec<u8>> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let stream: IRandomAccessStream = stream.cast().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    let (width, height) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_ART_PIXELS {
        return None;
    }
    let (scaled_width, scaled_height) = fit(width, height, THUMBNAIL_MAX_PX);
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(scaled_width).ok()?;
    transform.SetScaledHeight(scaled_height).ok()?;
    let pixels = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Rgba8,
            BitmapAlphaMode::Straight,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?;
    let bytes = pixels.DetachPixelData().ok()?;
    encode_png(&bytes, scaled_width, scaled_height)
}

/// Art that was decoded for the session's current track. Dropped when the track or the session goes.
struct ArtCache {
    by_id: HashMap<String, (String, Option<Vec<u8>>)>,
}

impl ArtCache {
    fn art_for(
        &mut self,
        id: &str,
        track_key: String,
        reference: Option<IRandomAccessStreamReference>,
    ) -> Option<Vec<u8>> {
        if let Some((key, art)) = self.by_id.get(id) {
            if *key == track_key {
                return art.clone();
            }
        }
        let art = reference.as_ref().and_then(decode_thumbnail);
        self.by_id.insert(id.to_owned(), (track_key, art.clone()));
        art
    }

    fn keep_only(&mut self, ids: &[String]) {
        self.by_id.retain(|id, _| ids.contains(id));
    }
}

fn read_session(
    session: &Session,
    id: String,
    is_current: bool,
    cache: &mut ArtCache,
) -> RawSession {
    let mut raw = RawSession {
        source: display_source(&app_id(session)),
        id,
        is_current,
        ..RawSession::default()
    };
    if let Ok(info) = session.GetPlaybackInfo() {
        raw.state = info.PlaybackStatus().ok().map(playback_state);
        raw.rate_permille = info
            .PlaybackRate()
            .ok()
            .and_then(|rate| rate.Value().ok())
            .and_then(rate_to_permille);
        if let Ok(controls) = info.Controls() {
            let flag = |value: windows::core::Result<bool>| value.unwrap_or(false);
            raw.can_play_pause = flag(controls.IsPlayEnabled())
                || flag(controls.IsPauseEnabled())
                || flag(controls.IsPlayPauseToggleEnabled());
            raw.can_next = flag(controls.IsNextEnabled());
            raw.can_previous = flag(controls.IsPreviousEnabled());
        }
    }
    if let Some(properties) = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|operation| operation.join().ok())
    {
        raw.title = properties
            .Title()
            .map(|t| t.to_string())
            .unwrap_or_default();
        raw.artist = properties
            .Artist()
            .map(|t| t.to_string())
            .unwrap_or_default();
        raw.album = properties
            .AlbumTitle()
            .map(|t| t.to_string())
            .unwrap_or_default();
        read_timeline(session, &mut raw);
        let key = format!("{}\u{1f}{}", raw.title, raw.artist);
        raw.thumbnail_png = cache.art_for(&raw.id, key, properties.Thumbnail().ok());
    }
    raw
}

/// Length and position from the player's timeline. A player that reports no timeline gives `None` for both.
fn read_timeline(session: &Session, raw: &mut RawSession) {
    let Ok(timeline) = session.GetTimelineProperties() else {
        return;
    };
    let ticks = |value: windows::core::Result<windows::Foundation::TimeSpan>| {
        value
            .ok()
            .and_then(|span| u64::try_from(span.Duration).ok())
    };
    let to_ms = |ticks: u64| ticks / 10_000;
    let start = ticks(timeline.StartTime()).map(to_ms).unwrap_or(0);
    let end = ticks(timeline.EndTime()).map(to_ms);
    raw.duration_ms = end
        .map(|end| end.saturating_sub(start))
        .filter(|ms| *ms > 0);
    let Some(position) = ticks(timeline.Position()).map(to_ms) else {
        return;
    };
    let age_ms = timeline
        .LastUpdatedTime()
        .ok()
        .and_then(|stamp| age_of_ms(stamp.UniversalTime))
        .unwrap_or(0);
    raw.position_ms = Some(extrapolate_position(
        position.saturating_sub(start),
        age_ms,
        raw.state,
        raw.rate_permille,
    ));
}

/// How long ago a Windows timestamp (100 ns ticks since 1601) was. `None` when it lies in the future or the
/// clock is unreadable; the caller then uses an age of zero.
fn age_of_ms(universal_ticks: i64) -> Option<u64> {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    let now_ticks = i64::try_from(now.as_nanos() / 100)
        .ok()?
        .checked_add(UNIX_EPOCH_TICKS)?;
    let age = now_ticks.checked_sub(universal_ticks)?;
    u64::try_from(age).ok().map(|ticks| ticks / 10_000)
}

fn read_all(manager: &Manager, sessions: &[Session], cache: &mut ArtCache) -> Vec<RawSession> {
    let app_ids: Vec<String> = sessions.iter().map(app_id).collect();
    let ids = unique_ids(&app_ids);
    let current = manager.GetCurrentSession().ok().map(|s| app_id(&s));
    cache.keep_only(&ids);
    sessions
        .iter()
        .zip(ids)
        .map(|(session, id)| {
            let is_current = current.as_deref() == Some(app_id(session).as_str());
            read_session(session, id, is_current, cache)
        })
        .collect()
}

fn run_command(manager: &Manager, id: &str, command: MediaCommand) -> Result<(), MediaError> {
    let sessions = list_sessions(manager);
    let app_ids: Vec<String> = sessions.iter().map(app_id).collect();
    let position = unique_ids(&app_ids)
        .iter()
        .position(|candidate| candidate == id)
        .ok_or(MediaError::NoSession)?;
    let session = sessions.get(position).ok_or(MediaError::NoSession)?;
    let accepted = match command {
        MediaCommand::PlayPause => session.TryTogglePlayPauseAsync(),
        MediaCommand::Next => session.TrySkipNextAsync(),
        MediaCommand::Previous => session.TrySkipPreviousAsync(),
    }
    .ok()
    .and_then(|operation| operation.join().ok())
    .unwrap_or(false);
    if accepted {
        Ok(())
    } else {
        Err(MediaError::Refused)
    }
}

fn run(rx: &Receiver<Msg>, tx: &Sender<Msg>, sink: &SessionSink) {
    // SAFETY: no pointers. Balanced by `Apartment::drop`.
    let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let _apartment = Apartment(entered);
    let manager = Manager::RequestAsync()
        .ok()
        .and_then(|operation| operation.join().ok());
    let mut hooks = manager.as_ref().and_then(|m| Hooks::attach(m, tx));
    let mut cache = ArtCache {
        by_id: HashMap::new(),
    };
    let publish = |hooks: &mut Option<Hooks>, cache: &mut ArtCache| {
        let Some(manager) = manager.as_ref() else {
            sink(Vec::new());
            return;
        };
        let sessions = list_sessions(manager);
        if let Some(hooks) = hooks.as_mut() {
            hooks.follow(&sessions, tx);
        }
        sink(read_all(manager, &sessions, cache));
    };
    publish(&mut hooks, &mut cache);
    let mut dirty = false;
    loop {
        let message = if dirty {
            rx.recv_timeout(QUIET)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match message {
            Ok(Msg::Changed) => dirty = true,
            Ok(Msg::Command(id, command, reply)) => {
                let result = match manager.as_ref() {
                    Some(manager) => run_command(manager, &id, command),
                    None => Err(MediaError::Unavailable),
                };
                let _ = reply.send(result);
            }
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                dirty = false;
                publish(&mut hooks, &mut cache);
            }
        }
    }
    if let Some(hooks) = hooks.as_mut() {
        hooks.detach_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_names_come_from_the_app_id() {
        assert_eq!(
            display_source("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(display_source("chrome.exe"), "Chrome");
        assert_eq!(
            display_source("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "ZuneMusic"
        );
        assert_eq!(display_source(""), "");
    }

    #[test]
    fn duplicate_app_ids_get_stable_suffixes() {
        let ids = unique_ids(&[
            "a".to_owned(),
            "b".to_owned(),
            "a".to_owned(),
            "a".to_owned(),
        ]);
        assert_eq!(ids, ["a", "b", "a~2", "a~3"]);
    }

    #[test]
    fn art_is_scaled_down_never_up_and_keeps_its_shape() {
        assert_eq!(fit(1000, 500, 96), (96, 48));
        assert_eq!(fit(300, 300, 96), (96, 96));
        assert_eq!(fit(64, 32, 96), (64, 32));
        assert_eq!(fit(0, 10, 96), (0, 10));
        assert_eq!(fit(10_000, 1, 96), (96, 1));
    }

    #[test]
    fn scaled_art_encodes_as_a_png() {
        let pixels = vec![200u8; 4 * 4 * 4];
        let png = encode_png(&pixels, 4, 4).expect("encodes");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn a_timestamp_in_the_future_has_no_age() {
        assert_eq!(age_of_ms(i64::MAX), None);
        assert!(age_of_ms(0).is_some());
    }

    #[test]
    fn playback_states_map_to_the_four_the_island_knows() {
        assert_eq!(playback_state(Status::Playing), PlaybackState::Playing);
        assert_eq!(playback_state(Status::Paused), PlaybackState::Paused);
        assert_eq!(playback_state(Status::Stopped), PlaybackState::Stopped);
        assert_eq!(playback_state(Status::Changing), PlaybackState::Other);
    }

    /// Read-only check on the real machine: prints how many media sessions exist and nothing else.
    /// Run by hand with `cargo test --lib real_session_count -- --ignored --nocapture`.
    #[test]
    #[ignore = "reads the real system; run by hand"]
    fn real_session_count() {
        // SAFETY: no pointers; balanced by the `Apartment` below.
        let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let _apartment = Apartment(entered);
        let manager = Manager::RequestAsync()
            .expect("request")
            .join()
            .expect("manager");
        let count = list_sessions(&manager).len();
        println!("media sessions: {count}");
    }
}

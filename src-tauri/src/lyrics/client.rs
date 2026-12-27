//! The LRCLIB lookup (UI-8c, ADR-0040): which requests are made, in which order, and what is taken from the
//! answers. The network sits behind [`LyricsTransport`], so every test here runs on a fake and nothing in
//! this module can reach a real server.
//!
//! Track data (title, artist, album) is only ever put into a request. It never appears in an error, a log line
//! or a `Debug` print: the types that hold it print a fixed placeholder.

use std::fmt;

use async_trait::async_trait;
use serde_json::Value;
use url::Url;

use super::lrc::{clean_plain, parse_lrc, Line};

/// The only host Orbit talks to for lyrics.
pub const HOST: &str = "lrclib.net";
/// Where the project lives. LRCLIB asks clients to say who they are in the User-Agent. This is the repository
/// the updater already points at (`tauri.conf.json`).
pub const REPO_URL: &str = "https://github.com/ozanggnr/orbit-os";
/// A candidate whose length differs from the playing track by more than this is not the same recording.
pub const DURATION_TOLERANCE_S: f64 = 2.0;
/// Search answers are looked at up to this many entries.
const MAX_CANDIDATES: usize = 20;

pub fn user_agent() -> String {
    format!("OrbitOS/{} ({REPO_URL})", env!("CARGO_PKG_VERSION"))
}

/// The track a lookup is for. The text is clipped before it gets here.
#[derive(Clone, PartialEq, Eq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Whole seconds, when the player reports a length.
    pub duration_s: Option<u32>,
}

impl fmt::Debug for Track {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Track(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Get,
    Search,
}

impl Endpoint {
    fn path(self) -> &'static str {
        match self {
            Self::Get => "/api/get",
            Self::Search => "/api/search",
        }
    }
}

/// One request: an endpoint and its query values. The values are the user's listening data, so `Debug` hides
/// them.
#[derive(Clone, PartialEq, Eq)]
pub struct LrclibRequest {
    pub endpoint: Endpoint,
    pub params: Vec<(&'static str, String)>,
}

impl fmt::Debug for LrclibRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LrclibRequest({:?})", self.endpoint)
    }
}

impl LrclibRequest {
    /// The full address. Built from the pinned host and a fixed path; the track values only ever become
    /// percent-encoded query values, never part of the host or path.
    pub fn url(&self) -> Result<Url, url::ParseError> {
        Url::parse_with_params(
            &format!("https://{HOST}{}", self.endpoint.path()),
            self.params
                .iter()
                .map(|(key, value)| (*key, value.as_str())),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    #[error("the lyrics service did not answer in time")]
    Timeout,
    #[error("the lyrics service could not be reached")]
    Network,
    #[error("the lyrics answer was too large")]
    TooLarge,
    #[error("the lyrics answer was not JSON")]
    BadContent,
}

#[async_trait]
pub trait LyricsTransport: Send + Sync {
    async fn get(&self, request: &LrclibRequest) -> Result<RawResponse, TransportError>;
}

/// A lookup that could not finish. The cause is dropped on purpose: it could carry the request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the lyrics service is unavailable")]
pub struct Unavailable;

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Synced(Vec<Line>),
    Plain(String),
    Instrumental,
}

/// The lookup order: exact `get`, then `search` with a cleaned title. `Ok(None)` means nothing usable exists.
pub async fn lookup(
    transport: &dyn LyricsTransport,
    track: &Track,
) -> Result<Option<Found>, Unavailable> {
    if track.title.trim().is_empty() {
        return Ok(None);
    }
    let mut plain_fallback: Option<String> = None;
    if let Some(record) = fetch(transport, &get_request(track)).await? {
        let parsed = Parsed::from_record(&record);
        if parsed.instrumental {
            return Ok(Some(Found::Instrumental));
        }
        if let Some(lines) = parsed.synced {
            return Ok(Some(Found::Synced(lines)));
        }
        plain_fallback = parsed.plain;
    }
    let Some(wanted) = track.duration_s else {
        return Ok(plain_fallback.map(Found::Plain));
    };
    // A failed search keeps the plain lyrics the first request already found.
    let candidates = match fetch(transport, &search_request(track)).await {
        Ok(list) => list,
        Err(_) if plain_fallback.is_some() => None,
        Err(error) => return Err(error),
    };
    let from_search = candidates.and_then(|list| best_candidate(&list, f64::from(wanted)));
    Ok(from_search.or_else(|| plain_fallback.map(Found::Plain)))
}

fn get_request(track: &Track) -> LrclibRequest {
    let mut params = vec![
        ("track_name", track.title.clone()),
        ("artist_name", track.artist.clone()),
    ];
    if !track.album.trim().is_empty() {
        params.push(("album_name", track.album.clone()));
    }
    if let Some(seconds) = track.duration_s {
        params.push(("duration", seconds.to_string()));
    }
    LrclibRequest {
        endpoint: Endpoint::Get,
        params,
    }
}

fn search_request(track: &Track) -> LrclibRequest {
    LrclibRequest {
        endpoint: Endpoint::Search,
        params: vec![
            ("track_name", clean_title(&track.title)),
            ("artist_name", track.artist.clone()),
        ],
    }
}

/// `Ok(None)` for "no such track", `Err` for anything that is not a clean JSON answer.
async fn fetch(
    transport: &dyn LyricsTransport,
    request: &LrclibRequest,
) -> Result<Option<Value>, Unavailable> {
    let response = transport.get(request).await.map_err(|_| Unavailable)?;
    match response.status {
        200 => serde_json::from_slice::<Value>(&response.body)
            .map(Some)
            .map_err(|_| Unavailable),
        400 | 404 => Ok(None),
        // A redirect is refused; a limit or a server error means "try later".
        _ => Err(Unavailable),
    }
}

/// What one LRCLIB record offers.
struct Parsed {
    instrumental: bool,
    synced: Option<Vec<Line>>,
    plain: Option<String>,
}

impl Parsed {
    fn from_record(record: &Value) -> Self {
        let text = |key: &str| record.get(key).and_then(Value::as_str);
        let synced = text("syncedLyrics")
            .map(parse_lrc)
            .filter(|lines| lines.iter().any(|line| !line.text.is_empty()));
        let plain = text("plainLyrics")
            .map(clean_plain)
            .filter(|text| !text.is_empty());
        Self {
            instrumental: record
                .get("instrumental")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            synced,
            plain,
        }
    }
}

/// The best entry of a search answer: within the length tolerance, synced before plain, closest length first.
fn best_candidate(list: &Value, wanted_s: f64) -> Option<Found> {
    let entries = list.as_array()?;
    let mut best_synced: Option<(f64, Vec<Line>)> = None;
    let mut best_plain: Option<(f64, String)> = None;
    let mut instrumental = false;
    for entry in entries.iter().take(MAX_CANDIDATES) {
        let Some(length) = entry.get("duration").and_then(Value::as_f64) else {
            continue;
        };
        let delta = (length - wanted_s).abs();
        if !delta.is_finite() || delta > DURATION_TOLERANCE_S {
            continue;
        }
        let parsed = Parsed::from_record(entry);
        instrumental |= parsed.instrumental;
        if let Some(lines) = parsed.synced {
            if best_synced.as_ref().is_none_or(|(d, _)| delta < *d) {
                best_synced = Some((delta, lines));
            }
        } else if let Some(text) = parsed.plain {
            if best_plain.as_ref().is_none_or(|(d, _)| delta < *d) {
                best_plain = Some((delta, text));
            }
        }
    }
    if let Some((_, lines)) = best_synced {
        return Some(Found::Synced(lines));
    }
    if instrumental {
        return Some(Found::Instrumental);
    }
    best_plain.map(|(_, text)| Found::Plain(text))
}

/// The title for the fallback search: no `[...]` tags, no `(feat. ...)`, no " - Remastered 2011" tail.
pub fn clean_title(title: &str) -> String {
    let mut text = remove_groups(title, '[', ']', |_| true);
    text = remove_groups(&text, '(', ')', |inner| {
        let lower = inner.trim_start().to_lowercase();
        ["feat", "ft.", "ft ", "featuring", "with "]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
    });
    if let Some(at) = text.rfind(" - ") {
        let tail = text[at + 3..].to_lowercase();
        const MARKERS: [&str; 10] = [
            "remaster",
            "live",
            "mono",
            "stereo",
            "version",
            "edit",
            "deluxe",
            "bonus",
            "anniversary",
            "radio",
        ];
        if MARKERS.iter().any(|marker| tail.contains(marker)) {
            text.truncate(at);
        }
    }
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        title.trim().to_owned()
    } else {
        cleaned
    }
}

/// Removes every `open ... close` group whose inside passes `remove_when`. An unclosed group stays.
fn remove_groups(
    text: &str,
    open: char,
    close: char,
    remove_when: impl Fn(&str) -> bool,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(open) {
        let after = &rest[start + open.len_utf8()..];
        match after.find(close) {
            Some(end) if remove_when(&after[..end]) => {
                out.push_str(&rest[..start]);
                rest = &after[end + close.len_utf8()..];
            }
            _ => {
                out.push_str(&rest[..start + open.len_utf8()]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;

    use super::*;

    type Script = Vec<Result<RawResponse, TransportError>>;

    /// Answers from a script and records every request. There is no network anywhere in these tests.
    pub(crate) struct FakeTransport {
        script: Mutex<Script>,
        pub(crate) seen: Mutex<Vec<LrclibRequest>>,
    }

    impl FakeTransport {
        pub(crate) fn new(script: Script) -> Self {
            Self {
                script: Mutex::new(script.into_iter().rev().collect()),
                seen: Mutex::new(Vec::new()),
            }
        }
        pub(crate) fn calls(&self) -> usize {
            self.seen.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl LyricsTransport for FakeTransport {
        async fn get(&self, request: &LrclibRequest) -> Result<RawResponse, TransportError> {
            self.seen.lock().unwrap().push(request.clone());
            self.script
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err(TransportError::Network))
        }
    }

    pub(crate) fn ok(json: &str) -> Result<RawResponse, TransportError> {
        Ok(RawResponse {
            status: 200,
            body: json.as_bytes().to_vec(),
        })
    }

    pub(crate) fn status(code: u16) -> Result<RawResponse, TransportError> {
        Ok(RawResponse {
            status: code,
            body: Vec::new(),
        })
    }

    pub(crate) fn track() -> Track {
        Track {
            title: "Song (feat. Guest) - Remastered 2011".to_owned(),
            artist: "The Band".to_owned(),
            album: "The Album".to_owned(),
            duration_s: Some(200),
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(future)
    }

    pub(crate) const SYNCED: &str = r#"{"instrumental":false,"plainLyrics":"a\nb","syncedLyrics":"[00:01.00]a\n[00:02.00]b","duration":200}"#;

    #[test]
    fn the_exact_request_is_built_from_the_pinned_host_and_the_track() {
        let url = get_request(&track()).url().unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("lrclib.net"));
        assert_eq!(url.path(), "/api/get");
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(
            pairs,
            [
                (
                    "track_name".to_owned(),
                    "Song (feat. Guest) - Remastered 2011".to_owned()
                ),
                ("artist_name".to_owned(), "The Band".to_owned()),
                ("album_name".to_owned(), "The Album".to_owned()),
                ("duration".to_owned(), "200".to_owned()),
            ]
        );
    }

    #[test]
    fn a_hostile_title_cannot_change_the_host_or_the_path() {
        let mut hostile = track();
        hostile.title = "x&a=b#@evil.example/../..".to_owned();
        let url = get_request(&hostile).url().unwrap();
        assert_eq!(url.host_str(), Some("lrclib.net"));
        assert_eq!(url.path(), "/api/get");
        assert!(url.username().is_empty());
        assert!(url.fragment().is_none());
    }

    #[test]
    fn the_user_agent_names_the_app_and_the_repository() {
        let agent = user_agent();
        assert!(agent.starts_with("OrbitOS/"));
        assert!(agent.ends_with(&format!("({REPO_URL})")));
    }

    #[test]
    fn debug_output_never_shows_track_data() {
        assert!(!format!("{:?}", get_request(&track())).contains("Band"));
        assert!(!format!("{:?}", track()).contains("Song"));
    }

    #[test]
    fn an_exact_match_costs_one_request() {
        let fake = FakeTransport::new(vec![ok(SYNCED)]);
        match block_on(lookup(&fake, &track())).unwrap() {
            Some(Found::Synced(lines)) => assert_eq!(lines.len(), 2),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(fake.calls(), 1);
    }

    #[test]
    fn a_404_falls_back_to_search_with_a_cleaned_title() {
        let list = format!("[{SYNCED}]");
        let fake = FakeTransport::new(vec![status(404), ok(&list)]);
        assert!(matches!(
            block_on(lookup(&fake, &track())).unwrap(),
            Some(Found::Synced(_))
        ));
        let seen = fake.seen.lock().unwrap();
        assert_eq!(seen[1].endpoint, Endpoint::Search);
        assert_eq!(
            seen[1].params,
            [
                ("track_name", "Song".to_owned()),
                ("artist_name", "The Band".to_owned())
            ]
        );
    }

    #[test]
    fn a_candidate_with_the_wrong_length_is_rejected() {
        let far = r#"[{"instrumental":false,"syncedLyrics":"[00:01.00]a","duration":210}]"#;
        let fake = FakeTransport::new(vec![status(404), ok(far)]);
        assert_eq!(block_on(lookup(&fake, &track())).unwrap(), None);
        let near = r#"[{"syncedLyrics":"[00:01.00]a","duration":201.5}]"#;
        let fake = FakeTransport::new(vec![status(404), ok(near)]);
        assert!(matches!(
            block_on(lookup(&fake, &track())).unwrap(),
            Some(Found::Synced(_))
        ));
    }

    #[test]
    fn the_closest_synced_candidate_wins_and_synced_beats_plain() {
        let list = r#"[
            {"plainLyrics":"p","duration":200},
            {"syncedLyrics":"[00:01.00]far","duration":201.9},
            {"syncedLyrics":"[00:01.00]near","duration":200.2}
        ]"#;
        let fake = FakeTransport::new(vec![status(404), ok(list)]);
        match block_on(lookup(&fake, &track())).unwrap() {
            Some(Found::Synced(lines)) => assert_eq!(lines[0].text, "near"),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn plain_text_is_the_fallback_and_instrumental_is_reported() {
        let plain = r#"{"instrumental":false,"plainLyrics":"hello\nworld","syncedLyrics":null}"#;
        let fake = FakeTransport::new(vec![ok(plain), ok("[]")]);
        assert_eq!(
            block_on(lookup(&fake, &track())).unwrap(),
            Some(Found::Plain("hello\nworld".to_owned()))
        );
        let instrumental = r#"{"instrumental":true,"plainLyrics":null,"syncedLyrics":null}"#;
        let fake = FakeTransport::new(vec![ok(instrumental)]);
        assert_eq!(
            block_on(lookup(&fake, &track())).unwrap(),
            Some(Found::Instrumental)
        );
        assert_eq!(fake.calls(), 1);
    }

    #[test]
    fn without_a_length_there_is_no_search() {
        let mut no_length = track();
        no_length.duration_s = None;
        let fake = FakeTransport::new(vec![status(404)]);
        assert_eq!(block_on(lookup(&fake, &no_length)).unwrap(), None);
        assert_eq!(fake.calls(), 1);
    }

    #[test]
    fn an_empty_title_makes_no_request() {
        let mut empty = track();
        empty.title = "  ".to_owned();
        let fake = FakeTransport::new(vec![]);
        assert_eq!(block_on(lookup(&fake, &empty)).unwrap(), None);
        assert_eq!(fake.calls(), 0);
    }

    #[test]
    fn failures_all_become_unavailable() {
        let invalid_utf8 = Ok(RawResponse {
            status: 200,
            body: vec![0xff, 0xfe],
        });
        for script in [
            vec![Err(TransportError::Timeout)],
            vec![Err(TransportError::TooLarge)],
            vec![Err(TransportError::BadContent)],
            vec![ok("not json at all")],
            vec![invalid_utf8],
            vec![status(302)],
            vec![status(429)],
            vec![status(503)],
        ] {
            let fake = FakeTransport::new(script);
            assert_eq!(block_on(lookup(&fake, &track())), Err(Unavailable));
        }
    }

    #[test]
    fn a_search_answer_of_the_wrong_shape_is_no_match() {
        let fake = FakeTransport::new(vec![status(404), ok(r#"{"not":"a list"}"#)]);
        assert_eq!(block_on(lookup(&fake, &track())).unwrap(), None);
        let fake = FakeTransport::new(vec![status(404), ok(r#"[1,"two",null,{"duration":"x"}]"#)]);
        assert_eq!(block_on(lookup(&fake, &track())).unwrap(), None);
    }

    #[test]
    fn titles_are_cleaned_for_the_fallback_only() {
        assert_eq!(clean_title("Song (feat. Guest) - Remastered 2011"), "Song");
        assert_eq!(clean_title("Song [Official Video] (ft. X)"), "Song");
        assert_eq!(clean_title("Song - Live at Wembley"), "Song");
        assert_eq!(clean_title("Song (Part 2)"), "Song (Part 2)");
        assert_eq!(clean_title("Rock - Roll"), "Rock - Roll");
        assert_eq!(clean_title("(feat. Only)"), "(feat. Only)");
        assert_eq!(clean_title("Open (bracket"), "Open (bracket");
    }
}

//! IPC commands of the opt-in lyrics feature (UI-8c, ADR-0040).
//!
//! `lyrics_get_for_current` takes only the opaque id of a media session. Rust reads the track from its own
//! latest snapshot, so no title, artist or album travels from the webview to the service. The commands never
//! log track data or lyrics. Turning the feature on or off is an ordinary settings write (`lyricsEnabled`).

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_specta::Event;

use super::events::ShellOpenSettings;
use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::lyrics::{Line, LyricsOutcome, LyricsService, Track};
use crate::media::MediaService;
use crate::shell::island::IslandRuntime;
use crate::shell::window_state::Input;
use crate::shell::Shell;

/// Longest session id the island may send back. Real ids are an app id, far shorter.
const MAX_SESSION_ID_CHARS: usize = 256;

fn lyrics_service<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<LyricsService>> {
    app.try_state::<Arc<LyricsService>>()
        .map(|state| Arc::clone(&state))
}

/// One timed line on the wire.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LyricLine {
    pub time_ms: u32,
    pub text: String,
}

/// What the Music tab gets. Refusals are values so the tab can show a calm message for each.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LyricsResult {
    Synced { lines: Vec<LyricLine> },
    Plain { text: String },
    Instrumental,
    NotFound,
    Offline,
    Disabled,
    Superseded,
}

// Printing a result must not print lyrics.
impl std::fmt::Debug for LyricsResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Synced { .. } => "Synced",
            Self::Plain { .. } => "Plain",
            Self::Instrumental => "Instrumental",
            Self::NotFound => "NotFound",
            Self::Offline => "Offline",
            Self::Disabled => "Disabled",
            Self::Superseded => "Superseded",
        })
    }
}

impl From<LyricsOutcome> for LyricsResult {
    fn from(outcome: LyricsOutcome) -> Self {
        match outcome {
            LyricsOutcome::Synced(lines) => Self::Synced {
                lines: lines.into_iter().map(wire_line).collect(),
            },
            LyricsOutcome::Plain(text) => Self::Plain { text },
            LyricsOutcome::Instrumental => Self::Instrumental,
            LyricsOutcome::NotFound => Self::NotFound,
            LyricsOutcome::Offline => Self::Offline,
            LyricsOutcome::Disabled => Self::Disabled,
            LyricsOutcome::Superseded => Self::Superseded,
        }
    }
}

fn wire_line(line: Line) -> LyricLine {
    LyricLine {
        time_ms: line.time_ms,
        text: line.text,
    }
}

/// The lyrics of the track in one media session. Nothing is sent over the network unless the setting is on.
#[tauri::command]
pub async fn lyrics_get_for_current<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    session_id: String,
) -> Result<LyricsResult, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if session_id.is_empty() || session_id.chars().count() > MAX_SESSION_ID_CHARS {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let Some(lyrics) = lyrics_service(&app) else {
        return Ok(LyricsResult::Disabled);
    };
    if !lyrics.is_enabled() {
        return Ok(LyricsResult::Disabled);
    }
    let Some(media) = app.try_state::<Arc<MediaService>>() else {
        return Ok(LyricsResult::Superseded);
    };
    let Some(session) = media.session(&session_id) else {
        return Ok(LyricsResult::Superseded);
    };
    let track = Track {
        title: session.title,
        artist: session.artist,
        album: session.album,
        duration_s: session.duration_ms.map(|ms| (ms + 500) / 1000),
    };
    Ok(lyrics.lyrics_for(track).await.into())
}

/// Empties the in-memory lyrics cache (the Clear button in Settings).
#[tauri::command]
pub async fn lyrics_clear_cache<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    if let Some(lyrics) = lyrics_service(&app) {
        lyrics.clear();
    }
    Ok(())
}

/// Opens the LRCLIB home page in the default browser (the attribution link). The address is fixed in Rust.
#[tauri::command]
pub async fn lyrics_open_source<R: Runtime>(caller: WebviewWindow<R>) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if crate::lyrics::link::open_source_page() {
        Ok(())
    } else {
        Err(IpcErrorCode::ProviderFailed.into())
    }
}

/// Opens Settings at the lyrics card in the main window (the "Show lyrics" button of the Music tab).
#[tauri::command]
pub async fn shell_open_settings_lyrics<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    shell: State<'_, Arc<Shell>>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
        island.collapse();
    }
    shell.input(Input::Raise);
    let _ = ShellOpenSettings {
        section: "settings-lyrics".to_owned(),
    }
    .emit(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_print_no_lyrics() {
        let result = LyricsResult::from(LyricsOutcome::Plain("secret words".to_owned()));
        assert!(!format!("{result:?}").contains("secret"));
    }

    #[test]
    fn a_synced_outcome_keeps_every_line_on_the_wire() {
        let lines = vec![
            Line {
                time_ms: 1_000,
                text: "a".to_owned(),
            },
            Line {
                time_ms: 2_000,
                text: String::new(),
            },
        ];
        match LyricsResult::from(LyricsOutcome::Synced(lines)) {
            LyricsResult::Synced { lines } => {
                assert_eq!(lines.len(), 2);
                assert_eq!(lines[1].time_ms, 2_000);
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

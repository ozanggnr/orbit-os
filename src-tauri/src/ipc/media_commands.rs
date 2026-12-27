//! IPC commands of the island's Music tab (ADR-0035). Only the island window may call them. The tab subscribes
//! when it is shown and unsubscribes when it goes away; track data then arrives in the `media:changed` event.
//! No command returns or logs track data, and none takes anything but an opaque session id and a command name.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::media::{MediaCommand, MediaError, MediaService, MediaStatus};

/// Longest session id the island may send back. Real ids are an app id, far shorter.
const MAX_SESSION_ID_CHARS: usize = 256;

fn media<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<MediaService>> {
    app.try_state::<Arc<MediaService>>()
        .map(|state| Arc::clone(&state))
}

fn failed(error: MediaError) -> IpcError {
    match error {
        MediaError::NoSession => IpcErrorCode::NotFound.into(),
        MediaError::Unavailable | MediaError::Refused => IpcErrorCode::ProviderFailed.into(),
    }
}

/// Starts watching the media sessions. The first snapshot follows as an event.
#[tauri::command]
pub async fn media_subscribe<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<MediaStatus, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let Some(media) = media(&app) else {
        return Ok(MediaStatus { available: false });
    };
    tokio::task::spawn_blocking(move || media.subscribe())
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?
        .or_else(|error| match error {
            MediaError::Unavailable => Ok(MediaStatus { available: false }),
            other => Err(failed(other)),
        })
}

/// Stops watching and lets go of everything that was read.
#[tauri::command]
pub async fn media_unsubscribe<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(media) = media(&app) {
        tokio::task::spawn_blocking(move || media.unsubscribe())
            .await
            .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?;
    }
    Ok(())
}

/// Play or pause, next, previous, on one session that the last snapshot listed.
#[tauri::command]
pub async fn media_command<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    session_id: String,
    command: MediaCommand,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if session_id.is_empty() || session_id.chars().count() > MAX_SESSION_ID_CHARS {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let media = media(&app).ok_or(IpcErrorCode::NotFound)?;
    tokio::task::spawn_blocking(move || media.command(&session_id, command))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?
        .map_err(failed)
}

//! Validated IPC commands for Google OAuth, Calendar, and Tasks (M9, ADR-0027).
//!
//! No command accepts or returns tokens, secrets, authorization codes, paths, or raw URLs.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_specta::Event;

use super::events::ShellOpenSettings;
use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::google::state::{GoogleAccountState, GoogleDataSnapshot, GoogleStatusSnapshot};
use crate::google::GoogleService;
use crate::shell::island::IslandRuntime;
use crate::shell::window_state::Input;
use crate::shell::Shell;

type GoogleState<'a> = State<'a, Arc<GoogleService>>;

#[tauri::command]
pub async fn google_status(google: GoogleState<'_>) -> Result<GoogleStatusSnapshot, IpcError> {
    Ok(google.status())
}

#[tauri::command]
pub async fn google_data(google: GoogleState<'_>) -> Result<GoogleDataSnapshot, IpcError> {
    Ok(google.data())
}

#[tauri::command]
pub async fn google_connect_start<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    if google.status().state == GoogleAccountState::NotConfigured {
        return Err(IpcErrorCode::PermissionDenied.into());
    }
    google
        .connect_start()
        .await
        .map_err(|_| IpcErrorCode::ProviderFailed.into())
}

#[tauri::command]
pub async fn google_connect_cancel<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    Ok(google.connect_cancel())
}

#[tauri::command]
pub async fn google_disconnect<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    Ok(google.disconnect().await)
}

#[tauri::command]
pub async fn google_refresh_now(google: GoogleState<'_>) -> Result<GoogleStatusSnapshot, IpcError> {
    Ok(google.refresh_now(true).await)
}

#[tauri::command]
pub async fn google_set_calendars<R: Runtime>(
    caller: WebviewWindow<R>,
    google: GoogleState<'_>,
    calendar_ids: Vec<String>,
    show_declined: bool,
) -> Result<GoogleStatusSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    google
        .set_calendars(calendar_ids, show_declined)
        .await
        .map_err(|_| IpcErrorCode::InvalidInput.into())
}

/// Opens Settings -> Accounts in the main window (used by Island Agenda empty state).
#[tauri::command]
pub async fn shell_open_settings_accounts<R: Runtime>(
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
        section: "settings-accounts".to_owned(),
    }
    .emit(&app);
    Ok(())
}

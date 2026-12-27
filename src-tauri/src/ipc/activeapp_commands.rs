//! IPC command of the island's active-app pill (ADR-0035). Island window only. Returns the app name and icon key
//! only when the owner turned the pill on; never a window title.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::activeapp::{ActiveApp, ActiveAppService};

/// Icon keys are 16 hex digits; anything longer is refused before it is looked at.
const MAX_KEY_LEN: usize = 16;

/// The app in front now, or `None` (setting off, Orbit itself, a fullscreen app, nothing known yet).
#[tauri::command]
pub async fn active_app_get<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<Option<ActiveApp>, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    Ok(app
        .try_state::<Arc<ActiveAppService>>()
        .and_then(|service| service.current()))
}

/// The PNG of the app icon on show. Any other key is refused, so this can not read other icons.
#[tauri::command]
pub async fn active_app_icon<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    key: String,
) -> Result<Vec<u8>, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if key.len() > MAX_KEY_LEN {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let service = app
        .try_state::<Arc<ActiveAppService>>()
        .map(|state| Arc::clone(&state));
    let icon = tauri::async_runtime::spawn_blocking(move || service.and_then(|s| s.icon(&key)))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?;
    icon.ok_or_else(|| IpcErrorCode::NotFound.into())
}

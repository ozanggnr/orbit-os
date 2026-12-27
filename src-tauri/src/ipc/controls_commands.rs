//! IPC commands of the island's Quick Controls tab (ADR-0035). Only the island window may call them: the
//! capability file lists them for `island` alone, and each command repeats the check with the window guard.
//!
//! No command takes a path, a URI or a window id from the frontend. Power actions are a closed enum, the
//! launchers are a closed enum, and a confirmation token is opaque. If the system backend is not managed (a
//! test app) every command answers "unavailable" instead of touching anything.

use std::sync::Arc;
use std::time::Instant;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::controls::{
    ControlsError, ControlsStatus, LaunchTarget, PowerAction, PowerOutcome, PowerSupport,
    SystemControls,
};

fn controls<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<SystemControls>> {
    app.try_state::<Arc<SystemControls>>()
        .map(|state| Arc::clone(&state))
}

fn failed(error: ControlsError) -> IpcError {
    match error {
        ControlsError::Unavailable | ControlsError::Refused => IpcErrorCode::ProviderFailed.into(),
    }
}

/// Reads what the system offers and the current volume. The island calls it while the Controls tab is visible.
#[tauri::command]
pub async fn controls_status<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<ControlsStatus, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let Some(controls) = controls(&app) else {
        return Ok(ControlsStatus {
            power: PowerSupport::Unsupported,
            volume: None,
            launchers: false,
        });
    };
    // Core Audio answers from its own thread; keep the blocking wait off the async runtime.
    tokio::task::spawn_blocking(move || controls.status())
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))
}

/// Sets the volume of the default speaker, 0 to 100. The island sends it from user input only.
#[tauri::command]
pub async fn volume_set<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    level: u8,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if level > 100 {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let controls = controls(&app).ok_or(IpcErrorCode::ProviderFailed)?;
    tokio::task::spawn_blocking(move || controls.set_volume(level))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?
        .map_err(failed)
}

#[tauri::command]
pub async fn volume_set_muted<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    muted: bool,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let controls = controls(&app).ok_or(IpcErrorCode::ProviderFailed)?;
    tokio::task::spawn_blocking(move || controls.set_muted(muted))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?
        .map_err(failed)
}

/// First step of a power action. Lock and sleep run here; sign out, restart and shut down return a token.
#[tauri::command]
pub async fn power_request<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    action: PowerAction,
) -> Result<PowerOutcome, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let Some(controls) = controls(&app) else {
        return Ok(PowerOutcome::Unavailable);
    };
    let window = caller.label().to_owned();
    tokio::task::spawn_blocking(move || controls.request_power(action, &window, Instant::now()))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))
}

/// Second step: the token from `power_request`, from the same window, within five seconds, once.
#[tauri::command]
pub async fn power_confirm<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    token: String,
) -> Result<PowerOutcome, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let Some(controls) = controls(&app) else {
        return Ok(PowerOutcome::Unavailable);
    };
    let window = caller.label().to_owned();
    tokio::task::spawn_blocking(move || controls.confirm_power(&token, &window, Instant::now()))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))
}

/// Drops an open confirmation (the user pressed Cancel or Esc, or left the tab).
#[tauri::command]
pub async fn power_cancel<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(controls) = controls(&app) {
        controls.cancel_power();
    }
    Ok(())
}

/// Opens one of the two fixed system launchers (screen snip, system settings).
#[tauri::command]
pub async fn system_launch<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    target: LaunchTarget,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let controls = controls(&app).ok_or(IpcErrorCode::ProviderFailed)?;
    controls.launch(target).map_err(failed)
}

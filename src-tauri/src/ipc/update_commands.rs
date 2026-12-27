//! Update commands (M11, ADR-0033). Main window only: the island and the dock never see them. The frontend
//! asks, Rust decides: it checks, downloads and verifies; the only thing the owner can trigger is the install
//! of bytes that already passed the signature check.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::update::runtime::{UpdateRuntime, UpdateSnapshot};

fn runtime<R: Runtime>(app: &AppHandle<R>) -> Result<Arc<UpdateRuntime>, IpcError> {
    app.try_state::<Arc<UpdateRuntime>>()
        .map(|state| Arc::clone(&state))
        .ok_or_else(|| IpcErrorCode::NotFound.into())
}

/// The current status of updates.
#[tauri::command]
pub async fn update_status<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<UpdateSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    Ok(runtime(&app)?.snapshot())
}

/// "Check now". Returns at once; the result arrives as `update:status`.
#[tauri::command]
pub async fn update_check<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let updates = runtime(&app)?;
    tauri::async_runtime::spawn(async move { updates.check(true).await });
    Ok(())
}

/// "Restart to update": installs the downloaded, verified build and restarts.
#[tauri::command]
pub async fn update_install<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    runtime(&app)?
        .install_and_restart()
        .map_err(|_| IpcErrorCode::NotFound.into())
}

/// Opens the releases page of the previous version (after a blocked update). The address is fixed in Rust.
#[tauri::command]
pub async fn update_open_previous_release<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    if runtime(&app)?.open_releases_page() {
        Ok(())
    } else {
        Err(IpcErrorCode::NotFound.into())
    }
}

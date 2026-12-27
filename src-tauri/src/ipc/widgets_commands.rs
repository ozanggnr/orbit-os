//! IPC command of the island's Widgets tab (ADR-0035). Island window only. The tab asks once a second while it
//! is visible; each call is one fresh read of system counters. No file, process or window names are involved.

use std::sync::Arc;
use std::time::Instant;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::widgets::{WidgetStats, WidgetsSampler};

/// Reads CPU, memory, disk, uptime and battery now.
#[tauri::command]
pub async fn widgets_sample<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<WidgetStats, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let Some(sampler) = app
        .try_state::<Arc<WidgetsSampler>>()
        .map(|state| Arc::clone(&state))
    else {
        return Ok(WidgetStats::unavailable());
    };
    tokio::task::spawn_blocking(move || sampler.sample(Instant::now()))
        .await
        .map_err(|_| IpcError::from(IpcErrorCode::ProviderFailed))?
        .map_err(|_| IpcErrorCode::ProviderFailed.into())
}

/// Forgets the CPU baseline when the tab goes away, so the next visit starts fresh.
#[tauri::command]
pub async fn widgets_reset<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(sampler) = app.try_state::<Arc<WidgetsSampler>>() {
        sampler.reset();
    }
    Ok(())
}

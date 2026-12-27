//! Least-privilege IPC commands for the UI-4 bottom dock window (`capabilities/dock.json`, ADR-0026).
//! Every command validates input in Rust; raw HWNDs and filesystem paths never cross the boundary.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};

use super::guard;
use super::types::{IpcError, IpcErrorCode};
use crate::core::Core;
use crate::shell::dock::{DockRuntime, DockSnapshot};
use crate::store::dock_pins::is_valid_pin_key;

type CoreState<'a> = State<'a, Arc<Core>>;

fn is_valid_opaque_window_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("win:") else {
        return false;
    };
    let Some((gen_part, idx_part)) = rest.split_once('-') else {
        return false;
    };
    !gen_part.is_empty()
        && !idx_part.is_empty()
        && gen_part.bytes().all(|b| b.is_ascii_digit())
        && idx_part.bytes().all(|b| b.is_ascii_digit())
}

/// Returns the current dock snapshot (pinned + running app groups + optional battery).
#[tauri::command]
pub async fn dock_snapshot<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<DockSnapshot, IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    Ok(app
        .try_state::<Arc<DockRuntime>>()
        .map(|dock| dock.snapshot())
        .unwrap_or_default())
}

/// Focuses a revalidated window by its opaque snapshot ID (`win:<gen>-<idx>`).
#[tauri::command]
pub async fn dock_focus_window<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    window_id: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_opaque_window_id(&window_id) {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let Some(dock) = app.try_state::<Arc<DockRuntime>>() else {
        return Err(IpcErrorCode::NotFound.into());
    };
    dock.focus_window(&window_id)
        .map_err(|_| IpcErrorCode::NotFound.into())
}

/// Sends a graceful `WM_CLOSE` to a revalidated window by its opaque snapshot ID.
#[tauri::command]
pub async fn dock_close_window<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    window_id: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_opaque_window_id(&window_id) {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let Some(dock) = app.try_state::<Arc<DockRuntime>>() else {
        return Err(IpcErrorCode::NotFound.into());
    };
    dock.close_window(&window_id)
        .map_err(|_| IpcErrorCode::NotFound.into())
}

/// Sends a graceful `WM_CLOSE` to every revalidated window in an app group.
#[tauri::command]
pub async fn dock_close_app<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    group_key: String,
) -> Result<u32, IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_pin_key(&group_key) {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let Some(dock) = app.try_state::<Arc<DockRuntime>>() else {
        return Err(IpcErrorCode::NotFound.into());
    };
    dock.close_app(&group_key)
        .map_err(|_| IpcErrorCode::NotFound.into())
}

/// Launches an apps-provider dock item through the validated provider path (records Orbit usage).
#[tauri::command]
pub async fn dock_launch<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    group_key: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_pin_key(&group_key) || !group_key.starts_with("apps:") {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let Some(dock) = app.try_state::<Arc<DockRuntime>>() else {
        return Err(IpcErrorCode::NotFound.into());
    };
    dock.launch_app(&group_key)?;
    Ok(())
}

/// Pins an app group to the bottom dock (`dock_pins` table).
#[tauri::command]
pub async fn dock_pin<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    group_key: String,
) -> Result<DockSnapshot, IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_pin_key(&group_key) {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        return Ok(dock.pin(&group_key)?);
    }
    core.dock_pin(&group_key)?;
    Ok(DockSnapshot::default())
}

/// Unpins an app group from the bottom dock (`dock_pins` table).
#[tauri::command]
pub async fn dock_unpin<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    group_key: String,
) -> Result<DockSnapshot, IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !is_valid_pin_key(&group_key) {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        return Ok(dock.unpin(&group_key)?);
    }
    core.dock_unpin(&group_key)?;
    Ok(DockSnapshot::default())
}

/// Reorders pinned dock items (`dock_pins` table).
#[tauri::command]
pub async fn dock_reorder<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    keys: Vec<String>,
) -> Result<DockSnapshot, IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        return Ok(dock.reorder(&keys)?);
    }
    core.dock_reorder(&keys)?;
    Ok(DockSnapshot::default())
}

/// Updates Rust hit-test / hold-open state while a window-list card is open or a drag is active.
#[tauri::command]
pub async fn dock_set_interaction<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    card_open: bool,
    dragging: bool,
    content_width_dip: f64,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if !content_width_dip.is_finite() || content_width_dip <= 0.0 || content_width_dip > 4096.0 {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        dock.set_interaction(card_open, dragging, content_width_dip);
    }
    Ok(())
}

/// Temporarily activates the dock for keyboard navigation; focus returns on `dock_blur_input`.
#[tauri::command]
pub async fn dock_focus_input<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        dock.focus_input();
    }
    Ok(())
}

/// Restores non-activating mode on the dock and returns focus to the previously focused app.
#[tauri::command]
pub async fn dock_blur_input<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::DOCK])?;
    if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
        dock.blur_input();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_window_ids_reject_raw_handles_paths_and_spoofed_formats() {
        assert!(is_valid_opaque_window_id("win:1-0"));
        assert!(is_valid_opaque_window_id("win:42-12"));
        for bad in [
            "",
            "0x1234",
            "12345",
            "win:",
            "win:1-",
            "win:-1",
            "win:abc-0",
            "win:1-0;rm",
            r"C:\Windows\notepad.exe",
        ] {
            assert!(!is_valid_opaque_window_id(bad), "expected reject for {bad}");
        }
    }
}

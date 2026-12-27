//! Glue between the dock's WinEvent watcher and the island's active-app pill (UI-3b, ADR-0035).
//!
//! There is no second hook thread: the dock's existing watcher callback raises one extra flag when the owner
//! turned the pill on, and the dock's observer loop calls `on_tick`. With the pill off, `on_tick` is one
//! atomic read.

use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use super::platform_dock;
use crate::activeapp::ActiveAppService;
use crate::ipc::events::ActiveAppChanged;

fn service(app: &AppHandle) -> Option<Arc<ActiveAppService>> {
    app.try_state::<Arc<ActiveAppService>>()
        .map(|state| Arc::clone(&state))
}

fn publish(app: &AppHandle, value: Option<crate::activeapp::ActiveApp>) {
    let _ = ActiveAppChanged(value).emit_to(app, "island");
}

/// Called from the dock observer loop on every tick.
pub fn on_tick(app: &AppHandle) {
    if !platform_dock::take_foreground_dirty() {
        return;
    }
    let Some(service) = service(app) else { return };
    if let Some(change) = service.update(platform_dock::foreground_app().as_ref()) {
        publish(app, change);
    }
}

/// Called when the setting changes, and once at start.
pub fn apply_setting(app: &AppHandle, enabled: bool) {
    let Some(service) = service(app) else { return };
    let changed = service.set_enabled(enabled);
    platform_dock::set_active_app_wanted(enabled);
    if !changed {
        return;
    }
    if enabled {
        if let Some(change) = service.update(platform_dock::foreground_app().as_ref()) {
            publish(app, change);
        }
    } else {
        publish(app, None);
    }
}

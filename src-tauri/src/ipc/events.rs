//! Push events. Tauri event names cannot contain dots, so `planets.changed` is `planets:changed`.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;

use crate::core::{Core, CoreEvent, EventSink};
use crate::google::state::{GoogleDataSnapshot, GoogleStatusSnapshot};
use crate::google::GoogleEventSink;
use crate::media::MediaSnapshot;
use crate::providers::{ProviderId, ProviderStatusEntry};
use crate::shell::dock::{DockRuntime, DockSnapshot, DockStatePayload};
use crate::shell::island::IslandStatePayload;
use crate::shell::ShellStatus;
use crate::store::settings::SettingsSnapshot;
use crate::update::runtime::UpdateSnapshot;

/// The planet list changed; call `planets_list` again.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "planets:changed")]
#[serde(rename_all = "camelCase")]
pub struct PlanetsChanged {
    pub provider_ids: Vec<ProviderId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "provider:status")]
pub struct ProviderStatusChanged(pub ProviderStatusEntry);

/// The window state, safe mode, autostart or the hotkey conflicts changed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "shell:state")]
pub struct ShellStateChanged(pub ShellStatus);

/// A setting changed (from Settings UI or tray); subscribers update without polling.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "settings:changed")]
pub struct SettingsChanged(pub SettingsSnapshot);

/// Top island visibility, hover-expansion, and input-focus state (UI-3, ADR-0025).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "island:state")]
pub struct IslandStateChanged(pub IslandStatePayload);

/// The media sessions changed while the island's Music tab is watching. Carries track data, so it goes to the
/// island window only and is never logged.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "media:changed")]
pub struct MediaChanged(pub MediaSnapshot);

/// The app in front changed. Island window only. `None` hides the app part of the pill. Carries a display name and
/// an icon key, never a window title.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "activeapp:changed")]
pub struct ActiveAppChanged(pub Option<crate::activeapp::ActiveApp>);

/// Local notes changed; subscribers call `notes_list`.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "notes:changed")]
pub struct NotesChanged;

/// Local todos changed; subscribers call `todos_list`.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "todos:changed")]
pub struct TodosChanged;

/// The update status changed (checking, downloading, ready, offline, blocked).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "update:status")]
pub struct UpdateStatusChanged(pub UpdateSnapshot);

/// Bottom dock visibility and focus state (UI-4, ADR-0026).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "dock:state")]
pub struct DockStateChanged(pub DockStatePayload);

/// Bottom dock items and battery snapshot pushed on change (never polled from frontend).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "dock:snapshot")]
pub struct DockSnapshotChanged(pub DockSnapshot);

/// Google account state, calendars, or sync error changed (M9, ADR-0027).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "google_status_changed")]
pub struct GoogleStatusChanged(pub GoogleStatusSnapshot);

/// Google Calendar events or Google Tasks data changed (M9, ADR-0027).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "google_data_changed")]
pub struct GoogleDataChanged(pub GoogleDataSnapshot);

/// Requests the main window to open Settings scrolled to a specific section id.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "shell:open_settings")]
#[serde(rename_all = "camelCase")]
pub struct ShellOpenSettings {
    pub section: String,
}

/// An island or dock window failed too often and is off until the next start.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "shell:window_disabled")]
#[serde(rename_all = "camelCase")]
pub struct AuxWindowDisabled {
    /// "island" or "dock".
    pub window: String,
}

pub struct TauriGoogleEvents<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> GoogleEventSink for TauriGoogleEvents<R> {
    fn status_changed(&self, status: GoogleStatusSnapshot) {
        let _ = GoogleStatusChanged(status).emit(&self.0);
    }

    fn data_changed(&self, data: GoogleDataSnapshot) {
        let _ = GoogleDataChanged(data).emit(&self.0);
    }

    fn planets_changed(&self) {
        if let Some(core) = self.0.try_state::<Arc<Core>>() {
            let core = Arc::clone(&core);
            tauri::async_runtime::spawn(async move {
                let _ = core.refresh(&ProviderId::from("calendar")).await;
                let _ = core.refresh(&ProviderId::from("tasks")).await;
            });
        }
    }
}

pub struct TauriEvents<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> EventSink for TauriEvents<R> {
    fn send(&self, event: CoreEvent) {
        // An event can get lost: before the webview listens, and while it closes. The frontend
        // therefore subscribes first and lists planets and statuses after that (src/ipc/client.ts).
        let _ = match event {
            CoreEvent::PlanetsChanged(provider_ids) => {
                if provider_ids.iter().any(|id| id.as_str() == "apps") {
                    if let Some(dock) = self.0.try_state::<Arc<DockRuntime>>() {
                        // EventSink::send must never call back into Core synchronously (registry lock is held).
                        let dock = Arc::clone(&dock);
                        tauri::async_runtime::spawn_blocking(move || {
                            dock.refresh_snapshot(true);
                        });
                    }
                }
                PlanetsChanged { provider_ids }.emit(&self.0)
            }
            CoreEvent::ProviderStatus(entry) => ProviderStatusChanged(entry).emit(&self.0),
        };
    }
}

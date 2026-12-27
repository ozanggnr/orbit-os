//! Commands (the project plan §1.1 rule 6). Tauri maps `planets.list` and friends to snake_case names.

use std::sync::Arc;

use tauri::{AppHandle, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;

use super::events::{NotesChanged, SettingsChanged, TodosChanged};
use super::guard;
use super::types::{ActivationResult, IpcError, IpcErrorCode, PlanetAction, PlanetsSnapshot};
use crate::core::{Core, CoreError, HiddenPlanet, ProviderSettings};
use crate::providers::{ActionId, PathKind, PlanetId, ProviderId, ProviderStatusEntry};
use crate::shell::dock::DockRuntime;
use crate::shell::island::IslandRuntime;
use crate::shell::window_state::Input;
use crate::shell::{Shell, ShellStatus};
use crate::store::notes::Note;
use crate::store::settings::{SettingChange, SettingsSnapshot};
use crate::store::todos::TodoItem;

type CoreState<'a> = State<'a, Arc<Core>>;
type ShellState<'a> = State<'a, Arc<Shell>>;

/// Listed planets with their pins. Never waits for a provider.
#[tauri::command]
pub async fn planets_list(core: CoreState<'_>) -> Result<PlanetsSnapshot, IpcError> {
    Ok(core.list_planets()?.into())
}

/// Runs an action of a listed planet. Without `action_id`, its primary action.
#[tauri::command]
pub async fn planet_activate<R: Runtime>(
    caller: WebviewWindow<R>,
    core: CoreState<'_>,
    shell: ShellState<'_>,
    planet_id: PlanetId,
    action_id: Option<ActionId>,
) -> Result<ActivationResult, IpcError> {
    guard::require(&caller, &[guard::MAIN, guard::ISLAND])?;
    let activation = core.activate(&planet_id, action_id).await?;
    refresh_in_background(&core, activation.refresh.clone());
    shell.input(Input::Activated);
    Ok((&activation).into())
}

/// The actions of a listed planet. The frontend sends ids only, never paths or arguments.
#[tauri::command]
pub async fn planet_actions(
    core: CoreState<'_>,
    planet_id: PlanetId,
) -> Result<Vec<PlanetAction>, IpcError> {
    let actions = core.actions(&planet_id).await?;
    Ok(actions
        .into_iter()
        .map(|(id, title)| PlanetAction { id, title })
        .collect())
}

/// Pins a planet to a specific slot on its orbit.
#[tauri::command]
pub async fn planet_pin(
    core: CoreState<'_>,
    planet_id: PlanetId,
    orbit: String,
    slot: u8,
) -> Result<(), IpcError> {
    core.pin_planet(&planet_id, &orbit, slot)?;
    Ok(())
}

/// Removes a planet's pinned slot.
#[tauri::command]
pub async fn planet_unpin(core: CoreState<'_>, planet_id: PlanetId) -> Result<(), IpcError> {
    core.unpin_planet(&planet_id)?;
    Ok(())
}

/// Hides a planet from the orbit.
#[tauri::command]
pub async fn planet_hide(
    core: CoreState<'_>,
    planet_id: PlanetId,
    orbit: String,
) -> Result<(), IpcError> {
    core.hide_planet(&planet_id, &orbit)?;
    Ok(())
}

/// Unhides a previously hidden planet.
#[tauri::command]
pub async fn planet_unhide(core: CoreState<'_>, planet_id: PlanetId) -> Result<(), IpcError> {
    core.unhide_planet(&planet_id)?;
    Ok(())
}

/// Lists all hidden planets so Settings can unhide them.
#[tauri::command]
pub async fn planets_hidden(core: CoreState<'_>) -> Result<Vec<HiddenPlanet>, IpcError> {
    Ok(core.hidden_planets()?)
}

/// Marks an apps-provider planet as a Favorite.
#[tauri::command]
pub async fn planet_favorite(core: CoreState<'_>, planet_id: PlanetId) -> Result<(), IpcError> {
    core.favorite_planet(&planet_id)?;
    Ok(())
}

/// Removes an apps-provider planet from Favorites.
#[tauri::command]
pub async fn planet_unfavorite(core: CoreState<'_>, planet_id: PlanetId) -> Result<(), IpcError> {
    core.unfavorite_planet(&planet_id)?;
    Ok(())
}

/// Replaces the Favorites set (used by the first-run app picker).
#[tauri::command]
pub async fn orbit_set_favorites(
    core: CoreState<'_>,
    planet_ids: Vec<PlanetId>,
) -> Result<(), IpcError> {
    core.set_favorite_planets(&planet_ids)?;
    Ok(())
}

/// Clears all auto-added apps and launch history while keeping Favorites intact.
#[tauri::command]
pub async fn orbit_reset_auto_apps(core: CoreState<'_>) -> Result<(), IpcError> {
    core.reset_auto_apps()?;
    Ok(())
}

/// Clears the one-time "new" indicator on a newly auto-added app after first hover.
#[tauri::command]
pub async fn planet_mark_seen(core: CoreState<'_>, planet_id: PlanetId) -> Result<(), IpcError> {
    core.mark_planet_seen(&planet_id)?;
    Ok(())
}

/// The PNG of an app icon, by the key of the planet's icon.
#[tauri::command]
pub async fn icon_get(core: CoreState<'_>, key: String) -> Result<Vec<u8>, IpcError> {
    let core = Arc::clone(&core);
    let icon = tauri::async_runtime::spawn_blocking(move || core.icon(&key)).await;
    match icon {
        Ok(Ok(bytes)) => Ok(bytes.to_vec()),
        _ => Err(IpcErrorCode::NotFound.into()),
    }
}

#[tauri::command]
pub async fn providers_list(core: CoreState<'_>) -> Result<Vec<ProviderSettings>, IpcError> {
    Ok(core.provider_settings()?)
}

#[tauri::command]
pub async fn provider_set_enabled<R: Runtime>(
    caller: WebviewWindow<R>,
    core: CoreState<'_>,
    provider_id: ProviderId,
    enabled: bool,
) -> Result<Vec<ProviderSettings>, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let refresh = core.set_provider_enabled(&provider_id, enabled)?;
    refresh_in_background(&core, refresh);
    Ok(core.provider_settings()?)
}

/// Opens a native OS folder picker from Rust and stores the chosen folder. The page never supplies a path.
#[tauri::command]
pub async fn provider_pick_folder<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    provider_id: ProviderId,
) -> Result<Vec<ProviderSettings>, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    if core.provider_path_kind(&provider_id)? != PathKind::Folders {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let picked =
        tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder())
            .await
            .map_err(|_| IpcErrorCode::Storage)?;
    let Some(file_path) = picked else {
        return Ok(core.provider_settings()?);
    };
    let path = file_path
        .into_path()
        .map_err(|_| IpcErrorCode::InvalidInput)?;
    let refresh = core.add_provider_path(&provider_id, &path)?;
    refresh_in_background(&core, refresh);
    Ok(core.provider_settings()?)
}

/// Opens a native OS file picker (`.json`) from Rust and stores the chosen file. The page never supplies a path.
#[tauri::command]
pub async fn provider_pick_file<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    provider_id: ProviderId,
) -> Result<Vec<ProviderSettings>, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    if core.provider_path_kind(&provider_id)? != PathKind::JsonFile {
        return Err(IpcErrorCode::InvalidInput.into());
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .add_filter("JSON", &["json"])
            .blocking_pick_file()
    })
    .await
    .map_err(|_| IpcErrorCode::Storage)?;
    let Some(file_path) = picked else {
        return Ok(core.provider_settings()?);
    };
    let path = file_path
        .into_path()
        .map_err(|_| IpcErrorCode::InvalidInput)?;
    let refresh = core.add_provider_path(&provider_id, &path)?;
    refresh_in_background(&core, refresh);
    Ok(core.provider_settings()?)
}

/// Removes a configured provider folder or resets a custom file by index.
#[tauri::command]
pub async fn provider_remove_path<R: Runtime>(
    caller: WebviewWindow<R>,
    core: CoreState<'_>,
    provider_id: ProviderId,
    index: u32,
) -> Result<Vec<ProviderSettings>, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let refresh = core.remove_provider_path(&provider_id, index as usize)?;
    refresh_in_background(&core, refresh);
    Ok(core.provider_settings()?)
}

#[tauri::command]
pub async fn settings_get(core: CoreState<'_>) -> Result<SettingsSnapshot, IpcError> {
    Ok(core.settings()?)
}

#[tauri::command]
pub async fn settings_set<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    shell: ShellState<'_>,
    change: SettingChange,
) -> Result<SettingsSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let snapshot = apply_setting(&core, &shell, &change)?;
    if let SettingChange::IslandEnabled(enabled) = change {
        if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
            island.set_enabled(enabled);
        }
    }
    if let SettingChange::LyricsEnabled(enabled) = change {
        if let Some(lyrics) = app.try_state::<Arc<crate::lyrics::LyricsService>>() {
            lyrics.set_enabled(enabled);
        }
    }
    if matches!(
        change,
        SettingChange::DockEnabled(_)
            | SettingChange::DockVisibility(_)
            | SettingChange::DockShowRunning(_)
            | SettingChange::DockShowBattery(_)
            | SettingChange::DockPins(_)
            | SettingChange::IslandActiveApp(_)
    ) {
        if let Some(dock) = app.try_state::<Arc<DockRuntime>>() {
            dock.apply_settings(&snapshot.values);
        }
    }
    let _ = SettingsChanged(snapshot.clone()).emit(&app);
    Ok(snapshot)
}

/// Expands the island on pill click without stealing keyboard focus.
#[tauri::command]
pub async fn island_expand<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
        island.expand_from_click();
    }
    Ok(())
}

/// Collapses the island (Esc/close), restoring non-activating style and previous app focus.
#[tauri::command]
pub async fn island_collapse<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
        island.collapse();
    }
    Ok(())
}

/// Makes the island window activatable and focused when the user clicks a text input.
#[tauri::command]
pub async fn island_focus_input<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    if let Some(island) = app.try_state::<Arc<IslandRuntime>>() {
        island.focus_input();
    }
    Ok(())
}

#[tauri::command]
pub async fn notes_list(core: CoreState<'_>) -> Result<Vec<Note>, IpcError> {
    Ok(core.list_notes()?)
}

#[tauri::command]
pub async fn notes_create<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    body: String,
) -> Result<Note, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let note = core.create_note(&body)?;
    let _ = NotesChanged.emit(&app);
    Ok(note)
}

#[tauri::command]
pub async fn notes_update<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
    body: String,
) -> Result<Option<Note>, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let updated = core.update_note(&id, &body)?;
    let _ = NotesChanged.emit(&app);
    Ok(updated)
}

#[tauri::command]
pub async fn notes_delete<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    core.delete_note(&id)?;
    let _ = NotesChanged.emit(&app);
    Ok(())
}

#[tauri::command]
pub async fn todos_list(core: CoreState<'_>) -> Result<Vec<TodoItem>, IpcError> {
    Ok(core.list_todos()?)
}

#[tauri::command]
pub async fn todos_create<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    text: String,
    due: Option<String>,
    remind_at: Option<f64>,
) -> Result<TodoItem, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let item = core.create_todo(&text, due.as_deref(), remind_at.map(|ms| ms as i64))?;
    let _ = TodosChanged.emit(&app);
    rearm_reminders(&app);
    Ok(item)
}

/// Sets, moves or clears (`None`) the reminder of a local task. The time is UTC milliseconds.
#[tauri::command]
pub async fn todos_set_reminder<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
    remind_at: Option<f64>,
) -> Result<TodoItem, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let item = core.set_todo_reminder(&id, remind_at.map(|ms| ms as i64))?;
    let _ = TodosChanged.emit(&app);
    rearm_reminders(&app);
    Ok(item)
}

/// Moves the reminder of a local task ten minutes ahead of now, and opens the task again.
#[tauri::command]
pub async fn todos_snooze<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
) -> Result<TodoItem, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let item = core.snooze_todo(&id)?;
    let _ = TodosChanged.emit(&app);
    rearm_reminders(&app);
    Ok(item)
}

/// Tells the reminder service that the waiting reminders changed. A window without one (a test) does nothing.
fn rearm_reminders<R: Runtime>(app: &AppHandle<R>) {
    if let Some(service) = app.try_state::<Arc<crate::reminders::ReminderService>>() {
        service.rearm(crate::reminders::Cause::Timer);
    }
}

/// Changes a local task's text and due day (`None` clears the day).
#[tauri::command]
pub async fn todos_update<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
    text: String,
    due: Option<String>,
) -> Result<TodoItem, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let item = core.update_todo(&id, &text, due.as_deref())?;
    let _ = TodosChanged.emit(&app);
    Ok(item)
}

#[tauri::command]
pub async fn todos_toggle<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
    done: bool,
) -> Result<TodoItem, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let item = core.toggle_todo(&id, done)?;
    let _ = TodosChanged.emit(&app);
    rearm_reminders(&app);
    Ok(item)
}

#[tauri::command]
pub async fn todos_delete<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
    id: String,
) -> Result<(), IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    core.delete_todo(&id)?;
    let _ = TodosChanged.emit(&app);
    rearm_reminders(&app);
    Ok(())
}

#[tauri::command]
pub async fn todos_clear_completed<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    core: CoreState<'_>,
) -> Result<u32, IpcError> {
    guard::require(&caller, &[guard::ISLAND])?;
    let cleared = core.clear_completed_todos()?;
    let _ = TodosChanged.emit(&app);
    Ok(cleared)
}

#[tauri::command]
pub async fn providers_status(core: CoreState<'_>) -> Result<Vec<ProviderStatusEntry>, IpcError> {
    Ok(core.provider_statuses())
}

/// The frontend drew its first frame. Shows the window and clears the crash counter.
#[tauri::command]
pub async fn shell_ready<R: Runtime>(
    shell: ShellState<'_>,
    app: AppHandle<R>,
) -> Result<(), IpcError> {
    shell.ready();
    if let Some(updates) = app.try_state::<Arc<crate::update::runtime::UpdateRuntime>>() {
        updates.record(&crate::update::health::HealthEvent::FirstFrame);
    }
    Ok(())
}

#[tauri::command]
pub async fn shell_status(shell: ShellState<'_>) -> Result<ShellStatus, IpcError> {
    Ok(shell.status())
}

/// Click on the hub or on empty orbit space.
#[tauri::command]
pub async fn shell_open_overlay(shell: ShellState<'_>) -> Result<(), IpcError> {
    shell.input(Input::Raise);
    Ok(())
}

/// Esc.
#[tauri::command]
pub async fn shell_dismiss_overlay(shell: ShellState<'_>) -> Result<(), IpcError> {
    shell.input(Input::Dismiss);
    Ok(())
}

/// Removes the autostart entry, even if the setting cannot be saved.
#[tauri::command]
pub async fn autostart_disable<R: Runtime>(
    caller: WebviewWindow<R>,
    core: CoreState<'_>,
    shell: ShellState<'_>,
) -> Result<SettingsSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    shell.autostart_chosen(false);
    Ok(core.change_setting(&SettingChange::Autostart(false))?)
}

/// Removes every pin and the layout settings.
#[tauri::command]
pub async fn layout_reset<R: Runtime>(
    caller: WebviewWindow<R>,
    core: CoreState<'_>,
    shell: ShellState<'_>,
) -> Result<SettingsSnapshot, IpcError> {
    guard::require(&caller, &[guard::MAIN])?;
    let snapshot = core.reset_layout()?;
    shell.settings_changed(&snapshot.values);
    Ok(snapshot)
}

/// Saves a setting and carries it out. Used by the commands and by the tray.
pub fn apply_setting(
    core: &Arc<Core>,
    shell: &Shell,
    change: &SettingChange,
) -> Result<SettingsSnapshot, CoreError> {
    let snapshot = core.change_setting(change)?;
    shell.settings_changed(&snapshot.values);
    if let SettingChange::Autostart(is_wanted) = change {
        shell.autostart_chosen(*is_wanted);
    }
    Ok(snapshot)
}

/// One task per provider, so a slow provider delays nobody else. Results arrive as events.
pub fn refresh_in_background(core: &Arc<Core>, ids: impl IntoIterator<Item = ProviderId>) {
    for id in ids {
        let core = Arc::clone(core);
        tauri::async_runtime::spawn(async move {
            // The only errors are an unknown id and safe mode; both need no answer.
            let _ = core.refresh(&id).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tests::core_with;
    use crate::providers::fake::FakeProvider;
    use crate::shell::controller::tests::idle_shell;
    use crate::store::Db;
    use serde_json::{json, Value};
    use tauri::ipc::{CallbackFn, InvokeBody};
    use tauri::test::{get_ipc_response, mock_builder, mock_context, noop_assets, MockRuntime};
    use tauri::webview::InvokeRequest;
    use tauri::{WebviewWindow, WebviewWindowBuilder};

    fn window() -> (tauri::App<MockRuntime>, WebviewWindow<MockRuntime>) {
        let provider = FakeProvider::new("apps");
        let db = Db::open_in_memory().unwrap();
        let google = Arc::new(crate::google::GoogleService::new(
            db.clone(),
            None,
            Arc::new(crate::secrets::test_support::InMemorySecretStore::default()),
            Arc::new(crate::platform::Host::default()),
            Arc::new(crate::google::NoopGoogleEvents),
        ));
        let (core, _) = core_with(db, &provider);
        tauri::async_runtime::block_on(core.refresh(&ProviderId::from("apps"))).unwrap();
        let ipc = crate::ipc::builder::<MockRuntime>();
        let app = mock_builder()
            .invoke_handler(ipc.invoke_handler())
            .manage(Arc::new(core))
            .manage(Arc::new(idle_shell()))
            .manage(google)
            .build(mock_context(noop_assets()))
            .unwrap();
        let _ = ipc.mount_events(&app);
        let window = WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        for label in ["island", "dock", "other"] {
            WebviewWindowBuilder::new(&app, label, Default::default())
                .build()
                .unwrap();
        }
        (app, window)
    }

    fn call(
        window: &WebviewWindow<MockRuntime>,
        command: &str,
        body: Value,
    ) -> Result<Value, Value> {
        let origin = if cfg!(windows) {
            "http://tauri.localhost"
        } else {
            "tauri://localhost"
        };
        let request = InvokeRequest {
            cmd: command.to_owned(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url: origin.parse().unwrap(),
            body: InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_owned(),
        };
        get_ipc_response(window, request).map(|body| body.deserialize().unwrap())
    }

    #[test]
    fn commands_answer_over_the_wire() {
        let (_app, window) = window();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["planets"][0]["providerId"], "apps");

        let activated = call(
            &window,
            "planet_activate",
            json!({ "planetId": "apps:one", "actionId": null }),
        );
        assert_eq!(
            activated,
            Ok(json!({ "message": null, "usageRecorded": true }))
        );

        let status = call(&window, "providers_status", json!({})).unwrap();
        assert_eq!(status[0]["status"], json!({ "state": "ready" }));

        let change = json!({ "change": { "key": "theme", "value": "dark" } });
        call(&window, "settings_set", change).unwrap();
        let island_hk = json!({ "change": { "key": "islandHotkey", "value": "Ctrl+Alt+N" } });
        call(&window, "settings_set", island_hk).unwrap();
        let settings = call(&window, "settings_get", json!({})).unwrap();
        assert_eq!(settings["values"]["theme"], "dark");
        assert_eq!(settings["values"]["islandHotkey"], "Ctrl+Alt+N");
    }

    #[test]
    fn shell_commands_answer_over_the_wire() {
        let (_app, window) = window();
        let before = call(&window, "shell_status", json!({})).unwrap();
        assert_eq!(
            before,
            json!({
                "windowMode": "floating",
                "state": "hidden",
                "visibility": "hidden",
                "safeMode": null,
                "startupNotice": null,
                "autostart": "unavailable",
                "hotkeyConflicts": [],
            })
        );
        call(&window, "shell_ready", json!({})).unwrap();
        let after = call(&window, "shell_status", json!({})).unwrap();
        assert_eq!(after["state"], "overlay");
        call(&window, "shell_open_overlay", json!({})).unwrap();
        call(&window, "shell_dismiss_overlay", json!({})).unwrap();

        let on = json!({ "change": { "key": "autostart", "value": true } });
        call(&window, "settings_set", on).unwrap();
        let disabled = call(&window, "autostart_disable", json!({})).unwrap();
        assert_eq!(disabled["values"]["autostart"], false);
        let floating = json!({ "change": { "key": "windowMode", "value": "floating" } });
        call(&window, "settings_set", floating).unwrap();
        let reset = call(&window, "layout_reset", json!({})).unwrap();
        assert_eq!(reset["values"]["windowMode"], "auto");
        assert_eq!(
            reset["values"]["islandTabs"],
            json!([
                "workbench",
                "agenda",
                "search",
                "notes",
                "todo",
                "controls",
                "music",
                "widgets"
            ])
        );
    }

    #[test]
    fn bad_input_is_refused_with_a_typed_error() {
        let (_app, window) = window();
        let missing = call(
            &window,
            "planet_activate",
            json!({ "planetId": "apps:nope", "actionId": null }),
        );
        assert_eq!(missing.unwrap_err()["code"], "notFound");

        let hotkey = json!({ "change": { "key": "hotkey", "value": "A" } });
        let refused = call(&window, "settings_set", hotkey);
        assert_eq!(refused.unwrap_err()["code"], "invalidInput");

        let unknown = json!({ "change": { "key": "apiKey", "value": "x" } });
        assert!(call(&window, "settings_set", unknown).is_err());
        let bad_panels = json!({ "change": { "key": "panels", "value": "middle" } });
        assert!(call(&window, "settings_set", bad_panels).is_err());
    }

    #[test]
    fn pin_and_hide_commands_validate_and_round_trip() {
        let (_app, window) = window();
        // Out-of-range slot is refused.
        let bad = call(
            &window,
            "planet_pin",
            json!({ "planetId": "apps:one", "orbit": "tools", "slot": 99 }),
        );
        assert_eq!(bad.unwrap_err()["code"], "invalidInput");

        call(
            &window,
            "planet_pin",
            json!({ "planetId": "apps:one", "orbit": "tools", "slot": 5 }),
        )
        .unwrap();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["pins"][0]["slot"], 5);
        assert_eq!(list["pins"][0]["hidden"], false);

        call(
            &window,
            "planet_hide",
            json!({ "planetId": "apps:one", "orbit": "tools" }),
        )
        .unwrap();
        let hidden = call(&window, "planets_hidden", json!({})).unwrap();
        assert_eq!(hidden.as_array().unwrap().len(), 1);
        assert_eq!(hidden[0]["planetId"], "apps:one");

        // Unhiding preserves the pinned slot.
        call(&window, "planet_unhide", json!({ "planetId": "apps:one" })).unwrap();
        assert!(call(&window, "planets_hidden", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["pins"][0]["slot"], 5);

        call(&window, "planet_unpin", json!({ "planetId": "apps:one" })).unwrap();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert!(list["pins"].as_array().unwrap().is_empty());
    }

    #[test]
    fn favorite_and_auto_add_commands_validate_and_round_trip() {
        let (_app, window) = window();
        // Non-apps planet is refused.
        let bad = call(
            &window,
            "planet_favorite",
            json!({ "planetId": "git:repo" }),
        );
        assert_eq!(bad.unwrap_err()["code"], "invalidInput");

        // Three launches auto-add apps:one to Frequent as newlyAdded.
        for _ in 0..3 {
            call(
                &window,
                "planet_activate",
                json!({ "planetId": "apps:one", "actionId": null }),
            )
            .unwrap();
        }
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["orbitApps"]["frequent"], json!(["apps:one"]));
        assert_eq!(list["orbitApps"]["newlyAdded"], json!(["apps:one"]));

        // Marking seen clears newlyAdded.
        call(
            &window,
            "planet_mark_seen",
            json!({ "planetId": "apps:one" }),
        )
        .unwrap();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["orbitApps"]["newlyAdded"], json!([]));

        // Favorite moves it to Favorites; resetting auto apps leaves Favorites intact.
        call(
            &window,
            "planet_favorite",
            json!({ "planetId": "apps:one" }),
        )
        .unwrap();
        call(&window, "orbit_reset_auto_apps", json!({})).unwrap();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["orbitApps"]["favorites"], json!(["apps:one"]));
        assert_eq!(list["orbitApps"]["frequent"], json!([]));

        call(
            &window,
            "planet_unfavorite",
            json!({ "planetId": "apps:one" }),
        )
        .unwrap();
        let list = call(&window, "planets_list", json!({})).unwrap();
        assert_eq!(list["orbitApps"]["favorites"], json!([]));
    }

    #[test]
    fn notes_and_todos_commands_validate_and_round_trip() {
        let (app, _main) = window();
        let window = app.get_webview_window("island").unwrap();
        let note = call(&window, "notes_create", json!({ "body": "Title\nBody" })).unwrap();
        let note_id = note["id"].as_str().unwrap().to_owned();
        assert_eq!(
            call(&window, "notes_list", json!({}))
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            1
        );
        call(
            &window,
            "notes_update",
            json!({ "id": note_id, "body": "Updated" }),
        )
        .unwrap();
        call(
            &window,
            "notes_update",
            json!({ "id": note_id, "body": "   " }),
        )
        .unwrap();
        assert!(call(&window, "notes_list", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());

        let todo = call(&window, "todos_create", json!({ "text": "Finish UI-3" })).unwrap();
        let todo_id = todo["id"].as_str().unwrap().to_owned();
        assert_eq!(todo["source"], "local");
        call(
            &window,
            "todos_toggle",
            json!({ "id": todo_id, "done": true }),
        )
        .unwrap();
        let cleared = call(&window, "todos_clear_completed", json!({})).unwrap();
        assert_eq!(cleared, 1);
        assert!(call(&window, "todos_list", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn google_commands_validate_input_and_report_unconfigured_safely() {
        let (app, window) = window();
        let status = call(&window, "google_status", json!({})).unwrap();
        assert_eq!(status["state"], "notConfigured");

        let data = call(&window, "google_data", json!({})).unwrap();
        assert_eq!(data["events"], json!([]));
        assert_eq!(data["tasks"], json!([]));

        let denied = call(&window, "google_connect_start", json!({}));
        assert_eq!(denied.unwrap_err()["code"], "permissionDenied");

        let bad_cals = call(
            &window,
            "google_set_calendars",
            json!({ "calendarIds": ["   "], "showDeclined": false }),
        );
        assert_eq!(bad_cals.unwrap_err()["code"], "invalidInput");

        let ok_cals = call(
            &window,
            "google_set_calendars",
            json!({ "calendarIds": ["primary"], "showDeclined": true }),
        )
        .unwrap();
        assert_eq!(ok_cals["showDeclined"], true);
        let island = app.get_webview_window("island").unwrap();
        call(&island, "shell_open_settings_accounts", json!({})).unwrap();
    }

    /// One row per guarded command: a valid-shaped body and the labels allowed to call it.
    /// Commands left out of this table are covered by the capability files alone (ADR-0031).
    fn guarded_commands() -> Vec<(&'static str, Value, Vec<&'static str>)> {
        let main = vec!["main"];
        let island = vec!["island"];
        let dock = vec!["dock"];
        let theme = json!({ "change": { "key": "theme", "value": "dark" } });
        let provider = json!({ "providerId": "apps" });
        let note = json!({ "id": "x", "body": "y" });
        let id = json!({ "id": "x" });
        let key = json!({ "groupKey": "apps:x" });
        vec![
            ("settings_set", theme, main.clone()),
            (
                "provider_set_enabled",
                json!({ "providerId": "apps", "enabled": true }),
                main.clone(),
            ),
            ("provider_pick_folder", provider.clone(), main.clone()),
            ("provider_pick_file", provider, main.clone()),
            (
                "provider_remove_path",
                json!({ "providerId": "apps", "index": 0 }),
                main.clone(),
            ),
            ("autostart_disable", json!({}), main.clone()),
            ("app_exit_request", json!({}), vec!["main", "island"]),
            (
                "app_exit_confirm",
                json!({ "token": "x" }),
                vec!["main", "island"],
            ),
            ("layout_reset", json!({}), main.clone()),
            ("google_connect_start", json!({}), main.clone()),
            ("google_connect_cancel", json!({}), main.clone()),
            ("google_disconnect", json!({}), main.clone()),
            (
                "google_set_calendars",
                json!({ "calendarIds": ["primary"], "showDeclined": false }),
                main.clone(),
            ),
            (
                "planet_activate",
                json!({ "planetId": "apps:one", "actionId": null }),
                vec!["main", "island"],
            ),
            ("island_expand", json!({}), island.clone()),
            ("island_collapse", json!({}), island.clone()),
            ("island_focus_input", json!({}), island.clone()),
            ("controls_status", json!({}), island.clone()),
            ("volume_set", json!({ "level": 10 }), island.clone()),
            ("volume_set_muted", json!({ "muted": true }), island.clone()),
            ("power_request", json!({ "action": "lock" }), island.clone()),
            ("power_confirm", json!({ "token": "x" }), island.clone()),
            ("power_cancel", json!({}), island.clone()),
            ("active_app_get", json!({}), island.clone()),
            ("active_app_icon", json!({ "key": "x" }), island.clone()),
            ("widgets_sample", json!({}), island.clone()),
            ("widgets_reset", json!({}), island.clone()),
            ("media_subscribe", json!({}), island.clone()),
            ("media_unsubscribe", json!({}), island.clone()),
            (
                "media_command",
                json!({ "sessionId": "x", "command": "playPause" }),
                island.clone(),
            ),
            (
                "lyrics_get_for_current",
                json!({ "sessionId": "x" }),
                island.clone(),
            ),
            ("lyrics_open_source", json!({}), island.clone()),
            ("shell_open_settings_lyrics", json!({}), island.clone()),
            ("system_launch", json!({ "target": "snip" }), island.clone()),
            ("notes_create", json!({ "body": "x" }), island.clone()),
            ("notes_update", note, island.clone()),
            ("notes_delete", id.clone(), island.clone()),
            ("todos_create", json!({ "text": "x" }), island.clone()),
            (
                "todos_set_reminder",
                json!({ "id": "x", "remindAt": null }),
                island.clone(),
            ),
            ("todos_snooze", json!({ "id": "x" }), island.clone()),
            (
                "todos_toggle",
                json!({ "id": "x", "done": true }),
                island.clone(),
            ),
            (
                "todos_update",
                json!({ "id": "x", "text": "y", "due": null }),
                island.clone(),
            ),
            ("google_task_lists", json!({}), island.clone()),
            (
                "google_tasks_list",
                json!({ "listId": "l1", "showCompleted": false }),
                island.clone(),
            ),
            (
                "google_task_create",
                json!({ "listId": "l1", "title": "x", "due": null, "notes": null }),
                island.clone(),
            ),
            (
                "google_task_update",
                json!({ "listId": "l1", "taskId": "t1", "title": "x", "due": null }),
                island.clone(),
            ),
            (
                "google_task_set_done",
                json!({ "listId": "l1", "taskId": "t1", "done": true }),
                island.clone(),
            ),
            (
                "google_task_delete",
                json!({ "listId": "l1", "taskId": "t1" }),
                island.clone(),
            ),
            (
                "google_set_task_editing",
                json!({ "enabled": false }),
                main.clone(),
            ),
            ("todos_delete", id, island.clone()),
            ("todos_clear_completed", json!({}), island.clone()),
            ("shell_open_settings_accounts", json!({}), island),
            ("dock_snapshot", json!({}), dock.clone()),
            (
                "dock_focus_window",
                json!({ "windowId": "win:1-0" }),
                dock.clone(),
            ),
            (
                "dock_close_window",
                json!({ "windowId": "win:1-0" }),
                dock.clone(),
            ),
            ("dock_close_app", key.clone(), dock.clone()),
            ("dock_launch", key.clone(), dock.clone()),
            ("dock_pin", key.clone(), dock.clone()),
            ("dock_unpin", key, dock.clone()),
            ("dock_reorder", json!({ "keys": [] }), dock.clone()),
            (
                "dock_set_interaction",
                json!({ "cardOpen": false, "dragging": false, "contentWidthDip": 100.0 }),
                dock.clone(),
            ),
            ("dock_focus_input", json!({}), dock.clone()),
            ("dock_blur_input", json!({}), dock),
        ]
    }

    #[test]
    fn a_guarded_command_is_refused_from_every_other_window() {
        let (app, _main) = window();
        for (command, body, allowed) in guarded_commands() {
            for label in ["main", "island", "dock", "other"] {
                if allowed.contains(&label) {
                    continue;
                }
                let caller = app.get_webview_window(label).unwrap();
                let refused = call(&caller, command, body.clone());
                assert_eq!(
                    refused.unwrap_err()["code"],
                    "permissionDenied",
                    "{command} must be refused from {label}"
                );
            }
        }
    }

    #[test]
    fn a_guarded_command_still_runs_from_its_own_window() {
        let (app, _main) = window();
        for (command, body, allowed) in guarded_commands() {
            for label in allowed {
                let caller = app.get_webview_window(label).unwrap();
                // The command may fail for its own reasons (unconfigured Google, a missing pin);
                // the guard must not be the reason.
                let result = call(&caller, command, body.clone());
                if let Err(error) = result {
                    let refused_by_guard = error["message"] == "This action is not allowed."
                        && command != "google_connect_start";
                    assert!(!refused_by_guard, "{command} was refused for {label}");
                }
            }
        }
    }
}

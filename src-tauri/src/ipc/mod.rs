//! Typed command and event boundary (the project plan §1.1 rule 6). Adapts Tauri to `core`, nothing more.

pub mod activeapp_commands;
pub mod commands;
pub mod connections_commands;
pub mod controls_commands;
pub mod diag_commands;
pub mod dock_commands;
pub mod events;
pub mod exit_commands;
pub mod google_commands;
pub mod google_tasks_commands;
pub mod guard;
pub mod lyrics_commands;
pub mod media_commands;
pub mod types;
pub mod update_commands;
pub mod widgets_commands;

use std::path::Path;

use specta_typescript::Typescript;
use tauri::Runtime;
use tauri_specta::{collect_commands, collect_events, Builder, ErrorHandlingMode};

use crate::store::pins::PIN_SLOT_COUNT;

const HEADER: &str = "/* eslint-disable */\n\
    // Generated from Rust by `pnpm generate:ipc`. Do not edit.\n";

/// Every command and event of the app. A new command also needs an entry in `build.rs` and in
/// the least-privilege capability of the window(s) that call it (`capabilities/default.json` or
/// `capabilities/island.json`).
pub fn builder<R: Runtime>() -> Builder<R> {
    Builder::<R>::new()
        .error_handling(ErrorHandlingMode::Result)
        .constant("PIN_SLOT_COUNT", PIN_SLOT_COUNT)
        .commands(collect_commands![
            commands::planets_list,
            commands::planet_activate::<R>,
            commands::settings_get,
            commands::settings_set::<R>,
            commands::providers_status,
            commands::shell_ready::<R>,
            commands::shell_status,
            commands::shell_open_overlay,
            commands::shell_dismiss_overlay,
            commands::autostart_disable::<R>,
            commands::layout_reset::<R>,
            commands::planet_actions,
            commands::icon_get,
            commands::providers_list,
            commands::provider_set_enabled::<R>,
            commands::provider_pick_folder::<R>,
            commands::provider_pick_file::<R>,
            commands::provider_remove_path::<R>,
            commands::planet_pin,
            commands::planet_unpin,
            commands::planet_hide,
            commands::planet_unhide,
            commands::planets_hidden,
            commands::planet_favorite,
            commands::planet_unfavorite,
            commands::orbit_set_favorites,
            commands::orbit_reset_auto_apps,
            commands::planet_mark_seen,
            commands::island_expand::<R>,
            commands::island_collapse::<R>,
            commands::island_focus_input::<R>,
            commands::notes_list,
            commands::notes_create::<R>,
            commands::notes_update::<R>,
            commands::notes_delete::<R>,
            commands::todos_list,
            commands::todos_create::<R>,
            commands::todos_set_reminder::<R>,
            commands::todos_snooze::<R>,
            commands::todos_toggle::<R>,
            commands::todos_update::<R>,
            commands::todos_delete::<R>,
            commands::todos_clear_completed::<R>,
            dock_commands::dock_snapshot::<R>,
            dock_commands::dock_focus_window::<R>,
            dock_commands::dock_close_window::<R>,
            dock_commands::dock_close_app::<R>,
            dock_commands::dock_launch::<R>,
            dock_commands::dock_pin::<R>,
            dock_commands::dock_unpin::<R>,
            dock_commands::dock_reorder::<R>,
            dock_commands::dock_set_interaction::<R>,
            dock_commands::dock_focus_input::<R>,
            dock_commands::dock_blur_input::<R>,
            google_commands::google_status,
            google_commands::google_data,
            google_commands::google_connect_start::<R>,
            google_commands::google_connect_cancel::<R>,
            google_commands::google_disconnect::<R>,
            google_commands::google_refresh_now,
            google_commands::google_set_calendars::<R>,
            google_tasks_commands::google_task_lists::<R>,
            google_tasks_commands::google_tasks_list::<R>,
            google_tasks_commands::google_task_create::<R>,
            google_tasks_commands::google_task_update::<R>,
            google_tasks_commands::google_task_set_done::<R>,
            google_tasks_commands::google_task_delete::<R>,
            google_tasks_commands::google_set_task_editing::<R>,
            google_commands::shell_open_settings_accounts::<R>,
            connections_commands::google_client_info::<R>,
            connections_commands::google_client_save::<R>,
            connections_commands::google_client_remove::<R>,
            connections_commands::google_console_open::<R>,
            connections_commands::feeds_list::<R>,
            connections_commands::feed_add::<R>,
            connections_commands::feed_rename::<R>,
            connections_commands::feed_set_enabled::<R>,
            connections_commands::feed_remove::<R>,
            connections_commands::feed_retry::<R>,
            connections_commands::connections_remove_all::<R>,
            diag_commands::diag_report,
            controls_commands::controls_status::<R>,
            controls_commands::volume_set::<R>,
            controls_commands::volume_set_muted::<R>,
            controls_commands::power_request::<R>,
            controls_commands::power_confirm::<R>,
            controls_commands::power_cancel::<R>,
            exit_commands::app_exit_request::<R>,
            exit_commands::app_exit_confirm::<R>,
            controls_commands::system_launch::<R>,
            activeapp_commands::active_app_get::<R>,
            activeapp_commands::active_app_icon::<R>,
            media_commands::media_subscribe::<R>,
            media_commands::media_unsubscribe::<R>,
            media_commands::media_command::<R>,
            lyrics_commands::lyrics_get_for_current::<R>,
            lyrics_commands::lyrics_clear_cache::<R>,
            lyrics_commands::lyrics_open_source::<R>,
            lyrics_commands::shell_open_settings_lyrics::<R>,
            widgets_commands::widgets_sample::<R>,
            widgets_commands::widgets_reset::<R>,
            update_commands::update_status::<R>,
            update_commands::update_check::<R>,
            update_commands::update_install::<R>,
            update_commands::update_open_previous_release::<R>,
        ])
        .events(collect_events![
            events::PlanetsChanged,
            events::ProviderStatusChanged,
            events::ShellStateChanged,
            events::SettingsChanged,
            events::IslandStateChanged,
            events::NotesChanged,
            events::TodosChanged,
            events::DockStateChanged,
            events::DockSnapshotChanged,
            events::GoogleStatusChanged,
            events::GoogleDataChanged,
            events::ShellOpenSettings,
            events::AuxWindowDisabled,
            events::UpdateStatusChanged,
            events::MediaChanged,
            events::ActiveAppChanged
        ])
}

/// Writes the TypeScript bindings. Used by `examples/export_ipc.rs`.
pub fn export_bindings(path: &Path) -> Result<(), specta_typescript::Error> {
    builder::<tauri::Wry>().export(Typescript::default().header(HEADER), path)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    fn allowed_in(raw: &str) -> BTreeSet<String> {
        let capability: serde_json::Value = serde_json::from_str(raw).unwrap();
        capability["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|permission| permission.as_str()?.strip_prefix("allow-"))
            .map(|name| name.replace('-', "_"))
            .collect()
    }

    /// A command missing from `build.rs` or from its window capability is denied at runtime only.
    #[test]
    fn commands_build_script_and_capability_agree() {
        let between = |text: &'static str, start: &str, end: &str| {
            let rest = text.split_once(start).unwrap().1;
            rest.split_once(end).unwrap().0
        };
        let registered: BTreeSet<String> =
            between(include_str!("mod.rs"), "collect_commands![\n", "]")
                .split(',')
                .filter_map(|line| {
                    let trimmed = line.trim();
                    trimmed
                        .strip_prefix("commands::")
                        .or_else(|| trimmed.strip_prefix("dock_commands::"))
                        .or_else(|| trimmed.strip_prefix("google_commands::"))
                        .or_else(|| trimmed.strip_prefix("google_tasks_commands::"))
                        .or_else(|| trimmed.strip_prefix("connections_commands::"))
                        .or_else(|| trimmed.strip_prefix("diag_commands::"))
                        .or_else(|| trimmed.strip_prefix("controls_commands::"))
                        .or_else(|| trimmed.strip_prefix("exit_commands::"))
                        .or_else(|| trimmed.strip_prefix("media_commands::"))
                        .or_else(|| trimmed.strip_prefix("lyrics_commands::"))
                        .or_else(|| trimmed.strip_prefix("activeapp_commands::"))
                        .or_else(|| trimmed.strip_prefix("widgets_commands::"))
                        .or_else(|| trimmed.strip_prefix("update_commands::"))
                })
                .map(|name| name.split("::").next().unwrap_or(name).to_owned())
                .collect();
        let declared: BTreeSet<String> =
            between(include_str!("../../build.rs"), "&[&str] = &[", "]")
                .split(',')
                .map(|line| line.trim().trim_matches('"').to_owned())
                .filter(|name| !name.is_empty())
                .collect();
        let main_allowed = allowed_in(include_str!("../../capabilities/default.json"));
        let island_allowed = allowed_in(include_str!("../../capabilities/island.json"));
        let dock_allowed = allowed_in(include_str!("../../capabilities/dock.json"));
        let combined: BTreeSet<String> = main_allowed
            .union(&island_allowed)
            .cloned()
            .collect::<BTreeSet<_>>()
            .union(&dock_allowed)
            .cloned()
            .collect();

        assert_eq!(registered.len(), 105);
        assert_eq!(main_allowed.len(), 55);
        assert_eq!(island_allowed.len(), 47);
        assert_eq!(dock_allowed.len(), 13);
        // Credential-bearing Connections commands belong to the main window alone (ADR-0036).
        for other in [&island_allowed, &dock_allowed] {
            assert!(!other.iter().any(|name| {
                name.starts_with("google-client")
                    || name.starts_with("feed")
                    || name.starts_with("connections")
            }));
        }
        assert_eq!(registered, declared);
        assert_eq!(registered, combined);
    }
}

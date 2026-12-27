/// Commands of the app. Each one gets an `allow-<name>` permission, and a window can call it only
/// if its capability lists that permission. Keep in step with `src/ipc/mod.rs` (a test there compares them).
const COMMANDS: &[&str] = &[
    "planets_list",
    "planet_activate",
    "settings_get",
    "settings_set",
    "providers_status",
    "shell_ready",
    "shell_status",
    "shell_open_overlay",
    "shell_dismiss_overlay",
    "autostart_disable",
    "layout_reset",
    "planet_actions",
    "icon_get",
    "providers_list",
    "provider_set_enabled",
    "provider_pick_folder",
    "provider_pick_file",
    "provider_remove_path",
    "planet_pin",
    "planet_unpin",
    "planet_hide",
    "planet_unhide",
    "planets_hidden",
    "planet_favorite",
    "planet_unfavorite",
    "orbit_set_favorites",
    "orbit_reset_auto_apps",
    "planet_mark_seen",
    "island_expand",
    "island_collapse",
    "island_focus_input",
    "notes_list",
    "notes_create",
    "notes_update",
    "notes_delete",
    "todos_list",
    "todos_create",
    "todos_set_reminder",
    "todos_snooze",
    "todos_toggle",
    "google_task_lists",
    "google_tasks_list",
    "google_task_create",
    "google_task_update",
    "google_task_set_done",
    "google_task_delete",
    "google_set_task_editing",
    "todos_update",
    "todos_delete",
    "todos_clear_completed",
    "update_status",
    "update_check",
    "update_install",
    "update_open_previous_release",
    "dock_snapshot",
    "dock_focus_window",
    "dock_close_window",
    "dock_close_app",
    "dock_launch",
    "dock_pin",
    "dock_unpin",
    "dock_reorder",
    "dock_set_interaction",
    "dock_focus_input",
    "dock_blur_input",
    "google_status",
    "google_data",
    "google_connect_start",
    "google_connect_cancel",
    "google_disconnect",
    "google_refresh_now",
    "google_set_calendars",
    "shell_open_settings_accounts",
    "google_client_info",
    "google_client_save",
    "google_client_remove",
    "google_console_open",
    "feeds_list",
    "feed_add",
    "feed_rename",
    "feed_set_enabled",
    "feed_remove",
    "feed_retry",
    "connections_remove_all",
    "diag_report",
    "controls_status",
    "volume_set",
    "volume_set_muted",
    "power_request",
    "power_confirm",
    "power_cancel",
    "app_exit_request",
    "app_exit_confirm",
    "system_launch",
    "media_subscribe",
    "media_unsubscribe",
    "media_command",
    "lyrics_get_for_current",
    "lyrics_clear_cache",
    "lyrics_open_source",
    "shell_open_settings_lyrics",
    "active_app_get",
    "active_app_icon",
    "widgets_sample",
    "widgets_reset",
];

/// Developer convenience: `.env.local` is read for debug builds only. A release build never embeds a Google
/// client id or secret (ADR-0036), whatever the environment holds; the matching `option_env!` in
/// `google/token.rs` is compiled out of release builds as well.
fn load_google_env() {
    if std::env::var("PROFILE").as_deref() != Ok("debug") {
        return;
    }
    const KEYS: [&str; 2] = ["ORBIT_GOOGLE_CLIENT_ID", "ORBIT_GOOGLE_CLIENT_SECRET"];
    for key in KEYS {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let env_path = std::path::Path::new("../.env.local");
    println!("cargo:rerun-if-changed=../.env.local");
    let file_values = std::fs::read_to_string(env_path).ok();
    for key in KEYS {
        let value = std::env::var(key)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                file_values
                    .as_deref()
                    .and_then(|content| parse_dotenv_value(content, key))
            });
        if let Some(val) = value {
            println!("cargo:rustc-env={key}={val}");
        }
    }
}

fn parse_dotenv_value(content: &str, key: &str) -> Option<String> {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() != key {
            continue;
        }
        let mut val = v.trim();
        if ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
            && val.len() >= 2
        {
            val = &val[1..val.len() - 1];
        }
        if !val.is_empty() && !val.contains('\n') && !val.contains('\r') {
            return Some(val.to_owned());
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=migrations");
    load_google_env();
    let manifest = tauri_build::AppManifest::new().commands(COMMANDS);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to run tauri-build");
}

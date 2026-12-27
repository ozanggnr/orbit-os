//! Orbit OS Rust core. Module layout follows the project plan §2.

pub mod activeapp;
pub mod cleanup;
pub mod controls;
pub mod core;
pub mod feeds;
pub mod google;
pub mod icons;
pub mod installer;
pub mod ipc;
pub mod logging;
pub mod lyrics;
pub mod media;
pub mod platform;
pub mod providers;
pub mod reminders;
pub mod requirements;
pub mod secrets;
pub mod secrets_linux;
pub mod shell;
mod startup;
pub mod store;
pub mod update;
pub mod widgets;

use std::sync::Arc;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::core::Core;
use crate::shell::{desktop, flags, platform as shell_platform, Shell};

const AUTOSTART_VARIABLE: &str = "ORBIT_AUTOSTART";

/// Starts the Tauri application with the `main` window.
pub fn run() {
    // Before any thread or GTK call: X11 (XWayland on a Wayland session) unless the user chose otherwise.
    #[cfg(target_os = "linux")]
    let display_choice = platform::linux::apply_display_backend();
    // Read at once: nobody holds Shift for long.
    let is_shift_held = desktop::is_shift_held();
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let autostart_variable = std::env::var(AUTOSTART_VARIABLE).ok();
    // Parse the full argv first so every flag works in any order; reject unknown flags without echoing paths.
    let flags = match flags::parse_cli(arguments, autostart_variable.as_deref()) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("orbit-os: {error}");
            std::process::exit(2);
        }
    };
    // No-UI modes run and exit before any window, database or single-instance setup, regardless of flag order.
    match flags.action {
        Some(flags::StandaloneAction::Cleanup) => {
            std::process::exit(cleanup::run_real_with_data_dir(flags.data_dir.as_deref()));
        }
        Some(flags::StandaloneAction::RestoreTaskbar) => {
            let restored = shell::taskbar_service::restore_system(flags.data_dir.as_deref());
            std::process::exit(i32::from(!restored));
        }
        None => {}
    }
    refuse_unsupported_system();

    let ipc = ipc::builder();
    let result = tauri::Builder::default()
        // First: a second copy has to end before it does anything else.
        .plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if let Some(shell) = app.try_state::<Arc<Shell>>() {
                shell.second_launch(arguments.into_iter().skip(1));
            }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        // The update flow runs in Rust only; the plugin's own commands are not in any capability.
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Used from Rust only: the frontend gets no clipboard or dialog permission.
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(ipc.invoke_handler())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Only the close of the main window is the user leaving. The island and the dock are closed by
                // the app itself (a setting, safe mode, the watchdog); that must not end the app (M10c-1b).
                if window.label() != crate::ipc::guard::MAIN {
                    return;
                }
                api.prevent_close();
                let app = window.app_handle();
                if app.state::<Arc<Shell>>().close_requested() {
                    shell_platform::quit(app);
                }
            }
        })
        .setup(move |app| {
            ipc.mount_events(app)?;
            // `--quit` as the first start: nothing is running that could be ended.
            if flags.command == Some(flags::RemoteCommand::Quit) {
                app.handle().exit(0);
                return Ok(());
            }
            let started = startup::start(app, &flags, is_shift_held).inspect_err(|error| {
                tracing::error!(%error, "Orbit OS could not start");
            });
            #[cfg(target_os = "linux")]
            tracing::info!("{}", display_choice.describe());
            started
        })
        .build(tauri::generate_context!())
        .map(|app| {
            app.run(|handle, event| {
                // A clean exit leaves a complete database file, not file plus log.
                if let RunEvent::Exit = event {
                    if let Some(updates) = handle.try_state::<Arc<update::runtime::UpdateRuntime>>()
                    {
                        updates.record(&update::health::HealthEvent::CleanExit);
                    }
                    if let Some(core) = handle.try_state::<Arc<Core>>() {
                        core.checkpoint_database();
                    }
                }
            });
        });
    if let Err(error) = result {
        tracing::error!(%error, "Orbit OS ended with an error");
        std::process::exit(1);
    }
}

/// Below the minimum system, say so in one box and end. Release builds only: a developer machine is not checked.
fn refuse_unsupported_system() {
    #[cfg(all(windows, not(debug_assertions)))]
    {
        use platform::windows::system;
        let version = system::webview2_version();
        if let Some(problem) = requirements::check(system::windows_build(), version.as_deref()) {
            system::show_error("Orbit OS", &requirements::message(&problem));
            std::process::exit(1);
        }
    }
}

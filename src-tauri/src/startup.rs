//! Composition root: the only place that picks concrete adapters. The order matters. Everything
//! that helps against a broken start (log, crash counter, safe-mode hotkey, tray) comes before
//! everything that can break (database, webview).

use std::error::Error;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use tauri::{App, AppHandle, Manager, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;

use crate::core::{Core, CoreError};
use crate::feeds::net::Fetcher;
use crate::feeds::service::FeedsService;
use crate::google::state::GoogleAccountState;
use crate::google::GoogleService;
use crate::icons::IconStore;
use crate::ipc::events::{TauriEvents, TauriGoogleEvents};
use crate::logging;
use crate::platform::{Clipboard, Host, PlatformError};
use crate::providers::Catalog;
use crate::secrets::native_secret_store;
use crate::shell::autostart::{AutostartPolicy, SAFE_MODE_GATE_PASSED};
use crate::shell::controller::{Launch, Shell};
use crate::shell::dock::DockRuntime;
use crate::shell::exit::ExitService;
use crate::shell::flags::LaunchFlags;
use crate::shell::island::IslandRuntime;
use crate::shell::platform::{self, TauriPlatform};
use crate::shell::safe_mode::{reason_at_launch, BootFile};
use crate::shell::taskbar_service::{self, TaskbarService};
use crate::shell::watchdog::WatchedWindow;
use crate::shell::watchdog_runtime::{self, WatchdogRuntime};
use crate::shell::{desktop, tray};
use crate::store::open::{open_safely, OpenNotice, OpenPolicy};
use crate::store::settings::{SettingChange, Settings};
use crate::store::{Db, StoreError};
use crate::update::health::HealthEvent;
use crate::update::runtime::UpdateRuntime;

const DATABASE_FILE: &str = "orbit.db";
const WEBVIEW_DIRECTORY: &str = "webview";
const ICON_DIRECTORY: &str = "icons";

struct AppClipboard(AppHandle);

impl Clipboard for AppClipboard {
    fn write_text(&self, text: &str) -> Result<(), PlatformError> {
        self.0
            .clipboard()
            .write_text(text)
            .map_err(|_| PlatformError::Refused)
    }
}

pub fn start(
    app: &mut App,
    flags: &LaunchFlags,
    is_shift_held: bool,
) -> Result<(), Box<dyn Error>> {
    let data_dir = match &flags.data_dir {
        Some(directory) => directory.clone(),
        None => app.path().app_data_dir()?,
    };
    logging::start(&data_dir.join(logging::LOG_DIRECTORY));
    // Before anything that can fail: an earlier run that was killed may have left the taskbar hidden.
    let taskbar = Arc::new(TaskbarService::system(&data_dir));
    taskbar.recover_leftover();
    taskbar_service::install_panic_restore(data_dir.clone());
    app.manage(Arc::clone(&taskbar));
    // Read once: the installer's box is a one-time request, so the marker is consumed here.
    let installer_autostart = crate::installer::take_autostart_marker(&data_dir);
    let launch = launch(&data_dir, flags, is_shift_held, installer_autostart);

    let handle = app.handle().clone();
    let shell = Arc::new(Shell::new(launch, Box::new(TauriPlatform(handle.clone()))));
    app.manage(Arc::clone(&shell));
    shell.register_safe_mode_hotkey();
    let exit_handle = handle.clone();
    app.manage(Arc::new(ExitService::new(Box::new(move || {
        platform::quit(&exit_handle);
    }))));
    if let Err(error) = tray::create(&handle) {
        tracing::error!(%error, "there is no tray icon");
    }

    let (core, google, feeds, settings) = open_core(&handle, &data_dir, &shell)?;
    let core = Arc::new(core);
    let settings = apply_installer_choice(&core, installer_autostart, settings);
    app.manage(Arc::clone(&core));
    app.manage(Arc::clone(&google));
    app.manage(feeds);
    tray::show_settings(&handle, &settings);
    app.manage(Arc::new(WatchdogRuntime::default()));
    let window = create_window(&handle, flags, &data_dir)?;
    watchdog_runtime::attach(&handle, &window, WatchedWindow::Main);
    platform::attach(&handle, &window);
    platform::start_polling(&handle);
    let is_safe = shell.status().safe_mode.is_some();
    if !is_safe && google.status().state == GoogleAccountState::Connected {
        let google_start = Arc::clone(&google);
        tauri::async_runtime::spawn(async move {
            let _ = google_start.refresh_now(false).await;
        });
    }
    if !is_safe {
        start_reminders(&handle, &core);
    }
    let aux_data_dir = flags.data_dir.as_ref().map(|_| data_dir.clone());
    let island = IslandRuntime::start(
        handle.clone(),
        settings.island_enabled,
        is_safe,
        aux_data_dir.clone(),
    );
    app.manage(island);
    // The system backends of the island's Quick Controls. Debug builds get stand-ins for the power calls.
    app.manage(Arc::new(crate::controls::SystemControls::system()));
    app.manage(Arc::new(crate::widgets::WidgetsSampler::system()));
    {
        let icons = Arc::new(core.icon_store().memory_only());
        app.manage(Arc::new(crate::activeapp::ActiveAppService::new(
            {
                let icons = Arc::clone(&icons);
                Arc::new(move |path| icons.register(path))
            },
            {
                let icons = Arc::clone(&icons);
                Arc::new(move |key| icons.get(key).ok().map(|png| png.as_ref().clone()))
            },
            Arc::new(move || icons.clear()),
            settings.island_active_app && !is_safe,
        )));
    }
    {
        // Off until the owner has opted in; a safe-mode start never talks to the network for lyrics.
        let lyrics = Arc::new(crate::lyrics::LyricsService::system());
        if is_safe {
            lyrics.lock_off();
        }
        lyrics.set_enabled(settings.lyrics_enabled);
        app.manage(lyrics);
    }
    let media_app = handle.clone();
    app.manage(Arc::new(crate::media::MediaService::system(Arc::new(
        move |snapshot| {
            use tauri_specta::Event as _;
            let _ = crate::ipc::events::MediaChanged(snapshot).emit_to(&media_app, "island");
        },
    ))));
    let dock = DockRuntime::start(
        handle.clone(),
        Arc::clone(&core),
        &settings,
        is_safe,
        aux_data_dir,
    );
    app.manage(dock);
    let updates = UpdateRuntime::new(handle.clone(), &data_dir);
    updates.record(&HealthEvent::Launch {
        version: env!("CARGO_PKG_VERSION").to_owned(),
    });
    updates.spawn_scheduler();
    app.manage(updates);
    // The first `sync` starts the providers, unless this is safe mode.
    shell.start(&settings);
    Ok(())
}

/// The installer's unchecked-by-default box. Dev builds never turn autostart on, whatever the marker says.
fn apply_installer_choice(core: &Core, wants_autostart: bool, settings: Settings) -> Settings {
    if !wants_autostart || cfg!(debug_assertions) || tauri::is_dev() {
        return settings;
    }
    match core.change_setting(&SettingChange::Autostart(true)) {
        Ok(snapshot) => snapshot.values,
        Err(error) => {
            tracing::error!(%error, "the installer's autostart choice could not be saved");
            settings
        }
    }
}

fn launch(
    data_dir: &Path,
    flags: &LaunchFlags,
    is_shift_held: bool,
    installer_autostart: bool,
) -> Launch {
    let is_dev_build = cfg!(debug_assertions) || tauri::is_dev();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        is_dev_build,
        safe = flags.safe,
        window_mode = ?flags.window_mode,
        enable_autostart = flags.enable_autostart,
        ignored_arguments = flags.ignored,
        "start"
    );
    let boot = BootFile::in_dir(data_dir);
    let report = boot.record_start(now_ms());
    if report.was_reset {
        tracing::warn!("the boot file was not readable and was reset");
    }
    let safe_mode = reason_at_launch(flags.safe, is_shift_held, report.crash_loop);
    if let Some(reason) = safe_mode {
        tracing::warn!(?reason, "safe mode on");
    }
    Launch {
        policy: AutostartPolicy {
            is_dev_build,
            gate_passed: SAFE_MODE_GATE_PASSED,
            enable_flag: flags.enable_autostart || installer_autostart,
            is_elevated: desktop::is_elevated(),
            has_own_data_dir: flags.data_dir.is_some(),
        },
        window_mode_flag: flags.window_mode,
        boot,
        safe_mode,
    }
}

/// A broken database must not keep the shell from starting. The file stays as it is.
fn open_core(
    app: &AppHandle,
    data_dir: &Path,
    shell: &Shell,
) -> Result<(Core, Arc<GoogleService>, Arc<FeedsService>, Settings), CoreError> {
    let clipboard = Arc::new(AppClipboard(app.clone()));
    let host: Arc<Host> = Arc::new(crate::platform::native(clipboard));
    let icons = Arc::new(IconStore::new(
        Arc::clone(&host.icons),
        Some(data_dir.join(ICON_DIRECTORY)),
    ));
    let home = app.path().home_dir().unwrap_or_else(|error| {
        tracing::error!(%error, "there is no profile folder");
        data_dir.to_owned()
    });
    let open = |db: Result<Db, StoreError>| {
        let db = db?;
        let google = Arc::new(GoogleService::new_resolved(
            db.clone(),
            native_secret_store(),
            Arc::clone(&host),
            Arc::new(TauriGoogleEvents(app.clone())),
        ));
        let feeds = FeedsService::new(
            db.clone(),
            native_secret_store(),
            Arc::new(Fetcher::system()),
            Arc::clone(&google),
        );
        let factory = Arc::new(Catalog {
            home: home.clone(),
            git: crate::platform::find_git(),
            icons: Arc::clone(&icons),
            google: Arc::clone(&google),
        });
        let events = Box::new(TauriEvents(app.clone()));
        let core = Core::with_factory(db, events, Arc::clone(&host), factory, Arc::clone(&icons))?;
        let settings = core.settings()?.values;
        Ok::<_, CoreError>((core, google, feeds, settings))
    };
    let opened = open_safely(
        &data_dir.join(DATABASE_FILE),
        now_ms() / 1000,
        &OpenPolicy::default(),
    )
    .map(|opened| {
        if opened.notice == Some(OpenNotice::RecoveredFromCorruption) {
            shell.database_recovered();
        }
        opened.db
    });
    open(opened).or_else(|error| {
        tracing::error!(%error, "the database could not be opened");
        if matches!(error, CoreError::Store(StoreError::SchemaTooNew { .. })) {
            shell.database_too_new();
        } else {
            shell.database_failed();
        }
        open(Db::open_in_memory())
    })
}

fn create_window(
    app: &AppHandle,
    flags: &LaunchFlags,
    data_dir: &Path,
) -> Result<WebviewWindow, Box<dyn Error>> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == platform::MAIN_WINDOW)
        .ok_or("the main window is missing in tauri.conf.json")?;
    let builder = WebviewWindowBuilder::from_config(app, config)?;
    let builder = if flags.data_dir.is_some() {
        builder.data_directory(data_dir.join(WEBVIEW_DIRECTORY))
    } else {
        builder
    };
    Ok(builder.build()?)
}

/// Unix milliseconds; 0 if the system clock is before 1970.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0)
}

/// Starts the reminder service: one timer for the next reminder, a toast on Windows, nothing else polling.
/// Release builds register the app's own notification name; debug builds borrow PowerShell's (ADR-0038).
fn start_reminders(handle: &tauri::AppHandle, core: &Arc<Core>) {
    use crate::reminders::{Cause, ReminderService, SystemClock};
    use tauri_specta::Event as _;

    #[cfg(windows)]
    let notifier: Arc<dyn crate::reminders::Notifier> =
        Arc::new(crate::platform::windows::toast::WindowsToast::new(
            &handle.config().identifier,
            !cfg!(debug_assertions),
        ));
    #[cfg(not(windows))]
    let notifier: Arc<dyn crate::reminders::Notifier> =
        Arc::new(crate::reminders::notifier::UnsupportedNotifier);
    let service = Arc::new(ReminderService::new(
        core.database(),
        notifier,
        Arc::new(SystemClock),
    ));
    let changed = handle.clone();
    service.on_handled(Arc::new(move |_| {
        let _ = crate::ipc::events::TodosChanged.emit(&changed);
    }));
    handle.manage(Arc::clone(&service));
    service.rearm(Cause::Catchup);
    tauri::async_runtime::spawn(service.run());
}

//! The running app's handle on the taskbar guard (UI-8b, ADR-0039): the real taskbar plus the marker file in
//! the data directory, a background retry for a taskbar that is not there yet at sign-in, and the stand-alone
//! restore used by `--restore-taskbar`, the uninstaller and the panic hook.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

use super::taskbar::{
    hide_with_retry, retry_attempts, FileMarker, TaskbarApi, TaskbarError, TaskbarGuard,
    ENFORCE_INTERVAL, MARKER_FILE, RETRY_INTERVAL,
};

/// The folder Tauri uses for app data on Windows (`%APPDATA%\<identifier>`). The uninstaller and
/// `--restore-taskbar` run without Tauri, so they find the marker here.
pub const APP_IDENTIFIER: &str = "app.orbitos.shell";

pub fn default_data_dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(base).join(APP_IDENTIFIER))
}

impl<T: TaskbarApi + ?Sized> TaskbarApi for Box<T> {
    fn is_auto_hide(&self) -> Result<bool, TaskbarError> {
        (**self).is_auto_hide()
    }

    fn set_auto_hide(&self, on: bool) -> Result<(), TaskbarError> {
        (**self).set_auto_hide(on)
    }

    fn are_windows_hidden(&self) -> Result<bool, TaskbarError> {
        (**self).are_windows_hidden()
    }

    fn set_windows_hidden(&self, hidden: bool) -> Result<(), TaskbarError> {
        (**self).set_windows_hidden(hidden)
    }
}

type Guard = TaskbarGuard<Box<dyn TaskbarApi>, FileMarker>;

/// A taskbar that does not exist: Linux, and tests that must not touch anything.
pub struct NoTaskbar;

impl TaskbarApi for NoTaskbar {
    fn is_auto_hide(&self) -> Result<bool, TaskbarError> {
        Err(TaskbarError::Unsupported)
    }

    fn set_auto_hide(&self, _: bool) -> Result<(), TaskbarError> {
        Err(TaskbarError::Unsupported)
    }

    fn are_windows_hidden(&self) -> Result<bool, TaskbarError> {
        Err(TaskbarError::Unsupported)
    }

    fn set_windows_hidden(&self, _: bool) -> Result<(), TaskbarError> {
        Err(TaskbarError::Unsupported)
    }
}

fn system_api() -> Box<dyn TaskbarApi> {
    #[cfg(windows)]
    {
        Box::new(super::taskbar_win::WindowsTaskbar)
    }
    #[cfg(not(windows))]
    {
        Box::new(NoTaskbar)
    }
}

pub struct TaskbarService {
    guard: Arc<Guard>,
    /// What the controller wants right now. The retry thread stops when this turns false.
    is_wanted: Arc<AtomicBool>,
    /// Bumped by every `set_hidden`, so an older enforcement loop ends when a newer request arrives.
    generation: Arc<AtomicU64>,
}

impl TaskbarService {
    pub fn system(data_dir: &Path) -> Self {
        Self::with(system_api(), data_dir)
    }

    pub fn with(api: Box<dyn TaskbarApi>, data_dir: &Path) -> Self {
        Self {
            guard: Arc::new(TaskbarGuard::new(
                api,
                FileMarker(data_dir.join(MARKER_FILE)),
            )),
            is_wanted: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// First thing at startup: a marker means an earlier run did not get to put the taskbar back.
    pub fn recover_leftover(&self) {
        if !self.guard.has_marker() {
            return;
        }
        match self.guard.restore() {
            Ok(()) => {
                tracing::warn!("the taskbar was restored after an earlier run ended abruptly")
            }
            Err(error) => {
                tracing::warn!(%error, "the taskbar could not be restored yet");
                self.retry_restore();
            }
        }
    }

    /// The taskbar may not exist yet at sign-in: keep trying in the background (up to 30 seconds) while the
    /// marker is there and nobody wants the taskbar hidden.
    fn retry_restore(&self) {
        let guard = Arc::clone(&self.guard);
        let wanted = Arc::clone(&self.is_wanted);
        let spawned = thread::Builder::new()
            .name("taskbar-restore".to_owned())
            .spawn(move || {
                for _ in 0..retry_attempts() {
                    thread::sleep(RETRY_INTERVAL);
                    if wanted.load(Ordering::Acquire) || !guard.has_marker() {
                        return;
                    }
                    if guard.restore().is_ok() {
                        tracing::info!("the taskbar was restored after a retry");
                        return;
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "the taskbar restore could not be retried");
        }
    }

    /// Follows the controller. `true` hides the taskbar once it exists (retrying up to 30 seconds);
    /// `false` puts it back at once.
    pub fn set_hidden(&self, hidden: bool) {
        self.is_wanted.store(hidden, Ordering::Release);
        let mine = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if !hidden {
            self.restore_now();
            return;
        }
        let guard = Arc::clone(&self.guard);
        let wanted = Arc::clone(&self.is_wanted);
        let generation = Arc::clone(&self.generation);
        let spawned = thread::Builder::new()
            .name("taskbar-hide".to_owned())
            .spawn(move || {
                let still =
                    || wanted.load(Ordering::Acquire) && generation.load(Ordering::Acquire) == mine;
                let outcome = hide_with_retry(&guard, retry_attempts(), &thread::sleep, &still);
                tracing::info!(?outcome, "taskbar hidden");
                if outcome.is_err() {
                    return;
                }
                // The setting was turned off while the call ran: do not leave the change behind.
                if !wanted.load(Ordering::Acquire) {
                    let _ = guard.restore();
                    return;
                }
                // Explorer shows an auto-hidden taskbar again when the pointer reaches the screen edge.
                while still() {
                    thread::sleep(ENFORCE_INTERVAL);
                    if still() {
                        let _ = guard.enforce();
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "the taskbar could not be handled in the background");
        }
    }

    /// Exit, window mode, safe mode: the taskbar goes back right now.
    pub fn restore_now(&self) {
        self.is_wanted.store(false, Ordering::Release);
        if let Err(error) = self.guard.restore() {
            tracing::warn!(%error, "the taskbar was not restored");
            self.retry_restore();
        }
    }

    /// `TaskbarCreated`: Explorer restarted.
    pub fn reapply(&self) {
        if let Err(error) = self.guard.reapply() {
            tracing::warn!(%error, "the taskbar setting was not applied again");
        }
    }

    pub fn has_marker(&self) -> bool {
        self.guard.has_marker()
    }
}

/// No app, no window: puts the taskbar back if a marker says Orbit changed it. For `--restore-taskbar`,
/// the uninstaller and the panic hook. Returns true when nothing is left to restore.
pub fn restore_from_marker(api: Box<dyn TaskbarApi>, data_dir: &Path) -> bool {
    let guard: Guard = TaskbarGuard::new(api, FileMarker(data_dir.join(MARKER_FILE)));
    guard.restore().is_ok()
}

/// The real thing, in the default data directory. A machine without a data directory has nothing to restore.
pub fn restore_system(data_dir: Option<&Path>) -> bool {
    let fallback = default_data_dir();
    match data_dir.map(Path::to_path_buf).or(fallback) {
        Some(directory) => restore_from_marker(system_api(), &directory),
        None => true,
    }
}

/// A panic anywhere puts the taskbar back before the default handler runs.
pub fn install_panic_restore(data_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = restore_from_marker(system_api(), &data_dir);
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Fake(Arc<Mutex<bool>>);

    impl TaskbarApi for Fake {
        fn is_auto_hide(&self) -> Result<bool, TaskbarError> {
            Ok(*self.0.lock().unwrap())
        }

        fn set_auto_hide(&self, on: bool) -> Result<(), TaskbarError> {
            *self.0.lock().unwrap() = on;
            Ok(())
        }

        fn are_windows_hidden(&self) -> Result<bool, TaskbarError> {
            Ok(false)
        }

        fn set_windows_hidden(&self, _: bool) -> Result<(), TaskbarError> {
            Ok(())
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("orbit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_leftover_marker_is_restored_by_the_stand_alone_mode() {
        let dir = temp_dir("restore");
        let state = Arc::new(Mutex::new(false));
        let service = TaskbarService::with(Box::new(Fake(Arc::clone(&state))), &dir);
        service.guard.hide().unwrap();
        assert!(*state.lock().unwrap());
        // The app died here. `--restore-taskbar` runs with a new guard and the same files.
        assert!(restore_from_marker(
            Box::new(Fake(Arc::clone(&state))),
            &dir
        ));
        assert!(!*state.lock().unwrap());
        assert!(!service.has_marker());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn startup_recovery_does_nothing_without_a_marker() {
        let dir = temp_dir("startup");
        let state = Arc::new(Mutex::new(true));
        let service = TaskbarService::with(Box::new(Fake(Arc::clone(&state))), &dir);
        service.recover_leftover();
        assert!(*state.lock().unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_now_without_a_hide_changes_nothing() {
        let dir = temp_dir("noop");
        let state = Arc::new(Mutex::new(true));
        let service = TaskbarService::with(Box::new(Fake(Arc::clone(&state))), &dir);
        service.restore_now();
        assert!(*state.lock().unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! `orbit-os.exe --cleanup`: what the uninstaller calls before it deletes the program (M11, ADR-0033).
//! No window, no network, no database. It removes the Run entry and every `OrbitOS:` entry from Credential
//! Manager (Google refresh token and client secret, calendar feed links) and exits. User data (database, logs, backups) is the uninstaller's own, separate choice.
//!
//! Called from `lib::run` before Tauri starts. Both steps always run, so a failure of one never leaves the other.

use std::path::Path;

use crate::google::token::refresh_token_key;
use crate::secrets::{google_client_secret_key, remove_all, SecretStore};
use crate::shell::autostart::AutostartEntry;
use crate::shell::flags::{self, StandaloneAction};

pub const CLEANUP_FLAG: &str = flags::CLEANUP;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub autostart_removed: bool,
    pub token_removed: bool,
    /// The taskbar is as the owner left it (nothing to restore, or restored).
    pub taskbar_restored: bool,
}

impl CleanupReport {
    pub fn exit_code(self) -> i32 {
        i32::from(!(self.autostart_removed && self.token_removed && self.taskbar_restored))
    }
}

/// True when any valid position in `arguments` asks for the cleanup mode (FIX-1: order-independent).
pub fn is_cleanup_request<I: IntoIterator<Item = String>>(arguments: I) -> bool {
    flags::parse(arguments, None).action == Some(StandaloneAction::Cleanup)
}

pub fn run(
    entry: &dyn AutostartEntry,
    secrets: &dyn SecretStore,
    restore_taskbar: &dyn Fn() -> bool,
) -> CleanupReport {
    // First: whatever else fails, the owner gets the Windows view back (ADR-0039).
    let taskbar_restored = restore_taskbar();
    let autostart_removed = entry.disable().is_ok();
    // Windows lists every OrbitOS: entry. A backend that cannot list still gets the two fixed Google keys.
    let known = [refresh_token_key(), google_client_secret_key()];
    let token_removed = remove_all(secrets, &known) == 0;
    CleanupReport {
        autostart_removed,
        token_removed,
        taskbar_restored,
    }
}

/// The real thing for `lib::run`. Returns the process exit code.
pub fn run_real() -> i32 {
    run_real_with_data_dir(None)
}

/// Runs cleanup using an optional `--data-dir` for taskbar-marker lookup.
#[cfg(windows)]
pub fn run_real_with_data_dir(data_dir: Option<&Path>) -> i32 {
    use crate::shell::autostart::ENTRY_NAME;
    use crate::shell::run_key::{RunKeyEntry, WindowsRunRegistry, RUN_SUBKEY};

    let exe = std::env::current_exe().unwrap_or_default();
    let entry = RunKeyEntry::new(WindowsRunRegistry::new(RUN_SUBKEY), ENTRY_NAME, exe);
    let restore = || crate::shell::taskbar_service::restore_system(data_dir);
    run(
        &entry,
        crate::secrets::native_secret_store().as_ref(),
        &restore,
    )
    .exit_code()
}

#[cfg(not(windows))]
pub fn run_real_with_data_dir(_data_dir: Option<&Path>) -> i32 {
    // Without a running secret service the token delete reports failure, so the exit code is 1 there even
    // though nothing was stored. Both steps still run.
    let Ok(entry) = crate::shell::xdg_autostart::from_environment() else {
        return 1;
    };
    run(
        &entry,
        crate::secrets::native_secret_store().as_ref(),
        &|| true,
    )
    .exit_code()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{SecretError, SecretKey, SecretValue};
    use std::cell::RefCell;
    use std::sync::Mutex;

    struct Entry {
        fails: bool,
        calls: RefCell<u32>,
    }
    impl AutostartEntry for Entry {
        fn enable(&self) -> Result<(), String> {
            Ok(())
        }
        fn disable(&self) -> Result<(), String> {
            *self.calls.borrow_mut() += 1;
            if self.fails {
                Err("denied".to_owned())
            } else {
                Ok(())
            }
        }
        fn is_enabled(&self) -> Result<bool, String> {
            Ok(false)
        }
    }

    struct Store {
        fails: bool,
        deleted: Mutex<Vec<SecretKey>>,
    }
    impl SecretStore for Store {
        fn get(&self, _: &SecretKey) -> Result<Option<SecretValue>, SecretError> {
            Ok(None)
        }
        fn set(&self, _: &SecretKey, _: SecretValue) -> Result<(), SecretError> {
            Ok(())
        }
        fn delete(&self, key: &SecretKey) -> Result<(), SecretError> {
            self.deleted.lock().unwrap().push(key.clone());
            if self.fails {
                Err(SecretError::Unavailable)
            } else {
                Ok(())
            }
        }
    }

    fn entry(fails: bool) -> Entry {
        Entry {
            fails,
            calls: RefCell::new(0),
        }
    }

    fn store(fails: bool) -> Store {
        Store {
            fails,
            deleted: Mutex::new(Vec::new()),
        }
    }

    #[test]
    fn removes_the_run_entry_and_the_google_token() {
        let (entry, store) = (entry(false), store(false));
        let report = run(&entry, &store, &|| true);
        assert_eq!(report.exit_code(), 0);
        assert_eq!(*entry.calls.borrow(), 1);
        assert_eq!(
            store.deleted.lock().unwrap().as_slice(),
            [refresh_token_key(), google_client_secret_key()]
        );
    }

    #[test]
    fn a_failing_step_does_not_stop_the_other() {
        let (failing_entry, working_store) = (entry(true), store(false));
        let report = run(&failing_entry, &working_store, &|| true);
        assert!(!report.autostart_removed && report.token_removed);
        assert_eq!(report.exit_code(), 1);

        let (working_entry, failing_store) = (entry(false), store(true));
        let report = run(&working_entry, &failing_store, &|| true);
        assert!(report.autostart_removed && !report.token_removed);
        assert_eq!(*working_entry.calls.borrow(), 1);
    }

    #[test]
    fn the_taskbar_is_restored_first_and_a_failure_shows_in_the_exit_code() {
        let (entry, store) = (entry(false), store(false));
        let order = RefCell::new(Vec::new());
        let restore = || {
            order.borrow_mut().push(*entry.calls.borrow());
            false
        };
        let report = run(&entry, &store, &restore);
        // The Run entry had not been touched yet when the taskbar step ran.
        assert_eq!(*order.borrow(), [0]);
        assert!(!report.taskbar_restored);
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn cleanup_flag_is_recognized_in_any_position_and_rejects_values() {
        let args = |list: &[&str]| {
            list.iter()
                .map(|item| (*item).to_owned())
                .collect::<Vec<_>>()
        };
        let dir = std::env::temp_dir();
        let dir_str = dir.to_str().unwrap();
        assert!(is_cleanup_request(args(&["--cleanup"])));
        assert!(is_cleanup_request(args(&[
            "--data-dir",
            dir_str,
            "--cleanup"
        ])));
        assert!(is_cleanup_request(args(&[
            "--cleanup",
            "--data-dir",
            dir_str
        ])));
        assert!(!is_cleanup_request(args(&[])));
        assert!(!is_cleanup_request(args(&["--cleanup=1"])));
    }
}

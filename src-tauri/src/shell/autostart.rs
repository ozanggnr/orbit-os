//! Autostart (the project plan §1.5): when the per-user Run entry may be written, and by whom.
//! A broken shell that starts at login can lock the owner out, so every path here prefers "off".

use serde::{Deserialize, Serialize};
use specta::Type;

/// Name of the value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub const ENTRY_NAME: &str = "Orbit OS";

/// The safe-mode gate of M6 passed (docs/adr/0014-safe-mode.md). While it is false, a release
/// build needs `--enable-autostart` as well. Changing it needs an ADR.
pub const SAFE_MODE_GATE_PASSED: bool = true;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum AutostartStatus {
    /// This build or this process must not register it.
    Unavailable,
    Off,
    On,
    /// The registry could not be read or written.
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutostartPolicy {
    pub is_dev_build: bool,
    pub gate_passed: bool,
    /// `--enable-autostart` or `ORBIT_AUTOSTART=1`.
    pub enable_flag: bool,
    /// An elevated process would write a machine-wide entry instead of the per-user one.
    pub is_elevated: bool,
    /// `--data-dir`: a test run. The entry belongs to the normal app data and is left alone.
    pub has_own_data_dir: bool,
}

impl AutostartPolicy {
    pub fn may_register(&self) -> bool {
        self.may_touch_entry() && !self.is_elevated && (self.gate_passed || self.enable_flag)
    }

    fn may_touch_entry(&self) -> bool {
        !self.is_dev_build && !self.has_own_data_dir
    }
}

/// The registration itself. The plugin implements it; tests use a fake.
pub trait AutostartEntry {
    fn enable(&self) -> Result<(), String>;
    fn disable(&self) -> Result<(), String>;
    /// False also when the user turned the entry off in the Task Manager.
    fn is_enabled(&self) -> Result<bool, String>;
}

/// Carries out the owner's choice (onboarding, settings, safe mode).
pub fn apply(policy: AutostartPolicy, wanted: bool, entry: &dyn AutostartEntry) -> AutostartStatus {
    if !policy.may_touch_entry() {
        return AutostartStatus::Unavailable;
    }
    // Removing is always allowed, also where registering is not.
    let changed = match (wanted, policy.may_register()) {
        (false, _) => entry.disable(),
        (true, true) => entry.enable(),
        (true, false) => Ok(()),
    };
    match changed {
        Ok(()) => status(policy, entry),
        Err(error) => {
            tracing::warn!(%error, wanted, "autostart could not be changed");
            AutostartStatus::Failed
        }
    }
}

/// Runs at every start. It never registers on its own: the entry may be missing because the user
/// removed it or turned it off in the Task Manager. Only `--enable-autostart` writes it again.
pub fn at_startup(
    policy: AutostartPolicy,
    wanted: bool,
    entry: &dyn AutostartEntry,
) -> AutostartStatus {
    let is_stale = !wanted && status(policy, entry) == AutostartStatus::On;
    let is_requested = wanted && policy.enable_flag;
    if is_stale || is_requested {
        apply(policy, wanted, entry)
    } else {
        status(policy, entry)
    }
}

/// Reads the entry and changes nothing.
pub fn status(policy: AutostartPolicy, entry: &dyn AutostartEntry) -> AutostartStatus {
    if !policy.may_touch_entry() {
        return AutostartStatus::Unavailable;
    }
    match entry.is_enabled() {
        Ok(true) => AutostartStatus::On,
        Ok(false) if policy.may_register() => AutostartStatus::Off,
        Ok(false) => AutostartStatus::Unavailable,
        Err(error) => {
            tracing::warn!(%error, "autostart could not be read");
            AutostartStatus::Failed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct FakeEntry {
        enabled: Cell<bool>,
        fails: bool,
        calls: RefCell<Vec<&'static str>>,
    }

    impl FakeEntry {
        fn change(&self, name: &'static str, enabled: bool) -> Result<(), String> {
            self.calls.borrow_mut().push(name);
            if self.fails {
                return Err("denied".to_owned());
            }
            self.enabled.set(enabled);
            Ok(())
        }
    }

    impl AutostartEntry for FakeEntry {
        fn enable(&self) -> Result<(), String> {
            self.change("enable", true)
        }
        fn disable(&self) -> Result<(), String> {
            self.change("disable", false)
        }
        fn is_enabled(&self) -> Result<bool, String> {
            Ok(self.enabled.get())
        }
    }

    const RELEASE: AutostartPolicy = AutostartPolicy {
        is_dev_build: false,
        gate_passed: true,
        enable_flag: false,
        is_elevated: false,
        has_own_data_dir: false,
    };

    #[test]
    fn a_dev_build_never_touches_the_registry() {
        for (gate_passed, enable_flag) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let policy = AutostartPolicy {
                is_dev_build: true,
                gate_passed,
                enable_flag,
                is_elevated: false,
                has_own_data_dir: false,
            };
            let entry = FakeEntry::default();
            for wanted in [true, false] {
                let unavailable = AutostartStatus::Unavailable;
                assert_eq!(apply(policy, wanted, &entry), unavailable);
                assert_eq!(at_startup(policy, wanted, &entry), unavailable);
            }
            assert!(entry.calls.borrow().is_empty());
        }
    }

    #[test]
    fn a_run_with_its_own_data_never_touches_the_entry_of_the_owner() {
        let test_run = AutostartPolicy {
            has_own_data_dir: true,
            enable_flag: true,
            ..RELEASE
        };
        let entry = FakeEntry::default();
        entry.enabled.set(true);
        for wanted in [true, false] {
            let unavailable = AutostartStatus::Unavailable;
            assert_eq!(apply(test_run, wanted, &entry), unavailable);
            assert_eq!(at_startup(test_run, wanted, &entry), unavailable);
        }
        assert!(entry.calls.borrow().is_empty());
    }

    #[test]
    fn before_the_gate_a_release_build_needs_the_flag() {
        let closed = AutostartPolicy {
            gate_passed: false,
            ..RELEASE
        };
        let entry = FakeEntry::default();
        assert_eq!(apply(closed, true, &entry), AutostartStatus::Unavailable);
        assert!(entry.calls.borrow().is_empty());

        let flagged = AutostartPolicy {
            enable_flag: true,
            ..closed
        };
        assert_eq!(apply(flagged, true, &entry), AutostartStatus::On);
    }

    #[test]
    fn an_elevated_process_removes_but_never_registers() {
        let elevated = AutostartPolicy {
            is_elevated: true,
            enable_flag: true,
            ..RELEASE
        };
        let entry = FakeEntry::default();
        apply(elevated, true, &entry);
        assert!(entry.calls.borrow().is_empty());
        apply(elevated, false, &entry);
        assert_eq!(*entry.calls.borrow(), ["disable"]);
    }

    #[test]
    fn the_owners_choice_is_carried_out_after_the_gate() {
        let entry = FakeEntry::default();
        assert_eq!(apply(RELEASE, true, &entry), AutostartStatus::On);
        assert_eq!(apply(RELEASE, false, &entry), AutostartStatus::Off);
    }

    #[test]
    fn a_start_never_registers_again_without_the_flag() {
        let entry = FakeEntry::default();
        assert_eq!(at_startup(RELEASE, true, &entry), AutostartStatus::Off);
        assert!(entry.calls.borrow().is_empty());

        let flagged = AutostartPolicy {
            enable_flag: true,
            ..RELEASE
        };
        assert_eq!(at_startup(flagged, false, &entry), AutostartStatus::Off);
        assert!(entry.calls.borrow().is_empty());
        assert_eq!(at_startup(flagged, true, &entry), AutostartStatus::On);
    }

    #[test]
    fn a_leftover_entry_is_removed_at_startup() {
        let entry = FakeEntry::default();
        entry.enabled.set(true);
        assert_eq!(at_startup(RELEASE, false, &entry), AutostartStatus::Off);
        assert_eq!(*entry.calls.borrow(), ["disable"]);
    }

    #[test]
    fn a_registry_error_is_a_status_not_a_panic() {
        let entry = FakeEntry {
            fails: true,
            ..FakeEntry::default()
        };
        assert_eq!(apply(RELEASE, true, &entry), AutostartStatus::Failed);
    }
}

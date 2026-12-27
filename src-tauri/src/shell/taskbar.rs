//! Windows taskbar auto-hide with a guaranteed way back (UI-8b, ADR-0039).
//!
//! Desktop mode can switch the primary taskbar to auto-hide so Orbit owns the whole screen. The rules:
//! only change the taskbar if auto-hide was off, write a marker file *before* the change, and clear it
//! only after the old state is back. A crash, a kill from Task Manager or a power cut therefore leaves a
//! marker that the next start (or `orbit-os.exe --restore-taskbar`, or the uninstaller) turns into a
//! restore. The marker is only ever written when auto-hide was off, so "prior state" is always off; the
//! field is kept so the file says what it means and a future change cannot silently invert it.
//!
//! Everything here is safe code over two small traits. `taskbar_win` is the real taskbar; tests use fakes.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const MARKER_FILE: &str = "taskbar-marker.json";
/// At sign-in Explorer can be late. Retry for this long before giving up (the taskbar stays untouched).
pub const FIND_TIMEOUT: Duration = Duration::from_secs(30);
pub const RETRY_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TaskbarError {
    #[error("no taskbar was found")]
    NotFound,
    #[error("the taskbar refused the change")]
    Refused,
    #[error("the marker file could not be written")]
    Marker,
    #[error("not supported on this platform")]
    Unsupported,
}

/// The primary taskbar, seen from here. Secondary taskbars are never touched.
pub trait TaskbarApi: Send + Sync {
    fn is_auto_hide(&self) -> Result<bool, TaskbarError>;
    fn set_auto_hide(&self, on: bool) -> Result<(), TaskbarError>;
}

/// "Orbit changed the taskbar; this was the state before."
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub prior_auto_hide: bool,
}

pub trait MarkerStore: Send + Sync {
    /// `None` when there is no marker. A marker that cannot be read counts as one with the prior state
    /// off, because that is the only state Orbit ever changes.
    fn read(&self) -> Option<Marker>;
    /// Like `read`, but a marker that exists and cannot be read is an error. `hide` uses it: guessing there
    /// could record a wrong prior state or skip the marker.
    fn read_strict(&self) -> Result<Option<Marker>, TaskbarError> {
        Ok(self.read())
    }
    fn write(&self, marker: Marker) -> Result<(), TaskbarError>;
    fn clear(&self) -> Result<(), TaskbarError>;
}

/// The marker as a small JSON file in the data directory.
pub struct FileMarker(pub PathBuf);

impl MarkerStore for FileMarker {
    fn read(&self) -> Option<Marker> {
        let text = match std::fs::read_to_string(&self.0) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => return Some(Marker::default_prior()),
        };
        Some(serde_json::from_str(&text).unwrap_or_else(|_| Marker::default_prior()))
    }

    fn read_strict(&self) -> Result<Option<Marker>, TaskbarError> {
        match std::fs::read_to_string(&self.0) {
            Ok(text) => Ok(Some(
                serde_json::from_str(&text).unwrap_or_else(|_| Marker::default_prior()),
            )),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(TaskbarError::Marker),
        }
    }

    fn write(&self, marker: Marker) -> Result<(), TaskbarError> {
        let json = serde_json::to_string(&marker).map_err(|_| TaskbarError::Marker)?;
        if let Some(parent) = self.0.parent() {
            std::fs::create_dir_all(parent).map_err(|_| TaskbarError::Marker)?;
        }
        std::fs::write(&self.0, json).map_err(|_| TaskbarError::Marker)
    }

    fn clear(&self) -> Result<(), TaskbarError> {
        match std::fs::remove_file(&self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(TaskbarError::Marker),
        }
    }
}

impl Marker {
    fn default_prior() -> Self {
        Self {
            prior_auto_hide: false,
        }
    }
}

/// What `hide` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HideOutcome {
    /// Auto-hide is now on because of Orbit, and the marker says how to undo it.
    Changed,
    /// Auto-hide was on before Orbit started. Nothing was changed, so nothing will be restored.
    AlreadyOn,
}

#[derive(Default)]
struct State {
    /// Orbit holds the taskbar in auto-hide right now.
    is_active: bool,
}

pub struct TaskbarGuard<A, S> {
    api: A,
    store: S,
    state: Mutex<State>,
}

impl<A: TaskbarApi, S: MarkerStore> TaskbarGuard<A, S> {
    pub fn new(api: A, store: S) -> Self {
        Self {
            api,
            store,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// True while Orbit is the reason the taskbar hides.
    pub fn is_active(&self) -> bool {
        self.state().is_active
    }

    pub fn has_marker(&self) -> bool {
        self.store.read().is_some()
    }

    /// Turns auto-hide on. Safe to call again: the prior state is never read a second time while a marker
    /// exists, so a second call (or a second start) cannot mistake Orbit's own change for the user's choice.
    pub fn hide(&self) -> Result<HideOutcome, TaskbarError> {
        let mut state = self.state();
        let mut wrote_marker = false;
        if self.store.read_strict()?.is_none() {
            if self.api.is_auto_hide()? {
                state.is_active = false;
                return Ok(HideOutcome::AlreadyOn);
            }
            // Before the change: if the process dies right after it, the marker is already there.
            self.store.write(Marker::default_prior())?;
            wrote_marker = true;
        }
        if let Err(error) = self.api.set_auto_hide(true) {
            // Nothing changed, so there is nothing to undo. An older marker (a crash leftover) stays: the
            // taskbar may still be hiding because of it.
            if wrote_marker {
                let _ = self.store.clear();
            }
            return Err(error);
        }
        state.is_active = true;
        Ok(HideOutcome::Changed)
    }

    /// Puts the taskbar back exactly as it was. No marker means Orbit changed nothing. When the taskbar cannot
    /// be found the marker stays, so a later call or start tries again.
    pub fn restore(&self) -> Result<(), TaskbarError> {
        let mut state = self.state();
        let Some(marker) = self.store.read() else {
            state.is_active = false;
            return Ok(());
        };
        self.api.set_auto_hide(marker.prior_auto_hide)?;
        self.store.clear()?;
        state.is_active = false;
        Ok(())
    }

    /// After Explorer restarted (`TaskbarCreated`): the new taskbar may have forgotten the setting.
    pub fn reapply(&self) -> Result<(), TaskbarError> {
        if !self.state().is_active {
            return Ok(());
        }
        if self.api.is_auto_hide()? {
            return Ok(());
        }
        // A panic hook may have cleared the marker while this guard stayed active: write it again first.
        if self.store.read().is_none() {
            self.store.write(Marker::default_prior())?;
        }
        self.api.set_auto_hide(true)
    }
}

/// Calls `hide` until the taskbar exists, for at most `attempts` tries. `is_still_wanted` is asked before
/// each retry, so a setting that was turned off meanwhile stops the loop. Any error other than "not found"
/// ends it at once.
pub fn hide_with_retry<A: TaskbarApi, S: MarkerStore>(
    guard: &TaskbarGuard<A, S>,
    attempts: u32,
    sleep: &dyn Fn(Duration),
    is_still_wanted: &dyn Fn() -> bool,
) -> Result<HideOutcome, TaskbarError> {
    let mut last = TaskbarError::NotFound;
    for attempt in 0..attempts.max(1) {
        if attempt > 0 {
            sleep(RETRY_INTERVAL);
            if !is_still_wanted() {
                return Err(last);
            }
        }
        match guard.hide() {
            Err(TaskbarError::NotFound) => last = TaskbarError::NotFound,
            other => return other,
        }
    }
    Err(last)
}

pub fn retry_attempts() -> u32 {
    u32::try_from(FIND_TIMEOUT.as_secs() / RETRY_INTERVAL.as_secs().max(1)).unwrap_or(30)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Arc;

    /// `None` means there is no taskbar.
    #[derive(Clone, Default)]
    struct FakeApi {
        state: Arc<Mutex<Option<bool>>>,
        refuse_set: Arc<Mutex<bool>>,
        calls: Arc<Mutex<Vec<bool>>>,
    }

    impl FakeApi {
        fn with(state: Option<bool>) -> Self {
            Self {
                state: Arc::new(Mutex::new(state)),
                ..Self::default()
            }
        }
        fn now(&self) -> Option<bool> {
            *self.state.lock().unwrap()
        }
    }

    impl TaskbarApi for FakeApi {
        fn is_auto_hide(&self) -> Result<bool, TaskbarError> {
            self.now().ok_or(TaskbarError::NotFound)
        }
        fn set_auto_hide(&self, on: bool) -> Result<(), TaskbarError> {
            if *self.refuse_set.lock().unwrap() {
                return Err(TaskbarError::Refused);
            }
            let mut state = self.state.lock().unwrap();
            if state.is_none() {
                return Err(TaskbarError::NotFound);
            }
            *state = Some(on);
            self.calls.lock().unwrap().push(on);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct MemMarker {
        marker: Arc<Mutex<Option<Marker>>>,
        fails: Arc<Mutex<bool>>,
    }

    impl MarkerStore for MemMarker {
        fn read(&self) -> Option<Marker> {
            *self.marker.lock().unwrap()
        }
        fn write(&self, marker: Marker) -> Result<(), TaskbarError> {
            if *self.fails.lock().unwrap() {
                return Err(TaskbarError::Marker);
            }
            *self.marker.lock().unwrap() = Some(marker);
            Ok(())
        }
        fn clear(&self) -> Result<(), TaskbarError> {
            *self.marker.lock().unwrap() = None;
            Ok(())
        }
    }

    fn guard(state: Option<bool>) -> (TaskbarGuard<FakeApi, MemMarker>, FakeApi, MemMarker) {
        let (api, store) = (FakeApi::with(state), MemMarker::default());
        (TaskbarGuard::new(api.clone(), store.clone()), api, store)
    }

    #[test]
    fn hides_a_taskbar_that_was_off_and_restores_it_exactly() {
        let (guard, api, store) = guard(Some(false));
        assert_eq!(guard.hide(), Ok(HideOutcome::Changed));
        assert_eq!(api.now(), Some(true));
        assert!(store.read().is_some());
        assert_eq!(guard.restore(), Ok(()));
        assert_eq!(api.now(), Some(false));
        assert!(store.read().is_none());
        assert!(!guard.is_active());
    }

    #[test]
    fn leaves_an_auto_hide_taskbar_alone_and_restores_nothing() {
        let (guard, api, store) = guard(Some(true));
        assert_eq!(guard.hide(), Ok(HideOutcome::AlreadyOn));
        assert!(store.read().is_none());
        assert_eq!(guard.restore(), Ok(()));
        assert_eq!(api.now(), Some(true));
        assert!(api.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_crash_leftover_is_restored_before_the_next_hide() {
        let (guard, api, store) = guard(Some(true));
        store.write(Marker::default_prior()).unwrap();
        // The next start: restore first, then hide again.
        assert_eq!(guard.restore(), Ok(()));
        assert_eq!(api.now(), Some(false));
        assert_eq!(guard.hide(), Ok(HideOutcome::Changed));
        assert_eq!(*api.calls.lock().unwrap(), [false, true]);
        assert!(store.read().is_some());
    }

    #[test]
    fn a_second_hide_keeps_the_first_prior_state() {
        let (guard, api, store) = guard(Some(false));
        guard.hide().unwrap();
        // Auto-hide is on now, but because of Orbit: a second call must not call that the user's choice.
        assert_eq!(guard.hide(), Ok(HideOutcome::Changed));
        assert_eq!(store.read(), Some(Marker::default_prior()));
        guard.restore().unwrap();
        assert_eq!(api.now(), Some(false));
    }

    #[test]
    fn a_second_guard_after_a_double_start_still_restores() {
        let (first, api, store) = guard(Some(false));
        first.hide().unwrap();
        let second = TaskbarGuard::new(api.clone(), store.clone());
        assert_eq!(second.hide(), Ok(HideOutcome::Changed));
        assert_eq!(second.restore(), Ok(()));
        assert_eq!(api.now(), Some(false));
    }

    #[test]
    fn explorer_restart_applies_the_setting_again() {
        let (guard, api, _) = guard(Some(false));
        guard.hide().unwrap();
        *api.state.lock().unwrap() = Some(false); // the new taskbar forgot it
        assert_eq!(guard.reapply(), Ok(()));
        assert_eq!(api.now(), Some(true));
    }

    #[test]
    fn a_failed_hide_keeps_a_marker_it_did_not_write() {
        let (guard, api, store) = guard(None);
        store.write(Marker::default_prior()).unwrap(); // crash leftover
        assert_eq!(guard.hide(), Err(TaskbarError::NotFound));
        assert!(store.read().is_some());
        assert_eq!(api.now(), None);
    }

    #[test]
    fn reapply_writes_the_marker_again_when_something_cleared_it() {
        let (guard, api, store) = guard(Some(false));
        guard.hide().unwrap();
        store.clear().unwrap(); // a panic hook restored and cleared
        *api.state.lock().unwrap() = Some(false);
        assert_eq!(guard.reapply(), Ok(()));
        assert_eq!(api.now(), Some(true));
        assert!(store.read().is_some());
    }

    #[test]
    fn reapply_does_nothing_when_orbit_is_not_hiding_the_taskbar() {
        let (guard, api, _) = guard(Some(false));
        assert_eq!(guard.reapply(), Ok(()));
        assert_eq!(api.now(), Some(false));
    }

    #[test]
    fn no_taskbar_means_no_change_and_no_marker() {
        let (guard, _, store) = guard(None);
        assert_eq!(guard.hide(), Err(TaskbarError::NotFound));
        assert!(store.read().is_none());
        assert_eq!(guard.restore(), Ok(()));
    }

    #[test]
    fn a_marker_that_cannot_be_written_stops_the_change() {
        let (guard, api, store) = guard(Some(false));
        *store.fails.lock().unwrap() = true;
        assert_eq!(guard.hide(), Err(TaskbarError::Marker));
        assert_eq!(api.now(), Some(false));
    }

    #[test]
    fn a_refused_change_leaves_no_marker() {
        let (guard, api, store) = guard(Some(false));
        *api.refuse_set.lock().unwrap() = true;
        assert_eq!(guard.hide(), Err(TaskbarError::Refused));
        assert!(store.read().is_none());
    }

    #[test]
    fn a_restore_that_cannot_find_the_taskbar_keeps_the_marker() {
        let (guard, api, store) = guard(Some(false));
        guard.hide().unwrap();
        *api.state.lock().unwrap() = None; // Explorer is gone
        assert_eq!(guard.restore(), Err(TaskbarError::NotFound));
        assert!(store.read().is_some());
        *api.state.lock().unwrap() = Some(true);
        assert_eq!(guard.restore(), Ok(()));
        assert_eq!(api.now(), Some(false));
        assert!(store.read().is_none());
    }

    #[test]
    fn turning_the_setting_off_while_running_restores() {
        let (guard, api, _) = guard(Some(false));
        guard.hide().unwrap();
        guard.restore().unwrap();
        assert_eq!(api.now(), Some(false));
        assert_eq!(guard.reapply(), Ok(())); // inactive again: no new hide
        assert_eq!(api.now(), Some(false));
    }

    #[test]
    fn retry_waits_for_a_late_taskbar() {
        let (guard, api, _) = guard(None);
        let sleeps = Cell::new(0_u32);
        let sleep = |_: Duration| {
            sleeps.set(sleeps.get() + 1);
            if sleeps.get() == 3 {
                *api.state.lock().unwrap() = Some(false);
            }
        };
        let outcome = hide_with_retry(&guard, 30, &sleep, &|| true);
        assert_eq!(outcome, Ok(HideOutcome::Changed));
        assert_eq!(sleeps.get(), 3);
    }

    #[test]
    fn retry_gives_up_after_the_time_limit_and_touches_nothing() {
        let (guard, _, store) = guard(None);
        let outcome = hide_with_retry(&guard, retry_attempts(), &|_| {}, &|| true);
        assert_eq!(outcome, Err(TaskbarError::NotFound));
        assert!(store.read().is_none());
    }

    #[test]
    fn retry_stops_when_the_setting_was_turned_off() {
        let (guard, _, _) = guard(None);
        let outcome = hide_with_retry(&guard, 30, &|_| {}, &|| false);
        assert_eq!(outcome, Err(TaskbarError::NotFound));
    }

    #[test]
    fn the_file_marker_round_trips_and_reads_garbage_as_prior_off() {
        let dir = std::env::temp_dir().join(format!("orbit-taskbar-{}", std::process::id()));
        let store = FileMarker(dir.join(MARKER_FILE));
        assert_eq!(store.read(), None);
        store.write(Marker::default_prior()).unwrap();
        assert_eq!(store.read(), Some(Marker::default_prior()));
        std::fs::write(&store.0, "not json").unwrap();
        assert_eq!(store.read(), Some(Marker::default_prior()));
        store.clear().unwrap();
        assert_eq!(store.read(), None);
        store.clear().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}

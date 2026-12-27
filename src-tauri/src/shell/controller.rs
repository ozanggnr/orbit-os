//! Connects the pure parts of the shell. Inputs may come from any thread and only change the model.
//! `sync` then makes the desktop match the model. It runs on the main thread only and always reads
//! the newest model, so it does not matter in which order two threads ask for it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::autostart::{self, AutostartEntry, AutostartPolicy, AutostartStatus};
use super::desktop_mode::{auto_is_desktop, close_action, taskbar_wanted, CloseAction};
use super::flags;
use super::hotkeys::{HotkeyAction, Hotkeys, Registrar};
use super::resting_trim::RestingTrim;
use super::safe_mode::{BootFile, SafeModeReason, StartupNotice};
use super::visibility::{visibility, Visibility, WindowFacts};
use super::window_state::{Input, Machine, ShellState, SystemClock};
use super::{resolve_window_mode, DesktopChoice, WindowMode, WindowModeChoice};
use crate::store::settings::{DockHotkeyModifier, Settings};

/// Applying a state can cause new inputs (focus moves). This many rounds settle all of them.
const MAX_SYNC_ROUNDS: usize = 8;

/// What the frontend knows about the shell. Returned by `shell_status` and sent as `shell:state`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShellStatus {
    pub window_mode: WindowMode,
    pub state: ShellState,
    pub visibility: Visibility,
    /// Why safe mode is on, or null.
    pub safe_mode: Option<SafeModeReason>,
    pub autostart: AutostartStatus,
    /// Hotkeys that another app already owns.
    pub hotkey_conflicts: Vec<String>,
    /// One thing to tell the user about this start, or null.
    pub startup_notice: Option<StartupNotice>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub mode: WindowMode,
    pub state: ShellState,
}

/// Something that happened on the desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopEvent {
    ForegroundChanged,
    /// Resolution, scale or monitor change, or a restarted `explorer.exe`.
    DesktopChanged,
    SessionLocked,
    SessionUnlocked,
    /// The computer is about to sleep.
    Suspending,
    /// The computer woke up.
    Resumed,
}

/// The window system, seen from here. All methods except `request_sync` and `facts` are called on
/// the main thread. They may cause new events, but must not wait for them.
pub trait Platform: Registrar + AutostartEntry + Send + Sync {
    /// Arranges a call of `Shell::sync` on the main thread.
    fn request_sync(&self);
    /// Moves the window into a new mode or state.
    fn place(&self, placement: Placement);
    /// Puts the window back where it belongs, without touching the focus.
    fn restore(&self, placement: Placement);
    fn facts(&self, state: ShellState) -> WindowFacts;
    /// Suspends or resumes the webview.
    fn set_webview_active(&self, is_active: bool);
    /// Asks the webview to use less memory, or returns it to the normal level. Any thread.
    fn set_webview_memory_low(&self, is_low: bool);
    /// True while the pointer is over the window. Any thread.
    fn pointer_over_window(&self) -> bool;
    /// Must not wait for the database: the safe-mode window comes after this.
    fn set_providers_suspended(&self, is_suspended: bool);
    fn toggle_island(&self);
    /// After a display change or a restart of `explorer.exe`: brings a window that a removed monitor
    /// stranded back to the primary monitor and puts the island and the dock where they belong.
    fn reconcile_monitors(&self);
    /// After a wake or an unlock: refreshes the account data (calendar, tasks) once if it went stale.
    fn refresh_after_wake(&self);
    fn activate_dock_slot(&self, slot: u8);
    /// Desktop mode's taskbar auto-hide (ADR-0039). `false` puts the taskbar back at once. Must not wait.
    fn set_taskbar_hidden(&self, hidden: bool);
    /// The whole shutdown (`shell::exit`). Any thread; does not return in the real app.
    fn quit(&self);
    fn publish(&self, status: &ShellStatus);
}

/// Facts that are fixed for the whole run.
pub struct Launch {
    pub policy: AutostartPolicy,
    pub window_mode_flag: Option<WindowMode>,
    pub boot: BootFile,
    pub safe_mode: Option<SafeModeReason>,
}

struct Model {
    machine: Machine<SystemClock>,
    safe_mode: Option<SafeModeReason>,
    window_mode: WindowModeChoice,
    desktop_mode: DesktopChoice,
    hide_taskbar: bool,
    onboarding_completed: bool,
    hotkey: Option<String>,
    island_hotkey: Option<String>,
    dock_hotkeys: DockHotkeyModifier,
    autostart: AutostartStatus,
    hotkey_conflicts: Vec<String>,
    startup_notice: Option<StartupNotice>,
    is_locked: bool,
    is_asleep: bool,
    facts: WindowFacts,
    /// One-time work for the next `sync`.
    wanted_autostart: Option<AutostartRequest>,
    retry_hotkeys: bool,
    restore_window: bool,
    /// Re-run `platform.place` even when the state enum did not change (e.g. second-launch raise while
    /// already in Floating Overlay behind another app; FIX-2).
    force_place: bool,
}

#[derive(Debug, Clone, Copy)]
enum AutostartRequest {
    /// The stored choice is not known, so nothing may be changed.
    Read,
    AtStartup(bool),
    Choice(bool),
}

/// What `sync` did last. Only the main thread touches it.
#[derive(Default)]
struct Applied {
    hotkeys: Hotkeys,
    placement: Option<Placement>,
    is_webview_active: Option<bool>,
    is_safe_mode: Option<bool>,
    is_taskbar_hidden: Option<bool>,
    status: Option<ShellStatus>,
}

pub struct Shell {
    platform: Box<dyn Platform>,
    launch: Launch,
    model: Mutex<Model>,
    applied: Mutex<Applied>,
    is_stale: AtomicBool,
    /// When the main webview may use less memory (ADR-0030).
    trim: Mutex<RestingTrim>,
    /// False when `ORBIT_MAIN_TRIM=off` is set: a diagnostic switch for memory measurements (ADR-0030).
    is_main_trim_enabled: bool,
    started: Instant,
}

impl Shell {
    pub fn new(launch: Launch, platform: Box<dyn Platform>) -> Self {
        let choice = WindowModeChoice::Auto;
        let mode = launch.window_mode(launch.safe_mode, choice, false);
        Self {
            model: Mutex::new(Model {
                machine: Machine::new(mode, SystemClock),
                safe_mode: launch.safe_mode,
                window_mode: choice,
                desktop_mode: DesktopChoice::Unset,
                hide_taskbar: false,
                onboarding_completed: false,
                hotkey: None,
                island_hotkey: None,
                dock_hotkeys: DockHotkeyModifier::Off,
                autostart: AutostartStatus::Unavailable,
                hotkey_conflicts: Vec::new(),
                startup_notice: None,
                is_locked: false,
                is_asleep: false,
                facts: WindowFacts::default(),
                wanted_autostart: None,
                retry_hotkeys: false,
                restore_window: false,
                force_place: false,
            }),
            applied: Mutex::default(),
            is_stale: AtomicBool::new(false),
            trim: Mutex::default(),
            is_main_trim_enabled: std::env::var_os("ORBIT_MAIN_TRIM")
                .is_none_or(|value| value != "off"),
            started: Instant::now(),
            platform,
            launch,
        }
    }

    /// Called first during startup, on the main thread, before anything that can fail.
    pub fn register_safe_mode_hotkey(&self) {
        let conflicts = {
            let mut applied = lock(&self.applied);
            applied.hotkeys.register_safe_mode(&*self.platform);
            applied.hotkeys.register_exit(&*self.platform);
            applied.hotkeys.conflicts()
        };
        self.model().hotkey_conflicts = conflicts;
    }

    /// Takes over the stored settings once, after the database is open.
    pub fn start(&self, settings: &Settings) {
        self.change(|model| {
            let has_stored_settings = !model.safe_mode.is_some_and(SafeModeReason::is_database);
            model.wanted_autostart = Some(if has_stored_settings {
                AutostartRequest::AtStartup(settings.autostart)
            } else {
                AutostartRequest::Read
            });
            if model.safe_mode.is_some() {
                // The frontend may be what is broken, so this does not wait for its first frame.
                model.machine.handle(Input::Show);
            }
        });
        self.settings_changed(settings);
    }

    pub fn settings_changed(&self, settings: &Settings) {
        self.change(|model| {
            model.hotkey = Some(settings.hotkey.clone());
            model.island_hotkey = Some(settings.island_hotkey.clone());
            model.dock_hotkeys = if settings.dock_enabled && model.safe_mode.is_none() {
                settings.dock_hotkeys
            } else {
                DockHotkeyModifier::Off
            };
            model.window_mode = settings.window_mode;
            model.desktop_mode = settings.desktop_mode;
            model.hide_taskbar = settings.hide_taskbar;
            model.onboarding_completed = settings.onboarding_completed;
            model.update_mode(&self.launch);
        });
    }

    /// The owner decided about autostart, on the first-run screen or in the settings.
    pub fn autostart_chosen(&self, is_wanted: bool) {
        self.change(|model| model.wanted_autostart = Some(AutostartRequest::Choice(is_wanted)));
    }

    /// The frontend drew its first frame.
    pub fn ready(&self) {
        if !self.model().machine.is_ready() {
            match self.launch.boot.mark_ready() {
                Ok(()) => tracing::info!("ready"),
                Err(error) => tracing::error!(%error, "the ready marker could not be written"),
            }
        }
        self.input(Input::Ready);
    }

    pub fn input(&self, input: Input) {
        // Logged afterwards: a slow disk must not hold the model.
        let state = self.change(|model| {
            let next = model.machine.handle(input);
            if input == Input::Raise && model.machine.state() == ShellState::Overlay {
                model.machine.refresh_raise();
                model.force_place = true;
            }
            next
        });
        if let Some(state) = state {
            tracing::info!(?input, ?state, "window state");
        }
    }

    pub fn hotkey_pressed(&self, action: HotkeyAction) {
        match action {
            HotkeyAction::Toggle => self.input(Input::ToggleHotkey),
            HotkeyAction::SafeMode => self.enter_safe_mode(SafeModeReason::Hotkey),
            HotkeyAction::Exit => self.platform.quit(),
            HotkeyAction::IslandToggle => self.platform.toggle_island(),
            HotkeyAction::DockSlot(slot) => self.platform.activate_dock_slot(slot),
        }
    }

    /// Another copy of the app was started and has already ended. `args` are its arguments.
    pub fn second_launch(&self, args: impl IntoIterator<Item = String>) {
        tracing::info!("second launch");
        let parsed = flags::parse(args, None);
        if parsed.safe {
            self.enter_safe_mode(SafeModeReason::Flag);
            return;
        }
        match parsed.command {
            Some(flags::RemoteCommand::ToggleOverlay) => self.input(Input::ToggleHotkey),
            Some(flags::RemoteCommand::ToggleIsland) => self.platform.toggle_island(),
            Some(flags::RemoteCommand::Quit) => self.platform.quit(),
            None => self.input(Input::Raise),
        }
    }

    /// Shows the floating window at once, even if the frontend never became ready.
    pub fn enter_safe_mode(&self, reason: SafeModeReason) {
        let is_new = self.change(|model| {
            let is_new = model.safe_mode.is_none();
            if is_new {
                model.safe_mode = Some(reason);
                model.update_mode(&self.launch);
            }
            model.machine.handle(Input::Show);
            model.machine.handle(Input::Raise);
            is_new
        });
        if is_new {
            tracing::warn!(?reason, "safe mode on");
        }
    }

    /// Startup only, before `start`: the settings live in memory now.
    pub fn database_failed(&self) {
        self.database_unavailable(SafeModeReason::DatabaseFailed);
    }

    /// Startup only: the file belongs to a newer version of the app and was not touched.
    pub fn database_too_new(&self) {
        self.database_unavailable(SafeModeReason::DatabaseTooNew);
    }

    fn database_unavailable(&self, reason: SafeModeReason) {
        tracing::warn!("safe mode on");
        let mut model = self.model();
        model.safe_mode = Some(reason);
        model.update_mode(&self.launch);
    }

    /// The main window's webview failed. Counted like a start that never finished; the third
    /// within a minute is a crash loop.
    pub fn main_window_failed(&self, now_ms: u64) {
        if self.launch.boot.record_start(now_ms).crash_loop {
            self.enter_safe_mode(SafeModeReason::CrashLoop);
        }
    }

    /// Startup only: tell the user once that the old database was replaced.
    pub fn database_recovered(&self) {
        self.model().startup_notice = Some(StartupNotice::DatabaseRecovered);
    }

    /// Back to normal operation. Not possible while the database is broken.
    pub fn leave_safe_mode(&self) {
        self.change(|model| {
            if model.safe_mode.is_none_or(SafeModeReason::is_database) {
                return;
            }
            tracing::info!("safe mode off");
            model.safe_mode = None;
            model.update_mode(&self.launch);
        });
    }

    /// True while the session is locked or the computer is going to sleep: nobody can use the
    /// island or the dock, so their fast polls slow down (`session::throttled_poll_ms`).
    pub fn is_session_idle(&self) -> bool {
        let model = self.model();
        model.is_locked || model.is_asleep
    }

    pub fn is_safe_mode(&self) -> bool {
        self.model().safe_mode.is_some()
    }

    /// Alt+F4 or the close button. Returns true if the app should end.
    pub fn close_requested(&self) -> bool {
        let action = close_action(self.model().machine.mode());
        if action == CloseAction::Ignore {
            self.input(Input::Dismiss);
        }
        action == CloseAction::Quit
    }

    pub fn desktop_event(&self, event: DesktopEvent) {
        if event != DesktopEvent::ForegroundChanged {
            tracing::info!(?event, "desktop event");
        }
        self.change(|model| {
            model.restore_window = true;
            match event {
                DesktopEvent::SessionLocked => model.is_locked = true,
                DesktopEvent::Suspending => model.is_asleep = true,
                DesktopEvent::SessionUnlocked => {
                    model.is_locked = false;
                    model.retry_hotkeys = true;
                }
                DesktopEvent::Resumed => {
                    model.is_asleep = false;
                    model.retry_hotkeys = true;
                }
                DesktopEvent::ForegroundChanged | DesktopEvent::DesktopChanged => {}
            }
        });
        self.observe();
        match event {
            DesktopEvent::DesktopChanged => self.platform.reconcile_monitors(),
            DesktopEvent::Resumed | DesktopEvent::SessionUnlocked => {
                self.platform.refresh_after_wake();
            }
            DesktopEvent::ForegroundChanged
            | DesktopEvent::SessionLocked
            | DesktopEvent::Suspending => {}
        }
    }

    /// Looks at the desktop again: is the window in front, covered, or behind a fullscreen app?
    pub fn observe(&self) {
        let now_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.observe_at(now_ms);
    }

    fn observe_at(&self, now_ms: u64) {
        let state = self.state();
        if state == ShellState::Hidden {
            return;
        }
        let facts = self.platform.facts(state);
        let focus = if facts.is_foreground {
            Input::FocusGained
        } else {
            Input::FocusLost
        };
        let has_changed = {
            let mut model = self.model();
            let has_new_facts = model.facts != facts;
            model.facts = facts;
            model.restore_window |= facts.is_behind_desktop;
            model.machine.handle(focus).is_some() || has_new_facts || facts.is_behind_desktop
        };
        self.trim_main_webview(state, facts, now_ms);
        if has_changed {
            self.request_sync();
        }
    }

    /// The main webview rests when it is not in front, the pointer is not over it and nothing is shown
    /// above the orbit. Then, after `MAIN_TRIM_AFTER_MS`, it is asked to use less memory.
    fn trim_main_webview(&self, state: ShellState, facts: WindowFacts, now_ms: u64) {
        if !self.is_main_trim_enabled {
            return;
        }
        let resting = state == ShellState::Resting
            && !facts.is_foreground
            && !self.platform.pointer_over_window();
        let change = lock(&self.trim).step(resting, now_ms);
        if let Some(is_low) = change {
            tracing::info!(low = is_low, "main webview memory level");
            self.platform.set_webview_memory_low(is_low);
        }
    }

    pub fn state(&self) -> ShellState {
        self.model().machine.state()
    }

    pub fn status(&self) -> ShellStatus {
        self.model().status()
    }

    /// Makes the desktop match the model. Main thread only.
    pub fn sync(&self) {
        self.is_stale.store(true, Ordering::Release);
        // Locked means: a call below caused an event, which called this again. The outer call
        // sees the flag and goes round once more.
        let mut applied = match self.applied.try_lock() {
            Ok(applied) => applied,
            Err(TryLockError::WouldBlock) => return,
            // A panic in an earlier window call. Safe mode must go on working.
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        };
        for _ in 0..MAX_SYNC_ROUNDS {
            if !self.is_stale.swap(false, Ordering::AcqRel) {
                return;
            }
            self.apply(&mut applied);
        }
        tracing::warn!("the window state did not settle");
    }

    fn apply(&self, applied: &mut Applied) {
        self.apply_one_time_work(applied);

        let (placement, is_active, is_safe_mode, must_restore, force_place, is_taskbar_wanted) = {
            let mut model = self.model();
            let placement = Placement {
                mode: model.machine.mode(),
                state: model.machine.state(),
            };
            // A hidden webview still has to load until the first frame is there.
            let is_active = placement.state != ShellState::Hidden || !model.machine.is_ready();
            let must_restore = std::mem::take(&mut model.restore_window);
            let force_place = std::mem::take(&mut model.force_place);
            let is_taskbar_wanted = taskbar_wanted(
                model.hide_taskbar,
                placement.mode,
                model.safe_mode.is_some(),
                model.machine.is_ready(),
            );
            (
                placement,
                is_active,
                model.safe_mode.is_some(),
                must_restore,
                force_place,
                is_taskbar_wanted,
            )
        };
        let platform = &*self.platform;
        // After the window placement: the first healthy frame is what unlocks the taskbar, never the start.
        if applied.is_taskbar_hidden.replace(is_taskbar_wanted) != Some(is_taskbar_wanted) {
            platform.set_taskbar_hidden(is_taskbar_wanted);
        }
        if applied.is_safe_mode.replace(is_safe_mode) != Some(is_safe_mode) {
            platform.set_providers_suspended(is_safe_mode);
        }
        let was_active = applied.is_webview_active.replace(is_active);
        if is_active && was_active == Some(false) {
            platform.set_webview_active(true);
            applied.status = None; // Nobody received the events in between.
        }
        if applied.placement.replace(placement) != Some(placement) || force_place {
            platform.place(placement);
        } else if must_restore {
            platform.restore(placement);
        }
        let status = self.status();
        if applied.status.as_ref() != Some(&status) {
            platform.publish(&status);
            applied.status = Some(status);
        }
        if !is_active && was_active != Some(false) {
            platform.set_webview_active(false);
        }
    }

    /// The registry and the hotkeys. Done here because both must not run twice at the same time.
    fn apply_one_time_work(&self, applied: &mut Applied) {
        let (hotkey, island_hotkey, dock_prefix, must_retry, autostart) = {
            let mut model = self.model();
            let dock_prefix = if model.safe_mode.is_some() {
                None
            } else {
                model.dock_hotkeys.prefix()
            };
            (
                model.hotkey.clone(),
                model.island_hotkey.clone(),
                dock_prefix,
                std::mem::take(&mut model.retry_hotkeys),
                model.wanted_autostart.take(),
            )
        };
        if let Some(hotkey) = hotkey.filter(|hotkey| applied.hotkeys.wanted() != Some(hotkey)) {
            applied.hotkeys.set_toggle(&*self.platform, &hotkey);
        }
        if let Some(island_hotkey) =
            island_hotkey.filter(|hotkey| applied.hotkeys.wanted_island() != Some(hotkey))
        {
            applied
                .hotkeys
                .set_island_toggle(&*self.platform, &island_hotkey);
        }
        if applied.hotkeys.wanted_dock_prefix() != dock_prefix {
            applied
                .hotkeys
                .set_dock_hotkeys(&*self.platform, dock_prefix);
        }
        if must_retry {
            applied.hotkeys.retry(&*self.platform);
        }
        let policy = self.launch.policy;
        let status = autostart.map(|request| match request {
            AutostartRequest::Read => autostart::status(policy, &*self.platform),
            AutostartRequest::AtStartup(is_wanted) => {
                autostart::at_startup(policy, is_wanted, &*self.platform)
            }
            AutostartRequest::Choice(is_wanted) => {
                autostart::apply(policy, is_wanted, &*self.platform)
            }
        });
        if let Some(status) = status {
            tracing::info!(?status, "autostart");
        }
        let mut model = self.model();
        model.hotkey_conflicts = applied.hotkeys.conflicts();
        if let Some(status) = status {
            model.autostart = status;
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut Model) -> T) -> T {
        let result = change(&mut self.model());
        self.request_sync();
        result
    }

    fn request_sync(&self) {
        self.platform.request_sync();
    }

    fn model(&self) -> MutexGuard<'_, Model> {
        lock(&self.model)
    }
}

impl Launch {
    fn window_mode(
        &self,
        safe_mode: Option<SafeModeReason>,
        choice: WindowModeChoice,
        auto_is_desktop: bool,
    ) -> WindowMode {
        resolve_window_mode(
            safe_mode.is_some(),
            self.window_mode_flag,
            self.policy.is_dev_build,
            choice,
            auto_is_desktop,
        )
    }
}

impl Model {
    fn update_mode(&mut self, launch: &Launch) {
        let auto = auto_is_desktop(self.desktop_mode, self.onboarding_completed);
        let mode = launch.window_mode(self.safe_mode, self.window_mode, auto);
        self.machine.set_mode(mode);
    }

    fn status(&self) -> ShellStatus {
        let state = self.machine.state();
        ShellStatus {
            window_mode: self.machine.mode(),
            state,
            visibility: visibility(state, self.is_locked, self.facts),
            safe_mode: self.safe_mode,
            autostart: self.autostart,
            hotkey_conflicts: self.hotkey_conflicts.clone(),
            startup_notice: self.startup_notice,
        }
    }
}

/// A panic while the lock was held must not take safe mode and the tray down with it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "controller_tests.rs"]
pub mod tests;

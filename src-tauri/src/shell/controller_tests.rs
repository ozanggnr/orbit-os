use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use super::super::hotkeys::SAFE_MODE_HOTKEY;
use super::*;

/// Records what the shell asks for. `sync` is called by the tests, like the main thread would.
#[derive(Clone, Default)]
pub struct FakePlatform(Arc<Mutex<Recorded>>);

#[derive(Default)]
struct Recorded {
    calls: Vec<String>,
    facts: WindowFacts,
    is_pointer_over: bool,
    is_autostart_enabled: bool,
    taken_hotkeys: Vec<String>,
    panics_on_place: bool,
    /// Every `set_taskbar_hidden`, kept apart so the call lists of the older tests stay exact.
    taskbar: Vec<bool>,
}

impl FakePlatform {
    fn log(&self, call: impl Into<String>) {
        self.0.lock().unwrap().calls.push(call.into());
    }

    fn take_taskbar(&self) -> Vec<bool> {
        std::mem::take(&mut self.0.lock().unwrap().taskbar)
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap().calls)
    }

    fn set_facts(&self, facts: WindowFacts) {
        self.0.lock().unwrap().facts = facts;
    }

    fn set_pointer_over(&self, is_over: bool) {
        self.0.lock().unwrap().is_pointer_over = is_over;
    }
}

impl Registrar for FakePlatform {
    fn register(&self, hotkey: &str, _: HotkeyAction) -> Result<(), String> {
        if self
            .0
            .lock()
            .unwrap()
            .taken_hotkeys
            .contains(&hotkey.into())
        {
            return Err("taken".to_owned());
        }
        self.log(format!("register {hotkey}"));
        Ok(())
    }

    fn unregister(&self, hotkey: &str) -> Result<(), String> {
        self.log(format!("unregister {hotkey}"));
        Ok(())
    }
}

impl AutostartEntry for FakePlatform {
    fn enable(&self) -> Result<(), String> {
        self.0.lock().unwrap().is_autostart_enabled = true;
        self.log("autostart on");
        Ok(())
    }

    fn disable(&self) -> Result<(), String> {
        self.0.lock().unwrap().is_autostart_enabled = false;
        self.log("autostart off");
        Ok(())
    }

    fn is_enabled(&self) -> Result<bool, String> {
        Ok(self.0.lock().unwrap().is_autostart_enabled)
    }
}

impl Platform for FakePlatform {
    fn request_sync(&self) {}

    fn place(&self, placement: Placement) {
        let must_panic = std::mem::take(&mut self.0.lock().unwrap().panics_on_place);
        assert!(!must_panic, "a window call failed");
        self.log(format!("place {:?} {:?}", placement.mode, placement.state));
    }

    fn restore(&self, _: Placement) {
        self.log("restore");
    }

    fn facts(&self, _: ShellState) -> WindowFacts {
        self.0.lock().unwrap().facts
    }

    fn set_webview_active(&self, is_active: bool) {
        self.log(format!("webview {is_active}"));
    }

    fn set_webview_memory_low(&self, is_low: bool) {
        self.log(format!("memory low {is_low}"));
    }

    fn pointer_over_window(&self) -> bool {
        self.0.lock().unwrap().is_pointer_over
    }

    fn set_providers_suspended(&self, is_suspended: bool) {
        self.log(format!("providers suspended {is_suspended}"));
    }

    fn toggle_island(&self) {
        self.log("toggle island");
    }

    fn quit(&self) {
        self.log("quit");
    }

    fn set_taskbar_hidden(&self, hidden: bool) {
        self.0.lock().unwrap().taskbar.push(hidden);
    }

    fn reconcile_monitors(&self) {
        self.log("reconcile monitors");
    }

    fn refresh_after_wake(&self) {
        self.log("refresh after wake");
    }

    fn activate_dock_slot(&self, slot: u8) {
        self.log(format!("dock slot {slot}"));
    }

    fn publish(&self, status: &ShellStatus) {
        self.log(format!(
            "publish {:?} {:?}",
            status.state, status.visibility
        ));
    }
}

const RELEASE: AutostartPolicy = AutostartPolicy {
    is_dev_build: false,
    gate_passed: true,
    enable_flag: false,
    is_elevated: false,
    has_own_data_dir: false,
};

fn shell(
    policy: AutostartPolicy,
    safe_mode: Option<SafeModeReason>,
) -> (Shell, FakePlatform, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let platform = FakePlatform::default();
    let launch = Launch {
        policy,
        // These tests are about the desktop-bottom behavior; Linux defaults to a floating window (ADR-0034).
        window_mode_flag: (!policy.is_dev_build).then_some(WindowMode::DesktopBottom),
        boot: BootFile::in_dir(directory.path()),
        safe_mode,
    };
    (
        Shell::new(launch, Box::new(platform.clone())),
        platform,
        directory,
    )
}

/// A shell for tests that only need one to exist (the IPC tests).
pub fn idle_shell() -> Shell {
    let policy = AutostartPolicy {
        is_dev_build: true,
        ..RELEASE
    };
    shell(policy, None).0
}

fn started() -> (Shell, FakePlatform, tempfile::TempDir) {
    let (shell, platform, directory) = shell(RELEASE, None);
    shell.register_safe_mode_hotkey();
    shell.start(&Settings::default());
    shell.sync();
    (shell, platform, directory)
}

#[test]
fn a_start_registers_safe_mode_first_and_shows_nothing_before_ready() {
    let (shell, platform, _directory) = started();
    let calls = platform.take();
    assert_eq!(calls[0], format!("register {SAFE_MODE_HOTKEY}"));
    assert_eq!(
        calls[1..],
        [
            "register Ctrl+Alt+Shift+Q",
            "register Ctrl+Alt+Shift+Space",
            "register Ctrl+Alt+Shift+I",
            "providers suspended false",
            "place DesktopBottom Hidden",
            "publish Hidden Hidden",
        ]
    );

    shell.ready();
    shell.sync();
    assert_eq!(
        platform.take(),
        ["place DesktopBottom Resting", "publish Resting Visible"]
    );
}

#[test]
fn a_sync_without_a_change_does_nothing() {
    let (shell, platform, _directory) = started();
    platform.take();
    shell.sync();
    assert!(platform.take().is_empty());
}

#[test]
fn ready_clears_the_crash_counter() {
    let (shell, _, directory) = started();
    let boot = BootFile::in_dir(directory.path());
    boot.record_start(1);
    boot.record_start(2);
    shell.ready();
    assert!(!boot.record_start(3).crash_loop);
}

#[test]
fn hiding_suspends_the_webview_after_telling_it_and_showing_resumes_it_first() {
    let (shell, platform, _directory) = started();
    shell.ready();
    shell.sync();
    platform.take();

    shell.input(Input::Hide);
    shell.sync();
    assert_eq!(
        platform.take(),
        [
            "place DesktopBottom Hidden",
            "publish Hidden Hidden",
            "webview false",
        ]
    );
    shell.input(Input::Show);
    shell.sync();
    assert_eq!(
        platform.take(),
        [
            "webview true",
            "place DesktopBottom Resting",
            "publish Resting Visible",
        ]
    );
}

#[test]
fn safe_mode_shows_a_floating_window_without_a_ready_frontend() {
    let (shell, platform, _directory) = started();
    platform.take();
    shell.hotkey_pressed(HotkeyAction::SafeMode);
    shell.sync();
    assert_eq!(
        platform.take(),
        [
            "providers suspended true",
            "place Floating Overlay",
            "publish Overlay Visible",
        ]
    );
    assert_eq!(shell.status().safe_mode, Some(SafeModeReason::Hotkey));
    // The first reason stays.
    shell.enter_safe_mode(SafeModeReason::Tray);
    assert_eq!(shell.status().safe_mode, Some(SafeModeReason::Hotkey));

    shell.leave_safe_mode();
    shell.sync();
    assert_eq!(shell.status().safe_mode, None);
    assert_eq!(shell.status().window_mode, WindowMode::DesktopBottom);
}

#[test]
fn safe_mode_at_launch_shows_the_window_without_a_ready_frontend() {
    for reason in [
        SafeModeReason::CrashLoop,
        SafeModeReason::Flag,
        SafeModeReason::DatabaseFailed,
    ] {
        let (shell, platform, _directory) = shell(RELEASE, Some(reason));
        shell.start(&Settings::default());
        shell.sync();
        assert!(platform
            .take()
            .contains(&"place Floating Overlay".to_owned()));
    }
}

#[test]
fn a_broken_database_does_not_cost_the_owner_the_autostart_entry() {
    let (shell, platform, _directory) = shell(RELEASE, Some(SafeModeReason::DatabaseFailed));
    platform.0.lock().unwrap().is_autostart_enabled = true;
    shell.start(&Settings::default());
    shell.sync();
    assert_eq!(shell.status().autostart, AutostartStatus::On);
}

#[test]
fn safe_mode_still_works_after_a_panic_in_a_window_call() {
    let (shell, platform, _directory) = started();
    platform.0.lock().unwrap().panics_on_place = true;
    shell.ready();
    assert!(catch_unwind(AssertUnwindSafe(|| shell.sync())).is_err());
    platform.take();

    shell.hotkey_pressed(HotkeyAction::SafeMode);
    shell.sync();
    assert!(platform
        .take()
        .contains(&"place Floating Overlay".to_owned()));
}

#[test]
fn a_broken_database_keeps_safe_mode_on() {
    let (shell, _, _directory) = shell(RELEASE, Some(SafeModeReason::DatabaseFailed));
    shell.leave_safe_mode();
    assert!(shell.is_safe_mode());
    assert_eq!(shell.status().window_mode, WindowMode::Floating);
}

#[test]
fn a_second_launch_raises_the_window_or_switches_to_safe_mode() {
    let (shell, _, _directory) = started();
    shell.ready();
    shell.second_launch(["orbit-os.exe".to_owned()]);
    assert_eq!(shell.state(), ShellState::Overlay);
    assert!(!shell.is_safe_mode());

    shell.second_launch(["orbit-os.exe".to_owned(), "--safe".to_owned()]);
    assert_eq!(shell.status().safe_mode, Some(SafeModeReason::Flag));
}

#[test]
fn a_second_launch_with_a_remote_command_toggles_the_overlay_or_the_island() {
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.take();

    shell.second_launch(["orbit-os".to_owned(), "--toggle-island".to_owned()]);
    assert!(platform.take().contains(&"toggle island".to_owned()));
    assert_ne!(shell.state(), ShellState::Overlay);

    shell.second_launch(["orbit-os".to_owned(), "--toggle-overlay".to_owned()]);
    assert_eq!(shell.state(), ShellState::Overlay);

    // Safe mode still wins over a command in the same launch.
    shell.second_launch([
        "orbit-os".to_owned(),
        "--toggle-island".to_owned(),
        "--safe".to_owned(),
    ]);
    assert_eq!(shell.status().safe_mode, Some(SafeModeReason::Flag));
}

#[test]
fn autostart_changes_only_by_choice_and_never_in_dev_builds() {
    let (release, platform, _directory) = started();
    platform.take();
    let settings = Settings {
        autostart: true,
        ..Settings::default()
    };
    release.settings_changed(&settings);
    release.sync();
    assert!(platform.take().is_empty());
    release.autostart_chosen(true);
    release.sync();
    assert!(platform.take().contains(&"autostart on".to_owned()));
    assert_eq!(release.status().autostart, AutostartStatus::On);

    let policy = AutostartPolicy {
        is_dev_build: true,
        enable_flag: true,
        ..RELEASE
    };
    let (dev, platform, _directory) = shell(policy, None);
    dev.start(&settings);
    dev.autostart_chosen(true);
    dev.sync();
    assert_eq!(dev.status().autostart, AutostartStatus::Unavailable);
    assert_eq!(dev.status().window_mode, WindowMode::Floating);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.contains("autostart")));
}

#[test]
fn a_taken_hotkey_is_reported_and_tried_again_after_a_resume() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    let default = Settings::default().hotkey;
    platform.0.lock().unwrap().taken_hotkeys = vec![default.clone()];
    shell.register_safe_mode_hotkey();
    shell.start(&Settings::default());
    shell.sync();
    assert_eq!(shell.status().hotkey_conflicts, [default]);

    platform.0.lock().unwrap().taken_hotkeys.clear();
    shell.desktop_event(DesktopEvent::Resumed);
    shell.sync();
    assert!(shell.status().hotkey_conflicts.is_empty());
}

#[test]
fn the_desktop_decides_the_visibility_while_resting() {
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.set_facts(WindowFacts {
        is_fullscreen_app_active: true,
        ..WindowFacts::default()
    });
    shell.observe();
    assert_eq!(shell.status().visibility, Visibility::FullscreenApp);
    shell.desktop_event(DesktopEvent::SessionLocked);
    assert_eq!(shell.status().visibility, Visibility::Locked);
    platform.set_facts(WindowFacts::default());
    shell.desktop_event(DesktopEvent::SessionUnlocked);
    assert_eq!(shell.status().visibility, Visibility::Visible);
}

#[test]
fn a_foreground_change_puts_the_window_back_into_its_layer() {
    let (shell, platform, _directory) = started();
    shell.ready();
    shell.sync();
    platform.take();
    shell.desktop_event(DesktopEvent::ForegroundChanged);
    shell.sync();
    assert_eq!(platform.take(), ["restore"]);
}

#[test]
fn closing_ends_a_floating_window_and_only_dismisses_a_desktop_window() {
    let (shell, _, _directory) = started();
    shell.ready();
    shell.input(Input::Raise);
    assert!(!shell.close_requested());
    assert_eq!(shell.state(), ShellState::Resting);
    shell.enter_safe_mode(SafeModeReason::Tray);
    assert!(shell.close_requested());
}

#[test]
fn a_resting_window_that_nobody_uses_is_asked_for_less_memory_after_the_wait() {
    use super::super::resting_trim::MAIN_TRIM_AFTER_MS;
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.take();
    shell.observe_at(1_000);
    shell.observe_at(1_000 + MAIN_TRIM_AFTER_MS - 1);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.starts_with("memory low")));
    shell.observe_at(1_000 + MAIN_TRIM_AFTER_MS);
    assert!(platform.take().contains(&"memory low true".to_owned()));
    shell.observe_at(2_000 + MAIN_TRIM_AFTER_MS);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.starts_with("memory low")));
}

#[test]
fn the_pointer_over_the_window_returns_the_normal_level_at_once() {
    use super::super::resting_trim::MAIN_TRIM_AFTER_MS;
    let (shell, platform, _directory) = started();
    shell.ready();
    shell.observe_at(0);
    shell.observe_at(MAIN_TRIM_AFTER_MS);
    platform.take();
    platform.set_pointer_over(true);
    shell.observe_at(MAIN_TRIM_AFTER_MS + 1_000);
    assert!(platform.take().contains(&"memory low false".to_owned()));
    // Moving the pointer away starts a whole new wait.
    platform.set_pointer_over(false);
    shell.observe_at(MAIN_TRIM_AFTER_MS + 2_000);
    shell.observe_at(MAIN_TRIM_AFTER_MS + 2_000 + MAIN_TRIM_AFTER_MS - 1);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.starts_with("memory low")));
}

#[test]
fn a_window_in_front_is_never_trimmed() {
    use super::super::resting_trim::MAIN_TRIM_AFTER_MS;
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.set_facts(WindowFacts {
        is_foreground: true,
        ..WindowFacts::default()
    });
    platform.take();
    shell.observe_at(0);
    shell.observe_at(MAIN_TRIM_AFTER_MS * 4);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.starts_with("memory low")));
}

#[test]
fn the_diagnostic_switch_turns_the_main_trim_off() {
    use super::super::resting_trim::MAIN_TRIM_AFTER_MS;
    let (mut shell, platform, _directory) = started();
    shell.is_main_trim_enabled = false;
    shell.ready();
    platform.take();
    shell.observe_at(0);
    shell.observe_at(MAIN_TRIM_AFTER_MS * 4);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call.starts_with("memory low")));
}

/// The caller path of M10c-1b: the events that the window procedure sends reach the platform.
#[test]
fn a_display_change_or_an_explorer_restart_asks_the_platform_to_reconcile_the_monitors() {
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.take();
    // `TaskbarCreated`, `WM_DISPLAYCHANGE` and `WM_DPICHANGED` all arrive as this one event.
    shell.desktop_event(DesktopEvent::DesktopChanged);
    let calls = platform.take();
    assert_eq!(
        calls
            .iter()
            .filter(|call| *call == "reconcile monitors")
            .count(),
        1,
        "{calls:?}"
    );
    assert!(!calls.iter().any(|call| call == "refresh after wake"));
}

#[test]
fn a_wake_or_an_unlock_refreshes_account_data_but_a_sleep_or_a_lock_does_not() {
    let (shell, platform, _directory) = started();
    shell.ready();
    platform.take();
    shell.desktop_event(DesktopEvent::Suspending);
    shell.desktop_event(DesktopEvent::SessionLocked);
    assert!(!platform
        .take()
        .iter()
        .any(|call| call == "refresh after wake"));
    shell.desktop_event(DesktopEvent::Resumed);
    shell.desktop_event(DesktopEvent::SessionUnlocked);
    let calls = platform.take();
    assert_eq!(
        calls
            .iter()
            .filter(|call| *call == "refresh after wake")
            .count(),
        2,
        "{calls:?}"
    );
    assert!(!calls.iter().any(|call| call == "reconcile monitors"));
}

#[test]
fn a_refused_hotkey_is_tried_again_after_a_wake_and_after_an_unlock() {
    // "Re-validate hooks": the app has no keyboard hooks, only hotkeys (ADR-0031). A hotkey that
    // another app held during a lock or a sleep must come back once that app lets go.
    for event in [DesktopEvent::Resumed, DesktopEvent::SessionUnlocked] {
        let (shell, platform, _directory) = shell(RELEASE, None);
        let default = Settings::default().hotkey;
        platform.0.lock().unwrap().taken_hotkeys = vec![default.clone()];
        shell.register_safe_mode_hotkey();
        shell.start(&Settings::default());
        shell.sync();
        assert_eq!(shell.status().hotkey_conflicts, [default]);
        platform.0.lock().unwrap().taken_hotkeys.clear();
        shell.desktop_event(event);
        shell.sync();
        assert!(
            shell.status().hotkey_conflicts.is_empty(),
            "{event:?} did not try the hotkey again"
        );
    }
}

fn desktop_settings(hide_taskbar: bool) -> Settings {
    Settings {
        desktop_mode: DesktopChoice::Desktop,
        hide_taskbar,
        ..Settings::default()
    }
}

/// A release build without the window-mode flag, so the owner's choice decides the mode.
fn unflagged_shell() -> (Shell, FakePlatform, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let platform = FakePlatform::default();
    let launch = Launch {
        policy: RELEASE,
        window_mode_flag: None,
        boot: BootFile::in_dir(directory.path()),
        safe_mode: None,
    };
    (
        Shell::new(launch, Box::new(platform.clone())),
        platform,
        directory,
    )
}

#[test]
fn the_taskbar_waits_for_the_first_healthy_frame() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    shell.register_safe_mode_hotkey();
    shell.start(&desktop_settings(true));
    shell.sync();
    assert_eq!(platform.take_taskbar(), [false], "not before the frame");
    shell.ready();
    shell.sync();
    assert_eq!(platform.take_taskbar(), [true]);
}

#[test]
fn turning_the_setting_off_or_leaving_desktop_mode_puts_the_taskbar_back() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    shell.start(&desktop_settings(true));
    shell.ready();
    shell.sync();
    assert_eq!(platform.take_taskbar(), [true]);
    shell.settings_changed(&desktop_settings(false));
    shell.sync();
    assert_eq!(platform.take_taskbar(), [false]);
    shell.settings_changed(&desktop_settings(true));
    shell.sync();
    assert_eq!(platform.take_taskbar(), [true]);
}

#[test]
fn safe_mode_puts_the_taskbar_back_and_keeps_it_back() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    shell.start(&desktop_settings(true));
    shell.ready();
    shell.sync();
    platform.take_taskbar();
    shell.enter_safe_mode(SafeModeReason::Hotkey);
    shell.sync();
    assert_eq!(platform.take_taskbar(), [false]);
    shell.settings_changed(&desktop_settings(true));
    shell.sync();
    assert!(platform.take_taskbar().is_empty());
}

#[test]
fn a_dev_build_never_hides_the_taskbar() {
    let policy = AutostartPolicy {
        is_dev_build: true,
        ..RELEASE
    };
    let (shell, platform, _directory) = shell(policy, None);
    shell.start(&desktop_settings(true));
    shell.ready();
    shell.sync();
    assert!(!platform.take_taskbar().contains(&true));
}

#[test]
fn the_owners_choice_switches_between_desktop_and_window_mode_live() {
    let (shell, _platform, _directory) = unflagged_shell();
    shell.start(&Settings::default());
    shell.sync();
    assert_eq!(
        shell.status().window_mode,
        WindowMode::Floating,
        "unanswered"
    );
    shell.settings_changed(&desktop_settings(false));
    shell.sync();
    assert_eq!(
        shell.status().window_mode,
        super::super::RELEASE_WINDOW_MODE
    );
    let window = Settings {
        desktop_mode: DesktopChoice::Window,
        ..Settings::default()
    };
    shell.settings_changed(&window);
    shell.sync();
    assert_eq!(shell.status().window_mode, WindowMode::Floating);
}

#[test]
fn an_install_from_before_the_question_keeps_its_desktop_layer() {
    let (shell, _platform, _directory) = unflagged_shell();
    let old = Settings {
        onboarding_completed: true,
        ..Settings::default()
    };
    shell.start(&old);
    shell.sync();
    assert_eq!(
        shell.status().window_mode,
        super::super::RELEASE_WINDOW_MODE
    );
}

#[test]
fn safe_mode_forces_window_mode_whatever_the_choice() {
    let (shell, _platform, _directory) = unflagged_shell();
    shell.start(&desktop_settings(true));
    shell.enter_safe_mode(SafeModeReason::Flag);
    shell.sync();
    assert_eq!(shell.status().window_mode, WindowMode::Floating);
    shell.leave_safe_mode();
    shell.sync();
    assert_eq!(
        shell.status().window_mode,
        super::super::RELEASE_WINDOW_MODE
    );
}

#[test]
fn the_exit_hotkey_and_a_quit_command_end_the_app_even_in_safe_mode() {
    let (shell, platform, _directory) = shell(RELEASE, Some(SafeModeReason::Flag));
    shell.register_safe_mode_hotkey();
    shell.start(&Settings::default());
    shell.sync();
    platform.take();
    shell.hotkey_pressed(HotkeyAction::Exit);
    shell.second_launch(["--quit".to_owned()]);
    assert_eq!(platform.take(), ["quit", "quit"]);
}

#[test]
fn the_exit_hotkey_is_registered_with_the_safe_mode_hotkey_and_a_conflict_is_reported() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    platform.0.lock().unwrap().taken_hotkeys = vec!["Ctrl+Alt+Shift+Q".to_owned()];
    shell.register_safe_mode_hotkey();
    assert!(shell
        .status()
        .hotkey_conflicts
        .contains(&"Ctrl+Alt+Shift+Q".to_owned()));
}

#[test]
fn onboarding_desktop_choice_transitions_to_resting_and_hides_taskbar_after_ready() {
    let (shell, platform, _directory) = unflagged_shell();
    shell.start(&Settings::default());
    shell.ready();
    shell.sync();
    assert_eq!(shell.status().window_mode, WindowMode::Floating);
    assert_eq!(shell.status().state, ShellState::Overlay);
    assert_eq!(platform.take_taskbar(), vec![false]);
    platform.take();

    // Completing onboarding with "Use Orbit as my desktop" + hide taskbar.
    let chosen = Settings {
        desktop_mode: DesktopChoice::Desktop,
        window_mode: WindowModeChoice::DesktopBottom,
        hide_taskbar: true,
        onboarding_completed: true,
        ..Settings::default()
    };
    shell.settings_changed(&chosen);
    shell.sync();

    assert_eq!(shell.status().window_mode, WindowMode::DesktopBottom);
    assert_eq!(shell.status().state, ShellState::Resting);
    assert!(platform
        .take()
        .contains(&"place DesktopBottom Resting".to_owned()));
    assert_eq!(platform.take_taskbar(), vec![true]);
}

#[test]
fn onboarding_keep_windows_choice_stays_floating_without_autostart_or_taskbar() {
    let (shell, platform, _directory) = unflagged_shell();
    shell.start(&Settings::default());
    shell.ready();
    shell.sync();
    let _ = platform.take_taskbar();
    platform.take();

    let kept = Settings {
        desktop_mode: DesktopChoice::Window,
        hide_taskbar: false,
        autostart: false,
        onboarding_completed: true,
        ..Settings::default()
    };
    shell.settings_changed(&kept);
    shell.autostart_chosen(false);
    shell.sync();

    assert_eq!(shell.status().window_mode, WindowMode::Floating);
    assert_eq!(shell.status().state, ShellState::Overlay);
    assert!(platform.take_taskbar().is_empty());
    assert!(!platform.is_enabled().unwrap());
}

#[test]
fn second_launch_in_floating_mode_re_places_overlay_even_when_already_overlay() {
    let (shell, platform, _directory) = unflagged_shell();
    shell.start(&Settings::default());
    shell.ready();
    shell.sync();
    assert_eq!(shell.status().window_mode, WindowMode::Floating);
    assert_eq!(shell.status().state, ShellState::Overlay);
    platform.take();

    // Another app just took focus before observe() noticed; a second launch must still raise Orbit.
    shell.second_launch(std::iter::empty());
    shell.sync();
    assert_eq!(shell.status().state, ShellState::Overlay);
    assert_eq!(platform.take(), vec!["place Floating Overlay"]);

    // Subsequent sync without another Raise does not re-place redundantly.
    shell.sync();
    assert!(platform.take().is_empty());
}

#[test]
fn second_launch_in_desktop_mode_raises_overlay_without_disturbing_resting_otherwise() {
    let (shell, platform, _directory) = shell(RELEASE, None);
    shell.start(&Settings::default());
    shell.ready();
    shell.sync();
    assert_eq!(shell.status().window_mode, WindowMode::DesktopBottom);
    assert_eq!(shell.status().state, ShellState::Resting);
    platform.take();

    // Syncing in Resting does not lift the desktop window.
    shell.sync();
    assert!(platform.take().is_empty());

    // Second launch brings up the overlay (ADR-0039).
    shell.second_launch(std::iter::empty());
    shell.sync();
    assert_eq!(shell.status().state, ShellState::Overlay);
    assert_eq!(
        platform.take(),
        vec!["place DesktopBottom Overlay", "publish Overlay Visible"]
    );
}

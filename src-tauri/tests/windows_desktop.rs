//! Tests against the real Windows desktop and registry. Ignored by default, because they open
//! windows and write a registry value. Run them once, on purpose, in a release build:
//!
//! ```text
//! cargo test --release --test windows_desktop -- --ignored --test-threads=1
//! ```
#![cfg(windows)]

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use orbit_os_lib::shell::autostart::{apply, AutostartPolicy, AutostartStatus};
use orbit_os_lib::shell::monitors::Area;
use orbit_os_lib::shell::run_key::{RunKeyEntry, WindowsRunRegistry, RUN_SUBKEY};
use orbit_os_lib::shell::win32::{self, Layer, Style, WindowHandle};
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// An empty window of this test process, destroyed at the end of the test.
struct TestWindow(HWND);

impl TestWindow {
    fn new() -> Self {
        // SAFETY: STATIC is a system class, and the strings are static.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Orbit OS desktop test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                200,
                200,
                None,
                None,
                None,
                None,
            )
        };
        Self(window.unwrap())
    }

    fn handle(&self) -> WindowHandle {
        WindowHandle::new(self.0)
    }

    fn extended_style(&self) -> u32 {
        // SAFETY: reads flag bits of a live window.
        unsafe { GetWindowLongPtrW(self.0, GWL_EXSTYLE) as u32 }
    }

    /// Visible windows of other programs that are below this one, without the desktop itself.
    fn windows_below(&self) -> usize {
        let next = |hwnd: &HWND| {
            // SAFETY: no pointers; fails at the end of the list.
            unsafe { GetWindow(*hwnd, GW_HWNDNEXT) }.ok()
        };
        std::iter::successors(Some(self.0), next)
            .skip(1)
            .filter(|hwnd| {
                let mut class = [0u16; 64];
                // SAFETY: the buffer is live; its length is passed by the binding.
                let length = unsafe { GetClassNameW(*hwnd, &mut class) } as usize;
                let class = String::from_utf16_lossy(&class[..length]);
                win32::is_visible(WindowHandle::new(*hwnd))
                    && !["Progman", "WorkerW"].contains(&class.as_str())
            })
            .count()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: this thread created the window.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

const BOUNDS: Area = Area {
    x: 10,
    y: 10,
    width: 300,
    height: 200,
};

#[test]
#[ignore = "opens windows on the real desktop"]
fn a_resting_window_stays_at_the_bottom_and_out_of_the_taskbar() {
    let window = TestWindow::new();
    let other = TestWindow::new();
    let before = win32::foreground_app();
    win32::show(other.handle(), Some(BOUNDS), Layer::Unchanged).unwrap();

    let events = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&events);
    let count = move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
    };
    win32::watch(window.handle(), Box::new(count)).unwrap();
    let passive = Style {
        has_chrome: false,
        is_activatable: false,
    };
    win32::set_style(window.handle(), passive);
    win32::show(window.handle(), Some(BOUNDS), Layer::Bottom).unwrap();

    assert!(win32::is_visible(window.handle()));
    assert_eq!(window.windows_below(), 0);
    let style = window.extended_style();
    assert_ne!(style & WS_EX_TOOLWINDOW.0, 0);
    assert_ne!(style & WS_EX_NOACTIVATE.0, 0);
    assert_eq!(style & WS_EX_APPWINDOW.0, 0);
    assert_eq!(win32::foreground_app(), before, "showing took the focus");

    // Somebody else tries to raise it.
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: no pointers; the window is alive.
    unsafe { SetWindowPos(window.0, Some(HWND_TOP), 0, 0, 0, 0, flags) }.unwrap();
    assert_eq!(window.windows_below(), 0);

    // SAFETY: the message has no pointer arguments.
    unsafe { SendMessageW(window.0, WM_DISPLAYCHANGE, None, None) };
    assert_eq!(events.load(Ordering::Relaxed), 1);

    let active = Style {
        is_activatable: true,
        ..passive
    };
    win32::set_style(window.handle(), active);
    win32::show(window.handle(), Some(BOUNDS), Layer::Top).unwrap();
    assert!(window.windows_below() > 0);
    assert_eq!(window.extended_style() & WS_EX_NOACTIVATE.0, 0);
    assert_eq!(window.extended_style() & WS_EX_TOPMOST.0, 0);

    win32::hide(window.handle());
    assert!(!win32::is_visible(window.handle()));
}

#[test]
#[ignore = "opens windows on the real desktop"]
fn a_window_under_a_larger_one_is_covered() {
    let (below, above) = (TestWindow::new(), TestWindow::new());
    win32::show(below.handle(), Some(BOUNDS), Layer::Top).unwrap();
    win32::raise_without_focus(below.handle());
    assert!(!win32::is_covered(below.handle(), BOUNDS));

    let larger = Area {
        x: 0,
        y: 0,
        width: 600,
        height: 500,
    };
    win32::show(above.handle(), Some(larger), Layer::Unchanged).unwrap();
    win32::raise_without_focus(above.handle());
    assert!(win32::is_covered(below.handle(), BOUNDS));
    win32::hide(above.handle());
    assert!(!win32::is_covered(below.handle(), BOUNDS));
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str =
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const MACHINE_RUN_KEY: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run";

fn has_value(key: &str, name: &str) -> bool {
    let query = Command::new("reg")
        .args(["query", key, "/v", name])
        .output();
    query.unwrap().status.success()
}

/// Uses its own value name, so the entry of an installed Orbit OS is not touched.
#[test]
#[ignore = "writes and removes a value in the registry"]
fn autostart_is_registered_for_this_user_and_removed_again() {
    if cfg!(debug_assertions) {
        panic!("run with --release: a dev build never registers autostart");
    }
    let name = format!("Orbit OS test {}", std::process::id());
    let entry = RunKeyEntry::new(
        WindowsRunRegistry::new(RUN_SUBKEY),
        &name,
        std::env::current_exe().unwrap(),
    );
    let policy = AutostartPolicy {
        is_dev_build: false,
        gate_passed: false,
        enable_flag: true,
        is_elevated: win32::is_elevated(),
        has_own_data_dir: false,
    };
    assert!(!policy.is_elevated, "run without administrator rights");

    let on = apply(policy, true, &entry);
    let was_registered = has_value(RUN_KEY, &name);
    let was_machine_wide = has_value(MACHINE_RUN_KEY, &name);
    let off = apply(policy, false, &entry);
    let is_left = has_value(RUN_KEY, &name);
    // Windows keeps the on/off state from the Task Manager here; nothing of ours writes it.
    let _ = Command::new("reg")
        .args(["delete", APPROVED_KEY, "/v", &name, "/f"])
        .output();

    assert_eq!((on, off), (AutostartStatus::On, AutostartStatus::Off));
    assert!(was_registered && !was_machine_wide);
    assert!(!is_left && !has_value(APPROVED_KEY, &name));
}

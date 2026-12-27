//! The dock on X11 (M12a-2, ADR-0034, ADR-0026): the window list from `_NET_CLIENT_LIST`, actions through the
//! window manager, and the strut that keeps maximized windows off the dock in "always" mode. A window is known
//! to the rest of the shell only by the snapshot ids that `dock_logic` mints; the identity kept next to an id is
//! the process id, the start time of that process, a hash of the program file and a hash of the window class,
//! compared again when the user clicks.

use std::fs;
use std::path::Path;

use tauri::WebviewWindow;

use super::dock_logic::{
    bottom_strut, DockBatteryInfo, LiveWindowCheck, RawWindowInfo, TaskbarFacts, WindowFingerprint,
};
use crate::icons::{stable_hash, IconStore};
use crate::shell::island::platform_island::xid_of;
use crate::shell::monitors::Area;
use crate::shell::x11::{self, ClientWindow, Identity, RootEvent, RootWatcher};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The active-app pill is not offered on Linux in UI-3b: the setting is stored but nothing reads the foreground.
pub fn set_active_app_wanted(_wanted: bool) {}

pub fn active_app_wanted() -> bool {
    false
}

pub fn take_foreground_dirty() -> bool {
    false
}

pub fn foreground_app() -> Option<crate::activeapp::ForegroundApp> {
    None
}

/// No taskbar is hidden or moved by default; the dock sits at the bottom of the work area.
pub fn taskbar_facts() -> TaskbarFacts {
    TaskbarFacts::default()
}

pub fn battery_status() -> Option<DockBatteryInfo> {
    let entries = fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let kind = fs::read_to_string(dir.join("type")).unwrap_or_default();
        if kind.trim() != "Battery" {
            continue;
        }
        let percent = fs::read_to_string(dir.join("capacity")).ok()?;
        let status = fs::read_to_string(dir.join("status")).unwrap_or_default();
        return Some(DockBatteryInfo {
            percent: percent.trim().parse::<u8>().ok()?.min(100),
            charging: matches!(status.trim(), "Charging" | "Full"),
        });
    }
    None
}

fn fingerprint_from(start_ticks: u64, image: &Path, class: &str) -> WindowFingerprint {
    WindowFingerprint {
        start_time: start_ticks,
        image_hash: stable_hash(&image.to_string_lossy()),
        class_hash: stable_hash(class),
    }
}

fn exe_hash_of(image: &Path) -> Option<String> {
    let name = image.file_name()?.to_str()?;
    Some(stable_hash(&name.to_ascii_lowercase()))
}

fn raw_info(client: ClientWindow) -> Option<RawWindowInfo> {
    let image = x11::image_path(client.pid)?;
    let exe_name = image.file_name()?.to_str()?.to_owned();
    let start = x11::start_ticks(client.pid)?;
    Some(RawWindowInfo {
        hwnd: client.xid as isize,
        pid: client.pid,
        exe_hash: exe_hash_of(&image)?,
        fingerprint: fingerprint_from(start, &image, &client.class),
        exe_name,
        title: client.title,
        active: client.active,
        minimized: client.minimized,
        icon_key: None,
    })
}

/// Read-only list of the application windows of other programs. Never logs titles or names.
pub fn enumerate_windows(_icons: &IconStore) -> Vec<RawWindowInfo> {
    x11::clients().into_iter().filter_map(raw_info).collect()
}

/// What a recorded window id stands for now, put together from the server's answer and `/proc`.
fn live_check(
    identity: Option<Identity>,
    image: Option<&Path>,
    start_ticks: Option<u64>,
) -> LiveWindowCheck {
    let Some(identity) = identity else {
        return LiveWindowCheck {
            exists: false,
            pid: 0,
            exe_hash: String::new(),
            fingerprint: WindowFingerprint::default(),
        };
    };
    LiveWindowCheck {
        exists: true,
        pid: identity.pid,
        exe_hash: image.and_then(exe_hash_of).unwrap_or_default(),
        fingerprint: match (image, start_ticks) {
            (Some(image), Some(start)) => fingerprint_from(start, image, &identity.class),
            _ => WindowFingerprint::default(),
        },
    }
}

/// Revalidates a recorded window id before an action: the window must exist and belong to the same process
/// (id, start time), program file and window class as when it was listed.
pub fn check_live_window(raw_id: isize) -> Option<LiveWindowCheck> {
    let identity = u32::try_from(raw_id).ok().and_then(x11::identity);
    let image = identity.as_ref().and_then(|id| x11::image_path(id.pid));
    let ticks = identity.as_ref().and_then(|id| x11::start_ticks(id.pid));
    Some(live_check(identity, image.as_deref(), ticks))
}

/// Asks the window manager to raise and focus a revalidated window (and to restore it when minimized).
pub fn focus_window(raw_id: isize) -> bool {
    u32::try_from(raw_id).is_ok_and(x11::activate)
}

/// Asks a revalidated window to close like its close button does. The program may ask to save.
pub fn close_window_graceful(raw_id: isize) -> bool {
    u32::try_from(raw_id).is_ok_and(x11::close)
}

/// Keeps maximized windows off the bar while the dock is in "always" mode: reserves `strip` at the bottom, or
/// gives the space back for `None`. Only a bottom strut is used, and only in that mode.
pub fn set_reserved_space(window: &WebviewWindow, strip: Option<Area>) {
    let Some(xid) = xid_of(window) else { return };
    let strut = strip.and_then(|strip| Some(bottom_strut(x11::screen_height()?, strip)));
    x11::set_bottom_strut(xid, strut);
}

/// Marks the window list stale when a window opens, closes or takes the focus.
pub struct WinEventWatcher {
    dirty: Arc<AtomicBool>,
    watcher: Option<RootWatcher>,
}

impl WinEventWatcher {
    pub fn start() -> Self {
        let dirty = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&dirty);
        let watcher = RootWatcher::start(move |event| {
            if event == RootEvent::Windows {
                flag.store(true, Ordering::Release);
            }
        });
        Self { dirty, watcher }
    }

    pub fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    pub fn stop(&mut self) {
        if let Some(mut watcher) = self.watcher.take() {
            watcher.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn identity(pid: u32, class: &str) -> Identity {
        Identity {
            pid,
            class: class.to_owned(),
        }
    }

    #[test]
    fn a_window_that_is_gone_does_not_exist() {
        let check = live_check(None, None, None);
        assert!(!check.exists);
        assert!(!check.fingerprint.is_complete());
    }

    #[test]
    fn a_live_window_has_a_complete_fingerprint() {
        let image = PathBuf::from("/usr/bin/xterm");
        let check = live_check(Some(identity(7, "XTerm")), Some(&image), Some(99));
        assert!(check.exists);
        assert_eq!(check.pid, 7);
        assert!(check.fingerprint.is_complete());
        assert_eq!(check.exe_hash, exe_hash_of(&image).unwrap_or_default());
    }

    #[test]
    fn a_process_that_cannot_be_read_cannot_prove_identity() {
        let check = live_check(Some(identity(7, "XTerm")), None, None);
        assert!(check.exists);
        assert!(!check.fingerprint.is_complete());
    }

    #[test]
    fn the_same_program_in_another_class_or_at_another_start_has_another_fingerprint() {
        let image = PathBuf::from("/usr/bin/xterm");
        let base = fingerprint_from(99, &image, "XTerm");
        assert_ne!(base, fingerprint_from(100, &image, "XTerm"));
        assert_ne!(base, fingerprint_from(99, &image, "Other"));
        assert_ne!(
            base,
            fingerprint_from(99, Path::new("/usr/bin/other"), "XTerm")
        );
        assert_eq!(base, fingerprint_from(99, &image, "XTerm"));
    }

    /// A throwaway X client that is stopped when the test ends, whatever happens.
    struct Client(std::process::Child);

    impl Client {
        fn start(title: &str) -> Self {
            Self(
                std::process::Command::new("xterm")
                    .args(["-T", title, "-e", "sleep", "120"])
                    .spawn()
                    .expect("xterm"),
            )
        }
    }

    impl Drop for Client {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn wait_for<T>(seconds: u64, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        while std::time::Instant::now() < deadline {
            if let Some(found) = probe() {
                return Some(found);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        None
    }

    fn listed(pid: u32) -> Option<RawWindowInfo> {
        x11::clients()
            .into_iter()
            .filter_map(raw_info)
            .find(|window| window.pid == pid)
    }

    #[test]
    #[ignore = "needs Xvfb, openbox and xterm: scripts/linux-x11-suite.sh"]
    fn running_windows_get_opaque_ids_and_stale_or_recycled_ids_are_refused() {
        use super::super::dock_logic::{build_dock_snapshot, SnapshotRegistry};

        let first = Client::start("orbit-wm-test-a");
        let second = Client::start("orbit-wm-test-b");
        let (pid_a, pid_b) = (first.0.id(), second.0.id());
        let a = wait_for(10, || listed(pid_a)).expect("the first window is listed");
        let b = wait_for(10, || listed(pid_b)).expect("the second window is listed");
        assert_ne!(
            a.pid,
            std::process::id(),
            "the shell's own windows are not listed"
        );
        assert!(a.fingerprint.is_complete() && b.fingerprint.is_complete());

        let mut registry = SnapshotRegistry::default();
        let snapshot =
            build_dock_snapshot(&[], &[], &[a.clone(), b.clone()], true, None, &mut registry);
        let ids: Vec<String> = snapshot
            .items
            .iter()
            .flat_map(|group| group.windows.iter().map(|w| w.id.clone()))
            .collect();
        assert_eq!(ids.len(), 2);
        for id in &ids {
            assert!(id.starts_with("win:"), "ids are opaque snapshot ids: {id}");
            assert!(!id.contains(&a.hwnd.to_string()) && !id.contains(&b.hwnd.to_string()));
        }
        let id_a = ids
            .iter()
            .find(|id| {
                registry
                    .resolve_and_validate(id, |_| check_live_window(a.hwnd))
                    .is_some_and(|identity| identity.pid == pid_a)
            })
            .expect("an id resolves to the first window while it lives")
            .clone();

        // A recycled id: the recorded window id answers with another process, so the action is refused.
        let recycled = registry.resolve_and_validate(&id_a, |_| check_live_window(b.hwnd));
        assert!(
            recycled.is_none(),
            "a different process behind the id is refused"
        );

        // Focus goes through the window manager, and a click on close asks the window to close.
        assert!(focus_window(b.hwnd));
        assert!(wait_for(5, || (x11::front_window() == Some(b.hwnd as u32))
            .then_some(()))
        .is_some());
        let mut first = first;
        assert!(close_window_graceful(a.hwnd));
        let exited = wait_for(10, || first.0.try_wait().ok().flatten());
        assert!(
            exited.is_some(),
            "the program was asked to close, not killed"
        );

        // Stale: the window is gone, so its id is refused.
        assert!(wait_for(5, || listed(pid_a).is_none().then_some(())).is_some());
        let stale = registry.resolve_and_validate(&id_a, check_live_window);
        assert!(stale.is_none(), "an id of a closed window is refused");
    }
}

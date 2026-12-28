//! Windows-only read-only shell/window queries, `SetWinEventHook` watcher, battery status,
//! and revalidated window focus/close actions for the UI-4 bottom dock (ADR-0026).
//! Never touches, hides, or resizes `explorer.exe` or the Windows taskbar; never installs keyboard
//! hooks; never logs or persists window titles, process names, or paths.

use std::mem::size_of;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    GetCurrentThreadId, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETSTATE, ABM_GETTASKBARPOS,
    ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, PostThreadMessageW, SetForegroundWindow, ShowWindow,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND,
    GWL_EXSTYLE, GW_OWNER, MSG, OBJID_WINDOW, SW_RESTORE, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_QUIT, WS_EX_TOOLWINDOW,
};

use super::dock_logic::{
    DockBatteryInfo, LiveWindowCheck, RawWindowInfo, TaskbarEdge, TaskbarFacts, WindowFingerprint,
};
use crate::icons::{stable_hash, IconStore};
use crate::shell::monitors::Area;

const MAX_ENUM_WINDOWS: usize = 128;

/// Global dirty flag set by the `SetWinEventHook` callback (zero heap work inside the hook).
static WINDOW_EVENT_DIRTY: AtomicBool = AtomicBool::new(false);

/// Set by the same hook callback when the foreground window changed, and only while the owner turned on the
/// island's active-app pill. With the pill off the callback does no extra work.
static FOREGROUND_DIRTY: AtomicBool = AtomicBool::new(false);
static ACTIVE_APP_WANTED: AtomicBool = AtomicBool::new(false);

/// Tells the hook callback whether the pill wants foreground changes.
pub fn set_active_app_wanted(wanted: bool) {
    ACTIVE_APP_WANTED.store(wanted, Ordering::Release);
    FOREGROUND_DIRTY.store(wanted, Ordering::Release);
}

pub fn active_app_wanted() -> bool {
    ACTIVE_APP_WANTED.load(Ordering::Acquire)
}

pub fn take_foreground_dirty() -> bool {
    FOREGROUND_DIRTY.swap(false, Ordering::AcqRel)
}

/// The process that owns the foreground window. Reads the executable path and the fullscreen state only;
/// the window title is never read.
pub fn foreground_app() -> Option<crate::activeapp::ForegroundApp> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid: u32 = 0;
    // SAFETY: `pid` is a local that lives for the call.
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || window_class_is_shell(&window_class(hwnd)) {
        return None;
    }
    let facts = process_facts(pid)?;
    Some(crate::activeapp::ForegroundApp {
        pid,
        exe_path: facts.image_path,
        fullscreen: crate::shell::win32::is_fullscreen_app_active(),
    })
}

fn rect_to_area(r: RECT) -> Area {
    Area {
        x: r.left,
        y: r.top,
        width: (r.right - r.left).max(0),
        height: (r.bottom - r.top).max(0),
    }
}

/// Read-only query of Windows taskbar auto-hide state and edge (`ABM_GETSTATE`, `ABM_GETTASKBARPOS`).
/// Windows keeps its own taskbar and work area; the dock reserves no space there.
pub fn set_reserved_space(_window: &tauri::WebviewWindow, _strip: Option<Area>) {}

pub fn taskbar_facts() -> TaskbarFacts {
    let mut state_data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    // SAFETY: read-only shell query with properly initialized `cbSize`.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut state_data) };
    let auto_hide = (state & (ABS_AUTOHIDE as usize)) != 0;

    let mut pos_data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    };
    let ok = unsafe { SHAppBarMessage(ABM_GETTASKBARPOS, &mut pos_data) } != 0;
    let edge = if !ok {
        TaskbarEdge::Unknown
    } else {
        match pos_data.uEdge {
            ABE_BOTTOM => TaskbarEdge::Bottom,
            ABE_TOP => TaskbarEdge::Top,
            ABE_LEFT => TaskbarEdge::Left,
            ABE_RIGHT => TaskbarEdge::Right,
            _ => TaskbarEdge::Unknown,
        }
    };
    TaskbarFacts {
        is_hidden: crate::shell::taskbar_win::primary_is_hidden(),
        auto_hide,
        edge,
        rect: if ok {
            rect_to_area(pos_data.rc)
        } else {
            Area::default()
        },
    }
}

/// Read-only battery status via `GetSystemPowerStatus`. Returns `None` on desktops without battery.
pub fn battery_status() -> Option<DockBatteryInfo> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: plain output struct.
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    // Bit 7 (128) = no system battery; 255 = unknown status/percentage.
    if (status.BatteryFlag & 128) != 0 || status.BatteryLifePercent > 100 {
        return None;
    }
    let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
    Some(DockBatteryInfo {
        percent: status.BatteryLifePercent,
        charging,
    })
}

/// Facts of a process that do not change during its life: the full image path and the creation
/// time. Read from one limited-query handle that is always closed.
struct ProcessFacts {
    image_path: String,
    start_time: u64,
}

fn process_facts(pid: u32) -> Option<ProcessFacts> {
    // SAFETY: read-only limited process query, handle always closed.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()? };
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` and `len` outlive the call and `len` holds the buffer size in units.
    let named = unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
    };
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all four out-pointers are valid for the call; `handle` is still open.
    let timed = unsafe {
        GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).is_ok()
    };
    // SAFETY: `handle` was opened above and is closed exactly once.
    unsafe {
        let _ = CloseHandle(handle);
    }
    let start_time = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    if !named || !timed || len == 0 || start_time == 0 {
        return None;
    }
    Some(ProcessFacts {
        image_path: String::from_utf16_lossy(&buf[..len as usize]),
        start_time,
    })
}

fn fingerprint_of(facts: &ProcessFacts, class_name: &str) -> WindowFingerprint {
    WindowFingerprint {
        start_time: facts.start_time,
        image_hash: stable_hash(&facts.image_path.to_lowercase()),
        class_hash: stable_hash(class_name),
    }
}

fn exe_basename(full_path: &str) -> Option<String> {
    Path::new(full_path)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: valid out-pointer to `u32`.
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok()
    };
    ok && cloaked != 0
}

fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: `buf` is a valid writable buffer; the call returns the number of units written.
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len.min(buf.len())])
}

fn window_class_is_shell(class: &str) -> bool {
    matches!(
        class,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "Shell_InputSwitchTopLevelWindow"
    )
}

fn window_title(hwnd: HWND) -> Option<String> {
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).min(256) + 1];
    let read = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    let text = String::from_utf16_lossy(&buf[..read]).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

struct EnumCtx<'a> {
    own_pid: u32,
    fg_hwnd: HWND,
    icons: &'a IconStore,
    out: Vec<RawWindowInfo>,
}

/// Read-only enumeration of visible top-level application windows (no owner, not tool window, not
/// cloaked, non-empty title, not our own process, not shell windows). Never logs titles or names.
pub fn enumerate_windows(icons: &IconStore) -> Vec<RawWindowInfo> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lparam.0 as *mut EnumCtx<'_>) };
        if ctx.out.len() >= MAX_ENUM_WINDOWS {
            return BOOL(0);
        }
        if !unsafe { IsWindowVisible(hwnd).as_bool() } {
            return BOOL(1);
        }
        if unsafe { GetWindow(hwnd, GW_OWNER) }
            .ok()
            .is_some_and(|owner| !owner.is_invalid())
        {
            return BOOL(1);
        }
        let class = window_class(hwnd);
        let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 || is_cloaked(hwnd) || window_class_is_shell(&class) {
            return BOOL(1);
        }
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }
        let Some(title) = window_title(hwnd) else {
            return BOOL(1);
        };
        let Some(facts) = process_facts(pid) else {
            return BOOL(1);
        };
        let exe_path = facts.image_path.clone();
        let Some(exe_name) = exe_basename(&exe_path) else {
            return BOOL(1);
        };
        let exe_hash = stable_hash(&exe_name.to_ascii_lowercase());
        let icon_key = Some(ctx.icons.register(&exe_path));
        ctx.out.push(RawWindowInfo {
            hwnd: hwnd.0 as isize,
            pid,
            exe_name,
            exe_hash,
            fingerprint: fingerprint_of(&facts, &class),
            title,
            active: hwnd == ctx.fg_hwnd,
            minimized: unsafe { IsIconic(hwnd).as_bool() },
            icon_key,
        });
        BOOL(1)
    }

    let mut ctx = EnumCtx {
        own_pid: std::process::id(),
        fg_hwnd: unsafe { GetForegroundWindow() },
        icons,
        out: Vec::new(),
    };
    // SAFETY: `ctx` outlives the synchronous `EnumWindows` invocation.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut ctx as *mut EnumCtx<'_> as isize));
    }
    ctx.out
}

/// Revalidates a recorded HWND before focus/close: checks existence, PID, exe hash, process
/// creation time, full image path and window class (SEC-1 S4-A).
pub fn check_live_window(hwnd_raw: isize) -> Option<LiveWindowCheck> {
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    // SAFETY: read-only validation of an HWND before acting on it.
    if !unsafe { IsWindow(Some(hwnd)).as_bool() } {
        return Some(LiveWindowCheck {
            exists: false,
            pid: 0,
            exe_hash: String::new(),
            fingerprint: WindowFingerprint::default(),
        });
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    let facts = process_facts(pid);
    let exe_hash = facts
        .as_ref()
        .and_then(|f| exe_basename(&f.image_path))
        .map(|name| stable_hash(&name.to_ascii_lowercase()))
        .unwrap_or_default();
    let fingerprint = facts
        .as_ref()
        .map(|f| fingerprint_of(f, &window_class(hwnd)))
        .unwrap_or_default();
    Some(LiveWindowCheck {
        exists: true,
        pid,
        exe_hash,
        fingerprint,
    })
}

/// Restores (if minimized) and requests foreground focus on a revalidated window.
pub fn focus_window(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    // SAFETY: caller revalidated `IsWindow`, PID, and exe hash immediately prior.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd).as_bool()
    }
}

/// Sends a graceful `WM_CLOSE` to a revalidated window (the app may prompt to save).
pub fn close_window_graceful(hwnd_raw: isize) -> bool {
    let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
    // SAFETY: caller revalidated `IsWindow`, PID, and exe hash immediately prior.
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() }
}

unsafe extern "system" fn on_win_event(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    id_object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND || id_object == OBJID_WINDOW.0 {
        WINDOW_EVENT_DIRTY.store(true, Ordering::Release);
    }
    if event == EVENT_SYSTEM_FOREGROUND && ACTIVE_APP_WANTED.load(Ordering::Acquire) {
        FOREGROUND_DIRTY.store(true, Ordering::Release);
    }
}

/// Dedicated WinEvent hook thread for foreground/create/destroy/name changes. Stops cleanly on drop.
pub struct WinEventWatcher {
    thread_id: Arc<AtomicU32>,
    handle: Option<JoinHandle<()>>,
}

impl WinEventWatcher {
    pub fn start() -> Self {
        WINDOW_EVENT_DIRTY.store(true, Ordering::Release);
        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_ref = Arc::clone(&thread_id);
        let handle = thread::Builder::new()
            .name("dock-winevents".to_owned())
            .spawn(move || run_event_loop(&tid_ref))
            .ok();
        Self { thread_id, handle }
    }

    pub fn take_dirty(&self) -> bool {
        WINDOW_EVENT_DIRTY.swap(false, Ordering::AcqRel)
    }

    pub fn stop(&mut self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            // SAFETY: signals our own WinEvent message loop thread to unhook and exit.
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WinEventWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_event_loop(tid_slot: &AtomicU32) {
    let tid = unsafe { GetCurrentThreadId() };
    tid_slot.store(tid, Ordering::Release);
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let events = [
        (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
        (EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY),
        (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
    ];
    let mut hooks: Vec<HWINEVENTHOOK> = Vec::with_capacity(events.len());
    // SAFETY: out-of-context hooks on this message-pumping thread; every hook is unhooked before exit.
    unsafe {
        for (min_ev, max_ev) in events {
            let h = SetWinEventHook(min_ev, max_ev, None, Some(on_win_event), 0, 0, flags);
            if !h.is_invalid() {
                hooks.push(h);
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
        for h in hooks {
            let _ = UnhookWinEvent(h);
        }
    }
    tid_slot.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_process_facts_have_a_creation_time_and_the_full_image_path() {
        let facts = process_facts(std::process::id()).expect("own process is queryable");
        assert!(facts.start_time > 0);
        let exe = std::env::current_exe().unwrap();
        assert!(facts
            .image_path
            .eq_ignore_ascii_case(&exe.to_string_lossy().replace("\\\\?\\", "")));
        assert!(fingerprint_of(&facts, "X").is_complete());
    }

    #[test]
    fn a_dead_pid_has_no_facts_and_a_dead_handle_no_class() {
        assert!(process_facts(0xFFFF_FFF0).is_none());
        assert_eq!(window_class(HWND(std::ptr::null_mut())), "");
    }

    #[test]
    fn a_missing_window_is_reported_as_gone() {
        let check = check_live_window(0x7FFF_FFF0).expect("a check is always returned");
        assert!(!check.exists);
        assert!(!check.fingerprint.is_complete());
    }
}

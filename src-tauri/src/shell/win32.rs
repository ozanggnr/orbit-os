//! All Win32 and WebView2 COM calls of the app. Everything public is safe to call: a window handle may be
//! stale or wrong, the functions then fail or do nothing. Nothing here touches `explorer.exe`, the
//! shell registry keys or the desktop icons.
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

use super::watchdog::Failure;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2Controller, ICoreWebView2TrySuspendCompletedHandler, ICoreWebView2_19,
    ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, COREWEBVIEW2_PROCESS_FAILED_KIND,
    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
};
use webview2_com::{ProcessFailedEventHandler, TrySuspendCompletedHandler};
use windows::core::{w, Interface, BOOL, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::{
    DefSubclassProc, IsUserAnAdmin, RemoveWindowSubclass, SHQueryUserNotificationState,
    SetWindowSubclass, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::controller::DesktopEvent;
use super::monitors::Area;
use super::DesktopError;

const SUBCLASS_ID: usize = 0x4F52_4249;
/// Undocumented message that asks Progman for a WorkerW window behind the desktop icons.
const SPAWN_WORKERW: u32 = 0x052C;
const SHELL_MESSAGE_TIMEOUT_MS: u32 = 1000;
/// Upper limit for walks along the z-order, which can change while we walk.
const MAX_WINDOWS: usize = 2000;
const CHROME: u32 =
    WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;

/// A top-level window of any process. Only a number, so it can cross threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowHandle(isize);

impl WindowHandle {
    pub fn new(hwnd: HWND) -> Self {
        Self(hwnd.0 as isize)
    }

    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    /// Below every other window. Enforced until another layer is chosen.
    Bottom,
    /// Above every normal window, but not topmost: a frozen app must not cover the Task Manager.
    Top,
    Unchanged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    /// Title bar, borders and a taskbar button.
    pub has_chrome: bool,
    pub is_activatable: bool,
}

/// The window must not be activated by a click.
static IS_PASSIVE: AtomicBool = AtomicBool::new(false);
/// The window must stay at the bottom, whoever moves it.
static IS_PINNED: AtomicBool = AtomicBool::new(false);
/// Desktop mode: the minimise command (title-bar button, Win+Down, the system menu) is swallowed.
static BLOCKS_MINIMISE: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

type Listener = Box<dyn Fn(DesktopEvent) + Send + Sync>;
static LISTENER: OnceLock<Listener> = OnceLock::new();

fn system_error(error: windows::core::Error) -> DesktopError {
    DesktopError::System(error.to_string())
}

pub fn is_shift_held() -> bool {
    // SAFETY: no pointers; reads the key state of this session.
    let state = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) };
    state < 0
}

/// True if this process runs with administrator rights.
pub fn is_elevated() -> bool {
    // SAFETY: no arguments; only reads the token of this process.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Full bounds and work area (without the taskbar) of the primary monitor, in physical pixels.
pub fn primary_monitor() -> Option<(Area, Area)> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a live MONITORINFO and its size field is set.
    let found = unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info)
    };
    found
        .as_bool()
        .then(|| (area(info.rcMonitor), area(info.rcWork)))
}

/// 1.0 at 96 dpi.
pub fn scale_factor(window: WindowHandle) -> f64 {
    // SAFETY: no pointers; returns 0 for a window that does not exist.
    let dpi = unsafe { GetDpiForWindow(window.hwnd()) };
    f64::from(if dpi == 0 { 96 } else { dpi }) / 96.0
}

fn area(rect: RECT) -> Area {
    Area {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

/// Desktop mode never minimises; a normal window does (ADR-0039).
pub fn set_minimise_blocked(is_blocked: bool) {
    BLOCKS_MINIMISE.store(is_blocked, Ordering::Release);
}

/// True for a minimise command (the low four bits of a system command carry other data).
fn is_minimise_command(wparam: usize) -> bool {
    (wparam & 0xFFF0) == SC_MINIMIZE as usize
}

pub fn set_style(window: WindowHandle, style: Style) {
    let hwnd = window.hwnd();
    IS_PASSIVE.store(!style.is_activatable, Ordering::Release);
    // SAFETY: GWL_STYLE and GWL_EXSTYLE hold plain flag bits, no pointers. The last call makes
    // Windows recompute the frame.
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let old = current & !(WS_CHILD.0 | WS_POPUP.0);
        let base = if style.has_chrome {
            old | CHROME
        } else {
            (old & !CHROME) | WS_POPUP.0
        };
        let managed = WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_APPWINDOW.0;
        let kind = if style.has_chrome {
            WS_EX_APPWINDOW.0
        } else {
            WS_EX_TOOLWINDOW.0
        };
        let passive = if style.is_activatable {
            0
        } else {
            WS_EX_NOACTIVATE.0
        };
        let current_extended = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let extended = (current_extended & !managed) | kind | passive;
        if (current, current_extended) == (base, extended) {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_STYLE, base as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, extended as isize);
        let flags = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
    }
}

pub fn hide(window: WindowHandle) {
    IS_PINNED.store(false, Ordering::Release);
    // SAFETY: no pointers; does nothing for a window that does not exist.
    let _ = unsafe { ShowWindow(window.hwnd(), SW_HIDE) };
}

pub fn is_visible(window: WindowHandle) -> bool {
    // SAFETY: no pointers; returns false for a window that does not exist.
    unsafe { IsWindowVisible(window.hwnd()) }.as_bool()
}

/// Shows the window without activating it. A minimized or maximized window is restored first.
pub fn show(window: WindowHandle, bounds: Option<Area>, layer: Layer) -> Result<(), DesktopError> {
    let hwnd = window.hwnd();
    IS_PINNED.store(layer == Layer::Bottom, Ordering::Release);
    let after = match layer {
        Layer::Bottom => Some(HWND_BOTTOM),
        Layer::Top => Some(HWND_TOP),
        Layer::Unchanged => None,
    };
    let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
    if bounds.is_none() {
        flags |= SWP_NOMOVE | SWP_NOSIZE;
    }
    if after.is_none() {
        flags |= SWP_NOZORDER;
    }
    let target = bounds.unwrap_or_default();
    // SAFETY: no pointers; every call fails for a window that does not exist.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let cmd = if layer == Layer::Top {
                SW_RESTORE
            } else {
                SW_SHOWNOACTIVATE
            };
            let _ = ShowWindow(hwnd, cmd);
        } else if bounds.is_some() && IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(
            hwnd,
            after,
            target.x,
            target.y,
            target.width,
            target.height,
            flags,
        )
    }
    .map_err(system_error)
}

/// Puts the window at the top of the normal windows without activating it: while "Show desktop"
/// (Win+D) has lifted the desktop above all other windows, and when Windows refuses the focus.
pub fn raise_without_focus(window: WindowHandle) {
    IS_PINNED.store(false, Ordering::Release);
    let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
    // SAFETY: no pointers. HWND_TOP alone is ignored for a process that is not in front; the
    // detour over topmost is not.
    unsafe {
        let _ = SetWindowPos(window.hwnd(), Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetWindowPos(window.hwnd(), Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
    }
}

/// Gives the window the keyboard focus. Returns whether Windows allowed it.
pub fn activate(window: WindowHandle) -> bool {
    // SAFETY: no pointers; fails for a window that does not exist.
    unsafe { SetForegroundWindow(window.hwnd()) }.as_bool() && is_foreground(window)
}

/// The active window, or a window it owns, is `window`.
pub fn is_foreground(window: WindowHandle) -> bool {
    // SAFETY: no pointers; a null foreground window has a null ancestor.
    let owner = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) };
    !owner.is_invalid() && owner == window.hwnd()
}

/// The active window, if it belongs to something else than the desktop itself.
pub fn foreground_app() -> Option<WindowHandle> {
    // SAFETY: no arguments; returns null if no window is active.
    let hwnd = unsafe { GetForegroundWindow() };
    (!hwnd.is_invalid() && !is_desktop(hwnd)).then(|| WindowHandle::new(hwnd))
}

/// Hands the focus back to `previous`, or to the desktop if that window is gone.
pub fn give_focus_to(previous: Option<WindowHandle>) {
    let target = previous.map(WindowHandle::hwnd);
    // SAFETY: no pointers. A handle that was reused since then belongs to a window that may be
    // activated like any other.
    unsafe {
        let usable = target.filter(|hwnd| {
            IsWindow(Some(*hwnd)).as_bool()
                && IsWindowVisible(*hwnd).as_bool()
                && !IsIconic(*hwnd).as_bool()
                && !IsHungAppWindow(*hwnd).as_bool()
        });
        let _ = SetForegroundWindow(usable.unwrap_or_else(|| GetShellWindow()));
    }
}

/// Ends this process at once. A normal exit runs DLL cleanup, which can wait for a stuck webview.
pub fn terminate() {
    // SAFETY: no pointers; the pseudo handle of this process is always valid.
    let result = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    if let Err(error) = result {
        tracing::error!(%error, "the process could not be ended");
    }
}

/// The pointer is over this window: inside its rectangle, and the window that is under the pointer is this one or
/// one of its children (the webview). The island or the dock above it, or a program that covers it, mean that the
/// pointer is not over it, so that the window can rest while the user works in another Orbit window (M10b-2).
/// False when something cannot be read.
pub fn is_pointer_over(window: WindowHandle) -> bool {
    let mut pointer = POINT::default();
    let mut rect = RECT::default();
    // SAFETY: both out pointers are valid for the calls; a stale handle makes the second call fail, and
    // WindowFromPoint and IsChild only read.
    unsafe {
        let is_inside = GetCursorPos(&mut pointer).is_ok()
            && GetWindowRect(window.hwnd(), &mut rect).is_ok()
            && pointer.x >= rect.left
            && pointer.x < rect.right
            && pointer.y >= rect.top
            && pointer.y < rect.bottom;
        if !is_inside {
            return false;
        }
        let hit = WindowFromPoint(pointer);
        is_hit_on_window(
            hit == window.hwnd(),
            !hit.is_invalid() && IsChild(window.hwnd(), hit).as_bool(),
        )
    }
}

/// The decision of `is_pointer_over` once the window under the pointer is known.
fn is_hit_on_window(is_the_window: bool, is_its_child: bool) -> bool {
    is_the_window || is_its_child
}

pub fn is_minimized(window: WindowHandle) -> bool {
    // SAFETY: no pointers; returns false for a window that does not exist.
    unsafe { IsIconic(window.hwnd()) }.as_bool()
}

/// A game, a video or a presentation owns the screen.
pub fn is_fullscreen_app_active() -> bool {
    // SAFETY: no arguments; the binding owns the out pointer.
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| {
        [
            QUNS_BUSY,
            QUNS_RUNNING_D3D_FULL_SCREEN,
            QUNS_PRESENTATION_MODE,
        ]
        .contains(&state)
    })
}

/// One window above `window` hides all of `region`. Several windows that cover it only together
/// are not detected, which costs some drawing but never freezes a visible window.
pub fn is_covered(window: WindowHandle, region: Area) -> bool {
    windows_above(window).any(|hwnd| is_opaque(hwnd) && frame(hwnd).contains(region))
}

/// "Show desktop" lifts the desktop window above the normal windows.
pub fn is_desktop_above(window: WindowHandle) -> bool {
    windows_above(window).any(is_desktop)
}

/// The desktop is the active window: the user clicked it, or pressed Win+D.
pub fn is_desktop_active() -> bool {
    // SAFETY: no arguments; returns null if no window is active.
    let hwnd = unsafe { GetForegroundWindow() };
    !hwnd.is_invalid() && is_desktop(hwnd)
}

fn windows_above(window: WindowHandle) -> impl Iterator<Item = HWND> {
    let next = |hwnd: &HWND| {
        // SAFETY: no pointers; fails at the end of the list and for a window that is gone.
        unsafe { GetWindow(*hwnd, GW_HWNDPREV) }.ok()
    };
    std::iter::successors(Some(window.hwnd()), next)
        .skip(1)
        .take(MAX_WINDOWS)
}

/// The window that holds the desktop icons: Progman, or a WorkerW window.
fn is_desktop(hwnd: HWND) -> bool {
    // SAFETY: the class name is a static string; fails for a window that does not exist.
    unsafe { FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), PCWSTR::null()) }.is_ok()
        && is_visible(WindowHandle::new(hwnd))
}

fn is_opaque(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` is a live u32 and its size is passed; the other calls take no pointers.
    unsafe {
        let is_known = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
        .is_ok();
        let extended = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        is_known
            && cloaked == 0
            && IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && extended & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) == 0
    }
}

/// The visible frame, without the invisible resize borders.
fn frame(hwnd: HWND) -> Area {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live RECT and its size is passed.
    let result = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
    };
    result.map(|()| area(rect)).unwrap_or_default()
}

/// Experimental (`desktop-workerw`): makes the window a child of the WorkerW behind the icons.
pub fn embed_behind_icons(window: WindowHandle, bounds: Area) -> Result<(), DesktopError> {
    let worker = find_workerw()?;
    let hwnd = window.hwnd();
    IS_PINNED.store(false, Ordering::Release);
    // SAFETY: both windows were looked up right before; the calls fail if one is gone. `origin`
    // is a live RECT.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let child = (style & !WS_POPUP.0) | WS_CHILD.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, child as isize);
        SetParent(hwnd, Some(worker)).map_err(system_error)?;
        let mut origin = RECT::default();
        GetWindowRect(worker, &mut origin).map_err(system_error)?;
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            bounds.x - origin.left,
            bounds.y - origin.top,
            bounds.width,
            bounds.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        )
        .map_err(system_error)
    }
}

pub fn is_embedded(window: WindowHandle) -> bool {
    // SAFETY: no pointers; returns 0 for a window that does not exist.
    let style = unsafe { GetWindowLongPtrW(window.hwnd(), GWL_STYLE) } as u32;
    style & WS_CHILD.0 != 0
}

pub fn detach(window: WindowHandle) {
    if !is_embedded(window) {
        return;
    }
    // SAFETY: no pointers. The parent has to change before WS_CHILD is cleared by `set_style`.
    unsafe {
        let _ = SetParent(window.hwnd(), None);
    }
}

/// Windows 11 24H2 and later keep the WorkerW inside Progman; older versions keep it next to it.
fn find_workerw() -> Result<HWND, DesktopError> {
    // SAFETY: the class names are static strings, and no pointer is passed in the message.
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).map_err(system_error)?;
        SendMessageTimeoutW(
            progman,
            SPAWN_WORKERW,
            WPARAM(0xD),
            LPARAM(0x1),
            SMTO_ABORTIFHUNG,
            SHELL_MESSAGE_TIMEOUT_MS,
            None,
        );
        if let Ok(worker) = FindWindowExW(Some(progman), None, w!("WorkerW"), PCWSTR::null()) {
            return Ok(worker);
        }
        let mut previous = None;
        for _ in 0..MAX_WINDOWS {
            let host = FindWindowExW(None, previous, PCWSTR::null(), PCWSTR::null())
                .map_err(system_error)?;
            if is_desktop(host) {
                return FindWindowExW(None, Some(host), w!("WorkerW"), PCWSTR::null())
                    .map_err(system_error);
            }
            previous = Some(host);
        }
    }
    Err(DesktopError::System("no WorkerW window".to_owned()))
}

/// Reports desktop events of this session to `listener`. Call once, on the thread that runs the
/// message loop of `window`; the listener is called on that thread.
pub fn watch(window: WindowHandle, listener: Listener) -> Result<(), DesktopError> {
    LISTENER
        .set(listener)
        .map_err(|_| DesktopError::System("already watching".to_owned()))?;
    let hwnd = window.hwnd();
    // SAFETY: both callbacks are functions of this module that live as long as the process. The
    // strings are static. The property value is a flag, not a real handle.
    unsafe {
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Release,
        );
        SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, 0)
            .ok()
            .map_err(system_error)?;
        // Without this property the taskbar treats a window of monitor size as a fullscreen app.
        let flag = HANDLE(std::ptr::without_provenance_mut(1));
        SetPropW(hwnd, w!("NonRudeHWND"), Some(flag)).map_err(system_error)?;
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).map_err(system_error)?;
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if hook.is_invalid() {
            return Err(DesktopError::System("no foreground events".to_owned()));
        }
    }
    Ok(())
}

/// A panic must not unwind into Windows code.
fn notify(event: DesktopEvent) {
    if let Some(listener) = LISTENER.get() {
        let _ = catch_unwind(AssertUnwindSafe(|| listener(event)));
    }
}

// SAFETY contract: called by Windows only, on the thread that called `watch`.
unsafe extern "system" fn on_foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    notify(DesktopEvent::ForegroundChanged);
}

// SAFETY contract: called by Windows only, with the arguments that belong to `message`.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE if IS_PASSIVE.load(Ordering::Acquire) => {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        WM_SYSCOMMAND
            if BLOCKS_MINIMISE.load(Ordering::Acquire) && is_minimise_command(wparam.0) =>
        {
            return LRESULT(0);
        }
        WM_WINDOWPOSCHANGING if IS_PINNED.load(Ordering::Acquire) => {
            // SAFETY: for this message `lparam` points to a WINDOWPOS that we may change.
            if let Some(position) = unsafe { (lparam.0 as *mut WINDOWPOS).as_mut() } {
                position.hwndInsertAfter = HWND_BOTTOM;
            }
        }
        WM_NCDESTROY => {
            // SAFETY: removes exactly the subclass that `watch` installed.
            // The property that `watch` set has to go before the window does.
            let _: BOOL = unsafe {
                let _ = RemovePropW(hwnd, w!("NonRudeHWND"));
                RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID)
            };
        }
        _ => {}
    }
    // SAFETY: passes the unchanged arguments on to the next handler.
    let result = unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    // After the other handlers, so that a correction of the bounds has the last word.
    if let Some(event) = desktop_event(message, wparam) {
        notify(event);
    }
    result
}

fn desktop_event(message: u32, wparam: WPARAM) -> Option<DesktopEvent> {
    let detail = u32::try_from(wparam.0).unwrap_or(0);
    match (message, detail) {
        (WM_DISPLAYCHANGE | WM_DPICHANGED, _) => Some(DesktopEvent::DesktopChanged),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK) => Some(DesktopEvent::SessionLocked),
        (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK) => Some(DesktopEvent::SessionUnlocked),
        (WM_POWERBROADCAST, PBT_APMSUSPEND) => Some(DesktopEvent::Suspending),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC) => Some(DesktopEvent::Resumed),
        (message, _) if message != 0 && message == TASKBAR_CREATED.load(Ordering::Acquire) => {
            Some(DesktopEvent::DesktopChanged)
        }
        _ => None,
    }
}

/// Suspends the webview of a hidden window to give its memory back, or wakes it up. Main thread
/// only. The caller can ignore a failure: an awake webview is a correct webview.
pub fn set_webview_active(
    controller: &ICoreWebView2Controller,
    is_active: bool,
) -> Result<(), DesktopError> {
    // SAFETY: the controller is alive for this call, and this is the thread that created it.
    // WebView2 keeps its own reference to the handler.
    unsafe {
        let webview: ICoreWebView2_3 = controller
            .CoreWebView2()
            .and_then(|webview| webview.cast())
            .map_err(system_error)?;
        if !is_active {
            controller.SetIsVisible(false).map_err(system_error)?;
            return webview.TrySuspend(&on_suspended()).map_err(system_error);
        }
        // First, and whatever happens next: this also resumes a suspended webview, and the webview
        // of a window that was created hidden would not draw its first frame without it.
        controller.SetIsVisible(true).map_err(system_error)?;
        let mut is_suspended = BOOL::default();
        webview
            .IsSuspended(&mut is_suspended)
            .map_err(system_error)?;
        if is_suspended.as_bool() {
            webview.Resume().map_err(system_error)?;
        }
        Ok(())
    }
}

/// Asks a visible webview to keep less memory (UI-4 Step 0). Unlike `TrySuspend` the webview keeps
/// drawing, so the idle island pill stays on screen. Main thread only.
pub fn set_webview_memory_low(
    controller: &ICoreWebView2Controller,
    is_low: bool,
) -> Result<(), DesktopError> {
    let level = if is_low {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
    } else {
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
    };
    // SAFETY: the controller is alive for this call, and this is the thread that created it.
    unsafe {
        let webview: ICoreWebView2_19 = controller
            .CoreWebView2()
            .and_then(|webview| webview.cast())
            .map_err(system_error)?;
        webview
            .SetMemoryUsageTargetLevel(level)
            .map_err(system_error)
    }
}

/// Maps a WebView2 failure kind to the two the watchdog tells apart. Other kinds (GPU, utility,
/// frames) are recovered by WebView2 itself, so they return `None`.
pub fn failure_from_kind(kind: COREWEBVIEW2_PROCESS_FAILED_KIND) -> Option<Failure> {
    match kind {
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => Some(Failure::Browser),
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
        | COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE => Some(Failure::Renderer),
        _ => None,
    }
}

/// Calls `on_failure` when the browser or renderer process of this webview fails. The callback
/// runs on the thread that owns the webview. Main thread only.
pub fn watch_process_failures(
    controller: &ICoreWebView2Controller,
    on_failure: impl Fn(Failure) + 'static,
) -> Result<(), DesktopError> {
    let handler = ProcessFailedEventHandler::create(Box::new(move |_sender, args| {
        if let Some(args) = args {
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            // SAFETY: `args` is alive for this call and `kind` is a valid out value.
            if unsafe { args.ProcessFailedKind(&mut kind) }.is_ok() {
                if let Some(failure) = failure_from_kind(kind) {
                    on_failure(failure);
                }
            }
        }
        Ok(())
    }));
    let mut token = 0_i64;
    // SAFETY: the controller is alive for this call; WebView2 keeps its own reference to the handler.
    unsafe {
        controller
            .CoreWebView2()
            .and_then(|webview| webview.add_ProcessFailed(&handler, &mut token))
            .map_err(system_error)
    }
}

/// Reloads the page of this webview. Main thread only.
pub fn reload_webview(controller: &ICoreWebView2Controller) -> Result<(), DesktopError> {
    // SAFETY: the controller is alive for this call, and this is the thread that created it.
    unsafe {
        controller
            .CoreWebView2()
            .and_then(|webview| webview.Reload())
            .map_err(system_error)
    }
}

/// Turns the browser's own right-click menu (copy image, save image as, and so on) on or off for this webview.
/// Main thread only.
pub fn set_default_context_menus(
    controller: &ICoreWebView2Controller,
    is_enabled: bool,
) -> Result<(), DesktopError> {
    // SAFETY: the controller is alive for this call, and this is the thread that created it.
    unsafe {
        controller
            .CoreWebView2()
            .and_then(|webview| webview.Settings())
            .and_then(|settings| settings.SetAreDefaultContextMenusEnabled(is_enabled))
            .map_err(system_error)
    }
}

fn on_suspended() -> ICoreWebView2TrySuspendCompletedHandler {
    TrySuspendCompletedHandler::create(Box::new(|result, is_suspended| {
        tracing::info!(is_suspended, is_ok = result.is_ok(), "webview suspend");
        Ok(())
    }))
}

#[cfg(test)]
mod pointer_tests {
    use super::{desktop_event, is_hit_on_window, DesktopEvent, TASKBAR_CREATED};
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::WPARAM;

    #[test]
    fn only_the_window_itself_or_its_children_count_as_under_the_pointer() {
        assert!(is_hit_on_window(true, false));
        assert!(is_hit_on_window(false, true));
        // The island, the dock or another program above the window: neither the window nor a child of it.
        assert!(!is_hit_on_window(false, false));
    }

    #[test]
    fn only_a_minimise_command_counts_as_one() {
        use super::is_minimise_command;
        use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_MINIMIZE};
        assert!(is_minimise_command(SC_MINIMIZE as usize));
        // The low bits carry the mouse flag of a title-bar click.
        assert!(is_minimise_command(SC_MINIMIZE as usize | 0x2));
        assert!(!is_minimise_command(SC_CLOSE as usize));
    }

    #[test]
    fn the_messages_of_the_desktop_become_the_events_of_the_shell() {
        use windows::Win32::UI::WindowsAndMessaging::{WM_DISPLAYCHANGE, WM_DPICHANGED};
        let none = WPARAM(0);
        assert_eq!(
            desktop_event(WM_DISPLAYCHANGE, none),
            Some(DesktopEvent::DesktopChanged)
        );
        assert_eq!(
            desktop_event(WM_DPICHANGED, none),
            Some(DesktopEvent::DesktopChanged)
        );
        assert_eq!(desktop_event(0, none), None);
        // A restarted Explorer broadcasts a registered message; the dock and the island follow it.
        TASKBAR_CREATED.store(0xC123, Ordering::Release);
        assert_eq!(
            desktop_event(0xC123, none),
            Some(DesktopEvent::DesktopChanged)
        );
        assert_eq!(desktop_event(0xC124, none), None);
    }
}

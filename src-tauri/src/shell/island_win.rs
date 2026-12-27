//! Windows-only helpers for the UI-2 island/dock spike. Never touches `explorer.exe` or the
//! Windows taskbar; applies non-activating topmost tool-window styles and read-only queries.

use tauri::WebviewWindow;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, MONITORINFOF_PRIMARY,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

use super::MonitorRect;
use crate::shell::monitors::Area;
use crate::shell::win32;

#[derive(Debug, Default, Clone, Copy)]
pub struct ForegroundFacts {
    pub rect: Option<Area>,
    pub is_maximized: bool,
    pub is_desktop: bool,
    pub is_fullscreen_state: bool,
}

fn rect_to_area(r: RECT) -> Area {
    Area {
        x: r.left,
        y: r.top,
        width: (r.right - r.left).max(0),
        height: (r.bottom - r.top).max(0),
    }
}

pub fn configure_overlay(window: &WebviewWindow, rect: Area) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);
    // SAFETY: valid top-level HWND owned by this process; removes taskbar/Alt+Tab presence and
    // prevents focus activation while placing topmost without activating.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next =
            (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
    }
}

pub fn position_topmost(window: &WebviewWindow, rect: Area) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);
    // SAFETY: valid top-level HWND owned by this process.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            SWP_NOACTIVATE,
        );
    }
}

pub fn show_no_activate(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // SAFETY: valid top-level HWND owned by this process.
    unsafe {
        let _ = ShowWindow(HWND(hwnd.0), SW_SHOWNOACTIVATE);
    }
}

pub fn hide_window(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // SAFETY: valid top-level HWND owned by this process.
    unsafe {
        let _ = ShowWindow(HWND(hwnd.0), SW_HIDE);
    }
}

/// Toggles click-through (`WS_EX_TRANSPARENT`) directly via Win32 so `tao`'s cached
/// `GWL_EXSTYLE` cannot clobber `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST`.
pub fn set_click_through(window: &WebviewWindow, ignore: bool) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);
    // SAFETY: valid top-level HWND owned by this process.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let base = (ex & !WS_EX_APPWINDOW.0)
            | WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0
            | WS_EX_TOPMOST.0
            | WS_EX_LAYERED.0;
        let next = if ignore {
            base | WS_EX_TRANSPARENT.0
        } else {
            base & !WS_EX_TRANSPARENT.0
        };
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Captures the current external foreground HWND (never Orbit's own process) so focus can be
/// returned when the user collapses the island after typing.
pub fn capture_external_foreground() -> Option<isize> {
    // SAFETY: read-only Win32 queries.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    (pid != std::process::id()).then_some(hwnd.0 as isize)
}

/// Temporarily makes the island window activatable and focuses it (called only on user click into
/// a text input or explicit island hotkey).
pub fn activate_for_input(window: &WebviewWindow) {
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    let hwnd = HWND(hwnd.0);
    // SAFETY: valid top-level HWND owned by this process.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next = (ex & !(WS_EX_APPWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TRANSPARENT.0))
            | WS_EX_TOOLWINDOW.0
            | WS_EX_TOPMOST.0
            | WS_EX_LAYERED.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
    }
    let _ = window.set_focus();
}

/// Restores `WS_EX_NOACTIVATE` on the island window and returns focus to the previously focused app.
pub fn restore_non_activating(window: &WebviewWindow, previous_hwnd: Option<isize>) {
    if let Ok(hwnd) = window.hwnd() {
        let hwnd = HWND(hwnd.0);
        // SAFETY: valid top-level HWND owned by this process.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let next = (ex & !WS_EX_APPWINDOW.0)
                | WS_EX_TOOLWINDOW.0
                | WS_EX_NOACTIVATE.0
                | WS_EX_TOPMOST.0
                | WS_EX_LAYERED.0;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
    if let Some(prev) = previous_hwnd {
        let target = HWND(prev as *mut core::ffi::c_void);
        // SAFETY: checked with IsWindow + IsWindowVisible before restoring foreground.
        unsafe {
            if IsWindow(Some(target)).as_bool() && IsWindowVisible(target).as_bool() {
                let _ = SetForegroundWindow(target);
            }
        }
    }
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut pt = POINT::default();
    // SAFETY: plain output struct.
    unsafe { GetCursorPos(&mut pt).ok()? };
    Some((pt.x, pt.y))
}

pub fn all_monitors() -> Vec<MonitorRect> {
    unsafe extern "system" fn collect(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) };
        list.push(h);
        BOOL(1)
    }
    let mut handles: Vec<HMONITOR> = Vec::new();
    // SAFETY: `handles` stays alive for the synchronous `EnumDisplayMonitors` call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut handles as *mut Vec<HMONITOR> as isize),
        );
    }
    handles.into_iter().filter_map(monitor_info).collect()
}

fn monitor_info(h: HMONITOR) -> Option<MonitorRect> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: valid `cbSize` and `HMONITOR` from `EnumDisplayMonitors`.
    let ok = unsafe { GetMonitorInfoW(h, &mut info).as_bool() };
    if !ok {
        return None;
    }
    let (mut dx, mut dy) = (96u32, 96u32);
    // SAFETY: output integers.
    let _ = unsafe { GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
    Some(MonitorRect {
        monitor: rect_to_area(info.rcMonitor),
        work_area: rect_to_area(info.rcWork),
        scale: (f64::from(dx) / 96.0).max(1.0),
        is_primary: (info.dwFlags & MONITORINFOF_PRIMARY) != 0,
    })
}

pub fn foreground_facts(_monitor: Area) -> ForegroundFacts {
    let is_fullscreen_state = win32::is_fullscreen_app_active();
    // SAFETY: read-only queries on the current foreground HWND.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return ForegroundFacts {
            is_fullscreen_state,
            ..ForegroundFacts::default()
        };
    }
    let mut fg_pid: u32 = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
    }
    let is_own = fg_pid == std::process::id();
    let mut r = RECT::default();
    let rect = unsafe { GetWindowRect(hwnd, &mut r).ok() }.map(|()| rect_to_area(r));
    let is_maximized = !is_own && unsafe { IsZoomed(hwnd).as_bool() };
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    let class = String::from_utf16_lossy(&buf[..len]);
    let is_desktop = is_own
        || matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        );
    ForegroundFacts {
        rect,
        is_maximized,
        is_desktop,
        is_fullscreen_state,
    }
}

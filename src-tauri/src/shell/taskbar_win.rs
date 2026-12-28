//! The real taskbar (ADR-0039, UI-9a). It reads and writes the primary taskbar's auto-hide state with
//! `SHAppBarMessage(ABM_GETSTATE / ABM_SETSTATE)`, and it shows or hides the taskbar windows of every monitor
//! (`Shell_TrayWnd` and `Shell_SecondaryTrayWnd`) with `ShowWindow`. It never moves or resizes them, and it
//! never touches `explorer.exe` itself.

use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOWNA,
};

/// More taskbars than this is not a real setup; the cap keeps a misbehaving shell from looping forever.
const MAX_SECONDARY_TASKBARS: usize = 16;

use super::taskbar::{TaskbarApi, TaskbarError};

pub struct WindowsTaskbar;

fn tray() -> Result<HWND, TaskbarError> {
    // SAFETY: both arguments are a constant class name and a null title; the call returns an error when
    // there is no such window.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.map_err(|_| TaskbarError::NotFound)
}

/// The taskbar windows of the other monitors. There are none when the setting "show taskbar on all displays"
/// is off or when there is one monitor.
fn secondary_trays() -> Vec<HWND> {
    let mut found = Vec::new();
    let mut previous: Option<HWND> = None;
    while found.len() < MAX_SECONDARY_TASKBARS {
        // SAFETY: both strings are constants; `previous` is a window this loop just got, and the call
        // returns an error when there is no further window.
        let next =
            unsafe { FindWindowExW(None, previous, w!("Shell_SecondaryTrayWnd"), PCWSTR::null()) };
        match next {
            Ok(window) if !window.is_invalid() => {
                found.push(window);
                previous = Some(window);
            }
            _ => break,
        }
    }
    found
}

/// True when the primary taskbar window exists and is not shown. Read only; the dock uses it to sit flush at
/// the bottom of the screen when the taskbar is out of the way.
pub fn primary_is_hidden() -> bool {
    // SAFETY: the handle comes from a successful lookup just before; a stale handle makes the call return false.
    tray().is_ok_and(|window| !unsafe { IsWindowVisible(window) }.as_bool())
}

fn data(window: HWND, flags: u32) -> APPBARDATA {
    APPBARDATA {
        cbSize: u32::try_from(size_of::<APPBARDATA>()).unwrap_or(0),
        hWnd: window,
        lParam: LPARAM(isize::try_from(flags).unwrap_or(0)),
        ..APPBARDATA::default()
    }
}

fn state(window: HWND) -> u32 {
    let mut request = data(window, 0);
    // SAFETY: `request` is a valid, initialised APPBARDATA that lives for this call.
    let result = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut request) };
    u32::try_from(result).unwrap_or(0)
}

impl TaskbarApi for WindowsTaskbar {
    fn is_auto_hide(&self) -> Result<bool, TaskbarError> {
        let window = tray()?;
        Ok(state(window) & ABS_AUTOHIDE != 0)
    }

    fn set_auto_hide(&self, on: bool) -> Result<(), TaskbarError> {
        let window = tray()?;
        // Keep the "always on top" bit as the user has it.
        let keep = state(window) & ABS_ALWAYSONTOP;
        let wanted = keep | if on { ABS_AUTOHIDE } else { 0 };
        let mut request = data(window, wanted);
        // SAFETY: `request` is a valid, initialised APPBARDATA that lives for this call.
        unsafe { SHAppBarMessage(ABM_SETSTATE, &mut request) };
        // The message has no result: read it back to learn whether it worked.
        if (state(window) & ABS_AUTOHIDE != 0) == on {
            Ok(())
        } else {
            Err(TaskbarError::Refused)
        }
    }

    fn are_windows_hidden(&self) -> Result<bool, TaskbarError> {
        let window = tray()?;
        // SAFETY: the handle comes from a successful lookup just before; a stale handle makes the call return false.
        Ok(!unsafe { IsWindowVisible(window) }.as_bool())
    }

    fn set_windows_hidden(&self, hidden: bool) -> Result<(), TaskbarError> {
        let mut windows = vec![tray()?];
        windows.extend(secondary_trays());
        for window in windows {
            // SAFETY: a stale handle makes these calls do nothing. `SW_SHOWNA` shows the window without
            // taking focus, and it is only used on a window that is hidden.
            unsafe {
                if hidden {
                    let _ = ShowWindow(window, SW_HIDE);
                } else if !IsWindowVisible(window).as_bool() {
                    let _ = ShowWindow(window, SW_SHOWNA);
                }
            }
        }
        Ok(())
    }
}

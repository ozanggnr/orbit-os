//! The real primary taskbar (ADR-0039). It reads and writes the taskbar's auto-hide state with
//! `SHAppBarMessage(ABM_GETSTATE / ABM_SETSTATE)`. It never hides or moves the taskbar window itself, and it
//! only ever talks to the primary taskbar (`Shell_TrayWnd`); secondary taskbars are not touched.

use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

use super::taskbar::{TaskbarApi, TaskbarError};

pub struct WindowsTaskbar;

fn tray() -> Result<HWND, TaskbarError> {
    // SAFETY: both arguments are a constant class name and a null title; the call returns an error when
    // there is no such window.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()) }.map_err(|_| TaskbarError::NotFound)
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
}

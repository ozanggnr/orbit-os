//! Reads the system facts that `requirements` needs, and shows its one message. Runs before Tauri starts.
#![deny(clippy::undocumented_unsafe_blocks)]

use webview2_com::Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

const BUILD_BUFFER: usize = 32;

/// The Windows build number, such as 26100. `None` when it cannot be read.
pub fn windows_build() -> Option<u32> {
    let mut buffer = [0u16; BUILD_BUFFER];
    let mut bytes = u32::try_from(std::mem::size_of_val(&buffer)).ok()?;
    // SAFETY: `buffer` and `bytes` live for the call and `bytes` is the real size of `buffer`.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status.is_err() {
        return None;
    }
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
        .trim()
        .parse()
        .ok()
}

/// The installed WebView2 Runtime version, or `None` when there is none.
pub fn webview2_version() -> Option<String> {
    let mut version = PWSTR::null();
    // SAFETY: `version` is a valid out pointer; a successful call fills it with a COM string that is freed below.
    let result =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    if result.is_err() || version.is_null() {
        return None;
    }
    // SAFETY: the pointer is a valid, NUL-terminated string that was just returned by the call above.
    let text = unsafe { version.to_string() }.ok();
    // SAFETY: the string was allocated by the WebView2 loader with CoTaskMemAlloc and is not used afterwards.
    unsafe { CoTaskMemFree(Some(version.0.cast())) };
    text
}

/// One error box with an OK button. Blocks until it is closed.
pub fn show_error(title: &str, text: &str) {
    // SAFETY: both strings live for the call; no window owns the box.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR,
        );
    }
}

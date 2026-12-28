//! Read-only registry access for app discovery (UI-9a): the names of the sub keys of a key and the text value of a
//! key. Nothing is written, and an absent key is an empty answer, not an error.
#![deny(clippy::undocumented_unsafe_blocks)]

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ,
};

/// Upper limit of sub keys read from one key, so a damaged registry cannot make the scan run for long.
const MAX_SUB_KEYS: u32 = 4_000;
/// Longest key name and value Windows allows is below this many UTF-16 units.
const MAX_NAME_UNITS: usize = 260;
const MAX_VALUE_UNITS: usize = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hive {
    Machine,
    User,
}

fn wide(text: &str) -> Vec<u16> {
    std::ffi::OsStr::new(text)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn root(hive: Hive) -> HKEY {
    match hive {
        Hive::Machine => HKEY_LOCAL_MACHINE,
        Hive::User => HKEY_CURRENT_USER,
    }
}

/// Opens a key for reading, runs `body` and closes the key. `None` when the key cannot be opened.
fn with_key<T>(hive: Hive, path: &str, body: impl FnOnce(HKEY) -> T) -> Option<T> {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: `path` is NUL terminated and outlives the call; `key` is a valid out pointer.
    let opened =
        unsafe { RegOpenKeyExW(root(hive), PCWSTR(path.as_ptr()), None, KEY_READ, &mut key) };
    if opened != ERROR_SUCCESS {
        return None;
    }
    let result = body(key);
    // SAFETY: `key` was opened above and is closed once.
    unsafe {
        let _ = RegCloseKey(key);
    }
    Some(result)
}

/// The names of the sub keys of `path`.
pub fn sub_keys(hive: Hive, path: &str) -> Vec<String> {
    with_key(hive, path, |key| {
        let mut names = Vec::new();
        for index in 0..MAX_SUB_KEYS {
            let mut buffer = [0u16; MAX_NAME_UNITS];
            let mut length = MAX_NAME_UNITS as u32;
            // SAFETY: `buffer` holds `length` units and both outlive the call; the other pointers are null.
            let code = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut length,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if code == ERROR_NO_MORE_ITEMS {
                break;
            }
            if code == ERROR_SUCCESS {
                let used = (length as usize).min(MAX_NAME_UNITS);
                names.push(String::from_utf16_lossy(&buffer[..used]));
            }
        }
        names
    })
    .unwrap_or_default()
}

/// The text value `name` of `path` (`""` is the default value), environment variables expanded.
pub fn text_value(hive: Hive, path: &str, name: &str) -> Option<String> {
    let wide_name = wide(name);
    with_key(hive, path, |key| {
        let mut buffer = [0u16; MAX_VALUE_UNITS];
        let mut bytes = (MAX_VALUE_UNITS * 2) as u32;
        let value = if name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(wide_name.as_ptr())
        };
        // SAFETY: `buffer` holds `bytes` bytes and both outlive the call; the name is NUL terminated or null.
        let code = unsafe {
            RegGetValueW(
                key,
                PCWSTR::null(),
                value,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(buffer.as_mut_ptr().cast::<c_void>()),
                Some(&mut bytes),
            )
        };
        if code != ERROR_SUCCESS {
            return None;
        }
        let units = (bytes as usize / 2).min(MAX_VALUE_UNITS);
        let text = String::from_utf16_lossy(&buffer[..units]);
        let text = text.trim_end_matches('\0').trim().to_owned();
        (!text.is_empty()).then_some(text)
    })
    .flatten()
}

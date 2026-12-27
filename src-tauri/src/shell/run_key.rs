//! The per-user Run entry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) behind `AutostartEntry`.
//!
//! The registry is a port (`RunRegistry`) so the rules here (quoted path, what counts as "on", removal) are tested
//! with a fake. `WindowsRunRegistry` is the only part that touches the real registry. Never machine-wide (HKLM).

use std::path::{Path, PathBuf};

use super::autostart::AutostartEntry;

/// Subkey under HKCU.
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The Task Manager "Startup apps" switch lives here; its first byte is odd when the user turned the entry off.
pub const APPROVED_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

pub trait RunRegistry {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    /// Succeeds when the value does not exist.
    fn delete(&self, name: &str) -> Result<(), String>;
    /// True when the user switched the entry off in the Task Manager.
    fn is_switched_off(&self, name: &str) -> Result<bool, String>;
}

/// The value written to the Run key: the executable path in double quotes, so a path with spaces cannot be
/// split into a different program.
pub fn run_value(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

pub struct RunKeyEntry<R: RunRegistry> {
    registry: R,
    name: String,
    exe: PathBuf,
}

impl<R: RunRegistry> RunKeyEntry<R> {
    pub fn new(registry: R, name: &str, exe: PathBuf) -> Self {
        Self {
            registry,
            name: name.to_owned(),
            exe,
        }
    }
}

impl<R: RunRegistry> AutostartEntry for RunKeyEntry<R> {
    fn enable(&self) -> Result<(), String> {
        self.registry.set(&self.name, &run_value(&self.exe))
    }

    fn disable(&self) -> Result<(), String> {
        self.registry.delete(&self.name)
    }

    fn is_enabled(&self) -> Result<bool, String> {
        let Some(value) = self.registry.get(&self.name)? else {
            return Ok(false);
        };
        Ok(!value.is_empty() && !self.registry.is_switched_off(&self.name)?)
    }
}

#[cfg(windows)]
pub use real::WindowsRunRegistry;

#[cfg(windows)]
mod real {
    use super::{RunRegistry, APPROVED_SUBKEY};
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
        REG_SZ,
    };

    /// The real registry. `subkey` is `RUN_SUBKEY` in the app; the Windows test uses a throwaway name.
    pub struct WindowsRunRegistry {
        subkey: String,
    }

    impl WindowsRunRegistry {
        pub fn new(subkey: &str) -> Self {
            Self {
                subkey: subkey.to_owned(),
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        std::ffi::OsStr::new(text)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn check(code: WIN32_ERROR) -> Result<(), String> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("registry error {}", code.0))
        }
    }

    /// Opens a key, runs `body`, and always closes the key. `None` when the key does not exist (read mode).
    fn with_key<T>(
        subkey: &str,
        write: bool,
        body: impl FnOnce(HKEY) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let path = wide(subkey);
        let mut key = HKEY::default();
        // SAFETY: `path` is NUL terminated and outlives the call; `key` is a valid out pointer.
        let opened = unsafe {
            if write {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(path.as_ptr()),
                    None,
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE | KEY_READ,
                    None,
                    &mut key,
                    None,
                )
            } else {
                RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(path.as_ptr()),
                    None,
                    KEY_READ | KEY_SET_VALUE,
                    &mut key,
                )
            }
        };
        if opened == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(opened)?;
        let result = body(key);
        // SAFETY: `key` was opened above and is closed once.
        unsafe {
            let _ = RegCloseKey(key);
        }
        result.map(Some)
    }

    fn read_bytes(key: HKEY, name: &str) -> Result<Option<Vec<u8>>, String> {
        let name = wide(name);
        let mut size: u32 = 0;
        // SAFETY: a null data pointer asks only for the size.
        let probe = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                None,
                None,
                Some(&mut size),
            )
        };
        if probe == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(probe)?;
        let mut data = vec![0u8; size as usize];
        // SAFETY: `data` has `size` bytes.
        let read = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        check(read)?;
        data.truncate(size as usize);
        Ok(Some(data))
    }

    impl RunRegistry for WindowsRunRegistry {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            let found = with_key(&self.subkey, false, |key| read_bytes(key, name))?;
            let Some(Some(bytes)) = found else {
                return Ok(None);
            };
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|unit| *unit != 0)
                .collect();
            Ok(Some(String::from_utf16_lossy(&units)))
        }

        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            let name = wide(name);
            let data: Vec<u8> = wide(value)
                .iter()
                .flat_map(|unit| unit.to_le_bytes())
                .collect();
            with_key(&self.subkey, true, |key| {
                // SAFETY: `name` is NUL terminated; `data` holds a NUL terminated UTF-16 string.
                check(unsafe {
                    RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&data))
                })
            })?;
            Ok(())
        }

        fn delete(&self, name: &str) -> Result<(), String> {
            let name = wide(name);
            with_key(&self.subkey, false, |key| {
                // SAFETY: `name` is NUL terminated.
                let code = unsafe { RegDeleteValueW(key, PCWSTR(name.as_ptr())) };
                if code == ERROR_FILE_NOT_FOUND {
                    Ok(())
                } else {
                    check(code)
                }
            })?;
            Ok(())
        }

        fn is_switched_off(&self, name: &str) -> Result<bool, String> {
            if self.subkey != super::RUN_SUBKEY {
                return Ok(false);
            }
            let found = with_key(APPROVED_SUBKEY, false, |key| read_bytes(key, name))?;
            Ok(
                matches!(found, Some(Some(bytes)) if bytes.first().is_some_and(|first| first % 2 == 1)),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    #[derive(Default)]
    struct FakeRegistry {
        values: RefCell<HashMap<String, String>>,
        off: RefCell<bool>,
    }

    impl RunRegistry for &FakeRegistry {
        fn get(&self, name: &str) -> Result<Option<String>, String> {
            Ok(self.values.borrow().get(name).cloned())
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            self.values
                .borrow_mut()
                .insert(name.to_owned(), value.to_owned());
            Ok(())
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            self.values.borrow_mut().remove(name);
            Ok(())
        }
        fn is_switched_off(&self, _: &str) -> Result<bool, String> {
            Ok(*self.off.borrow())
        }
    }

    fn entry(registry: &FakeRegistry) -> RunKeyEntry<&FakeRegistry> {
        RunKeyEntry::new(
            registry,
            "Orbit OS",
            PathBuf::from(r"C:\Users\A B\AppData\Local\Orbit OS\orbit-os.exe"),
        )
    }

    #[test]
    fn enabling_writes_the_path_in_quotes() {
        let registry = FakeRegistry::default();
        entry(&registry).enable().unwrap();
        assert_eq!(
            registry.values.borrow().get("Orbit OS").map(String::as_str),
            Some(r#""C:\Users\A B\AppData\Local\Orbit OS\orbit-os.exe""#)
        );
        assert!(entry(&registry).is_enabled().unwrap());
    }

    #[test]
    fn disabling_removes_the_value_and_is_safe_to_repeat() {
        let registry = FakeRegistry::default();
        entry(&registry).enable().unwrap();
        entry(&registry).disable().unwrap();
        entry(&registry).disable().unwrap();
        assert!(!entry(&registry).is_enabled().unwrap());
        assert!(registry.values.borrow().is_empty());
    }

    #[test]
    fn an_entry_the_user_switched_off_in_the_task_manager_is_not_on() {
        let registry = FakeRegistry::default();
        entry(&registry).enable().unwrap();
        *registry.off.borrow_mut() = true;
        assert!(!entry(&registry).is_enabled().unwrap());
    }

    #[test]
    fn an_empty_value_is_not_on() {
        let registry = FakeRegistry::default();
        (&registry).set("Orbit OS", "").unwrap();
        assert!(!entry(&registry).is_enabled().unwrap());
    }

    /// Real registry, throwaway key that is removed again. Windows only.
    #[cfg(windows)]
    #[test]
    fn the_windows_registry_round_trips_under_a_throwaway_key() {
        use windows::core::PCWSTR;
        use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

        let subkey = format!(r"Software\OrbitOsTest\run-key-{}", std::process::id());
        let registry = WindowsRunRegistry::new(&subkey);
        let outcome = (|| -> Result<(), String> {
            assert_eq!(registry.get("probe")?, None);
            registry.set("probe", r#""C:\Program Files\x y\a.exe""#)?;
            assert_eq!(
                registry.get("probe")?.as_deref(),
                Some(r#""C:\Program Files\x y\a.exe""#)
            );
            registry.delete("probe")?;
            registry.delete("probe")?;
            assert_eq!(registry.get("probe")?, None);
            Ok(())
        })();
        let wide: Vec<u16> = r"Software\OrbitOsTest"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: `wide` is NUL terminated; the tree belongs to this test.
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
        }
        outcome.unwrap();
    }
}

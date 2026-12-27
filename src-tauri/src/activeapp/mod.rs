//! The opt-in "active app" shown in the island's collapsed pill (UI-3b, ADR-0035).
//!
//! The platform layer reports which process owns the foreground window. This module turns that into a short
//! display name and an icon key, and decides when the pill shows nothing: the setting is off, the foreground
//! window belongs to Orbit itself, or an app runs fullscreen.
//!
//! Privacy: the name comes from the executable file name only. Window titles are never read, so a document name
//! or a browser tab can not reach the pill, the event, or the log. Nothing here logs the name.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use specta::Type;

/// Longest name sent to the pill. The pill also clips with an ellipsis, so this only bounds the payload.
pub const MAX_NAME_CHARS: usize = 32;

/// Turns an executable path into an icon key.
pub type IconRegistrar = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// Reads the PNG of a registered icon key.
/// Forgets the icons kept for the pill.
pub type IconForgetter = Arc<dyn Fn() + Send + Sync>;

pub type IconReader = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

/// What the platform layer saw in the foreground.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForegroundApp {
    pub pid: u32,
    /// Full path of the executable. Only its file name is used for the display name.
    pub exe_path: String,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ActiveApp {
    pub name: String,
    /// Key for `icon_get`.
    pub icon_key: Option<String>,
}

/// "code.exe" becomes "Code", "my_tool.EXE" becomes "My tool". Names that already use capitals are kept.
pub fn display_name(exe_path: &str) -> Option<String> {
    // Paths come from Windows, so split on both separators whatever the host is.
    let file = exe_path
        .rsplit(['\\', '/'])
        .next()
        .filter(|name| !name.is_empty() && *name != "..")?
        .to_owned();
    let stem = if file.to_ascii_lowercase().ends_with(".exe") {
        &file[..file.len() - ".exe".len()]
    } else {
        file.as_str()
    };
    let spaced: String = stem
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .filter(|c| !c.is_control())
        .collect();
    let collapsed = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    let named = if collapsed.chars().any(|c| c.is_ascii_uppercase()) {
        collapsed
    } else {
        let mut chars = collapsed.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => collapsed,
        }
    };
    Some(truncate(&named))
}

fn truncate(text: &str) -> String {
    if text.chars().count() <= MAX_NAME_CHARS {
        return text.to_owned();
    }
    let kept: String = text.chars().take(MAX_NAME_CHARS - 1).collect();
    format!("{}…", kept.trim_end())
}

/// `None` means the pill shows no app.
pub fn derive(
    foreground: Option<&ForegroundApp>,
    own_pid: u32,
    register_icon: &dyn Fn(&str) -> String,
) -> Option<ActiveApp> {
    let app = foreground?;
    if app.pid == own_pid || app.pid == 0 || app.fullscreen {
        return None;
    }
    let name = display_name(&app.exe_path)?;
    Some(ActiveApp {
        name,
        icon_key: Some(register_icon(&app.exe_path)),
    })
}

/// Keeps the setting and the last value sent, so the island hears only about real changes.
pub struct ActiveAppService {
    enabled: AtomicBool,
    last: Mutex<Option<ActiveApp>>,
    register_icon: IconRegistrar,
    read_icon: IconReader,
    forget_icons: IconForgetter,
    own_pid: u32,
}

impl ActiveAppService {
    pub fn new(
        register_icon: IconRegistrar,
        read_icon: IconReader,
        forget_icons: IconForgetter,
        enabled: bool,
    ) -> Self {
        Self {
            enabled: AtomicBool::new(enabled),
            last: Mutex::new(None),
            register_icon,
            read_icon,
            forget_icons,
            own_pid: std::process::id(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    /// Returns true when the setting changed. Turning it off forgets the last app.
    pub fn set_enabled(&self, enabled: bool) -> bool {
        let was = self.enabled.swap(enabled, Ordering::AcqRel);
        if !enabled {
            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = None;
            (self.forget_icons)();
        }
        was != enabled
    }

    /// What the island should show now. Always `None` while the setting is off.
    pub fn current(&self) -> Option<ActiveApp> {
        if !self.is_enabled() {
            return None;
        }
        self.last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The icon of the app shown now, and of no other: the island can not use this to read arbitrary icons.
    pub fn icon(&self, key: &str) -> Option<Vec<u8>> {
        let shown = self.current()?;
        (shown.icon_key.as_deref() == Some(key)).then(|| (self.read_icon)(key))?
    }

    /// Feeds a fresh foreground reading. Returns `Some(value)` only when what the pill shows has changed.
    /// With the setting off it does nothing and returns `None`.
    pub fn update(&self, foreground: Option<&ForegroundApp>) -> Option<Option<ActiveApp>> {
        if !self.is_enabled() {
            return None;
        }
        let next = derive(foreground, self.own_pid, self.register_icon.as_ref());
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if *last == next {
            return None;
        }
        last.clone_from(&next);
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    fn app(pid: u32, path: &str, fullscreen: bool) -> ForegroundApp {
        ForegroundApp {
            pid,
            exe_path: path.to_owned(),
            fullscreen,
        }
    }

    fn key(_: &str) -> String {
        "key1".to_owned()
    }

    #[test]
    fn names_come_from_the_file_name_only() {
        assert_eq!(
            display_name(r"C:\Program Files\Microsoft VS Code\code.exe").as_deref(),
            Some("Code")
        );
        assert_eq!(
            display_name(r"C:\x\my_tool-v2.EXE").as_deref(),
            Some("My tool v2")
        );
        assert_eq!(
            display_name(r"C:\x\Spotify.exe").as_deref(),
            Some("Spotify")
        );
        assert_eq!(
            display_name(r"C:\x\WindowsTerminal.exe").as_deref(),
            Some("WindowsTerminal")
        );
    }

    #[test]
    fn a_path_without_a_file_name_gives_no_name() {
        assert_eq!(display_name(""), None);
        assert_eq!(display_name(r"C:\x\.exe"), None);
        assert_eq!(display_name(r"C:\x\ _ .exe"), None);
    }

    #[test]
    fn long_names_are_cut_with_an_ellipsis() {
        let long = format!(r"C:\x\{}.exe", "a".repeat(80));
        let name = display_name(&long).unwrap();
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
        assert!(name.ends_with('…'));
    }

    #[test]
    fn orbit_itself_and_fullscreen_apps_show_nothing() {
        assert_eq!(
            derive(Some(&app(10, r"C:\x\orbit.exe", false)), 10, &key),
            None
        );
        assert_eq!(
            derive(Some(&app(11, r"C:\x\game.exe", true)), 10, &key),
            None
        );
        assert_eq!(derive(Some(&app(0, r"C:\x\a.exe", false)), 10, &key), None);
        assert_eq!(derive(None, 10, &key), None);
    }

    #[test]
    fn a_normal_foreground_app_gets_a_name_and_an_icon_key() {
        let shown = derive(Some(&app(11, r"C:\x\notepad.exe", false)), 10, &key).unwrap();
        assert_eq!(shown.name, "Notepad");
        assert_eq!(shown.icon_key.as_deref(), Some("key1"));
    }

    #[test]
    fn the_payload_has_no_field_that_could_hold_a_title() {
        let json = serde_json::to_value(ActiveApp {
            name: "Notepad".into(),
            icon_key: None,
        })
        .unwrap();
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["iconKey", "name"]);
    }

    #[test]
    fn with_the_setting_off_no_icon_is_registered_and_nothing_is_stored() {
        let registered = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&registered);
        let svc = ActiveAppService::new(
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                "k".to_owned()
            }),
            Arc::new(|_| None),
            Arc::new(|| {}),
            false,
        );
        assert_eq!(svc.update(Some(&app(11, r"C:\x\notepad.exe", false))), None);
        assert_eq!(svc.current(), None);
        assert_eq!(registered.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn only_real_changes_are_reported_and_turning_off_clears() {
        let forgotten = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&forgotten);
        let svc = ActiveAppService::new(
            Arc::new(|_| "k".to_owned()),
            Arc::new(|_| Some(vec![1, 2])),
            Arc::new(move || {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
            true,
        );
        let first = app(u32::MAX - 1, r"C:\x\notepad.exe", false);
        assert_eq!(svc.update(Some(&first)).unwrap().unwrap().name, "Notepad");
        assert_eq!(svc.update(Some(&first)), None, "same app again is not news");
        assert_eq!(
            svc.update(Some(&app(u32::MAX - 2, r"C:\x\game.exe", true))),
            Some(None)
        );
        assert_eq!(svc.update(Some(&first)).unwrap().unwrap().name, "Notepad");
        assert_eq!(svc.icon("k"), Some(vec![1, 2]));
        assert_eq!(svc.icon("other"), None, "only the icon on show can be read");
        assert!(svc.set_enabled(false));
        assert_eq!(
            forgotten.load(Ordering::SeqCst),
            1,
            "icons are dropped when the pill is turned off"
        );
        assert_eq!(svc.current(), None);
        assert_eq!(svc.icon("k"), None);
        assert!(!svc.set_enabled(false), "no change, no news");
    }
}

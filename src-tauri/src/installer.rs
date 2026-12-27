//! What the installer leaves behind (M11, ADR-0033). The installer's finish page has one box, checked by
//! default since UI-8b (ADR-0039): "Start Orbit OS when I sign in". A silent install never shows it. When the owner ticks it, the
//! installer writes an empty marker file into the data folder and nothing else; the app turns the marker into
//! the `autostart` setting at its next start, so the setting stays the single source of truth and the Run
//! entry is only ever written by the app itself, in release builds.

use std::path::Path;

/// Written by `windows/hooks.nsh`.
pub const MARKER_FILE: &str = "installer-autostart";

/// Removes the marker and says whether it was there. A marker that cannot be removed counts as absent, so a
/// failed delete cannot turn autostart on at every start.
pub fn take_autostart_marker(data_dir: &Path) -> bool {
    let marker = data_dir.join(MARKER_FILE);
    marker.is_file() && std::fs::remove_file(marker).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_is_taken_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(MARKER_FILE), b"").unwrap();
        assert!(take_autostart_marker(dir.path()));
        assert!(!dir.path().join(MARKER_FILE).exists());
        assert!(!take_autostart_marker(dir.path()));
    }

    #[test]
    fn no_marker_means_no_autostart() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!take_autostart_marker(dir.path()));
        assert!(!take_autostart_marker(&dir.path().join("missing")));
    }

    #[test]
    fn a_folder_with_the_marker_name_is_not_a_marker() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(MARKER_FILE)).unwrap();
        assert!(!take_autostart_marker(dir.path()));
    }
}

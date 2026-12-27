//! Window-label guard: a second lock behind the capability files.
//!
//! `capabilities/*.json` already decide which window may call which command, and Tauri enforces
//! that for every call from a webview. This guard repeats the decision inside the command for the
//! ones with a real effect (writing settings, connecting or disconnecting Google, launching,
//! file pickers, the island's and the dock's own controls), so a capability file that is widened
//! by mistake does not silently hand those commands to another window.
//!
//! Commands that only read data both windows already show, or that only change view preferences
//! of the orbit, are left to the capability files on purpose (see ADR-0031).

use tauri::{Runtime, WebviewWindow};

use super::types::{IpcError, IpcErrorCode};

pub const MAIN: &str = "main";
pub const ISLAND: &str = "island";
pub const DOCK: &str = "dock";

/// True when `label` is one of `allowed`.
pub fn is_allowed(label: &str, allowed: &[&str]) -> bool {
    allowed.contains(&label)
}

/// Refuses the call unless it comes from one of the `allowed` windows.
pub fn require<R: Runtime>(caller: &WebviewWindow<R>, allowed: &[&str]) -> Result<(), IpcError> {
    if is_allowed(caller.label(), allowed) {
        return Ok(());
    }
    tracing::warn!("a command was refused: wrong window");
    Err(IpcErrorCode::PermissionDenied.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_labels_pass() {
        assert!(is_allowed("main", &[MAIN]));
        assert!(is_allowed("island", &[MAIN, ISLAND]));
        assert!(!is_allowed("dock", &[MAIN, ISLAND]));
        assert!(!is_allowed("", &[MAIN]));
        assert!(!is_allowed("Main", &[MAIN]));
        assert!(!is_allowed("main", &[]));
    }
}

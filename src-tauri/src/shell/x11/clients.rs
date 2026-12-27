//! The window list of the dock on X11 (M12a-2): `_NET_CLIENT_LIST` read-only, plus the two actions a click can
//! ask for, which go through the window manager (`_NET_ACTIVE_WINDOW`, `_NET_CLOSE_WINDOW`). Nothing is ever
//! killed. Titles and class names are returned to the caller and never logged.

use std::fs;
use std::path::PathBuf;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, Window,
};

use super::{with_session, Session};
use crate::shell::proc_stat;

/// More windows than this are not listed; a desktop with this many is not one a dock helps with.
const MAX_CLIENTS: usize = 128;
/// `_NET_ACTIVE_WINDOW` and `_NET_CLOSE_WINDOW` say who asks: 2 is a pager or a taskbar.
const SOURCE_PAGER: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientWindow {
    pub xid: u32,
    pub pid: u32,
    pub class: String,
    pub title: String,
    pub active: bool,
    pub minimized: bool,
}

/// What the server says a window id stands for right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub pid: u32,
    pub class: String,
}

/// The application windows of other programs, in the order the window manager keeps them.
pub fn clients() -> Vec<ClientWindow> {
    let own_pid = std::process::id();
    with_session(|s| {
        let list = s.cardinals(s.root, s.atoms._NET_CLIENT_LIST, AtomEnum::WINDOW)?;
        let active = s
            .cardinals(s.root, s.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW)?
            .first()
            .copied()
            .unwrap_or(0);
        Ok(list
            .into_iter()
            .take(MAX_CLIENTS)
            .filter_map(|xid| client_in(s, xid, active, own_pid))
            .collect())
    })
    .unwrap_or_default()
}

fn client_in(s: &Session, xid: Window, active: u32, own_pid: u32) -> Option<ClientWindow> {
    let a = &s.atoms;
    let pid = *s
        .cardinals(xid, a._NET_WM_PID, AtomEnum::CARDINAL)
        .ok()?
        .first()?;
    if pid == 0 || pid == own_pid {
        return None;
    }
    let types = s
        .cardinals(xid, a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM)
        .ok()?;
    let is_application = types.is_empty()
        || types.contains(&a._NET_WM_WINDOW_TYPE_NORMAL)
        || types.contains(&a._NET_WM_WINDOW_TYPE_DIALOG);
    let states = s.cardinals(xid, a._NET_WM_STATE, AtomEnum::ATOM).ok()?;
    if !is_application || states.contains(&a._NET_WM_STATE_SKIP_TASKBAR) {
        return None;
    }
    let title = window_title(s, xid)?;
    Some(ClientWindow {
        xid,
        pid,
        class: window_class(s, xid).unwrap_or_default(),
        title,
        active: xid == active,
        minimized: states.contains(&a._NET_WM_STATE_HIDDEN),
    })
}

fn window_title(s: &Session, xid: Window) -> Option<String> {
    let modern = s.bytes(xid, s.atoms._NET_WM_NAME).ok()?;
    let raw = if modern.is_empty() {
        s.bytes(xid, AtomEnum::WM_NAME.into()).ok()?
    } else {
        modern
    };
    let title = String::from_utf8_lossy(&raw).trim().to_owned();
    (!title.is_empty()).then_some(title)
}

/// The class part of `WM_CLASS` (`instance\0Class\0`), or the instance when there is no class.
fn window_class(s: &Session, xid: Window) -> Option<String> {
    let raw = s.bytes(xid, AtomEnum::WM_CLASS.into()).ok()?;
    class_from_wm_class(&raw)
}

fn class_from_wm_class(raw: &[u8]) -> Option<String> {
    let mut parts = raw.split(|byte| *byte == 0).filter(|part| !part.is_empty());
    let instance = parts.next()?;
    let class = parts.next().unwrap_or(instance);
    Some(String::from_utf8_lossy(class).into_owned())
}

/// The process and class behind a window id, or `None` when no such window exists any more.
pub fn identity(xid: u32) -> Option<Identity> {
    with_session(|s| Ok(identity_in(s, xid)))?
}

fn identity_in(s: &Session, xid: Window) -> Option<Identity> {
    let pid = *s
        .cardinals(xid, s.atoms._NET_WM_PID, AtomEnum::CARDINAL)
        .ok()?
        .first()?;
    Some(Identity {
        pid,
        class: window_class(s, xid).unwrap_or_default(),
    })
}

/// The program file behind a process. The caller hashes it and keeps only the hash.
pub fn image_path(pid: u32) -> Option<PathBuf> {
    fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// When the process started, in clock ticks since boot.
pub fn start_ticks(pid: u32) -> Option<u64> {
    proc_stat::start_time_ticks(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

fn ask_window_manager(xid: Window, message: Atom, data: [u32; 5]) -> bool {
    with_session(|s| {
        let event = ClientMessageEvent::new(32, xid, message, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        s.conn.send_event(false, s.root, mask, event)?.check()?;
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

/// Asks the window manager to raise the window and give it the focus, taking it out of the minimized
/// state when it is minimized.
pub fn activate(xid: u32) -> bool {
    let Some(message) = with_session(|s| Ok(s.atoms._NET_ACTIVE_WINDOW)) else {
        return false;
    };
    ask_window_manager(xid, message, [SOURCE_PAGER, 0, 0, 0, 0])
}

/// Asks the window to close, as its close button would; the program may ask to save first.
pub fn close(xid: u32) -> bool {
    let Some(message) = with_session(|s| Ok(s.atoms._NET_CLOSE_WINDOW)) else {
        return false;
    };
    ask_window_manager(xid, message, [0, SOURCE_PAGER, 0, 0, 0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_class_is_the_second_part_of_wm_class() {
        assert_eq!(
            class_from_wm_class(b"xterm\0XTerm\0").as_deref(),
            Some("XTerm")
        );
    }

    #[test]
    fn a_wm_class_with_one_part_gives_that_part() {
        assert_eq!(class_from_wm_class(b"solo\0").as_deref(), Some("solo"));
        assert_eq!(class_from_wm_class(b""), None);
    }

    #[test]
    fn the_start_time_of_this_process_can_be_read() {
        assert!(start_ticks(std::process::id()).is_some_and(|ticks| ticks > 0));
        assert!(image_path(std::process::id()).is_some());
    }

    #[test]
    fn a_pid_that_does_not_exist_has_no_facts() {
        assert_eq!(start_ticks(u32::MAX), None);
        assert_eq!(image_path(u32::MAX), None);
    }
}

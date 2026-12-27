//! Reads a window back from the X server so the headless tests (Xvfb with a real window manager) can assert what
//! the island and the dock look like to a window manager: type, state, input hint, input shape, strut and place.
//! Used by `examples/x11_probe.rs` and `tests/x11_wm.rs`; the app itself never calls it.

use x11rb::properties::WmHints;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, Window};

use super::{input_shape, with_session, InputShape, Session, XResult};
use crate::shell::monitors::Area;

/// Everything a test wants to know about one window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub xid: u32,
    pub window_type: Vec<String>,
    pub state: Vec<String>,
    /// `WM_HINTS` input: `Some(false)` means the window manager must not give it the focus on its own.
    pub accepts_focus: Option<bool>,
    pub input_shape: Option<InputShape>,
    /// Place on the screen, frame excluded.
    pub area: Area,
    pub strut: Option<[u32; 12]>,
    pub mapped: bool,
}

fn atom_name(s: &Session, atom: Atom) -> XResult<String> {
    let reply = s.conn.get_atom_name(atom)?.reply()?;
    Ok(String::from_utf8_lossy(&reply.name).into_owned())
}

fn atom_names(s: &Session, window: Window, property: Atom) -> XResult<Vec<String>> {
    s.cardinals(window, property, AtomEnum::ATOM)?
        .into_iter()
        .map(|atom| atom_name(s, atom))
        .collect()
}

/// Windows with this exact title, searched in the tree below the root (a window manager's frames hold them).
pub fn find_by_title(title: &str) -> Vec<u32> {
    with_session(|s| {
        let mut found = Vec::new();
        let mut queue = vec![(s.root, 0u8)];
        while let Some((window, depth)) = queue.pop() {
            let named = [s.atoms._NET_WM_NAME, AtomEnum::WM_NAME.into()]
                .into_iter()
                .any(|property| {
                    s.bytes(window, property)
                        .is_ok_and(|bytes| bytes == title.as_bytes())
                });
            if named {
                found.push(window);
            }
            if depth < 3 {
                if let Ok(tree) = s.conn.query_tree(window)?.reply() {
                    queue.extend(tree.children.into_iter().map(|child| (child, depth + 1)));
                }
            }
        }
        Ok(found)
    })
    .unwrap_or_default()
}

pub fn describe(window: u32) -> Option<Report> {
    let shape = input_shape(window);
    with_session(|s| {
        let geometry = s.conn.get_geometry(window)?.reply()?;
        let origin = s
            .conn
            .translate_coordinates(window, s.root, 0, 0)?
            .reply()?;
        let attributes = s.conn.get_window_attributes(window)?.reply()?;
        let hints = WmHints::get(&s.conn, window)?.reply()?;
        let strut = s.cardinals(window, s.atoms._NET_WM_STRUT_PARTIAL, AtomEnum::CARDINAL)?;
        Ok(Report {
            xid: window,
            window_type: atom_names(s, window, s.atoms._NET_WM_WINDOW_TYPE)?,
            state: atom_names(s, window, s.atoms._NET_WM_STATE)?,
            accepts_focus: hints.and_then(|h| h.input),
            input_shape: shape,
            area: Area {
                x: i32::from(origin.dst_x),
                y: i32::from(origin.dst_y),
                width: i32::from(geometry.width),
                height: i32::from(geometry.height),
            },
            strut: <[u32; 12]>::try_from(strut).ok(),
            mapped: attributes.map_state == x11rb::protocol::xproto::MapState::VIEWABLE,
        })
    })
}

/// The work area the window manager reports for the first desktop, as the dock sees it.
pub fn work_area() -> Option<Area> {
    with_session(|s| {
        let values = s.cardinals(s.root, s.atoms._NET_WORKAREA, AtomEnum::CARDINAL)?;
        Ok(values.get(0..4).map(|v| Area {
            x: v[0] as i32,
            y: v[1] as i32,
            width: v[2] as i32,
            height: v[3] as i32,
        }))
    })
    .flatten()
}

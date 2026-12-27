//! Talks to the X server for the island and the dock (M12a-2, ADR-0034). One shared connection answers the
//! short questions the observer threads ask every few milliseconds (pointer, monitors, front window); a
//! failed call drops the connection so the next call connects again. Nothing here logs window titles, class
//! names or process names, and window ids never leave the Rust side except as opaque snapshot ids.
//!
//! Only safe code: `x11rb` speaks the protocol itself, without Xlib.

mod clients;
pub mod probe;
mod watch;
#[cfg(test)]
mod wm_tests;

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, PoisonError};

use x11rb::connection::Connection;
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::properties::WmHints;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, PropMode, Window,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::shell::island::MonitorRect;
use crate::shell::monitors::Area;

pub use clients::{
    activate, clients, close, identity, image_path, start_ticks, ClientWindow, Identity,
};
pub use watch::{RootEvent, RootWatcher};

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        UTF8_STRING,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_CLOSE_WINDOW,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_STATE,
        _NET_WM_STATE_ABOVE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_MAXIMIZED_HORZ,
        _NET_WM_STATE_MAXIMIZED_VERT,
        _NET_WM_STATE_SKIP_PAGER,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_STICKY,
        _NET_WM_STRUT,
        _NET_WM_STRUT_PARTIAL,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_WINDOW_TYPE_UTILITY,
        _NET_WORKAREA,
        RESOURCE_MANAGER,
    }
}

#[derive(Debug, thiserror::Error)]
pub enum X11Error {
    #[error("the X server could not be reached")]
    Connection(#[from] ConnectionError),
    #[error("the X server refused a request")]
    Reply(#[from] ReplyError),
}

pub type XResult<T> = Result<T, X11Error>;

pub struct Session {
    pub conn: RustConnection,
    pub root: Window,
    pub atoms: Atoms,
    pub screen_num: usize,
}

impl Session {
    pub fn connect() -> Option<Self> {
        let (conn, screen_num) = RustConnection::connect(None).ok()?;
        let screen = conn.setup().roots.get(screen_num)?;
        let root = screen.root;
        let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
        Some(Self {
            conn,
            root,
            atoms,
            screen_num,
        })
    }

    /// The size of the screen now; a RandR change makes it differ from the size at connect time.
    pub fn screen_size(&self) -> XResult<(i32, i32)> {
        let geometry = self.conn.get_geometry(self.root)?.reply()?;
        Ok((i32::from(geometry.width), i32::from(geometry.height)))
    }

    /// The values of a 32-bit property, empty when the window does not have it.
    pub fn cardinals(&self, window: Window, property: Atom, kind: AtomEnum) -> XResult<Vec<u32>> {
        let reply = self
            .conn
            .get_property(false, window, property, kind, 0, 1024)?
            .reply()?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// The bytes of an 8-bit property of any type.
    pub fn bytes(&self, window: Window, property: Atom) -> XResult<Vec<u8>> {
        let reply = self
            .conn
            .get_property(false, window, property, AtomEnum::ANY, 0, 1024)?
            .reply()?;
        Ok(reply.value)
    }
}

static SHARED: Mutex<Option<Session>> = Mutex::new(None);

/// Runs `job` on the shared connection. A failure drops the connection, so a restarted X server is picked up.
pub fn with_session<R>(job: impl FnOnce(&Session) -> XResult<R>) -> Option<R> {
    let mut guard = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.is_none() {
        *guard = Session::connect();
    }
    let outcome = job(guard.as_ref()?);
    match outcome {
        Ok(value) => Some(value),
        Err(_) => {
            *guard = None;
            None
        }
    }
}

/// The space the dock has reserved at the bottom, in pixels. The work area the server reports leaves it out,
/// so it is added back; otherwise the dock would move up by its own strut again and again.
static OWN_BOTTOM_STRUT: AtomicI32 = AtomicI32::new(0);

pub fn cursor_pos() -> Option<(i32, i32)> {
    with_session(|s| {
        let pointer = s.conn.query_pointer(s.root)?.reply()?;
        Ok((i32::from(pointer.root_x), i32::from(pointer.root_y)))
    })
}

/// The monitors the server reports, each with the work area that other panels leave and a scale from `Xft.dpi`.
pub fn monitors() -> Vec<MonitorRect> {
    with_session(|s| {
        let scale = xft_scale(s)?;
        let work = work_area(s)?;
        let reply = s.conn.randr_get_monitors(s.root, true)?.reply();
        let mut rects: Vec<(Area, bool)> = match reply {
            Ok(list) => list
                .monitors
                .iter()
                .map(|m| {
                    (
                        Area {
                            x: i32::from(m.x),
                            y: i32::from(m.y),
                            width: i32::from(m.width),
                            height: i32::from(m.height),
                        },
                        m.primary,
                    )
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        if rects.is_empty() {
            let (width, height) = s.screen_size()?;
            rects.push((
                Area {
                    x: 0,
                    y: 0,
                    width,
                    height,
                },
                true,
            ));
        }
        Ok(rects
            .into_iter()
            .map(|(monitor, is_primary)| MonitorRect {
                monitor,
                work_area: intersect(monitor, work).unwrap_or(monitor),
                scale,
                is_primary,
            })
            .collect())
    })
    .unwrap_or_default()
}

fn intersect(a: Area, b: Area) -> Option<Area> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then_some(Area {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// `_NET_WORKAREA` of the first desktop, with the dock's own strut given back.
fn work_area(s: &Session) -> XResult<Area> {
    let (width, height) = s.screen_size()?;
    let screen = Area {
        x: 0,
        y: 0,
        width,
        height,
    };
    let values = s.cardinals(s.root, s.atoms._NET_WORKAREA, AtomEnum::CARDINAL)?;
    let Some(first) = values.get(0..4) else {
        return Ok(screen);
    };
    let area = Area {
        x: first[0] as i32,
        y: first[1] as i32,
        width: first[2] as i32,
        height: first[3] as i32 + OWN_BOTTOM_STRUT.load(Ordering::Relaxed),
    };
    Ok(intersect(screen, area).unwrap_or(screen))
}

/// `Xft.dpi` over 96, never below 1, as on Windows.
fn xft_scale(s: &Session) -> XResult<f64> {
    let text = s.bytes(s.root, s.atoms.RESOURCE_MANAGER)?;
    Ok(scale_from_resources(&String::from_utf8_lossy(&text)))
}

fn scale_from_resources(resources: &str) -> f64 {
    resources
        .lines()
        .find_map(|line| line.strip_prefix("Xft.dpi:"))
        .and_then(|value| value.trim().parse::<f64>().ok())
        .map_or(1.0, |dpi| (dpi / 96.0).max(1.0))
}

/// The front window, as far as the island and the dock need to know it.
#[derive(Debug, Default, Clone, Copy)]
pub struct FrontFacts {
    pub rect: Option<Area>,
    pub is_maximized: bool,
    pub is_desktop: bool,
    pub is_fullscreen: bool,
    pub is_own: bool,
}

pub fn front_window() -> Option<u32> {
    with_session(|s| {
        let list = s.cardinals(s.root, s.atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW)?;
        Ok(list.first().copied().filter(|id| *id != 0))
    })
    .flatten()
}

pub fn front_facts() -> FrontFacts {
    let Some(window) = front_window() else {
        return FrontFacts::default();
    };
    with_session(|s| {
        let geometry = s.conn.get_geometry(window)?.reply()?;
        let origin = s
            .conn
            .translate_coordinates(window, s.root, 0, 0)?
            .reply()?;
        let states = s.cardinals(window, s.atoms._NET_WM_STATE, AtomEnum::ATOM)?;
        let types = s.cardinals(window, s.atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM)?;
        let pid = s.cardinals(window, s.atoms._NET_WM_PID, AtomEnum::CARDINAL)?;
        let is_own = pid.first() == Some(&std::process::id());
        let has = |list: &[u32], atom: Atom| list.contains(&atom);
        Ok(FrontFacts {
            rect: Some(Area {
                x: i32::from(origin.dst_x),
                y: i32::from(origin.dst_y),
                width: i32::from(geometry.width),
                height: i32::from(geometry.height),
            }),
            is_maximized: !is_own
                && has(&states, s.atoms._NET_WM_STATE_MAXIMIZED_HORZ)
                && has(&states, s.atoms._NET_WM_STATE_MAXIMIZED_VERT),
            is_desktop: is_own || has(&types, s.atoms._NET_WM_WINDOW_TYPE_DESKTOP),
            is_fullscreen: has(&states, s.atoms._NET_WM_STATE_FULLSCREEN),
            is_own,
        })
    })
    .unwrap_or_default()
}

/// Hints a window manager reads when it maps the window, so they are set while the window is still hidden:
/// a utility window (no taskbar entry, no decoration, on top), above, off the taskbar and the pager, on every
/// desktop, and one that does not take the keyboard focus until the user clicks into a text field.
pub fn prepare_overlay(window: Window) -> bool {
    with_session(|s| {
        let a = &s.atoms;
        wait_until_exists(s, window)?;
        s.conn
            .change_property32(
                PropMode::REPLACE,
                window,
                a._NET_WM_WINDOW_TYPE,
                AtomEnum::ATOM,
                &[a._NET_WM_WINDOW_TYPE_UTILITY],
            )?
            .check()?;
        s.conn
            .change_property32(
                PropMode::REPLACE,
                window,
                a._NET_WM_STATE,
                AtomEnum::ATOM,
                &[
                    a._NET_WM_STATE_ABOVE,
                    a._NET_WM_STATE_SKIP_TASKBAR,
                    a._NET_WM_STATE_SKIP_PAGER,
                    a._NET_WM_STATE_STICKY,
                ],
            )?
            .check()?;
        set_accepts_focus_on(s, window, false)?;
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

/// Another connection (the toolkit's) made the window, and its request may still be on its way to the server.
/// Waits briefly until the server knows the window, so the hints are not lost to an error nobody reads.
fn wait_until_exists(s: &Session, window: Window) -> XResult<()> {
    let mut last = None;
    for _ in 0..20 {
        match s.conn.get_window_attributes(window)?.reply() {
            Ok(_) => return Ok(()),
            Err(error) => last = Some(error),
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err(last.map_or(
        X11Error::Connection(ConnectionError::UnknownError),
        X11Error::Reply,
    ))
}

pub fn set_accepts_focus(window: Window, accepts: bool) -> bool {
    with_session(|s| {
        set_accepts_focus_on(s, window, accepts)?;
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

fn set_accepts_focus_on(s: &Session, window: Window, accepts: bool) -> XResult<()> {
    let mut hints = WmHints::get(&s.conn, window)?.reply()?.unwrap_or_default();
    hints.input = Some(accepts);
    hints.set(&s.conn, window)?;
    Ok(())
}

/// Puts a window at a place and size through the server. The toolkit does not resize a window that is not
/// resizable, and the overlay windows are exactly that.
pub fn move_resize(window: Window, area: Area) -> bool {
    with_session(|s| {
        s.conn.configure_window(
            window,
            &ConfigureWindowAux::new()
                .x(area.x)
                .y(area.y)
                .width(u32::try_from(area.width.max(1)).unwrap_or(1))
                .height(u32::try_from(area.height.max(1)).unwrap_or(1)),
        )?;
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

/// What the input shape of a window currently is, for tests and the probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputShape {
    /// Not set: the whole window takes input.
    Whole,
    /// Set to nothing: every click goes through.
    Empty,
    /// Set to this many rectangles.
    Rectangles(usize),
}

pub fn input_shape(window: Window) -> Option<InputShape> {
    with_session(|s| {
        let reply = s.conn.shape_get_rectangles(window, SK::INPUT)?.reply()?;
        Ok(match reply.rectangles.len() {
            0 => InputShape::Empty,
            1 => InputShape::Whole,
            count => InputShape::Rectangles(count),
        })
    })
}

/// Lets every click through (an empty input shape), or takes the whole window as input again.
pub fn set_input_passthrough(window: Window, passthrough: bool) -> bool {
    with_session(|s| {
        if passthrough {
            s.conn.shape_rectangles(
                SO::SET,
                SK::INPUT,
                ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &[],
            )?;
        } else {
            s.conn
                .shape_mask(SO::SET, SK::INPUT, window, 0, 0, x11rb::NONE)?;
        }
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

/// Reserves the bottom strip (`Some`) so maximized windows stop above it, or gives the space back (`None`).
pub fn set_bottom_strut(window: Window, strut: Option<[u32; 12]>) -> bool {
    with_session(|s| {
        let a = &s.atoms;
        match strut {
            Some(values) => {
                s.conn.change_property32(
                    PropMode::REPLACE,
                    window,
                    a._NET_WM_STRUT_PARTIAL,
                    AtomEnum::CARDINAL,
                    &values,
                )?;
                s.conn.change_property32(
                    PropMode::REPLACE,
                    window,
                    a._NET_WM_STRUT,
                    AtomEnum::CARDINAL,
                    &values[0..4],
                )?;
                OWN_BOTTOM_STRUT.store(values[3] as i32, Ordering::Relaxed);
            }
            None => {
                s.conn.delete_property(window, a._NET_WM_STRUT_PARTIAL)?;
                s.conn.delete_property(window, a._NET_WM_STRUT)?;
                OWN_BOTTOM_STRUT.store(0, Ordering::Relaxed);
            }
        }
        s.conn.flush()?;
        Ok(())
    })
    .is_some()
}

pub fn screen_height() -> Option<i32> {
    with_session(|s| Ok(s.screen_size()?.1))
}

/// True when a compositing manager owns the screen, which is what lets a transparent window show through.
pub fn has_compositor() -> bool {
    with_session(|s| {
        let name = format!("_NET_WM_CM_S{}", s.screen_num);
        let atom = s.conn.intern_atom(false, name.as_bytes())?.reply()?.atom;
        Ok(s.conn.get_selection_owner(atom)?.reply()?.owner != x11rb::NONE)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_comes_from_xft_dpi_and_is_never_below_one() {
        assert!((scale_from_resources("Xft.dpi:\t144\nXft.hinting: 1") - 1.5).abs() < 1e-9);
        assert!((scale_from_resources("Xft.dpi: 72") - 1.0).abs() < 1e-9);
        assert!((scale_from_resources("nothing here") - 1.0).abs() < 1e-9);
        assert!((scale_from_resources("Xft.dpi: not-a-number") - 1.0).abs() < 1e-9);
    }

    #[test]
    fn two_areas_that_do_not_touch_have_no_intersection() {
        let a = Area {
            x: 0,
            y: 0,
            width: 100,
            height: 100,
        };
        let b = Area {
            x: 100,
            y: 0,
            width: 50,
            height: 50,
        };
        assert_eq!(intersect(a, b), None);
        let c = Area {
            x: 50,
            y: 50,
            width: 100,
            height: 100,
        };
        assert_eq!(
            intersect(a, c),
            Some(Area {
                x: 50,
                y: 50,
                width: 50,
                height: 50
            })
        );
    }
}

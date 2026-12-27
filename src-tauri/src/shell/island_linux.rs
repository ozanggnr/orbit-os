//! The island and the dock windows on X11 (M12a-2, ADR-0034). Both are small utility windows that stay above the
//! others, stay off the taskbar and the pager, take no focus until the user clicks into a text field, and let
//! clicks through while the pointer is away. The hints that a window manager reads at map time come from
//! `x11`; everything else goes through Tauri's window API. Under XWayland the same code runs; a native
//! Wayland session is not supported for these windows (docs/LINUX.md).

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tauri::{PhysicalPosition, PhysicalSize, WebviewWindow};

use super::MonitorRect;
use crate::shell::monitors::Area;
use crate::shell::x11;

#[derive(Debug, Default, Clone, Copy)]
pub struct ForegroundFacts {
    pub rect: Option<Area>,
    pub is_maximized: bool,
    pub is_desktop: bool,
    pub is_fullscreen_state: bool,
}

/// The X window id of a Tauri window, `None` under Wayland or before the window exists on the server.
pub fn xid_of(window: &WebviewWindow) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok().filter(|id| *id != 0),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

/// Creates the X window of a hidden Tauri window without mapping it. Before this the window has no X id, the
/// window manager hints cannot be set, and tao panics on a request to ignore the cursor.
fn realize(window: &WebviewWindow) {
    if xid_of(window).is_some() {
        return;
    }
    match window.gtk_window() {
        Ok(gtk_window) => {
            use gtk::prelude::WidgetExt as _;
            gtk_window.realize();
        }
        Err(error) => tracing::warn!(%error, "overlay window is not a toolkit window"),
    }
}

/// Sets the hints while the window is still unmapped, sizes and places it, then maps it, as the Windows
/// version does with its show-window flag. The window manager reads the hints at map time.
pub fn configure_overlay(window: &WebviewWindow, rect: Area) {
    // A window that is not resizable gets minimum and maximum size hints at its creation size, and the window
    // manager then refuses every other size. These windows are sized by the shell, never by the user.
    let _ = window.set_resizable(true);
    realize(window);
    toolkit_accepts_focus(window, false);
    match xid_of(window) {
        Some(xid) => {
            if !x11::prepare_overlay(xid) {
                tracing::warn!("overlay hints could not be set");
            }
        }
        None => tracing::warn!("overlay window has no X window id"),
    }
    position_topmost(window, rect);
    apply_when_mapped(window, rect);
    let _ = window.show();
}

/// Tells the toolkit itself whether the window takes the focus. It writes the input hint of the window, and it
/// does so again whenever it feels like it, so a hint set behind its back does not last.
fn toolkit_accepts_focus(window: &WebviewWindow, accepts: bool) {
    use gtk::prelude::GtkWindowExt as _;
    let _ = window.set_focusable(accepts);
    if let Ok(gtk_window) = window.gtk_window() {
        gtk_window.set_accept_focus(accepts);
    }
}

/// tao undoes two things once the window is on screen: its first configure event makes the window not
/// resizable at the creation size (so the window manager refuses any other size), and its first draw gives the
/// window the focus hint back. Both run before the handlers added here, so these set the window up again,
/// once, after them.
fn apply_when_mapped(window: &WebviewWindow, rect: Area) {
    use gtk::prelude::{GtkWindowExt as _, WidgetExt as _};
    use std::{cell::Cell, rc::Rc};
    let Some(xid) = xid_of(window) else { return };
    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    let sized = Rc::new(Cell::new(false));
    gtk_window.connect_configure_event(move |toolkit_window, _| {
        if !sized.replace(true) {
            toolkit_window.set_resizable(true);
            x11::move_resize(xid, rect);
        }
        false
    });
    let focus_set = Rc::new(Cell::new(false));
    gtk_window.connect_draw(move |toolkit_window, _| {
        if !focus_set.replace(true) {
            toolkit_window.set_accept_focus(false);
        }
        gtk::glib::Propagation::Proceed
    });
}

pub fn position_topmost(window: &WebviewWindow, rect: Area) {
    let _ = window.set_size(PhysicalSize::new(
        rect.width.max(1) as u32,
        rect.height.max(1) as u32,
    ));
    let _ = window.set_position(PhysicalPosition::new(rect.x, rect.y));
    if let Some(xid) = xid_of(window) {
        x11::move_resize(xid, rect);
    }
}

pub fn show_no_activate(window: &WebviewWindow) {
    let _ = window.show();
}

pub fn hide_window(window: &WebviewWindow) {
    let _ = window.hide();
}

pub fn set_click_through(window: &WebviewWindow, ignore: bool) {
    // Straight to the server: tao's call panics on a window that was never realized, and it sets a one-pixel
    // shape where an empty one is meant.
    if let Some(xid) = xid_of(window) {
        x11::set_input_passthrough(xid, ignore);
    }
}

/// The window that has the focus now, if it is not one of ours, so it can get the focus back.
pub fn capture_external_foreground() -> Option<isize> {
    let facts = x11::front_facts();
    if facts.is_own {
        return None;
    }
    x11::front_window().map(|id| id as isize)
}

pub fn activate_for_input(window: &WebviewWindow) {
    toolkit_accepts_focus(window, true);
    if let Some(xid) = xid_of(window) {
        x11::set_accepts_focus(xid, true);
    }
    let _ = window.set_focus();
}

pub fn restore_non_activating(window: &WebviewWindow, previous: Option<isize>) {
    toolkit_accepts_focus(window, false);
    if let Some(xid) = xid_of(window) {
        x11::set_accepts_focus(xid, false);
    }
    if let Some(id) = previous.and_then(|raw| u32::try_from(raw).ok()) {
        x11::activate(id);
    }
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    x11::cursor_pos()
}

pub fn all_monitors() -> Vec<MonitorRect> {
    x11::monitors()
}

pub fn foreground_facts(_monitor: Area) -> ForegroundFacts {
    let facts = x11::front_facts();
    ForegroundFacts {
        rect: facts.rect,
        is_maximized: facts.is_maximized,
        is_desktop: facts.is_desktop,
        is_fullscreen_state: facts.is_fullscreen,
    }
}

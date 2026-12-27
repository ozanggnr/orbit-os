//! Listens on the root window for the two things the shell reacts to (M12a-2): the window list or the front
//! window changed (the dock refreshes its list) and the screen changed (RandR resize, a monitor plugged in, or
//! another panel moved the work area). It has its own connection and its own thread, and stops when dropped.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _, EventMask};
use x11rb::protocol::Event;

use super::Session;

/// How often the thread looks for new events. A blocking wait could not be stopped from outside.
const LOOK_EVERY: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootEvent {
    /// A window opened, closed, or took the focus.
    Windows,
    /// The screen size, the monitors or the work area changed.
    Display,
}

pub struct RootWatcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl RootWatcher {
    /// `None` when there is no X server to listen to.
    pub fn start(on_event: impl Fn(RootEvent) + Send + 'static) -> Option<Self> {
        let session = Session::connect()?;
        session
            .conn
            .change_window_attributes(
                session.root,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .ok()?;
        // RandR is optional: without it only the work area tells of a display change.
        let _ = session
            .conn
            .randr_select_input(session.root, NotifyMask::SCREEN_CHANGE);
        session.conn.flush().ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("x11-root-watch".to_owned())
            .spawn(move || run(&session, &flag, &on_event))
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for RootWatcher {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(session: &Session, stop: &AtomicBool, on_event: &impl Fn(RootEvent)) {
    let a = &session.atoms;
    while !stop.load(Ordering::Acquire) {
        let (mut windows, mut display) = (false, false);
        loop {
            match session.conn.poll_for_event() {
                Ok(Some(Event::PropertyNotify(change))) => {
                    windows |=
                        change.atom == a._NET_CLIENT_LIST || change.atom == a._NET_ACTIVE_WINDOW;
                    display |= change.atom == a._NET_WORKAREA;
                }
                Ok(Some(Event::RandrScreenChangeNotify(_))) => display = true,
                Ok(Some(_)) => {}
                Ok(None) => break,
                // The server went away; the shared connection will notice on its next call.
                Err(_) => return,
            }
        }
        if windows {
            on_event(RootEvent::Windows);
        }
        if display {
            on_event(RootEvent::Display);
        }
        thread::sleep(LOOK_EVERY);
    }
}

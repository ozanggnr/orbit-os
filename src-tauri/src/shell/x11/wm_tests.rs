//! Tests against a real X server with a real window manager (M12a-2). They are `#[ignore]`d, because they need a
//! display with openbox on it; `scripts/linux-x11-suite.sh` starts Xvfb and openbox, then runs
//! `cargo test --lib -- --ignored x11::wm_tests --test-threads=1`. Every window here is a throwaway one that
//! the test creates itself, and every process it starts is stopped again.

use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::COPY_DEPTH_FROM_PARENT;

use super::probe::{describe, work_area};
use super::{
    cursor_pos, front_window, has_compositor, input_shape, monitors, prepare_overlay,
    set_bottom_strut, set_input_passthrough, with_session, Atoms, InputShape, RootEvent,
    RootWatcher,
};
use crate::shell::dock::bottom_strut;
use crate::shell::monitors::Area;

struct Server {
    conn: RustConnection,
    root: u32,
    atoms: Atoms,
}

fn server() -> Server {
    let (conn, screen) = RustConnection::connect(None).expect("a display with openbox on it");
    let root = conn.setup().roots[screen].root;
    let atoms = Atoms::new(&conn).unwrap().reply().unwrap();
    Server { conn, root, atoms }
}

fn wait_for<T>(seconds: u64, mut probe: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < deadline {
        if let Some(found) = probe() {
            return Some(found);
        }
        sleep(Duration::from_millis(100));
    }
    None
}

fn create(s: &Server, title: &str, area: Area) -> u32 {
    let id = s.conn.generate_id().unwrap();
    s.conn
        .create_window(
            COPY_DEPTH_FROM_PARENT,
            id,
            s.root,
            area.x as i16,
            area.y as i16,
            area.width as u16,
            area.height as u16,
            0,
            WindowClass::INPUT_OUTPUT,
            0,
            &CreateWindowAux::new().background_pixel(0x00ff_ffff),
        )
        .unwrap();
    for name in [s.atoms._NET_WM_NAME, AtomEnum::WM_NAME.into()] {
        s.conn
            .change_property8(
                PropMode::REPLACE,
                id,
                name,
                s.atoms.UTF8_STRING,
                title.as_bytes(),
            )
            .unwrap();
    }
    s.conn
        .change_property32(
            PropMode::REPLACE,
            id,
            s.atoms._NET_WM_PID,
            AtomEnum::CARDINAL,
            &[std::process::id()],
        )
        .unwrap();
    s.conn.sync().unwrap();
    id
}

fn map(s: &Server, window: u32) {
    s.conn.map_window(window).unwrap();
    s.conn.flush().unwrap();
    assert!(
        wait_for(5, || describe(window).filter(|r| r.mapped)).is_some(),
        "the window manager mapped the window"
    );
}

fn destroy(s: &Server, window: u32) {
    s.conn.destroy_window(window).unwrap();
    s.conn.flush().unwrap();
}

fn set_maximized(s: &Server, window: u32, on: bool) {
    let a = &s.atoms;
    let data = [
        u32::from(on),
        a._NET_WM_STATE_MAXIMIZED_HORZ,
        a._NET_WM_STATE_MAXIMIZED_VERT,
        1,
        0,
    ];
    let event = ClientMessageEvent::new(32, window, a._NET_WM_STATE, data);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    s.conn.send_event(false, s.root, mask, event).unwrap();
    s.conn.flush().unwrap();
}

fn screen() -> (i32, i32) {
    with_session(|s| s.screen_size()).expect("screen size")
}

const OVERLAY_AREA: Area = Area {
    x: 480,
    y: 20,
    width: 480,
    height: 120,
};

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn an_overlay_window_looks_like_a_utility_window_that_stays_above_and_off_the_taskbar() {
    let s = server();
    let window = create(&s, "wm-test-overlay", OVERLAY_AREA);
    assert!(prepare_overlay(window));
    map(&s, window);

    let report = describe(window).expect("report");
    assert_eq!(
        report.window_type,
        ["_NET_WM_WINDOW_TYPE_UTILITY"],
        "{report:?}"
    );
    for state in [
        "_NET_WM_STATE_ABOVE",
        "_NET_WM_STATE_SKIP_TASKBAR",
        "_NET_WM_STATE_SKIP_PAGER",
    ] {
        assert!(report.state.iter().any(|s| s == state), "{state} is set");
    }
    assert_eq!(report.accepts_focus, Some(false));
    destroy(&s, window);
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn an_overlay_window_does_not_take_the_focus_when_it_opens() {
    let s = server();
    let victim = create(
        &s,
        "wm-test-victim",
        Area {
            x: 100,
            y: 300,
            width: 400,
            height: 300,
        },
    );
    map(&s, victim);
    assert!(
        wait_for(5, || (front_window() == Some(victim)).then_some(())).is_some(),
        "a normal window gets the focus when it opens"
    );
    let overlay = create(&s, "wm-test-overlay-2", OVERLAY_AREA);
    assert!(prepare_overlay(overlay));
    map(&s, overlay);
    sleep(Duration::from_millis(600));
    assert_eq!(
        front_window(),
        Some(victim),
        "the overlay did not take the focus"
    );
    destroy(&s, overlay);
    destroy(&s, victim);
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn the_input_shape_is_empty_while_clicks_go_through_and_whole_otherwise() {
    let s = server();
    let window = create(&s, "wm-test-shape", OVERLAY_AREA);
    assert!(prepare_overlay(window));
    map(&s, window);
    assert_eq!(input_shape(window), Some(InputShape::Whole));
    assert!(set_input_passthrough(window, true));
    assert_eq!(input_shape(window), Some(InputShape::Empty));
    assert!(set_input_passthrough(window, false));
    assert_eq!(input_shape(window), Some(InputShape::Whole));
    destroy(&s, window);
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn a_maximized_window_stays_above_the_strip_while_the_strut_is_set_and_fills_the_screen_after() {
    let s = server();
    let (width, height) = screen();
    let strip = Area {
        x: 0,
        y: height - 68,
        width,
        height: 68,
    };
    let host = create(
        &s,
        "wm-test-dock",
        Area {
            x: 0,
            y: strip.y,
            width: width.min(960),
            height: 68,
        },
    );
    assert!(prepare_overlay(host));
    map(&s, host);
    let victim = create(
        &s,
        "wm-test-maximize",
        Area {
            x: 100,
            y: 100,
            width: 400,
            height: 300,
        },
    );
    map(&s, victim);

    assert!(set_bottom_strut(host, Some(bottom_strut(height, strip))));
    let reduced = wait_for(5, || work_area().filter(|a| a.y + a.height <= strip.y));
    assert!(
        reduced.is_some(),
        "the work area leaves the strip out: {:?}",
        work_area()
    );
    set_maximized(&s, victim, true);
    let above = wait_for(5, || {
        describe(victim).filter(|r| r.area.height > 400 && r.area.y + r.area.height <= strip.y)
    });
    assert!(
        above.is_some(),
        "the maximized window ends above the strip: {:?}",
        describe(victim)
    );

    assert!(set_bottom_strut(host, None));
    assert!(wait_for(5, || work_area().filter(|a| a.y + a.height >= height)).is_some());
    set_maximized(&s, victim, false);
    sleep(Duration::from_millis(300));
    set_maximized(&s, victim, true);
    let full = wait_for(5, || {
        describe(victim).filter(|r| r.area.y + r.area.height > strip.y + 20)
    });
    assert!(
        full.is_some(),
        "without the strut the window uses the whole screen"
    );
    destroy(&s, victim);
    destroy(&s, host);
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn the_pointer_is_read_from_the_server() {
    let moved = Command::new("xdotool")
        .args(["mousemove", "321", "123"])
        .status()
        .is_ok_and(|status| status.success());
    assert!(moved, "xdotool moves the pointer");
    assert_eq!(
        wait_for(3, || cursor_pos().filter(|p| *p == (321, 123))),
        Some((321, 123))
    );
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn a_screen_size_change_is_reported_and_the_monitors_follow() {
    let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&events);
    let _watcher =
        RootWatcher::start(move |event| sink.lock().unwrap().push(event)).expect("watcher");
    let before = monitors();
    let first = before.first().expect("a monitor").monitor;

    // Xvfb offers one mode only, so a second one is defined and attached to the output first.
    let listing = Command::new("xrandr").output().expect("xrandr").stdout;
    let listing = String::from_utf8_lossy(&listing).into_owned();
    let output = listing
        .lines()
        .find(|line| line.contains(" connected"))
        .and_then(|line| line.split_whitespace().next())
        .expect("a connected output")
        .to_owned();
    let current = format!("{}x{}", first.width, first.height);
    let other = "1280x720_test";
    let run = |args: &[&str]| {
        Command::new("xrandr")
            .args(args)
            .status()
            .unwrap()
            .success()
    };
    assert!(run(&[
        "--newmode",
        other,
        "74.25",
        "1280",
        "1390",
        "1430",
        "1650",
        "720",
        "725",
        "730",
        "750",
        "+hsync",
        "+vsync"
    ]));
    assert!(run(&["--addmode", &output, other]));
    assert!(run(&["--output", &output, "--mode", other]));

    let seen = wait_for(5, || {
        events
            .lock()
            .unwrap()
            .contains(&RootEvent::Display)
            .then_some(())
    });
    let after = wait_for(5, || {
        monitors()
            .first()
            .map(|m| m.monitor)
            .filter(|m| *m != first)
    });
    let _ = Command::new("xrandr")
        .args(["--output", &output, "--mode", &current])
        .status();
    assert!(seen.is_some(), "the watcher reported a display change");
    assert!(after.is_some(), "the monitor list follows the new size");
}

#[test]
#[ignore = "needs Xvfb and openbox: scripts/linux-x11-suite.sh"]
fn a_server_without_a_compositor_is_recognised() {
    // The suite starts openbox without a compositor on purpose, so transparent windows are not composited.
    assert!(!has_compositor());
}

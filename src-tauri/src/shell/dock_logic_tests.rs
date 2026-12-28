use super::*;

/// A complete fingerprint that differs per `tag`.
fn fp(tag: &str) -> WindowFingerprint {
    WindowFingerprint {
        start_time: 133_000_000_000_000_000 + tag.len() as u64,
        image_hash: stable_hash(&format!("c:\\apps\\{tag}.exe")),
        class_hash: stable_hash(&format!("class-{tag}")),
    }
}

const MON_1080: MonitorRect = MonitorRect {
    monitor: Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    },
    work_area: Area {
        x: 0,
        y: 0,
        width: 1920,
        height: 1032,
    },
    scale: 1.0,
    is_primary: true,
};

#[test]
fn visibility_smart_always_autohide_and_jitter() {
    let bar = dock_bar_rect(MON_1080, TaskbarFacts::default(), 400.0);
    let base = DockPresenceInput {
        enabled: true,
        safe_mode: false,
        mode: DockVisibility::Smart,
        is_fullscreen: false,
        is_foreground_maximized: false,
        is_foreground_desktop: false,
        foreground_rect: Some(Area {
            x: 100,
            y: 100,
            width: 800,
            height: 600,
        }),
        dock_bar_rect: bar,
    };
    let mut m = DockMachine::default();
    assert_eq!(m.tick(&base, false, false, 0), DockVisualState::Visible);

    // Maximized covering dock -> Thin in Smart mode.
    let max_in = DockPresenceInput {
        is_foreground_maximized: true,
        foreground_rect: Some(MON_1080.work_area),
        ..base
    };
    assert_eq!(m.tick(&max_in, false, false, 100), DockVisualState::Thin);

    // Bottom edge hover reveals at 120ms, ignores brief jitter < 120ms.
    assert_eq!(m.tick(&max_in, true, false, 200), DockVisualState::Thin);
    assert_eq!(m.tick(&max_in, false, false, 280), DockVisualState::Thin);
    assert_eq!(m.tick(&max_in, true, false, 300), DockVisualState::Thin);
    assert_eq!(m.tick(&max_in, true, false, 420), DockVisualState::Visible);

    // Card open holds dock visible even if pointer temporarily leaves.
    m.set_interaction(true, false);
    assert_eq!(
        m.tick(&max_in, false, false, 2000),
        DockVisualState::Visible
    );
    m.set_interaction(false, false);
    assert_eq!(
        m.tick(&max_in, false, false, 2100),
        DockVisualState::Visible
    );
    assert_eq!(
        m.tick(&max_in, false, false, 2100 + DOCK_AWAY_HIDE_MS),
        DockVisualState::Thin
    );

    // Always stays visible over maximized, but still hides in fullscreen or safe mode.
    let always = DockPresenceInput {
        mode: DockVisibility::Always,
        ..max_in
    };
    assert_eq!(
        m.tick(&always, false, false, 3000),
        DockVisualState::Visible
    );
    assert_eq!(
        m.tick(
            &DockPresenceInput {
                is_fullscreen: true,
                ..always
            },
            false,
            false,
            3100
        ),
        DockVisualState::Hidden
    );
    assert_eq!(
        m.tick(
            &DockPresenceInput {
                safe_mode: true,
                ..always
            },
            false,
            false,
            3200
        ),
        DockVisualState::Hidden
    );

    // Autohide tucks even when no window is maximized.
    let auto = DockPresenceInput {
        mode: DockVisibility::Autohide,
        ..base
    };
    assert_eq!(m.tick(&auto, false, false, 4000), DockVisualState::Thin);
}

#[test]
fn dock_lifts_above_autohide_bottom_taskbar_and_respects_side_taskbars() {
    let full_work = MonitorRect {
        work_area: MON_1080.monitor,
        ..MON_1080
    };
    let auto_bottom = TaskbarFacts {
        is_hidden: false,
        auto_hide: true,
        edge: TaskbarEdge::Bottom,
        rect: Area {
            x: 0,
            y: 1032,
            width: 1920,
            height: 48,
        },
    };
    let rect = dock_window_rect(full_work, auto_bottom);
    assert_eq!(rect.y + rect.height, 1080 - 48);

    // Docked left taskbar: work_area starts at x=64, no bottom lift.
    let left_work = MonitorRect {
        work_area: Area {
            x: 64,
            y: 0,
            width: 1856,
            height: 1080,
        },
        ..MON_1080
    };
    let left_bar = TaskbarFacts {
        is_hidden: false,
        auto_hide: false,
        edge: TaskbarEdge::Left,
        rect: Area {
            x: 0,
            y: 0,
            width: 64,
            height: 1080,
        },
    };
    let rect_left = dock_window_rect(left_work, left_bar);
    assert!(rect_left.x >= 64);
    assert_eq!(rect_left.y + rect_left.height, 1080);
}

/// UI-9a: with the taskbar window hidden nothing reveals at the bottom edge, so the dock sits flush at the bottom
/// of the work area, at every scale. The gap to the screen edge is only the small bottom margin of the bar.
#[test]
fn a_hidden_taskbar_leaves_no_lift_and_the_dock_sits_flush_at_every_scale() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let monitor = Area {
            x: 0,
            y: 0,
            width: (1920.0 * scale) as i32,
            height: (1080.0 * scale) as i32,
        };
        let mon = MonitorRect {
            monitor,
            work_area: monitor,
            scale,
            is_primary: true,
        };
        let hidden = TaskbarFacts {
            is_hidden: true,
            auto_hide: true,
            edge: TaskbarEdge::Bottom,
            rect: Area {
                x: 0,
                y: monitor.height - 48,
                width: monitor.width,
                height: 48,
            },
        };
        assert_eq!(taskbar_autohide_lift_px(mon, hidden), 0, "scale {scale}");
        let window = dock_window_rect(mon, hidden);
        assert_eq!(window.y + window.height, monitor.height, "scale {scale}");
        // The bar area (its 8 DIP margin included) ends on the screen edge.
        let bar = dock_bar_rect(mon, hidden, 400.0);
        assert_eq!(bar.y + bar.height, monitor.height, "scale {scale}");
    }
}

/// When the owner turns the taskbar toggle off, the real taskbar is back and takes its own space: the work area
/// ends above it, and the dock sits on that edge without any lift or hard-coded thickness.
#[test]
fn a_visible_taskbar_reserves_its_real_thickness_through_the_work_area() {
    for (scale, thickness) in [(1.0, 48), (1.25, 60), (1.5, 72)] {
        let monitor = Area {
            x: 0,
            y: 0,
            width: (1920.0 * scale) as i32,
            height: (1080.0 * scale) as i32,
        };
        let mon = MonitorRect {
            monitor,
            work_area: Area {
                height: monitor.height - thickness,
                ..monitor
            },
            scale,
            is_primary: true,
        };
        let visible = TaskbarFacts {
            is_hidden: false,
            auto_hide: false,
            edge: TaskbarEdge::Bottom,
            rect: Area {
                x: 0,
                y: monitor.height - thickness,
                width: monitor.width,
                height: thickness,
            },
        };
        assert_eq!(taskbar_autohide_lift_px(mon, visible), 0);
        let window = dock_window_rect(mon, visible);
        assert_eq!(
            window.y + window.height,
            monitor.height - thickness,
            "scale {scale}"
        );
    }
}

/// A taskbar that is still on auto-hide but not hidden (the owner turned Orbit's hiding off) keeps the lift,
/// measured from the real taskbar rect.
#[test]
fn an_auto_hide_taskbar_that_is_not_hidden_keeps_its_measured_lift() {
    let mon = MonitorRect {
        work_area: MON_1080.monitor,
        scale: 1.25,
        ..MON_1080
    };
    let facts = TaskbarFacts {
        is_hidden: false,
        auto_hide: true,
        edge: TaskbarEdge::Bottom,
        rect: Area {
            x: 0,
            y: 1020,
            width: 1920,
            height: 60,
        },
    };
    assert_eq!(taskbar_autohide_lift_px(mon, facts), 60);
}

#[test]
fn groups_windows_by_exe_orders_pins_first_and_revalidates_opaque_ids() {
    let apps = vec![KnownApp {
        planet_id: "apps:code".to_owned(),
        title: "VS Code".to_owned(),
        icon_key: Some("1111111111111111".to_owned()),
        match_tokens: vec!["code".to_owned()],
    }];
    let windows = vec![
        RawWindowInfo {
            hwnd: 101,
            pid: 42,
            exe_name: "Code.exe".to_owned(),
            exe_hash: stable_hash("code.exe"),
            fingerprint: fp("code"),
            title: "orbit-os - VS Code".to_owned(),
            active: true,
            minimized: false,
            icon_key: None,
        },
        RawWindowInfo {
            hwnd: 102,
            pid: 42,
            exe_name: "Code.exe".to_owned(),
            exe_hash: stable_hash("code.exe"),
            fingerprint: fp("code"),
            title: "notes - VS Code".to_owned(),
            active: false,
            minimized: true,
            icon_key: None,
        },
        RawWindowInfo {
            hwnd: 205,
            pid: 99,
            exe_name: "notepad.exe".to_owned(),
            exe_hash: stable_hash("notepad.exe"),
            fingerprint: fp("notepad"),
            title: "Untitled - Notepad".to_owned(),
            active: false,
            minimized: false,
            icon_key: Some("2222222222222222".to_owned()),
        },
    ];
    let mut reg = SnapshotRegistry::default();
    let snap = build_dock_snapshot(
        &["apps:code".to_owned()],
        &apps,
        &windows,
        true,
        Some(DockBatteryInfo {
            percent: 82,
            charging: true,
        }),
        &mut reg,
    );
    assert_eq!(snap.items.len(), 2);
    assert_eq!(snap.separator_index, Some(1));
    assert!(snap.items[0].pinned && snap.items[0].running && snap.items[0].active);
    assert_eq!(snap.items[0].windows.len(), 2);
    assert!(!snap.items[1].pinned && snap.items[1].running);
    assert!(snap.items[1].key.starts_with("exe:"));
    assert!(!snap.items[1].key.contains("notepad"));

    let win_id = &snap.items[0].windows[0].id;
    assert!(win_id.starts_with("win:"));

    // Valid live check passes.
    assert!(reg
        .resolve_and_validate(win_id, |_| Some(LiveWindowCheck {
            exists: true,
            pid: 42,
            exe_hash: stable_hash("code.exe"),
            fingerprint: fp("code"),
        }))
        .is_some());

    // Spoofed ID rejected.
    assert!(reg
        .resolve_and_validate("win:999-0", |_| Some(LiveWindowCheck {
            exists: true,
            pid: 42,
            exe_hash: stable_hash("code.exe"),
            fingerprint: fp("code"),
        }))
        .is_none());

    // Closed window rejected.
    assert!(reg
        .resolve_and_validate(win_id, |_| Some(LiveWindowCheck {
            exists: false,
            pid: 42,
            exe_hash: stable_hash("code.exe"),
            fingerprint: fp("code"),
        }))
        .is_none());

    // Recycled HWND with different PID or exe rejected.
    assert!(reg
        .resolve_and_validate(win_id, |_| Some(LiveWindowCheck {
            exists: true,
            pid: 777,
            exe_hash: stable_hash("other.exe"),
            fingerprint: fp("other"),
        }))
        .is_none());
}

#[test]
fn a_reused_handle_or_pid_fails_revalidation_on_any_single_fingerprint_part() {
    let apps: Vec<KnownApp> = Vec::new();
    let windows = vec![RawWindowInfo {
        hwnd: 101,
        pid: 42,
        exe_name: "Code.exe".to_owned(),
        exe_hash: stable_hash("code.exe"),
        fingerprint: fp("code"),
        title: "t".to_owned(),
        active: false,
        minimized: false,
        icon_key: None,
    }];
    let mut reg = SnapshotRegistry::default();
    let snap = build_dock_snapshot(&[], &apps, &windows, true, None, &mut reg);
    let id = snap.items[0].windows[0].id.clone();
    let live = |fingerprint: WindowFingerprint| {
        move |_: isize| {
            Some(LiveWindowCheck {
                exists: true,
                pid: 42,
                exe_hash: stable_hash("code.exe"),
                fingerprint,
            })
        }
    };
    assert!(reg.resolve_and_validate(&id, live(fp("code"))).is_some());

    // Same pid and exe name, but the process started later (pid reuse).
    let mut later = fp("code");
    later.start_time += 1;
    assert!(reg.resolve_and_validate(&id, live(later)).is_none());
    // Same exe name from another folder (a copy of the program).
    let mut copy = fp("code");
    copy.image_hash = stable_hash("c:\\temp\\code.exe");
    assert!(reg.resolve_and_validate(&id, live(copy)).is_none());
    // The handle now belongs to a window of another class in the same process.
    let mut other_class = fp("code");
    other_class.class_hash = stable_hash("class-other");
    assert!(reg.resolve_and_validate(&id, live(other_class)).is_none());
    // A probe that could not read the facts proves nothing.
    assert!(reg
        .resolve_and_validate(&id, live(WindowFingerprint::default()))
        .is_none());
}

#[test]
fn a_window_recorded_without_a_complete_fingerprint_is_never_actionable() {
    let windows = vec![RawWindowInfo {
        hwnd: 7,
        pid: 8,
        exe_name: "a.exe".to_owned(),
        exe_hash: stable_hash("a.exe"),
        fingerprint: WindowFingerprint::default(),
        title: "t".to_owned(),
        active: false,
        minimized: false,
        icon_key: None,
    }];
    let mut reg = SnapshotRegistry::default();
    let snap = build_dock_snapshot(&[], &[], &windows, true, None, &mut reg);
    let id = snap.items[0].windows[0].id.clone();
    assert!(reg
        .resolve_and_validate(&id, |_| Some(LiveWindowCheck {
            exists: true,
            pid: 8,
            exe_hash: stable_hash("a.exe"),
            fingerprint: WindowFingerprint::default(),
        }))
        .is_none());
}

#[test]
fn dock_poll_is_fast_only_near_the_bar_or_strip() {
    let taskbar = TaskbarFacts::default();
    let content = 480.0;
    for (state, near, far) in [
        (DockVisualState::Visible, (960, 1030), (60, 1075)),
        (DockVisualState::Thin, (960, 1070), (1700, 1075)),
    ] {
        let zone = dock_approach_zone(MON_1080, taskbar, state, false, content);
        let poll = |c: (i32, i32)| dock_next_poll_ms(Some(c), zone, state, false);
        assert_eq!(poll(near), DOCK_POLL_ACTIVE_MS, "{state:?} near");
        assert_eq!(poll(far), DOCK_POLL_IDLE_MS, "{state:?} far");
        assert!(zone.width < 1920 / 2, "zone is {} px wide", zone.width);
        // Sweeping the whole bottom edge only speeds up inside the zone.
        let fast: Vec<i32> = (0..1920)
            .step_by(8)
            .filter(|x| poll((*x, 1078)) == DOCK_POLL_ACTIVE_MS)
            .collect();
        assert!(fast
            .iter()
            .all(|x| *x >= zone.x && *x < zone.x + zone.width));
    }
    // An open card or a hidden dock decide on their own.
    let zone = Area::default();
    assert_eq!(
        dock_next_poll_ms(None, zone, DockVisualState::Visible, true),
        DOCK_POLL_ACTIVE_MS
    );
    assert_eq!(
        dock_next_poll_ms(Some((960, 1000)), zone, DockVisualState::Hidden, false),
        DOCK_POLL_IDLE_MS
    );
}

#[test]
fn a_bottom_strut_reserves_the_strip_across_its_own_width() {
    let strip = Area {
        x: 480,
        y: 1000,
        width: 960,
        height: 80,
    };
    let strut = bottom_strut(1080, strip);
    assert_eq!(strut[3], 80, "bottom side reserves the strip height");
    assert_eq!((strut[10], strut[11]), (480, 1439));
    assert_eq!(strut[0..3], [0, 0, 0], "no other side is reserved");
    assert_eq!(strut[4..10], [0; 6]);
}

#[test]
fn a_strip_off_the_screen_reserves_nothing_negative() {
    let strip = Area {
        x: -50,
        y: 2000,
        width: 100,
        height: 10,
    };
    let strut = bottom_strut(1080, strip);
    assert_eq!(strut[3], 0);
    assert_eq!(strut[10], 0);
}

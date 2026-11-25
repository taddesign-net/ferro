use super::step::{self, At, Button, Check, Step};
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};

#[test]
fn parses_every_step_kind() {
    let text = r#"{"steps": [
        {"do": "wait_frames", "n": 3},
        {"do": "wait_idle"},
        {"do": "move", "at": [10, 20]},
        {"do": "click", "at": [1, 2], "button": "right", "mods": ["shift"]},
        {"do": "double_click", "at": {"viewport": [0.5, 0.5]}},
        {"do": "drag", "from": [0, 0], "to": [100, 50], "button": "middle"},
        {"do": "scroll", "dy": -120, "at": {"viewport": [0.5, 0.5]}},
        {"do": "key", "name": "z", "mods": ["cmd", "shift"]},
        {"do": "text", "text": "5000\n"},
        {"do": "click_registry", "id": "wall"},
        {"do": "click_label", "label": "Structure"},
        {"do": "run_command", "command": {"command": "create_level", "name": "L1", "elevation": 0}},
        {"do": "open", "path": "fixtures/house.fro"},
        {"do": "screenshot", "name": "start"},
        {"do": "assert", "selection_count": 1, "undo_label": "move_elements", "no_panic": true},
        {"do": "quit"}
    ]}"#;
    let steps = step::parse(text).unwrap();
    assert_eq!(steps.len(), 16);
    assert_eq!(
        steps[3],
        Step::Click {
            at: At::Window([1.0, 2.0]),
            button: Button::Right,
            mods: vec!["shift".into()],
        }
    );
    assert_eq!(
        steps[4],
        Step::DoubleClick {
            at: At::Viewport {
                viewport: [0.5, 0.5]
            },
            mods: vec![],
        }
    );
    let Step::Assert(c) = &steps[14] else {
        panic!("not an assert: {:?}", steps[14]);
    };
    assert_eq!(
        c.list(),
        vec![
            Check::SelectionCount(1),
            Check::UndoLabel("move_elements".into()),
            Check::NoPanic
        ]
    );
    let kinds: Vec<&str> = steps.iter().map(Step::kind).collect();
    assert_eq!(kinds[0], "wait_frames");
    assert_eq!(kinds[15], "quit");
}

#[test]
fn a_bare_array_is_a_script_too() {
    let steps = step::parse(r#"[{"do": "quit"}]"#).unwrap();
    assert_eq!(steps, vec![Step::Quit]);
}

#[test]
fn bad_scripts_name_the_step() {
    let e = step::parse(r#"[{"do": "quit"}, {"do": "fly"}]"#).unwrap_err();
    assert!(e.starts_with("step 1:"), "{e}");
    let e = step::parse(r#"[{"do": "click", "at": [1, 2], "buton": "left"}]"#).unwrap_err();
    assert!(e.starts_with("step 0:"), "{e}");
    let e = step::parse(r#"[{"do": "assert"}]"#).unwrap_err();
    assert!(e.contains("checks nothing"), "{e}");
    let e = step::parse(r#"[{"do": "assert", "selection_cout": 1}]"#).unwrap_err();
    assert!(e.starts_with("step 0:"), "{e}");
    assert!(step::parse(r#"{"no_steps": []}"#).is_err());
    assert!(step::parse("not json").is_err());
    assert!(step::parse("").is_err());
}

#[test]
fn positions_resolve_in_window_or_viewport() {
    let vp = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(400.0, 200.0));
    assert_eq!(
        At::Window([3.0, 4.0]).resolve(None).unwrap(),
        Pos2::new(3.0, 4.0)
    );
    let mid = At::Viewport {
        viewport: [0.5, 0.25],
    };
    assert_eq!(mid.resolve(Some(vp)).unwrap(), Pos2::new(300.0, 100.0));
    let corner = At::Viewport {
        viewport: [1.0, 1.0],
    };
    assert_eq!(corner.resolve(Some(vp)).unwrap(), vp.max);
    assert!(mid.resolve(None).is_err());
}

#[test]
fn cmd_is_command_on_mac_and_ctrl_elsewhere() {
    let cmd = vec!["cmd".to_string()];
    let m = step::modifiers(&cmd, true).unwrap();
    assert!(m.mac_cmd && m.command && !m.ctrl);
    let m = step::modifiers(&cmd, false).unwrap();
    assert!(m.ctrl && m.command && !m.mac_cmd);
    let ctrl = vec!["Ctrl".to_string()];
    let m = step::modifiers(&ctrl, true).unwrap();
    assert!(m.ctrl && !m.command);
    let m = step::modifiers(&["shift".into(), "option".into()], true).unwrap();
    assert!(m.shift && m.alt && !m.command);
    assert_eq!(step::modifiers(&[], true).unwrap(), Modifiers::NONE);
    assert!(step::modifiers(&["hyper".into()], true).is_err());
}

#[test]
fn key_names_ignore_case() {
    assert_eq!(step::key("z").unwrap(), Key::Z);
    assert_eq!(step::key("Z").unwrap(), Key::Z);
    assert_eq!(step::key("Enter").unwrap(), Key::Enter);
    assert_eq!(step::key("enter").unwrap(), Key::Enter);
    assert_eq!(step::key("escape").unwrap(), Key::Escape);
    assert_eq!(step::key("5").unwrap(), Key::Num5);
    assert!(step::key("").is_err());
    assert!(step::key("NoSuchKey").is_err());
}

#[test]
fn a_click_moves_presses_and_releases_in_separate_frames() {
    let p = Pos2::new(5.0, 6.0);
    let f = step::click(p, PointerButton::Primary, Modifiers::NONE);
    assert_eq!(f.len(), 3);
    assert_eq!(f[0], vec![Event::PointerMoved(p)]);
    assert!(matches!(
        f[1][0],
        Event::PointerButton { pressed: true, pos, .. } if pos == p
    ));
    assert!(matches!(
        f[2][0],
        Event::PointerButton { pressed: false, .. }
    ));
}

#[test]
fn modifiers_wrap_the_action() {
    let m = step::modifiers(&["cmd".into(), "shift".into()], true).unwrap();
    let f = step::key_press(Key::Z, m);
    assert_eq!(f.len(), 4);
    assert_eq!(f[0], vec![Event::ModifiersChanged(m)]);
    assert!(matches!(
        f[1][0],
        Event::Key { key: Key::Z, pressed: true, modifiers, .. } if modifiers == m
    ));
    assert!(matches!(f[2][0], Event::Key { pressed: false, .. }));
    assert_eq!(f[3], vec![Event::ModifiersChanged(Modifiers::NONE)]);
}

#[test]
fn a_double_click_is_two_presses() {
    let f = step::double_click(Pos2::ZERO, Modifiers::NONE);
    let presses = f
        .iter()
        .flatten()
        .filter(|e| matches!(e, Event::PointerButton { pressed: true, .. }))
        .count();
    assert_eq!(presses, 2);
}

#[test]
fn a_drag_ends_exactly_on_its_target() {
    let a = Pos2::new(0.0, 0.0);
    let z = Pos2::new(120.0, -60.0);
    let f = step::drag(a, z, PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(f.len(), step::DRAG_STEPS + 3);
    let moves: Vec<Pos2> = f
        .iter()
        .flatten()
        .filter_map(|e| match e {
            Event::PointerMoved(p) => Some(*p),
            _ => None,
        })
        .collect();
    assert_eq!(moves.first(), Some(&a));
    assert_eq!(moves.last(), Some(&z));
    assert!(matches!(
        f.last().unwrap()[0],
        Event::PointerButton { pressed: false, button: PointerButton::Secondary, pos, .. } if pos == z
    ));
}

#[test]
fn a_zero_length_drag_still_presses_and_releases() {
    let p = Pos2::new(7.0, 7.0);
    let f = step::drag(p, p, PointerButton::Primary, Modifiers::NONE);
    let flat: Vec<&Event> = f.iter().flatten().collect();
    assert!(flat
        .iter()
        .any(|e| matches!(e, Event::PointerButton { pressed: true, .. })));
    assert!(flat
        .iter()
        .any(|e| matches!(e, Event::PointerButton { pressed: false, .. })));
}

#[test]
fn scroll_moves_then_wheels_in_points() {
    let f = step::scroll(Pos2::new(1.0, 1.0), Vec2::new(0.0, -120.0), Modifiers::NONE);
    assert_eq!(f.len(), 2);
    assert!(matches!(
        f[1][0],
        Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } if delta == Vec2::new(0.0, -120.0)
    ));
}

#[test]
fn text_sends_keys_text_and_enter() {
    let f = step::text("5A\n");
    let texts: String = f
        .iter()
        .flatten()
        .filter_map(|e| match e {
            Event::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, "5A");
    assert!(f.iter().flatten().any(|e| matches!(
        e,
        Event::Key { key: Key::A, pressed: true, modifiers, .. } if modifiers.shift
    )));
    assert!(f.iter().flatten().any(|e| matches!(
        e,
        Event::Key {
            key: Key::Enter,
            pressed: true,
            ..
        }
    )));
    assert!(step::text("").is_empty());
    let odd = step::text("é");
    assert_eq!(odd, vec![vec![Event::Text("é".into())]]);
}

#[test]
fn os_input_is_dropped() {
    assert!(step::is_user_input(&Event::PointerMoved(Pos2::ZERO)));
    assert!(step::is_user_input(&Event::Text("a".into())));
    assert!(step::is_user_input(&Event::WindowFocused(false)));
    assert!(step::is_user_input(&Event::ModifiersChanged(
        Modifiers::SHIFT
    )));
}

#[test]
fn png_round_trips_size() {
    let dir = std::env::temp_dir().join(format!("ferro-ui-png-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let img = egui::ColorImage::new([4, 3], vec![egui::Color32::RED; 12]);
    let p = dir.join("x.png");
    super::save_png(&img, &p).unwrap();
    let back = image::open(&p).unwrap();
    assert_eq!((back.width(), back.height()), (4, 3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parses_perf_and_pinch_steps() {
    let steps = step::parse(
        r#"[{"do": "perf_start"},
            {"do": "pinch", "factor": 1.1, "at": [5, 5]},
            {"do": "perf_report", "label": "orbit", "max_ms": 16}]"#,
    )
    .unwrap();
    assert_eq!(steps[0], Step::PerfStart);
    assert_eq!(
        steps[1],
        Step::Pinch {
            factor: 1.1,
            at: At::Window([5.0, 5.0]),
            frames: 1
        }
    );
    assert_eq!(
        steps[2],
        Step::PerfReport {
            label: "orbit".into(),
            max_ms: Some(16.0)
        }
    );
}

#[test]
fn pinch_moves_then_zooms_once_per_frame() {
    let f = step::pinch(Pos2::new(3.0, 4.0), 1.5, 3);
    assert_eq!(f.len(), 4);
    assert_eq!(f[0], vec![Event::PointerMoved(Pos2::new(3.0, 4.0))]);
    assert!(f[1..].iter().all(|b| *b == vec![Event::Zoom(1.5)]));
    // At least one zoom event, even for 0 frames.
    assert_eq!(step::pinch(Pos2::ZERO, 2.0, 0).len(), 2);
}

#[test]
fn frame_stats_are_mean_p95_and_max() {
    assert_eq!(super::stats(&[]), (0.0, 0.0, 0.0));
    assert_eq!(super::stats(&[4.0]), (4.0, 4.0, 4.0));
    let v: Vec<f64> = (1..=100).map(f64::from).collect();
    let (mean, p95, max) = super::stats(&v);
    assert!((mean - 50.5).abs() < 1e-9);
    assert!((p95 - 95.0).abs() < 1e-9);
    assert!((max - 100.0).abs() < 1e-9);
}

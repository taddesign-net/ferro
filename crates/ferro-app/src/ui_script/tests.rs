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
        {"do": "assert", "selection_count": 1, "undo_label": "Move", "no_panic": true},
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
            Check::UndoLabel("Move".into()),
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
        At::Window([3.0, 4.0]).resolve(None, &none).unwrap(),
        Pos2::new(3.0, 4.0)
    );
    let mid = At::Viewport {
        viewport: [0.5, 0.25],
    };
    assert_eq!(
        mid.resolve(Some(vp), &none).unwrap(),
        Pos2::new(300.0, 100.0)
    );
    let corner = At::Viewport {
        viewport: [1.0, 1.0],
    };
    assert_eq!(corner.resolve(Some(vp), &none).unwrap(), vp.max);
    assert!(mid.resolve(None, &none).is_err());
    // A drawn widget's centre plus the offset; an error when not drawn.
    let grip = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(4.0, 4.0));
    let drawn = |id: &str| (id == "section:plane_grip").then_some(grip);
    let at: At =
        serde_json::from_str(r#"{"drawn": "section:plane_grip", "offset": [0, 30]}"#).unwrap();
    assert_eq!(at.resolve(None, &drawn).unwrap(), Pos2::new(12.0, 52.0));
    let gone: At = serde_json::from_str(r#"{"drawn": "nope"}"#).unwrap();
    assert!(gone.resolve(None, &drawn).is_err());
}

fn none(_: &str) -> Option<Rect> {
    None
}

#[test]
fn pinch_and_trackpad_scroll_split_over_frames() {
    let p = Pos2::new(5.0, 5.0);
    let f = step::pinch(p, 4.0, 2);
    assert_eq!(f.len(), 3);
    let total: f32 = f
        .iter()
        .flatten()
        .map(|e| match e {
            Event::Zoom(k) => *k,
            _ => 1.0,
        })
        .product();
    assert!((total - 4.0).abs() < 1e-4);
    // Degenerate: zero frames still sends one step.
    assert_eq!(step::pinch(p, 2.0, 0).len(), 2);
    let t = step::trackpad_scroll(p, Vec2::new(0.0, 90.0), 3, Default::default());
    let moved: f32 = t
        .iter()
        .flatten()
        .map(|e| match e {
            Event::MouseWheel { delta, source, .. } => {
                assert_eq!(*source, egui::MouseWheelSource::Trackpad);
                delta.y
            }
            _ => 0.0,
        })
        .sum();
    assert!((moved - 90.0).abs() < 1e-3);
    let s: Vec<Step> = step::parse(
        r#"[{"do": "pinch", "factor": 1.5, "at": [1, 2]},
            {"do": "scroll", "dy": 10, "at": [1, 2], "trackpad": true, "frames": 4}]"#,
    )
    .unwrap();
    assert_eq!(s[0].kind(), "pinch");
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
            frames: None,
            settle: None,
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
fn frame_stats_are_mean_p95_and_max() {
    assert_eq!(super::stats(&[]), (0.0, 0.0, 0.0));
    assert_eq!(super::stats(&[4.0]), (4.0, 4.0, 4.0));
    let v: Vec<f64> = (1..=100).map(f64::from).collect();
    let (mean, p95, max) = super::stats(&v);
    assert!((mean - 50.5).abs() < 1e-9);
    assert!((p95 - 95.0).abs() < 1e-9);
    assert!((max - 100.0).abs() < 1e-9);
}

#[test]
fn wait_idle_takes_an_optional_frame_limit() {
    let steps =
        step::parse(r#"[{"do": "wait_idle"}, {"do": "wait_idle", "timeout_s": 90}]"#).unwrap();
    assert_eq!(steps[0], Step::WaitIdle { timeout_s: None });
    assert_eq!(
        steps[1],
        Step::WaitIdle {
            timeout_s: Some(90)
        }
    );
    assert!(step::parse(r#"[{"do": "wait_idle", "frames": 3}]"#).is_err());
}

#[test]
fn each_open_of_a_fixture_gets_its_own_copy() {
    use super::copy_name;
    use std::path::{Path, PathBuf};
    let f = Path::new("form.fro");
    assert_eq!(copy_name(f, 1), PathBuf::from("form.fro"));
    assert_eq!(copy_name(f, 2), PathBuf::from("form-2.fro"));
    assert_eq!(copy_name(f, 12), PathBuf::from("form-12.fro"));
    assert_eq!(copy_name(Path::new("plain"), 3), PathBuf::from("plain-3"));
    let names: std::collections::HashSet<_> = (1..=5).map(|n| copy_name(f, n)).collect();
    assert_eq!(names.len(), 5);
}

#[test]
fn parses_press_and_release() {
    use super::step::Button;
    let s = step::parse(
        r#"[{"do": "press", "at": [10, 20], "button": "primary", "modifiers": ["shift"]},
            {"do": "move", "at": {"viewport": [0.5, 0.5]}, "frames": 6},
            {"do": "text", "text": "500"},
            {"do": "assert", "undo_label": ""},
            {"do": "release", "at": [40, 20]},
            {"do": "release", "button": "secondary"}]"#,
    )
    .unwrap();
    assert_eq!(s.len(), 6);
    assert!(matches!(&s[0], Step::Press { button: Button::Left, mods, .. } if mods == &["shift"]));
    assert!(matches!(
        &s[1],
        Step::Move {
            frames: Some(6),
            ..
        }
    ));
    assert!(matches!(
        &s[4],
        Step::Release {
            at: Some(_),
            button: Button::Left
        }
    ));
    assert!(matches!(
        &s[5],
        Step::Release {
            at: None,
            button: Button::Right
        }
    ));
}

#[test]
fn unknown_press_and_release_fields_name_the_step() {
    let e = step::parse(r#"[{"do": "wait_idle"}, {"do": "press", "at": [1, 2], "hold": true}]"#)
        .unwrap_err();
    assert!(e.starts_with("step 1:") && e.contains("hold"), "{e}");
    let e = step::parse(r#"[{"do": "release", "to": [1, 2]}]"#).unwrap_err();
    assert!(e.starts_with("step 0:") && e.contains("to"), "{e}");
    let e = step::parse(r#"[{"do": "press"}]"#).unwrap_err();
    assert!(e.starts_with("step 0:") && e.contains("at"), "{e}");
}

#[test]
fn press_move_release_sends_what_a_drag_sends() {
    use super::hold::Hold;
    use eframe::egui::{Modifiers, PointerButton, Pos2};
    let (a, z) = (Pos2::new(100.0, 100.0), Pos2::new(160.0, 40.0));
    let b = PointerButton::Primary;
    let mut h = Hold::default();
    let mut got = Vec::new();
    // As in the driver, `note` runs once each step's frames are queued.
    let f = h.press(3, a, b, Modifiers::NONE).unwrap();
    h.note(&f);
    got.extend(f);
    let f = h.move_to(z, None);
    h.note(&f);
    got.extend(f);
    got.extend(h.release(b, None).unwrap());
    assert_eq!(got.len(), step::drag(a, z, b, Modifiers::NONE).len());
    assert_eq!(got, step::drag(a, z, b, Modifiers::NONE));
    assert!(h.held().is_none() && h.left_held().is_none());
    // `release` with `at` drags there itself.
    let mut h = Hold::default();
    let mut got = h.press(3, a, b, Modifiers::NONE).unwrap();
    h.note(&got);
    got.extend(h.release(b, Some(z)).unwrap());
    assert_eq!(got, step::drag(a, z, b, Modifiers::NONE));
}

#[test]
fn a_held_button_is_tracked_across_steps() {
    use super::hold::Hold;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2};
    let b = PointerButton::Primary;
    let mut h = Hold::default();
    assert!(h.release(b, None).unwrap_err().contains("not held"));
    let f = h
        .press(7, Pos2::new(5.0, 5.0), b, Modifiers::SHIFT)
        .unwrap();
    h.note(&f);
    assert_eq!(
        f.first().unwrap(),
        &vec![Event::ModifiersChanged(Modifiers::SHIFT)]
    );
    assert!(h
        .press(8, Pos2::ZERO, b, Modifiers::NONE)
        .unwrap_err()
        .contains("step 7"));
    assert!(h.blocks("click").unwrap().contains("step 7"));
    assert!(h.blocks("open").is_some());
    for ok in [
        "move",
        "key",
        "text",
        "assert",
        "screenshot",
        "wait_frames",
        "release",
    ] {
        assert!(h.blocks(ok).is_none(), "{ok}");
    }
    // A slow drag over 4 frames, and a key with its own modifiers keeps Shift held.
    assert_eq!(h.move_to(Pos2::new(45.0, 5.0), Some(4)).len(), 4);
    let k = h.keep_mods(step::key_press(eframe::egui::Key::A, Modifiers::COMMAND));
    assert_eq!(
        k.last().unwrap(),
        &vec![Event::ModifiersChanged(Modifiers::SHIFT)]
    );
    assert!(h
        .release(PointerButton::Secondary, None)
        .unwrap_err()
        .contains("step 7"));
    let end = h.left_held().unwrap();
    assert!(
        end.contains("step 7") && end.contains("still held"),
        "{end}"
    );
    let r = h.release(b, None).unwrap();
    assert_eq!(
        r.last().unwrap(),
        &vec![Event::ModifiersChanged(Modifiers::NONE)]
    );
    assert!(h.left_held().is_none() && h.blocks("click").is_none());
}

#[test]
fn time_never_goes_back_after_the_last_step() {
    use super::{ExitCode, ScriptRun};
    use std::time::Duration;
    let mut run = ScriptRun::new(
        Vec::new(),
        ".".into(),
        std::env::temp_dir(),
        Duration::from_secs(1),
        ExitCode::default(),
        None,
    );
    let t = |run: &mut ScriptRun, now: f64| {
        let mut raw = egui::RawInput {
            time: Some(now),
            ..Default::default()
        };
        run.raw_input(&mut raw);
        raw.time.unwrap()
    };
    run.clock = 3.0;
    let during = t(&mut run, 10.0);
    run.finished = true;
    let after = t(&mut run, 10.1);
    assert!(after >= during, "{after} < {during}");
    assert_eq!(during, 13.0);
}

#[test]
fn held_keys_reach_every_later_step_until_unhold() {
    use super::hold::Hold;
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2};
    let b = PointerButton::Primary;
    let p = Pos2::new(10.0, 20.0);
    let mut h = Hold::default();
    assert!(h.unhold_keys().unwrap_err().contains("no keys"));
    assert!(h.hold_keys(1, Modifiers::NONE).is_err());
    let f = h.hold_keys(2, Modifiers::SHIFT).unwrap();
    assert_eq!(f, vec![vec![Event::ModifiersChanged(Modifiers::SHIFT)]]);
    assert!(h
        .hold_keys(3, Modifiers::ALT)
        .unwrap_err()
        .contains("step 2"));
    // A plain click and a click with its own Alt both keep Shift down.
    let c = h.with_keys(step::click(p, b, Modifiers::NONE));
    assert!(c.iter().flatten().all(|e| match e {
        Event::PointerButton { modifiers, .. } => modifiers.shift,
        _ => true,
    }));
    let c = h.with_keys(step::click(p, b, Modifiers::ALT));
    assert!(c.iter().flatten().any(|e| matches!(
        e,
        Event::PointerButton { modifiers, .. } if modifiers.shift && modifiers.alt
    )));
    // A key with Cmd ends with Shift still down, not with no modifiers.
    let k = h.with_keys(step::key_press(Key::A, Modifiers::COMMAND));
    let last_mods = k
        .iter()
        .flatten()
        .filter_map(|e| match e {
            Event::ModifiersChanged(m) => Some(*m),
            _ => None,
        })
        .next_back();
    assert_eq!(last_mods, Some(Modifiers::SHIFT));
    // A button pressed and released while Shift is held: release keeps Shift.
    let f = h.press(5, p, b, Modifiers::NONE).unwrap();
    h.note(&f);
    let f = h.with_keys(f);
    assert!(f.iter().flatten().any(|e| matches!(
        e,
        Event::PointerButton { pressed: true, modifiers, .. } if modifiers.shift
    )));
    let r = h.release(b, None).unwrap();
    let r = h.with_keys(r);
    assert!(!r
        .iter()
        .flatten()
        .any(|e| matches!(e, Event::ModifiersChanged(m) if !m.shift)));
    let (end, at) = h.left_keys().unwrap();
    assert!(at == 2 && end.contains("still held"), "{end}");
    assert_eq!(
        h.unhold_keys().unwrap(),
        vec![vec![Event::ModifiersChanged(Modifiers::NONE)]]
    );
    assert!(h.left_keys().is_none());
    // Unhold while a button with Ctrl is held goes back to the button's Ctrl.
    h.hold_keys(9, Modifiers::SHIFT).unwrap();
    h.press(10, p, b, Modifiers::CTRL).unwrap();
    assert_eq!(
        h.unhold_keys().unwrap(),
        vec![vec![Event::ModifiersChanged(Modifiers::CTRL)]]
    );
}

#[test]
fn hold_and_unhold_parse() {
    let s = step::parse(r#"[{"do":"hold","mods":["shift"]},{"do":"unhold"}]"#).unwrap();
    assert_eq!(s.len(), 2);
    assert_eq!((s[0].kind(), s[1].kind()), ("hold", "unhold"));
    assert!(step::parse(r#"[{"do":"hold"}]"#).is_err());
    assert!(step::parse(r#"[{"do":"unhold","mods":["shift"]}]"#).is_err());
}

#[test]
fn a_top_level_profile_is_for_ui_run_and_the_driver_ignores_it() {
    let steps = step::parse(r#"{"profile": "release", "steps": [{"do": "quit"}]}"#).unwrap();
    assert_eq!(steps, vec![Step::Quit]);
}

#[test]
fn click_registry_parses_unless_shown() {
    let steps = step::parse(
        r#"[{"do": "click_registry", "id": "group:datum", "unless_shown": "ribbon:grid"},
            {"do": "click_registry", "id": "ribbon:grid"}]"#,
    )
    .unwrap();
    assert_eq!(
        steps,
        vec![
            Step::ClickRegistry {
                id: "group:datum".into(),
                unless_shown: Some("ribbon:grid".into()),
            },
            Step::ClickRegistry {
                id: "ribbon:grid".into(),
                unless_shown: None,
            },
        ]
    );
}

/// Runs `script` in a headless 1440 × 900 window to its end; returns the
/// log lines and the number of Ribbon entries run.
fn run_headless(tag: &str, script: &str) -> (Vec<String>, u64) {
    use super::{ExitCode, ScriptRun};
    use eframe::App as _;
    use std::time::Duration;
    let home = std::env::temp_dir().join(format!("ferro-uiscript-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let log_path = home.join("log.txt");
    let ctx = egui::Context::default();
    let mut app = crate::app::FerroApp::with_context(&ctx, None);
    app.new_document();
    let mut frame = eframe::Frame::_new_kittest();
    let mut run = ScriptRun::new(
        step::parse(script).unwrap(),
        home.clone(),
        home.clone(),
        Duration::from_secs(60),
        ExitCode::default(),
        std::fs::File::create(&log_path).ok(),
    );
    let mut time = 0.0;
    for _ in 0..600 {
        if run.finished {
            break;
        }
        time += 0.05;
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(time),
            ..Default::default()
        };
        run.raw_input(&mut raw);
        let mut out = ctx.run_ui(raw, |ui| app.ui(ui, &mut frame));
        out.textures_delta.clear();
        run.after_frame(&mut app, &ctx);
    }
    assert!(run.finished, "the script ran to its end");
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&home);
    (
        log.lines().map(str::to_string).collect(),
        app.ribbon.invoked,
    )
}

#[test]
fn click_registry_opens_the_folded_group_of_an_entry_at_1440_px() {
    let (log, invoked) = run_headless(
        "folded",
        r#"[
            {"do": "click_registry", "id": "tab:view"},
            {"do": "wait_frames", "n": 3},
            {"do": "click_registry", "id": "zoom_extents"},
            {"do": "wait_frames", "n": 3},
            {"do": "click_registry", "id": "view_top"},
            {"do": "wait_frames", "n": 3},
            {"do": "click_registry", "id": "style_wireframe"},
            {"do": "wait_frames", "n": 3},
            {"do": "click_registry", "id": "no_such_entry"}
        ]"#,
    );
    let line = |n: usize| {
        log.iter()
            .find(|l| l.starts_with(&format!("[{n:03}]")))
            .cloned()
            .unwrap_or_default()
    };
    // Navigate is folded at 1440 px: the step opens it, then clicks the entry.
    assert_eq!(
        line(2),
        "[002] click_registry: ok (zoom_extents via group:navigate)"
    );
    assert_eq!(
        line(4),
        "[004] click_registry: ok (view_top via group:navigate)"
    );
    // Graphics is not folded: its entry is clicked directly.
    assert_eq!(line(6), "[006] click_registry: ok (style_wireframe)");
    assert_eq!(
        line(8),
        "[008] click_registry: FAIL `no_such_entry` is not on screen"
    );
    assert_eq!(invoked, 3, "{log:?}");
    assert_eq!(log.last().map(String::as_str), Some("FAIL (1 failed)"));
}

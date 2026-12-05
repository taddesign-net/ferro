//! Push/Pull through the harness: a typed distance follows the ghost's
//! direction (SketchUp), a leading `-` flips it, and with no ghost it
//! pulls out as before.

use crate::harness::Harness;
use crate::interaction::{Button, Input, Modifiers};
use crate::tools::ToolKind;
use ferro_core::model::ElementId;
use ferro_core::{Point3, Vec3};

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
};

/// Box size (mm): its top is at `H`.
const W: f64 = 4000.0;
const H: f64 = 2000.0;

/// The box's top height (mm), from its highest vertex.
fn top_z(h: &Harness, b: ElementId) -> f64 {
    let body = h.session.doc().get(b).and_then(|e| e.geometry()).cloned();
    let body = body.expect("a box body");
    body.edges()
        .flat_map(|(_, a, c)| [a.z, c.z])
        .fold(f64::MIN, f64::max)
}

/// A box at `o`, Push/Pull started and its top face clicked at the
/// centre, seen from above at azimuth `deg`; returns the eye.
fn picked_top(o: Point3, deg: f64) -> (Harness, ElementId, Point3) {
    let mut h = Harness::new();
    let b = h.box_at([o.x, o.y, o.z], [W, W, H]);
    h.send(Input::StartTool {
        tool: ToolKind::PushPull,
        method: None,
    });
    let (s, c) = deg.to_radians().sin_cos();
    let eye_off = Vec3::new(-9000.0 * c, -9000.0 * s, 7000.0);
    let centre = o + Vec3::new(W / 2.0, W / 2.0, H);
    h.hover_from(centre + eye_off, centre, NONE);
    h.send(Input::Click {
        button: Button::Primary,
        modifiers: NONE,
    });
    (h, b, centre + eye_off)
}

/// Hover the face-normal line `dz` from the top (negative: inside).
fn ghost(h: &mut Harness, o: Point3, eye: Point3, dz: f64) {
    let p = o + Vec3::new(W / 2.0, W / 2.0, H + dz);
    h.hover_from(eye, p, NONE);
}

fn typed(h: &mut Harness, text: &str) {
    h.send(Input::Text {
        text: text.to_string(),
    });
}

const ORIGINS: [Point3; 2] = [Point3::ORIGIN, Point3::new(5.0e6, -5.0e6, 0.0)];

#[test]
fn push_pull_typed_after_an_inward_drag_pushes_in_and_minus_flips_it() {
    for o in ORIGINS {
        for deg in [0.0, 30.0, 45.0] {
            for (text, dz) in [("300", -300.0), ("-300", 300.0)] {
                let (mut h, b, eye) = picked_top(o, deg);
                ghost(&mut h, o, eye, -800.0);
                typed(&mut h, text);
                let got = top_z(&h, b) - (o.z + H);
                assert!((got - dz).abs() < 1e-6, "{deg}° {text} at {o:?}: {got}");
            }
        }
    }
}

#[test]
fn push_pull_typed_after_an_outward_drag_pulls_out_and_minus_flips_it() {
    for o in ORIGINS {
        for deg in [0.0, 30.0, 45.0] {
            for (text, dz) in [("300", 300.0), ("-300", -300.0)] {
                let (mut h, b, eye) = picked_top(o, deg);
                ghost(&mut h, o, eye, 800.0);
                typed(&mut h, text);
                let got = top_z(&h, b) - (o.z + H);
                assert!((got - dz).abs() < 1e-6, "{deg}° {text} at {o:?}: {got}");
            }
        }
    }
}

#[test]
fn push_pull_typed_with_no_drag_pulls_out_as_before() {
    for o in ORIGINS {
        for (text, dz) in [("300", 300.0), ("-300", -300.0)] {
            let (mut h, b, _) = picked_top(o, 30.0);
            typed(&mut h, text);
            let got = top_z(&h, b) - (o.z + H);
            assert!((got - dz).abs() < 1e-6, "{text} at {o:?}: {got}");
        }
    }
}

#[test]
fn push_pull_ghost_under_a_millimetre_in_keeps_the_default_direction() {
    let o = Point3::ORIGIN;
    for (dz, want) in [(-0.5, 300.0), (-1.5, -300.0)] {
        let (mut h, b, eye) = picked_top(o, 30.0);
        ghost(&mut h, o, eye, dz);
        typed(&mut h, "300");
        let got = top_z(&h, b) - H;
        assert!((got - want).abs() < 1e-6, "ghost {dz} mm: {got}");
    }
}

#[test]
fn push_pull_typed_through_the_box_rolls_back_with_its_code() {
    let o = Point3::ORIGIN;
    let (mut h, b, eye) = picked_top(o, 30.0);
    ghost(&mut h, o, eye, -800.0);
    let depth = h.session.undo_depth();
    typed(&mut h, &format!("{}", H + 500.0));
    let codes: Vec<String> = h
        .failure
        .iter()
        .flatten()
        .map(|f| f.code.to_string())
        .collect();
    assert!(!codes.is_empty(), "pushing in past the bottom fails");
    assert!(codes.iter().all(|c| c.starts_with("ferro.")), "{codes:?}");
    assert_eq!(h.session.undo_depth(), depth, "rolled back");
    assert!((top_z(&h, b) - H).abs() < 1e-6);
}

//! Walls on NURBS location curves driven by a model curve (ADR 0014 §6.1,
//! §6.3, M7-7.11.13) through the tool path, at 0° / 30° / 45° and 5 km
//! from the origin: exact length, one undo step per edit, the wall kept
//! when its curve is deleted, `ferro.model.drive_removed` on a direct edit,
//! and the closed / tilted / too-tight refusals.

use super::scenario_common_tests::*;
use super::*;
use crate::geom::Curve;
use crate::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use crate::model::{keys, ElementBody, ElementId, ParamValue, RelationshipKind};
use serde_json::{json, Value};

const PLACEMENTS: [(f64, f64); 4] = [(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (30.0, 5_000_000.0)];

fn placed(deg: f64, x0: f64) -> Transform {
    Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
        .then(&Transform::translation(Vec3::new(x0, 0.0, 0.0)))
}

fn jp(t: &Transform, pts: &[(f64, f64, f64)]) -> Vec<Value> {
    pts.iter()
        .map(|&(x, y, z)| {
            let q = t.apply(Point3::new(x, y, z));
            p(q.x, q.y, q.z)
        })
        .collect()
}

fn wall_curve(s: &Session, w: ElementId) -> Curve {
    s.doc()
        .get(w)
        .and_then(|e| e.as_wall())
        .map(|w| w.curve.clone())
        .expect("a wall")
}

fn wall_length(s: &Session, w: ElementId) -> f64 {
    match s.doc().get(w).and_then(|e| e.param(keys::LENGTH)) {
        Some(ParamValue::Length(l)) => l.mm(),
        other => panic!("length: {other:?}"),
    }
}

fn curve_length(s: &Session, c: ElementId) -> f64 {
    match &s.doc().get(c).expect("model curve").body {
        ElementBody::ModelCurve(m) => m.length(),
        _ => panic!("{c} is not a model curve"),
    }
}

fn drives(s: &Session) -> usize {
    s.doc()
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Drive)
        .count()
}

/// Run `tool` as one undo step: undo restores the document exactly, redo
/// the result.
fn one_step(s: &mut Session, tool: &str, args: Value) -> Outcome {
    let before = snapshot(s);
    let o = expect_ok(s, tool, args);
    let after = snapshot(s);
    s.undo().expect("undo");
    assert_eq!(snapshot(s), before, "{tool}: undo");
    s.redo().expect("redo");
    assert_eq!(snapshot(s), after, "{tool}: redo");
    o
}

const ARCH: [(f64, f64, f64); 4] = [
    (0.0, 0.0, 500.0),
    (2000.0, 1500.0, 500.0),
    (4000.0, 1200.0, 500.0),
    (6000.0, 0.0, 500.0),
];

/// A model curve through `ARCH` placed by `t`, and a straight wall it then
/// drives.
fn driven_wall(s: &mut Session, t: &Transform) -> (ElementId, ElementId) {
    let c = id(&run(
        s,
        "create_model_curve",
        json!({"through_points": jp(t, &ARCH), "degree": 3}),
    ));
    let w = id(&run(
        s,
        "create_wall",
        json!({"start": jp(t, &[(0.0, -5000.0, 0.0)])[0], "end": jp(t, &[(4000.0, -5000.0, 0.0)])[0], "height": 3000}),
    ));
    let o = one_step(
        s,
        "create_relationship",
        json!({"kind": "drive", "elements": [c, w]}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    (c, w)
}

#[test]
fn a_nurbs_curve_drives_a_wall_at_every_placement() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let (c, w) = driven_wall(&mut s, &t);
        let at = format!("{deg}° / {x0}");
        let wc = wall_curve(&s, w);
        assert!(matches!(wc, Curve::Nurbs(_)), "{at}");
        assert!(wc.start().z.abs() < 1e-9, "{at}: walls ignore z");
        let start = t.apply(Point3::new(0.0, 0.0, 0.0));
        assert!(
            wc.start().distance_to(start) <= tol::VERTEX_TOL,
            "{at}: {:?}",
            wc.start()
        );
        assert!(
            (wall_length(&s, w) - curve_length(&s, c)).abs() <= tol::VERTEX_TOL,
            "{at}: length {} vs {}",
            wall_length(&s, w),
            curve_length(&s, c)
        );
        let g = geometry(&s, w);
        assert!(g.is_closed(), "{at}");
        // Volume = length × thickness × height, within the facet error.
        let thick = match s.doc().get(w).and_then(|e| e.param(keys::THICKNESS)) {
            Some(ParamValue::Length(l)) => l.mm(),
            other => panic!("thickness: {other:?}"),
        };
        let mean = g.volume() / (wall_length(&s, w) * 3000.0);
        assert!((mean - thick).abs() < 0.01, "{at}: {mean} vs {thick} mm");
        let bb = g.bounding_box().expect("body");
        assert!((bb.max.z - bb.min.z - 3000.0).abs() < 1e-6, "{at}");
        assert!(
            g.face_specs().iter().any(|f| f.smooth_group.is_some()),
            "{at}: the faceted sides are one smooth surface"
        );

        // Editing the driving curve regenerates the wall in the same step.
        let before = geometry(&s, w).volume();
        one_step(
            &mut s,
            "set_model_curve",
            json!({"model_curve": c, "through_points": jp(&t, &[(0.0, 0.0, 0.0), (2000.0, 2500.0, 0.0), (4000.0, 2200.0, 0.0), (7000.0, 0.0, 0.0)])}),
        );
        assert!(
            (wall_length(&s, w) - curve_length(&s, c)).abs() <= tol::VERTEX_TOL,
            "{at}"
        );
        assert!(geometry(&s, w).volume() > before, "{at}: longer wall");
        assert_eq!(drives(&s), 1, "{at}");

        // Deleting the curve keeps the wall and its last curve.
        let last = wall_curve(&s, w);
        one_step(&mut s, "delete_elements", json!({"elements": [c]}));
        assert!(s.doc().get(w).is_some(), "{at}: the wall stays");
        assert_eq!(wall_curve(&s, w), last, "{at}");
        assert_eq!(drives(&s), 0, "{at}");
        assert!(geometry(&s, w).is_closed(), "{at}");
    }
}

#[test]
fn moving_a_driven_nurbs_wall_alone_removes_the_drive() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let (c, w) = driven_wall(&mut s, &t);
        let o = one_step(
            &mut s,
            "move_elements",
            json!({"elements": [w], "vector": {"x": 100, "y": 0, "z": 0}}),
        );
        assert!(
            o.warnings
                .iter()
                .any(|f| f.code == "ferro.model.drive_removed"),
            "{deg}°: {:?}",
            o.warnings
        );
        assert_eq!(drives(&s), 0);
        // The model curve stays where it was; the wall kept its moved curve.
        let wc = wall_curve(&s, w);
        let start = t.apply(Point3::new(0.0, 0.0, 0.0));
        assert!((wc.start().distance_to(start) - 100.0).abs() < 1e-6);
        assert!(s.doc().get(c).is_some());
        // Moving both together keeps a drive.
        let mut s = session();
        let (c, w) = driven_wall(&mut s, &t);
        let o = one_step(
            &mut s,
            "move_elements",
            json!({"elements": [c, w], "vector": {"x": 0, "y": 250, "z": 0}}),
        );
        assert!(
            o.warnings
                .iter()
                .all(|f| f.code != "ferro.model.drive_removed"),
            "{:?}",
            o.warnings
        );
        assert_eq!(drives(&s), 1);
        assert!((wall_length(&s, w) - curve_length(&s, c)).abs() <= tol::VERTEX_TOL);
    }
}

/// Curves a wall cannot be built on: tilted, closed, and tighter than half
/// the wall thickness (`offset_too_large`), with a word of the reason.
fn unfollowable() -> [(Value, &'static str); 3] {
    [
        (
            json!({"through_points": [p(0.0, 0.0, 0.0), p(3000.0, 1500.0, 900.0), p(6000.0, 0.0, 0.0)]}),
            "horizontal",
        ),
        (
            json!({"through_points": [p(0.0, 0.0, 0.0), p(3000.0, 0.0, 0.0), p(3000.0, 3000.0, 0.0), p(0.0, 3000.0, 0.0)], "closed": true}),
            "closed",
        ),
        (
            json!({"through_points": [p(0.0, 0.0, 0.0), p(40.0, 60.0, 0.0), p(80.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)], "degree": 3}),
            "radius",
        ),
    ]
}

fn unsupported(o: &Outcome, why: &str) -> bool {
    o.warnings
        .iter()
        .any(|f| f.code == "ferro.model.drive_unsupported" && f.message.contains(why))
}

#[test]
fn a_curve_the_wall_cannot_follow_leaves_it_as_it_is() {
    for (args, why) in unfollowable() {
        // Drawing the drive onto such a curve.
        let mut s = session();
        let w = id(&run(
            &mut s,
            "create_wall",
            json!({"start": p(0.0, -5000.0, 0.0), "end": p(4000.0, -5000.0, 0.0), "height": 3000}),
        ));
        let straight = wall_curve(&s, w);
        let body = geometry(&s, w);
        let c = id(&run(&mut s, "create_model_curve", args.clone()));
        let o = one_step(
            &mut s,
            "create_relationship",
            json!({"kind": "drive", "elements": [c, w]}),
        );
        assert!(unsupported(&o, why), "{why}: {:?}", o.warnings);
        assert_eq!(wall_curve(&s, w), straight, "{why}");
        assert_eq!(geometry(&s, w), body, "{why}");
        assert_eq!(drives(&s), 1, "{why}: the row stays");

        // Editing a driving curve into one: the edit commits, the wall
        // keeps its last NURBS curve, and the row stays.
        let mut s = session();
        let (c, w) = driven_wall(&mut s, &placed(0.0, 0.0));
        let last = wall_curve(&s, w);
        let mut edit = args.clone();
        edit["model_curve"] = json!(c);
        let o = one_step(&mut s, "set_model_curve", edit);
        assert!(unsupported(&o, why), "{why}: {:?}", o.warnings);
        assert_eq!(wall_curve(&s, w), last, "{why}");
        assert!(geometry(&s, w).is_closed(), "{why}");
        assert_eq!(drives(&s), 1, "{why}");
        // Editing it back to a followable curve drives the wall again.
        one_step(
            &mut s,
            "set_model_curve",
            json!({"model_curve": c, "through_points": [p(0.0, 0.0, 0.0), p(2500.0, 1800.0, 0.0), p(6000.0, 0.0, 0.0)]}),
        );
        assert!(
            (wall_length(&s, w) - curve_length(&s, c)).abs() <= tol::VERTEX_TOL,
            "{why}"
        );
    }
}

#[test]
fn nurbs_wall_curve_height_tolerance_edge() {
    // Control points within VERTEX_TOL of one height are horizontal.
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        for (dz, ok) in [(0.005, true), (0.02, false)] {
            let at = format!("{deg}° / {x0}, dz {dz}");
            let mut s = session();
            let w = id(&run(
                &mut s,
                "create_wall",
                json!({"start": jp(&t, &[(0.0, -5000.0, 0.0)])[0], "end": jp(&t, &[(4000.0, -5000.0, 0.0)])[0], "height": 3000}),
            ));
            let pts = [
                (0.0, 0.0, 0.0),
                (2000.0, 1500.0, dz),
                (4000.0, 1500.0, 0.0),
                (6000.0, 0.0, 0.0),
            ];
            let c = id(&run(
                &mut s,
                "create_model_curve",
                json!({"control_points": jp(&t, &pts), "degree": 3}),
            ));
            let o = expect_ok(
                &mut s,
                "create_relationship",
                json!({"kind": "drive", "elements": [c, w]}),
            );
            let warned = o
                .warnings
                .iter()
                .any(|f| f.code == "ferro.model.drive_unsupported");
            assert_eq!(!warned, ok, "{at}: {:?}", o.warnings);
            assert_eq!(matches!(wall_curve(&s, w), Curve::Nurbs(_)), ok, "{at}");
        }
    }
}

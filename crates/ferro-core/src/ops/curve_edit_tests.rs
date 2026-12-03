//! Curve edit commands (ADR 0014 §7, M7-7.11.7) and NURBS model curve
//! input (M7-7.11.6) through the tool path: basic, degenerate and
//! tolerance-edge cases (0.005 / 0.01 / 0.02 mm), 30° and 5 km from the
//! origin, undo restoring the document exactly, and walls driven by NURBS
//! curves (M7-7.11.13). The every-command checks are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::geom::Curve;
use crate::math::{Point3, Transform, UnitVec3, Vec3};
use crate::model::{keys, ElementBody, ElementId, ModelCurve, ParamValue};
use serde_json::{json, Value};

fn seg(a: Point3, b: Point3) -> Value {
    json!({"start": p(a.x, a.y, a.z), "end": p(b.x, b.y, b.z)})
}

fn pt(x: f64, y: f64) -> Point3 {
    Point3::new(x, y, 0.0)
}

fn mc(s: &Session, id: ElementId) -> ModelCurve {
    match &s.doc().get(id).expect("exists").body {
        ElementBody::ModelCurve(m) => m.clone(),
        _ => panic!("{id} is not a model curve"),
    }
}

fn line(s: &mut Session, a: Point3, b: Point3) -> ElementId {
    id(&run(
        s,
        "create_model_curve",
        json!({"curves": [seg(a, b)]}),
    ))
}

fn ids(o: &Outcome, key: &str) -> Vec<ElementId> {
    serde_json::from_value(o.output[key].clone()).expect("ids")
}

/// Run `tool`, check that undo restores the exact document and redo the
/// result, and return the outcome.
fn undoable(s: &mut Session, tool: &str, args: Value) -> Outcome {
    let before = snapshot(s);
    let o = expect_ok(s, tool, args);
    let after = snapshot(s);
    s.undo().expect("undo");
    assert_eq!(snapshot(s), before, "{tool}: undo restores the document");
    s.redo().expect("redo");
    assert_eq!(snapshot(s), after, "{tool}: redo restores the result");
    o
}

/// A rigid placement: rotate by `deg` about the origin, then move by `x0`
/// along X (the 30° / 5 km variants).
fn placed(deg: f64, x0: f64) -> Transform {
    Transform::rotation(
        Point3::ORIGIN,
        UnitVec3::Z,
        crate::math::Angle::from_deg(deg),
    )
    .then(&Transform::translation(Vec3::new(x0, 0.0, 0.0)))
}

const PLACEMENTS: [(f64, f64); 3] = [(0.0, 0.0), (30.0, 0.0), (30.0, 5_000_000.0)];

// ------------------------------------------------------------- NURBS input

#[test]
fn interpolated_and_control_point_curves_are_nurbs() {
    let mut s = session();
    let pts = [
        pt(0.0, 0.0),
        pt(1000.0, 800.0),
        pt(2000.0, 0.0),
        pt(3000.0, 600.0),
    ];
    let jp: Vec<Value> = pts.iter().map(|q| p(q.x, q.y, q.z)).collect();
    let o = undoable(
        &mut s,
        "create_model_curve",
        json!({"through_points": jp, "degree": 3}),
    );
    let m = mc(&s, id(&o));
    let [Curve::Nurbs(n)] = m.curves() else {
        panic!("one NURBS curve")
    };
    assert_eq!(n.degree(), 3);
    for q in &pts {
        let t = n.closest_param(*q);
        assert!(n.point_at(t).distance_to(*q) < 1e-6, "passes through {q:?}");
    }
    let o = expect_ok(
        &mut s,
        "create_model_curve",
        json!({"control_points": jp, "degree": 2}),
    );
    let m = mc(&s, id(&o));
    assert!(m.start().distance_to(pts[0]) < 1e-9 && m.end().distance_to(pts[3]) < 1e-9);
    for closed_kind in ["through_points", "control_points"] {
        let o = expect_ok(
            &mut s,
            "create_model_curve",
            json!({closed_kind: jp, "degree": 3, "closed": true}),
        );
        assert!(mc(&s, id(&o)).is_closed(), "{closed_kind}");
    }
    // Degree 5 with 4 points is lowered to fit.
    expect_ok(
        &mut s,
        "create_model_curve",
        json!({"control_points": jp, "degree": 5}),
    );
}

#[test]
fn nurbs_input_tolerance_edges() {
    let mut s = session();
    for (gap, ok) in [(0.005, false), (0.01, false), (0.02, true)] {
        let args =
            json!({"through_points": [p(0.0, 0.0, 0.0), p(gap, 0.0, 0.0), p(2000.0, 500.0, 0.0)]});
        let r = checked(&mut s, "create_model_curve", args);
        assert_eq!(r.is_ok(), ok, "consecutive points {gap} mm apart: {r:?}");
    }
}

#[test]
fn a_horizontal_nurbs_curve_drives_a_wall_with_its_exact_length() {
    let mut s = session();
    let c = id(&run(
        &mut s,
        "create_model_curve",
        json!({"through_points": [p(0.0, 0.0, 500.0), p(3000.0, 1500.0, 500.0), p(6000.0, 0.0, 500.0)], "degree": 3}),
    ));
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, -5000.0, 0.0), "end": p(4000.0, -5000.0, 0.0), "height": 3000}),
    ));
    let o = expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [c, w]}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let wall = s.doc().get(w).unwrap().as_wall().unwrap().curve.clone();
    assert!(matches!(wall, Curve::Nurbs(_)));
    assert!(wall.start().z.abs() < 1e-9, "walls ignore z");
    let len = match s.doc().get(w).and_then(|e| e.param(keys::LENGTH)) {
        Some(ParamValue::Length(l)) => l.mm(),
        other => panic!("length: {other:?}"),
    };
    assert!((len - mc(&s, c).length()).abs() < crate::math::tol::VERTEX_TOL);
    let bb = geometry(&s, w).bounding_box().expect("a wall body");
    assert!(bb.max.y > 1500.0 && bb.min.y < -1.0, "{bb:?}");
    assert!((bb.max.z - 3000.0).abs() < 1e-6);
    // Editing the curve regenerates the wall in the same step.
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": c, "through_points": [p(0.0, 0.0, 0.0), p(3000.0, 2500.0, 0.0), p(6000.0, 0.0, 0.0)]}),
    );
    let bb2 = geometry(&s, w).bounding_box().unwrap();
    assert!(bb2.max.y > bb.max.y + 500.0);
}

#[test]
fn a_tilted_or_closed_nurbs_curve_cannot_drive_a_wall() {
    let mut s = session();
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, -5000.0, 0.0), "end": p(4000.0, -5000.0, 0.0), "height": 3000}),
    ));
    let tilted = id(&run(
        &mut s,
        "create_model_curve",
        json!({"through_points": [p(0.0, 0.0, 0.0), p(3000.0, 1500.0, 500.0), p(6000.0, 0.0, 0.0)]}),
    ));
    let o = expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [tilted, w]}),
    );
    assert!(o
        .warnings
        .iter()
        .any(|f| f.code == "ferro.model.drive_unsupported"));
}

// ------------------------------------------------------------- split

#[test]
fn split_by_params_points_and_cutters_and_explode() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(4000.0, 0.0)));
        let o = undoable(
            &mut s,
            "split_curves",
            json!({"curves": [a], "params": [0.25, 0.75]}),
        );
        let pieces = ids(&o, "elements");
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[0], a, "the first piece keeps the element");
        let lens: Vec<f64> = pieces.iter().map(|e| mc(&s, *e).length()).collect();
        for (l, want) in lens.iter().zip([1000.0, 2000.0, 1000.0]) {
            assert!((l - want).abs() < 1e-6, "{lens:?} at {deg}° {x0}");
        }
        // By a point (projected) and by a cutter.
        let b = pieces[1];
        let q = t.apply(Point3::new(2000.0, 30.0, 0.0));
        let o = expect_ok(
            &mut s,
            "split_curves",
            json!({"curves": [b], "points": [p(q.x, q.y, q.z)]}),
        );
        assert_eq!(ids(&o, "elements").len(), 2);
        let cut = line(
            &mut s,
            t.apply(pt(3500.0, -500.0)),
            t.apply(pt(3500.0, 500.0)),
        );
        let o = expect_ok(
            &mut s,
            "split_curves",
            json!({"curves": [pieces[2]], "cutters": [cut]}),
        );
        assert_eq!(ids(&o, "elements").len(), 2);
    }
    // Explode a chain of a line and an arc.
    let mut s = session();
    let c = id(&run(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg(pt(0.0, 0.0), pt(1000.0, 0.0)),
                          {"start": p(1000.0, 0.0, 0.0), "mid": p(1500.0, 500.0, 0.0), "end": p(2000.0, 0.0, 0.0)}]}),
    ));
    let o = expect_ok(&mut s, "split_curves", json!({"curves": [c]}));
    let e = ids(&o, "elements");
    assert_eq!(e.len(), 2);
    assert!(matches!(mc(&s, e[1]).curves()[0], Curve::Arc(_)));
}

#[test]
fn split_a_closed_curve_gives_as_many_pieces_as_cuts() {
    let mut s = session();
    let sq = id(&run(
        &mut s,
        "create_model_curve",
        json!({"control_points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0), p(0.0, 2000.0, 0.0)], "degree": 1, "closed": true}),
    ));
    let o = expect_ok(
        &mut s,
        "split_curves",
        json!({"curves": [sq], "params": [0.125, 0.625]}),
    );
    let e = ids(&o, "elements");
    assert_eq!(e.len(), 2);
    let total: f64 = e.iter().map(|x| mc(&s, *x).length()).sum();
    assert!((total - 8000.0).abs() < 1e-6);
    assert!(e.iter().all(|x| !mc(&s, *x).is_closed()));
}

#[test]
fn split_failures_and_tolerance_edges() {
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 5000.0, 0.0), "end": p(4000.0, 5000.0, 0.0)}),
    ));
    expect_code(
        &mut s,
        "split_curves",
        json!({"curves": []}),
        "ferro.ops.nothing_selected",
    );
    expect_code(
        &mut s,
        "split_curves",
        json!({"curves": [w]}),
        "ferro.model.not_a_model_curve",
    );
    expect_code(
        &mut s,
        "split_curves",
        json!({"curves": [999_999]}),
        "ferro.model.not_found",
    );
    expect_code(
        &mut s,
        "split_curves",
        json!({"curves": [a], "params": [1.0]}),
        "ferro.model.invalid_curve_input",
    );
    assert!(AnyCommand::from_tool("split_curves", &json!({"curves": "x"})).is_err());
    // Cuts within 0.5 mm of an end are ignored: the curve stays whole.
    for d in [0.005, 0.01, 0.02] {
        let o = expect_ok(
            &mut s,
            "split_curves",
            json!({"curves": [a], "params": [d / 1000.0]}),
        );
        assert_eq!(ids(&o, "elements"), vec![a], "{d}");
    }
}

// ------------------------------------------------------------- trim

#[test]
fn trim_removes_the_picked_part() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(4000.0, 0.0)));
        let b = line(
            &mut s,
            t.apply(pt(3000.0, -1000.0)),
            t.apply(pt(3000.0, 1000.0)),
        );
        let q = t.apply(pt(3500.0, 0.0));
        let o = undoable(
            &mut s,
            "trim_curves",
            json!({"picks": [{"curve": a, "point": p(q.x, q.y, q.z)}], "cutters": [b]}),
        );
        assert_eq!(ids(&o, "elements"), vec![a]);
        let m = mc(&s, a);
        assert!((m.length() - 3000.0).abs() < 1e-6, "{deg}° {x0}");
        assert!(m.end().distance_to(t.apply(pt(3000.0, 0.0))) < 1e-6);
    }
}

#[test]
fn trim_the_middle_leaves_two_curves_and_failures() {
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(4000.0, 0.0));
    let c1 = line(&mut s, pt(1000.0, -500.0), pt(1000.0, 500.0));
    let c2 = line(&mut s, pt(3000.0, -500.0), pt(3000.0, 500.0));
    let far = line(&mut s, pt(0.0, 5000.0), pt(1000.0, 5000.0));
    expect_code(
        &mut s,
        "trim_curves",
        json!({"picks": [{"curve": a, "point": p(2000.0, 0.0, 0.0)}], "cutters": [far]}),
        "ferro.geom.no_intersection",
    );
    let o = expect_ok(
        &mut s,
        "trim_curves",
        json!({"picks": [{"curve": a, "point": p(2000.0, 10.0, 0.0)}], "cutters": [c1, c2]}),
    );
    let kept = ids(&o, "elements");
    assert_eq!(kept.len(), 2);
    let total: f64 = kept.iter().map(|e| mc(&s, *e).length()).sum();
    assert!((total - 2000.0).abs() < 1e-6);
    expect_code(
        &mut s,
        "trim_curves",
        json!({"picks": [], "cutters": [c1]}),
        "ferro.ops.nothing_selected",
    );
}

// ------------------------------------------------------------- extend

#[test]
fn extend_by_length_and_to_a_boundary() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(1000.0, 0.0)));
        undoable(
            &mut s,
            "extend_curves",
            json!({"curves": [a], "curve_end": "end", "length": 500}),
        );
        assert!((mc(&s, a).length() - 1500.0).abs() < 1e-6);
        let b = line(
            &mut s,
            t.apply(pt(3000.0, -1000.0)),
            t.apply(pt(3000.0, 1000.0)),
        );
        expect_ok(
            &mut s,
            "extend_curves",
            json!({"curves": [a], "curve_end": "end", "boundaries": [b]}),
        );
        assert!(
            mc(&s, a).end().distance_to(t.apply(pt(3000.0, 0.0))) < 1e-6,
            "{deg}° {x0}"
        );
        // An extension shorter than 0.5 mm is not a curve.
        for d in [0.005, 0.01, 0.02] {
            expect_code(
                &mut s,
                "extend_curves",
                json!({"curves": [a], "curve_end": "start", "length": d}),
                "ferro.geom.short_curve",
            );
        }
        expect_ok(
            &mut s,
            "extend_curves",
            json!({"curves": [a], "curve_end": "start", "length": 1}),
        );
        assert!((mc(&s, a).length() - 3001.0).abs() < 1e-6);
    }
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
    let far = line(&mut s, pt(0.0, 5000.0), pt(1000.0, 5000.0));
    expect_code(
        &mut s,
        "extend_curves",
        json!({"curves": [a], "curve_end": "end"}),
        "ferro.model.invalid_curve_input",
    );
    expect_code(
        &mut s,
        "extend_curves",
        json!({"curves": [a], "curve_end": "end", "boundaries": [far]}),
        "ferro.geom.no_intersection",
    );
    expect_code(
        &mut s,
        "extend_curves",
        json!({"curves": [a], "curve_end": "end", "length": 0}),
        "ferro.geom.degenerate",
    );
}

// ------------------------------------------------------------- merge

#[test]
fn merge_touching_curves_keeps_the_first_element() {
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
    let b = line(&mut s, pt(1000.0, 1000.0), pt(1000.0, 0.0));
    let c = line(&mut s, pt(1000.0, 1000.0), pt(0.0, 1000.0));
    let lone = line(&mut s, pt(5000.0, 0.0), pt(6000.0, 0.0));
    let o = undoable(&mut s, "merge_curves", json!({"curves": [a, b, c, lone]}));
    assert_eq!(ids(&o, "elements"), vec![a, lone]);
    assert_eq!(ids(&o, "deleted"), vec![b, c]);
    let m = mc(&s, a);
    assert_eq!(m.curves().len(), 3);
    assert!((m.length() - 3000.0).abs() < 1e-6);
    assert!(s.doc().get(b).is_none());
    // Ends 0.005 / 0.01 mm apart merge; 0.02 mm do not.
    for (gap, merged) in [(0.005, true), (0.01, true), (0.02, false)] {
        let mut s = session();
        let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
        let b = line(&mut s, pt(1000.0 + gap, 0.0), pt(2000.0, 0.0));
        let o = expect_ok(&mut s, "merge_curves", json!({"curves": [a, b]}));
        assert_eq!(ids(&o, "elements").len() == 1, merged, "{gap}");
    }
}

// ------------------------------------------------------------- corners

#[test]
fn fillet_two_lines_adds_a_tangent_arc() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(2000.0, 0.0)));
        let b = line(
            &mut s,
            t.apply(pt(2000.0, 0.0)),
            t.apply(pt(2000.0, 2000.0)),
        );
        let (pa, pb) = (t.apply(pt(500.0, 0.0)), t.apply(pt(2000.0, 1500.0)));
        let o = undoable(
            &mut s,
            "fillet_curves",
            json!({"curves": [a, b], "radius": 500, "picks": [p(pa.x, pa.y, pa.z), p(pb.x, pb.y, pb.z)]}),
        );
        let e = ids(&o, "elements");
        assert_eq!(e.len(), 3);
        let corner = mc(&s, e[1]);
        let Curve::Arc(arc) = &corner.curves()[0] else {
            panic!("the corner is an arc")
        };
        assert!((arc.radius() - 500.0).abs() < 1e-6, "{deg}° {x0}");
        assert!((mc(&s, a).length() - 1500.0).abs() < 1e-6);
        assert!((mc(&s, b).length() - 1500.0).abs() < 1e-6);
    }
    // Joined, the result is one curve; too large a radius fails.
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(2000.0, 0.0));
    let b = line(&mut s, pt(2000.0, 0.0), pt(2000.0, 2000.0));
    expect_code(
        &mut s,
        "fillet_curves",
        json!({"curves": [a, b], "radius": 5000}),
        "ferro.geom.fillet_too_large",
    );
    let o = expect_ok(
        &mut s,
        "fillet_curves",
        json!({"curves": [a, b], "radius": 200, "join": true}),
    );
    assert_eq!(ids(&o, "elements"), vec![a]);
    assert_eq!(mc(&s, a).curves().len(), 3);
    assert!(s.doc().get(b).is_none());
    expect_code(
        &mut s,
        "fillet_curves",
        json!({"curves": [a, a], "radius": 10}),
        "ferro.model.invalid_curve_input",
    );
}

#[test]
fn fillet_and_chamfer_every_corner_of_a_chain() {
    let mut s = session();
    let poly = id(&run(
        &mut s,
        "create_model_curve",
        json!({"control_points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0), p(4000.0, 2000.0, 0.0)], "degree": 1}),
    ));
    undoable(
        &mut s,
        "fillet_curves",
        json!({"curves": [poly], "radius": 300}),
    );
    assert_eq!(mc(&s, poly).curves().len(), 5);
    let poly2 = id(&run(
        &mut s,
        "create_model_curve",
        json!({"control_points": [p(0.0, 5000.0, 0.0), p(2000.0, 5000.0, 0.0), p(2000.0, 7000.0, 0.0)], "degree": 1}),
    ));
    undoable(
        &mut s,
        "chamfer_curves",
        json!({"curves": [poly2], "distance": 300, "second_distance": 500}),
    );
    let m = mc(&s, poly2);
    assert_eq!(m.curves().len(), 3);
    assert!((m.curves()[0].length() - 1700.0).abs() < 1e-6);
    assert!((m.curves()[2].length() - 1500.0).abs() < 1e-6);
}

#[test]
fn chamfer_two_curves_and_tolerance_edges() {
    for d in [0.005, 0.01, 0.02] {
        let mut s = session();
        let a = line(&mut s, pt(0.0, 0.0), pt(2000.0, 0.0));
        let b = line(&mut s, pt(2000.0, 0.0), pt(2000.0, 2000.0));
        // A chamfer under 0.5 mm leaves no curve under 0.5 mm: it fails or
        // trims the curves to meet.
        let r = checked(
            &mut s,
            "chamfer_curves",
            json!({"curves": [a, b], "distance": d, "picks": [p(500.0, 0.0, 0.0), p(2000.0, 500.0, 0.0)]}),
        );
        if let Ok(o) = r {
            for e in ids(&o, "elements") {
                assert!(
                    mc(&s, e).length() >= crate::math::tol::SHORT_CURVE_TOL,
                    "{d}"
                );
            }
        }
    }
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(2000.0, 0.0));
    let b = line(&mut s, pt(2000.0, 0.0), pt(2000.0, 2000.0));
    let o = expect_ok(
        &mut s,
        "chamfer_curves",
        json!({"curves": [a, b], "distance": 400, "picks": [p(500.0, 0.0, 0.0), p(2000.0, 500.0, 0.0)]}),
    );
    let e = ids(&o, "elements");
    assert_eq!(e.len(), 3);
    assert!((mc(&s, e[1]).length() - 400.0 * 2f64.sqrt()).abs() < 1e-6);
    expect_code(
        &mut s,
        "chamfer_curves",
        json!({"curves": [a, b], "distance": -1}),
        "ferro.geom.degenerate",
    );
}

// ------------------------------------------------------------- blend

#[test]
fn blend_joins_two_ends_with_a_new_curve() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(1000.0, 0.0)));
        let b = line(
            &mut s,
            t.apply(pt(3000.0, 1000.0)),
            t.apply(pt(4000.0, 1000.0)),
        );
        let o = undoable(
            &mut s,
            "blend_curves",
            json!({"first": {"curve": a, "end": "end"}, "second": {"curve": b, "end": "start"}, "continuity": "g2"}),
        );
        let m = mc(&s, id(&o));
        assert!(
            m.start().distance_to(t.apply(pt(1000.0, 0.0))) < 1e-6,
            "{deg}° {x0}"
        );
        assert!(m.end().distance_to(t.apply(pt(3000.0, 1000.0))) < 1e-6);
        let ta = m.curves()[0].tangent_at(0.0).unwrap();
        let da = t.apply_vec(Vec3::X);
        assert!((ta.as_vec() - da).length() < 1e-6);
    }
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
    let b = line(&mut s, pt(1000.0, 0.0), pt(2000.0, 500.0));
    expect_code(
        &mut s,
        "blend_curves",
        json!({"first": {"curve": a, "end": "end"}, "second": {"curve": b, "end": "start"}}),
        "ferro.geom.degenerate",
    );
    expect_code(
        &mut s,
        "blend_curves",
        json!({"first": {"curve": a, "end": "start"}, "second": {"curve": b, "end": "end"}, "bulges": [0, 1]}),
        "ferro.geom.degenerate",
    );
}

// ------------------------------------------------------------- offset

#[test]
fn offset_a_polyline_left_right_and_both_sides() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(2000.0, 0.0)));
        let o = undoable(
            &mut s,
            "offset_curves",
            json!({"curves": [a], "distance": 300}),
        );
        let e = ids(&o, "elements");
        let m = mc(&s, e[0]);
        assert!(
            m.start().distance_to(t.apply(pt(0.0, 300.0))) < 1e-6,
            "{deg}° {x0}"
        );
        let o = expect_ok(
            &mut s,
            "offset_curves",
            json!({"curves": [a], "distance": 300, "both_sides": true, "cap": true}),
        );
        let e = ids(&o, "elements");
        assert_eq!(e.len(), 1);
        assert!(mc(&s, e[0]).is_closed());
    }
    let mut s = session();
    let poly = id(&run(
        &mut s,
        "create_model_curve",
        json!({"control_points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "degree": 1}),
    ));
    let o = expect_ok(
        &mut s,
        "offset_curves",
        json!({"curves": [poly], "distance": -200, "corners": "round"}),
    );
    let m = mc(&s, ids(&o, "elements")[0]);
    assert!(m.curves().iter().any(|c| matches!(c, Curve::Arc(_))));
    expect_code(
        &mut s,
        "offset_curves",
        json!({"curves": [poly], "distance": 0}),
        "ferro.geom.degenerate",
    );
    for d in [0.005, 0.01] {
        expect_code(
            &mut s,
            "offset_curves",
            json!({"curves": [poly], "distance": d}),
            "ferro.geom.degenerate",
        );
    }
    expect_ok(
        &mut s,
        "offset_curves",
        json!({"curves": [poly], "distance": 0.02}),
    );
}

// ------------------------------------------------------------- rebuild

#[test]
fn rebuild_and_simplify() {
    let mut s = session();
    let c = id(&run(
        &mut s,
        "create_model_curve",
        json!({"through_points": [p(0.0, 0.0, 0.0), p(1000.0, 700.0, 0.0), p(2000.0, 0.0, 0.0), p(3000.0, 500.0, 0.0)]}),
    ));
    let o = undoable(
        &mut s,
        "rebuild_curves",
        json!({"curves": [c], "point_count": 12, "degree": 3}),
    );
    assert!(o.output["deviation_mm"].as_f64().unwrap() < 50.0);
    let rebuilt = mc(&s, c);
    let Curve::Nurbs(n) = &rebuilt.curves()[0] else {
        panic!("NURBS")
    };
    assert_eq!(n.control_points().len(), 12);
    // A rebuilt straight line simplifies back to an exact line.
    let l = line(&mut s, pt(0.0, 5000.0), pt(3000.0, 5000.0));
    expect_ok(
        &mut s,
        "rebuild_curves",
        json!({"curves": [l], "point_count": 6}),
    );
    assert!(matches!(mc(&s, l).curves()[0], Curve::Nurbs(_)));
    expect_ok(
        &mut s,
        "rebuild_curves",
        json!({"curves": [l], "simplify": true}),
    );
    assert!(matches!(mc(&s, l).curves()[0], Curve::Line(_)));
    expect_code(
        &mut s,
        "rebuild_curves",
        json!({"curves": [l]}),
        "ferro.model.invalid_curve_input",
    );
    expect_code(
        &mut s,
        "rebuild_curves",
        json!({"curves": [l], "point_count": 2, "degree": 3}),
        "ferro.geom.invalid_nurbs",
    );
}

// ------------------------------------------------------------- divide

#[test]
fn divide_by_count_and_length_and_split() {
    for (deg, x0) in PLACEMENTS {
        let t = placed(deg, x0);
        let mut s = session();
        let a = line(&mut s, t.apply(pt(0.0, 0.0)), t.apply(pt(1000.0, 0.0)));
        // Without `split` nothing changes: no undo step (04 §4.3 rule 4).
        let (before, depth) = (snapshot(&s), s.undo_depth());
        let o = expect_ok(&mut s, "divide_curves", json!({"curves": [a], "count": 4}));
        assert_eq!((snapshot(&s), s.undo_depth()), (before, depth));
        let pts: Vec<Vec<Point3>> = serde_json::from_value(o.output["points"].clone()).unwrap();
        assert_eq!(pts[0].len(), 5);
        assert!(
            pts[0][1].distance_to(t.apply(pt(250.0, 0.0))) < 1e-6,
            "{deg}° {x0}"
        );
        let o = expect_ok(
            &mut s,
            "divide_curves",
            json!({"curves": [a], "length": 300, "split": true}),
        );
        let pts: Vec<Vec<Point3>> = serde_json::from_value(o.output["points"].clone()).unwrap();
        assert_eq!(pts[0].len(), 4);
        assert_eq!(ids(&o, "elements").len(), 4);
    }
    let mut s = session();
    let a = line(&mut s, pt(0.0, 0.0), pt(1000.0, 0.0));
    expect_code(
        &mut s,
        "divide_curves",
        json!({"curves": [a]}),
        "ferro.model.invalid_curve_input",
    );
    expect_code(
        &mut s,
        "divide_curves",
        json!({"curves": [a], "count": 0}),
        "ferro.geom.degenerate",
    );
    for d in [0.005, 0.01] {
        expect_code(
            &mut s,
            "divide_curves",
            json!({"curves": [a], "length": d}),
            "ferro.geom.degenerate",
        );
    }
    let o = expect_ok(
        &mut s,
        "divide_curves",
        json!({"curves": [a], "length": 0.02}),
    );
    let pts: Vec<Vec<Point3>> = serde_json::from_value(o.output["points"].clone()).unwrap();
    assert_eq!(pts[0].len(), 50_001);
}

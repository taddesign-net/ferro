//! Model curve commands and the `drive` relationship (ADR 0014 §4, §6.3,
//! §7; M7-7.11.6): basic, degenerate and tolerance-edge inputs, wrong and
//! missing ids, bad JSON, rollback, undo / redo, hosts, pins, and walls
//! following, losing or keeping their driving curve.

use super::scenario_common_tests::*;
use super::*;
use crate::geom::Curve;
use crate::math::Point3;
use crate::model::{
    keys, Category, ElementBody, ElementId, ModelCurve, ParamValue, RelationshipKind,
};
use serde_json::{json, Value};

fn seg(a: [f64; 3], b: [f64; 3]) -> Value {
    json!({"start": p(a[0], a[1], a[2]), "end": p(b[0], b[1], b[2])})
}

fn curve_of(s: &Session, id: ElementId) -> ModelCurve {
    match &s.doc().get(id).expect("exists").body {
        ElementBody::ModelCurve(m) => m.clone(),
        _ => panic!("{id} is not a model curve"),
    }
}

fn wall_curve(s: &Session, id: ElementId) -> Curve {
    s.doc()
        .get(id)
        .and_then(|e| e.as_wall())
        .map(|w| w.curve.clone())
        .expect("a wall")
}

fn drives(s: &Session) -> usize {
    s.doc()
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Drive)
        .count()
}

fn line_curve(s: &mut Session, a: [f64; 3], b: [f64; 3]) -> ElementId {
    id(&expect_ok(
        s,
        "create_model_curve",
        json!({"curves": [seg(a, b)]}),
    ))
}

fn wall(s: &mut Session, a: [f64; 3], b: [f64; 3]) -> ElementId {
    id(&expect_ok(
        s,
        "create_wall",
        json!({"start": p(a[0], a[1], a[2]), "end": p(b[0], b[1], b[2])}),
    ))
}

#[test]
fn create_a_chain_of_a_line_and_an_arc_with_its_exact_length() {
    let mut s = session();
    let o = expect_ok(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg([0.0, 0.0, 0.0], [3000.0, 0.0, 0.0]),
                          {"start": p(3000.0, 0.0, 0.0), "mid": p(4000.0, 1000.0, 0.0), "end": p(3000.0, 2000.0, 0.0)}],
               "name": "Kerb"}),
    );
    let mc = id(&o);
    let e = s.doc().get(mc).expect("created");
    assert_eq!(e.category, Category::ModelLines);
    assert_eq!(e.body.kind(), "model_curve");
    let m = curve_of(&s, mc);
    let expected = 3000.0 + std::f64::consts::PI * 1000.0;
    assert!((m.length() - expected).abs() < 1e-6);
    assert!((o.output["length_mm"].as_f64().unwrap_or(0.0) - expected).abs() < 1e-6);
    match e.param(keys::LENGTH) {
        Some(ParamValue::Length(l)) => assert!((l.mm() - expected).abs() < 1e-6),
        other => panic!("length parameter: {other:?}"),
    }
}

#[test]
fn create_a_3d_polyline_closed_through_points() {
    let mut s = session();
    let mc = id(&expect_ok(
        &mut s,
        "create_model_curve",
        json!({"control_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 500.0), p(1000.0, 1000.0, 1000.0)],
               "degree": 1, "closed": true}),
    ));
    let m = curve_of(&s, mc);
    assert_eq!(m.curves().len(), 3);
    assert!(m.is_closed());
    // The z of the points is kept.
    assert!((m.curves()[1].start().z - 500.0).abs() < 1e-9);
}

#[test]
fn degenerate_inputs_fail_with_their_codes() {
    let mut s = session();
    let cases = [
        (json!({}), "ferro.model.invalid_curve_input"),
        (
            json!({"curves": [seg([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0])], "through_points": [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0)]}),
            "ferro.model.invalid_curve_input",
        ),
        (
            json!({"curves": [seg([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]), seg([1001.0, 0.0, 0.0], [2000.0, 0.0, 0.0])]}),
            "ferro.geom.loop_not_connected",
        ),
        (
            json!({"curves": [seg([0.0, 0.0, 0.0], [0.1, 0.0, 0.0])]}),
            "ferro.geom.short_curve",
        ),
        (
            json!({"curves": [{"start": p(0.0, 0.0, 0.0), "mid": p(500.0, 0.0, 0.0), "end": p(1000.0, 0.0, 0.0)}]}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"through_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(2000.0, 500.0, 0.0)]}),
            "ferro.model.nurbs_unsupported",
        ),
        (
            json!({"control_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "degree": 0}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"control_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "degree": 12}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"control_points": [p(0.0, 0.0, 0.0)], "degree": 1}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"control_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "degree": 1, "closed": true}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"curves": [seg([0.0, 0.0, 0.0], [2.0e7, 0.0, 0.0])]}),
            "ferro.geom.degenerate",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "create_model_curve", args, code);
    }
}

#[test]
fn joints_at_the_tolerance_edge() {
    let mut s = session();
    // 0.005 mm apart: one chain.
    expect_ok(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]), seg([1000.005, 0.0, 0.0], [2000.0, 0.0, 0.0])]}),
    );
    // 0.02 mm apart: a gap.
    expect_code(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]), seg([1000.02, 0.0, 0.0], [2000.0, 0.0, 0.0])]}),
        "ferro.geom.loop_not_connected",
    );
}

#[test]
fn wrong_and_missing_ids_fail_cleanly() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let w = wall(&mut s, [0.0, 5000.0, 0.0], [3000.0, 5000.0, 0.0]);
    let one = json!([seg([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0])]);
    expect_code(
        &mut s,
        "create_model_curve",
        json!({"curves": one, "host": w}),
        "ferro.model.not_a_form",
    );
    expect_code(
        &mut s,
        "create_model_curve",
        json!({"curves": one, "host": 9999}),
        "ferro.model.not_found",
    );
    expect_code(
        &mut s,
        "create_model_curve",
        json!({"curves": one, "level": bx}),
        "ferro.model.not_a_level",
    );
    expect_code(
        &mut s,
        "set_model_curve",
        json!({"model_curve": w, "reverse": true}),
        "ferro.model.not_a_model_curve",
    );
    expect_code(
        &mut s,
        "set_model_curve",
        json!({"model_curve": 9999, "reverse": true}),
        "ferro.model.not_found",
    );
}

#[test]
fn bad_json_is_rejected_before_running() {
    for args in [
        json!({"curves": "a line"}),
        json!({"curves": [{"start": p(0.0, 0.0, 0.0)}]}),
        json!({"through_points": [1, 2, 3]}),
        json!({"degree": "three", "control_points": []}),
    ] {
        assert!(
            AnyCommand::from_tool("create_model_curve", &args).is_err(),
            "{args}"
        );
    }
    assert!(AnyCommand::from_tool("set_model_curve", &json!({"reverse": true})).is_err());
}

#[test]
fn set_reshapes_and_reverses_with_exact_undo() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]);
    let before = snapshot(&s);
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "curves": [seg([0.0, 0.0, 0.0], [0.0, 2000.0, 300.0])]}),
    );
    assert!(
        (curve_of(&s, mc).length() - (2000.0_f64.powi(2) + 300.0_f64.powi(2)).sqrt()).abs() < 1e-6
    );
    let after = snapshot(&s);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
    s.redo().expect("redo");
    assert_eq!(snapshot(&s), after);
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "reverse": true}),
    );
    assert!(curve_of(&s, mc)
        .start()
        .is_almost_equal(Point3::new(0.0, 2000.0, 300.0)));
}

#[test]
fn move_rotate_and_mirror_carry_the_curve() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]);
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [mc], "vector": p(0.0, 0.0, 500.0)}),
    );
    assert!(curve_of(&s, mc)
        .start()
        .is_almost_equal(Point3::new(0.0, 0.0, 500.0)));
    expect_ok(
        &mut s,
        "rotate_elements",
        json!({"elements": [mc], "center": p(0.0, 0.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
    );
    assert!(curve_of(&s, mc)
        .end()
        .is_almost_equal(Point3::new(0.0, 1000.0, 500.0)));
    expect_ok(
        &mut s,
        "copy_elements",
        json!({"elements": [mc], "vector": p(5000.0, 0.0, 0.0)}),
    );
    assert_eq!(s.doc().by_category(Category::ModelLines).count(), 2);
}

#[test]
fn a_curve_drawn_in_a_form_goes_with_it() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let mc = id(&expect_ok(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg([0.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0])], "host": bx}),
    ));
    assert_eq!(s.doc().get(mc).and_then(|e| e.host_id), Some(bx));
    expect_ok(&mut s, "delete_elements", json!({"elements": [bx]}));
    assert!(s.doc().get(mc).is_none());
}

#[test]
fn a_driven_wall_follows_its_model_curve_in_the_same_step() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 700.0], [5000.0, 0.0, 700.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    // On the plan, z ignored.
    let c = wall_curve(&s, w);
    assert!(c.start().is_almost_equal(Point3::new(0.0, 0.0, 0.0)));
    assert!(c.end().is_almost_equal(Point3::new(5000.0, 0.0, 0.0)));
    // Editing the curve regenerates the wall in the same transaction.
    let journal = s.journal().len();
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "curves": [{"start": p(0.0, 0.0, 0.0), "mid": p(2500.0, 1000.0, 0.0), "end": p(5000.0, 0.0, 0.0)}]}),
    );
    assert_eq!(s.journal().len(), journal + 1);
    assert!(matches!(wall_curve(&s, w), Curve::Arc(_)));
    let length = match s.doc().get(w).and_then(|e| e.param(keys::LENGTH)) {
        Some(ParamValue::Length(l)) => l.mm(),
        _ => 0.0,
    };
    assert!((length - curve_of(&s, mc).length()).abs() < crate::math::tol::VERTEX_TOL);
    // One undo restores both.
    s.undo().expect("undo");
    assert!(matches!(wall_curve(&s, w), Curve::Line(_)));
}

#[test]
fn moving_curve_and_wall_together_keeps_the_drive() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    let o = expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [mc, w], "vector": p(0.0, 1000.0, 0.0)}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_eq!(drives(&s), 1);
    assert!(wall_curve(&s, w)
        .start()
        .is_almost_equal(Point3::new(0.0, 1000.0, 0.0)));
}

#[test]
fn editing_the_driven_wall_directly_removes_the_row_with_a_warning() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    let o = expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [w], "vector": p(0.0, 2000.0, 0.0)}),
    );
    assert!(o
        .warnings
        .iter()
        .any(|f| f.code == "ferro.model.drive_removed"));
    assert_eq!(drives(&s), 0);
    assert!(wall_curve(&s, w)
        .start()
        .is_almost_equal(Point3::new(0.0, 2000.0, 0.0)));
    // The curve no longer moves the wall.
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "reverse": true}),
    );
    assert!(wall_curve(&s, w)
        .start()
        .is_almost_equal(Point3::new(0.0, 2000.0, 0.0)));
}

#[test]
fn deleting_the_curve_keeps_the_wall_where_it_is() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    let before = wall_curve(&s, w);
    expect_ok(&mut s, "delete_elements", json!({"elements": [mc]}));
    assert_eq!(drives(&s), 0);
    assert_eq!(wall_curve(&s, w), before);
}

#[test]
fn drive_rows_are_validated() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let mc2 = line_curve(&mut s, [0.0, 1000.0, 0.0], [5000.0, 1000.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    let w2 = wall(&mut s, [0.0, 9000.0, 0.0], [2000.0, 9000.0, 0.0]);
    let bx = boxed(&mut s, [20_000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    for elements in [
        json!([w, mc]),
        json!([mc, bx]),
        json!([mc, mc2]),
        json!([w2, w]),
    ] {
        expect_code(
            &mut s,
            "create_relationship",
            json!({"kind": "drive", "elements": elements}),
            "ferro.model.invalid_relationship",
        );
    }
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    // One driving curve per element.
    expect_code(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc2, w]}),
        "ferro.model.invalid_relationship",
    );
    // One curve may drive several walls.
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w2]}),
    );
    assert_eq!(drives(&s), 2);
}

#[test]
fn a_chain_a_wall_cannot_follow_leaves_it_with_a_warning() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
    );
    let before = wall_curve(&s, w);
    let o = expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "control_points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(1000.0, 1000.0, 0.0)], "degree": 1}),
    );
    assert!(o
        .warnings
        .iter()
        .any(|f| f.code == "ferro.model.drive_unsupported"));
    assert_eq!(wall_curve(&s, w), before);
    assert_eq!(drives(&s), 1);
}

#[test]
fn a_drive_cannot_move_a_pinned_wall() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    let w = wall(&mut s, [0.0, 3000.0, 0.0], [2000.0, 3000.0, 0.0]);
    expect_ok(
        &mut s,
        "set_pinned",
        json!({"elements": [w], "pinned": true}),
    );
    expect_code(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [mc, w]}),
        "ferro.model.pinned",
    );
}

#[test]
fn a_pinned_model_curve_refuses_moves_not_reshapes() {
    let mut s = session();
    let mc = line_curve(&mut s, [0.0, 0.0, 0.0], [5000.0, 0.0, 0.0]);
    expect_ok(
        &mut s,
        "set_pinned",
        json!({"elements": [mc], "pinned": true}),
    );
    expect_code(
        &mut s,
        "move_elements",
        json!({"elements": [mc], "vector": p(100.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_ok(
        &mut s,
        "set_model_curve",
        json!({"model_curve": mc, "curves": [seg([0.0, 0.0, 0.0], [6000.0, 0.0, 0.0])]}),
    );
}

#[test]
fn mirror_reflects_lines_and_arcs() {
    let mut s = session();
    let mc = id(&expect_ok(
        &mut s,
        "create_model_curve",
        json!({"curves": [seg([1000.0, 0.0, 0.0], [3000.0, 0.0, 0.0]),
                          {"start": p(3000.0, 0.0, 0.0), "mid": p(4000.0, 1000.0, 0.0), "end": p(3000.0, 2000.0, 0.0)}]}),
    ));
    let before = curve_of(&s, mc);
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [mc], "axis": {"start": p(0.0, 0.0, 0.0), "end": p(0.0, 10.0, 0.0)}}),
    );
    let after = curve_of(&s, mc);
    let x = |q: Point3| Point3::new(-q.x, q.y, q.z);
    assert!(after.start().is_almost_equal(x(before.start())));
    assert!(after.end().is_almost_equal(x(before.end())));
    let mid = after.curves()[1].point_at(0.5);
    assert!(
        mid.is_almost_equal(x(before.curves()[1].point_at(0.5))),
        "{mid:?}"
    );
    assert!((after.length() - before.length()).abs() < 1e-6);
}

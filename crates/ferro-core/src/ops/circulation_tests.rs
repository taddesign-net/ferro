//! Stairs, railings and rooms (ADR 0015 §5): generators and commands,
//! basic, degenerate and tolerance-edge cases.

use super::scenario_common_tests::*;
use super::*;
use crate::model::room::room_bounds;
use crate::model::{keys, ElementBody, ElementId, ParamValue};
use serde_json::{json, Value};

fn levels(s: &mut Session) -> (ElementId, ElementId) {
    let l1 = id(&run(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let l2 = id(&run(
        s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    ));
    (l1, l2)
}

fn straight(x: f64, y: f64, len: f64) -> Value {
    json!({"start": p(x, y, 0.0), "end": p(x + len, y, 0.0), "width": 1200})
}

fn length_param(s: &Session, e: ElementId, k: &str) -> f64 {
    match s.doc().get(e).and_then(|x| x.param(k)) {
        Some(ParamValue::Length(l)) => l.mm(),
        other => panic!("{k}: {other:?}"),
    }
}

fn area(s: &Session, e: ElementId) -> f64 {
    match s.doc().get(e).and_then(|x| x.param(keys::AREA)) {
        Some(ParamValue::Area(a)) => *a,
        other => panic!("area: {other:?}"),
    }
}

fn warned(o: &Outcome, code: &str) -> bool {
    o.warnings.iter().any(|w| w.code == code)
}

/// The command's own element warned `code`.
fn warned_on(o: &Outcome, code: &str) -> bool {
    let e = id(o);
    o.warnings
        .iter()
        .any(|w| w.code == code && w.elements.contains(&e))
}

fn bbox(s: &Session, e: ElementId) -> crate::math::BoundingBox3 {
    geometry(s, e).bounding_box().expect("geometry")
}

// ------------------------------------------------------------------ stairs

#[test]
fn straight_stair_derives_risers_from_the_height() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let o = expect_ok(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1, "top_level": l2}),
    );
    assert_eq!(o.output["risers"], 17);
    let h = o.output["riser_height_mm"].as_f64().unwrap();
    assert!((h - 3000.0 / 17.0).abs() < 1e-9);
    assert!((o.output["runs"][0]["tread_mm"].as_f64().unwrap() - 280.0).abs() < 1e-9);
    assert!(!warned(&o, "ferro.stair.too_steep"));
    let st = id(&o);
    let b = geometry(&s, st);
    b.validate_solid().expect("one closed solid");
    let bb = b.bounding_box().unwrap();
    assert!(
        (bb.max.z - 3000.0 + h).abs() < 1e-6,
        "last tread one riser below L2"
    );
    assert!((bb.max.x - 4480.0).abs() < 1e-6 && (bb.min.y + 600.0).abs() < 1e-6);
    assert!((length_param(&s, st, keys::HEIGHT) - 3000.0).abs() < 1e-9);
    // A default stair type was made and assigned.
    let e = s.doc().get(st).unwrap();
    assert!(matches!(
        s.doc().get(e.type_id.unwrap()).unwrap().body,
        ElementBody::StairType(_)
    ));
    // n = 18 overrides the derived count.
    let o = expect_ok(&mut s, "set_stair", json!({"stair": st, "riser_count": 18}));
    assert_eq!(o.output["risers"], 18);
    // 0 derives it again.
    let o = expect_ok(&mut s, "set_stair", json!({"stair": st, "riser_count": 0}));
    assert_eq!(o.output["risers"], 17);
}

#[test]
fn stair_type_limits_warn_too_steep_at_the_tolerance_edge() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let ty = id(&run(
        &mut s,
        "create_stair_type",
        json!({"name": "Code", "max_riser": 180, "min_tread": 250}),
    ));
    // 20 risers: riser = height / 20; tread = 4750 / 19 = 250.
    for (height, steep) in [(3600.0, false), (3600.1, false), (3600.4, true)] {
        let o = expect_ok(
            &mut s,
            "create_stair",
            json!({"runs": [straight(0.0, 0.0, 4750.0)], "level": l1, "height": height,
                   "riser_count": 20, "stair_type": ty}),
        );
        assert_eq!(
            warned_on(&o, "ferro.stair.too_steep"),
            steep,
            "height {height}"
        );
    }
    // Treads: 250 - 0.005 is within tolerance, 250 - 0.02 is not.
    for (len, steep) in [(4750.0 - 19.0 * 0.005, false), (4750.0 - 19.0 * 0.02, true)] {
        let o = expect_ok(
            &mut s,
            "create_stair",
            json!({"runs": [straight(0.0, 5000.0, len)], "level": l1, "height": 3600,
                   "riser_count": 20, "stair_type": ty}),
        );
        assert_eq!(warned_on(&o, "ferro.stair.too_steep"), steep, "run {len}");
    }
}

#[test]
fn l_shaped_stair_gets_an_automatic_square_landing() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let o = expect_ok(
        &mut s,
        "create_stair",
        json!({"runs": [
                {"start": p(0.0, 0.0, 0.0), "end": p(2000.0, 0.0, 0.0), "width": 1200},
                {"start": p(2600.0, 600.0, 0.0), "end": p(2600.0, 2600.0, 0.0), "width": 1200}],
               "level": l1, "top_level": l2}),
    );
    assert_eq!(o.output["risers"], 17);
    let r0 = o.output["runs"][0]["risers"].as_u64().unwrap();
    let r1 = o.output["runs"][1]["risers"].as_u64().unwrap();
    assert_eq!(r0 + r1, 17);
    let st = id(&o);
    let e = s.doc().get(st).unwrap().clone();
    let ElementBody::Stair(stair) = &e.body else {
        panic!()
    };
    let lay = crate::model::stair::stair_layout(s.doc(), &e, stair).unwrap();
    let landing = lay.landings[0].clone().expect("a landing");
    let a = crate::geom::predicates::signed_area2(&landing.outline) * 0.5;
    assert!((a - 1200.0 * 1200.0).abs() < 1e-6, "{a}");
    assert!((landing.z - lay.runs[0].z_top).abs() < 1e-9);
    let parts = crate::model::stair::stair_parts(s.doc(), &e, &lay);
    assert_eq!(parts.len(), 3, "two flights and a landing");
    check_document(s.doc()).unwrap();
}

#[test]
fn spiral_and_stringer_stairs_regenerate_valid_bodies() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let o = expect_ok(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": p(2000.0, 0.0, 0.0), "mid": p(0.0, 2000.0, 0.0), "end": p(-2000.0, 0.0, 0.0), "width": 1000}],
               "level": l1, "top_level": l2}),
    );
    assert!(geometry(&s, id(&o)).face_count() > 0);
    let ty = id(&run(
        &mut s,
        "create_stair_type",
        json!({"name": "Steel", "stringer_width": 50, "stringer_depth": 300}),
    ));
    let o = expect_ok(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 10_000.0, 4480.0)], "level": l1, "top_level": l2, "stair_type": ty}),
    );
    let bb = bbox(&s, id(&o));
    assert!(
        bb.min.y < -600.0 + 10_000.0 - 50.0,
        "stringers outside the run"
    );
    check_document(s.doc()).unwrap();
}

#[test]
fn stair_failures_roll_back_with_codes() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let cases: Vec<(Value, &str)> = vec![
        (json!({"runs": [], "level": l1}), "ferro.stair.invalid_run"),
        (
            json!({"runs": [{"start": p(0.0, 0.0, 0.0), "end": p(0.3, 0.0, 0.0)}], "level": l1}),
            "ferro.geom.short_curve",
        ),
        (
            json!({"runs": [{"start": p(0.0, 0.0, 0.0), "end": p(3000.0, 0.0, 0.0), "width": 0.4}]}),
            "ferro.stair.invalid_run",
        ),
        (
            json!({"runs": [straight(0.0, 0.0, 3000.0)], "level": l2, "top_level": l1}),
            "ferro.stair.no_height",
        ),
        (
            json!({"runs": [straight(0.0, 0.0, 3000.0), straight(4000.0, 0.0, 3000.0)], "riser_count": 1}),
            "ferro.stair.too_few_risers",
        ),
        (
            json!({"runs": [straight(0.0, 0.0, 3000.0)], "landings": [{"type": "auto"}]}),
            "ferro.stair.invalid_run",
        ),
        (
            json!({"runs": [straight(0.0, 0.0, 3000.0)], "top_level": l1.0 + 1000}),
            "ferro.model.not_found",
        ),
        (
            json!({"runs": [straight(0.0, 0.0, 3000.0)], "stair_type": l1}),
            "ferro.model.wrong_type",
        ),
        // Two crossing runs with no headroom between them.
        (
            json!({"runs": [
                {"start": p(0.0, 0.0, 0.0), "end": p(3000.0, 0.0, 0.0)},
                {"start": p(1500.0, -1500.0, 0.0), "end": p(1500.0, 1500.0, 0.0)}]}),
            "ferro.stair.run_overlap",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "create_stair", args, code);
    }
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1}),
    ));
    expect_code(
        &mut s,
        "set_stair",
        json!({"stair": l1, "riser_count": 3}),
        "ferro.model.not_a_stair",
    );
    expect_code(
        &mut s,
        "set_stair",
        json!({"stair": st, "run": 5, "run_width": 900}),
        "ferro.stair.invalid_run",
    );
    expect_code(
        &mut s,
        "create_stair_type",
        json!({"name": "Bad", "max_riser": -1}),
        "ferro.model.invalid_parameter_value",
    );
    expect_ok(
        &mut s,
        "set_stair",
        json!({"stair": st, "run": 0, "run_width": 900}),
    );
    assert!(
        (bbox(&s, st).min.y + 450.0).abs() < 1e-6,
        "run width keyed by index"
    );
}

#[test]
fn stairs_follow_levels_moves_and_rotations_far_from_the_origin() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let o = 5_000_000.0;
    let st = id(&expect_ok(
        &mut s,
        "create_stair",
        json!({"runs": [straight(o, o, 4480.0)], "level": l1, "top_level": l2}),
    ));
    let v0 = geometry(&s, st).volume();
    expect_ok(
        &mut s,
        "rotate_elements",
        json!({"elements": [st], "center": p(o, o, 0.0), "angle": std::f64::consts::FRAC_PI_6}),
    );
    let v1 = geometry(&s, st).volume();
    assert!(
        (v1 - v0).abs() <= 1e-6 * v0,
        "rotation by 30° keeps the volume"
    );
    expect_ok(
        &mut s,
        "set_level_elevation",
        json!({"level": l2, "elevation": 3600}),
    );
    assert_eq!(
        expect_ok(&mut s, "set_stair", json!({"stair": st})).output["risers"],
        20
    );
    // Deleting the top level keeps the stair in place: its top becomes a
    // height.
    let out = expect_ok(&mut s, "delete_elements", json!({"elements": [l2]}));
    assert!(warned(&out, "ferro.model.reference_cleared"));
    assert!((length_param(&s, st, keys::HEIGHT) - 3600.0).abs() < 1e-9);
    assert_eq!(
        expect_ok(&mut s, "set_stair", json!({"stair": st})).output["risers"],
        20
    );
}

// ----------------------------------------------------------------- railings

#[test]
fn railing_on_a_stair_follows_it() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1, "top_level": l2}),
    ));
    let r = id(&expect_ok(
        &mut s,
        "create_railing",
        json!({"host": st, "side": "left"}),
    ));
    let before = bbox(&s, r);
    assert!(before.max.y > 500.0, "left side looking up +X is +Y");
    assert!(before.max.z > 3000.0, "rail above the last nosing");
    let len0 = length_param(&s, r, keys::LENGTH);
    expect_ok(
        &mut s,
        "set_stair",
        json!({"stair": st, "runs": [straight(0.0, 0.0, 5600.0)]}),
    );
    let after = bbox(&s, r);
    assert!(
        (after.max.x - before.max.x - 1120.0).abs() < 25.0,
        "follows the longer run"
    );
    assert!(length_param(&s, r, keys::LENGTH) > len0);
    // Moving the stair moves the railing; deleting it deletes the railing.
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [st], "vector": p(0.0, 1000.0, 0.0)}),
    );
    assert!((bbox(&s, r).max.y - after.max.y - 1000.0).abs() < 1e-6);
    expect_ok(&mut s, "delete_elements", json!({"elements": [st]}));
    assert!(s.doc().get(r).is_none());
}

#[test]
fn railing_on_an_l_stair_turns_across_the_landing() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [
                {"start": p(0.0, 0.0, 0.0), "end": p(2000.0, 0.0, 0.0), "width": 1200},
                {"start": p(2600.0, 600.0, 0.0), "end": p(2600.0, 2600.0, 0.0), "width": 1200}],
               "level": l1, "top_level": l2}),
    ));
    let r = id(&expect_ok(
        &mut s,
        "create_railing",
        json!({"host": st, "side": "right", "offset": 50}),
    ));
    let bb = bbox(&s, r);
    assert!(
        bb.max.x > 3100.0 && bb.min.y < -500.0,
        "outer corner of the landing"
    );
    check_document(s.doc()).unwrap();
}

#[test]
fn free_and_floor_railings() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let r = id(&expect_ok(
        &mut s,
        "create_railing",
        json!({"points": [p(0.0, 0.0, 0.0), p(4000.0, 0.0, 0.0), p(4000.0, 3000.0, 0.0)], "level": l1}),
    ));
    assert!((length_param(&s, r, keys::LENGTH) - 7000.0).abs() < 1e-9);
    assert!((length_param(&s, r, keys::HEIGHT) - 1000.0).abs() < 1e-9);
    assert!((bbox(&s, r).max.z - 1000.0).abs() < 1e-6);
    let fl = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x":0,"y":10000},{"x":5000,"y":10000},{"x":5000,"y":14000},{"x":0,"y":14000}], "level": l1}),
    ));
    let fr = id(&expect_ok(
        &mut s,
        "create_railing",
        json!({"host": fl, "offset": 100}),
    ));
    assert!((length_param(&s, fr, keys::LENGTH) - 2.0 * (4800.0 + 3800.0)).abs() < 1e-6);
    // Detach: its own path again.
    expect_ok(
        &mut s,
        "set_railing",
        json!({"railing": fr, "points": [p(0.0, 20_000.0, 0.0), p(1000.0, 20_000.0, 0.0)]}),
    );
    assert!(s.doc().get(fr).unwrap().host_id.is_none());
    for (args, code) in [
        (
            json!({"points": [p(0.0, 0.0, 0.0)]}),
            "ferro.railing.too_short",
        ),
        (
            json!({"points": [p(0.0, 0.0, 0.0), p(0.3, 0.0, 0.0)]}),
            "ferro.geom.short_curve",
        ),
        (json!({"host": l1}), "ferro.railing.no_host"),
        (
            json!({"host": fl, "points": [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0)]}),
            "ferro.model.invalid_location",
        ),
    ] {
        expect_code(&mut s, "create_railing", args, code);
    }
    expect_code(
        &mut s,
        "set_railing",
        json!({"railing": l1}),
        "ferro.model.not_a_railing",
    );
    expect_code(
        &mut s,
        "create_railing_type",
        json!({"name": "Low", "height": 30}),
        "ferro.model.invalid_parameter_value",
    );
}

// -------------------------------------------------------------------- rooms

/// Walls around a 6 × 4 m rectangle (centre lines), the long ones running
/// past the east wall; returns the east wall.
fn box_walls(s: &mut Session, l1: ElementId) -> ElementId {
    for (a, b) in [
        ((0.0, 0.0), (10_000.0, 0.0)),
        ((0.0, 4000.0), (10_000.0, 4000.0)),
        ((0.0, 0.0), (0.0, 4000.0)),
    ] {
        run(
            s,
            "create_wall",
            json!({"start": p(a.0, a.1, 0.0), "end": p(b.0, b.1, 0.0), "level": l1, "height": 3000}),
        );
    }
    id(&run(
        s,
        "create_wall",
        json!({"start": p(6000.0, 0.0, 0.0), "end": p(6000.0, 4000.0, 0.0), "level": l1, "height": 3000}),
    ))
}

#[test]
fn room_area_follows_its_walls() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let east = box_walls(&mut s, l1);
    let o = expect_ok(
        &mut s,
        "create_room",
        json!({"point": p(3000.0, 2000.0, 0.0), "level": l1, "name": "Living", "number": "101"}),
    );
    assert_eq!(o.output["enclosed"], true);
    let room = id(&o);
    let a = area(&s, room);
    assert!((a - 5800.0 * 3800.0).abs() < 1e-3, "{a}");
    match s.doc().get(room).and_then(|e| e.param(keys::VOLUME)) {
        Some(ParamValue::Volume(v)) => assert!((v - a * 3000.0).abs() < 1.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(room_bounds(s.doc(), room).len(), 4);
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [east], "vector": p(1000.0, 0.0, 0.0)}),
    );
    assert!((area(&s, room) - 6800.0 * 3800.0).abs() < 1e-3);
    // A wall that stops bounding rooms opens the region.
    let o = expect_ok(
        &mut s,
        "set_parameter",
        json!({"element": east, "key": "ferro.element.room_bounding", "value": {"type": "bool", "value": false}}),
    );
    assert!(warned(&o, "ferro.room.not_enclosed"));
    assert_eq!(area(&s, room), 0.0);
}

#[test]
fn open_and_redundant_rooms_warn() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let o = expect_ok(
        &mut s,
        "create_room",
        json!({"point": p(0.0, 0.0, 0.0), "level": l1}),
    );
    assert_eq!(o.output["enclosed"], false);
    assert!(warned(&o, "ferro.room.not_enclosed"));
    box_walls(&mut s, l1);
    let a = id(&run(
        &mut s,
        "create_room",
        json!({"point": p(3000.0, 2000.0, 0.0), "level": l1}),
    ));
    let o = expect_ok(
        &mut s,
        "create_room",
        json!({"point": p(1000.0, 1000.0, 0.0), "level": l1}),
    );
    assert!(warned(&o, "ferro.room.redundant"));
    assert!(area(&s, a) > 0.0);
    assert_eq!(area(&s, id(&o)), 0.0);
    expect_code(
        &mut s,
        "set_room",
        json!({"room": l1, "number": "1"}),
        "ferro.model.not_a_room",
    );
    // Moving the point to the other region (east of the east wall).
    let o = expect_ok(
        &mut s,
        "set_room",
        json!({"room": id(&o), "point": p(8000.0, 2000.0, 0.0)}),
    );
    assert!(warned(&o, "ferro.room.not_enclosed"));
}

#[test]
fn separation_lines_close_rooms_within_vertex_tolerance() {
    for (gap, enclosed) in [(0.005, true), (0.01, true), (0.02, false)] {
        let mut s = session();
        let (l1, _) = levels(&mut s);
        let o = expect_ok(
            &mut s,
            "create_room_separation_lines",
            json!({"points": [p(0.0, gap, 0.0), p(0.0, 3000.0, 0.0), p(5000.0, 3000.0, 0.0), p(5000.0, 0.0, 0.0), p(0.0, 0.0, 0.0)], "level": l1}),
        );
        assert_eq!(o.output["elements"].as_array().unwrap().len(), 4);
        let o = expect_ok(
            &mut s,
            "create_room",
            json!({"point": p(2500.0, 1500.0, 0.0), "level": l1}),
        );
        assert_eq!(o.output["enclosed"], enclosed, "gap {gap}");
        if enclosed {
            assert!((area(&s, id(&o)) - 15_000_000.0).abs() < 50.0);
        }
    }
    let mut s = session();
    let (l1, _) = levels(&mut s);
    expect_code(
        &mut s,
        "create_room_separation_lines",
        json!({"points": [p(0.0, 0.0, 0.0)], "level": l1}),
        "ferro.geom.degenerate",
    );
    expect_code(
        &mut s,
        "create_room_separation_lines",
        json!({"points": [p(0.0, 0.0, 0.0), p(0.3, 0.0, 0.0)], "level": l1}),
        "ferro.geom.short_curve",
    );
}

#[test]
fn columns_are_islands_of_a_room() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    box_walls(&mut s, l1);
    let col = boxed(&mut s, [2000.0, 1500.0, 0.0], 400.0, 400.0, 3000.0);
    run(
        &mut s,
        "set_category",
        json!({"element": col, "category": "columns"}),
    );
    let room = id(&expect_ok(
        &mut s,
        "create_room",
        json!({"point": p(4000.0, 2000.0, 0.0), "level": l1}),
    ));
    assert!((area(&s, room) - (5800.0 * 3800.0 - 400.0 * 400.0)).abs() < 1e-3);
    assert!(room_bounds(s.doc(), room).contains(&col));
    check_document(s.doc()).unwrap();
}

#[test]
fn circulation_commands_undo_and_redo_exactly() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let before = snapshot(&s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1, "top_level": l2}),
    ));
    run(&mut s, "create_railing", json!({"host": st}));
    box_walls(&mut s, l1);
    run(
        &mut s,
        "create_room",
        json!({"point": p(3000.0, 2000.0, 0.0), "level": l1}),
    );
    let after = snapshot(&s);
    while s.can_undo() && snapshot(&s) != before {
        s.undo().unwrap();
    }
    assert_eq!(snapshot(&s), before);
    while s.can_redo() {
        s.redo().unwrap();
    }
    assert_eq!(snapshot(&s), after);
}

// ------------------------------------------------- type editing (ADR 0018)

#[test]
fn set_stair_type_edits_in_place_and_the_stair_follows() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1, "top_level": l2}),
    ));
    let ty = s.doc().get(st).and_then(|e| e.type_id).unwrap();
    let uid = s.doc().get(ty).unwrap().uid;
    let before = snapshot(&s);
    let vol = |s: &Session| match s.doc().get(st).and_then(|x| x.param(keys::VOLUME)) {
        Some(ParamValue::Volume(v)) => *v,
        other => panic!("volume: {other:?}"),
    };
    let v0 = vol(&s);
    // Basic: a thicker waist regenerates the stair deeper.
    let o = expect_ok(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "name": "Steep check", "max_riser": 170, "run_thickness": 400}),
    );
    assert_eq!(o.output["instances"], 1);
    assert!(vol(&s) > v0 * 1.2, "the stair follows its type");
    let ElementBody::StairType(t) = &s.doc().get(ty).unwrap().body else {
        panic!("stair type")
    };
    assert_eq!(t.max_riser.mm(), 170.0);
    let t = s.doc().get(ty).unwrap();
    assert_eq!((t.uid, t.name.as_deref()), (uid, Some("Steep check")));
    // Stringers: both sizes on a monolithic type, then one at a time,
    // then removed.
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "stringer_width": 50}),
        "ferro.model.invalid_parameter_value",
    );
    expect_ok(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "stringer_width": 50, "stringer_depth": 250}),
    );
    expect_ok(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "stringer_depth": 300}),
    );
    let ElementBody::StairType(t) = &s.doc().get(ty).unwrap().body else {
        panic!("stair type")
    };
    let sg = t.stringer.clone().unwrap();
    assert_eq!((sg.width.mm(), sg.depth.mm()), (50.0, 300.0));
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "monolithic": true, "stringer_depth": 300}),
        "ferro.model.invalid_parameter_value",
    );
    expect_ok(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "monolithic": true}),
    );
    // Degenerate: wrong kind, empty name, duplicate name, tiny riser,
    // material that is not one.
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": st, "max_riser": 170}),
        "ferro.model.wrong_type",
    );
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "name": "  "}),
        "ferro.model.invalid_name",
    );
    run(&mut s, "create_stair_type", json!({"name": "Other"}));
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "name": "Other"}),
        "ferro.model.duplicate_name",
    );
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "max_riser": 0.4}),
        "ferro.model.invalid_parameter_value",
    );
    expect_code(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "material": l1}),
        "ferro.model.not_a_material",
    );
    // Tolerance edge: a tread depth at the short-curve tolerance is allowed.
    expect_ok(
        &mut s,
        "set_stair_type",
        json!({"stair_type": ty, "tread_depth": crate::math::tol::SHORT_CURVE_TOL}),
    );
    while s.can_undo() && snapshot(&s) != before {
        s.undo().unwrap();
    }
    assert_eq!(snapshot(&s), before);
}

#[test]
fn set_railing_type_edits_in_place_and_the_railing_follows() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [straight(0.0, 0.0, 4480.0)], "level": l1, "top_level": l2}),
    ));
    let r = id(&run(&mut s, "create_railing", json!({"host": st})));
    let ty = s.doc().get(r).and_then(|e| e.type_id).unwrap();
    let z0 = bbox(&s, r).max.z;
    let before = snapshot(&s);
    let o = expect_ok(
        &mut s,
        "set_railing_type",
        json!({"railing_type": ty, "name": "Tall", "height": 1200}),
    );
    assert_eq!(o.output["instances"], 1);
    assert!(
        (bbox(&s, r).max.z - z0 - 200.0).abs() < 1e-6,
        "rail 200 higher"
    );
    // Tolerance edge: a spacing a hair under the baluster width is refused
    // (spacing equal to the width would make touching balusters).
    expect_ok(
        &mut s,
        "set_railing_type",
        json!({"railing_type": ty, "baluster_width": 40, "baluster_spacing": 100}),
    );
    expect_code(
        &mut s,
        "set_railing_type",
        json!({"railing_type": ty, "baluster_spacing": 39.99}),
        "ferro.model.invalid_parameter_value",
    );
    // Degenerate: a top rail taller than the railing, wrong kind, missing.
    expect_code(
        &mut s,
        "set_railing_type",
        json!({"railing_type": ty, "height": 40}),
        "ferro.model.invalid_parameter_value",
    );
    expect_code(
        &mut s,
        "set_railing_type",
        json!({"railing_type": r, "height": 900}),
        "ferro.model.wrong_type",
    );
    expect_code(
        &mut s,
        "set_railing_type",
        json!({"railing_type": 999_999, "height": 900}),
        "ferro.model.not_found",
    );
    let after = snapshot(&s);
    while s.can_undo() && snapshot(&s) != before {
        s.undo().unwrap();
    }
    assert_eq!(snapshot(&s), before);
    while s.can_redo() {
        s.redo().unwrap();
    }
    assert_eq!(snapshot(&s), after);
    let _ = l1;
}

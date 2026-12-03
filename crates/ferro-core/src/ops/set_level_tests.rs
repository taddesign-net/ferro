//! `level` on the `set_*` commands of level-hosted elements (M7-23.7): the
//! element moves to the new level with its offsets kept (Revit Base
//! Constraint / Level), in one undo step.

use super::scenario_common_tests::*;
use super::*;
use crate::math::tol;
use crate::model::ElementId;
use serde_json::{json, Value};

/// Levels at 0, 3000 and 6000 mm.
fn levels(s: &mut Session) -> [ElementId; 3] {
    [0, 3000, 6000].map(|z| {
        id(&run(
            s,
            "create_level",
            json!({"name": format!("L{z}"), "elevation": z}),
        ))
    })
}

fn min_z(s: &Session, e: ElementId) -> f64 {
    geometry(s, e).bounding_box().expect("geometry").min.z
}

fn max_z(s: &Session, e: ElementId) -> f64 {
    geometry(s, e).bounding_box().expect("geometry").max.z
}

fn rect(x: f64) -> Value {
    json!([{"x": x, "y": 0}, {"x": x + 4000.0, "y": 0}, {"x": x + 4000.0, "y": 3000}, {"x": x, "y": 3000}])
}

#[test]
fn set_level_moves_a_wall_up_by_the_level_difference_keeping_its_base_offset() {
    let mut s = session();
    let [l1, l2, _] = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(5000.0, 0.0, 0.0), "level": l1,
               "base_offset": 200, "height": 2500}),
    ));
    let before = snapshot(&s);
    let (z0, z1) = (min_z(&s, w), max_z(&s, w));
    assert!(tol::eq_len(z0, 200.0), "{z0}");
    run(&mut s, "set_wall", json!({"wall": w, "level": l2}));
    let e = s.doc().get(w).expect("wall");
    assert_eq!(e.level_id, Some(l2));
    assert!(tol::eq_len(min_z(&s, w), z0 + 3000.0), "{}", min_z(&s, w));
    assert!(tol::eq_len(max_z(&s, w), z1 + 3000.0), "{}", max_z(&s, w));
    let w_body = e.as_wall().expect("wall body");
    assert!(tol::eq_len(w_body.base_offset.mm(), 200.0));
    assert_eq!(s.undo_name(), Some("set_wall"));
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn set_level_with_other_fields_applies_both_in_one_step() {
    let mut s = session();
    let [l1, l2, _] = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(5000.0, 0.0, 0.0), "level": l1, "height": 2500}),
    ));
    let depth = s.undo_depth();
    run(
        &mut s,
        "set_wall",
        json!({"wall": w, "level": l2, "base_offset": 100}),
    );
    assert!(tol::eq_len(min_z(&s, w), 3100.0), "{}", min_z(&s, w));
    assert_eq!(s.undo_depth(), depth + 1);
}

#[test]
fn set_level_moves_every_level_hosted_element_with_its_offsets() {
    let mut s = session();
    let [l1, l2, l3] = levels(&mut s);
    let make = |s: &mut Session, tool: &str, args: Value| id(&run(s, tool, args));
    let cases: Vec<(&str, &str, ElementId)> = vec![
        (
            "set_column",
            "column",
            make(
                &mut s,
                "create_column",
                json!({"location": p(0.0, 0.0, 0.0), "level": l1, "base_offset": 150, "height": 2800}),
            ),
        ),
        (
            "set_floor",
            "floor",
            make(
                &mut s,
                "create_floor",
                json!({"points": rect(10_000.0), "level": l1, "offset": 50}),
            ),
        ),
        (
            "set_roof",
            "roof",
            make(
                &mut s,
                "create_roof",
                json!({"points": rect(20_000.0), "level": l1, "base_offset": 400, "slope": 0.5}),
            ),
        ),
        (
            "set_ceiling",
            "ceiling",
            make(
                &mut s,
                "create_ceiling",
                json!({"points": rect(30_000.0), "level": l1, "offset": 2700}),
            ),
        ),
        (
            "set_beam",
            "beam",
            make(
                &mut s,
                "create_beam",
                json!({"start": p(40_000.0, 0.0, 0.0), "end": p(45_000.0, 0.0, 0.0), "level": l1}),
            ),
        ),
        (
            "set_foundation",
            "foundation",
            make(
                &mut s,
                "create_foundation",
                json!({"kind": "isolated", "location": p(50_000.0, 0.0, 0.0), "level": l1, "offset": -100}),
            ),
        ),
        (
            "set_railing",
            "railing",
            make(
                &mut s,
                "create_railing",
                json!({"points": [p(60_000.0, 0.0, 0.0), p(64_000.0, 0.0, 0.0)], "level": l1}),
            ),
        ),
    ];
    for (tool, key, e) in cases {
        let before = snapshot(&s);
        let (z0, z1) = (min_z(&s, e), max_z(&s, e));
        let o = run(&mut s, tool, json!({key: e, "level": l2}));
        assert!(o.warnings.is_empty(), "{tool}: {:?}", o.warnings);
        assert_eq!(
            s.doc().get(e).expect("element").level_id,
            Some(l2),
            "{tool}"
        );
        assert!(
            tol::eq_len(min_z(&s, e), z0 + 3000.0),
            "{tool}: {z0} -> {}",
            min_z(&s, e)
        );
        assert!(
            tol::eq_len(max_z(&s, e), z1 + 3000.0),
            "{tool}: {z1} -> {}",
            max_z(&s, e)
        );
        s.undo().expect("undo");
        assert_eq!(snapshot(&s), before, "{tool}: undo");
    }

    // A stair keeps its top level: its base moves up, its top stays.
    let st = make(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": p(70_000.0, 0.0, 0.0), "end": p(79_000.0, 0.0, 0.0), "width": 1200}],
               "level": l1, "top_level": l3}),
    );
    let top = max_z(&s, st);
    run(&mut s, "set_stair", json!({"stair": st, "level": l2}));
    assert_eq!(s.doc().get(st).expect("stair").level_id, Some(l2));
    assert!(tol::eq_len(min_z(&s, st), 3000.0), "{}", min_z(&s, st));
    assert!(tol::eq_len(max_z(&s, st), top), "{}", max_z(&s, st));

    // A room changes level (its boundary is found on the new level).
    let room = make(
        &mut s,
        "create_room",
        json!({"point": p(90_000.0, 0.0, 0.0), "level": l1}),
    );
    run(&mut s, "set_room", json!({"room": room, "level": l2}));
    assert_eq!(s.doc().get(room).expect("room").level_id, Some(l2));
}

#[test]
fn set_level_refuses_unknown_non_level_and_hosted_targets_changing_nothing() {
    let mut s = session();
    let [l1, _, _] = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(5000.0, 0.0, 0.0), "level": l1, "height": 2500}),
    ));
    let wall_foundation = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "wall", "wall": w}),
    ));
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": rect(10_000.0), "level": l1}),
    ));
    let cases = [
        (
            "set_wall",
            json!({"wall": w, "level": 9999}),
            "ferro.model.not_found",
        ),
        (
            "set_wall",
            json!({"wall": w, "level": floor}),
            "ferro.model.not_a_level",
        ),
        (
            "set_floor",
            json!({"floor": floor, "level": w}),
            "ferro.model.not_a_level",
        ),
        (
            "set_foundation",
            json!({"foundation": wall_foundation, "level": l1}),
            "ferro.model.level_from_host",
        ),
    ];
    for (tool, args, code) in cases {
        let before = snapshot(&s);
        let f = try_run(&mut s, tool, args.clone()).unwrap_err();
        assert_eq!(f[0].code, code, "{tool} {args}");
        assert_eq!(snapshot(&s), before, "{tool} {args}");
    }
}

#[test]
fn set_level_is_optional_and_round_trips() {
    let c = AnyCommand::from_tool("set_wall", &json!({"wall": 7})).expect("args");
    let v = serde_json::to_value(&c).expect("json");
    assert!(v.get("level").is_none(), "{v}");
    let c = AnyCommand::from_tool("set_column", &json!({"column": 7, "level": 3})).expect("args");
    assert_eq!(serde_json::to_value(&c).expect("json")["level"], json!(3));
}

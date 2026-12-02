//! Reference lines and reference points (ADR 0003 §1) through the tool
//! path: create, move, erase, undo, degenerate and extent cases, serde.
//! The every-command checks (undo / redo, pins, ids) are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::math::{Point3, Vec3};
use crate::model::{Category, ElementBody, ElementId, ReferenceLine};
use serde_json::json;

fn line(s: &Session, e: ElementId) -> ReferenceLine {
    match &s.doc().get(e).expect("element").body {
        ElementBody::ReferenceLine(l) => l.clone(),
        b => panic!("not a reference line: {}", b.kind()),
    }
}

fn point(s: &Session, e: ElementId) -> Point3 {
    match &s.doc().get(e).expect("element").body {
        ElementBody::ReferencePoint(r) => r.point,
        b => panic!("not a reference point: {}", b.kind()),
    }
}

#[test]
fn reference_line_from_origin_and_direction_or_two_points() {
    let mut s = session();
    let a = id(&run(
        &mut s,
        "create_reference_line",
        json!({"origin": p(1000.0, 0.0, 0.0), "direction": {"x": 0, "y": 2, "z": 0}, "name": "Guide A"}),
    ));
    let e = s.doc().get(a).unwrap();
    assert_eq!(e.category, Category::ReferencePlanes);
    assert_eq!(e.name.as_deref(), Some("Guide A"));
    assert_eq!(e.geometry_source(), None, "no body");
    assert!(line(&s, a).direction.is_almost_equal(Vec3::Y));
    let b = id(&run(
        &mut s,
        "create_reference_line",
        json!({"points": [p(0.0, 0.0, 0.0), p(3000.0, 3000.0, 0.0)]}),
    ));
    let l = line(&s, b);
    assert!(l.origin.is_almost_equal(Point3::ORIGIN));
    let d = std::f64::consts::FRAC_1_SQRT_2;
    assert!(l.direction.is_almost_equal(Vec3::new(d, d, 0.0)));
}

#[test]
fn reference_point_is_created_moved_and_erased() {
    let mut s = session();
    let r = id(&run(
        &mut s,
        "create_reference_point",
        json!({"point": p(500.0, 600.0, 700.0)}),
    ));
    assert_eq!(s.doc().get(r).unwrap().category, Category::ReferencePlanes);
    assert!(point(&s, r).is_almost_equal(Point3::new(500.0, 600.0, 700.0)));
    run(
        &mut s,
        "move_elements",
        json!({"elements": [r], "vector": {"x": 100, "y": 0, "z": -700}}),
    );
    assert!(point(&s, r).is_almost_equal(Point3::new(600.0, 600.0, 0.0)));
    run(&mut s, "delete_elements", json!({"elements": [r]}));
    assert!(s.doc().get(r).is_none());
    s.undo().expect("undo delete");
    assert!(point(&s, r).is_almost_equal(Point3::new(600.0, 600.0, 0.0)));
    s.undo().expect("undo move");
    assert!(point(&s, r).is_almost_equal(Point3::new(500.0, 600.0, 700.0)));
    s.undo().expect("undo create");
    assert!(s.doc().get(r).is_none());
}

#[test]
fn reference_line_moves_rotates_and_undoes_exactly() {
    let mut s = session();
    let a = id(&run(
        &mut s,
        "create_reference_line",
        json!({"origin": p(1000.0, 0.0, 0.0), "direction": {"x": 1, "y": 0, "z": 0}}),
    ));
    let before = snapshot(&s);
    run(
        &mut s,
        "move_elements",
        json!({"elements": [a], "vector": {"x": 0, "y": 500, "z": 0}}),
    );
    assert!(line(&s, a)
        .origin
        .is_almost_equal(Point3::new(1000.0, 500.0, 0.0)));
    run(
        &mut s,
        "rotate_elements",
        json!({"elements": [a], "center": p(0.0, 0.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
    );
    let l = line(&s, a);
    assert!(l.direction.is_almost_equal(Vec3::Y), "{l:?}");
    assert!(
        l.origin.is_almost_equal(Point3::new(-500.0, 1000.0, 0.0)),
        "{l:?}"
    );
    s.undo().expect("undo rotate");
    s.undo().expect("undo move");
    assert_eq!(snapshot(&s), before);
    s.redo().expect("redo move");
    assert!(line(&s, a)
        .origin
        .is_almost_equal(Point3::new(1000.0, 500.0, 0.0)));
}

#[test]
fn degenerate_and_bad_reference_lines_are_refused() {
    let mut s = session();
    let cases = [
        (
            json!({"origin": p(0.0, 0.0, 0.0), "direction": {"x": 0, "y": 0, "z": 0}}),
            "ferro.geom.degenerate",
        ),
        (
            // Two points closer than the vertex tolerance.
            json!({"points": [p(0.0, 0.0, 0.0), p(0.0005, 0.0, 0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"points": [p(0.0, 0.0, 0.0)]}),
            "ferro.model.invalid_location",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0)}),
            "ferro.model.invalid_location",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0), "direction": {"x": 1, "y": 0, "z": 0},
                   "points": [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0)]}),
            "ferro.model.invalid_location",
        ),
        (
            json!({"origin": p(10_001_000.0, 0.0, 0.0), "direction": {"x": 1, "y": 0, "z": 0}}),
            "ferro.model.out_of_extent",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "create_reference_line", args, code);
    }
    expect_code(
        &mut s,
        "create_reference_point",
        json!({"point": p(0.0, -10_000_001.0, 0.0)}),
        "ferro.model.out_of_extent",
    );
    expect_code(
        &mut s,
        "create_reference_point",
        json!({"point": null}),
        "ferro.model.invalid_location",
    );
    expect_code(
        &mut s,
        "create_reference_point",
        json!({}),
        "ferro.model.invalid_location",
    );
    assert!(s.doc().is_empty(), "nothing created");
}

#[test]
fn reference_line_and_point_work_5_km_from_the_origin() {
    let mut s = session();
    let far = 5_000_000.0;
    let a = id(&run(
        &mut s,
        "create_reference_line",
        json!({"points": [p(far, far, 0.0), p(far + 1.0, far, 0.0)]}),
    ));
    let l = line(&s, a);
    assert!(l.direction.is_almost_equal(Vec3::X));
    assert!(l.origin.is_almost_equal(Point3::new(far, far, 0.0)));
    let r = id(&run(
        &mut s,
        "create_reference_point",
        json!({"point": p(far, -far, 3000.0)}),
    ));
    run(
        &mut s,
        "move_elements",
        json!({"elements": [a, r], "vector": {"x": 0.5, "y": 0, "z": 0}}),
    );
    assert!(point(&s, r).is_almost_equal(Point3::new(far + 0.5, -far, 3000.0)));
    // A line far out still finds the closest point exactly.
    let q = line(&s, a).closest_point(Point3::new(far + 123.0, far + 7.0, 0.0));
    assert!(q.is_almost_equal(Point3::new(far + 123.0, far, 0.0)));
}

#[test]
fn reference_bodies_round_trip_and_old_bodies_still_load() {
    let mut s = session();
    let a = id(&run(
        &mut s,
        "create_reference_line",
        json!({"origin": p(0.0, 0.0, 0.0), "direction": {"x": 0, "y": 0, "z": 1}}),
    ));
    let r = id(&run(
        &mut s,
        "create_reference_point",
        json!({"point": p(1.0, 2.0, 3.0)}),
    ));
    for e in [a, r] {
        let body = &s.doc().get(e).unwrap().body;
        let text = serde_json::to_string(body).unwrap();
        assert!(
            text.contains(&format!(r#""kind":"{}""#, body.kind())),
            "{text}"
        );
        let back: ElementBody = serde_json::from_str(&text).unwrap();
        assert_eq!(&back, body);
    }
    // A body written before reference lines existed still reads.
    let old: ElementBody = serde_json::from_str(
        r#"{"kind":"reference_plane","origin":{"x":0,"y":0,"z":0},"normal":{"x":0,"y":1,"z":0},
            "x_dir":{"x":1,"y":0,"z":0},"half_size":{"u":2500,"v":2500}}"#,
    )
    .unwrap();
    assert_eq!(old.kind(), "reference_plane");
}

#[test]
fn reference_line_and_point_mirror_and_copy() {
    let mut s = session();
    let a = id(&run(
        &mut s,
        "create_reference_line",
        json!({"points": [p(1000.0, 0.0, 0.0), p(2000.0, 1000.0, 0.0)]}),
    ));
    let r = id(&run(
        &mut s,
        "create_reference_point",
        json!({"point": p(1000.0, 500.0, 200.0)}),
    ));
    // Mirror across the plan axis x = 0.
    run(
        &mut s,
        "mirror_elements",
        json!({"elements": [a, r], "axis": {"start": p(0.0, 0.0, 0.0), "end": p(0.0, 1.0, 0.0)}}),
    );
    let l = line(&s, a);
    assert!(
        l.origin.is_almost_equal(Point3::new(-1000.0, 0.0, 0.0)),
        "{l:?}"
    );
    let d = std::f64::consts::FRAC_1_SQRT_2;
    assert!(l.direction.is_almost_equal(Vec3::new(-d, d, 0.0)), "{l:?}");
    assert!(point(&s, r).is_almost_equal(Point3::new(-1000.0, 500.0, 200.0)));
    let o = run(
        &mut s,
        "copy_elements",
        json!({"elements": [r], "vector": p(0.0, 0.0, 100.0)}),
    );
    let copies: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    assert_eq!(copies.len(), 1);
    assert!(point(&s, copies[0]).is_almost_equal(Point3::new(-1000.0, 500.0, 300.0)));
}

//! `mirror_elements` and `align_elements` (ADR 0017): handedness, copies,
//! pins, failure codes and tolerance edges. The every-command checks (undo,
//! pins, ids) are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::math::{BoundingBox3, Point2, Point3};
use crate::model::bim::WallJoin;
use crate::model::{ElementBody, ElementId};
use crate::topo::FaceId;
use serde_json::{json, Value};

fn wall_at(s: &mut Session, a: (f64, f64), b: (f64, f64), loc: &str) -> ElementId {
    id(&run(
        s,
        "create_wall",
        json!({"start": p(a.0, a.1, 0.0), "end": p(b.0, b.1, 0.0), "height": 3000, "location_line": loc}),
    ))
}

fn ends(s: &Session, w: ElementId) -> (Point3, Point3) {
    let c = s
        .doc()
        .get(w)
        .and_then(|e| e.as_wall())
        .expect("wall")
        .curve
        .clone();
    (c.start(), c.end())
}

fn bbox(s: &Session, e: ElementId) -> BoundingBox3 {
    geometry(s, e).bounding_box().expect("bbox")
}

fn near(a: Point3, b: Point3) -> bool {
    a.distance_to(b) < 1e-6
}

fn position(s: &Session, o: ElementId) -> f64 {
    let e = s.doc().get(o).expect("opening");
    crate::model::opening::opening_size(s.doc(), e)
        .expect("not an opening")
        .position
}

fn floor_outer(s: &Session, f: ElementId) -> Vec<Point2> {
    match &s.doc().get(f).expect("floor").body {
        ElementBody::Floor(f) => f.outer.clone(),
        _ => panic!("not a floor"),
    }
}

fn signed_area(pts: &[Point2]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        * 0.5
}

fn axis(a: (f64, f64), b: (f64, f64)) -> Value {
    json!({"start": p(a.0, a.1, 0.0), "end": p(b.0, b.1, 0.0)})
}

fn ids_of(o: &Outcome) -> Vec<ElementId> {
    serde_json::from_value(o.output["elements"].clone()).expect("elements")
}

// ------------------------------------------------------------- mirror

#[test]
fn mirrored_wall_keeps_its_exterior_on_the_mirrored_side() {
    let mut s = session();
    // Finish-exterior line: the body lies on the interior (right) side, y ≤ 0.
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "finish_exterior");
    let before = bbox(&s, w);
    assert!(before.max.y.abs() < 1e-6 && before.min.y < -100.0);
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w], "axis": axis((10_000.0, 0.0), (10_000.0, 1000.0))}),
    );
    let (a, b) = ends(&s, w);
    assert!(near(a, Point3::new(14_000.0, 0.0, 0.0)), "{a:?}");
    assert!(near(b, Point3::new(20_000.0, 0.0, 0.0)), "{b:?}");
    let after = bbox(&s, w);
    assert!((after.min.y - before.min.y).abs() < 1e-6 && after.max.y.abs() < 1e-6);
    assert!((after.min.x - (20_000.0 - before.max.x)).abs() < 1e-6);
    // Across a plan-horizontal axis y = 1000 the body goes to y ∈ [2000, 2200].
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w], "plane": {"point": p(0.0, 1000.0, 0.0), "normal": p(0.0, 5.0, 0.0)}}),
    );
    let flipped = bbox(&s, w);
    assert!((flipped.min.y - 2000.0).abs() < 1e-6, "{flipped:?}");
    assert!((flipped.max.y - (2000.0 - before.min.y)).abs() < 1e-6);
}

#[test]
fn hosted_doors_follow_and_joins_swap() {
    let mut s = session();
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "wall_centerline");
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    run(
        &mut s,
        "set_wall",
        json!({"wall": w, "join_start": "disallow"}),
    );
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w, door], "axis": axis((10_000.0, -5.0), (10_000.0, 5.0))}),
    );
    assert!((position(&s, door) - 4500.0).abs() < 1e-6);
    let wl = s
        .doc()
        .get(w)
        .and_then(|e| e.as_wall())
        .expect("wall")
        .clone();
    assert_eq!(wl.join_start, WallJoin::Auto);
    assert_eq!(wl.join_end, WallJoin::Disallow);
    // The door centre sits at the mirror image of x = 1500.
    let c = wl.curve.start().x + position(&s, door);
    assert!((c - 18_500.0).abs() < 1e-6);
    // A door alone slides along its wall to the mirror image of its centre.
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [door], "axis": axis((17_000.0, 0.0), (17_000.0, 100.0))}),
    );
    assert!((wl.curve.start().x + position(&s, door) - 15_500.0).abs() < 1e-6);
}

#[test]
fn mirrored_floor_keeps_its_winding_and_mirroring_twice_is_identity() {
    let mut s = session();
    let f = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [p(0.0,0.0,0.0), p(4000.0,0.0,0.0), p(4000.0,3000.0,0.0), p(0.0,3000.0,0.0)],
               "holes": [[p(1000.0,1000.0,0.0), p(1000.0,2000.0,0.0), p(2000.0,2000.0,0.0), p(2000.0,1000.0,0.0)]]}),
    ));
    let before = floor_outer(&s, f);
    let bb = bbox(&s, f);
    let args = json!({"elements": [f], "axis": axis((-1000.0, 0.0), (-1000.0, 10.0))});
    expect_ok(&mut s, "mirror_elements", args.clone());
    let after = floor_outer(&s, f);
    assert!(signed_area(&after) > 0.0 && signed_area(&before) > 0.0);
    assert!(after[0].distance_to(Point2::new(-2000.0, 0.0)) < 1e-6);
    let mb = bbox(&s, f);
    assert!((mb.min.x - (-2000.0 - bb.max.x)).abs() < 1e-6);
    assert!((mb.max.z - bb.max.z).abs() < 1e-6);
    expect_ok(&mut s, "mirror_elements", args);
    let back = floor_outer(&s, f);
    assert!(before
        .iter()
        .zip(&back)
        .all(|(a, b)| a.distance_to(*b) < 1e-6));
}

#[test]
fn mirrored_form_stays_outward_and_keeps_face_ids() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 2000.0, 3000.0);
    let faces: Vec<FaceId> = geometry(&s, bx).face_ids().collect();
    let vol = geometry(&s, bx).volume();
    // Any 3D plane for a Form.
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [bx], "plane": {"point": p(5000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 1.0)}}),
    );
    let b = geometry(&s, bx);
    b.validate_solid().expect("valid solid");
    assert!((b.volume() - vol).abs() < 1e-3);
    assert_eq!(b.face_ids().collect::<Vec<_>>(), faces);
}

#[test]
fn mirror_copy_keeps_originals_and_copies_hosted_doors() {
    let mut s = session();
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "wall_centerline");
    id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    let bx = boxed(&mut s, [0.0, 2000.0, 0.0], 1000.0, 1000.0, 1000.0);
    let n = s.doc().elements().count();
    let (a, b) = ends(&s, w);
    let o = expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w, bx], "axis": axis((0.0, -1000.0), (10.0, -1000.0)), "copy": true}),
    );
    let created = ids_of(&o);
    assert_eq!(created.len(), 3, "wall, its door, box");
    assert_eq!(s.doc().elements().count(), n + 3);
    assert_eq!(ends(&s, w), (a, b), "original untouched");
    let copy_wall = created[0];
    let (ca, cb) = ends(&s, copy_wall);
    assert!(
        near(ca, Point3::new(6000.0, -2000.0, 0.0)) && near(cb, Point3::new(0.0, -2000.0, 0.0))
    );
    let door_copy = created[1];
    assert_eq!(
        s.doc().get(door_copy).and_then(|e| e.host_id),
        Some(copy_wall)
    );
    assert!((position(&s, door_copy) - 4500.0).abs() < 1e-6);
}

#[test]
fn pinned_elements_refuse_mirror_but_allow_mirror_copy() {
    let mut s = session();
    let f = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [p(0.0,0.0,0.0), p(4000.0,0.0,0.0), p(4000.0,3000.0,0.0), p(0.0,3000.0,0.0)]}),
    ));
    let w = wall_at(&mut s, (0.0, 5000.0), (6000.0, 5000.0), "wall_centerline");
    let bx = boxed(&mut s, [0.0, 9000.0, 0.0], 1000.0, 1000.0, 1000.0);
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [f, w, bx], "pinned": true}),
    );
    for e in [f, w, bx] {
        expect_code(
            &mut s,
            "mirror_elements",
            json!({"elements": [e], "axis": axis((-100.0, 0.0), (-100.0, 10.0))}),
            "ferro.model.pinned",
        );
    }
    let o = expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [f, w, bx], "axis": axis((-100.0, 0.0), (-100.0, 10.0)), "copy": true}),
    );
    assert!(ids_of(&o)
        .iter()
        .all(|c| s.doc().get(*c).is_some_and(|e| !e.pinned)));
}

#[test]
fn mirror_failures_have_their_codes() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "wall_centerline");
    let bx = boxed(&mut s, [0.0, 2000.0, 0.0], 1000.0, 1000.0, 1000.0);
    let a = axis((0.0, -1000.0), (10.0, -1000.0));
    let plane = json!({"point": p(0.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)});
    let cases: Vec<(Value, &str)> = vec![
        (json!({"elements": [bx]}), "ferro.ops.invalid_mirror_plane"),
        (
            json!({"elements": [bx], "axis": a, "plane": plane}),
            "ferro.ops.invalid_mirror_plane",
        ),
        (
            json!({"elements": [bx], "plane": {"point": p(0.0,0.0,0.0), "normal": p(0.0,0.0,0.0)}}),
            "ferro.ops.invalid_mirror_plane",
        ),
        // A vertical axis has no length in plan.
        (
            json!({"elements": [bx], "axis": {"start": p(0.0,0.0,0.0), "end": p(0.0,0.0,3000.0)}}),
            "ferro.ops.invalid_mirror_plane",
        ),
        (
            json!({"elements": [], "axis": a}),
            "ferro.ops.nothing_selected",
        ),
        (
            json!({"elements": [l], "axis": a}),
            "ferro.model.not_movable",
        ),
        (
            json!({"elements": [9999], "axis": a}),
            "ferro.model.not_found",
        ),
        (
            json!({"elements": [w], "plane": {"point": p(0.0,0.0,0.0), "normal": p(1.0,0.0,1.0)}}),
            "ferro.ops.mirror_plane_not_vertical",
        ),
        (
            json!({"elements": [w], "plane": {"point": p(0.0,0.0,1500.0), "normal": p(0.0,0.0,1.0)}}),
            "ferro.ops.mirror_plane_not_vertical",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "mirror_elements", args, code);
    }
}

/// Axis length at the tolerance edge: 0.005 and 0.01 mm are no direction,
/// 0.02 mm is one (D-06).
#[test]
fn mirror_axis_length_tolerance_edge() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    for d in [0.005, 0.01] {
        expect_code(
            &mut s,
            "mirror_elements",
            json!({"elements": [bx], "axis": axis((2000.0, 0.0), (2000.0, d))}),
            "ferro.ops.invalid_mirror_plane",
        );
    }
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [bx], "axis": axis((2000.0, 0.0), (2000.0, 0.02))}),
    );
    let b = bbox(&s, bx);
    assert!((b.min.x - 3000.0).abs() < 1e-6 && (b.max.x - 4000.0).abs() < 1e-6);
}

#[test]
fn mirror_at_30_degrees_and_5_km() {
    let mut s = session();
    let w = wall_at(&mut s, (1000.0, 0.0), (5000.0, 0.0), "wall_centerline");
    let t = 30f64.to_radians();
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w], "axis": axis((0.0, 0.0), (t.cos() * 1000.0, t.sin() * 1000.0))}),
    );
    // Reflection across a line at 30° maps angle 0 to 60°; the wall is reversed.
    let r = |x: f64| Point3::new(x * (2.0 * t).cos(), x * (2.0 * t).sin(), 0.0);
    let (a, b) = ends(&s, w);
    assert!(near(a, r(5000.0)) && near(b, r(1000.0)), "{a:?} {b:?}");
    let far = 5_000_000.0;
    let w2 = wall_at(&mut s, (far, far), (far + 3000.0, far), "wall_centerline");
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [w2], "axis": axis((far + 5000.0, 0.0), (far + 5000.0, 1.0))}),
    );
    let (a, b) = ends(&s, w2);
    assert!((a.x - (far + 7000.0)).abs() < 1e-6 && (b.x - (far + 10_000.0)).abs() < 1e-6);
}

// -------------------------------------------------------------- align

fn x_plane(x: f64) -> Value {
    json!({"point": p(x, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)})
}

#[test]
fn align_face_to_a_reference_plane_with_offset() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let o = expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(3000.0),
               "target_reference": {"point": p(1000.0, 500.0, 500.0), "normal": p(-1.0, 0.0, 0.0)}}),
    );
    assert!((o.output["distance"].as_f64().expect("distance") - 2000.0).abs() < 1e-9);
    assert!((bbox(&s, bx).max.x - 3000.0).abs() < 1e-6);
    // Offset 50 mm beyond the reference along its normal.
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(3000.0), "offset": 50,
               "target_reference": {"point": p(3000.0, 0.0, 0.0)}}),
    );
    assert!((bbox(&s, bx).max.x - 3050.0).abs() < 1e-6);
}

#[test]
fn align_wall_edge_to_a_plan_edge_and_at_30_degrees() {
    let mut s = session();
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "wall_centerline");
    // The wall's exterior face edge (y = 100) onto the line y = 2000.
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [w], "reference": {"point": p(-500.0, 2000.0, 0.0), "direction": p(1.0, 0.0, 0.0)},
               "target_reference": {"point": p(0.0, 100.0, 3000.0), "direction": p(-3.0, 0.0, 0.0)}}),
    );
    assert!((bbox(&s, w).max.y - 2000.0).abs() < 1e-6);
    // A 30° reference edge and a parallel target edge.
    let t = 30f64.to_radians();
    let d = p(t.cos(), t.sin(), 0.0);
    let bx = boxed(&mut s, [10_000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let o = expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": {"point": p(0.0, 0.0, 0.0), "direction": d},
               "target_reference": {"point": p(10_000.0, 0.0, 0.0), "direction": d}}),
    );
    // Distance from (10000, 0) to the 30° line through the origin.
    let dist = o.output["distance"].as_f64().expect("distance");
    assert!((dist.abs() - 10_000.0 * t.sin()).abs() < 1e-6, "{dist}");
    let c = Point3::new(10_000.0, 0.0, 0.0);
    let v: crate::math::Vec3 = serde_json::from_value(o.output["vector"].clone()).expect("vector");
    let moved = c + v;
    assert!((moved.y - moved.x * t.tan()).abs() < 1e-6);
}

#[test]
fn align_failures_have_their_codes() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let t = 30f64.to_radians();
    let tgt = json!({"point": p(1000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)});
    let cases: Vec<(Value, &str)> = vec![
        (
            json!({"elements": [bx], "reference": x_plane(3000.0), "target_reference": {"point": p(0.0,0.0,0.0), "normal": p(0.0,1.0,0.0)}}),
            "ferro.ops.not_parallel",
        ),
        (
            json!({"elements": [bx], "reference": {"point": p(0.0,0.0,0.0), "direction": p(1.0,0.0,0.0)},
                   "target_reference": {"point": p(0.0,500.0,0.0), "direction": p(t.cos(), t.sin(), 0.0)}}),
            "ferro.ops.not_parallel",
        ),
        (
            json!({"elements": [bx], "reference": {"point": p(0.0,0.0,0.0)}, "target_reference": tgt}),
            "ferro.ops.invalid_reference",
        ),
        (
            json!({"elements": [bx], "reference": {"point": p(0.0,0.0,0.0), "normal": p(1.0,0.0,0.0), "direction": p(0.0,1.0,0.0)}, "target_reference": tgt}),
            "ferro.ops.invalid_reference",
        ),
        (
            json!({"elements": [bx], "reference": {"point": p(0.0,0.0,0.0), "normal": p(0.0,0.0,0.0)}, "target_reference": tgt}),
            "ferro.ops.invalid_reference",
        ),
        (
            json!({"elements": [bx], "reference": {"point": p(0.0,0.0,0.0), "direction": p(0.0,0.0,1.0)}, "target_reference": tgt}),
            "ferro.ops.invalid_reference",
        ),
        (
            json!({"elements": [bx], "reference": x_plane(3000.0), "target_reference": tgt, "lock": true}),
            "ferro.ops.lock_not_supported",
        ),
        (
            json!({"elements": [], "reference": x_plane(3000.0), "target_reference": tgt}),
            "ferro.ops.nothing_selected",
        ),
        (
            json!({"elements": [l], "reference": x_plane(3000.0), "target_reference": tgt}),
            "ferro.model.not_movable",
        ),
        (
            json!({"elements": [9999], "reference": x_plane(3000.0), "target_reference": tgt}),
            "ferro.model.not_found",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "align_elements", args, code);
    }
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [bx], "pinned": true}),
    );
    expect_code(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(3000.0), "target_reference": tgt}),
        "ferro.model.pinned",
    );
}

/// Distances at the tolerance edge: 0.005 and 0.01 mm are no move (and so
/// allowed on a pinned box), 0.02 mm moves.
#[test]
fn align_distance_tolerance_edge() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [bx], "pinned": true}),
    );
    let tgt = json!({"point": p(1000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)});
    for d in [0.005, 0.01] {
        let before = snapshot(&s);
        let o = expect_ok(
            &mut s,
            "align_elements",
            json!({"elements": [bx], "reference": x_plane(1000.0 + d), "target_reference": tgt}),
        );
        assert_eq!(o.output["distance"], 0.0);
        assert_eq!(snapshot(&s), before, "{d}: nothing changed");
    }
    expect_code(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(1000.02), "target_reference": tgt}),
        "ferro.model.pinned",
    );
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [bx], "pinned": false}),
    );
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(1000.02), "target_reference": tgt}),
    );
    assert!((bbox(&s, bx).max.x - 1000.02).abs() < 1e-9);
}

#[test]
fn align_far_from_the_origin_and_a_door_slides_along_its_wall() {
    let mut s = session();
    let far = 5_000_000.0;
    let bx = boxed(&mut s, [far, far, 0.0], 1000.0, 1000.0, 1000.0);
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx], "reference": x_plane(far + 2500.0),
               "target_reference": {"point": p(far, far, 0.0), "normal": p(1.0, 0.0, 0.0)}}),
    );
    assert!((bbox(&s, bx).min.x - (far + 2500.0)).abs() < 1e-6);
    let w = wall_at(&mut s, (0.0, 0.0), (6000.0, 0.0), "wall_centerline");
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    // The door's centre line onto x = 4000: it slides 2500 mm along the wall.
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [door], "reference": x_plane(4000.0),
               "target_reference": {"point": p(1500.0, 0.0, 0.0), "direction": p(0.0, 0.0, 1.0)}}),
    );
    assert!((position(&s, door) - 4000.0).abs() < 1e-6);
}

/// A repeated id is mirrored and aligned once, not twice.
#[test]
fn repeated_ids_act_once() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [bx, bx], "axis": axis((2000.0, 0.0), (2000.0, 10.0))}),
    );
    assert!((bbox(&s, bx).min.x - 3000.0).abs() < 1e-6);
    expect_ok(
        &mut s,
        "align_elements",
        json!({"elements": [bx, bx], "reference": x_plane(5000.0),
               "target_reference": {"point": p(4000.0, 0.0, 0.0)}}),
    );
    assert!((bbox(&s, bx).max.x - 5000.0).abs() < 1e-6);
}

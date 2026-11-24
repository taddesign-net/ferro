//! `mirror_elements` on the bodies of ADR 0015 (ADR 0017 §1.6): columns and
//! beams with asymmetric sections, grids, reference planes, stairs with
//! their railings, rooms and separation lines, ceilings and mixed
//! selections. The result must be the exact mirror image of the original.

use super::scenario_common_tests::*;
use super::*;
use crate::math::{Point3, Transform, UnitVec3, Vec3};
use crate::model::{ElementBody, ElementId, RailingSide};
use crate::topo::Body;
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

fn axis(a: (f64, f64), b: (f64, f64)) -> Value {
    json!({"start": p(a.0, a.1, 0.0), "end": p(b.0, b.1, 0.0)})
}

/// The vertical mirror through the plan axis `a → b`.
fn mirror_of(a: (f64, f64), b: (f64, f64)) -> Transform {
    let d = Vec3::new(b.0 - a.0, b.1 - a.1, 0.0);
    let n = Vec3::new(-d.y, d.x, 0.0).normalize().expect("axis");
    Transform::mirror(Point3::new(a.0, a.1, 0.0), n)
}

fn vertices(b: &Body) -> Vec<Point3> {
    b.vertices().map(|(_, p)| p).collect()
}

/// Every vertex of `after` is the image under `m` of a vertex of `before`
/// and the other way round (mm, within `tol`).
fn is_mirror_image(before: &Body, after: &Body, m: &Transform, tol: f64) -> bool {
    let a: Vec<Point3> = vertices(before).into_iter().map(|p| m.apply(p)).collect();
    let b = vertices(after);
    let covers =
        |x: &[Point3], y: &[Point3]| x.iter().all(|p| y.iter().any(|q| p.distance_to(*q) <= tol));
    !a.is_empty() && covers(&a, &b) && covers(&b, &a)
}

fn mirror(s: &mut Session, ids: &[ElementId], a: (f64, f64), b: (f64, f64)) -> Outcome {
    expect_ok(
        s,
        "mirror_elements",
        json!({"elements": ids, "axis": axis(a, b)}),
    )
}

// ------------------------------------------------------------- structure

#[test]
fn mirrored_l_column_is_the_mirror_image_and_twice_is_identity() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let t = id(&run(
        &mut s,
        "create_column_type",
        json!({"name": "L 200", "category": "structural_columns",
               "profile": {"shape": "l", "h": 300, "b": 200, "t": 20}}),
    ));
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(1000.0, 500.0, 0.0), "rotation": 0.5, "level": l1, "top_level": l2,
               "category": "structural_columns", "column_type": t}),
    ));
    let before = geometry(&s, c);
    let (a, b) = ((5000.0, 0.0), (5000.0, 1000.0));
    mirror(&mut s, &[c], a, b);
    let col = |s: &Session| match &s.doc().get(c).expect("column").body {
        ElementBody::Column(x) => x.clone(),
        _ => panic!("not a column"),
    };
    assert!(col(&s).mirrored);
    assert!(
        col(&s)
            .location
            .distance_to(Point3::new(9000.0, 500.0, 0.0))
            < 1e-6
    );
    assert!(is_mirror_image(
        &before,
        &geometry(&s, c),
        &mirror_of(a, b),
        1e-6
    ));
    mirror(&mut s, &[c], a, b);
    assert!(!col(&s).mirrored);
    assert!(is_mirror_image(
        &before,
        &geometry(&s, c),
        &Transform::IDENTITY,
        1e-6
    ));
}

#[test]
fn mirrored_c_beam_swaps_justification_and_negates_its_roll() {
    let mut s = session();
    let (_, l2) = levels(&mut s);
    let t = id(&run(
        &mut s,
        "create_beam_type",
        json!({"name": "C 300", "profile": {"shape": "c", "h": 300, "b": 100, "t": 10}}),
    ));
    let bm = id(&run(
        &mut s,
        "create_beam",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 2000.0, 800.0), "level": l2, "beam_type": t,
               "y_justification": "left", "rotation": 0.2}),
    ));
    let before = geometry(&s, bm);
    let (a, b) = ((0.0, 4000.0), (1000.0, 4577.35));
    mirror(&mut s, &[bm], a, b);
    let ElementBody::Beam(x) = &s.doc().get(bm).expect("beam").body else {
        panic!("not a beam")
    };
    assert!(x.mirrored);
    assert_eq!(x.y_justification, crate::model::YJustification::Right);
    assert!((x.rotation.rad() + 0.2).abs() < 1e-12);
    assert!(is_mirror_image(
        &before,
        &geometry(&s, bm),
        &mirror_of(a, b),
        1e-6
    ));
}

#[test]
fn columns_and_beams_refuse_a_plane_that_is_not_vertical() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "top_level": l2}),
    ));
    expect_code(
        &mut s,
        "mirror_elements",
        json!({"elements": [c], "plane": {"point": p(0.0, 0.0, 1000.0), "normal": p(0.0, 0.0, 1.0)}}),
        "ferro.ops.mirror_plane_not_vertical",
    );
}

#[test]
fn pinned_column_refuses_mirror_but_a_copy_is_mirrored() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "top_level": l2}),
    ));
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [c], "pinned": true}),
    );
    expect_code(
        &mut s,
        "mirror_elements",
        json!({"elements": [c], "axis": axis((1000.0, 0.0), (1000.0, 1.0))}),
        "ferro.model.pinned",
    );
    let o = expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [c], "axis": axis((1000.0, 0.0), (1000.0, 1.0)), "copy": true}),
    );
    let copy: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    let ElementBody::Column(x) = &s.doc().get(copy[0]).expect("copy").body else {
        panic!("not a column")
    };
    assert!(x.location.distance_to(Point3::new(2000.0, 0.0, 0.0)) < 1e-6);
    assert!(!s.doc().get(copy[0]).unwrap().pinned);
}

// ------------------------------------------------------------- datums

#[test]
fn grids_mirror_their_curves_and_copies_take_the_next_name() {
    let mut s = session();
    let g = run(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(0.0, 10_000.0, 0.0), "name": "1"}),
    );
    let g = id(&g);
    let arc = id(&run(
        &mut s,
        "create_grid",
        json!({"start": p(2000.0, 0.0, 0.0), "mid": p(3000.0, 1000.0, 0.0), "end": p(4000.0, 0.0, 0.0)}),
    ));
    let (a, b) = ((6000.0, 0.0), (6000.0, 1.0));
    mirror(&mut s, &[g, arc], a, b);
    let curves = |s: &Session, e: ElementId| match &s.doc().get(e).expect("grid").body {
        ElementBody::Grid(x) => x.curves.clone(),
        _ => panic!("not a grid"),
    };
    let c = &curves(&s, g)[0];
    assert!(c.start().distance_to(Point3::new(12_000.0, 0.0, 0.0)) < 1e-6);
    assert!(c.end().distance_to(Point3::new(12_000.0, 10_000.0, 0.0)) < 1e-6);
    let ca = &curves(&s, arc)[0];
    assert!(ca.start().distance_to(Point3::new(10_000.0, 0.0, 0.0)) < 1e-6);
    assert!(
        ca.point_at(0.5)
            .distance_to(Point3::new(9000.0, 1000.0, 0.0))
            < 1e-6
    );
    assert_eq!(s.doc().get(g).unwrap().name.as_deref(), Some("1"));
    let o = expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [g], "axis": axis(a, b), "copy": true}),
    );
    let copy: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    assert_ne!(s.doc().get(copy[0]).unwrap().name.as_deref(), Some("1"));
}

#[test]
fn reference_planes_mirror_across_any_plane() {
    let mut s = session();
    let r = id(&run(
        &mut s,
        "create_reference_plane",
        json!({"points": [p(0.0, 0.0, 0.0), p(4000.0, 0.0, 0.0), p(0.0, 3000.0, 3000.0)]}),
    ));
    let before = match &s.doc().get(r).unwrap().body {
        ElementBody::ReferencePlane(x) => x.clone(),
        _ => panic!("not a plane"),
    };
    let m = Transform::mirror(Point3::new(0.0, 0.0, 1000.0), UnitVec3::Z);
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [r], "plane": {"point": p(0.0, 0.0, 1000.0), "normal": p(0.0, 0.0, 2.0)}}),
    );
    let ElementBody::ReferencePlane(x) = &s.doc().get(r).unwrap().body else {
        panic!("not a plane")
    };
    assert!(x.origin.distance_to(m.apply(before.origin)) < 1e-6);
    assert!(x.normal.is_almost_equal(m.apply_vec(before.normal)));
}

// ------------------------------------------------------------- circulation

#[test]
fn mirrored_stair_keeps_climbing_and_its_railing_changes_side() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": p(0.0, 0.0, 0.0), "end": p(4480.0, 0.0, 0.0), "width": 1200, "location_line": "left"}],
               "level": l1, "top_level": l2}),
    ));
    let r = id(&run(
        &mut s,
        "create_railing",
        json!({"host": st, "side": "left"}),
    ));
    let (sb, rb) = (geometry(&s, st), geometry(&s, r));
    let (a, b) = ((0.0, 3000.0), (1.0, 3000.0));
    mirror(&mut s, &[st], a, b);
    let ElementBody::Stair(x) = &s.doc().get(st).unwrap().body else {
        panic!("not a stair")
    };
    let run0 = &x.runs[0];
    assert!(
        run0.path[0]
            .start()
            .distance_to(Point3::new(0.0, 6000.0, 0.0))
            < 1e-6
    );
    assert_eq!(run0.location_line, crate::model::RunLocationLine::Right);
    let ElementBody::Railing(y) = &s.doc().get(r).unwrap().body else {
        panic!("not a railing")
    };
    assert_eq!(y.side, RailingSide::Right);
    let m = mirror_of(a, b);
    assert!(is_mirror_image(&sb, &geometry(&s, st), &m, 1e-6));
    let (r0, r1) = (
        rb.bounding_box().unwrap(),
        geometry(&s, r).bounding_box().unwrap(),
    );
    assert!(
        (r1.min.y - (6000.0 - r0.max.y)).abs() < 1e-6,
        "{r0:?} {r1:?}"
    );
    assert!((r1.max.z - r0.max.z).abs() < 1e-6);
}

#[test]
fn stair_and_its_railing_selected_together_swap_once() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": p(0.0, 0.0, 0.0), "end": p(4480.0, 0.0, 0.0), "width": 1200}],
               "level": l1, "top_level": l2}),
    ));
    let r = id(&run(
        &mut s,
        "create_railing",
        json!({"host": st, "side": "left"}),
    ));
    let o = expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [st, r], "axis": axis((0.0, 3000.0), (1.0, 3000.0)), "copy": true}),
    );
    let copies: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    assert_eq!(copies.len(), 2, "the railing is copied with its stair");
    let ElementBody::Railing(y) = &s.doc().get(copies[1]).unwrap().body else {
        panic!("not a railing")
    };
    assert_eq!(y.side, RailingSide::Right);
    assert_eq!(s.doc().get(copies[1]).unwrap().host_id, Some(copies[0]));
    let ElementBody::Railing(orig) = &s.doc().get(r).unwrap().body else {
        panic!("not a railing")
    };
    assert_eq!(orig.side, RailingSide::Left);
}

#[test]
fn spiral_stair_and_free_railing_mirror() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let st = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": p(2000.0, 0.0, 0.0), "mid": p(0.0, 2000.0, 0.0), "end": p(-2000.0, 0.0, 0.0), "width": 1000}],
               "level": l1, "top_level": l2}),
    ));
    let rail = id(&run(
        &mut s,
        "create_railing",
        json!({"points": [p(0.0, -3000.0, 0.0), p(3000.0, -3000.0, 0.0), p(3000.0, -1000.0, 0.0)], "level": l1}),
    ));
    let (sb, rb) = (geometry(&s, st).bounding_box().unwrap(), geometry(&s, rail));
    let (a, b) = ((5000.0, 0.0), (5000.0, 1.0));
    mirror(&mut s, &[st, rail], a, b);
    let sa = geometry(&s, st).bounding_box().unwrap();
    assert!(
        (sa.min.x - (10_000.0 - sb.max.x)).abs() < 1.0,
        "{sb:?} {sa:?}"
    );
    assert!((sa.max.y - sb.max.y).abs() < 1.0);
    assert!((sa.max.z - sb.max.z).abs() < 1e-6);
    assert!(is_mirror_image(
        &rb,
        &geometry(&s, rail),
        &mirror_of(a, b),
        1e-6
    ));
}

#[test]
fn rooms_and_separation_lines_mirror_with_their_area() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let o = run(
        &mut s,
        "create_room_separation_lines",
        json!({"points": [p(0.0, 0.0, 0.0), p(5000.0, 0.0, 0.0), p(5000.0, 3000.0, 0.0), p(1000.0, 3000.0, 0.0)],
               "closed": true, "level": l1}),
    );
    let mut ids: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    let room = run(
        &mut s,
        "create_room",
        json!({"point": p(3000.0, 1500.0, 0.0), "level": l1}),
    );
    let area = room.output["area_mm2"].as_f64().unwrap();
    let room = id(&room);
    ids.push(room);
    let (a, b) = ((-1000.0, 0.0), (-1000.0, 1.0));
    mirror(&mut s, &ids, a, b);
    let ElementBody::Room(r) = &s.doc().get(room).unwrap().body else {
        panic!("not a room")
    };
    assert!((r.point.x + 5000.0).abs() < 1e-6 && (r.point.y - 1500.0).abs() < 1e-6);
    let a2 = match s
        .doc()
        .get(room)
        .and_then(|e| e.param(crate::model::keys::AREA))
    {
        Some(crate::model::ParamValue::Area(a)) => *a,
        other => panic!("area: {other:?}"),
    };
    assert!((a2 - area).abs() < 1e-3, "{area} {a2}");
}

// ------------------------------------------------------------- mixed

#[test]
fn mixed_selection_at_30_degrees_and_5_km_is_one_mirror_image() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let x0 = 5_000_000.0;
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(x0, 0.0, 0.0), "end": p(x0 + 6000.0, 0.0, 0.0), "height": 3000, "level": l1}),
    ));
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(x0 + 1000.0, 2000.0, 0.0), "level": l1, "top_level": l2, "rotation": 15}),
    ));
    let bm = id(&run(
        &mut s,
        "create_beam",
        json!({"start": p(x0, 2000.0, 0.0), "end": p(x0 + 6000.0, 2000.0, 0.0), "level": l2}),
    ));
    let ceil = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": [{"x": x0, "y": 0}, {"x": x0 + 6000.0, "y": 0}, {"x": x0 + 6000.0, "y": 4000}, {"x": x0, "y": 4000}], "level": l1}),
    ));
    let g = id(&run(
        &mut s,
        "create_grid",
        json!({"start": p(x0, -2000.0, 0.0), "end": p(x0, 8000.0, 0.0)}),
    ));
    let n = id(&run(
        &mut s,
        "create_text_note",
        json!({"content": "A", "origin": p(x0 + 500.0, 500.0, 0.0), "scope": "model"}),
    ));
    let ids = [w, c, bm, ceil, g, n];
    let before: Vec<Option<Body>> = ids
        .iter()
        .map(|e| s.doc().get(*e).and_then(|x| x.geometry()).cloned())
        .collect();
    let t = 30f64.to_radians();
    let (a, b) = (
        (x0 + 8000.0, 0.0),
        (x0 + 8000.0 + t.cos() * 1000.0, t.sin() * 1000.0),
    );
    mirror(&mut s, &ids, a, b);
    let m = mirror_of(a, b);
    for (e, g0) in ids.iter().zip(&before) {
        let Some(g0) = g0 else { continue };
        if g0.face_count() == 0 {
            continue;
        }
        assert!(
            is_mirror_image(g0, &geometry(&s, *e), &m, 1e-5),
            "{e} is not the mirror image"
        );
    }
}

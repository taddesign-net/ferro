//! Tests of the SketchUp-style Form commands through the command path.

use super::*;
use crate::model::{Document, ElementId};
use crate::topo::{Body, FaceId};
use serde_json::{json, Value};

fn session() -> Session {
    Session::new(Document::new("T"), Box::new(SequentialIds::new(1)))
}

fn run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    s.execute(
        AnyCommand::from_tool(tool, &args).expect("args"),
        &ExecContext::user(),
    )
}

fn body(s: &Session, e: ElementId) -> Body {
    s.doc().get(e).unwrap().as_form().unwrap().body.clone()
}

fn face_towards(b: &Body, dir: [f64; 3]) -> FaceId {
    let d = crate::math::Vec3::new(dir[0], dir[1], dir[2]);
    b.face_ids()
        .max_by(|x, y| {
            let sx = b.face_normal(*x).unwrap().as_vec().dot(d);
            let sy = b.face_normal(*y).unwrap().as_vec().dot(d);
            sx.total_cmp(&sy)
        })
        .unwrap()
}

fn boxed(s: &mut Session) -> ElementId {
    let o = run(
        s,
        "create_box",
        json!({"origin": {"x":0,"y":0,"z":0}, "width": 4000, "depth": 3000, "height": 1000}),
    )
    .unwrap();
    serde_json::from_value(o.output["element"].clone()).unwrap()
}

#[test]
fn draw_a_rectangle_on_top_then_push_it_through() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    let o = run(&mut s, "imprint_face", json!({"element": e, "face": top, "closed": true, "points": [
        {"x":1000,"y":1000,"z":1000},{"x":2000,"y":1000,"z":1000},{"x":2000,"y":2000,"z":1000},{"x":1000,"y":2000,"z":1000}]})).unwrap();
    let f: FaceId = serde_json::from_value(o.output["new_faces"][0].clone()).unwrap();
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": e, "face": f, "distance": -1000}),
    )
    .unwrap();
    assert_eq!(o.output["mode"], "through");
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert!((b.volume() - (1.2e7 - 1e6) * 1000.0).abs() < 1.0);
}

#[test]
fn new_start_push_of_half_a_split_top_splices_into_the_box_sides() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    let o = run(
        &mut s,
        "imprint_face",
        json!({"element": e, "face": top, "points": [
        {"x":1500,"y":0,"z":1000},{"x":1500,"y":3000,"z":1000}]}),
    )
    .unwrap();
    let b = body(&s, e);
    let area = |f: &FaceId| b.face_area_vector(*f).map_or(f64::MAX, |v| v.length());
    let small: FaceId = serde_json::from_value::<Vec<FaceId>>(o.output["new_faces"].clone())
        .unwrap()
        .into_iter()
        .chain([top])
        .min_by(|x, y| area(x).total_cmp(&area(y)))
        .unwrap();
    let depth = s.undo_depth();
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": e, "face": small, "distance": -300, "new_start_face": true}),
    )
    .unwrap();
    assert_eq!(o.output["mode"], "prism");
    assert_eq!(
        o.output["lineage"]["created"].as_array().map(Vec::len),
        Some(1)
    );
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert_eq!(b.face_count(), 8);
    assert!((b.volume() - (1.2e10 - 1500.0 * 3000.0 * 300.0)).abs() < 1.0);
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().unwrap();
    assert!((body(&s, e).volume() - 1.2e10).abs() < 1.0);
}

#[test]
fn circle_on_a_face_pulls_into_a_smooth_cylinder() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    let o = run(
        &mut s,
        "create_circle",
        json!({"center": {"x":2000,"y":1500,"z":1000}, "radius": 500, "element": e, "face": top}),
    )
    .unwrap();
    let f: FaceId = serde_json::from_value(o.output["new_faces"][0].clone()).unwrap();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": e, "face": f, "distance": 800}),
    )
    .unwrap();
    let b = body(&s, e);
    b.validate_solid().unwrap();
    // 24 side faces share one smooth group.
    let groups: std::collections::BTreeSet<u32> = b
        .face_ids()
        .filter_map(|f| b.face(f).unwrap().smooth_group)
        .collect();
    assert_eq!(groups.len(), 1);
    let n = std::f64::consts::PI / 24.0;
    let area = 24.0 * 500.0 * 500.0 * n.sin() * n.cos();
    assert!((b.volume() - (1.2e10 + area * 800.0)).abs() < 1.0);
    // A free-standing circle on the ground.
    let o = run(
        &mut s,
        "create_circle",
        json!({"center": {"x":0,"y":0,"z":0}, "radius": 300, "segments": 12}),
    )
    .unwrap();
    let c: ElementId = serde_json::from_value(o.output["element"].clone()).unwrap();
    assert_eq!(body(&s, c).vertex_count(), 12);
    assert!(run(
        &mut s,
        "create_circle",
        json!({"center": {"x":0,"y":0,"z":0}, "radius": 0.1})
    )
    .is_err());
}

#[test]
fn offset_then_pull_makes_a_frame() {
    let mut s = session();
    let e = boxed(&mut s);
    let front = face_towards(&body(&s, e), [0.0, -1.0, 0.0]);
    let o = run(
        &mut s,
        "offset_face",
        json!({"element": e, "face": front, "distance": 100}),
    )
    .unwrap();
    let inner: FaceId = serde_json::from_value(o.output["new_faces"][0].clone()).unwrap();
    let b = body(&s, e);
    assert!((b.face_area(inner).unwrap() - 3800.0 * 800.0).abs() < 1e-6);
    run(
        &mut s,
        "push_pull_face",
        json!({"element": e, "face": inner, "distance": -50}),
    )
    .unwrap();
    body(&s, e).validate_solid().unwrap();
    assert!(run(
        &mut s,
        "offset_face",
        json!({"element": e, "face": inner, "distance": 5000})
    )
    .is_err());
}

#[test]
fn move_geometry_stretches_and_refuses_bending() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    run(
        &mut s,
        "move_geometry",
        json!({"element": e, "faces": [top], "vector": {"x":0,"y":0,"z":500}}),
    )
    .unwrap();
    assert!((body(&s, e).volume() - 1.8e10).abs() < 1.0);
    // Moving one top edge sideways makes a sloped roof: still planar faces.
    let b = body(&s, e);
    let edge = b
        .edges()
        .find(|(_, a, b2)| a.z > 1400.0 && b2.z > 1400.0 && (a.y - b2.y).abs() < 1e-6 && a.y < 1.0)
        .unwrap()
        .0;
    run(
        &mut s,
        "move_geometry",
        json!({"element": e, "edges": [edge], "vector": {"x":0,"y":1000,"z":0}}),
    )
    .unwrap();
    body(&s, e).validate_solid().unwrap();
    // Moving one corner up bends the top and one side: both fold (D3).
    let b = body(&s, e);
    let n = b.face_count();
    let v = b.vertices().find(|(_, p)| p.z > 1400.0).unwrap().0;
    run(
        &mut s,
        "move_geometry",
        json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z":300}}),
    )
    .unwrap();
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert!(b.face_count() > n);
}

// ------------------------------------------------- fold, rotate, scale (M7-24.7)

/// Box placements: rotation about Z through the origin (degrees), then a shift.
fn frames() -> Vec<(f64, [f64; 3])> {
    let mut v = Vec::new();
    for a in [0.0, 30.0, 45.0] {
        for shift in [[0.0; 3], [5_000_000.0, 3_000_000.0, 100.0]] {
            v.push((a, shift));
        }
    }
    v
}

fn placed(s: &mut Session, (a, shift): (f64, [f64; 3])) -> ElementId {
    let e = boxed(s);
    run(
        s,
        "rotate_elements",
        json!({"elements": [e], "center": {"x":0,"y":0,"z":0}, "angle": a.to_radians()}),
    )
    .unwrap();
    run(
        s,
        "move_elements",
        json!({"elements": [e], "vector": {"x": shift[0], "y": shift[1], "z": shift[2]}}),
    )
    .unwrap();
    e
}

fn top_vertex(b: &Body) -> crate::topo::VertexId {
    // Any top corner: highest z, then lowest x + y for a fixed pick.
    b.vertices()
        .filter(|(_, p)| b.vertices().all(|(_, q)| q.z <= p.z + 1e-6))
        .min_by(|(_, p), (_, q)| (p.x + p.y).total_cmp(&(q.x + q.y)))
        .unwrap()
        .0
}

fn pt(p: crate::math::Point3) -> Value {
    json!({"x": p.x, "y": p.y, "z": p.z})
}

#[test]
fn vertex_move_on_a_box_top_folds_into_two_triangles() {
    for fr in frames() {
        let mut s = session();
        let e = placed(&mut s, fr);
        let b = body(&s, e);
        let v = top_vertex(&b);
        let o = run(
            &mut s,
            "move_geometry",
            json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z":300}}),
        )
        .unwrap_or_else(|f| panic!("{fr:?}: {f:?}"));
        let b = body(&s, e);
        b.validate_solid().unwrap();
        // The top folds into two triangles; the sides through the corner stay flat.
        assert_eq!(b.face_count(), 7, "{fr:?}");
        let folded = o.output["folded_faces"].as_array().unwrap();
        assert_eq!(folded.len(), 1, "{fr:?}");
        let new: FaceId = serde_json::from_value(folded[0].clone()).unwrap();
        let tops: Vec<FaceId> = b
            .face_ids()
            .filter(|f| b.face_normal(*f).unwrap().as_vec().z > 0.5)
            .collect();
        assert_eq!(tops.len(), 2, "{fr:?}");
        assert!(tops.contains(&new));
        for f in &tops {
            assert_eq!(b.face_points(*f).unwrap().len(), 3, "{fr:?}");
        }
        // Soft edge: both triangles share one smooth group.
        let g: Vec<Option<u32>> = tops
            .iter()
            .map(|f| b.face(*f).unwrap().smooth_group)
            .collect();
        assert!(g[0].is_some() && g[0] == g[1], "{fr:?}");
        // The moved corner is cut off: the other triangle stays level.
        assert!(tops
            .iter()
            .any(|f| b.face_normal(*f).unwrap().as_vec().z > 1.0 - 1e-9));
        // 4 × 3 m box, 1 m high, plus a 6 m² triangle rising to 300 mm.
        let want = 1.2e10 + 6.0e6 * 100.0;
        assert!((b.volume() - want).abs() < 1e3, "{fr:?}: {}", b.volume());
        // One undo step restores the box.
        s.undo().unwrap();
        assert_eq!(body(&s, e).face_count(), 6);
    }
}

#[test]
fn fold_tolerance_edge() {
    let mut s = session();
    let e = boxed(&mut s);
    let v = top_vertex(&body(&s, e));
    let t = crate::math::tol::VERTEX_TOL;
    // A corner lifted by d leaves the face d / 2 off its plane: still flat.
    run(
        &mut s,
        "move_geometry",
        json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z":1.5 * t}}),
    )
    .unwrap();
    assert_eq!(body(&s, e).face_count(), 6);
    run(
        &mut s,
        "move_geometry",
        json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z":1.5 * t}}),
    )
    .unwrap();
    let b = body(&s, e);
    assert_eq!(b.face_count(), 7);
    b.validate_solid().unwrap();
}

#[test]
fn fold_refused_cleanly_when_it_would_self_intersect() {
    for fr in frames() {
        let mut s = session();
        let e = placed(&mut s, fr);
        let b = body(&s, e);
        let v = top_vertex(&b);
        let p = b.point(v).unwrap();
        let low = b.vertices().map(|(_, q)| q.z).fold(f64::INFINITY, f64::min);
        let before = s.doc().clone();
        // Down through the bottom, inside the footprint: the folded sides and
        // top pierce the bottom face.
        let (a, _) = fr;
        let (c, sn) = (a.to_radians().cos(), a.to_radians().sin());
        let inward =
            crate::math::Vec3::new(3000.0 * c - 2000.0 * sn, 3000.0 * sn + 2000.0 * c, 0.0);
        let to = crate::math::Point3::new(p.x, p.y, low - 200.0) + inward;
        let r = run(
            &mut s,
            "move_geometry",
            json!({"element": e, "vertices": [v], "vector": pt(crate::math::Point3::new(0.0,0.0,0.0) + (to - p))}),
        );
        let f = r.expect_err("a fold through the bottom");
        assert_eq!(f[0].code, "ferro.topo.self_intersecting", "{fr:?}: {f:?}");
        assert_eq!(s.doc(), &before, "{fr:?}");
        // Straight down below the bottom: the side faces turn into bow-ties.
        let r = run(
            &mut s,
            "move_geometry",
            json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z": low - p.z - 500.0}}),
        );
        assert_eq!(
            r.unwrap_err()[0].code,
            "ferro.topo.self_intersecting",
            "{fr:?}"
        );
        assert_eq!(s.doc(), &before);
    }
}

#[test]
fn bent_face_with_a_hole_is_refused() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    run(&mut s, "imprint_face", json!({"element": e, "face": top, "closed": true, "points": [
        {"x":1000,"y":1000,"z":1000},{"x":2000,"y":1000,"z":1000},{"x":2000,"y":2000,"z":1000},{"x":1000,"y":2000,"z":1000}]})).unwrap();
    let v = top_vertex(&body(&s, e));
    let r = run(
        &mut s,
        "move_geometry",
        json!({"element": e, "vertices": [v], "vector": {"x":0,"y":0,"z":300}}),
    );
    assert_eq!(r.unwrap_err()[0].code, "ferro.geom.not_planar");
}

#[test]
fn rotate_geometry_twists_the_top_and_folds_the_sides() {
    for fr in frames() {
        let mut s = session();
        let e = placed(&mut s, fr);
        let b = body(&s, e);
        let top = face_towards(&b, [0.0, 0.0, 1.0]);
        let pts = b.face_points(top).unwrap();
        let c = crate::math::Point3::new(
            pts.iter().map(|p| p.x).sum::<f64>() / 4.0,
            pts.iter().map(|p| p.y).sum::<f64>() / 4.0,
            pts[0].z,
        );
        let o = run(
            &mut s,
            "rotate_geometry",
            json!({"element": e, "faces": [top], "center": pt(c), "angle": 30f64.to_radians()}),
        )
        .unwrap_or_else(|f| panic!("{fr:?}: {f:?}"));
        let b = body(&s, e);
        b.validate_solid().unwrap();
        // Four twisted sides, each folded once.
        assert_eq!(b.face_count(), 10, "{fr:?}");
        assert_eq!(o.output["folded_faces"].as_array().unwrap().len(), 4);
        // The top turned rigidly: same area, still level.
        assert!((b.face_area(top).unwrap() - 1.2e7).abs() < 1.0);
        assert!(b.face_normal(top).unwrap().as_vec().z > 1.0 - 1e-9);
    }
}

#[test]
fn rotate_geometry_tilts_the_top_without_folding() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    run(
        &mut s,
        "rotate_geometry",
        json!({"element": e, "faces": [top], "center": {"x":2000,"y":1500,"z":1000},
               "axis": {"x":1,"y":0,"z":0}, "angle": 10f64.to_radians()}),
    )
    .unwrap();
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert_eq!(b.face_count(), 6);
    // Section in YZ: 3 m wide, the top edge turned about its middle.
    let want = 4000.0 * 1.5e6 * (1.0 + 10f64.to_radians().cos());
    assert!((b.volume() - want).abs() < 1e3, "{}", b.volume());
    // Degenerate input.
    let r = run(
        &mut s,
        "rotate_geometry",
        json!({"element": e, "faces": [top], "center": {"x":0,"y":0,"z":0}, "axis": {"x":0,"y":0,"z":0}, "angle": 1.0}),
    );
    assert_eq!(r.unwrap_err()[0].code, "ferro.geom.degenerate");
    let r = run(
        &mut s,
        "rotate_geometry",
        json!({"element": e, "center": {"x":0,"y":0,"z":0}, "angle": 1.0}),
    );
    assert_eq!(r.unwrap_err()[0].code, "ferro.ops.nothing_selected");
}

#[test]
fn scale_geometry_makes_a_frustum_and_folds_an_edge_scale() {
    for fr in frames() {
        let mut s = session();
        let e = placed(&mut s, fr);
        let b = body(&s, e);
        let top = face_towards(&b, [0.0, 0.0, 1.0]);
        let pts = b.face_points(top).unwrap();
        let c = crate::math::Point3::new(
            pts.iter().map(|p| p.x).sum::<f64>() / 4.0,
            pts.iter().map(|p| p.y).sum::<f64>() / 4.0,
            pts[0].z,
        );
        run(
            &mut s,
            "scale_geometry",
            json!({"element": e, "faces": [top], "center": pt(c), "factor": 0.5}),
        )
        .unwrap_or_else(|f| panic!("{fr:?}: {f:?}"));
        let b = body(&s, e);
        b.validate_solid().unwrap();
        assert_eq!(b.face_count(), 6, "{fr:?}");
        // Frustum: h / 3 (A1 + A2 + sqrt(A1 A2)) = 1000 / 3 (12 + 3 + 6) m².
        assert!((b.volume() - 7.0e9).abs() < 1e3, "{fr:?}: {}", b.volume());
    }
    // Per-axis factors that lift one corner only out of plane: z scale about
    // a point off the top folds it.
    let mut s = session();
    let e = boxed(&mut s);
    let v = top_vertex(&body(&s, e));
    run(
        &mut s,
        "scale_geometry",
        json!({"element": e, "vertices": [v], "center": {"x":0,"y":0,"z":0}, "factors": [1.0, 1.0, 1.5]}),
    )
    .unwrap();
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert_eq!(b.face_count(), 7);
    let r = run(
        &mut s,
        "scale_geometry",
        json!({"element": e, "vertices": [v], "center": {"x":0,"y":0,"z":0}, "factor": 0.0}),
    );
    assert_eq!(r.unwrap_err()[0].code, "ferro.ops.invalid_scale");
}

#[test]
fn scale_and_erase_edges() {
    let mut s = session();
    let e = boxed(&mut s);
    run(
        &mut s,
        "scale_elements",
        json!({"elements": [e], "center": {"x":0,"y":0,"z":0}, "factor": 2.0}),
    )
    .unwrap();
    assert!((body(&s, e).volume() - 8.0 * 1.2e10).abs() < 10.0);
    run(
        &mut s,
        "scale_elements",
        json!({"elements": [e], "center": {"x":0,"y":0,"z":0}, "factors": [0.5, 1.0, 1.0]}),
    )
    .unwrap();
    assert!((body(&s, e).volume() - 4.0 * 1.2e10).abs() < 10.0);
    assert!(run(
        &mut s,
        "scale_elements",
        json!({"elements": [e], "center": {"x":0,"y":0,"z":0}, "factor": 0.0})
    )
    .is_err());

    // Split the top, then erase the split line: the faces merge back.
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    run(&mut s, "imprint_face", json!({"element": e, "face": top, "points": [{"x":1000,"y":0,"z":2000},{"x":1000,"y":6000,"z":2000}]})).unwrap();
    assert_eq!(body(&s, e).face_count(), 7);
    let b = body(&s, e);
    let edge = b
        .edges()
        .find(|(_, a, b2)| {
            (a.x - 1000.0).abs() < 1e-6
                && (b2.x - 1000.0).abs() < 1e-6
                && a.z > 1999.0
                && b2.z > 1999.0
        })
        .unwrap()
        .0;
    let o = run(
        &mut s,
        "erase_edges",
        json!({"element": e, "edges": [edge]}),
    )
    .unwrap();
    assert_eq!(o.output["merged"], 1);
    let b = body(&s, e);
    assert_eq!(b.face_count(), 6);
    b.validate_solid().unwrap();
    // Erasing a box edge removes its two faces: the Form is open now.
    let edge = b.edges().next().unwrap().0;
    let o = run(
        &mut s,
        "erase_edges",
        json!({"element": e, "edges": [edge]}),
    )
    .unwrap();
    assert_eq!(o.output["removed_faces"], 2);
    assert!(!body(&s, e).is_closed());
}

#[test]
fn erase_faces_opens_the_form_then_deletes_it() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    run(&mut s, "erase_faces", json!({"element": e, "faces": [top]})).unwrap();
    let b = body(&s, e);
    assert_eq!(b.face_count(), 5);
    assert!(!b.is_closed());
    let all: Vec<FaceId> = b.face_ids().collect();
    let o = run(&mut s, "erase_faces", json!({"element": e, "faces": all})).unwrap();
    assert_eq!(o.output["deleted"], true);
    assert!(s.doc().get(e).is_none());
    assert!(run(&mut s, "erase_faces", json!({"element": e, "faces": [1]})).is_err());
}

#[test]
fn rotated_boxes_stay_valid_and_can_be_pushed() {
    // Regression: refitting planes after a rotation kept the old in-plane
    // axis, tilting side-face planes off their points (non_planar_face).
    for angle in [30.0, 45.0, 90.0, 1e-7, -137.5] {
        let mut s = session();
        let e = boxed(&mut s);
        run(
            &mut s,
            "rotate_elements",
            json!({"elements": [e], "center": {"x":0,"y":0,"z":0}, "angle": angle}),
        )
        .unwrap_or_else(|f| panic!("{angle}: {f:?}"));
        let b = body(&s, e);
        b.validate().unwrap();
        assert!((b.volume() - 4000.0 * 3000.0 * 1000.0).abs() < 1.0);
        let side = face_towards(&b, [1.0, 0.0, 0.0]);
        run(
            &mut s,
            "push_pull_face",
            json!({"element": e, "face": side, "distance": 500}),
        )
        .unwrap_or_else(|f| panic!("{angle}: {f:?}"));
        body(&s, e).validate().unwrap();
    }
}

fn half_disc_chain() -> crate::geom::CurveChain {
    use crate::geom::{Arc, Curve, CurveChain};
    use crate::math::Point3;
    let p = |x: f64, y: f64| Point3::new(x, y, 1000.0);
    let arc = Arc::from_three_points(p(1000.0, 0.0), p(2000.0, 1000.0), p(3000.0, 0.0)).unwrap();
    CurveChain::from_curves(vec![Curve::Arc(arc)]).unwrap()
}

#[test]
fn imprint_face_takes_curves_and_keeps_the_arc_one_curve_edge() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    let curves = serde_json::to_value(half_disc_chain()).unwrap();
    let o = run(
        &mut s,
        "imprint_face",
        json!({"element": e, "face": top, "curves": curves}),
    )
    .unwrap();
    assert_eq!(o.output["faces"].as_array().unwrap().len(), 2);
    let ce: crate::topo::CurveEdgeId =
        serde_json::from_value(o.output["curve_edges"][0].clone()).unwrap();
    assert_eq!(o.output["lineage"]["curve_edges_created"][0][0], json!(ce));
    // Push / pull the half disc 300 mm: the arc at its foot stays one curve edge.
    let half: FaceId = serde_json::from_value(o.output["new_faces"][0].clone()).unwrap();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": e, "face": half, "distance": 300}),
    )
    .unwrap();
    let b = body(&s, e);
    b.validate_solid().unwrap();
    assert!(b.curve_edge(ce).is_ok());
    // One undo restores the plain box (no curve edges).
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(body(&s, e).curve_edges().count(), 0);
}

#[test]
fn imprint_face_needs_exactly_one_of_points_and_curves() {
    let curves = serde_json::to_value(half_disc_chain()).unwrap();
    let pts = json!([{"x":1000,"y":0,"z":1000},{"x":1000,"y":3000,"z":1000}]);
    let both = json!({"element": 1, "face": 1, "points": pts, "curves": curves});
    let neither = json!({"element": 1, "face": 1});
    assert!(AnyCommand::from_tool("imprint_face", &both).is_err());
    assert!(AnyCommand::from_tool("imprint_face", &neither).is_err());
    assert!(AnyCommand::from_tool(
        "imprint_face",
        &json!({"element": 1, "face": 1, "points": pts})
    )
    .is_ok());
    assert!(AnyCommand::from_tool(
        "imprint_face",
        &json!({"element": 1, "face": 1, "curves": curves})
    )
    .is_ok());
    // A command written before `curves` existed still reads back the same.
    let old = AnyCommand::from_tool(
        "imprint_face",
        &json!({"element": 1, "face": 1, "points": pts, "closed": false}),
    )
    .unwrap();
    let back: AnyCommand = serde_json::from_value(serde_json::to_value(&old).unwrap()).unwrap();
    assert_eq!(back, old);
    assert!(!serde_json::to_string(&old).unwrap().contains("curves"));
}

#[test]
fn circle_on_a_face_is_one_closed_curve_edge_down_to_short_curve_tol() {
    let mut s = session();
    let e = boxed(&mut s);
    let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
    let o = run(&mut s, "create_circle", json!({"center": {"x":2000,"y":1500,"z":1000}, "radius": 600, "segments": 24, "element": e, "face": top})).unwrap();
    let b = body(&s, e);
    let ce: crate::topo::CurveEdgeId =
        serde_json::from_value(o.output["curve_edges"][0].clone()).unwrap();
    assert_eq!(b.curve_edge(ce).unwrap().edges.len(), 24);
    // Tolerance edge: radius 0.5 mm as a hexagon has edges of exactly
    // SHORT_CURVE_TOL. The big top face keeps its id.
    let o = run(&mut s, "create_circle", json!({"center": {"x":500,"y":500,"z":1000}, "radius": 0.5, "segments": 6, "element": e, "face": top})).unwrap();
    assert_eq!(o.output["curve_edges"].as_array().unwrap().len(), 1);
    body(&s, e).validate_solid().unwrap();
    // Just below: refused with the documented code.
    let f = run(&mut s, "create_circle", json!({"center": {"x":3500,"y":500,"z":1000}, "radius": 0.49, "segments": 6, "element": e, "face": top})).unwrap_err();
    assert_eq!(f[0].code, "ferro.geom.short_curve");
}

/// The Form commands on an instance of a Direct family (ADR 0030 amendment 3
/// §11): picks and vectors in the instance's model frame edit the family's
/// form, every instance changes, one undo restores both.
mod family_direct {
    use super::super::scenario_common_tests::{id, kernel_session, p, run, try_run};
    use super::super::*;
    use crate::math::{tol, Point3, Vec3};
    use crate::model::family::{self, codes};
    use crate::model::{ElementId, FamilyInstance};
    use crate::topo::FaceId;
    use serde_json::{json, Value};

    struct Fx {
        s: Session,
        wall: ElementId,
        family: ElementId,
        /// Not flipped; made Direct through.
        a: ElementId,
        /// Flipped hand and facing; every command goes through it.
        b: ElementId,
    }

    fn inst(s: &Session, e: ElementId) -> &FamilyInstance {
        s.doc().get(e).and_then(|e| e.as_family_instance()).unwrap()
    }

    /// Two door instances on walls turned `deg`, 5 km from the origin.
    fn fx(deg: f64, direct: bool) -> Fx {
        let mut s = kernel_session();
        let l1 = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ));
        let (o, r) = (5.0e6, 6000.0);
        let (sn, cs) = deg.to_radians().sin_cos();
        let mut walls = Vec::new();
        for dx in [0.0, 20_000.0] {
            walls.push(id(&run(
                &mut s,
                "create_wall",
                json!({"start": p(o + dx, o, 0.0), "end": p(o + dx + r * cs, o + r * sn, 0.0),
                       "level": l1, "height": 3000}),
            )));
        }
        // The door as a bare leaf (no frame, pulls or handles): the edits
        // below spin and push its leaf face, which those would block.
        let mut pkg = serde_json::to_value(family::basic_door().unwrap()).unwrap();
        if let Some(forms) = pkg["family"]["forms"].as_array_mut() {
            forms.retain(|f| {
                f["name"].as_str().is_none_or(|n| {
                    n != "frame" && !n.starts_with("pull_") && !n.starts_with("handle_")
                })
            });
        }
        let out = run(&mut s, "load_family", json!({ "family": pkg }));
        let family: ElementId = serde_json::from_value(out.output["family"].clone()).unwrap();
        let t: Vec<ElementId> = serde_json::from_value(out.output["types"].clone()).unwrap();
        let place = |s: &mut Session, k: usize| {
            let dx = 20_000.0 * k as f64;
            id(&run(
                s,
                "place_family_instance",
                json!({"type": t[0], "point": p(o + dx + 0.5 * r * cs, o + 0.5 * r * sn, 0.0),
                       "host": {"element": walls[k]}}),
            ))
        };
        let (a, b) = (place(&mut s, 0), place(&mut s, 1));
        run(
            &mut s,
            "set_family_instance",
            json!({"element": b, "flip_hand": true, "flip_facing": true}),
        );
        if direct {
            run(
                &mut s,
                "set_geometry_source",
                json!({"element": a, "source": "direct"}),
            );
        }
        Fx {
            s,
            wall: walls[0],
            family,
            a,
            b,
        }
    }

    /// The face of `e` whose model normal is `e`'s model facing.
    fn front(s: &Session, e: ElementId) -> FaceId {
        let i = inst(s, e);
        let facing = i.to_model_vector(Vec3::Y);
        i.geometry
            .face_ids()
            .find(|f| {
                i.geometry
                    .face_normal(*f)
                    .is_ok_and(|n| (n.as_vec() - facing).length() < 1e-6)
            })
            .expect("front face")
    }

    fn pt(q: Point3) -> Value {
        p(q.x, q.y, q.z)
    }

    fn faces(s: &Session, e: ElementId) -> usize {
        inst(s, e).geometry.face_count()
    }

    fn vol(s: &Session, e: ElementId) -> f64 {
        inst(s, e).geometry.volume()
    }

    /// `tool` through `b` changes `a` and `b` alike; one undo restores the
    /// document exactly.
    fn both_change(f: &mut Fx, tool: &str, args: Value) -> Outcome {
        let before = f.s.doc().clone();
        let depth = f.s.undo_depth();
        let (fa, fb, va, vb) = (
            faces(&f.s, f.a),
            faces(&f.s, f.b),
            vol(&f.s, f.a),
            vol(&f.s, f.b),
        );
        let o = run(&mut f.s, tool, args);
        assert_eq!(o.output["family"], json!(f.family), "{tool}: {}", o.output);
        assert_eq!(f.s.undo_depth(), depth + 1, "{tool}: one undo step");
        let changed = |s: &Session, e, fc, v: f64| faces(s, e) != fc || (vol(s, e) - v).abs() > 1.0;
        assert!(
            changed(&f.s, f.a, fa, va) && changed(&f.s, f.b, fb, vb),
            "{tool}: both change"
        );
        assert_eq!(faces(&f.s, f.a), faces(&f.s, f.b), "{tool}");
        // Volumes 5 km out carry rounding of about 1e-9 of the volume.
        let (da, db) = (vol(&f.s, f.a) - va, vol(&f.s, f.b) - vb);
        assert!((da - db).abs() <= 1e-6 * va.abs(), "{tool}: {da} vs {db}");
        f.s.undo().unwrap();
        assert_eq!(f.s.doc(), &before, "{tool}: undo restores both");
        f.s.redo().unwrap();
        o
    }

    #[test]
    fn form_commands_edit_a_direct_family_through_its_instance() {
        for deg in [30.0, 45.0] {
            let mut f = fx(deg, true);
            let (a, b) = (f.a, f.b);
            let face = front(&f.s, b);
            // Ids are the family form's: the same face is a's front too.
            assert_eq!(front(&f.s, a), face, "{deg}");
            let facing = inst(&f.s, b).to_model_vector(Vec3::Y);

            // move_geometry: a model vector along b's facing moves b's face by it.
            let pts0 = inst(&f.s, b).geometry.face_points(face).unwrap();
            let pull = facing * 50.0;
            both_change(
                &mut f,
                "move_geometry",
                json!({"element": b, "faces": [face], "vector": pt(Point3::ORIGIN + pull)}),
            );
            let pts1 = inst(&f.s, b).geometry.face_points(face).unwrap();
            for (q0, q1) in pts0.iter().zip(&pts1) {
                assert!(
                    ((*q1 - *q0) - pull).length() < tol::VERTEX_TOL,
                    "{deg}: moved by the model vector"
                );
            }

            // offset_face on the pick of b.
            let o = both_change(
                &mut f,
                "offset_face",
                json!({"element": b, "face": face, "distance": 40}),
            );
            assert_eq!(o.output["new_faces"].as_array().unwrap().len(), 1, "{deg}");
            f.s.undo().unwrap();

            // imprint_face with model points on b's face: a line edge to edge.
            let q = inst(&f.s, b).geometry.face_points(face).unwrap();
            let mid = |u: Point3, v: Point3| u + (v - u) * 0.5;
            let (m0, m1) = (mid(q[0], q[1]), mid(q[2], q[3]));
            let o = both_change(
                &mut f,
                "imprint_face",
                json!({"element": b, "face": face, "points": [pt(m0), pt(m1)]}),
            );
            assert_eq!(
                o.output["new_faces"].as_array().unwrap().len(),
                1,
                "{deg}: {}",
                o.output
            );
            // erase_edges: the new edge merges the face back.
            let near = |u: Point3, v: Point3| u.distance_to(v) < tol::VERTEX_TOL;
            let new_edge = inst(&f.s, b)
                .geometry
                .edges()
                .find(|(_, u, v)| (near(*u, m0) && near(*v, m1)) || (near(*u, m1) && near(*v, m0)))
                .expect("the imprinted edge")
                .0;
            let o = both_change(
                &mut f,
                "erase_edges",
                json!({"element": b, "edges": [new_edge]}),
            );
            assert_eq!(o.output["merged"], json!(1), "{deg}: {}", o.output);
            f.s.undo().unwrap();
            f.s.undo().unwrap();

            // imprint_face with curves: an arc edge to edge, given in b's model frame.
            let bulge =
                facing.cross(m1 - m0).normalize().unwrap().as_vec() * (0.1 * (m1 - m0).length());
            let arc = crate::geom::Arc::from_three_points(m0, mid(m0, m1) + bulge, m1).unwrap();
            let chain =
                crate::geom::CurveChain::from_curves(vec![crate::geom::Curve::Arc(arc)]).unwrap();
            let o = both_change(
                &mut f,
                "imprint_face",
                json!({"element": b, "face": face, "curves": serde_json::to_value(&chain).unwrap()}),
            );
            assert_eq!(
                o.output["curve_edges"].as_array().unwrap().len(),
                1,
                "{deg}: {}",
                o.output
            );
            f.s.undo().unwrap();

            // erase_faces: one half of an edge-to-edge split.
            let o = run(
                &mut f.s,
                "imprint_face",
                json!({"element": b, "face": face, "points": [pt(m0), pt(m1)]}),
            );
            let half: FaceId = serde_json::from_value(o.output["new_faces"][0].clone()).unwrap();
            let r = try_run(
                &mut f.s,
                "erase_faces",
                json!({"element": b, "faces": [half]}),
            );
            match r {
                Ok(o) => {
                    assert_eq!(o.output["family"], json!(f.family));
                    assert!(
                        inst(&f.s, a).geometry.face(half).is_err()
                            && inst(&f.s, b).geometry.face(half).is_err()
                    );
                    f.s.undo().unwrap();
                }
                Err(e) => panic!("{deg}: erase_faces {e:?}"),
            }
            f.s.undo().unwrap();

            // Erasing every face keeps the family and refuses the edit.
            let all: Vec<FaceId> = inst(&f.s, a).geometry.face_ids().collect();
            let before = f.s.doc().clone();
            let e =
                try_run(&mut f.s, "erase_faces", json!({"element": b, "faces": all})).unwrap_err();
            assert_eq!(e[0].code, codes::INVALID_DEFINITION, "{deg}");
            assert_eq!(f.s.doc(), &before);
        }
    }

    #[test]
    fn rotate_and_scale_geometry_edit_a_direct_family_through_its_instance() {
        for deg in [30.0, 45.0] {
            let mut f = fx(deg, true);
            let b = f.b;
            let face = front(&f.s, b);
            let facing = inst(&f.s, b).to_model_vector(Vec3::Y);
            let q = inst(&f.s, b).geometry.face_points(face).unwrap();
            let n = q.len() as f64;
            let c = Point3::new(
                q.iter().map(|p| p.x).sum::<f64>() / n,
                q.iter().map(|p| p.y).sum::<f64>() / n,
                q.iter().map(|p| p.z).sum::<f64>() / n,
            );

            // rotate_geometry: the front face spins 15° about its own normal (model frame).
            let o = both_change(
                &mut f,
                "rotate_geometry",
                json!({"element": b, "faces": [face], "center": pt(c), "axis": pt(Point3::ORIGIN + facing), "angle": 15f64.to_radians()}),
            );
            assert!(
                !o.output["folded_faces"].as_array().unwrap().is_empty(),
                "{deg}: sides fold"
            );
            let g = &inst(&f.s, b).geometry;
            let n1 = g.face_normal(face).unwrap().as_vec();
            assert!(
                (n1 - facing).length() < 1e-6,
                "{deg}: the face stays in its plane"
            );
            let q1 = g.face_points(face).unwrap();
            let r = |p: &Point3| (*p - c).length();
            for (p0, p1) in q.iter().zip(&q1) {
                assert!(
                    (r(p0) - r(p1)).abs() < tol::VERTEX_TOL,
                    "{deg}: corners keep their distance"
                );
                let turned = (*p0 - c).cross(*p1 - c).dot(facing);
                assert!(
                    turned > 0.0,
                    "{deg}: counter-clockwise about the model axis"
                );
            }
            f.s.undo().unwrap();

            // scale_geometry: a front edge 2× about its midpoint (model frame).
            let near = |u: Point3, v: Point3| u.distance_to(v) < tol::VERTEX_TOL;
            let (edge, u, v) = inst(&f.s, b)
                .geometry
                .edges()
                .find(|(_, u, v)| {
                    (near(*u, q[0]) && near(*v, q[1])) || (near(*u, q[1]) && near(*v, q[0]))
                })
                .expect("a front edge");
            let mid = u + (v - u) * 0.5;
            both_change(
                &mut f,
                "scale_geometry",
                json!({"element": b, "edges": [edge], "center": pt(mid), "factor": 2.0}),
            );
            let (u1, v1) = inst(&f.s, b)
                .geometry
                .edges()
                .find(|(e, _, _)| *e == edge)
                .map(|(_, u, v)| (u, v))
                .unwrap();
            assert!(
                ((u1.distance_to(v1)) - 2.0 * u.distance_to(v)).abs() < tol::VERTEX_TOL,
                "{deg}: the edge doubled in b's model frame"
            );
            assert!(near(u1 + (v1 - u1) * 0.5, mid), "{deg}: about its midpoint");
        }
    }

    #[test]
    fn form_commands_refuse_a_parametric_family_and_other_elements() {
        let mut f = fx(30.0, false);
        let face = front(&f.s, f.b);
        let before = f.s.doc().clone();
        let e = try_run(
            &mut f.s,
            "move_geometry",
            json!({"element": f.b, "faces": [face], "vector": p(0.0, 0.0, 50.0)}),
        )
        .unwrap_err();
        assert_eq!(e[0].code, codes::NOT_DIRECT);
        assert_eq!(e[0].elements, vec![f.b]);
        let e = try_run(
            &mut f.s,
            "offset_face",
            json!({"element": f.wall, "face": face, "distance": 40}),
        )
        .unwrap_err();
        assert_eq!(e[0].code, "ferro.model.not_a_form");
        assert_eq!(f.s.doc(), &before);
    }
}

// ------------------------------- imprint across soft edges (amendment 4 §2)

mod soft_sides {
    use super::*;
    use crate::algo::{assemble_kernel_result, FaceSource, KernelFace, KernelResult};
    use crate::math::{Angle, Point3, Transform, UnitVec3, Vec3};
    use crate::model::{ElementBody, Form};
    use crate::topo::EdgeId;

    const SIDES: usize = 8;
    const R: f64 = 1000.0;
    const H: f64 = 1000.0;
    const PLACES: [(f64, f64); 3] = [(0.0, 0.0), (30.0, 0.0), (45.0, 5.0e6)];

    fn place(deg: f64, far: f64) -> Transform {
        Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
            .then(&Transform::translation(Vec3::new(far, far, 0.0)))
    }

    fn on_side(t: &Transform, k: usize, z: f64) -> Point3 {
        let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
        t.apply(Point3::new(R * a.cos(), R * a.sin(), z))
    }

    fn edge_at(b: &Body, p: Point3, q: Point3) -> EdgeId {
        let near = |a: Point3, c: Point3| a.distance_to(c) < 1e-3;
        b.edges()
            .find(|(_, a, c)| (near(*a, p) && near(*c, q)) || (near(*a, q) && near(*c, p)))
            .map(|(e, _, _)| e)
            .unwrap_or_else(|| panic!("no edge {p:?} {q:?}"))
    }

    /// A session with one Form: an 8-sided prism, placed, its side edges
    /// softened by `soften_edges`.
    fn soft_prism(t: &Transform) -> (Session, ElementId) {
        let b = prism_body(t);
        let mut s = session();
        let e = boxed(&mut s);
        let mut doc = s.doc().clone();
        let mut el = doc.get(e).cloned().unwrap();
        el.body = ElementBody::Form(Form::new(b));
        doc.put(el);
        let mut s = Session::new(doc, Box::new(SequentialIds::new(1_765_000_000_000)));
        let b = body(&s, e);
        let sides: Vec<EdgeId> = (0..SIDES)
            .map(|k| edge_at(&b, on_side(t, k, 0.0), on_side(t, k, H)))
            .collect();
        run(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": sides}),
        )
        .unwrap();
        (s, e)
    }

    /// The 8-sided prism (radius `R`, height `H`), placed, every edge hard.
    fn prism_body(t: &Transform) -> Body {
        let mut pts = Vec::new();
        for z in [0.0, H] {
            for k in 0..SIDES {
                let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
                pts.push(Point3::new(R * a.cos(), R * a.sin(), z));
            }
        }
        let mut faces = vec![
            (0..SIDES).rev().collect::<Vec<_>>(),
            (SIDES..2 * SIDES).collect(),
        ];
        for k in 0..SIDES {
            faces.push(vec![k, (k + 1) % SIDES, SIDES + (k + 1) % SIDES, SIDES + k]);
        }
        let (mut b, _) = Body::from_polygons(&pts, &faces).unwrap();
        b.transform(t);
        b
    }

    fn side0(b: &Body, t: &Transform) -> FaceId {
        let a = std::f64::consts::TAU / (2.0 * SIDES as f64);
        let d = t.apply_vec(Vec3::new(a.cos(), a.sin(), 0.0));
        face_towards(b, [d.x, d.y, d.z])
    }

    fn pts(p: &[Point3]) -> Value {
        json!(p
            .iter()
            .map(|q| json!({"x": q.x, "y": q.y, "z": q.z}))
            .collect::<Vec<_>>())
    }

    fn snapshot(s: &Session) -> String {
        serde_json::to_string(s.doc()).unwrap()
    }

    #[test]
    fn imprint_across_soft_sides_refusals_change_nothing_and_undo_restores_the_flags() {
        for (deg, far) in PLACES {
            let what = format!("{deg}° {far}");
            let t = place(deg, far);
            let (mut s, e) = soft_prism(&t);
            let before = snapshot(&s);
            assert_eq!(body(&s, e).soft_edges().count(), SIDES, "{what}");
            let f = side0(&body(&s, e), &t);
            let (a, c) = (on_side(&t, 0, 500.0), on_side(&t, 1, 400.0));
            // Off the side's plane by 5 mm: refused, nothing changes.
            let off = c + body(&s, e).face_normal(f).unwrap().as_vec() * 5.0;
            let r = run(
                &mut s,
                "imprint_face",
                json!({"element": e, "face": f, "points": pts(&[a, off])}),
            );
            assert!(r.is_err(), "{what}: off-plane refused");
            assert_eq!(snapshot(&s), before, "{what}: off-plane leaves the flags");
            // 0.1 mm from a corner: the piece of side 0 is shorter than
            // SHORT_CURVE_TOL, so the transaction refuses it.
            let near = on_side(&t, 0, 0.1);
            let r = run(
                &mut s,
                "imprint_face",
                json!({"element": e, "face": f, "points": pts(&[near, c])}),
            );
            assert_eq!(r.unwrap_err()[0].code, "ferro.geom.short_curve", "{what}");
            assert_eq!(snapshot(&s), before, "{what}: short piece leaves the flags");
            // Accepted: the line and the split sides' pieces are drawn.
            run(
                &mut s,
                "imprint_face",
                json!({"element": e, "face": f, "points": pts(&[a, c])}),
            )
            .unwrap();
            let b = body(&s, e);
            let line = edge_at(&b, a, c);
            assert!(!b.is_soft(line) && !b.is_hidden(line), "{what}: line drawn");
            assert_eq!(b.soft_edges().count(), SIDES - 2, "{what}");
            s.undo().unwrap();
            assert_eq!(snapshot(&s), before, "{what}: undo restores the soft sides");
            s.redo().unwrap();
            assert_eq!(body(&s, e).soft_edges().count(), SIDES - 2, "{what}: redo");
        }
    }

    /// The face of `b` whose outward normal is nearest `d`.
    fn facing(b: &Body, d: Vec3) -> FaceId {
        face_towards(b, [d.x, d.y, d.z])
    }

    /// `a` minus a box `b` that takes away everything above `z = c`, as a
    /// kernel returns it: `a`'s bottom and its sides cut at `c`, capped by
    /// `b`'s bottom face; then the soft edges as `Kernel::boolean` sets them.
    fn cut_above(a: &Body, t: &Transform, c: f64) -> KernelResult {
        let corners = [
            [-2.0, -2.0, c],
            [2.0, -2.0, c],
            [2.0, 2.0, c],
            [-2.0, 2.0, c],
            [-2.0, -2.0, 2.0 * H],
            [2.0, -2.0, 2.0 * H],
            [2.0, 2.0, 2.0 * H],
            [-2.0, 2.0, 2.0 * H],
        ]
        .map(|q| Point3::new(q[0] * R, q[1] * R, q[2]));
        let box_faces = [
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ];
        let (mut b, _) = Body::from_polygons(&corners, &box_faces).unwrap();
        b.transform(t);
        let side_face = |k: usize| {
            let m = std::f64::consts::TAU * (k as f64 + 0.5) / SIDES as f64;
            facing(a, t.apply_vec(Vec3::new(m.cos(), m.sin(), 0.0)))
        };
        let mut faces = vec![
            KernelFace {
                loops: vec![(0..SIDES).rev().map(|k| on_side(t, k, 0.0)).collect()],
                sources: vec![FaceSource::FromA(facing(a, -Vec3::Z))],
            },
            KernelFace {
                loops: vec![(0..SIDES).map(|k| on_side(t, k, c)).collect()],
                sources: vec![FaceSource::FromB(facing(&b, -Vec3::Z))],
            },
        ];
        for k in 0..SIDES {
            let j = (k + 1) % SIDES;
            faces.push(KernelFace {
                loops: vec![vec![
                    on_side(t, k, 0.0),
                    on_side(t, j, 0.0),
                    on_side(t, j, c),
                    on_side(t, k, c),
                ]],
                sources: vec![FaceSource::FromA(side_face(k))],
            });
        }
        let mut r = assemble_kernel_result(a, &faces).unwrap();
        r.keep_operand_soft_edges(a, &b).unwrap();
        r
    }

    #[test]
    fn a_boolean_cut_across_soft_sides_keeps_them_soft_and_its_cut_lines_hard() {
        for (deg, far) in PLACES {
            let t = place(deg, far);
            // Through the middle; and 0.5 × VERTEX_TOL under the top, which
            // lands on the top corners (the seams stay whole).
            for c in [600.0, H - 0.5 * crate::math::tol::VERTEX_TOL] {
                let what = format!("{deg}° {far} c {c}");
                let mut a = prism_body(&t);
                let seams: Vec<EdgeId> = (0..SIDES)
                    .map(|k| edge_at(&a, on_side(&t, k, 0.0), on_side(&t, k, H)))
                    .collect();
                a.set_soft(&seams, true).unwrap();
                // A seam made hard again stays hard through the cut.
                a.set_soft(&seams[..1], false).unwrap();
                let r = cut_above(&a, &t, c);
                r.body.validate_solid().unwrap();
                // Within VERTEX_TOL of the top the cut lands on the corners.
                let c = if H - c < crate::math::tol::VERTEX_TOL {
                    H
                } else {
                    c
                };
                for k in 0..SIDES {
                    let seam = edge_at(&r.body, on_side(&t, k, 0.0), on_side(&t, k, c));
                    assert_eq!(r.body.is_soft(seam), k > 0, "{what}: seam {k}");
                    let j = (k + 1) % SIDES;
                    for z in [0.0, c] {
                        let rim = edge_at(&r.body, on_side(&t, k, z), on_side(&t, j, z));
                        assert!(
                            !r.body.is_soft(rim) && !r.body.is_hidden(rim),
                            "{what}: rim {k} at {z} drawn"
                        );
                    }
                }
                assert_eq!(r.body.soft_edges().count(), SIDES - 1, "{what}");
                assert_eq!(r.body.hidden_edges().count(), 0, "{what}");
            }
        }
    }
}

#[test]
fn imprint_face_refusals_off_the_face_or_splitting_nothing_change_nothing() {
    for (x, y) in [(0.0, 0.0), (5.0e6, 5.0e6)] {
        let mut s = session();
        let o = run(
            &mut s,
            "create_box",
            json!({"origin": {"x": x, "y": y, "z": 0}, "width": 4000, "depth": 3000, "height": 1000}),
        )
        .unwrap();
        let e: ElementId = serde_json::from_value(o.output["element"].clone()).unwrap();
        let top = face_towards(&body(&s, e), [0.0, 0.0, 1.0]);
        let before = serde_json::to_string(s.doc()).unwrap();
        // 0.5 mm above the top at one end: refused, document unchanged.
        let r = run(
            &mut s,
            "imprint_face",
            json!({"element": e, "face": top, "points": [
                {"x": x + 1500.0, "y": y, "z": 1000.0},
                {"x": x + 1500.0, "y": y + 3000.0, "z": 1000.5}]}),
        );
        let f = r.unwrap_err();
        assert_eq!(f[0].code, "ferro.geom.not_planar", "{x}: {f:?}");
        assert_eq!(serde_json::to_string(s.doc()).unwrap(), before, "{x}");
        // A line inside the top that reaches no edge splits nothing.
        let r = run(
            &mut s,
            "imprint_face",
            json!({"element": e, "face": top, "points": [
                {"x": x + 1000.0, "y": y + 1000.0, "z": 1000.0},
                {"x": x + 2000.0, "y": y + 2000.0, "z": 1000.0}]}),
        );
        let f = r.unwrap_err();
        assert_eq!(f[0].code, "ferro.geom.degenerate", "{x}: {f:?}");
        assert_eq!(serde_json::to_string(s.doc()).unwrap(), before, "{x}");
    }
}

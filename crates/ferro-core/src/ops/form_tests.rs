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

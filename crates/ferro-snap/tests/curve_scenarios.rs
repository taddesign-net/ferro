//! Snapping on model curves (ADR 0014 §8.6, M7-7.11.9): each curve kind on
//! a line, an arc and a NURBS curve through the full `snap` query, true
//! and apparent intersections, the tolerance edge and the 1 000-curve
//! budget.

use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::{Document, Point3, Session, UnitVec3};
use ferro_snap::*;
use serde_json::{json, Value};

/// Plan view, 1 px = 10 mm, screen y down = model -y.
struct Top;
impl Projector for Top {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
    }
}

fn pt(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

fn doc(curves: &[Value]) -> Document {
    let mut s = Session::new(Document::new("curves"), Box::new(SequentialIds::new(1)));
    for args in curves {
        s.execute(
            AnyCommand::from_tool("create_model_curve", args).expect("args"),
            &ExecContext::user(),
        )
        .expect("curve");
    }
    s.doc().clone()
}

fn at(sc: &SnapScene, x: f64, y: f64, anchor: Option<Point3>) -> SnapResult {
    let ray = Ray {
        origin: Point3::new(x, y, 100_000.0),
        dir: -UnitVec3::Z,
    };
    let c = Top.project(Point3::new(x, y, 0.0)).expect("projects");
    let set = SnapSettings {
        axes: false,
        ..Default::default()
    };
    snap(sc, &ray, c, &Top, anchor, &set).expect("a snap")
}

fn line(a: [f64; 2], b: [f64; 2]) -> Value {
    json!({"curves": [{"start": pt(a[0], a[1], 0.0), "end": pt(b[0], b[1], 0.0)}]})
}

/// A circle of radius `r` about (cx, cy) as two half arcs.
fn circle(cx: f64, cy: f64, r: f64) -> Value {
    json!({"curves": [
        {"start": pt(cx + r, cy, 0.0), "mid": pt(cx, cy + r, 0.0), "end": pt(cx - r, cy, 0.0)},
        {"start": pt(cx - r, cy, 0.0), "mid": pt(cx, cy - r, 0.0), "end": pt(cx + r, cy, 0.0)}]})
}

/// The arc of radius `r` about (cx, cy) from -45° to 135° (its length
/// midpoint at 45°, quadrants at 0° and 90°).
fn tilted_arc(cx: f64, cy: f64, r: f64) -> Value {
    let p = |deg: f64| {
        let a = deg.to_radians();
        pt(cx + r * a.cos(), cy + r * a.sin(), 0.0)
    };
    json!({"curves": [{"start": p(-45.0), "mid": p(45.0), "end": p(135.0)}]})
}

fn spline() -> Value {
    json!({"control_points": [pt(0.0, 0.0, 0.0), pt(1000.0, 2000.0, 0.0), pt(2000.0, -1000.0, 0.0),
        pt(3000.0, 1000.0, 0.0), pt(4000.0, 0.0, 0.0)], "degree": 3})
}

#[test]
fn ends_and_length_midpoint_on_a_line_arc_and_nurbs() {
    let sc = SnapScene::from_document(&doc(&[line([0.0, 0.0], [3000.0, 0.0])]), &[]);
    assert_eq!(at(&sc, 2995.0, 30.0, None).kind, SnapKind::Endpoint);
    let m = at(&sc, 1530.0, 20.0, None);
    assert_eq!(m.kind, SnapKind::Midpoint);
    assert!(m.point.is_almost_equal(Point3::new(1500.0, 0.0, 0.0)));
    let o = at(&sc, 800.0, 30.0, None);
    assert_eq!(o.kind, SnapKind::OnEdge);
    assert!(o.element.is_some());

    let sc = SnapScene::from_document(&doc(&[spline()]), &[]);
    let e = at(&sc, 4010.0, 10.0, None);
    assert_eq!(e.kind, SnapKind::Endpoint);
    assert!(e.point.is_almost_equal(Point3::new(4000.0, 0.0, 0.0)));
    let mid = sc
        .points
        .iter()
        .find(|p| p.kind == SnapKind::Midpoint)
        .expect("midpoint")
        .point;
    let r = at(&sc, mid.x + 20.0, mid.y + 20.0, None);
    assert_eq!(r.kind, SnapKind::Midpoint);
    let knot = sc
        .points
        .iter()
        .find(|p| p.kind == SnapKind::Knot)
        .expect("knot")
        .point;
    assert_eq!(
        at(&sc, knot.x + 15.0, knot.y - 15.0, None).kind,
        SnapKind::Knot
    );
}

#[test]
fn centre_and_quadrants_of_an_arc() {
    let sc = SnapScene::from_document(&doc(&[tilted_arc(5000.0, 5000.0, 2000.0)]), &[]);
    let c = at(&sc, 5020.0, 4980.0, None);
    assert_eq!(c.kind, SnapKind::Center);
    assert!(c.point.is_almost_equal(Point3::new(5000.0, 5000.0, 0.0)));
    let q = at(&sc, 5010.0, 7030.0, None);
    assert_eq!(q.kind, SnapKind::Quadrant);
    assert!(q.point.is_almost_equal(Point3::new(5000.0, 7000.0, 0.0)));
    assert_eq!(at(&sc, 7010.0, 4990.0, None).kind, SnapKind::Quadrant);
    // 180° and 270° are off the arc.
    assert_ne!(at(&sc, 3000.0, 5000.0, None).kind, SnapKind::Quadrant);
    let m = at(&sc, 6414.0, 6414.0, None);
    assert_eq!(m.kind, SnapKind::Midpoint);
    // Where a quadrant is also an end, the endpoint ranks first.
    let sc = SnapScene::from_document(&doc(&[circle(5000.0, 5000.0, 2000.0)]), &[]);
    assert_eq!(at(&sc, 3010.0, 5010.0, None).kind, SnapKind::Endpoint);
}

#[test]
fn intersection_of_two_crossing_curves() {
    let sc = SnapScene::from_document(
        &doc(&[line([0.0, 0.0], [4000.0, 4000.0]), circle(0.0, 0.0, 3000.0)]),
        &[],
    );
    let h = 3000.0 * std::f64::consts::FRAC_1_SQRT_2;
    let r = at(&sc, h + 40.0, h - 20.0, None);
    assert_eq!(r.kind, SnapKind::Intersection, "{r:?}");
    // On the display polyline of the arc: within its 0.5 mm chord.
    assert!(
        r.point.distance_to(Point3::new(h, h, 0.0)) < 0.5,
        "{:?}",
        r.point
    );
}

#[test]
fn apparent_intersection_takes_the_nearer_curve() {
    // Two lines that cross in plan but 1 m apart in height.
    let d = doc(&[
        json!({"curves": [{"start": pt(0.0, 0.0, 0.0), "end": pt(4000.0, 0.0, 0.0)}]}),
        json!({"curves": [{"start": pt(2000.0, -2000.0, 1000.0), "end": pt(2000.0, 2000.0, 1000.0)}]}),
    ]);
    let sc = SnapScene::from_document(&d, &[]);
    let r = at(&sc, 2030.0, 30.0, None);
    assert_eq!(r.kind, SnapKind::Intersection);
    // Seen from above, the upper line is nearer the camera.
    assert!(
        r.point.is_almost_equal(Point3::new(2000.0, 0.0, 1000.0)),
        "{:?}",
        r.point
    );
}

#[test]
fn consecutive_segments_of_one_curve_are_no_intersection() {
    let sc = SnapScene::from_document(&doc(&[circle(0.0, 0.0, 3000.0)]), &[]);
    let p = Point3::new(3000.0 * 0.3f64.cos(), 3000.0 * 0.3f64.sin(), 0.0);
    let r = at(&sc, p.x - 20.0, p.y, None);
    assert_eq!(r.kind, SnapKind::OnEdge, "{r:?}");
}

#[test]
fn tangent_and_perpendicular_from_the_anchor() {
    let sc = SnapScene::from_document(&doc(&[circle(0.0, 0.0, 1000.0)]), &[]);
    let a = Point3::new(2000.0, 0.0, 0.0);
    let want = Point3::new(500.0, 1000.0 * 60f64.to_radians().sin(), 0.0);
    let r = at(&sc, want.x + 30.0, want.y + 30.0, Some(a));
    assert_eq!(r.kind, SnapKind::Tangent, "{r:?}");
    assert!(r.point.distance_to(want) < 1e-6);
    // Perpendicular foot from the anchor onto a line.
    let sc = SnapScene::from_document(&doc(&[line([0.0, 0.0], [4000.0, 0.0])]), &[]);
    let r = at(&sc, 1230.0, 40.0, Some(Point3::new(1200.0, 3000.0, 0.0)));
    assert_eq!(r.kind, SnapKind::PerpendicularFoot, "{r:?}");
    assert!(r.point.is_almost_equal(Point3::new(1200.0, 0.0, 0.0)));
    // Perpendicular foot onto a NURBS curve: the line to it meets the
    // curve at a right angle.
    let d = doc(&[spline()]);
    let sc = SnapScene::from_document(&d, &[]);
    let anchor = Point3::new(1500.0, 2500.0, 0.0);
    let c = &sc.curves[0].curve;
    let t = c.closest_param(anchor);
    let foot = c.point_at(t);
    let r = at(&sc, foot.x + 20.0, foot.y + 20.0, Some(anchor));
    assert_eq!(r.kind, SnapKind::PerpendicularFoot, "{r:?}");
    let tan = c.tangent_at(c.closest_param(r.point)).unwrap().as_vec();
    let to = (r.point - anchor).normalize().unwrap().as_vec();
    assert!(tan.dot(to).abs() < 1e-6);
}

#[test]
fn curve_snaps_respect_the_pixel_tolerance() {
    let sc = SnapScene::from_document(&doc(&[circle(5000.0, 0.0, 2000.0)]), &[]);
    // 10 px = 100 mm: the centre snaps at 100 mm and not at 101 mm.
    assert_eq!(at(&sc, 5100.0, 0.0, None).kind, SnapKind::Center);
    assert_ne!(at(&sc, 5101.0, 0.0, None).kind, SnapKind::Center);
}

#[test]
fn curve_snaps_far_from_the_origin() {
    let x0 = 5.0e6;
    let sc = SnapScene::from_document(&doc(&[tilted_arc(x0, 0.0, 1000.0)]), &[]);
    let r = at(&sc, x0 + 20.0, 1030.0, None);
    assert_eq!(r.kind, SnapKind::Quadrant);
    assert!(r.point.is_almost_equal(Point3::new(x0, 1000.0, 0.0)));
}

/// D-60 budget: one snap query over 1 000 curves. Run with
/// `cargo test -p ferro-snap --release --test curve_scenarios -- --ignored --nocapture`.
#[test]
#[ignore]
fn benchmark_snap_on_one_thousand_curves() {
    let mut cs = Vec::new();
    for i in 0..1000 {
        let (x, y) = ((i % 40) as f64 * 3000.0, (i / 40) as f64 * 3000.0);
        cs.push(json!({"through_points": [pt(x, y, 0.0), pt(x + 1000.0, y + 900.0, 0.0), pt(x + 2000.0, y, 0.0)], "degree": 3}));
    }
    let sc = SnapScene::from_document(&doc(&cs), &[]);
    let t = std::time::Instant::now();
    let n = 100;
    for k in 0..n {
        let _ = at(
            &sc,
            1000.0 + k as f64,
            880.0,
            Some(Point3::new(500.0, 3000.0, 0.0)),
        );
    }
    let per = t.elapsed() / n;
    println!(
        "ferro-snap 1,000 curves ({} edges): {per:?} per query",
        sc.edges.len()
    );
}

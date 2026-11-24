//! Oracle tests for ferro-core's curve algorithms (ADR 0014 §3): NURBS
//! intersections, closest points, lengths and offsets checked against
//! solidcore within `VERTEX_TOL` (or `fit_tol`), at 0°, 30°, 45° and 5 km
//! from the origin. Lengths in mm.

use ferro_core::algo::{
    interpolate_points, intersect_curve_curve, offset_curve, CurveIntersection,
};
use ferro_core::geom::{Arc, Curve, NurbsCurve, Plane};
use ferro_core::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use solidcore_ops::curve::{arc_length, closest_point, crossings, offset_planar, OffsetSide};
use solidcore_record::brep::Curve as Record;

fn frames() -> Vec<Transform> {
    let mut v = Vec::new();
    for far in [0.0, 5.0e6] {
        for deg in [0.0, 30.0, 45.0] {
            v.push(
                Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, far, 0.0))),
            );
        }
    }
    v
}

/// The solidcore record of a NURBS curve (its knot parameter, not `t`).
fn record(n: &NurbsCurve) -> Record {
    let knots = n.knots().to_vec();
    if n.is_rational() {
        Record::RationalSpline {
            knots,
            homogeneous: n
                .control_points()
                .iter()
                .zip(n.weights())
                .map(|(p, w)| [p.x * w, p.y * w, p.z * w, *w])
                .collect(),
        }
    } else {
        Record::Spline {
            knots,
            points: n.control_points().iter().map(|p| [p.x, p.y, p.z]).collect(),
        }
    }
}

fn pt(a: [f64; 3]) -> Point3 {
    Point3::new(a[0], a[1], a[2])
}

fn wave(f: &Transform, y0: f64, amp: f64) -> NurbsCurve {
    let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
    interpolate_points(
        &[
            p(0.0, y0),
            p(1000.0, y0 + amp),
            p(2000.0, y0 - amp),
            p(3000.0, y0 + amp),
            p(4000.0, y0 - amp),
            p(5000.0, y0),
        ],
        3,
        None,
    )
    .unwrap()
}

#[test]
fn nurbs_by_nurbs_intersections_match_solidcore() {
    for f in frames() {
        let a = wave(&f, 0.0, 800.0);
        let b = interpolate_points(
            &[
                f.apply(Point3::new(-200.0, -300.0, 0.0)),
                f.apply(Point3::new(1800.0, 400.0, 0.0)),
                f.apply(Point3::new(3500.0, -200.0, 0.0)),
                f.apply(Point3::new(5200.0, 300.0, 0.0)),
            ],
            3,
            None,
        )
        .unwrap();
        let ours: Vec<Point3> =
            intersect_curve_curve(&Curve::Nurbs(a.clone()), &Curve::Nurbs(b.clone()))
                .into_iter()
                .map(|x| match x {
                    CurveIntersection::Crossing { point, .. }
                    | CurveIntersection::Tangent { point, .. } => point,
                    CurveIntersection::Overlap { .. } => panic!("unexpected overlap"),
                })
                .collect();
        let theirs = crossings(&record(&a), &record(&b), None, 1e-6).expect("solidcore crossings");
        assert!(ours.len() >= 3, "{ours:?}");
        assert_eq!(ours.len(), theirs.len(), "ours {ours:?} theirs {theirs:?}");
        for p in &ours {
            let near = theirs
                .iter()
                .map(|c| pt(c.on_a).distance_to(*p))
                .fold(f64::INFINITY, f64::min);
            assert!(near <= tol::VERTEX_TOL, "{near}");
        }
    }
}

#[test]
fn closest_points_and_lengths_match_solidcore() {
    for f in frames() {
        let plane = Plane::XY.transformed(&f).unwrap();
        let rational = NurbsCurve::from_arc(
            &Arc::from_center(plane, 1500.0, Angle::from_deg(10.0), Angle::from_deg(250.0))
                .unwrap(),
        );
        for n in [wave(&f, 0.0, 600.0), rational] {
            let rec = record(&n);
            let theirs = arc_length(&rec, None).expect("solidcore length");
            assert!(
                (n.length() - theirs).abs() <= 1e-6 * theirs,
                "{} {}",
                n.length(),
                theirs
            );
            for q in [
                Point3::new(500.0, 900.0, 40.0),
                Point3::new(2500.0, -1200.0, -30.0),
                Point3::new(4100.0, 200.0, 0.0),
            ] {
                let q = f.apply(q);
                let ours = n.point_at(n.closest_param(q));
                let cp = closest_point(&rec, [q.x, q.y, q.z], 1e-7)
                    .expect("solidcore closest point")
                    .expect("a closest point");
                // Same distance: a different foot of equal distance is fine.
                assert!(
                    (ours.distance_to(q) - pt(cp.point).distance_to(q)).abs() <= tol::VERTEX_TOL,
                    "{} {}",
                    ours.distance_to(q),
                    pt(cp.point).distance_to(q)
                );
            }
        }
    }
}

#[test]
fn nurbs_offsets_match_solidcore_within_fit_tol() {
    for f in frames() {
        let plane = Plane::XY.transformed(&f).unwrap();
        let n = wave(&f, 0.0, 500.0);
        for (d, side) in [(120.0, OffsetSide::Left), (-120.0, OffsetSide::Right)] {
            let ours = offset_curve(&Curve::Nurbs(n.clone()), d, &plane, tol::VERTEX_TOL).unwrap();
            let theirs = offset_planar(&record(&n), d.abs(), side, 1e-4).expect("solidcore offset");
            // solidcore reads the side about its own plane normal; flip when it
            // points the other way.
            let theirs = if theirs.normal[2] * plane.normal().as_vec().z >= 0.0 {
                theirs
            } else {
                let flip = if side == OffsetSide::Left {
                    OffsetSide::Right
                } else {
                    OffsetSide::Left
                };
                offset_planar(&record(&n), d.abs(), flip, 1e-4).expect("solidcore offset")
            };
            for i in 0..=200 {
                let p = ours.curve.point_at(i as f64 / 200.0);
                let near = theirs
                    .curves
                    .iter()
                    .filter_map(|c| closest_point(c, [p.x, p.y, p.z], 1e-7).ok().flatten())
                    .map(|c| c.distance)
                    .fold(f64::INFINITY, f64::min);
                assert!(near <= tol::VERTEX_TOL, "{near} at {i}");
            }
        }
    }
}

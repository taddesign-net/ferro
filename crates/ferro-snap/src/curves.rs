//! Snaps on model curves (ADR 0014 §8.6): the exact curves a scene keeps
//! for `Tangent` and `PerpendicularFoot` from the anchor, and the fixed
//! points of a curve (`Endpoint`, length `Midpoint`, `Center`,
//! `Quadrant`, `Knot`). Pure; lengths in mm.

use crate::{SnapKind, SnapPoint};
use ferro_core::geom::{Curve, Plane};
use ferro_core::math::tol::{PARAM_TOL, VERTEX_TOL};
use ferro_core::model::ElementId;
use ferro_core::{Point3, Vec3};

/// One exact curve of a model curve chain, kept for anchor snaps.
#[derive(Debug, Clone)]
pub struct SnapCurve {
    pub curve: Curve,
    pub element: ElementId,
}

/// The fixed snap points of one curve of `element`: both ends
/// (`Endpoint`), the length midpoint (`Midpoint`), an arc's centre
/// (`Center`) and the quadrant points on it (`Quadrant`: the arc plane's
/// directions nearest world ±X and ±Y), a NURBS curve's inner knots
/// (`Knot`).
pub fn curve_points(c: &Curve, element: ElementId) -> Vec<SnapPoint> {
    let mut out = Vec::new();
    let mut push = |point: Point3, kind: SnapKind, dir: Option<Vec3>| {
        out.push(SnapPoint {
            point,
            kind,
            element: Some(element),
            edge_dir: dir.and_then(|d| d.normalize()),
        })
    };
    push(c.start(), SnapKind::Endpoint, None);
    if !c.is_closed() {
        push(c.end(), SnapKind::Endpoint, None);
    }
    let half = ferro_core::algo::param_at_length(c, c.length() * 0.5).unwrap_or(0.5);
    push(
        c.point_at(half),
        SnapKind::Midpoint,
        c.tangent_at(half).map(|t| t.as_vec()),
    );
    match c {
        Curve::Line(_) => {}
        Curve::Arc(a) => {
            push(a.center(), SnapKind::Center, None);
            for q in quadrants(a.plane(), a.radius()) {
                if on_curve(c, q) {
                    push(q, SnapKind::Quadrant, None);
                }
            }
        }
        Curve::Nurbs(n) => {
            for t in n.knot_params() {
                push(n.point_at(t), SnapKind::Knot, None);
            }
        }
    }
    out
}

/// The four quadrant points of the circle of `radius` in `plane` (centre at
/// its origin): along the plane directions closest to world X and Y.
fn quadrants(plane: &Plane, radius: f64) -> Vec<Point3> {
    let n = plane.normal().as_vec();
    let flat = |v: Vec3| v - n * v.dot(n);
    let u = flat(Vec3::X)
        .normalize()
        .or_else(|| flat(Vec3::Y).normalize())
        .map(|u| u.as_vec());
    let Some(u) = u else { return Vec::new() };
    let v = n.cross(u);
    let c = plane.origin();
    vec![
        c + u * radius,
        c + v * radius,
        c - u * radius,
        c - v * radius,
    ]
}

/// Whether `p` lies on `c` (within `VERTEX_TOL`).
fn on_curve(c: &Curve, p: Point3) -> bool {
    c.point_at(c.closest_param(p)).distance_to(p) <= VERTEX_TOL
}

/// Points of `c` where the line from `anchor` is tangent to it
/// (`Tangent`) or perpendicular to it (`PerpendicularFoot`), searched near
/// the parameter of `near` (a point on the curve under the cursor).
/// Tangents need a planar curve with the anchor on its plane; a straight
/// line has none. An anchor on the curve gives nothing.
pub fn anchor_points(c: &Curve, anchor: Point3, near: Point3) -> Vec<(SnapKind, Point3)> {
    let mut out = Vec::new();
    let t0 = c.closest_param(near);
    if on_curve(c, anchor) {
        return out;
    }
    // Perpendicular foot: (C(t) - A) · C'(t) = 0.
    let perp = |t: f64| {
        let d = c.derivatives_at(t, 1)[0];
        (c.point_at(t) - anchor).dot(d)
    };
    if let Some(t) = root_near(perp, t0) {
        out.push((SnapKind::PerpendicularFoot, c.point_at(t)));
    }
    let plane = match c {
        Curve::Line(_) => None,
        _ => c.plane().ok(),
    };
    if let Some(pl) = plane.filter(|pl| pl.signed_distance_to(anchor).abs() <= VERTEX_TOL) {
        let n = pl.normal().as_vec();
        // Tangent: ((C(t) - A) × C'(t)) · n = 0.
        let tan = |t: f64| {
            let d = c.derivatives_at(t, 1)[0];
            (c.point_at(t) - anchor).cross(d).dot(n)
        };
        if let Some(t) = root_near(tan, t0) {
            let p = c.point_at(t);
            if p.distance_to(anchor) > VERTEX_TOL {
                out.push((SnapKind::Tangent, p));
            }
        }
    }
    out
}

/// The root of `f` on [0, 1] nearest `t0`: the sign change nearest `t0`
/// among 64 equal steps (an exact zero at a step counts), refined by
/// bisection to `PARAM_TOL`. `None` without a sign change. Deterministic.
fn root_near(f: impl Fn(f64) -> f64, t0: f64) -> Option<f64> {
    const STEPS: usize = 64;
    let ts: Vec<f64> = (0..=STEPS).map(|i| i as f64 / STEPS as f64).collect();
    let vs: Vec<f64> = ts.iter().map(|t| f(*t)).collect();
    let mut best: Option<(f64, f64, f64)> = None;
    for i in 0..STEPS {
        let (a, b, fa, fb) = (ts[i], ts[i + 1], vs[i], vs[i + 1]);
        if !(fa.is_finite() && fb.is_finite()) || fa * fb > 0.0 {
            continue;
        }
        let mid = 0.5 * (a + b);
        if best.is_none_or(|(ba, bb, _)| (mid - t0).abs() < (0.5 * (ba + bb) - t0).abs()) {
            best = Some((a, b, fa));
        }
    }
    let (mut a, mut b, mut fa) = best?;
    if fa == 0.0 {
        return Some(a);
    }
    if f(b) == 0.0 {
        return Some(b);
    }
    for _ in 0..60 {
        if b - a <= PARAM_TOL * 1e-3 {
            break;
        }
        let m = 0.5 * (a + b);
        let fm = f(m);
        if fm == 0.0 {
            return Some(m);
        }
        if fa * fm < 0.0 {
            b = m;
        } else {
            a = m;
            fa = fm;
        }
    }
    Some(0.5 * (a + b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::geom::{Arc, Line, NurbsCurve};
    use ferro_core::Angle;

    fn e() -> ElementId {
        ElementId(1)
    }

    fn circle(r: f64) -> Curve {
        Curve::Arc(Arc::circle(Plane::horizontal(0.0), r).unwrap())
    }

    #[test]
    fn a_circle_snaps_to_its_centre_and_four_quadrants() {
        let pts = curve_points(&circle(1000.0), e());
        let kinds = |k: SnapKind| pts.iter().filter(|p| p.kind == k).count();
        assert_eq!(kinds(SnapKind::Center), 1);
        assert_eq!(kinds(SnapKind::Quadrant), 4);
        assert_eq!(kinds(SnapKind::Endpoint), 1, "a closed curve has one end");
        assert!(pts.iter().any(|p| p.kind == SnapKind::Quadrant
            && p.point.is_almost_equal(Point3::new(0.0, 1000.0, 0.0))));
    }

    #[test]
    fn a_half_arc_keeps_only_the_quadrants_on_it() {
        let a = Arc::from_center(
            Plane::horizontal(0.0),
            1000.0,
            Angle::ZERO,
            Angle::from_rad(std::f64::consts::PI),
        )
        .unwrap();
        let pts = curve_points(&Curve::Arc(a), e());
        // 0°, 90° and 180° are on the arc; 270° is not.
        assert_eq!(
            pts.iter().filter(|p| p.kind == SnapKind::Quadrant).count(),
            3
        );
        let mid = pts.iter().find(|p| p.kind == SnapKind::Midpoint).unwrap();
        assert!(mid.point.is_almost_equal(Point3::new(0.0, 1000.0, 0.0)));
    }

    #[test]
    fn a_nurbs_curve_snaps_to_its_inner_knots_and_length_midpoint() {
        let cp = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 2000.0, 0.0),
            Point3::new(2000.0, -1000.0, 0.0),
            Point3::new(3000.0, 1000.0, 0.0),
            Point3::new(4000.0, 0.0, 0.0),
        ];
        let n = NurbsCurve::clamped_uniform(3, cp.to_vec()).unwrap();
        let c = Curve::Nurbs(n);
        let pts = curve_points(&c, e());
        assert_eq!(pts.iter().filter(|p| p.kind == SnapKind::Knot).count(), 1);
        let mid = pts.iter().find(|p| p.kind == SnapKind::Midpoint).unwrap();
        let t = c.closest_param(mid.point);
        let half = c.length_between(0.0, t);
        assert!((half - c.length() * 0.5).abs() < 0.01, "{half}");
    }

    #[test]
    fn perpendicular_foot_on_a_line_and_none_beyond_its_ends() {
        let l =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let a = Point3::new(300.0, 500.0, 0.0);
        let r = anchor_points(&l, a, Point3::new(320.0, 0.0, 0.0));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].0, SnapKind::PerpendicularFoot);
        assert!(r[0].1.distance_to(Point3::new(300.0, 0.0, 0.0)) < 1e-6);
        // The foot of an anchor past the end is off the segment.
        let r = anchor_points(
            &l,
            Point3::new(1500.0, 500.0, 0.0),
            Point3::new(990.0, 0.0, 0.0),
        );
        assert!(r.is_empty(), "{r:?}");
    }

    #[test]
    fn tangent_from_a_point_outside_a_circle() {
        let c = circle(1000.0);
        let a = Point3::new(2000.0, 0.0, 0.0);
        // Exact tangent point: angle acos(r/d) = 60° from the anchor direction.
        let want = Point3::new(500.0, 1000.0 * 60f64.to_radians().sin(), 0.0);
        let r = anchor_points(&c, a, Point3::new(450.0, 900.0, 0.0));
        let t = r
            .iter()
            .find(|(k, _)| *k == SnapKind::Tangent)
            .expect("tangent");
        assert!(t.1.distance_to(want) < 1e-6, "{:?}", t.1);
        let p = r
            .iter()
            .find(|(k, _)| *k == SnapKind::PerpendicularFoot)
            .expect("foot");
        // The nearest foot to the cursor's parameter: (±1000, 0).
        assert!(
            p.1.y.abs() < 1e-6 && (p.1.x.abs() - 1000.0).abs() < 1e-6,
            "{:?}",
            p.1
        );
    }

    #[test]
    fn no_tangent_from_inside_off_plane_or_on_the_curve() {
        let c = circle(1000.0);
        let inside = anchor_points(
            &c,
            Point3::new(100.0, 0.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
        );
        assert!(inside.iter().all(|(k, _)| *k != SnapKind::Tangent));
        let above = anchor_points(
            &c,
            Point3::new(2000.0, 0.0, 500.0),
            Point3::new(500.0, 866.0, 0.0),
        );
        assert!(above.iter().all(|(k, _)| *k != SnapKind::Tangent));
        let on = anchor_points(
            &c,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
        );
        assert!(on.is_empty());
    }

    #[test]
    fn tangent_at_the_tolerance_edge_of_the_plane() {
        let c = circle(1000.0);
        let z = |dz: f64| {
            anchor_points(
                &c,
                Point3::new(2000.0, 0.0, dz),
                Point3::new(500.0, 866.0, 0.0),
            )
            .iter()
            .any(|(k, _)| *k == SnapKind::Tangent)
        };
        assert!(z(0.005));
        assert!(z(VERTEX_TOL));
        assert!(!z(0.02));
    }

    #[test]
    fn tangent_to_a_rotated_circle_far_from_the_origin() {
        let o = Point3::new(5.0e6, 0.0, 0.0);
        let n = Vec3::new(0.0, -(30f64.to_radians().sin()), 30f64.to_radians().cos())
            .normalize()
            .unwrap();
        let pl = Plane::from_origin_normal(o, n);
        let c = Curve::Arc(Arc::circle(pl, 1000.0).unwrap());
        let a = o + pl.x_axis().as_vec() * 2000.0;
        let near = o + pl.x_axis().as_vec() * 500.0 + pl.y_axis().as_vec() * 860.0;
        let r = anchor_points(&c, a, near);
        let t = r
            .iter()
            .find(|(k, _)| *k == SnapKind::Tangent)
            .expect("tangent");
        let want = o
            + pl.x_axis().as_vec() * 500.0
            + pl.y_axis().as_vec() * (1000.0 * 60f64.to_radians().sin());
        assert!(t.1.distance_to(want) < 1e-4, "{}", t.1.distance_to(want));
    }
}

//! Curve construction (ADR 0014 §3): control-point curves, handle
//! curves, arc and circle variants and the helix. Lengths in mm, angles in
//! radians.

use super::interpolate::interpolate_points;
use crate::geom::{Arc, Curve, GeomError, NurbsCurve, Plane};
use crate::math::{tol, Angle, Point2, Point3, UnitVec3, Vec3};
use std::f64::consts::TAU;

/// A NURBS curve with `points` as its control points and clamped uniform
/// knots (Rhino Curve). The degree is lowered to `points.len() - 1` when
/// there are too few points. Fails with `Degenerate` below two points,
/// `InvalidNurbs` for a degree outside 1–11 and `ShortCurve` below
/// `SHORT_CURVE_TOL`.
pub fn curve_from_control_points(
    points: &[Point3],
    degree: usize,
) -> Result<NurbsCurve, GeomError> {
    if points.len() < 2 {
        return Err(GeomError::Degenerate);
    }
    if degree == 0 || degree > crate::geom::MAX_DEGREE {
        return Err(GeomError::InvalidNurbs);
    }
    NurbsCurve::clamped_uniform(degree.min(points.len() - 1), points.to_vec())
}

/// A closed, periodic NURBS curve with `points` as its control polygon
/// (Rhino Curve with Close): the uniform periodic B-spline of `degree` over
/// the polygon, clamped at its seam so it starts and ends on the same point
/// with matching derivatives up to `degree - 1`. The first point is not
/// repeated (a repeated last point is dropped). The degree is lowered to
/// `points.len() - 1` when there are too few points. Fails with
/// `Degenerate` below three distinct points, `InvalidNurbs` for a degree
/// outside 1–11 and `ShortCurve` below `SHORT_CURVE_TOL`.
pub fn closed_curve_from_control_points(
    points: &[Point3],
    degree: usize,
) -> Result<NurbsCurve, GeomError> {
    if degree == 0 || degree > crate::geom::MAX_DEGREE {
        return Err(GeomError::InvalidNurbs);
    }
    let mut pts = points.to_vec();
    if pts.len() > 1 && pts[0].is_almost_equal(pts[pts.len() - 1]) {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return Err(GeomError::Degenerate);
    }
    let p = degree.min(n - 1);
    // Unclamped uniform knots 0..n + 2p over the wrapped polygon; the
    // closed curve is its part on [p, n + p].
    let mut ctrl: Vec<Point3> = (0..n + p).map(|i| pts[i % n]).collect();
    let mut knots: Vec<f64> = (0..=(n + 2 * p)).map(|k| k as f64).collect();
    let (a, b) = (p as f64, (n + p) as f64);
    for u in [a, b] {
        for _ in 1..p {
            insert_knot(&mut ctrl, &mut knots, p, u);
        }
    }
    let first = knots.iter().position(|k| (*k - a).abs() < 0.5).unwrap_or(0);
    let last = knots.iter().position(|k| (*k - b).abs() < 0.5).unwrap_or(0);
    if first == 0 || last <= first {
        return Err(GeomError::InvalidNurbs);
    }
    let cps = ctrl[first - 1..last].to_vec();
    let mut ks = vec![a];
    ks.extend_from_slice(&knots[first..last + p]);
    ks.push(b);
    let ks: Vec<f64> = ks.iter().map(|k| (k - a) / (b - a)).collect();
    let w = vec![1.0; cps.len()];
    NurbsCurve::from_parts(p, cps, w, ks)
}

/// Insert the knot `u` once into a non-rational B-spline (Boehm, The NURBS
/// Book A5.1 with r = 1); `u` lies strictly inside the knot range.
fn insert_knot(ctrl: &mut Vec<Point3>, knots: &mut Vec<f64>, p: usize, u: f64) {
    let Some(k) = knots.windows(2).rposition(|w| w[0] <= u && u < w[1]) else {
        return;
    };
    let s = knots.iter().filter(|x| (**x - u).abs() < 1e-12).count();
    if k < p || s >= p {
        return;
    }
    let mut out = Vec::with_capacity(ctrl.len() + 1);
    out.extend_from_slice(&ctrl[..=k - p]);
    for i in (k - p + 1)..=(k - s) {
        let alpha = (u - knots[i]) / (knots[i + p] - knots[i]);
        out.push(ctrl[i - 1] + (ctrl[i] - ctrl[i - 1]) * alpha);
    }
    out.extend_from_slice(&ctrl[k - s..]);
    *ctrl = out;
    knots.insert(k + 1, u);
}

/// One point of a handle curve (Rhino HandleCurve): the curve passes
/// through `point`, arriving along `before` and leaving along `after`
/// (the cubic Bezier control points on either side, mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveHandle {
    /// Point the curve passes through.
    pub point: Point3,
    /// Handle end on the incoming side.
    pub before: Point3,
    /// Handle end on the outgoing side.
    pub after: Point3,
}

/// A piecewise cubic Bezier curve through the handle points, one span per
/// pair, joined at knots of multiplicity 3 spaced by chord length. Fails
/// with `Degenerate` below two handles or for consecutive points within
/// `VERTEX_TOL`, `ShortCurve` below `SHORT_CURVE_TOL`.
pub fn curve_from_handles(handles: &[CurveHandle]) -> Result<NurbsCurve, GeomError> {
    if handles.len() < 2 {
        return Err(GeomError::Degenerate);
    }
    let gaps: Vec<f64> = handles
        .windows(2)
        .map(|w| w[0].point.distance_to(w[1].point))
        .collect();
    if gaps.iter().any(|g| *g <= tol::VERTEX_TOL) {
        return Err(GeomError::Degenerate);
    }
    let total: f64 = gaps.iter().sum();
    let mut pts = vec![handles[0].point];
    let mut knots = vec![0.0; 4];
    let mut acc = 0.0;
    for (i, w) in handles.windows(2).enumerate() {
        pts.extend([w[0].after, w[1].before, w[1].point]);
        acc += gaps[i];
        let k = if i + 2 == handles.len() {
            1.0
        } else {
            acc / total
        };
        let mult = if i + 2 == handles.len() { 4 } else { 3 };
        knots.extend(std::iter::repeat_n(k, mult));
    }
    let n = pts.len();
    NurbsCurve::from_parts(3, pts, vec![1.0; n], knots)
}

/// Arc from `start` to `end` through `on_arc` (Rhino Arc start-end-point).
/// Fails with `Degenerate` for collinear or coincident points.
pub fn arc_from_start_end_point(
    start: Point3,
    end: Point3,
    on_arc: Point3,
) -> Result<Arc, GeomError> {
    Arc::from_three_points(start, on_arc, end)
}

/// Arc leaving `start` along `tangent` and ending at `end` (tangent
/// continuation). Fails with `Degenerate` when `end` lies on the tangent
/// line (within `VERTEX_TOL`) or coincides with `start`.
pub fn arc_tangent_from(start: Point3, tangent: UnitVec3, end: Point3) -> Result<Arc, GeomError> {
    let d = end - start;
    let t = tangent.as_vec();
    let side = d - t * d.dot(t);
    if side.length() <= tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let u = side.normalize().ok_or(GeomError::Degenerate)?;
    let r = d.length_squared() / (2.0 * d.dot(u.as_vec()));
    let center = start + u.as_vec() * r;
    // Frame at the centre: X towards the start, Y along the tangent, so
    // counter-clockwise from angle 0 leaves the start along `tangent`.
    let plane = Plane::from_frame(center, start - center, t)?;
    let q = plane.to_local(end);
    let sweep = q.y.atan2(q.x).rem_euclid(TAU);
    Arc::from_center(plane, r, Angle::ZERO, Angle::from_rad(sweep))
}

/// Full circle through three points. Fails with `Degenerate` for collinear
/// or coincident points.
pub fn circle_from_three_points(a: Point3, b: Point3, c: Point3) -> Result<Arc, GeomError> {
    let arc = Arc::from_three_points(a, b, c)?;
    Arc::from_center(
        *arc.plane(),
        arc.radius(),
        arc.start_angle(),
        Angle::from_rad(TAU),
    )
}

/// A circle tangent to two curves ([`circle_tangent_tangent_radius`]) and
/// the curve parameters of its tangent points.
#[derive(Debug, Clone, PartialEq)]
pub struct TangentCircle {
    /// The circle (a full `Arc`) in the given plane.
    pub circle: Arc,
    /// Parameter of the tangent point on the first curve.
    pub t_a: f64,
    /// Parameter of the tangent point on the second curve.
    pub t_b: f64,
}

/// Circle of `radius` in `plane`, tangent to `a` near `near_a` and to `b`
/// near `near_b` (Rhino Circle TTR). Of the four sides, the solution whose
/// tangent points are nearest the picks wins.
///
/// Fails with `InvalidRadius` for a radius not positive, `NotPlanar` when a
/// curve leaves the plane and `NoIntersection` when no tangent circle of
/// that radius touches both curves.
pub fn circle_tangent_tangent_radius(
    a: &Curve,
    b: &Curve,
    radius: f64,
    plane: &Plane,
    near_a: Point3,
    near_b: Point3,
) -> Result<TangentCircle, GeomError> {
    if !(radius.is_finite() && radius > 0.0) {
        return Err(GeomError::InvalidRadius);
    }
    if !curve_in_plane(a, plane) || !curve_in_plane(b, plane) {
        return Err(GeomError::NotPlanar);
    }
    let (s0, t0) = (a.closest_param(near_a), b.closest_param(near_b));
    let mut best: Option<(f64, f64, f64, Point3)> = None;
    for (sa, sb) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let Some((s, t, c)) =
            tangent_circle(a, b, radius, plane, (sa, sb), (s0, t0), [(0.0, 1.0); 2])
        else {
            continue;
        };
        let score = a.point_at(s).distance_to(near_a) + b.point_at(t).distance_to(near_b);
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, s, t, c));
        }
    }
    let (_, s, t, center) = best.ok_or(GeomError::NoIntersection)?;
    let at = Plane::from_frame(center, plane.x_axis().as_vec(), plane.y_axis().as_vec())?;
    Ok(TangentCircle {
        circle: Arc::circle(at, radius)?,
        t_a: s,
        t_b: t,
    })
}

/// `true` when the curve's tessellation lies in `plane` within
/// `VERTEX_TOL`.
pub(crate) fn curve_in_plane(c: &Curve, plane: &Plane) -> bool {
    c.tessellate().iter().all(|p| plane.contains(*p))
}

/// In-plane unit normal `n × T` of a curve at `t` and its derivative with
/// respect to `t`, with the point and first derivative.
fn frame(c: &Curve, t: f64, n: Vec3) -> Option<(Point3, Vec3, Vec3, Vec3)> {
    let d = c.derivatives_at(t, 2);
    let speed = d[0].length();
    if speed <= f64::MIN_POSITIVE {
        return None;
    }
    let tan = d[0] / speed;
    let dtan = (d[1] - tan * d[1].dot(tan)) / speed;
    Some((c.point_at(t), d[0], n.cross(tan), n.cross(dtan)))
}

/// Centre of a circle of radius `r` in `plane` tangent to `a` and `b`, on
/// the sides `sides` (+1: the side `normal × tangent` points to), by Newton
/// from `start` with each parameter kept in its range. `None` when it does
/// not converge.
pub(crate) fn tangent_circle(
    a: &Curve,
    b: &Curve,
    r: f64,
    plane: &Plane,
    sides: (f64, f64),
    start: (f64, f64),
    ranges: [(f64, f64); 2],
) -> Option<(f64, f64, Point3)> {
    let n = plane.normal().as_vec();
    let (x, y) = (plane.x_axis().as_vec(), plane.y_axis().as_vec());
    let (mut s, mut t) = start;
    let scale = a
        .bounding_box()
        .union(b.bounding_box())
        .size()
        .length()
        .max(r);
    for _ in 0..80 {
        let (pa, da, na, dna) = frame(a, s, n)?;
        let (pb, db, nb, dnb) = frame(b, t, n)?;
        let ca = pa + na * (r * sides.0);
        let cb = pb + nb * (r * sides.1);
        let res = ca - cb;
        let (rx, ry) = (res.dot(x), res.dot(y));
        if rx.hypot(ry) <= 1e-12 * scale {
            return Some((s, t, Point3::midpoint(ca, cb)));
        }
        let js = da + dna * (r * sides.0);
        let jt = -(db + dnb * (r * sides.1));
        let (a11, a12, a21, a22) = (js.dot(x), jt.dot(x), js.dot(y), jt.dot(y));
        let det = a11 * a22 - a12 * a21;
        if det.abs() <= f64::MIN_POSITIVE {
            return None;
        }
        let ds = (rx * a22 - ry * a12) / det;
        let dt = (a11 * ry - a21 * rx) / det;
        let (ns, nt) = (
            (s - ds).clamp(ranges[0].0, ranges[0].1),
            (t - dt).clamp(ranges[1].0, ranges[1].1),
        );
        if (ns - s).abs() <= 1e-15 && (nt - t).abs() <= 1e-15 {
            let (pa, _, na, _) = frame(a, s, n)?;
            let (pb, _, nb, _) = frame(b, t, n)?;
            let gap = (pa + na * (r * sides.0)) - (pb + nb * (r * sides.1));
            return (gap.length() <= tol::VERTEX_TOL * 1e-3).then(|| {
                (
                    s,
                    t,
                    Point3::midpoint(pa + na * (r * sides.0), pb + nb * (r * sides.1)),
                )
            });
        }
        s = ns;
        t = nt;
    }
    let (pa, _, na, _) = frame(a, s, n)?;
    let (pb, _, nb, _) = frame(b, t, n)?;
    let (ca, cb) = (pa + na * (r * sides.0), pb + nb * (r * sides.1));
    (ca.distance_to(cb) <= tol::VERTEX_TOL * 1e-3).then(|| (s, t, Point3::midpoint(ca, cb)))
}

/// A helix fitted as a cubic NURBS within `fit_tol` ([`HelixFit`]).
#[derive(Debug, Clone, PartialEq)]
pub struct HelixFit {
    /// The fitted curve.
    pub curve: NurbsCurve,
    /// Largest distance found between the curve and the true helix (mm).
    pub deviation: f64,
}

/// Helix about the axis through `axis_origin` along `axis`, starting at
/// `start` (which sets the radius), rising `pitch` mm per turn (negative
/// descends) over `turns` turns, counter-clockwise seen from the axis tip.
/// A helix has no exact NURBS form: it is interpolated and checked to lie
/// within `fit_tol` of the true helix (ADR 0014 §1.4).
///
/// Fails with `InvalidRadius` when `start` is on the axis, `Degenerate` for
/// `turns` not positive or a pitch within `VERTEX_TOL` of 0, and
/// `FitFailed` when `fit_tol` cannot be reached.
pub fn helix_from_axis(
    axis_origin: Point3,
    axis: UnitVec3,
    start: Point3,
    pitch: f64,
    turns: f64,
    fit_tol: f64,
) -> Result<HelixFit, GeomError> {
    if !(turns.is_finite() && turns > 0.0) || !pitch.is_finite() || pitch.abs() <= tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let rel = start - axis_origin;
    let h0 = rel.dot(axis.as_vec());
    let radial = rel - axis.as_vec() * h0;
    let radius = radial.length();
    if radius <= tol::VERTEX_TOL {
        return Err(GeomError::InvalidRadius);
    }
    let x = radial / radius;
    let y = axis.as_vec().cross(x);
    let base = axis_origin + axis.as_vec() * h0;
    let total = TAU * turns;
    let at = |th: f64| {
        base + axis.as_vec() * (pitch * th / TAU)
            + x * (radius * th.cos())
            + y * (radius * th.sin())
    };
    let dir = |th: f64| {
        (axis.as_vec() * (pitch / TAU) + y * (radius * th.cos()) - x * (radius * th.sin()))
            .normalize()
    };
    let (Some(d0), Some(d1)) = (dir(0.0), dir(total)) else {
        return Err(GeomError::Degenerate);
    };
    let mut per_turn = 8usize;
    while per_turn <= 256 {
        let n = ((turns * per_turn as f64).ceil() as usize).max(2);
        if n > 4096 {
            break;
        }
        let pts: Vec<Point3> = (0..=n).map(|i| at(total * i as f64 / n as f64)).collect();
        let curve = interpolate_points(&pts, 3, Some((d0, d1)))?;
        let mut dev: f64 = 0.0;
        for i in 0..n {
            for k in 1..4 {
                let th = total * (i as f64 + k as f64 / 4.0) / n as f64;
                let p = at(th);
                dev = dev.max(curve.point_at(curve.closest_param(p)).distance_to(p));
            }
        }
        if dev <= fit_tol {
            return Ok(HelixFit {
                curve,
                deviation: dev,
            });
        }
        per_turn *= 2;
    }
    Err(GeomError::FitFailed)
}

/// Arc centred at `center` from `from` to `to` the short way (sweep below
/// half a turn). Fails with `Degenerate` when the points are collinear with
/// the centre and `ShortCurve` below `SHORT_CURVE_TOL`.
pub(crate) fn short_arc(center: Point3, from: Point3, to: Point3) -> Result<Arc, GeomError> {
    let plane = Plane::from_frame(center, from - center, to - center)?;
    let q: Point2 = plane.to_local(to);
    let sweep = q.y.atan2(q.x);
    Arc::from_center(
        plane,
        center.distance_to(from),
        Angle::ZERO,
        Angle::from_rad(sweep),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Line;
    use crate::math::Transform;

    fn frames() -> Vec<Transform> {
        let mut v = Vec::new();
        for far in [0.0, 5.0e6] {
            for deg in [0.0, 30.0, 45.0] {
                v.push(
                    Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                        .then(&Transform::translation(Vec3::new(far, -far, 0.0))),
                );
            }
        }
        v
    }

    #[test]
    fn control_point_and_handle_curves() {
        let pts = [
            Point3::ORIGIN,
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(2000.0, 0.0, 0.0),
        ];
        let c = curve_from_control_points(&pts, 3).unwrap();
        assert_eq!(c.degree(), 2);
        assert!(c.start().is_almost_equal(pts[0]) && c.end().is_almost_equal(pts[2]));
        assert_eq!(
            curve_from_control_points(&pts[..1], 3),
            Err(GeomError::Degenerate)
        );
        let h = [
            CurveHandle {
                point: Point3::ORIGIN,
                before: Point3::new(-300.0, 0.0, 0.0),
                after: Point3::new(300.0, 0.0, 0.0),
            },
            CurveHandle {
                point: Point3::new(1000.0, 1000.0, 0.0),
                before: Point3::new(1000.0, 700.0, 0.0),
                after: Point3::new(1000.0, 1300.0, 0.0),
            },
            CurveHandle {
                point: Point3::new(2000.0, 2000.0, 0.0),
                before: Point3::new(1700.0, 2000.0, 0.0),
                after: Point3::new(2300.0, 2000.0, 0.0),
            },
        ];
        let c = Curve::Nurbs(curve_from_handles(&h).unwrap());
        for hp in &h {
            assert!(c.closest_point(hp.point).distance_to(hp.point) <= 1e-9);
        }
        let t1 = c.closest_param(h[1].point);
        let (l, r) = (
            c.derivatives_at(t1 - 1e-9, 1)[0].normalize().unwrap(),
            c.derivatives_at(t1 + 1e-9, 1)[0].normalize().unwrap(),
        );
        assert!(l.dot(UnitVec3::Y) > 1.0 - 1e-6 && r.dot(UnitVec3::Y) > 1.0 - 1e-6);
        assert!(c.tangent_at(0.0).unwrap().dot(UnitVec3::X) > 1.0 - 1e-12);
        assert_eq!(curve_from_handles(&h[..1]), Err(GeomError::Degenerate));
    }

    #[test]
    fn arc_variants_rotated_and_far() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let a =
                arc_from_start_end_point(p(1000.0, 0.0), p(-1000.0, 0.0), p(0.0, 1000.0)).unwrap();
            assert!(tol::eq_len(a.radius(), 1000.0));
            assert!(a.start().is_almost_equal(p(1000.0, 0.0)));
            assert!(a.end().is_almost_equal(p(-1000.0, 0.0)));
            let tan = f.apply_dir(UnitVec3::Y).unwrap();
            let t = arc_tangent_from(p(1000.0, 0.0), tan, p(-1000.0, 0.0)).unwrap();
            assert!(tol::eq_len(t.radius(), 1000.0));
            assert!(Curve::Arc(t).tangent_at(0.0).unwrap().dot(tan) > 1.0 - tol::ANGLE_TOL);
            assert!(t.end().is_almost_equal(p(-1000.0, 0.0)));
            let back = arc_tangent_from(p(1000.0, 0.0), -tan, p(-1000.0, 0.0)).unwrap();
            assert!(back.point_at(0.5).is_almost_equal(p(0.0, -1000.0)));
            let c =
                circle_from_three_points(p(1000.0, 0.0), p(0.0, 1000.0), p(-1000.0, 0.0)).unwrap();
            assert!(c.is_closed() && c.center().is_almost_equal(p(0.0, 0.0)));
        }
    }

    #[test]
    fn degenerate_arcs_and_circles_fail() {
        let (a, b, c) = (
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(2000.0, 0.0, 0.0),
        );
        assert_eq!(
            circle_from_three_points(a, b, c),
            Err(GeomError::Degenerate)
        );
        assert_eq!(
            circle_from_three_points(a, a, c),
            Err(GeomError::Degenerate)
        );
        assert_eq!(
            arc_tangent_from(a, UnitVec3::X, c),
            Err(GeomError::Degenerate)
        );
        let near = Point3::new(2000.0, 0.005, 0.0);
        assert_eq!(
            arc_tangent_from(a, UnitVec3::X, near),
            Err(GeomError::Degenerate)
        );
        assert!(arc_tangent_from(a, UnitVec3::X, Point3::new(2000.0, 0.015, 0.0)).is_ok());
    }

    #[test]
    fn ttr_circle_is_tangent_to_lines_arcs_and_nurbs() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let plane = Plane::XY.transformed(&f).unwrap();
            let line = Curve::Line(Line::from_points(p(-3000.0, 0.0), p(3000.0, 0.0)).unwrap());
            let wall = Curve::Line(Line::from_points(p(0.0, -3000.0), p(0.0, 3000.0)).unwrap());
            let arc = Curve::Arc(
                Arc::from_center(
                    Plane::from_frame(
                        p(4000.0, 0.0),
                        plane.x_axis().as_vec(),
                        plane.y_axis().as_vec(),
                    )
                    .unwrap(),
                    2000.0,
                    Angle::from_deg(90.0),
                    Angle::from_deg(180.0),
                )
                .unwrap(),
            );
            let spline = Curve::Nurbs(
                interpolate_points(
                    &[
                        p(-3000.0, 500.0),
                        p(-1000.0, 700.0),
                        p(1000.0, 1000.0),
                        p(3000.0, 1200.0),
                    ],
                    3,
                    None,
                )
                .unwrap(),
            );
            for (a, b, na, nb) in [
                (&line, &wall, p(500.0, 0.0), p(0.0, 500.0)),
                (&line, &arc, p(1500.0, 0.0), p(2100.0, 500.0)),
                (&spline, &line, p(0.0, 850.0), p(0.0, 0.0)),
            ] {
                let tc = circle_tangent_tangent_radius(a, b, 400.0, &plane, na, nb).unwrap();
                for (c, t) in [(a, tc.t_a), (b, tc.t_b)] {
                    let q = c.point_at(t);
                    let radial = (q - tc.circle.center()).normalize().unwrap();
                    let tan = c.tangent_at(t).unwrap();
                    assert!(
                        radial.dot(tan).abs() <= tol::ANGLE_TOL,
                        "{}",
                        radial.dot(tan)
                    );
                    assert!(tol::eq_len(q.distance_to(tc.circle.center()), 400.0));
                }
            }
        }
    }

    #[test]
    fn ttr_fails_when_out_of_reach_or_off_plane() {
        let l1 =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let l2 = Curve::Line(
            Line::from_points(
                Point3::new(0.0, 5000.0, 0.0),
                Point3::new(1000.0, 5000.0, 0.0),
            )
            .unwrap(),
        );
        let r = circle_tangent_tangent_radius(&l1, &l2, 100.0, &Plane::XY, l1.start(), l2.start());
        assert_eq!(r, Err(GeomError::NoIntersection));
        let up =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(0.0, 0.0, 1000.0)).unwrap());
        let r = circle_tangent_tangent_radius(&l1, &up, 100.0, &Plane::XY, l1.start(), up.start());
        assert_eq!(r, Err(GeomError::NotPlanar));
        let r = circle_tangent_tangent_radius(&l1, &l2, 0.0, &Plane::XY, l1.start(), l2.start());
        assert_eq!(r, Err(GeomError::InvalidRadius));
    }

    #[test]
    fn helix_stays_within_fit_tol() {
        let h = helix_from_axis(
            Point3::new(5.0e6, 5.0e6, 0.0),
            UnitVec3::Z,
            Point3::new(5.0e6 + 600.0, 5.0e6, 0.0),
            300.0,
            2.5,
            tol::VERTEX_TOL,
        )
        .unwrap();
        assert!(h.deviation <= tol::VERTEX_TOL);
        assert!(h
            .curve
            .start()
            .is_almost_equal(Point3::new(5.0e6 + 600.0, 5.0e6, 0.0)));
        assert!(tol::eq_len(h.curve.end().z, 750.0));
        let bad = helix_from_axis(
            Point3::ORIGIN,
            UnitVec3::Z,
            Point3::ORIGIN,
            300.0,
            1.0,
            0.01,
        );
        assert_eq!(bad, Err(GeomError::InvalidRadius));
        let flat = helix_from_axis(
            Point3::ORIGIN,
            UnitVec3::Z,
            Point3::new(1.0, 0.0, 0.0),
            0.0,
            1.0,
            0.01,
        );
        assert_eq!(flat, Err(GeomError::Degenerate));
    }
    #[test]
    fn closed_control_point_curve_is_closed_and_smooth_at_its_seam() {
        let sq = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
        ];
        for deg in [1usize, 2, 3, 5] {
            let c = closed_curve_from_control_points(&sq, deg).expect("closed curve");
            assert!(c.is_closed(), "degree {deg}");
            assert_eq!(c.degree(), deg.min(3));
            if c.degree() > 1 {
                let d0 = *c.derivatives_at(0.0, 1).last().expect("derivative");
                let d1 = *c.derivatives_at(1.0, 1).last().expect("derivative");
                assert!((d0 - d1).length() < 1e-6 * d0.length(), "{d0:?} {d1:?}");
            }
            // A uniform periodic curve over a square is symmetric: its
            // bounding box is centred on the square.
            let bb = c.bounding_box();
            assert!(((bb.min.x + bb.max.x) * 0.5 - 500.0).abs() < 1e-6);
            assert!(((bb.min.y + bb.max.y) * 0.5 - 500.0).abs() < 1e-6);
        }
        // Degree 1 is the polygon itself.
        let poly = closed_curve_from_control_points(&sq, 1).unwrap();
        assert!((poly.length() - 4000.0).abs() < 1e-6);
        // A repeated last point is dropped; too few points fail.
        let mut rep = sq.to_vec();
        rep.push(sq[0]);
        assert!(closed_curve_from_control_points(&rep, 3).is_ok());
        assert_eq!(
            closed_curve_from_control_points(&sq[..2], 3).unwrap_err(),
            GeomError::Degenerate
        );
        assert_eq!(
            closed_curve_from_control_points(&sq, 0).unwrap_err(),
            GeomError::InvalidNurbs
        );
    }

    #[test]
    fn closed_control_point_curve_tolerance_edges_and_far_away() {
        for d in [0.005, 0.01, 0.02] {
            let pts = [
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(d, 0.0, 0.0),
                Point3::new(d, d, 0.0),
            ];
            // Tiny polygons: a curve shorter than 0.5 mm is refused.
            assert!(closed_curve_from_control_points(&pts, 2).is_err());
        }
        let x0 = 5_000_000.0;
        let t = 30f64.to_radians();
        let pts: Vec<Point3> = (0..6)
            .map(|i| {
                let a = i as f64 * TAU / 6.0 + t;
                Point3::new(x0 + 2000.0 * a.cos(), 2000.0 * a.sin(), 100.0)
            })
            .collect();
        let c = closed_curve_from_control_points(&pts, 3).unwrap();
        assert!(c.is_closed());
        assert!(c.start().distance_to(c.end()) < 1e-6);
    }
}

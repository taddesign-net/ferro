//! Curve–curve and curve–plane intersection (ADR 0014 §3). Candidates come
//! from the curves' tessellation, then Newton refines each to rounding
//! (lines in closed form); results are explicit enums. Lengths in mm,
//! parameters the curves' normalised `t`.

use crate::geom::{Curve, Plane, TessellationSpec};
use crate::math::{tol, Angle, BoundingBox3, Point3, Vec3};

/// Where two curves meet ([`intersect_curve_curve`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CurveIntersection {
    /// The curves cross (or meet end to end) at one point at an angle.
    Crossing {
        /// Point on the first curve.
        point: Point3,
        /// Parameter on the first curve.
        t_a: f64,
        /// Parameter on the second curve.
        t_b: f64,
    },
    /// The curves touch at one point with parallel tangents (within
    /// `ANGLE_TOL`), without overlapping.
    Tangent {
        /// Point on the first curve.
        point: Point3,
        /// Parameter on the first curve.
        t_a: f64,
        /// Parameter on the second curve.
        t_b: f64,
    },
    /// The curves coincide (within `VERTEX_TOL`) between these parameters;
    /// `b.0` is the second curve's parameter at `a.0` (so `b` decreases
    /// when the curves run opposite ways).
    Overlap {
        /// Range on the first curve, increasing.
        a: (f64, f64),
        /// Matching range on the second curve.
        b: (f64, f64),
    },
}

impl CurveIntersection {
    /// The parameter on the first curve (an overlap's start).
    pub fn t_a(&self) -> f64 {
        match self {
            CurveIntersection::Crossing { t_a, .. } | CurveIntersection::Tangent { t_a, .. } => {
                *t_a
            }
            CurveIntersection::Overlap { a, .. } => a.0,
        }
    }
}

/// Where a curve meets a plane ([`intersect_curve_plane`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CurvePlaneIntersection {
    /// The curve passes through the plane (or ends on it).
    Crossing {
        /// Point on the curve.
        point: Point3,
        /// Parameter on the curve.
        t: f64,
    },
    /// The curve touches the plane without passing through.
    Tangent {
        /// Point on the curve.
        point: Point3,
        /// Parameter on the curve.
        t: f64,
    },
    /// The curve lies in the plane (within `VERTEX_TOL`) between these
    /// parameters.
    Overlap {
        /// Range on the curve, increasing.
        t: (f64, f64),
    },
}

/// Seed sampling for intersection searches.
const SEED: TessellationSpec = TessellationSpec {
    max_chord: 1.0,
    max_angle: Angle::from_rad(std::f64::consts::PI / 24.0),
    max_segments: 4096,
};

/// Every place where `a` and `b` meet, ordered along `a`: overlaps first
/// decided from the curves' end points, then points (crossing or tangent)
/// outside the overlaps, merged within `VERTEX_TOL`. Curves that do not
/// meet give an empty list.
pub fn intersect_curve_curve(a: &Curve, b: &Curve) -> Vec<CurveIntersection> {
    let overlaps = overlaps(a, b);
    let in_overlap = |t: f64| {
        overlaps.iter().any(|o| match o {
            CurveIntersection::Overlap { a: r, .. } => {
                t >= r.0 - tol::PARAM_TOL && t <= r.1 + tol::PARAM_TOL
            }
            _ => false,
        })
    };
    let mut points: Vec<CurveIntersection> = Vec::new();
    for (s, t) in seeds(a, b) {
        let Some((s, t)) = refine(a, b, s, t) else {
            continue;
        };
        if in_overlap(s) {
            continue;
        }
        let p = a.point_at(s);
        if points.iter().any(|q| match q {
            CurveIntersection::Crossing { point, .. }
            | CurveIntersection::Tangent { point, .. } => point.is_almost_equal(p),
            _ => false,
        }) {
            continue;
        }
        points.push(classify(a, b, s, t));
    }
    let mut out = overlaps;
    out.extend(points);
    out.sort_by(|x, y| x.t_a().total_cmp(&y.t_a()));
    out
}

/// Overlap ranges: between consecutive points that lie on both curves
/// (their end points), where the first curve stays on the second.
fn overlaps(a: &Curve, b: &Curve) -> Vec<CurveIntersection> {
    let mut on: Vec<(f64, f64)> = Vec::new();
    for p in [a.start(), a.end(), b.start(), b.end()] {
        let (s, t) = (a.closest_param(p), b.closest_param(p));
        if a.point_at(s).distance_to(p) <= tol::VERTEX_TOL
            && b.point_at(t).distance_to(p) <= tol::VERTEX_TOL
        {
            on.push((s, t));
        }
    }
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    on.dedup_by(|x, y| (x.0 - y.0).abs() <= tol::PARAM_TOL);
    let mut out = Vec::new();
    for w in on.windows(2) {
        let (s0, s1) = (w[0].0, w[1].0);
        if a.length_between(s0, s1) <= tol::VERTEX_TOL {
            continue;
        }
        let inside = (1..8).all(|k| {
            let p = a.point_at(s0 + (s1 - s0) * k as f64 / 8.0);
            b.closest_point(p).distance_to(p) <= tol::VERTEX_TOL
        });
        if inside {
            out.push(CurveIntersection::Overlap {
                a: (s0, s1),
                b: (w[0].1, w[1].1),
            });
        }
    }
    out
}

/// Parameter pairs near which the curves may meet: segment pairs of the
/// two tessellations closer than their chord error.
fn seeds(a: &Curve, b: &Curve) -> Vec<(f64, f64)> {
    if let (Curve::Line(_), Curve::Line(_)) = (a, b) {
        let (s, t) = segment_closest(a.start(), a.end(), b.start(), b.end());
        return vec![(s, t)];
    }
    let (ta, tb) = (
        a.tessellate_params_with(&SEED),
        b.tessellate_params_with(&SEED),
    );
    let (pa, pb): (Vec<Point3>, Vec<Point3>) = (
        ta.iter().map(|t| a.point_at(*t)).collect(),
        tb.iter().map(|t| b.point_at(*t)).collect(),
    );
    let reach = 2.0 * SEED.max_chord + tol::VERTEX_TOL;
    let grow = |p: Point3, q: Point3| {
        let bb = BoundingBox3 { min: p, max: p }.including(q);
        BoundingBox3 {
            min: bb.min - Vec3::new(reach, reach, reach),
            max: bb.max + Vec3::new(reach, reach, reach),
        }
    };
    let boxes_b: Vec<BoundingBox3> = pb.windows(2).map(|w| grow(w[0], w[1])).collect();
    let mut out = Vec::new();
    for (i, w) in pa.windows(2).enumerate() {
        let ba = grow(w[0], w[1]);
        for (j, bb) in boxes_b.iter().enumerate() {
            if !ba.intersects(*bb) {
                continue;
            }
            let (u, v) = segment_closest(w[0], w[1], pb[j], pb[j + 1]);
            let (qa, qb) = (w[0] + (w[1] - w[0]) * u, pb[j] + (pb[j + 1] - pb[j]) * v);
            if qa.distance_to(qb) <= reach {
                out.push((
                    ta[i] + (ta[i + 1] - ta[i]) * u,
                    tb[j] + (tb[j + 1] - tb[j]) * v,
                ));
            }
        }
    }
    out
}

/// Parameters `(u, v)` in [0, 1]² of the closest points of segments
/// `p0p1` and `q0q1`.
pub(crate) fn segment_closest(p0: Point3, p1: Point3, q0: Point3, q1: Point3) -> (f64, f64) {
    let (d1, d2, r) = (p1 - p0, q1 - q0, p0 - q0);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    if a <= f64::MIN_POSITIVE && e <= f64::MIN_POSITIVE {
        return (0.0, 0.0);
    }
    if a <= f64::MIN_POSITIVE {
        return (0.0, (f / e).clamp(0.0, 1.0));
    }
    let c = d1.dot(r);
    if e <= f64::MIN_POSITIVE {
        return ((-c / a).clamp(0.0, 1.0), 0.0);
    }
    let b = d1.dot(d2);
    let den = a * e - b * b;
    let mut s = if den > 1e-14 * a * e {
        ((b * f - c * e) / den).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let mut t = (b * s + f) / e;
    if t < 0.0 {
        t = 0.0;
        s = (-c / a).clamp(0.0, 1.0);
    } else if t > 1.0 {
        t = 1.0;
        s = ((b - c) / a).clamp(0.0, 1.0);
    }
    (s, t)
}

/// Newton on the distance between `a(s)` and `b(t)`, parameters clamped;
/// `Some` when the curves come within `VERTEX_TOL`.
fn refine(a: &Curve, b: &Curve, mut s: f64, mut t: f64) -> Option<(f64, f64)> {
    let dist = |s: f64, t: f64| a.point_at(s).distance_to(b.point_at(t));
    let mut best = (s, t, dist(s, t));
    if !matches!((a, b), (Curve::Line(_), Curve::Line(_))) {
        for _ in 0..60 {
            let (da, db) = (a.derivatives_at(s, 2), b.derivatives_at(t, 2));
            let d = a.point_at(s) - b.point_at(t);
            let (f1, f2) = (da[0].dot(d), -db[0].dot(d));
            let j11 = da[1].dot(d) + da[0].length_squared();
            let j12 = -da[0].dot(db[0]);
            let j22 = -db[1].dot(d) + db[0].length_squared();
            let det = j11 * j22 - j12 * j12;
            let (ns, nt) = if det.abs() > 1e-12 * (j11.abs() * j22.abs()).max(f64::MIN_POSITIVE) {
                (
                    (s - (f1 * j22 - f2 * j12) / det).clamp(0.0, 1.0),
                    (t - (j11 * f2 - j12 * f1) / det).clamp(0.0, 1.0),
                )
            } else {
                // Parallel tangents: alternate projections instead.
                let nt = b.closest_param(a.point_at(s));
                (a.closest_param(b.point_at(nt)), nt)
            };
            let nd = dist(ns, nt);
            if nd < best.2 {
                best = (ns, nt, nd);
            }
            if (ns - s).abs() <= 1e-15 && (nt - t).abs() <= 1e-15 {
                break;
            }
            s = ns;
            t = nt;
        }
    }
    (best.2 <= tol::VERTEX_TOL).then_some((best.0, best.1))
}

fn sine(a: &Curve, b: &Curve, s: f64, t: f64) -> Option<f64> {
    let (ta, tb) = (a.tangent_at(s)?, b.tangent_at(t)?);
    Some(ta.as_vec().cross(tb.as_vec()).length())
}

/// Crossing or tangent: parallel tangents at the point, or a point close
/// by where the tangents are parallel and the curves still within
/// `VERTEX_TOL` (golden-section search on the sine of the angle).
fn classify(a: &Curve, b: &Curve, s: f64, t: f64) -> CurveIntersection {
    let point = a.point_at(s);
    let Some(sin) = sine(a, b, s, t) else {
        return CurveIntersection::Crossing {
            point,
            t_a: s,
            t_b: t,
        };
    };
    if sin <= tol::ANGLE_TOL {
        return CurveIntersection::Tangent {
            point,
            t_a: s,
            t_b: t,
        };
    }
    if sin < 1e-3 {
        let at = |u: f64| {
            let v = b.closest_param(a.point_at(u));
            (v, sine(a, b, u, v).unwrap_or(1.0))
        };
        let speed = a.derivatives_at(s, 1)[0].length().max(f64::MIN_POSITIVE);
        let w = (10.0 * tol::SHORT_CURVE_TOL / speed).min(0.5);
        let u = golden_min(&|u| at(u).1, (s - w).max(0.0), (s + w).min(1.0));
        let (v, sin_u) = at(u);
        let pu = a.point_at(u);
        if sin_u <= tol::ANGLE_TOL && b.point_at(v).distance_to(pu) <= tol::VERTEX_TOL {
            return CurveIntersection::Tangent {
                point: pu,
                t_a: u,
                t_b: v,
            };
        }
    }
    CurveIntersection::Crossing {
        point,
        t_a: s,
        t_b: t,
    }
}

/// Every place where the curve meets the plane, ordered along the curve:
/// sign changes of the signed distance found by bisection, touches by a
/// local minimum within `VERTEX_TOL`, runs inside the plane as overlaps.
pub fn intersect_curve_plane(c: &Curve, plane: &Plane) -> Vec<CurvePlaneIntersection> {
    let d = |t: f64| plane.signed_distance_to(c.point_at(t));
    let mut ts = c.tessellate_params_with(&SEED);
    // Midpoints catch touches between samples.
    let mids: Vec<f64> = ts.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
    ts.extend(mids);
    ts.sort_by(f64::total_cmp);
    let ds: Vec<f64> = ts.iter().map(|t| d(*t)).collect();
    let on = |i: usize| ds[i].abs() <= tol::VERTEX_TOL;
    let mut out = Vec::new();
    let mut i = 0;
    while i < ts.len() {
        if on(i) {
            let mut j = i;
            while j + 1 < ts.len() && on(j + 1) {
                j += 1;
            }
            if j > i && c.length_between(ts[i], ts[j]) > tol::VERTEX_TOL {
                out.push(CurvePlaneIntersection::Overlap { t: (ts[i], ts[j]) });
            } else {
                let k = (i..=j)
                    .min_by(|x, y| ds[*x].abs().total_cmp(&ds[*y].abs()))
                    .unwrap_or(i);
                let (before, after) = (i.checked_sub(1).map(|x| ds[x]), ds.get(j + 1).copied());
                let tangent = matches!((before, after), (Some(p), Some(q)) if p * q > 0.0);
                let t = ts[k];
                let point = c.point_at(t);
                out.push(if tangent {
                    CurvePlaneIntersection::Tangent { point, t }
                } else {
                    CurvePlaneIntersection::Crossing { point, t }
                });
            }
            i = j + 1;
            continue;
        }
        if i + 1 < ts.len() && !on(i + 1) {
            if ds[i] * ds[i + 1] < 0.0 {
                let t = bisect(&d, ts[i], ts[i + 1], ds[i]);
                out.push(CurvePlaneIntersection::Crossing {
                    point: c.point_at(t),
                    t,
                });
            } else if i + 2 < ts.len()
                && !on(i + 2)
                && ds[i + 1].abs() < ds[i].abs()
                && ds[i + 1].abs() <= ds[i + 2].abs()
                && ds[i] * ds[i + 2] > 0.0
            {
                let t = golden_min(&|t| d(t).abs(), ts[i], ts[i + 2]);
                if d(t).abs() <= tol::VERTEX_TOL {
                    out.push(CurvePlaneIntersection::Tangent {
                        point: c.point_at(t),
                        t,
                    });
                }
            }
        }
        i += 1;
    }
    out
}

fn bisect(f: &impl Fn(f64) -> f64, mut lo: f64, mut hi: f64, flo: f64) -> f64 {
    let mut flo = flo;
    for _ in 0..80 {
        let m = 0.5 * (lo + hi);
        let fm = f(m);
        if fm * flo <= 0.0 {
            hi = m;
        } else {
            lo = m;
            flo = fm;
        }
    }
    0.5 * (lo + hi)
}

pub(crate) fn golden_min(f: &impl Fn(f64) -> f64, mut lo: f64, mut hi: f64) -> f64 {
    let g = 0.5 * (5f64.sqrt() - 1.0);
    for _ in 0..100 {
        let (m1, m2) = (hi - g * (hi - lo), lo + g * (hi - lo));
        if f(m1) <= f(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
    use crate::geom::{Arc, Line};
    use crate::math::{Transform, UnitVec3};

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

    fn line(f: &Transform, a: (f64, f64), b: (f64, f64)) -> Curve {
        Curve::Line(
            Line::from_points(
                f.apply(Point3::new(a.0, a.1, 0.0)),
                f.apply(Point3::new(b.0, b.1, 0.0)),
            )
            .unwrap(),
        )
    }

    fn circle(f: &Transform, c: (f64, f64), r: f64) -> Curve {
        let plane = crate::geom::Plane::from_origin_normal(
            f.apply(Point3::new(c.0, c.1, 0.0)),
            UnitVec3::Z,
        );
        Curve::Arc(Arc::circle(plane, r).unwrap())
    }

    fn points(v: &[CurveIntersection]) -> Vec<Point3> {
        v.iter()
            .filter_map(|x| match x {
                CurveIntersection::Crossing { point, .. }
                | CurveIntersection::Tangent { point, .. } => Some(*point),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn lines_cross_touch_and_miss() {
        for f in frames() {
            let a = line(&f, (0.0, 0.0), (2000.0, 0.0));
            let b = line(&f, (1000.0, -1000.0), (1000.0, 1000.0));
            let x = intersect_curve_curve(&a, &b);
            assert_eq!(x.len(), 1);
            assert!(matches!(x[0], CurveIntersection::Crossing { .. }));
            assert!(points(&x)[0].is_almost_equal(f.apply(Point3::new(1000.0, 0.0, 0.0))));
            let near = line(&f, (1000.0, 0.005), (1000.0, 1000.0));
            assert_eq!(intersect_curve_curve(&a, &near).len(), 1);
            let off = line(&f, (1000.0, 0.015), (1000.0, 1000.0));
            assert!(intersect_curve_curve(&a, &off).is_empty());
        }
    }

    #[test]
    fn collinear_lines_overlap() {
        for f in frames() {
            let a = line(&f, (0.0, 0.0), (2000.0, 0.0));
            let b = line(&f, (3000.0, 0.0), (1000.0, 0.0));
            let x = intersect_curve_curve(&a, &b);
            assert_eq!(x.len(), 1, "{x:?}");
            let CurveIntersection::Overlap { a: ra, b: rb } = x[0] else {
                panic!("{x:?}")
            };
            assert!((ra.0 - 0.5).abs() < 1e-9 && (ra.1 - 1.0).abs() < 1e-9);
            assert!((rb.0 - 1.0).abs() < 1e-9 && (rb.1 - 0.5).abs() < 1e-9);
        }
    }

    #[test]
    fn line_and_circle_cross_twice_or_touch() {
        for f in frames() {
            let c = circle(&f, (0.0, 0.0), 1000.0);
            let through = line(&f, (-2000.0, 500.0), (2000.0, 500.0));
            let x = intersect_curve_curve(&through, &c);
            assert_eq!(x.len(), 2, "{x:?}");
            let h = (1000.0f64.powi(2) - 500.0f64.powi(2)).sqrt();
            assert!(points(&x)[0].is_almost_equal(f.apply(Point3::new(-h, 500.0, 0.0))));
            let touch = line(&f, (-2000.0, 1000.0), (2000.0, 1000.0));
            let x = intersect_curve_curve(&touch, &c);
            assert_eq!(x.len(), 1, "{x:?}");
            assert!(matches!(x[0], CurveIntersection::Tangent { .. }), "{x:?}");
            assert!(
                points(&x)[0].distance_to(f.apply(Point3::new(0.0, 1000.0, 0.0)))
                    <= tol::VERTEX_TOL
            );
            let miss = line(&f, (-2000.0, 1000.02), (2000.0, 1000.02));
            assert!(intersect_curve_curve(&miss, &c).is_empty());
        }
    }

    #[test]
    fn circles_cross_touch_and_coincide() {
        for f in frames() {
            let a = circle(&f, (0.0, 0.0), 1000.0);
            let b = circle(&f, (1500.0, 0.0), 1000.0);
            assert_eq!(intersect_curve_curve(&a, &b).len(), 2);
            let t = circle(&f, (2000.0, 0.0), 1000.0);
            let x = intersect_curve_curve(&a, &t);
            assert_eq!(x.len(), 1, "{x:?}");
            assert!(matches!(x[0], CurveIntersection::Tangent { .. }));
            let half = Curve::Arc(
                Arc::from_center(
                    crate::geom::Plane::from_origin_normal(f.apply(Point3::ORIGIN), UnitVec3::Z),
                    1000.0,
                    Angle::from_deg(45.0),
                    Angle::from_deg(90.0),
                )
                .unwrap(),
            );
            let x = intersect_curve_curve(&half, &a);
            assert!(x.iter().any(|i| matches!(i, CurveIntersection::Overlap { a: (s0, s1), .. } if *s0 < 1e-9 && *s1 > 1.0 - 1e-9)), "{x:?}");
        }
    }

    #[test]
    fn nurbs_cross_nurbs_at_every_point() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let a = Curve::Nurbs(
                interpolate_points(
                    &[
                        p(0.0, 0.0),
                        p(1000.0, 1000.0),
                        p(2000.0, -1000.0),
                        p(3000.0, 1000.0),
                        p(4000.0, 0.0),
                    ],
                    3,
                    None,
                )
                .unwrap(),
            );
            let b = line(&f, (-500.0, 100.0), (4500.0, 100.0));
            let x = intersect_curve_curve(&a, &b);
            assert_eq!(x.len(), 4, "{x:?}");
            for i in &x {
                let CurveIntersection::Crossing { point, t_a, t_b } = *i else {
                    panic!("{i:?}")
                };
                assert!(a.point_at(t_a).distance_to(point) <= 1e-9);
                assert!(b.point_at(t_b).distance_to(point) <= 1e-6);
                assert!((f.inverse().unwrap().apply(point).y - 100.0).abs() <= 1e-6);
            }
            assert!(x.windows(2).all(|w| w[0].t_a() < w[1].t_a()));
        }
    }

    #[test]
    fn curve_meets_plane() {
        let c = Curve::Arc(Arc::circle(crate::geom::Plane::XY, 1000.0).unwrap());
        let cut = crate::geom::Plane::from_origin_normal(Point3::new(500.0, 0.0, 0.0), UnitVec3::X);
        let x = intersect_curve_plane(&c, &cut);
        assert_eq!(x.len(), 2, "{x:?}");
        let touch =
            crate::geom::Plane::from_origin_normal(Point3::new(0.0, 1000.0, 0.0), UnitVec3::Y);
        let x = intersect_curve_plane(&c, &touch);
        assert_eq!(x.len(), 1, "{x:?}");
        assert!(matches!(x[0], CurvePlaneIntersection::Tangent { .. }));
        let x = intersect_curve_plane(&c, &crate::geom::Plane::XY);
        assert!(
            matches!(x[..], [CurvePlaneIntersection::Overlap { t: (a, b) }] if a < 1e-9 && b > 1.0 - 1e-9)
        );
        let miss =
            crate::geom::Plane::from_origin_normal(Point3::new(0.0, 1000.02, 0.0), UnitVec3::Y);
        assert!(intersect_curve_plane(&c, &miss).is_empty());
    }
}

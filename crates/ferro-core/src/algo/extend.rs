//! Extending curves by a length or to boundary curves (Rhino Extend; ADR
//! 0014 §3). Lengths in mm.

use super::intersect::{intersect_curve_curve, CurveIntersection};
use crate::geom::{Arc, Curve, GeomError, Line, Plane};
use crate::math::{tol, Angle, Point3};
use std::f64::consts::TAU;

/// Which end of a curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveEnd {
    /// Parameter 0.
    Start,
    /// Parameter 1.
    End,
}

/// How a curve is continued past its end (Rhino Extend types).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionStyle {
    /// Straight along the end tangent.
    Line,
    /// Along the circle of curvature at the end (an arc continues itself;
    /// a straight end continues as a line).
    Arc,
    /// The curve's own continuation: lines and arcs continue themselves, a
    /// NURBS curve its last span's polynomial.
    Smooth,
}

/// `c` made `length` mm longer at `end`. A line stays a line and an arc an
/// arc when continued in their own way; NURBS smooth extensions stay one
/// NURBS curve; other combinations become one NURBS curve joined with G1
/// continuity (exact).
///
/// Fails with `Degenerate` for a length not positive or an arc that would
/// close on itself, `InvalidNurbs` when a rational smooth extension cannot
/// reach the length.
pub fn extend_curve_by_length(
    c: &Curve,
    end: CurveEnd,
    length: f64,
    style: ExtensionStyle,
) -> Result<Curve, GeomError> {
    if !(length.is_finite() && length > 0.0) {
        return Err(GeomError::Degenerate);
    }
    at_end(c, end, |c| {
        let ext = extension(c, style, length)?;
        combine(c, &ext)
    })
}

/// `c` extended at `end` until it first meets one of the `boundaries`.
///
/// Fails with `NoIntersection` when the extension meets no boundary, and as
/// [`extend_curve_by_length`] otherwise.
pub fn extend_curve_to_boundary(
    c: &Curve,
    end: CurveEnd,
    boundaries: &[Curve],
    style: ExtensionStyle,
) -> Result<Curve, GeomError> {
    at_end(c, end, |c| {
        let from = c.end();
        let reach = boundaries
            .iter()
            .map(|b| {
                let bb = b.bounding_box();
                from.distance_to(bb.center()) + 0.5 * bb.size().length()
            })
            .fold(0.0, f64::max);
        if reach <= tol::VERTEX_TOL {
            return Err(GeomError::NoIntersection);
        }
        let ext = extension(c, style, 2.0 * reach + 1.0)?;
        let mut best: Option<f64> = None;
        for b in boundaries {
            for x in intersect_curve_curve(&ext, b) {
                let t = match x {
                    CurveIntersection::Crossing { t_a, .. }
                    | CurveIntersection::Tangent { t_a, .. } => t_a,
                    CurveIntersection::Overlap { a, .. } => a.0,
                };
                if ext.length_between(0.0, t) > tol::VERTEX_TOL && best.is_none_or(|b| t < b) {
                    best = Some(t);
                }
            }
        }
        let t = best.ok_or(GeomError::NoIntersection)?;
        if ext.length_between(0.0, t) < tol::SHORT_CURVE_TOL {
            return Err(GeomError::ShortCurve);
        }
        combine(c, &ext.sub_curve(0.0, t)?)
    })
}

fn at_end(
    c: &Curve,
    end: CurveEnd,
    f: impl Fn(&Curve) -> Result<Curve, GeomError>,
) -> Result<Curve, GeomError> {
    match end {
        CurveEnd::End => f(c),
        CurveEnd::Start => Ok(f(&c.reversed())?.reversed()),
    }
}

/// The piece continuing `c` past its end, starting at `c.end()`.
fn extension(c: &Curve, style: ExtensionStyle, length: f64) -> Result<Curve, GeomError> {
    let from = c.end();
    let tangent = c.tangent_at(1.0).ok_or(GeomError::Degenerate)?;
    let straight = || Line::from_points(from, from + tangent.as_vec() * length).map(Curve::Line);
    match (style, c) {
        (ExtensionStyle::Line, _) | (_, Curve::Line(_)) => straight(),
        (_, Curve::Arc(a)) => {
            let sweep = length / a.radius();
            if sweep > TAU - a.sweep().rad() {
                return Err(GeomError::Degenerate);
            }
            Ok(Curve::Arc(Arc::from_center(
                *a.plane(),
                a.radius(),
                Angle::from_rad(a.start_angle().rad() + a.sweep().rad()),
                Angle::from_rad(sweep),
            )?))
        }
        (ExtensionStyle::Arc, Curve::Nurbs(_)) => {
            let d = c.derivatives_at(1.0, 2);
            let speed2 = d[0].length_squared();
            let normal = d[1] - tangent.as_vec() * d[1].dot(tangent.as_vec());
            let k = normal.length() / speed2;
            if k * length <= 1e-12 {
                return straight();
            }
            let r = 1.0 / k;
            let center = from + normal * (r / normal.length());
            let plane = Plane::from_frame(center, from - center, tangent.as_vec())?;
            let sweep = (length / r).min(TAU);
            Ok(Curve::Arc(Arc::from_center(
                plane,
                r,
                Angle::ZERO,
                Angle::from_rad(sweep),
            )?))
        }
        (ExtensionStyle::Smooth, Curve::Nurbs(n)) => {
            let reach = |s: f64| n.end_extension(s).map(|e| e.length());
            let mut hi = 1.0;
            let mut grown = 0;
            while reach(hi)? < length {
                hi *= 2.0;
                grown += 1;
                if grown > 40 {
                    return Err(GeomError::InvalidNurbs);
                }
            }
            let mut lo = 0.0;
            for _ in 0..80 {
                let m = 0.5 * (lo + hi);
                if reach(m)? < length {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            Ok(Curve::Nurbs(n.end_extension(hi)?))
        }
    }
}

/// `c` followed by `ext` as one curve.
fn combine(c: &Curve, ext: &Curve) -> Result<Curve, GeomError> {
    match (c, ext) {
        (Curve::Line(l), Curve::Line(e)) => Ok(Curve::Line(Line::from_points(l.start(), e.end())?)),
        (Curve::Arc(a), Curve::Arc(e)) if same_circle(a, e) => Ok(Curve::Arc(
            a.with_sweep(Angle::from_rad(a.sweep().rad() + e.sweep().rad()))?,
        )),
        _ => Ok(Curve::Nurbs(c.to_nurbs().joined(&ext.to_nurbs())?)),
    }
}

fn same_circle(a: &Arc, b: &Arc) -> bool {
    a.center().is_almost_equal(b.center())
        && tol::eq_len(a.radius(), b.radius())
        && a.normal().dot(b.normal()) > 1.0 - tol::ANGLE_TOL
}

/// The point of `c` at `end`.
pub(crate) fn curve_end_point(c: &Curve, end: CurveEnd) -> Point3 {
    match end {
        CurveEnd::Start => c.start(),
        CurveEnd::End => c.end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
    use crate::math::{Transform, UnitVec3, Vec3};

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

    #[test]
    fn lines_and_arcs_extend_as_themselves() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let l = Curve::Line(Line::from_points(p(0.0, 0.0), p(1000.0, 0.0)).unwrap());
            let e =
                extend_curve_by_length(&l, CurveEnd::End, 500.0, ExtensionStyle::Smooth).unwrap();
            assert!(matches!(e, Curve::Line(_)) && e.end().is_almost_equal(p(1500.0, 0.0)));
            let s =
                extend_curve_by_length(&l, CurveEnd::Start, 500.0, ExtensionStyle::Arc).unwrap();
            assert!(
                s.start().is_almost_equal(p(-500.0, 0.0))
                    && s.end().is_almost_equal(p(1000.0, 0.0))
            );
            let plane = Plane::XY.transformed(&f).unwrap();
            let a = Curve::Arc(
                Arc::from_center(plane, 1000.0, Angle::ZERO, Angle::from_deg(90.0)).unwrap(),
            );
            let e = extend_curve_by_length(
                &a,
                CurveEnd::End,
                1000.0 * std::f64::consts::FRAC_PI_2,
                ExtensionStyle::Arc,
            )
            .unwrap();
            assert!(matches!(e, Curve::Arc(_)) && e.end().is_almost_equal(p(-1000.0, 0.0)));
            let e = extend_curve_by_length(&a, CurveEnd::End, 300.0, ExtensionStyle::Line).unwrap();
            assert!(matches!(e, Curve::Nurbs(_)));
            assert!(tol::eq_len(e.length(), a.length() + 300.0));
            assert!(e.end().is_almost_equal(p(-300.0, 1000.0)));
            assert_eq!(
                extend_curve_by_length(&a, CurveEnd::End, 7000.0, ExtensionStyle::Arc),
                Err(GeomError::Degenerate)
            );
        }
    }

    #[test]
    fn nurbs_smooth_and_arc_extensions_reach_the_length() {
        let n = Curve::Nurbs(
            interpolate_points(
                &[
                    Point3::ORIGIN,
                    Point3::new(1000.0, 800.0, 0.0),
                    Point3::new(2000.0, 300.0, 0.0),
                    Point3::new(3000.0, 900.0, 0.0),
                ],
                3,
                None,
            )
            .unwrap(),
        );
        for style in [
            ExtensionStyle::Smooth,
            ExtensionStyle::Arc,
            ExtensionStyle::Line,
        ] {
            for end in [CurveEnd::Start, CurveEnd::End] {
                let e = extend_curve_by_length(&n, end, 400.0, style).unwrap();
                assert!(
                    (e.length() - n.length() - 400.0).abs() <= 1e-6,
                    "{style:?} {end:?}"
                );
                let keep = curve_end_point(
                    &n,
                    if end == CurveEnd::End {
                        CurveEnd::Start
                    } else {
                        CurveEnd::End
                    },
                );
                assert!(curve_end_point(
                    &e,
                    if end == CurveEnd::End {
                        CurveEnd::Start
                    } else {
                        CurveEnd::End
                    }
                )
                .is_almost_equal(keep));
                // G1 at the joint: the old end lies on the result with the same tangent.
                let old = curve_end_point(&n, end);
                let t = e.closest_param(old);
                let tn = n
                    .tangent_at(if end == CurveEnd::End { 1.0 } else { 0.0 })
                    .unwrap();
                assert!(e.point_at(t).distance_to(old) <= 1e-6);
                assert!(e.tangent_at(t).unwrap().dot(tn) > 1.0 - 1e-6);
            }
        }
    }

    #[test]
    fn extend_to_boundary_stops_at_the_first_hit() {
        let l =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let walls = [
            Curve::Line(
                Line::from_points(
                    Point3::new(3000.0, -500.0, 0.0),
                    Point3::new(3000.0, 500.0, 0.0),
                )
                .unwrap(),
            ),
            Curve::Arc(
                Arc::circle(
                    Plane::from_origin_normal(Point3::new(2000.0, 0.0, 0.0), UnitVec3::Z),
                    300.0,
                )
                .unwrap(),
            ),
        ];
        let e = extend_curve_to_boundary(&l, CurveEnd::End, &walls, ExtensionStyle::Line).unwrap();
        assert!(
            e.end().is_almost_equal(Point3::new(1700.0, 0.0, 0.0)),
            "{:?}",
            e.end()
        );
        let back = extend_curve_to_boundary(&l, CurveEnd::Start, &walls, ExtensionStyle::Line);
        assert_eq!(back, Err(GeomError::NoIntersection));
        assert_eq!(
            extend_curve_by_length(&l, CurveEnd::End, 0.0, ExtensionStyle::Line),
            Err(GeomError::Degenerate)
        );
    }
}

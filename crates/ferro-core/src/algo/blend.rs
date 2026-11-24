//! Blend curves between two curve ends (Rhino BlendCrv; ADR 0014 §3):
//! a cubic Bezier for G1, a quintic for G2. Lengths in mm.

use super::extend::{curve_end_point, CurveEnd};
use crate::geom::{Curve, GeomError, NurbsCurve};
use crate::math::{Point3, UnitVec3, Vec3};

/// Continuity of a blend with the curves it joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendContinuity {
    /// Tangent (cubic blend).
    G1,
    /// Tangent and curvature (quintic blend).
    G2,
}

/// Point, travel direction and curvature vector (1/mm) where the blend
/// leaves (`out`) or reaches a curve end.
fn end_state(c: &Curve, end: CurveEnd, out: bool) -> Result<(Point3, UnitVec3, Vec3), GeomError> {
    let t = match end {
        CurveEnd::Start => 0.0,
        CurveEnd::End => 1.0,
    };
    let d = c.derivatives_at(t, 2);
    let speed = d[0].length();
    let tan = d[0].normalize().ok_or(GeomError::Degenerate)?;
    // The curvature vector does not depend on the direction of travel.
    let k = (d[1] - tan.as_vec() * d[1].dot(tan.as_vec())) / (speed * speed);
    // Leaving from the end runs along the tangent, from the start against it;
    // arriving at the start runs along it, at the end against it.
    let along = matches!((end, out), (CurveEnd::End, true) | (CurveEnd::Start, false));
    let dir = if along { tan } else { -tan };
    Ok((curve_end_point(c, end), dir, k))
}

/// A blend curve from the `end_a` end of `a` to the `end_b` end of `b`,
/// leaving `a` and entering `b` in their own directions, with G1 (cubic)
/// or G2 (quintic, matching curvature) continuity at both ends. The bulge
/// factors (1 is the default) scale how far the blend runs along each end
/// tangent.
///
/// Fails with `Degenerate` when the two ends coincide (within
/// `VERTEX_TOL`), a bulge is not positive or an end has no tangent.
pub fn blend_curves(
    a: &Curve,
    end_a: CurveEnd,
    b: &Curve,
    end_b: CurveEnd,
    continuity: BlendContinuity,
    bulge_a: f64,
    bulge_b: f64,
) -> Result<NurbsCurve, GeomError> {
    if !(bulge_a.is_finite() && bulge_b.is_finite()) || bulge_a <= 0.0 || bulge_b <= 0.0 {
        return Err(GeomError::Degenerate);
    }
    let (p0, t0, k0) = end_state(a, end_a, true)?;
    let (p1, t1, k1) = end_state(b, end_b, false)?;
    if p0.is_almost_equal(p1) {
        return Err(GeomError::Degenerate);
    }
    let d = p0.distance_to(p1);
    let pts = match continuity {
        BlendContinuity::G1 => {
            let (al, be) = (bulge_a * d / 3.0, bulge_b * d / 3.0);
            vec![p0, p0 + t0.as_vec() * al, p1 - t1.as_vec() * be, p1]
        }
        BlendContinuity::G2 => {
            // Quintic Bezier: C'(0) = 5 (Q1 - Q0), C''(0) = 20 (Q2 - 2 Q1 + Q0);
            // C''(0) = |C'(0)|² K0 gives curvature K0 with no tangential part.
            let (al, be) = (bulge_a * d / 5.0, bulge_b * d / 5.0);
            let q1 = p0 + t0.as_vec() * al;
            let q2 = q1 + (q1 - p0) + k0 * (25.0 * al * al / 20.0);
            let q4 = p1 - t1.as_vec() * be;
            let q3 = q4 + (q4 - p1) + k1 * (25.0 * be * be / 20.0);
            vec![p0, q1, q2, q3, q4, p1]
        }
    };
    NurbsCurve::clamped_uniform(pts.len() - 1, pts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line, Plane};
    use crate::math::{tol, Angle, Transform};

    fn curvature_vec(c: &Curve, t: f64) -> Vec3 {
        let d = c.derivatives_at(t, 2);
        let tan = d[0].normalize().unwrap().as_vec();
        (d[1] - tan * d[1].dot(tan)) / d[0].length_squared()
    }

    #[test]
    fn g2_blend_matches_tangent_and_curvature_at_both_ends() {
        for far in [0.0, 5.0e6] {
            for deg in [0.0, 30.0, 45.0] {
                let f = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, far, 0.0)));
                let plane = Plane::XY.transformed(&f).unwrap();
                let a = Curve::Arc(
                    Arc::from_center(plane, 800.0, Angle::ZERO, Angle::from_deg(90.0)).unwrap(),
                );
                let pb = Plane::from_frame(
                    f.apply(Point3::new(3000.0, 2000.0, 0.0)),
                    plane.x_axis().as_vec(),
                    plane.y_axis().as_vec(),
                )
                .unwrap();
                let b = Curve::Arc(
                    Arc::from_center(pb, 500.0, Angle::from_deg(180.0), Angle::from_deg(90.0))
                        .unwrap(),
                );
                for (ea, eb) in [
                    (CurveEnd::End, CurveEnd::Start),
                    (CurveEnd::Start, CurveEnd::End),
                ] {
                    let n = Curve::Nurbs(
                        blend_curves(&a, ea, &b, eb, BlendContinuity::G2, 1.0, 1.3).unwrap(),
                    );
                    let ta = if ea == CurveEnd::End { 1.0 } else { 0.0 };
                    let tb = if eb == CurveEnd::End { 1.0 } else { 0.0 };
                    assert!(n.start().is_almost_equal(curve_end_point(&a, ea)));
                    assert!(n.end().is_almost_equal(curve_end_point(&b, eb)));
                    assert!(
                        n.tangent_at(0.0)
                            .unwrap()
                            .dot(a.tangent_at(ta).unwrap())
                            .abs()
                            > 1.0 - tol::ANGLE_TOL
                    );
                    assert!(
                        n.tangent_at(1.0)
                            .unwrap()
                            .dot(b.tangent_at(tb).unwrap())
                            .abs()
                            > 1.0 - tol::ANGLE_TOL
                    );
                    for (x, y) in [
                        (curvature_vec(&n, 0.0), curvature_vec(&a, ta)),
                        (curvature_vec(&n, 1.0), curvature_vec(&b, tb)),
                    ] {
                        assert!((x - y).length() <= 1e-6 * y.length(), "{x:?} {y:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn g1_blend_and_bad_inputs() {
        let a =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let b = Curve::Line(
            Line::from_points(
                Point3::new(2000.0, 1000.0, 0.0),
                Point3::new(2000.0, 2000.0, 0.0),
            )
            .unwrap(),
        );
        let n = Curve::Nurbs(
            blend_curves(
                &a,
                CurveEnd::End,
                &b,
                CurveEnd::Start,
                BlendContinuity::G1,
                1.0,
                1.0,
            )
            .unwrap(),
        );
        assert_eq!(n.tangent_at(0.0), a.tangent_at(1.0));
        assert!(n.tangent_at(1.0).unwrap().dot(UnitVec3::Y) > 1.0 - 1e-12);
        let c = Curve::Line(
            Line::from_points(
                Point3::new(1000.005, 0.0, 0.0),
                Point3::new(1000.0, 1000.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(
            blend_curves(
                &a,
                CurveEnd::End,
                &c,
                CurveEnd::Start,
                BlendContinuity::G1,
                1.0,
                1.0
            ),
            Err(GeomError::Degenerate)
        );
        assert_eq!(
            blend_curves(
                &a,
                CurveEnd::End,
                &b,
                CurveEnd::Start,
                BlendContinuity::G2,
                0.0,
                1.0
            ),
            Err(GeomError::Degenerate)
        );
    }
}

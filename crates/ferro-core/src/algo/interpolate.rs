//! Curve interpolation through points (Rhino InterpCrv, ADR 0014 §3):
//! chord-length parameters, knots by averaging and a banded solve (The
//! NURBS Book A9.1 / §9.2.2). Lengths in mm.

use crate::geom::{basis_ders, find_span, GeomError, NurbsCurve, MAX_DEGREE};
use crate::math::{tol, Point3, UnitVec3, Vec3};

/// A cubic (degree 3) NURBS curve through `points` in order, with optional
/// unit tangents at the first and last point. The degree is lowered to fit
/// when there are too few points (two points without tangents give a
/// degree-1 curve). Parameters are chord-length; the curve passes through
/// every point exactly (to rounding).
///
/// Fails with `Degenerate` below two points or when two consecutive points
/// are within `VERTEX_TOL`, `InvalidNurbs` for a degree outside 1–11 and
/// `ShortCurve` when the result is shorter than `SHORT_CURVE_TOL`.
pub fn interpolate_points(
    points: &[Point3],
    degree: usize,
    end_tangents: Option<(UnitVec3, UnitVec3)>,
) -> Result<NurbsCurve, GeomError> {
    if !(1..=MAX_DEGREE).contains(&degree) {
        return Err(GeomError::InvalidNurbs);
    }
    let params = chord_params(points)?;
    let total: f64 = points.windows(2).map(|w| w[0].distance_to(w[1])).sum();
    let ends = end_tangents.map(|(a, b)| (a.as_vec() * total, b.as_vec() * total));
    fit_through(points, &params, degree, ends)
}

/// A closed cubic curve through `points` (the first point is not repeated;
/// a repeated last point is dropped). The curve is clamped at the first
/// point with the same tangent at both ends (C1 at the seam), the tangent
/// there taken from the neighbouring points.
///
/// Fails with `Degenerate` below three distinct points, as
/// [`interpolate_points`] otherwise.
pub fn interpolate_closed(points: &[Point3], degree: usize) -> Result<NurbsCurve, GeomError> {
    let mut pts = points.to_vec();
    if pts.len() >= 2 && pts[0].is_almost_equal(pts[pts.len() - 1]) {
        pts.pop();
    }
    if pts.len() < 3 {
        return Err(GeomError::Degenerate);
    }
    let n = pts.len();
    let seam = (pts[1] - pts[n - 1])
        .normalize()
        .ok_or(GeomError::Degenerate)?;
    pts.push(pts[0]);
    interpolate_points(&pts, degree, Some((seam, seam)))
}

/// Chord-length parameters in [0, 1]. Fails with `Degenerate` below two
/// points or for consecutive points within `VERTEX_TOL`.
pub(crate) fn chord_params(points: &[Point3]) -> Result<Vec<f64>, GeomError> {
    if points.len() < 2 {
        return Err(GeomError::Degenerate);
    }
    let gaps: Vec<f64> = points.windows(2).map(|w| w[0].distance_to(w[1])).collect();
    if gaps.iter().any(|g| *g <= tol::VERTEX_TOL) {
        return Err(GeomError::Degenerate);
    }
    let total: f64 = gaps.iter().sum();
    let mut out = Vec::with_capacity(points.len());
    let mut acc = 0.0;
    out.push(0.0);
    for g in &gaps[..gaps.len() - 1] {
        acc += g;
        out.push(acc / total);
    }
    out.push(1.0);
    Ok(out)
}

/// Interpolates `points` at increasing `params` in [0, 1] (both ends
/// included), with optional end derivatives (mm per unit parameter).
pub(crate) fn fit_through(
    points: &[Point3],
    params: &[f64],
    degree: usize,
    ends: Option<(Vec3, Vec3)>,
) -> Result<NurbsCurve, GeomError> {
    let extra = if ends.is_some() { 2 } else { 0 };
    let ncp = points.len() + extra;
    let p = degree.min(ncp - 1);
    // Parameter list for knot averaging: the end parameters repeat once
    // per end derivative (Schoenberg–Whitney holds either way).
    let mut avg: Vec<f64> = Vec::with_capacity(ncp);
    if ends.is_some() {
        avg.push(params[0]);
    }
    avg.extend_from_slice(params);
    if ends.is_some() {
        avg.push(params[params.len() - 1]);
    }
    let mut knots = vec![0.0; p + 1];
    for j in 1..ncp - p {
        let s: f64 = avg[j..j + p].iter().sum();
        knots.push(s / p as f64);
    }
    knots.extend(vec![1.0; p + 1]);
    // Rows in parameter order: Q0, D0, Q1 .. Q(n-1), Dn, Qn.
    let mut rows: Vec<(usize, Vec<f64>)> = Vec::with_capacity(ncp);
    let mut rhs: Vec<Vec3> = Vec::with_capacity(ncp);
    let row = |u: f64, order: usize| {
        let span = find_span(&knots, ncp, p, u);
        let b = basis_ders(&knots, p, span, u, order);
        (span - p, b[order].clone())
    };
    for (k, (q, u)) in points.iter().zip(params).enumerate() {
        rows.push(row(*u, 0));
        rhs.push(q.to_vec());
        if let Some((d0, dn)) = ends {
            if k == 0 {
                rows.push(row(*u, 1));
                rhs.push(d0);
            }
            if k + 2 == points.len() {
                rows.push(row(params[k + 1], 1));
                rhs.push(dn);
            }
        }
    }
    let sol = solve_banded(&rows, &rhs).ok_or(GeomError::Degenerate)?;
    let cps: Vec<Point3> = sol.iter().map(|v| Point3::new(v.x, v.y, v.z)).collect();
    NurbsCurve::from_parts(p, cps, vec![1.0; ncp], knots)
}

/// Solves the square system whose row `i` has the coefficients `rows[i].1`
/// starting at column `rows[i].0`, by banded Gaussian elimination without
/// pivoting (B-spline collocation matrices are totally positive, de Boor).
/// `None` when a pivot vanishes.
pub(crate) fn solve_banded(rows: &[(usize, Vec<f64>)], rhs: &[Vec3]) -> Option<Vec<Vec3>> {
    let n = rows.len();
    let (mut kl, mut ku) = (0usize, 0usize);
    for (i, (c0, v)) in rows.iter().enumerate() {
        kl = kl.max(i.saturating_sub(*c0));
        ku = ku.max((c0 + v.len()).saturating_sub(i + 1));
    }
    let w = kl + ku + 1;
    // a[i][j - i + kl] holds entry (i, j).
    let mut a = vec![vec![0.0; w]; n];
    for (i, (c0, v)) in rows.iter().enumerate() {
        for (k, x) in v.iter().enumerate() {
            let j = c0 + k;
            if j >= n || j + kl < i {
                return None;
            }
            a[i][j + kl - i] = *x;
        }
    }
    let mut b = rhs.to_vec();
    for k in 0..n {
        let piv = a[k][kl];
        if piv.abs() <= 1e-14 {
            return None;
        }
        for i in k + 1..(k + kl + 1).min(n) {
            let f = a[i][k + kl - i] / piv;
            for j in k..(k + ku + 1).min(n) {
                a[i][j + kl - i] -= f * a[k][j + kl - k];
            }
            let bk = b[k];
            b[i] -= bk * f;
        }
    }
    let mut x = vec![Vec3::ZERO; n];
    for i in (0..n).rev() {
        let mut s = b[i];
        for j in i + 1..(i + ku + 1).min(n) {
            s -= x[j] * a[i][j + kl - i];
        }
        x[i] = s / a[i][kl];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{Angle, Transform};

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

    fn sample() -> Vec<Point3> {
        vec![
            Point3::ORIGIN,
            Point3::new(1000.0, 800.0, 0.0),
            Point3::new(2500.0, -300.0, 200.0),
            Point3::new(4000.0, 500.0, 0.0),
            Point3::new(5200.0, 1500.0, -100.0),
            Point3::new(6000.0, 0.0, 0.0),
        ]
    }

    #[test]
    fn passes_through_every_point_rotated_and_far() {
        for t in frames() {
            let pts: Vec<Point3> = sample().iter().map(|p| t.apply(*p)).collect();
            for ends in [None, Some((UnitVec3::X, UnitVec3::Y))] {
                let ends = ends.map(|(a, b): (UnitVec3, UnitVec3)| {
                    (t.apply_dir(a).unwrap(), t.apply_dir(b).unwrap())
                });
                let c = interpolate_points(&pts, 3, ends).unwrap();
                assert_eq!(c.degree(), 3);
                for p in &pts {
                    let q = c.point_at(c.closest_param(*p));
                    assert!(
                        q.distance_to(*p) <= tol::VERTEX_TOL,
                        "{}",
                        q.distance_to(*p)
                    );
                }
                if let Some((a, b)) = ends {
                    assert!(c.derivatives_at(0.0, 1)[0].normalize().unwrap().dot(a) > 1.0 - 1e-9);
                    assert!(c.derivatives_at(1.0, 1)[0].normalize().unwrap().dot(b) > 1.0 - 1e-9);
                }
            }
        }
    }

    #[test]
    fn few_points_lower_the_degree() {
        let two = [Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)];
        assert_eq!(interpolate_points(&two, 3, None).unwrap().degree(), 1);
        let three = [two[0], Point3::new(500.0, 300.0, 0.0), two[1]];
        assert_eq!(interpolate_points(&three, 3, None).unwrap().degree(), 2);
        let c = interpolate_points(&two, 3, Some((UnitVec3::Y, UnitVec3::Y))).unwrap();
        assert_eq!(c.degree(), 3);
    }

    #[test]
    fn coincident_collinear_and_bad_inputs_fail_cleanly() {
        let p = Point3::new(10.0, 0.0, 0.0);
        assert_eq!(
            interpolate_points(&[p], 3, None),
            Err(GeomError::Degenerate)
        );
        let dup = [Point3::ORIGIN, p, p + Vec3::new(0.005, 0.0, 0.0)];
        assert_eq!(
            interpolate_points(&dup, 3, None),
            Err(GeomError::Degenerate)
        );
        let ok = [Point3::ORIGIN, p, p + Vec3::new(0.015, 0.0, 0.0)];
        assert!(interpolate_points(&ok, 3, None).is_ok());
        assert_eq!(
            interpolate_points(&ok, 0, None),
            Err(GeomError::InvalidNurbs)
        );
        assert_eq!(
            interpolate_points(&ok, 12, None),
            Err(GeomError::InvalidNurbs)
        );
        let collinear = [
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(3000.0, 0.0, 0.0),
        ];
        let c = interpolate_points(&collinear, 3, None).unwrap();
        assert!(c.point_at(0.3).y.abs() <= tol::VERTEX_TOL);
        let tiny = [
            Point3::ORIGIN,
            Point3::new(0.2, 0.0, 0.0),
            Point3::new(0.4, 0.0, 0.0),
        ];
        assert_eq!(
            interpolate_points(&tiny, 3, None),
            Err(GeomError::ShortCurve)
        );
    }

    #[test]
    fn closed_curve_returns_to_its_start_with_one_tangent() {
        let pts = [
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
            Point3::new(-1000.0, 0.0, 0.0),
            Point3::new(0.0, -1000.0, 0.0),
        ];
        let c = interpolate_closed(&pts, 3).unwrap();
        assert!(c.is_closed());
        let (a, b) = (c.derivatives_at(0.0, 1)[0], c.derivatives_at(1.0, 1)[0]);
        assert!(a.is_almost_equal(b));
        for p in &pts {
            assert!(c.point_at(c.closest_param(*p)).distance_to(*p) <= tol::VERTEX_TOL);
        }
        assert_eq!(interpolate_closed(&pts[..2], 3), Err(GeomError::Degenerate));
    }
}

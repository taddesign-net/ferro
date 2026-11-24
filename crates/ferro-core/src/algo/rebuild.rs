//! Rebuilding and simplifying curves (Rhino Rebuild, SimplifyCrv; ADR
//! 0014 §3). Lengths in mm.

use super::divide::divide_by_count;
use super::interpolate::solve_banded;
use crate::geom::{
    basis_ders, find_span, uniform_knots, Arc, Curve, GeomError, Line, NurbsCurve,
    TessellationSpec, MAX_DEGREE,
};
use crate::math::{Point3, Vec3};

/// A rebuilt curve and the largest deviation found from the original.
#[derive(Debug, Clone, PartialEq)]
pub struct Rebuilt {
    /// The rebuilt curve.
    pub curve: NurbsCurve,
    /// Largest distance found between the original and `curve` (mm).
    pub deviation: f64,
}

/// `c` rebuilt as a non-rational NURBS curve of `degree` with
/// `point_count` control points and uniform knots: a least-squares fit to
/// samples at equal arc length with both ends kept (The NURBS Book A9.7).
/// The deviation is reported, not bounded (the counts are the user's).
///
/// Fails with `InvalidNurbs` for a degree outside 1–11 or fewer than
/// `degree + 1` points, `Degenerate` when the fit is singular.
pub fn rebuild_curve(c: &Curve, point_count: usize, degree: usize) -> Result<Rebuilt, GeomError> {
    if !(1..=MAX_DEGREE).contains(&degree) || point_count < degree + 1 {
        return Err(GeomError::InvalidNurbs);
    }
    let m = (8 * point_count).max(64);
    let ts = param_samples(c, m)?;
    let q: Vec<Point3> = ts.iter().map(|t| c.point_at(*t)).collect();
    let ub: Vec<f64> = (0..=m).map(|k| k as f64 / m as f64).collect();
    let n = point_count;
    let p = degree;
    let knots = uniform_knots(p, n);
    let (q0, qm) = (q[0], q[m]);
    let cps = if n == 2 {
        vec![q0, qm]
    } else {
        // Normal equations NᵀN P = Nᵀ R for the inner points P1 .. P(n-2).
        let inner = n - 2;
        let mut ata = vec![vec![0.0; inner]; inner];
        let mut atr = vec![Vec3::ZERO; inner];
        for k in 1..m {
            let u = ub[k];
            let span = find_span(&knots, n, p, u);
            let b = &basis_ders(&knots, p, span, u, 0)[0];
            let first = span - p;
            let at = |i: usize| {
                if i >= first && i <= span {
                    b[i - first]
                } else {
                    0.0
                }
            };
            let r = q[k].to_vec() - q0.to_vec() * at(0) - qm.to_vec() * at(n - 1);
            for i in first.max(1)..=span.min(n - 2) {
                atr[i - 1] += r * at(i);
                for j in first.max(1)..=span.min(n - 2) {
                    ata[i - 1][j - 1] += at(i) * at(j);
                }
            }
        }
        let rows: Vec<(usize, Vec<f64>)> = ata
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let lo = i.saturating_sub(p);
                let hi = (i + p + 1).min(inner);
                (lo, row[lo..hi].to_vec())
            })
            .collect();
        let sol = solve_banded(&rows, &atr).ok_or(GeomError::Degenerate)?;
        let mut v = vec![q0];
        v.extend(sol.iter().map(|x| Point3::new(x.x, x.y, x.z)));
        v.push(qm);
        v
    };
    let curve = NurbsCurve::from_parts(p, cps, vec![1.0; n], knots)?;
    let deviation = deviation(c, &Curve::Nurbs(curve.clone()));
    Ok(Rebuilt { curve, deviation })
}

/// Parameters at `m` equal arc-length steps, both ends included.
fn param_samples(c: &Curve, m: usize) -> Result<Vec<f64>, GeomError> {
    let mut ts = divide_by_count(c, m)?;
    if c.is_closed() {
        ts.push(1.0);
    }
    Ok(ts)
}

/// Largest distance from 200 samples of `a` to `b`, and of `b` to `a`.
fn deviation(a: &Curve, b: &Curve) -> f64 {
    let one = |x: &Curve, y: &Curve| {
        (0..=200)
            .map(|i| {
                let p = x.point_at(i as f64 / 200.0);
                y.closest_point(p).distance_to(p)
            })
            .fold(0.0, f64::max)
    };
    one(a, b).max(one(b, a))
}

/// `c` replaced by an exact `Line` or `Arc` when it lies within `fit_tol`
/// of one (Rhino SimplifyCrv): lines and arcs come back unchanged, a NURBS
/// curve that is neither comes back unchanged too. Fails with `Degenerate`
/// for a tolerance not positive.
pub fn simplify_curve(c: &Curve, fit_tol: f64) -> Result<Curve, GeomError> {
    if !(fit_tol.is_finite() && fit_tol > 0.0) {
        return Err(GeomError::Degenerate);
    }
    let Curve::Nurbs(_) = c else {
        return Ok(c.clone());
    };
    if !c.is_closed() {
        if let Ok(l) = Line::from_points(c.start(), c.end()) {
            let line = Curve::Line(l);
            if within(c, &line, fit_tol) {
                return Ok(line);
            }
        }
    }
    let arc = if c.is_closed() {
        super::construct::circle_from_three_points(
            c.point_at(0.0),
            c.point_at(1.0 / 3.0),
            c.point_at(2.0 / 3.0),
        )
    } else {
        Arc::from_three_points(c.start(), c.point_at(0.5), c.end())
    };
    if let Ok(a) = arc {
        let arc = Curve::Arc(a);
        if within(c, &arc, fit_tol) {
            return Ok(arc);
        }
    }
    Ok(c.clone())
}

/// `true` when `a` and `b` are within `fit_tol` both ways, sampled at the
/// display tessellation of each plus midpoints.
fn within(a: &Curve, b: &Curve, fit_tol: f64) -> bool {
    let one = |x: &Curve, y: &Curve| {
        let ts = x.tessellate_params_with(&TessellationSpec::DISPLAY);
        let mids = ts.windows(2).map(|w| 0.5 * (w[0] + w[1]));
        ts.iter().copied().chain(mids).all(|t| {
            let p = x.point_at(t);
            y.closest_point(p).distance_to(p) <= fit_tol
        })
    };
    one(a, b) && one(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
    use crate::geom::Plane;
    use crate::math::{tol, Angle};

    fn spline() -> Curve {
        Curve::Nurbs(
            interpolate_points(
                &[
                    Point3::ORIGIN,
                    Point3::new(1000.0, 900.0, 0.0),
                    Point3::new(2000.0, -300.0, 0.0),
                    Point3::new(3000.0, 600.0, 0.0),
                    Point3::new(4000.0, 0.0, 0.0),
                ],
                3,
                None,
            )
            .unwrap(),
        )
    }

    #[test]
    fn rebuild_reports_deviation_and_keeps_ends() {
        let c = spline();
        let coarse = rebuild_curve(&c, 6, 3).unwrap();
        let fine = rebuild_curve(&c, 30, 3).unwrap();
        assert_eq!(coarse.curve.control_points().len(), 6);
        assert!(coarse.curve.start().is_almost_equal(c.start()));
        assert!(coarse.curve.end().is_almost_equal(c.end()));
        assert!(fine.deviation < coarse.deviation);
        assert!(fine.deviation <= 5.0, "{}", fine.deviation);
        let finer = rebuild_curve(&c, 60, 3).unwrap();
        assert!(finer.deviation <= fine.deviation / 8.0);
        assert_eq!(rebuild_curve(&c, 3, 3), Err(GeomError::InvalidNurbs));
        assert_eq!(rebuild_curve(&c, 4, 0), Err(GeomError::InvalidNurbs));
        let line = rebuild_curve(&c, 2, 1).unwrap();
        assert_eq!(line.curve.degree(), 1);
    }

    #[test]
    fn simplify_finds_lines_and_arcs() {
        let arc = Arc::from_center(
            Plane::XY,
            1500.0,
            Angle::from_deg(10.0),
            Angle::from_deg(120.0),
        )
        .unwrap();
        let n = Curve::Nurbs(NurbsCurve::from_arc(&arc));
        let s = simplify_curve(&n, tol::VERTEX_TOL).unwrap();
        let Curve::Arc(a) = s else { panic!("{s:?}") };
        assert!(tol::eq_len(a.radius(), 1500.0));
        let circle = Curve::Nurbs(NurbsCurve::from_arc(
            &Arc::circle(Plane::XY, 700.0).unwrap(),
        ));
        assert!(
            matches!(simplify_curve(&circle, tol::VERTEX_TOL).unwrap(), Curve::Arc(a) if a.is_closed())
        );
        let straight = Curve::Nurbs(
            NurbsCurve::clamped_uniform(
                3,
                vec![
                    Point3::ORIGIN,
                    Point3::new(100.0, 0.004, 0.0),
                    Point3::new(200.0, 0.0, 0.0),
                    Point3::new(300.0, 0.0, 0.0),
                ],
            )
            .unwrap(),
        );
        assert!(matches!(
            simplify_curve(&straight, tol::VERTEX_TOL).unwrap(),
            Curve::Line(_)
        ));
        assert!(matches!(
            simplify_curve(&spline(), tol::VERTEX_TOL).unwrap(),
            Curve::Nurbs(_)
        ));
        assert_eq!(simplify_curve(&spline(), 0.0), Err(GeomError::Degenerate));
    }
}

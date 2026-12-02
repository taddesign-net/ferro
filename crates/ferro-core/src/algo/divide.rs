//! Arc-length positions on curves (ADR 0014 §3): `param_at_length`,
//! divide by count and by length (Rhino Divide, DivideByLength). Lengths in
//! mm; parameters are the curve's normalised `t ∈ [0, 1]`.

use crate::geom::{Curve, GeomError};
use crate::math::tol;

/// Parameter at arc length `s` (mm) from the start. Exact for lines and
/// arcs; for NURBS a bracketed Newton solve on the exact length, accurate
/// to well below `VERTEX_TOL`. Fails with `Degenerate` when `s` is negative
/// or longer than the curve by more than `VERTEX_TOL`.
pub fn param_at_length(c: &Curve, s: f64) -> Result<f64, GeomError> {
    let total = c.length();
    if !s.is_finite() || s < -tol::VERTEX_TOL || s > total + tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let s = s.clamp(0.0, total);
    match c {
        Curve::Line(_) | Curve::Arc(_) => Ok(s / total),
        Curve::Nurbs(_) => Ok(solve_length(c, s, total)),
    }
}

fn solve_length(c: &Curve, s: f64, total: f64) -> f64 {
    if s <= 0.0 {
        return 0.0;
    }
    if s >= total {
        return 1.0;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut t = s / total;
    for _ in 0..60 {
        let f = c.length_between(0.0, t) - s;
        if f.abs() <= 1e-9 * total.max(1.0) {
            break;
        }
        if f > 0.0 {
            hi = t;
        } else {
            lo = t;
        }
        let speed = c.derivatives_at(t, 1)[0].length();
        let next = if speed > f64::MIN_POSITIVE {
            t - f / speed
        } else {
            f64::NAN
        };
        t = if next > lo && next < hi {
            next
        } else {
            0.5 * (lo + hi)
        };
    }
    t
}

/// Parameters dividing the curve into `count` parts of equal arc length,
/// both ends included (`count + 1` values); for a closed curve the end,
/// which repeats the start, is left out. Fails with `Degenerate` for a
/// count of 0.
pub fn divide_by_count(c: &Curve, count: usize) -> Result<Vec<f64>, GeomError> {
    if count == 0 {
        return Err(GeomError::Degenerate);
    }
    let total = c.length();
    let last = if c.is_closed() { count - 1 } else { count };
    (0..=last)
        .map(|i| param_at_length(c, total * i as f64 / count as f64))
        .collect()
}

/// Parameters every `length` mm of arc from the start, the start included;
/// the end is included only when it falls on a mark (within `VERTEX_TOL`).
/// Fails with `Degenerate` for a length not above `VERTEX_TOL`.
pub fn divide_by_length(c: &Curve, length: f64) -> Result<Vec<f64>, GeomError> {
    if !(length.is_finite() && length > tol::VERTEX_TOL) {
        return Err(GeomError::Degenerate);
    }
    let total = c.length();
    let count = ((total + tol::VERTEX_TOL) / length).floor() as usize;
    (0..=count)
        .map(|i| param_at_length(c, (length * i as f64).min(total)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
    use crate::geom::{Arc, Line, Plane};
    use crate::math::{Angle, Point3};

    fn spline() -> Curve {
        Curve::Nurbs(
            interpolate_points(
                &[
                    Point3::new(5.0e6, 0.0, 0.0),
                    Point3::new(5.0e6 + 1000.0, 1500.0, 0.0),
                    Point3::new(5.0e6 + 2500.0, -500.0, 300.0),
                    Point3::new(5.0e6 + 4000.0, 800.0, 0.0),
                ],
                3,
                None,
            )
            .unwrap(),
        )
    }

    #[test]
    fn param_at_length_is_exact_on_every_kind() {
        let curves = [
            Curve::Line(
                Line::from_points(Point3::ORIGIN, Point3::new(3000.0, 4000.0, 0.0)).unwrap(),
            ),
            Curve::Arc(
                Arc::from_center(Plane::XY, 1000.0, Angle::ZERO, Angle::from_deg(270.0)).unwrap(),
            ),
            spline(),
        ];
        for c in &curves {
            let total = c.length();
            for f in [0.0, 0.1, 0.37, 0.5, 0.9, 1.0] {
                let t = param_at_length(c, total * f).unwrap();
                assert!((c.length_between(0.0, t) - total * f).abs() <= 1e-6);
            }
            assert_eq!(param_at_length(c, -0.02), Err(GeomError::Degenerate));
            assert_eq!(param_at_length(c, total + 0.02), Err(GeomError::Degenerate));
            assert_eq!(param_at_length(c, total + 0.005), Ok(1.0));
        }
    }

    #[test]
    fn divide_by_count_and_length() {
        let c = spline();
        let ts = divide_by_count(&c, 7).unwrap();
        assert_eq!(ts.len(), 8);
        let seg = c.length() / 7.0;
        for w in ts.windows(2) {
            assert!((c.length_between(w[0], w[1]) - seg).abs() <= 1e-6);
        }
        let circle = Curve::Arc(Arc::circle(Plane::XY, 1000.0).unwrap());
        assert_eq!(divide_by_count(&circle, 4).unwrap().len(), 4);
        assert_eq!(divide_by_count(&c, 0), Err(GeomError::Degenerate));
        let line =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        assert_eq!(divide_by_length(&line, 250.0).unwrap().len(), 5);
        assert_eq!(divide_by_length(&line, 300.0).unwrap().len(), 4);
        assert_eq!(divide_by_length(&line, 1000.0 - 0.005).unwrap().len(), 2);
        assert_eq!(divide_by_length(&line, 0.01), Err(GeomError::Degenerate));
    }
}

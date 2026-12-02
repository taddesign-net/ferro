//! Splitting curves at parameters or by cutter curves (Rhino Split,
//! Explode; ADR 0014 §3). Lengths in mm, parameters normalised `t`.

use super::intersect::{intersect_curve_curve, CurveIntersection};
use crate::geom::{Arc, Curve, CurveChain, GeomError};
use crate::math::{tol, Angle};

/// One piece of a split curve and its parameter range on the original;
/// `range.0 > range.1` when the piece runs across the seam of a closed
/// curve.
#[derive(Debug, Clone, PartialEq)]
pub struct CurvePiece {
    /// The piece, the same kind as the original where possible (a closed
    /// NURBS piece across its seam stays NURBS; an arc piece stays an arc).
    pub curve: Curve,
    /// Range on the original curve.
    pub range: (f64, f64),
}

/// The curve split at `params` (any order; repeats within `PARAM_TOL`
/// count once). A closed curve split at k parameters gives k pieces (the
/// seam is not a cut); an open one k + 1.
///
/// Fails with `Degenerate` for a parameter outside (0, 1) on an open curve
/// and `ShortCurve` when a piece would be shorter than `SHORT_CURVE_TOL`.
pub fn split_curve(c: &Curve, params: &[f64]) -> Result<Vec<CurvePiece>, GeomError> {
    let mut ts: Vec<f64> = params.to_vec();
    if ts.iter().any(|t| !t.is_finite() || *t < 0.0 || *t > 1.0) {
        return Err(GeomError::Degenerate);
    }
    ts.sort_by(f64::total_cmp);
    ts.dedup_by(|x, y| (*x - *y).abs() <= tol::PARAM_TOL);
    let closed = c.is_closed();
    if !closed
        && ts
            .iter()
            .any(|t| *t <= tol::PARAM_TOL || *t >= 1.0 - tol::PARAM_TOL)
    {
        return Err(GeomError::Degenerate);
    }
    if closed {
        // The seam is not a cut: 0 and 1 are the same point.
        ts.retain(|t| *t > tol::PARAM_TOL && *t < 1.0 - tol::PARAM_TOL);
        if ts.is_empty() {
            return Ok(vec![CurvePiece {
                curve: c.clone(),
                range: (0.0, 1.0),
            }]);
        }
    }
    let mut bounds = vec![0.0];
    bounds.extend(&ts);
    bounds.push(1.0);
    let mut pieces = Vec::with_capacity(bounds.len() - 1);
    for w in bounds.windows(2) {
        if c.length_between(w[0], w[1]) < tol::SHORT_CURVE_TOL
            && !(closed && (w[0] <= 0.0 || w[1] >= 1.0))
        {
            return Err(GeomError::ShortCurve);
        }
        pieces.push((w[0], w[1]));
    }
    if closed {
        // Join the last and first pieces across the seam.
        let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
        if c.length_between(last.0, 1.0) + c.length_between(0.0, first.1) < tol::SHORT_CURVE_TOL {
            return Err(GeomError::ShortCurve);
        }
        let seam = across_seam(c, last.0, first.1)?;
        let mut out = vec![CurvePiece {
            curve: seam,
            range: (last.0, first.1),
        }];
        for (t0, t1) in &pieces[1..pieces.len() - 1] {
            out.push(CurvePiece {
                curve: c.sub_curve(*t0, *t1)?,
                range: (*t0, *t1),
            });
        }
        out.rotate_left(1);
        return Ok(out);
    }
    pieces
        .into_iter()
        .map(|(t0, t1)| {
            Ok(CurvePiece {
                curve: c.sub_curve(t0, t1)?,
                range: (t0, t1),
            })
        })
        .collect()
}

/// The part of a closed curve from `t0` through the seam to `t1`.
fn across_seam(c: &Curve, t0: f64, t1: f64) -> Result<Curve, GeomError> {
    match c {
        Curve::Arc(a) => Ok(Curve::Arc(Arc::from_center(
            *a.plane(),
            a.radius(),
            Angle::from_rad(a.start_angle().rad() + a.sweep().rad() * t0),
            Angle::from_rad(a.sweep().rad() * (1.0 - t0 + t1)),
        )?)),
        _ => {
            let tail = c.sub_curve(t0, 1.0)?.to_nurbs();
            let head = c.sub_curve(0.0, t1)?.to_nurbs();
            Ok(Curve::Nurbs(tail.joined(&head)?))
        }
    }
}

/// Parameters on `c` where the cutters meet it (points and overlap ends),
/// dropping those within `SHORT_CURVE_TOL` of an open curve's ends or of
/// each other, increasing.
pub(crate) fn cut_params(c: &Curve, cutters: &[Curve]) -> Vec<f64> {
    let mut ts = Vec::new();
    for k in cutters {
        for x in intersect_curve_curve(c, k) {
            match x {
                CurveIntersection::Crossing { t_a, .. }
                | CurveIntersection::Tangent { t_a, .. } => ts.push(t_a),
                CurveIntersection::Overlap { a, .. } => ts.extend([a.0, a.1]),
            }
        }
    }
    ts.sort_by(f64::total_cmp);
    let closed = c.is_closed();
    let mut out: Vec<f64> = Vec::new();
    for t in ts {
        let near_end = !closed
            && (c.length_between(0.0, t) < tol::SHORT_CURVE_TOL
                || c.length_between(t, 1.0) < tol::SHORT_CURVE_TOL);
        let near_prev = out
            .last()
            .is_some_and(|p| c.length_between(*p, t) < tol::SHORT_CURVE_TOL);
        if !near_end && !near_prev {
            out.push(t);
        }
    }
    if closed && out.len() > 1 {
        let (first, last) = (out[0], out[out.len() - 1]);
        if c.length_between(last, 1.0) + c.length_between(0.0, first) < tol::SHORT_CURVE_TOL {
            out.pop();
        }
    }
    out
}

/// The curve split where the cutter curves meet it (Rhino Split); cuts
/// within `SHORT_CURVE_TOL` of an end or of another cut are ignored. A
/// curve no cutter meets comes back whole.
pub fn split_curve_by_curves(c: &Curve, cutters: &[Curve]) -> Result<Vec<CurvePiece>, GeomError> {
    split_curve(c, &cut_params(c, cutters))
}

/// A chain's curves (Rhino Explode).
pub fn split_chain(chain: &CurveChain) -> Vec<Curve> {
    chain.curves().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Line, Plane};
    use crate::math::Point3;

    fn line(a: (f64, f64), b: (f64, f64)) -> Curve {
        Curve::Line(
            Line::from_points(Point3::new(a.0, a.1, 0.0), Point3::new(b.0, b.1, 0.0)).unwrap(),
        )
    }

    #[test]
    fn split_at_params_keeps_ends_and_length() {
        let c = line((0.0, 0.0), (1000.0, 0.0));
        let p = split_curve(&c, &[0.7, 0.2, 0.2]).unwrap();
        assert_eq!(p.len(), 3);
        assert!(p[0]
            .curve
            .end()
            .is_almost_equal(Point3::new(200.0, 0.0, 0.0)));
        assert!(tol::eq_len(
            p.iter().map(|x| x.curve.length()).sum(),
            1000.0
        ));
        assert_eq!(split_curve(&c, &[0.0]), Err(GeomError::Degenerate));
        assert_eq!(split_curve(&c, &[0.2, 0.2004]), Err(GeomError::ShortCurve));
        assert!(split_curve(&c, &[0.2, 0.2006]).is_ok());
    }

    #[test]
    fn closed_curves_split_into_k_pieces_across_the_seam() {
        let c = Curve::Arc(Arc::circle(Plane::XY, 1000.0).unwrap());
        let one = split_curve(&c, &[0.25]).unwrap();
        assert_eq!(one.len(), 1);
        assert!(one[0].curve.start().is_almost_equal(c.point_at(0.25)));
        assert!(tol::eq_len(one[0].curve.length(), c.length()));
        let two = split_curve(&c, &[0.25, 0.75]).unwrap();
        assert_eq!(two.len(), 2);
        assert!(matches!(two[1].curve, Curve::Arc(_)));
        assert!(two[1].range.0 > two[1].range.1);
        assert!(tol::eq_len(
            two[0].curve.length() + two[1].curve.length(),
            c.length()
        ));
        let n = Curve::Nurbs(c.to_nurbs());
        let pieces = split_curve(&n, &[0.3, 0.6]).unwrap();
        assert!(tol::eq_len(
            pieces.iter().map(|x| x.curve.length()).sum(),
            c.length()
        ));
    }

    #[test]
    fn split_by_cutters_ignores_cuts_at_ends() {
        let c = line((0.0, 0.0), (1000.0, 0.0));
        let cutters = [
            line((300.0, -100.0), (300.0, 100.0)),
            line((600.0, -100.0), (600.0, 100.0)),
            line((0.3, -100.0), (0.3, 100.0)),
        ];
        let p = split_curve_by_curves(&c, &cutters).unwrap();
        assert_eq!(p.len(), 3);
        let miss = [line((300.0, 10.0), (300.0, 100.0))];
        assert_eq!(split_curve_by_curves(&c, &miss).unwrap().len(), 1);
    }
}

//! Chamfers between two curves and at the corners of a chain (Rhino
//! Chamfer; ADR 0014 §3). Distances are arc lengths from the corner, mm.

use super::divide::param_at_length;
use super::fillet::{find_corner, rebuild_chain, sharp_joints, too_large, Corner, CornerCut};
use crate::geom::{Curve, CurveChain, GeomError, Line};
use crate::math::{tol, Point3};

/// Parameters on `a` and `b` at `d1` / `d2` mm of arc from the corner
/// into the kept parts.
fn chamfer_params(c: &Corner, d1: f64, d2: f64) -> Result<(f64, f64), GeomError> {
    let along = |curve: &Curve, t: f64, before: bool, d: f64| {
        let at = curve.length_between(0.0, t);
        let s = if before { at - d } else { at + d };
        if s < -tol::VERTEX_TOL || s > curve.length() + tol::VERTEX_TOL {
            return Err(GeomError::FilletTooLarge);
        }
        param_at_length(curve, s.clamp(0.0, curve.length()))
    };
    Ok((
        along(&c.a, c.ta, c.a_before, d1)?,
        along(&c.b, c.tb, c.b_before, d2)?,
    ))
}

/// Chamfer of `a` and `b` at their corner nearest the picks: each curve is
/// cut `d1` / `d2` mm (along the curve) from the corner and the cuts joined
/// by a line. Distances of 0 trim the curves to meet.
///
/// Fails with `Degenerate` for a negative distance or only one of them 0,
/// `NoIntersection` when the curves never meet and `FilletTooLarge` when a
/// distance is longer than the kept part.
pub fn chamfer_curves(
    a: &Curve,
    b: &Curve,
    d1: f64,
    d2: f64,
    pick_a: Point3,
    pick_b: Point3,
) -> Result<CornerCut, GeomError> {
    if !(d1.is_finite() && d2.is_finite()) || d1 < 0.0 || d2 < 0.0 {
        return Err(GeomError::Degenerate);
    }
    let c = find_corner(a, b, pick_a, pick_b)?;
    let zero = (d1 <= tol::VERTEX_TOL, d2 <= tol::VERTEX_TOL);
    if zero.0 && zero.1 {
        let (first, second) = c.trimmed_at(c.ta, c.tb)?;
        return Ok(CornerCut {
            first,
            corner: None,
            second,
        });
    }
    if zero.0 || zero.1 {
        return Err(GeomError::Degenerate);
    }
    let (s, t) = chamfer_params(&c, d1, d2)?;
    let line = Line::from_points(c.a.point_at(s), c.b.point_at(t))?;
    let (first, second) = c.trimmed_at(s, t).map_err(too_large)?;
    Ok(CornerCut {
        first,
        corner: Some(Curve::Line(line)),
        second,
    })
}

/// Every sharp corner of the chain chamfered `d1` mm back along the curve
/// before it and `d2` mm along the curve after it; tangent joints are left
/// alone. Fails with `FilletTooLarge` when chamfers overlap on a curve or a
/// distance is too long, `Degenerate` for a distance not positive.
pub fn chamfer_chain_corners(
    chain: &CurveChain,
    d1: f64,
    d2: f64,
) -> Result<CurveChain, GeomError> {
    if !(d1.is_finite() && d2.is_finite()) || d1 <= tol::VERTEX_TOL || d2 <= tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let cs = chain.curves();
    let n = cs.len();
    let mut ranges = vec![(0.0, 1.0); n];
    let mut corners: Vec<Option<Curve>> = vec![None; n];
    for i in sharp_joints(chain) {
        let j = (i + 1) % n;
        let c = Corner {
            a: cs[i].clone(),
            b: cs[j].clone(),
            ta: 1.0,
            tb: 0.0,
            a_before: true,
            b_before: false,
        };
        let (s, t) = chamfer_params(&c, d1, d2)?;
        ranges[i].1 = s;
        ranges[j].0 = t;
        corners[i] = Some(Curve::Line(Line::from_points(
            c.a.point_at(s),
            c.b.point_at(t),
        )?));
    }
    rebuild_chain(chain, &ranges, &corners)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Plane};
    use crate::math::{Angle, Transform, UnitVec3, Vec3};

    #[test]
    fn chamfers_lines_and_arcs_at_arc_length() {
        for far in [0.0, 5.0e6] {
            for deg in [0.0, 30.0, 45.0] {
                let f = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, far, 0.0)));
                let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
                let a = Curve::Line(Line::from_points(p(0.0, 0.0), p(1000.0, 0.0)).unwrap());
                let b = Curve::Line(Line::from_points(p(1000.0, 0.0), p(1000.0, 1000.0)).unwrap());
                let cut = chamfer_curves(&a, &b, 200.0, 300.0, a.start(), b.end()).unwrap();
                assert!(cut.first.end().is_almost_equal(p(800.0, 0.0)));
                assert!(cut.second.start().is_almost_equal(p(1000.0, 300.0)));
                cut.to_chain().unwrap();
                let arc = Curve::Arc(
                    Arc::from_center(
                        Plane::XY.transformed(&f).unwrap(),
                        1000.0,
                        Angle::ZERO,
                        Angle::from_deg(90.0),
                    )
                    .unwrap(),
                );
                let cut = chamfer_curves(&arc, &b, 100.0, 100.0, arc.end(), b.end()).unwrap();
                assert!(tol::eq_len(cut.first.length(), arc.length() - 100.0));
            }
        }
    }

    #[test]
    fn too_long_zero_and_chain() {
        let a =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let b = Curve::Line(
            Line::from_points(
                Point3::new(1000.0, 0.0, 0.0),
                Point3::new(1000.0, 1000.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(
            chamfer_curves(&a, &b, 1000.02, 10.0, a.start(), b.end()),
            Err(GeomError::FilletTooLarge)
        );
        assert_eq!(
            chamfer_curves(&a, &b, 10.0, 0.0, a.start(), b.end()),
            Err(GeomError::Degenerate)
        );
        assert!(chamfer_curves(&a, &b, 0.0, 0.0, a.start(), b.end())
            .unwrap()
            .corner
            .is_none());
        let square = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
            Point3::ORIGIN,
        ])
        .unwrap();
        let c = chamfer_chain_corners(&square, 100.0, 100.0).unwrap();
        assert_eq!(c.curves().len(), 8);
        assert!(c.is_closed());
        assert_eq!(
            chamfer_chain_corners(&square, 600.0, 600.0),
            Err(GeomError::FilletTooLarge)
        );
    }
}

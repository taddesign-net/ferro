//! Trimming curves at cutters (Rhino Trim; ADR 0014 §3). Lengths in mm.

use super::split::{cut_params, split_curve, CurvePiece};
use crate::geom::{Curve, GeomError};
use crate::math::Point3;

/// `c` with the piece nearest `pick` removed, the pieces being bounded by
/// the cutters (Rhino Trim: click the part to remove). Returns the kept
/// pieces in order along the curve (none when the only piece is removed).
///
/// Fails with `NoIntersection` when no cutter meets the curve away from
/// its ends, and as [`split_curve`] otherwise.
pub fn trim_curve(
    c: &Curve,
    cutters: &[Curve],
    pick: Point3,
) -> Result<Vec<CurvePiece>, GeomError> {
    let params = cut_params(c, cutters);
    if params.is_empty() {
        return Err(GeomError::NoIntersection);
    }
    let pieces = split_curve(c, &params)?;
    let t = c.closest_param(pick);
    let hit = |p: &CurvePiece| {
        let (a, b) = p.range;
        if a < b {
            t >= a && t <= b
        } else {
            t >= a || t <= b
        }
    };
    let mut removed = false;
    Ok(pieces
        .into_iter()
        .filter(|p| {
            if !removed && hit(p) {
                removed = true;
                false
            } else {
                true
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line, Plane};
    use crate::math::{tol, Angle, Transform, UnitVec3, Vec3};

    #[test]
    fn trims_the_picked_side_rotated_and_far() {
        for far in [0.0, 5.0e6] {
            for deg in [0.0, 30.0, 45.0] {
                let f = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, 0.0, 0.0)));
                let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
                let c = Curve::Line(Line::from_points(p(0.0, 0.0), p(1000.0, 0.0)).unwrap());
                let k1 = Curve::Line(Line::from_points(p(300.0, -100.0), p(300.0, 100.0)).unwrap());
                let k2 = Curve::Line(Line::from_points(p(700.0, -100.0), p(700.0, 100.0)).unwrap());
                let kept = trim_curve(&c, &[k1.clone(), k2.clone()], p(500.0, 20.0)).unwrap();
                assert_eq!(kept.len(), 2);
                assert!(kept[0].curve.end().is_almost_equal(p(300.0, 0.0)));
                assert!(kept[1].curve.start().is_almost_equal(p(700.0, 0.0)));
                let kept = trim_curve(&c, &[k1], p(100.0, 0.0)).unwrap();
                assert_eq!(kept.len(), 1);
                assert!(tol::eq_len(kept[0].curve.length(), 700.0));
            }
        }
    }

    #[test]
    fn trimming_a_circle_and_missing_cutters() {
        let c = Curve::Arc(Arc::circle(Plane::XY, 1000.0).unwrap());
        let k = Curve::Line(
            Line::from_points(
                Point3::new(500.0, -2000.0, 0.0),
                Point3::new(500.0, 2000.0, 0.0),
            )
            .unwrap(),
        );
        let kept = trim_curve(&c, std::slice::from_ref(&k), Point3::new(1000.0, 0.0, 0.0)).unwrap();
        assert_eq!(kept.len(), 1);
        assert!(kept[0]
            .curve
            .point_at(0.5)
            .is_almost_equal(Point3::new(-1000.0, 0.0, 0.0)));
        let far = Curve::Line(
            Line::from_points(
                Point3::new(1500.0, -10.0, 0.0),
                Point3::new(1500.0, 10.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(
            trim_curve(&c, &[far], Point3::ORIGIN),
            Err(GeomError::NoIntersection)
        );
    }
}

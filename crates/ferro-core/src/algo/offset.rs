//! Planar curve offsets (Rhino OffsetCrv; ADR 0014 §3): exact for lines and
//! arcs, sample-and-fit within `fit_tol` for NURBS (Piegl–Tiller). A
//! positive distance offsets to the left of the direction of travel seen
//! from the plane normal (the side `normal × tangent` points to). Lengths
//! in mm.

use super::construct::short_arc;
use super::interpolate::{chord_params, fit_through};
use super::intersect::{intersect_curve_curve, CurveIntersection};
use crate::geom::{Arc, Curve, CurveChain, GeomError, Line, Plane, TessellationSpec};
use crate::math::{tol, Angle, Point3, Vec3};

/// How offset pieces are joined where the original turns away from the
/// offset side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerStyle {
    /// The pieces' end tangents are extended until they meet.
    Sharp,
    /// An arc about the original corner.
    Round,
    /// A straight line between the piece ends.
    Chamfer,
}

/// An offset curve and the largest deviation found from the true offset
/// (0 for lines and arcs).
#[derive(Debug, Clone, PartialEq)]
pub struct Offset {
    /// The offset curve.
    pub curve: Curve,
    /// Largest distance found between `curve` and the true offset (mm).
    pub deviation: f64,
}

/// Checks a deviation sample count.
const CHECK_SAMPLES: usize = 200;

/// `c` offset by `distance` in `plane` (positive: left). Lines and arcs are
/// exact; a NURBS curve is fitted through samples of the true offset and
/// checked at 200 parameters to lie within `fit_tol`.
///
/// Fails with `NotPlanar` when the curve is not parallel to the plane,
/// `OffsetTooLarge` when the distance is at least the radius of curvature
/// on the offset side, `FitFailed` when `fit_tol` cannot be reached and
/// `Degenerate` for a distance of 0.
pub fn offset_curve(
    c: &Curve,
    distance: f64,
    plane: &Plane,
    fit_tol: f64,
) -> Result<Offset, GeomError> {
    if !distance.is_finite() || distance.abs() <= tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let n = plane.normal().as_vec();
    match c {
        Curve::Line(l) => {
            let d = l.direction().as_vec();
            if d.dot(n).abs() > tol::ANGLE_TOL {
                return Err(GeomError::NotPlanar);
            }
            let shift = n.cross(d) * distance;
            Ok(Offset {
                curve: Curve::Line(Line::from_points(l.start() + shift, l.end() + shift)?),
                deviation: 0.0,
            })
        }
        Curve::Arc(a) => {
            let along = a.normal().dot(plane.normal());
            if along.abs() < 1.0 - tol::ANGLE_TOL {
                return Err(GeomError::NotPlanar);
            }
            // Counter-clockwise seen from the normal: left is the centre.
            let r = if along > 0.0 {
                a.radius() - distance
            } else {
                a.radius() + distance
            };
            if r <= tol::VERTEX_TOL {
                return Err(GeomError::OffsetTooLarge);
            }
            Ok(Offset {
                curve: Curve::Arc(Arc::from_center(*a.plane(), r, a.start_angle(), a.sweep())?),
                deviation: 0.0,
            })
        }
        Curve::Nurbs(nc) => {
            let h0 = plane.signed_distance_to(nc.control_points()[0]);
            if nc
                .control_points()
                .iter()
                .any(|p| (plane.signed_distance_to(*p) - h0).abs() > tol::VERTEX_TOL)
            {
                return Err(GeomError::NotPlanar);
            }
            offset_nurbs(c, distance, n, fit_tol)
        }
    }
}

/// The true offset point and direction at `t`.
fn true_offset(c: &Curve, t: f64, distance: f64, n: Vec3) -> Option<(Point3, Vec3)> {
    let tan = c.tangent_at(t)?.as_vec();
    Some((c.point_at(t) + n.cross(tan) * distance, tan))
}

fn offset_nurbs(c: &Curve, distance: f64, n: Vec3, fit_tol: f64) -> Result<Offset, GeomError> {
    // The offset cusps where the signed curvature reaches 1 / distance.
    let dense = c.tessellate_params_with(&TessellationSpec::DISPLAY);
    let mut probe: Vec<f64> = dense.clone();
    probe.extend(dense.windows(2).map(|w| 0.5 * (w[0] + w[1])));
    for t in &probe {
        let d = c.derivatives_at(*t, 2);
        let s = d[0].length();
        if s <= f64::MIN_POSITIVE {
            return Err(GeomError::Degenerate);
        }
        let k = n.dot(d[0].cross(d[1])) / (s * s * s);
        if k * distance >= 1.0 - tol::PARAM_TOL {
            return Err(GeomError::OffsetTooLarge);
        }
    }
    let checks: Vec<f64> = (0..=CHECK_SAMPLES)
        .map(|i| i as f64 / CHECK_SAMPLES as f64)
        .collect();
    let mut ts = c.tessellate_params_with(&TessellationSpec {
        max_chord: 1.0,
        max_angle: Angle::from_rad(std::f64::consts::PI / 12.0),
        max_segments: 4096,
    });
    loop {
        let mut pts = Vec::with_capacity(ts.len());
        for t in &ts {
            pts.push(
                true_offset(c, *t, distance, n)
                    .ok_or(GeomError::Degenerate)?
                    .0,
            );
        }
        let (_, t0) = true_offset(c, 0.0, distance, n).ok_or(GeomError::Degenerate)?;
        let (_, t1) = true_offset(c, 1.0, distance, n).ok_or(GeomError::Degenerate)?;
        let params = chord_params(&pts)?;
        let total: f64 = pts.windows(2).map(|w| w[0].distance_to(w[1])).sum();
        let fit = fit_through(&pts, &params, 3, Some((t0 * total, t1 * total)))?;
        let mut dev: f64 = 0.0;
        for t in &checks {
            let (p, _) = true_offset(c, *t, distance, n).ok_or(GeomError::Degenerate)?;
            // The fit's parameter near `t`, interpolated between samples, seeds
            // a local closest-point search.
            let k = ts.partition_point(|x| x <= t).clamp(1, ts.len() - 1);
            let f = (t - ts[k - 1]) / (ts[k] - ts[k - 1]);
            let guess = params[k - 1] + (params[k] - params[k - 1]) * f;
            let q = fit.point_at(fit.closest_param_near(p, guess));
            dev = dev.max(q.distance_to(p));
        }
        let fit = Curve::Nurbs(fit);
        if dev <= fit_tol {
            return Ok(Offset {
                curve: fit,
                deviation: dev,
            });
        }
        if ts.len() * 2 > 4096 {
            return Err(GeomError::FitFailed);
        }
        let mids: Vec<f64> = ts.windows(2).map(|w| 0.5 * (w[0] + w[1])).collect();
        ts.extend(mids);
        ts.sort_by(f64::total_cmp);
    }
}

/// A chain offset by `distance` in `plane` (positive: left), its pieces
/// joined at the corners: overlapping pieces are trimmed where they cross,
/// pieces that part are joined by `corners`. Tangent joints stay joined.
///
/// Fails as [`offset_curve`], and with `OffsetTooLarge` when trimmed
/// pieces no longer meet (the distance swallows a piece).
pub fn offset_chain(
    chain: &CurveChain,
    distance: f64,
    plane: &Plane,
    corners: CornerStyle,
    fit_tol: f64,
) -> Result<CurveChain, GeomError> {
    let src = chain.curves();
    let n = src.len();
    let mut offs: Vec<Curve> = Vec::with_capacity(n);
    for c in src {
        offs.push(offset_curve(c, distance, plane, fit_tol)?.curve);
    }
    let normal = plane.normal().as_vec();
    let joints = if chain.is_closed() { n } else { n - 1 };
    // Pieces inserted after offset i.
    let mut extra: Vec<Vec<Curve>> = vec![Vec::new(); n];
    for i in 0..joints {
        let j = (i + 1) % n;
        let corner = src[i].end();
        let (te, ts) = (
            src[i].tangent_at(1.0).ok_or(GeomError::Degenerate)?,
            src[j].tangent_at(0.0).ok_or(GeomError::Degenerate)?,
        );
        let (e, s) = (offs[i].end(), offs[j].start());
        if e.is_almost_equal(s) {
            continue;
        }
        let turn = normal.dot(te.as_vec().cross(ts.as_vec()));
        if turn * distance > 0.0 {
            // The offset is on the inside of the turn: trim where they cross.
            let hit = intersect_curve_curve(&offs[i], &offs[j])
                .into_iter()
                .filter_map(|x| match x {
                    CurveIntersection::Crossing { t_a, t_b, .. }
                    | CurveIntersection::Tangent { t_a, t_b, .. } => Some((t_a, t_b)),
                    CurveIntersection::Overlap { .. } => None,
                })
                .max_by(|x, y| (x.0 - x.1).total_cmp(&(y.0 - y.1)))
                .ok_or(GeomError::OffsetTooLarge)?;
            offs[i] = offs[i]
                .sub_curve(0.0, hit.0)
                .map_err(|_| GeomError::OffsetTooLarge)?;
            offs[j] = offs[j]
                .sub_curve(hit.1, 1.0)
                .map_err(|_| GeomError::OffsetTooLarge)?;
            continue;
        }
        match corners {
            CornerStyle::Round => extra[i].push(Curve::Arc(short_arc(corner, e, s)?)),
            CornerStyle::Chamfer => extra[i].push(Curve::Line(Line::from_points(e, s)?)),
            CornerStyle::Sharp => {
                let k = ray_meet(e, te.as_vec(), s, ts.as_vec(), normal)
                    .ok_or(GeomError::Degenerate)?;
                match &offs[i] {
                    Curve::Line(l) => offs[i] = Curve::Line(Line::from_points(l.start(), k)?),
                    _ => extra[i].push(Curve::Line(Line::from_points(e, k)?)),
                }
                match &offs[j] {
                    Curve::Line(l) => offs[j] = Curve::Line(Line::from_points(k, l.end())?),
                    _ => extra[i].push(Curve::Line(Line::from_points(k, s)?)),
                }
            }
        }
    }
    let mut out = Vec::new();
    for (c, x) in offs.into_iter().zip(extra) {
        out.push(c);
        out.extend(x);
    }
    CurveChain::from_curves(out)
}

/// Where the ray from `e` along `te` meets the ray back from `s` along
/// `-ts`, in the plane with normal `n`.
fn ray_meet(e: Point3, te: Vec3, s: Point3, ts: Vec3, n: Vec3) -> Option<Point3> {
    let cross = te.cross(ts).dot(n);
    if cross.abs() <= tol::ANGLE_TOL {
        return None;
    }
    let u = (s - e).cross(ts).dot(n) / cross;
    Some(e + te * u)
}

/// The chain offset to both sides by `distance`. With `cap` an open chain
/// gives one closed chain (left offset, end cap, right offset reversed,
/// start cap); otherwise, or for a closed chain, the two offsets.
pub fn offset_chain_both_sides(
    chain: &CurveChain,
    distance: f64,
    plane: &Plane,
    corners: CornerStyle,
    cap: bool,
    fit_tol: f64,
) -> Result<Vec<CurveChain>, GeomError> {
    let d = distance.abs();
    let left = offset_chain(chain, d, plane, corners, fit_tol)?;
    let right = offset_chain(chain, -d, plane, corners, fit_tol)?;
    if !cap || chain.is_closed() {
        return Ok(vec![left, right]);
    }
    let mut v = left.curves().to_vec();
    v.push(Curve::Line(Line::from_points(left.end(), right.end())?));
    v.extend(right.reversed().into_curves());
    v.push(Curve::Line(Line::from_points(right.start(), left.start())?));
    Ok(vec![CurveChain::from_curves(v)?])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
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

    #[test]
    fn lines_and_arcs_offset_exactly() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let plane = Plane::XY.transformed(&f).unwrap();
            let l = Curve::Line(Line::from_points(p(0.0, 0.0), p(1000.0, 0.0)).unwrap());
            let o = offset_curve(&l, 100.0, &plane, tol::VERTEX_TOL).unwrap();
            assert!(o.curve.start().is_almost_equal(p(0.0, 100.0)));
            let a = Curve::Arc(
                Arc::from_center(plane, 1000.0, Angle::ZERO, Angle::from_deg(90.0)).unwrap(),
            );
            let o = offset_curve(&a, 100.0, &plane, tol::VERTEX_TOL).unwrap();
            assert!(o.curve.start().is_almost_equal(p(900.0, 0.0)));
            let o = offset_curve(&a.reversed(), 100.0, &plane, tol::VERTEX_TOL).unwrap();
            assert!(o.curve.end().is_almost_equal(p(1100.0, 0.0)));
            assert_eq!(
                offset_curve(&a, 1000.0, &plane, tol::VERTEX_TOL),
                Err(GeomError::OffsetTooLarge)
            );
        }
    }

    #[test]
    fn nurbs_offset_within_fit_tol_at_200_samples() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let plane = Plane::XY.transformed(&f).unwrap();
            let c = Curve::Nurbs(
                interpolate_points(
                    &[
                        p(0.0, 0.0),
                        p(2000.0, 1500.0),
                        p(4000.0, -500.0),
                        p(6000.0, 800.0),
                    ],
                    3,
                    None,
                )
                .unwrap(),
            );
            for d in [150.0, -150.0] {
                let o = offset_curve(&c, d, &plane, tol::VERTEX_TOL).unwrap();
                assert!(o.deviation <= tol::VERTEX_TOL);
                for i in 0..=200 {
                    let t = i as f64 / 200.0;
                    let tan = c.tangent_at(t).unwrap().as_vec();
                    let q = c.point_at(t) + plane.normal().as_vec().cross(tan) * d;
                    assert!(o.curve.closest_point(q).distance_to(q) <= tol::VERTEX_TOL);
                }
            }
        }
    }

    #[test]
    fn nurbs_offset_past_curvature_and_off_plane_fail() {
        let c = Curve::Nurbs(
            interpolate_points(
                &[
                    Point3::ORIGIN,
                    Point3::new(1000.0, 1000.0, 0.0),
                    Point3::new(2000.0, 0.0, 0.0),
                ],
                3,
                None,
            )
            .unwrap(),
        );
        assert_eq!(
            offset_curve(&c, -5000.0, &Plane::XY, 0.01),
            Err(GeomError::OffsetTooLarge)
        );
        let tilted = Plane::from_origin_normal(Point3::ORIGIN, UnitVec3::X);
        assert_eq!(
            offset_curve(&c, 10.0, &tilted, 0.01),
            Err(GeomError::NotPlanar)
        );
        assert_eq!(
            offset_curve(&c, 0.0, &Plane::XY, 0.01),
            Err(GeomError::Degenerate)
        );
    }

    #[test]
    fn chain_corners_sharp_round_chamfer_and_trim() {
        let l_shape = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(2000.0, 0.0, 0.0),
            Point3::new(2000.0, 2000.0, 0.0),
        ])
        .unwrap();
        // Right of a left turn: the corner opens.
        let sharp = offset_chain(&l_shape, -100.0, &Plane::XY, CornerStyle::Sharp, 0.01).unwrap();
        assert_eq!(sharp.curves().len(), 2);
        assert!(sharp.curves()[0]
            .end()
            .is_almost_equal(Point3::new(2100.0, -100.0, 0.0)));
        let round = offset_chain(&l_shape, -100.0, &Plane::XY, CornerStyle::Round, 0.01).unwrap();
        assert_eq!(round.curves().len(), 3);
        assert!(tol::eq_len(
            round.length(),
            2.0 * 2000.0 + std::f64::consts::FRAC_PI_2 * 100.0
        ));
        let chamfer =
            offset_chain(&l_shape, -100.0, &Plane::XY, CornerStyle::Chamfer, 0.01).unwrap();
        assert_eq!(chamfer.curves().len(), 3);
        // Left of a left turn: the pieces overlap and are trimmed.
        let inner = offset_chain(&l_shape, 100.0, &Plane::XY, CornerStyle::Round, 0.01).unwrap();
        assert_eq!(inner.curves().len(), 2);
        assert!(inner.curves()[0]
            .end()
            .is_almost_equal(Point3::new(1900.0, 100.0, 0.0)));
        let both =
            offset_chain_both_sides(&l_shape, 100.0, &Plane::XY, CornerStyle::Sharp, true, 0.01)
                .unwrap();
        assert_eq!(both.len(), 1);
        assert!(both[0].is_closed());
        let square = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
            Point3::ORIGIN,
        ])
        .unwrap();
        let grown = offset_chain(&square, -100.0, &Plane::XY, CornerStyle::Sharp, 0.01).unwrap();
        assert!(grown.is_closed() && tol::eq_len(grown.length(), 4800.0));
        let shrunk = offset_chain(&square, 100.0, &Plane::XY, CornerStyle::Sharp, 0.01).unwrap();
        assert!(shrunk.is_closed() && tol::eq_len(shrunk.length(), 3200.0));
        assert_eq!(
            offset_chain(&square, 600.0, &Plane::XY, CornerStyle::Sharp, 0.01),
            Err(GeomError::OffsetTooLarge)
        );
    }
}

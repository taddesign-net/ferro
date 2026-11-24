//! Fillets between two curves and at the corners of a chain (Rhino
//! Fillet, FilletCorners; ADR 0014 §3). Lengths in mm.

use super::construct::{curve_in_plane, short_arc, tangent_circle};
use super::intersect::{intersect_curve_curve, CurveIntersection};
use crate::geom::{plane_through_points, Arc, Curve, CurveChain, GeomError, Line, Plane};
use crate::math::{tol, Point3, UnitVec3, Vec3};

/// Two curves trimmed to a corner and the piece between them, so that
/// `first → corner → second` is a chain ([`fillet_curves`],
/// [`super::chamfer_curves`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CornerCut {
    /// The kept part of the first curve, ending where the corner piece
    /// starts.
    pub first: Curve,
    /// The fillet arc or chamfer line; `None` for a zero radius or
    /// distance (the curves are trimmed to meet).
    pub corner: Option<Curve>,
    /// The kept part of the second curve, starting where the corner piece
    /// ends.
    pub second: Curve,
}

impl CornerCut {
    /// The three pieces as one chain.
    pub fn to_chain(&self) -> Result<CurveChain, GeomError> {
        let mut v = vec![self.first.clone()];
        v.extend(self.corner.clone());
        v.push(self.second.clone());
        CurveChain::from_curves(v)
    }
}

/// Where two curves meet and which side of each is kept.
#[derive(Debug, Clone)]
pub(crate) struct Corner {
    pub a: Curve,
    pub b: Curve,
    /// Corner parameter on `a` and `b`.
    pub ta: f64,
    pub tb: f64,
    /// `true` when the kept part of `a` is `[0, ta]` (else `[ta, 1]`).
    pub a_before: bool,
    /// `true` when the kept part of `b` is `[0, tb]`.
    pub b_before: bool,
}

impl Corner {
    /// Unit directions from the corner into the kept parts.
    fn directions(&self) -> Result<(UnitVec3, UnitVec3), GeomError> {
        let da = self.a.tangent_at(self.ta).ok_or(GeomError::Degenerate)?;
        let db = self.b.tangent_at(self.tb).ok_or(GeomError::Degenerate)?;
        Ok((
            if self.a_before { -da } else { da },
            if self.b_before { -db } else { db },
        ))
    }

    /// Kept part of `a` from its far end to parameter `s`, oriented to end
    /// at `s`; of `b` from `t` to its far end, oriented to start at `t`.
    pub(crate) fn trimmed_at(&self, s: f64, t: f64) -> Result<(Curve, Curve), GeomError> {
        let first = if self.a_before {
            self.a.sub_curve(0.0, s)?
        } else {
            self.a.sub_curve(s, 1.0)?.reversed()
        };
        let second = if self.b_before {
            self.b.sub_curve(0.0, t)?.reversed()
        } else {
            self.b.sub_curve(t, 1.0)?
        };
        Ok((first, second))
    }

    /// Kept parameter range of `a` and `b`.
    fn ranges(&self) -> [(f64, f64); 2] {
        [
            if self.a_before {
                (0.0, self.ta)
            } else {
                (self.ta, 1.0)
            },
            if self.b_before {
                (0.0, self.tb)
            } else {
                (self.tb, 1.0)
            },
        ]
    }
}

/// The corner of `a` and `b` nearest the picks: an intersection of the
/// curves, or for two lines that do not reach each other the meeting point
/// of their infinite lines (the lines are extended). The picks choose
/// which side of the corner each curve keeps.
pub(crate) fn find_corner(
    a: &Curve,
    b: &Curve,
    pick_a: Point3,
    pick_b: Point3,
) -> Result<Corner, GeomError> {
    let mut best: Option<(f64, f64, f64)> = None;
    for x in intersect_curve_curve(a, b) {
        let (s, t, p) = match x {
            CurveIntersection::Crossing { point, t_a, t_b }
            | CurveIntersection::Tangent { point, t_a, t_b } => (t_a, t_b, point),
            CurveIntersection::Overlap { .. } => continue,
        };
        let score = p.distance_to(pick_a) + p.distance_to(pick_b);
        if best.is_none_or(|b| score < b.0) {
            best = Some((score, s, t));
        }
    }
    let (mut a, mut b) = (a.clone(), b.clone());
    let (ta, tb) = match best {
        Some((_, s, t)) => (s, t),
        None => {
            let (Curve::Line(la), Curve::Line(lb)) = (&a, &b) else {
                return Err(GeomError::NoIntersection);
            };
            let x = line_meet(la, lb).ok_or(GeomError::NoIntersection)?;
            let (na, sa) = extend_line_to(la, x)?;
            let (nb, sb) = extend_line_to(lb, x)?;
            a = Curve::Line(na);
            b = Curve::Line(nb);
            (sa, sb)
        }
    };
    let a_before = a.closest_param(pick_a) < ta;
    let b_before = b.closest_param(pick_b) < tb;
    Ok(Corner {
        a,
        b,
        ta,
        tb,
        a_before,
        b_before,
    })
}

/// Meeting point of two coplanar, non-parallel infinite lines.
fn line_meet(a: &Line, b: &Line) -> Option<Point3> {
    let (d1, d2) = (a.direction().as_vec(), b.direction().as_vec());
    let n = d1.cross(d2);
    let n2 = n.length_squared();
    if n2 <= tol::ANGLE_TOL * tol::ANGLE_TOL {
        return None;
    }
    let r = b.start() - a.start();
    if r.dot(n).abs() / n2.sqrt() > tol::VERTEX_TOL {
        return None;
    }
    let s = r.cross(d2).dot(n) / n2;
    Some(a.start() + d1 * s)
}

/// The line extended (if needed) to reach `x` on its infinite line, and
/// the parameter of `x` on the result.
fn extend_line_to(l: &Line, x: Point3) -> Result<(Line, f64), GeomError> {
    let t = l.direction().as_vec().dot(x - l.start()) / l.length();
    if t > 1.0 {
        Ok((Line::from_points(l.start(), x)?, 1.0))
    } else if t < 0.0 {
        Ok((Line::from_points(x, l.end())?, 0.0))
    } else {
        Ok((*l, t))
    }
}

/// The plane of a corner: `plane` if given, else the plane of both curves,
/// else the plane of the two directions at the corner. Fails with
/// `NotPlanar` when a curve leaves it.
fn corner_plane(c: &Corner, plane: Option<&Plane>) -> Result<Plane, GeomError> {
    let pl = match plane {
        Some(p) => *p,
        None => {
            let mut pts = c.a.tessellate();
            pts.extend(c.b.tessellate());
            match plane_through_points(&pts) {
                Ok(p) => p,
                Err(GeomError::NotPlanar) => return Err(GeomError::NotPlanar),
                Err(_) => {
                    let (da, db) = c.directions()?;
                    let n = da.cross(db).ok_or(GeomError::Degenerate)?;
                    Plane::from_origin_normal(c.a.point_at(c.ta), n)
                }
            }
        }
    };
    if !curve_in_plane(&c.a, &pl) || !curve_in_plane(&c.b, &pl) {
        return Err(GeomError::NotPlanar);
    }
    Ok(pl)
}

/// Fillet of the corner: tangent parameters on `a` and `b` and the arc.
fn fillet_corner(c: &Corner, radius: f64, plane: &Plane) -> Result<(f64, f64, Arc), GeomError> {
    let (da, db) = c.directions()?;
    let angle = da
        .as_vec()
        .angle_to(db.as_vec())
        .ok_or(GeomError::Degenerate)?;
    if angle <= tol::ANGLE_TOL || std::f64::consts::PI - angle <= tol::ANGLE_TOL {
        return Err(GeomError::Degenerate);
    }
    let n = plane.normal().as_vec();
    let side = |t: Vec3, toward: Vec3| {
        if n.cross(t).dot(toward) >= 0.0 {
            1.0
        } else {
            -1.0
        }
    };
    let ta_vec = c.a.derivatives_at(c.ta, 1)[0];
    let tb_vec = c.b.derivatives_at(c.tb, 1)[0];
    let sides = (side(ta_vec, db.as_vec()), side(tb_vec, da.as_vec()));
    // Initial guess: the distance along straight sides, r / tan(θ/2).
    let reach = radius / (0.5 * angle).tan();
    let guess = |curve: &Curve, t: f64, before: bool| {
        let speed = curve.derivatives_at(t, 1)[0]
            .length()
            .max(f64::MIN_POSITIVE);
        let dt = reach / speed;
        if before {
            (t - dt).max(0.0)
        } else {
            (t + dt).min(1.0)
        }
    };
    let start = (guess(&c.a, c.ta, c.a_before), guess(&c.b, c.tb, c.b_before));
    let (s, t, center) = tangent_circle(&c.a, &c.b, radius, plane, sides, start, c.ranges())
        .ok_or(GeomError::FilletTooLarge)?;
    // A tangent point at the far end of a curve: the radius does not fit.
    let far = |before: bool| if before { 0.0 } else { 1.0 };
    if (s - far(c.a_before)).abs() <= tol::PARAM_TOL
        || (t - far(c.b_before)).abs() <= tol::PARAM_TOL
    {
        return Err(GeomError::FilletTooLarge);
    }
    let arc = short_arc(center, c.a.point_at(s), c.b.point_at(t))?;
    Ok((s, t, arc))
}

/// Fillet of radius `radius` between `a` and `b` at their corner nearest
/// the picks (Rhino Fillet): the curves are trimmed (lines extended when
/// they do not reach) and joined by an arc tangent to both. A radius of 0
/// trims the curves to meet. `plane` is the fillet plane; `None` takes the
/// curves' own.
///
/// Fails with `NoIntersection` when the curves never meet (lines: are
/// parallel or skew), `Degenerate` when they meet tangentially,
/// `NotPlanar` when they are not in one plane, `FilletTooLarge` when the
/// radius does not fit the kept parts and `InvalidRadius` for a negative
/// radius.
pub fn fillet_curves(
    a: &Curve,
    b: &Curve,
    radius: f64,
    pick_a: Point3,
    pick_b: Point3,
    plane: Option<&Plane>,
) -> Result<CornerCut, GeomError> {
    if !radius.is_finite() || radius < 0.0 {
        return Err(GeomError::InvalidRadius);
    }
    let c = find_corner(a, b, pick_a, pick_b)?;
    if radius <= tol::VERTEX_TOL {
        let (first, second) = c.trimmed_at(c.ta, c.tb)?;
        return Ok(CornerCut {
            first,
            corner: None,
            second,
        });
    }
    let pl = corner_plane(&c, plane)?;
    let (s, t, arc) = fillet_corner(&c, radius, &pl)?;
    let (first, second) = c.trimmed_at(s, t).map_err(too_large)?;
    Ok(CornerCut {
        first,
        corner: Some(Curve::Arc(arc)),
        second,
    })
}

/// A piece left shorter than `SHORT_CURVE_TOL` by a fillet or chamfer
/// means the corner does not fit.
pub(crate) fn too_large(e: GeomError) -> GeomError {
    match e {
        GeomError::ShortCurve | GeomError::Degenerate => GeomError::FilletTooLarge,
        e => e,
    }
}

/// The joints of a chain where the direction turns: index of the curve
/// before the joint (the closing joint of a closed chain is the last).
pub(crate) fn sharp_joints(chain: &CurveChain) -> Vec<usize> {
    let cs = chain.curves();
    let n = cs.len();
    let joints = if chain.is_closed() { n } else { n - 1 };
    (0..joints)
        .filter(|i| {
            let (a, b) = (&cs[*i], &cs[(i + 1) % n]);
            match (a.tangent_at(1.0), b.tangent_at(0.0)) {
                (Some(x), Some(y)) => x.dot(y) < 1.0 - tol::ANGLE_TOL,
                _ => false,
            }
        })
        .collect()
}

/// Rebuilds a chain from per-curve kept ranges and the corner pieces after
/// each joint. A curve whose range has shrunk to nothing (within
/// `VERTEX_TOL`) is dropped; one shorter than `SHORT_CURVE_TOL` fails with
/// `FilletTooLarge`.
pub(crate) fn rebuild_chain(
    chain: &CurveChain,
    ranges: &[(f64, f64)],
    corners: &[Option<Curve>],
) -> Result<CurveChain, GeomError> {
    let mut out = Vec::new();
    for (i, c) in chain.curves().iter().enumerate() {
        let (lo, hi) = ranges[i];
        if hi < lo || c.length_between(lo, hi) <= tol::VERTEX_TOL {
            if c.length_between(lo.min(hi), lo.max(hi)) > tol::VERTEX_TOL {
                return Err(GeomError::FilletTooLarge);
            }
        } else if lo <= tol::PARAM_TOL && hi >= 1.0 - tol::PARAM_TOL {
            out.push(c.clone());
        } else {
            out.push(c.sub_curve(lo, hi).map_err(too_large)?);
        }
        if let Some(k) = &corners[i] {
            out.push(k.clone());
        }
    }
    CurveChain::from_curves(out)
}

/// Every sharp corner of the chain filleted with `radius` (Rhino
/// FilletCorners); tangent joints are left alone. `plane` as in
/// [`fillet_curves`] (`None`: the chain's plane).
///
/// Fails with `FilletTooLarge` when two fillets overlap on a curve or a
/// radius does not fit, `NotPlanar` for a non-planar chain, `InvalidRadius`
/// for a radius not positive.
pub fn fillet_chain_corners(
    chain: &CurveChain,
    radius: f64,
    plane: Option<&Plane>,
) -> Result<CurveChain, GeomError> {
    if !(radius.is_finite() && radius > 0.0) {
        return Err(GeomError::InvalidRadius);
    }
    let pl = match plane {
        Some(p) => *p,
        None => chain.plane()?,
    };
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
        if !curve_in_plane(&c.a, &pl) || !curve_in_plane(&c.b, &pl) {
            return Err(GeomError::NotPlanar);
        }
        let (s, t, arc) = fillet_corner(&c, radius, &pl)?;
        ranges[i].1 = s;
        ranges[j].0 = t;
        corners[i] = Some(Curve::Arc(arc));
    }
    rebuild_chain(chain, &ranges, &corners)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::interpolate::interpolate_points;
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

    fn assert_tangent(c: &Curve, t: f64, arc: &Curve, at: f64) {
        let (x, y) = (c.tangent_at(t).unwrap(), arc.tangent_at(at).unwrap());
        assert!(
            x.dot(y).abs() >= 1.0 - tol::ANGLE_TOL,
            "{}",
            1.0 - x.dot(y).abs()
        );
        assert!(c.point_at(t).is_almost_equal(arc.point_at(at)));
    }

    #[test]
    fn fillet_lines_arcs_and_nurbs_tangent_within_angle_tol() {
        for f in frames() {
            let p = |x: f64, y: f64| f.apply(Point3::new(x, y, 0.0));
            let h = Curve::Line(Line::from_points(p(-2000.0, 0.0), p(2000.0, 0.0)).unwrap());
            let v = Curve::Line(Line::from_points(p(0.0, -2000.0), p(0.0, 2000.0)).unwrap());
            let plane = Plane::XY.transformed(&f).unwrap();
            let arc = Curve::Arc(
                Arc::from_center(
                    Plane::from_frame(
                        p(3000.0, 0.0),
                        plane.x_axis().as_vec(),
                        plane.y_axis().as_vec(),
                    )
                    .unwrap(),
                    2000.0,
                    Angle::from_deg(100.0),
                    Angle::from_deg(160.0),
                )
                .unwrap(),
            );
            let spline = Curve::Nurbs(
                interpolate_points(
                    &[
                        p(-500.0, -1500.0),
                        p(300.0, -200.0),
                        p(-200.0, 900.0),
                        p(400.0, 2000.0),
                    ],
                    3,
                    None,
                )
                .unwrap(),
            );
            for (a, b, pa, pb) in [
                (&h, &v, p(1000.0, 0.0), p(0.0, 1000.0)),
                (&h, &arc, p(-1000.0, 0.0), p(1200.0, 1000.0)),
                (&spline, &h, p(-200.0, 900.0), p(1500.0, 0.0)),
            ] {
                let cut = fillet_curves(a, b, 300.0, pa, pb, None).unwrap();
                let k = cut.corner.clone().unwrap();
                assert_tangent(&cut.first, 1.0, &k, 0.0);
                assert_tangent(&cut.second, 0.0, &k, 1.0);
                let Curve::Arc(ka) = &k else { panic!() };
                assert!(tol::eq_len(ka.radius(), 300.0));
                cut.to_chain().unwrap();
            }
        }
    }

    #[test]
    fn lines_that_do_not_reach_are_extended_and_zero_radius_trims() {
        let a =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let b = Curve::Line(
            Line::from_points(
                Point3::new(2000.0, 500.0, 0.0),
                Point3::new(2000.0, 2000.0, 0.0),
            )
            .unwrap(),
        );
        let cut = fillet_curves(&a, &b, 200.0, a.start(), b.end(), None).unwrap();
        assert!(cut
            .first
            .end()
            .is_almost_equal(Point3::new(1800.0, 0.0, 0.0)));
        assert!(cut
            .second
            .start()
            .is_almost_equal(Point3::new(2000.0, 200.0, 0.0)));
        let sharp = fillet_curves(&a, &b, 0.0, a.start(), b.end(), None).unwrap();
        assert!(sharp.corner.is_none());
        assert!(sharp
            .first
            .end()
            .is_almost_equal(Point3::new(2000.0, 0.0, 0.0)));
        assert!(sharp.to_chain().is_ok());
    }

    #[test]
    fn too_large_parallel_and_skew_fail() {
        let a =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap());
        let b =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(0.0, 1000.0, 0.0)).unwrap());
        let pick = (Point3::new(500.0, 0.0, 0.0), Point3::new(0.0, 500.0, 0.0));
        assert_eq!(
            fillet_curves(&a, &b, 1500.0, pick.0, pick.1, None),
            Err(GeomError::FilletTooLarge)
        );
        assert!(fillet_curves(&a, &b, 999.0, pick.0, pick.1, None).is_ok());
        assert_eq!(
            fillet_curves(&a, &b, -1.0, pick.0, pick.1, None),
            Err(GeomError::InvalidRadius)
        );
        let par = Curve::Line(
            Line::from_points(
                Point3::new(0.0, 100.0, 0.0),
                Point3::new(1000.0, 100.0, 0.0),
            )
            .unwrap(),
        );
        assert_eq!(
            fillet_curves(&a, &par, 10.0, pick.0, par.start(), None),
            Err(GeomError::NoIntersection)
        );
        let skew = Curve::Line(
            Line::from_points(
                Point3::new(500.0, -500.0, 100.0),
                Point3::new(500.0, 500.0, 100.0),
            )
            .unwrap(),
        );
        assert_eq!(
            fillet_curves(&a, &skew, 10.0, pick.0, skew.start(), None),
            Err(GeomError::NoIntersection)
        );
    }

    #[test]
    fn chain_corners_are_all_filleted() {
        let square = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(2000.0, 0.0, 0.0),
            Point3::new(2000.0, 2000.0, 0.0),
            Point3::new(0.0, 2000.0, 0.0),
            Point3::ORIGIN,
        ])
        .unwrap();
        let r = fillet_chain_corners(&square, 250.0, None).unwrap();
        assert_eq!(r.curves().len(), 8);
        assert!(r.is_closed());
        let expected = 4.0 * (2000.0 - 500.0) + std::f64::consts::TAU * 250.0;
        assert!(tol::eq_len(r.length(), expected));
        let full = fillet_chain_corners(&square, 1000.0, None).unwrap();
        assert_eq!(full.curves().len(), 4);
        assert_eq!(
            fillet_chain_corners(&square, 1001.0, None),
            Err(GeomError::FilletTooLarge)
        );
        let open = CurveChain::from_polyline(&[
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
        ])
        .unwrap();
        assert_eq!(
            fillet_chain_corners(&open, 100.0, None)
                .unwrap()
                .curves()
                .len(),
            3
        );
    }
}

use super::tessellate::{arc_params, nurbs_params, tessellate_arc, tessellate_nurbs};
use super::{Arc, GeomError, Line, NurbsCurve, Plane, TessellationSpec};
use crate::math::{tol, BoundingBox3, Point3, Transform, UnitVec3, Vec3};
use serde::{Deserialize, Serialize};

/// Angular step used when curves are approximated by polylines (radians).
/// 7.5° keeps facets visually smooth for architectural radii.
pub const TESSELLATION_ANGLE: f64 = std::f64::consts::PI / 24.0;

/// Any bounded curve. Revit: `Curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Curve {
    Line(Line),
    Arc(Arc),
    Nurbs(NurbsCurve),
}

/// The D-09 curve interface (Foundation 02 §2.4), implemented by `Line`,
/// `Arc`, `NurbsCurve` and `Curve`. Parameters are normalised `t ∈ [0, 1]`,
/// lengths in mm.
pub trait CurveGeom {
    /// First point.
    fn start(&self) -> Point3;
    /// Last point.
    fn end(&self) -> Point3;
    /// Exact arc length (mm).
    fn length(&self) -> f64;
    /// `true` when the ends meet within `VERTEX_TOL` (a full circle).
    fn is_closed(&self) -> bool;
    /// Point at `t`.
    fn point_at(&self, t: f64) -> Point3;
    /// Derivatives of orders 1..=`order` at `t`, index 0 the first.
    fn derivatives_at(&self, t: f64, order: usize) -> Vec<Vec3>;
    /// Parameter of the nearest point.
    fn closest_param(&self, p: Point3) -> f64;
    /// Box that contains the curve (the control hull's for arcs and NURBS).
    fn bounding_box(&self) -> BoundingBox3;
    /// Exact NURBS form.
    fn to_nurbs(&self) -> NurbsCurve;
    /// Unit tangent at `t`; `None` where the derivative vanishes.
    fn tangent_at(&self, t: f64) -> Option<UnitVec3> {
        self.derivatives_at(t, 1)[0].normalize()
    }
    /// Curvature (1/mm) at `t`: `|C' × C''| / |C'|³`, 0 where `C'` vanishes.
    fn curvature_at(&self, t: f64) -> f64 {
        let d = self.derivatives_at(t, 2);
        let s = d[0].length();
        if s <= f64::MIN_POSITIVE {
            return 0.0;
        }
        d[0].cross(d[1]).length() / (s * s * s)
    }
}

impl Curve {
    pub fn start(&self) -> Point3 {
        match self {
            Curve::Line(l) => l.start(),
            Curve::Arc(a) => a.start(),
            Curve::Nurbs(n) => n.start(),
        }
    }
    pub fn end(&self) -> Point3 {
        match self {
            Curve::Line(l) => l.end(),
            Curve::Arc(a) => a.end(),
            Curve::Nurbs(n) => n.end(),
        }
    }
    pub fn length(&self) -> f64 {
        match self {
            Curve::Line(l) => l.length(),
            Curve::Arc(a) => a.length(),
            Curve::Nurbs(n) => n.length(),
        }
    }
    pub fn point_at(&self, t: f64) -> Point3 {
        match self {
            Curve::Line(l) => l.point_at(t),
            Curve::Arc(a) => a.point_at(t),
            Curve::Nurbs(n) => n.point_at(t),
        }
    }
    pub fn reversed(&self) -> Curve {
        match self {
            Curve::Line(l) => Curve::Line(l.reversed()),
            Curve::Arc(a) => Curve::Arc(a.reversed()),
            Curve::Nurbs(n) => Curve::Nurbs(n.reversed()),
        }
    }
    pub fn is_closed(&self) -> bool {
        match self {
            Curve::Line(_) => false,
            Curve::Arc(a) => a.is_closed(),
            Curve::Nurbs(n) => n.is_closed(),
        }
    }

    /// Arc length (mm) between parameters `t0` and `t1` (negative when
    /// `t1 < t0`).
    pub fn length_between(&self, t0: f64, t1: f64) -> f64 {
        match self {
            Curve::Line(l) => l.length() * (t1 - t0),
            Curve::Arc(a) => a.length() * (t1 - t0),
            Curve::Nurbs(n) => n.length_between(t0, t1),
        }
    }

    /// Derivatives of orders 1..=`order` at `t`, index 0 the first (mm per
    /// unit `t`).
    pub fn derivatives_at(&self, t: f64, order: usize) -> Vec<Vec3> {
        match self {
            Curve::Line(l) => (1..=order)
                .map(|k| if k == 1 { l.derivative() } else { Vec3::ZERO })
                .collect(),
            Curve::Arc(a) => {
                let (mut v, mut w) = a.derivatives_at(t);
                let s = a.sweep().rad();
                let mut out = Vec::with_capacity(order);
                for _ in 0..order {
                    out.push(v);
                    // On a circle d(k + 2) = -sweep² · d(k).
                    let next = w;
                    w = v * (-s * s);
                    v = next;
                }
                out
            }
            Curve::Nurbs(n) => n.derivatives_at(t, order),
        }
    }

    /// Unit tangent at `t`; `None` where the derivative vanishes.
    pub fn tangent_at(&self, t: f64) -> Option<UnitVec3> {
        CurveGeom::tangent_at(self, t)
    }

    /// Curvature (1/mm) at `t`.
    pub fn curvature_at(&self, t: f64) -> f64 {
        match self {
            Curve::Line(_) => 0.0,
            Curve::Arc(a) => 1.0 / a.radius(),
            Curve::Nurbs(_) => CurveGeom::curvature_at(self, t),
        }
    }

    /// Parameter of the nearest point.
    pub fn closest_param(&self, p: Point3) -> f64 {
        match self {
            Curve::Line(l) => l.closest_param(p),
            Curve::Arc(a) => a.closest_param(p),
            Curve::Nurbs(n) => n.closest_param(p),
        }
    }

    /// Nearest point on the curve.
    pub fn closest_point(&self, p: Point3) -> Point3 {
        self.point_at(self.closest_param(p))
    }

    /// Split at `t` into two curves of the same kind. Fails with
    /// `Degenerate` when `t` is not strictly inside (0, 1) and `ShortCurve`
    /// when a piece is shorter than `SHORT_CURVE_TOL`.
    pub fn split_at(&self, t: f64) -> Result<(Curve, Curve), GeomError> {
        if !(t > tol::PARAM_TOL && t < 1.0 - tol::PARAM_TOL) {
            return Err(GeomError::Degenerate);
        }
        if let Curve::Nurbs(n) = self {
            let (a, b) = n.split_at(t)?;
            return Ok((Curve::Nurbs(a), Curve::Nurbs(b)));
        }
        Ok((self.sub_curve(0.0, t)?, self.sub_curve(t, 1.0)?))
    }

    /// The part between parameters `t0 < t1`, of the same kind. Fails with
    /// `Degenerate` when `t0 ≥ t1` and `ShortCurve` below `SHORT_CURVE_TOL`.
    pub fn sub_curve(&self, t0: f64, t1: f64) -> Result<Curve, GeomError> {
        let (t0, t1) = (t0.clamp(0.0, 1.0), t1.clamp(0.0, 1.0));
        if t1 - t0 <= tol::PARAM_TOL {
            return Err(GeomError::Degenerate);
        }
        Ok(match self {
            Curve::Line(l) => Curve::Line(l.sub_line(t0, t1)?),
            Curve::Arc(a) => Curve::Arc(a.sub_arc(t0, t1)?),
            Curve::Nurbs(n) => Curve::Nurbs(n.sub_curve(t0, t1)?),
        })
    }

    /// Box that contains the curve (the control hull's for arcs and NURBS).
    pub fn bounding_box(&self) -> BoundingBox3 {
        match self {
            Curve::Line(l) => l.bounding_box(),
            Curve::Arc(a) => a.bounding_box(),
            Curve::Nurbs(n) => n.bounding_box(),
        }
    }

    /// Exact NURBS form: degree 1 for a line, rational quadratic (≤ 90° per
    /// span) for an arc.
    pub fn to_nurbs(&self) -> NurbsCurve {
        match self {
            Curve::Line(l) => NurbsCurve::from_line(l),
            Curve::Arc(a) => NurbsCurve::from_arc(a),
            Curve::Nurbs(n) => n.clone(),
        }
    }

    /// Polyline approximation including both ends at the facet preset:
    /// lines and arcs by [`TESSELLATION_ANGLE`] only (unchanged facets),
    /// NURBS by [`TessellationSpec::FACET`].
    pub fn tessellate(&self) -> Vec<Point3> {
        match self {
            Curve::Line(l) => vec![l.start(), l.end()],
            Curve::Arc(a) => a.tessellate(TESSELLATION_ANGLE),
            Curve::Nurbs(n) => tessellate_nurbs(n, &TessellationSpec::FACET),
        }
    }

    /// Polyline approximation including both ends under `spec` (chord and
    /// angle rule for arcs and NURBS).
    pub fn tessellate_with(&self, spec: &TessellationSpec) -> Vec<Point3> {
        match self {
            Curve::Line(l) => vec![l.start(), l.end()],
            Curve::Arc(a) => tessellate_arc(a, spec),
            Curve::Nurbs(n) => tessellate_nurbs(n, spec),
        }
    }

    /// Parameters of [`Curve::tessellate_with`]'s points, increasing from 0
    /// to 1 (the seeds of intersection and sampling searches).
    pub fn tessellate_params_with(&self, spec: &TessellationSpec) -> Vec<f64> {
        match self {
            Curve::Line(_) => vec![0.0, 1.0],
            Curve::Arc(a) => arc_params(a, spec),
            Curve::Nurbs(n) => nurbs_params(n, spec),
        }
    }

    /// The plane of a planar curve: an arc's own plane, a NURBS curve's
    /// plane through its control points. Fails with `Degenerate` for a line
    /// or a straight NURBS (no unique plane) and `NotPlanar` for a twisted
    /// NURBS.
    pub fn plane(&self) -> Result<Plane, GeomError> {
        match self {
            Curve::Line(_) => Err(GeomError::Degenerate),
            Curve::Arc(a) => Ok(*a.plane()),
            Curve::Nurbs(n) => plane_through_points(n.control_points()),
        }
    }

    /// Lines and NURBS transform exactly under any affine transform; arcs
    /// only under conformal ones (`Degenerate` otherwise).
    pub fn transformed(&self, t: &Transform) -> Result<Curve, GeomError> {
        match self {
            Curve::Line(l) => Ok(Curve::Line(l.transformed(t)?)),
            Curve::Nurbs(n) => Ok(Curve::Nurbs(n.transformed(t)?)),
            Curve::Arc(a) => {
                if !t.is_conformal() {
                    return Err(GeomError::Degenerate);
                }
                let scale = t.basis_x.length();
                let plane = a.plane().transformed(t)?;
                let mut arc = Arc::from_center(
                    plane,
                    a.radius() * scale,
                    crate::math::Angle::ZERO,
                    a.sweep(),
                )?;
                // Re-anchor the start angle from the transformed start point.
                let s = plane.to_local(t.apply(a.start()));
                arc = Arc::from_center(
                    plane,
                    arc.radius(),
                    crate::math::Angle::from_rad(s.y.atan2(s.x)),
                    a.sweep(),
                )?;
                Ok(Curve::Arc(arc))
            }
        }
    }
}

/// Plane through a point set: the first point, the farthest from it and the
/// one farthest from their line. Fails with `Degenerate` when the points
/// are collinear (within `VERTEX_TOL`) and `NotPlanar` when one is farther
/// than `VERTEX_TOL` from that plane.
pub fn plane_through_points(pts: &[Point3]) -> Result<Plane, GeomError> {
    let Some(&p0) = pts.first() else {
        return Err(GeomError::Degenerate);
    };
    let far = pts
        .iter()
        .copied()
        .max_by(|a, b| a.distance_to(p0).total_cmp(&b.distance_to(p0)))
        .unwrap_or(p0);
    let Some(u) = (far - p0).normalize() else {
        return Err(GeomError::Degenerate);
    };
    let off = |p: Point3| {
        let v = p - p0;
        v - u.as_vec() * v.dot(u.as_vec())
    };
    let third = pts
        .iter()
        .copied()
        .max_by(|a, b| off(*a).length().total_cmp(&off(*b).length()))
        .unwrap_or(p0);
    if off(third).length() <= tol::VERTEX_TOL {
        return Err(GeomError::Degenerate);
    }
    let pl = Plane::from_three_points(p0, far, third)?;
    if pts.iter().all(|p| pl.contains(*p)) {
        Ok(pl)
    } else {
        Err(GeomError::NotPlanar)
    }
}

macro_rules! curve_geom {
    ($t:ty, $nurbs:expr) => {
        impl CurveGeom for $t {
            fn start(&self) -> Point3 {
                <$t>::start(self)
            }
            fn end(&self) -> Point3 {
                <$t>::end(self)
            }
            fn length(&self) -> f64 {
                <$t>::length(self)
            }
            fn is_closed(&self) -> bool {
                Curve::from(self.clone()).is_closed()
            }
            fn point_at(&self, t: f64) -> Point3 {
                <$t>::point_at(self, t)
            }
            fn derivatives_at(&self, t: f64, order: usize) -> Vec<Vec3> {
                Curve::from(self.clone()).derivatives_at(t, order)
            }
            fn closest_param(&self, p: Point3) -> f64 {
                <$t>::closest_param(self, p)
            }
            fn bounding_box(&self) -> BoundingBox3 {
                <$t>::bounding_box(self)
            }
            fn to_nurbs(&self) -> NurbsCurve {
                $nurbs(self)
            }
        }
    };
}

curve_geom!(Line, NurbsCurve::from_line);
curve_geom!(Arc, NurbsCurve::from_arc);
curve_geom!(NurbsCurve, NurbsCurve::clone);

impl CurveGeom for Curve {
    fn start(&self) -> Point3 {
        Curve::start(self)
    }
    fn end(&self) -> Point3 {
        Curve::end(self)
    }
    fn length(&self) -> f64 {
        Curve::length(self)
    }
    fn is_closed(&self) -> bool {
        Curve::is_closed(self)
    }
    fn point_at(&self, t: f64) -> Point3 {
        Curve::point_at(self, t)
    }
    fn derivatives_at(&self, t: f64, order: usize) -> Vec<Vec3> {
        Curve::derivatives_at(self, t, order)
    }
    fn closest_param(&self, p: Point3) -> f64 {
        Curve::closest_param(self, p)
    }
    fn bounding_box(&self) -> BoundingBox3 {
        Curve::bounding_box(self)
    }
    fn to_nurbs(&self) -> NurbsCurve {
        Curve::to_nurbs(self)
    }
}

impl From<Line> for Curve {
    fn from(l: Line) -> Curve {
        Curve::Line(l)
    }
}
impl From<Arc> for Curve {
    fn from(a: Arc) -> Curve {
        Curve::Arc(a)
    }
}
impl From<NurbsCurve> for Curve {
    fn from(n: NurbsCurve) -> Curve {
        Curve::Nurbs(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Plane;
    use crate::math::{Angle, UnitVec3, Vec3};

    fn curves() -> Vec<Curve> {
        vec![
            Line::from_points(
                Point3::new(10.0, 20.0, 0.0),
                Point3::new(3000.0, 1000.0, 0.0),
            )
            .unwrap()
            .into(),
            Arc::from_center(
                Plane::XY,
                1200.0,
                Angle::from_deg(15.0),
                Angle::from_deg(200.0),
            )
            .unwrap()
            .into(),
            NurbsCurve::clamped_uniform(
                3,
                vec![
                    Point3::ORIGIN,
                    Point3::new(1000.0, 1500.0, 0.0),
                    Point3::new(2500.0, -500.0, 0.0),
                    Point3::new(4000.0, 800.0, 0.0),
                ],
            )
            .unwrap()
            .into(),
        ]
    }

    #[test]
    fn arc_survives_rotation() {
        let a = Arc::from_center(Plane::XY, 1000.0, Angle::ZERO, Angle::from_deg(90.0)).unwrap();
        let t = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(90.0))
            .then(&Transform::translation(Vec3::new(0.0, 0.0, 3000.0)));
        let c = Curve::Arc(a).transformed(&t).unwrap();
        assert!(c.start().is_almost_equal(t.apply(a.start())));
        assert!(c.end().is_almost_equal(t.apply(a.end())));
    }

    #[test]
    fn tessellated_arc_ends_match() {
        let a = Curve::Arc(Arc::circle(Plane::XY, 500.0).unwrap());
        let pts = a.tessellate();
        assert!(pts.len() > 8);
        assert!(pts[0].is_almost_equal(*pts.last().unwrap()));
    }

    #[test]
    fn derivatives_match_finite_differences() {
        for c in curves() {
            for t in [0.1, 0.5, 0.9] {
                let h = 1e-6;
                let d = c.derivatives_at(t, 2);
                let fd = (c.point_at(t + h) - c.point_at(t - h)) / (2.0 * h);
                assert!(
                    (d[0] - fd).length() <= 1e-3 * d[0].length().max(1.0),
                    "{c:?}"
                );
                let fd2 =
                    (c.derivatives_at(t + h, 1)[0] - c.derivatives_at(t - h, 1)[0]) / (2.0 * h);
                assert!((d[1] - fd2).length() <= 1e-3 * d[1].length().max(1.0));
            }
        }
    }

    #[test]
    fn curvature_of_an_arc_and_its_nurbs_agree() {
        let a = Curve::Arc(Arc::circle(Plane::XY, 800.0).unwrap());
        let n = Curve::Nurbs(a.to_nurbs());
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!((a.curvature_at(t) - 1.0 / 800.0).abs() < 1e-12);
            assert!((n.curvature_at(t) - 1.0 / 800.0).abs() < 1e-9);
            let ta = a.tangent_at(a.closest_param(n.point_at(t))).unwrap();
            let tn = n.tangent_at(t).unwrap();
            assert!(ta.dot(tn) > 1.0 - 1e-9);
        }
    }

    #[test]
    fn split_and_sub_curve_keep_the_kind_and_ends() {
        for c in curves() {
            let (a, b) = c.split_at(0.4).unwrap();
            assert_eq!(std::mem::discriminant(&a), std::mem::discriminant(&c));
            assert!(a.start().is_almost_equal(c.start()));
            assert!(a.end().is_almost_equal(c.point_at(0.4)));
            assert!(b.end().is_almost_equal(c.end()));
            assert!(tol::eq_len(a.length() + b.length(), c.length()));
            assert_eq!(c.split_at(0.0), Err(GeomError::Degenerate));
            let s = c.sub_curve(0.2, 0.7).unwrap();
            assert!(s.start().is_almost_equal(c.point_at(0.2)));
            assert!(s.end().is_almost_equal(c.point_at(0.7)));
            assert!(tol::eq_len(s.length(), c.length_between(0.2, 0.7)));
        }
    }

    #[test]
    fn closest_param_round_trips_and_clamps() {
        for c in curves() {
            for i in 0..=8 {
                let t = i as f64 / 8.0;
                assert!(c
                    .closest_point(c.point_at(t))
                    .is_almost_equal(c.point_at(t)));
            }
            let beyond = c.end() + c.tangent_at(1.0).unwrap().as_vec() * 500.0;
            assert!(c.closest_point(beyond).is_almost_equal(c.end()));
        }
    }

    #[test]
    fn to_nurbs_is_exact_for_every_kind() {
        for c in curves() {
            let n = Curve::Nurbs(c.to_nurbs());
            assert!(tol::eq_len(n.length(), c.length()));
            for i in 0..=16 {
                let p = n.point_at(i as f64 / 16.0);
                assert!(c.closest_point(p).distance_to(p) <= 1e-6);
            }
            let b = c.bounding_box();
            for i in 0..=32 {
                let p = c.point_at(i as f64 / 32.0);
                assert!(p.x >= b.min.x - 1e-9 && p.y >= b.min.y - 1e-9 && p.z >= b.min.z - 1e-9);
                assert!(p.x <= b.max.x + 1e-9 && p.y <= b.max.y + 1e-9 && p.z <= b.max.z + 1e-9);
            }
        }
    }

    #[test]
    fn nurbs_serde_tag_is_nurbs() {
        let c = curves().pop().unwrap();
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["type"], "nurbs");
        let back: Curve = serde_json::from_value(v).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn display_and_facet_chords_bound_the_nurbs() {
        let c = curves().pop().unwrap();
        for (spec, chord) in [
            (TessellationSpec::FACET, 0.1),
            (TessellationSpec::DISPLAY, 0.5),
        ] {
            let pts = c.tessellate_with(&spec);
            assert!(pts[0].is_almost_equal(c.start()));
            assert!(pts[pts.len() - 1].is_almost_equal(c.end()));
            let ts: Vec<f64> = pts.iter().map(|p| c.closest_param(*p)).collect();
            for (w, tw) in pts.windows(2).zip(ts.windows(2)) {
                let mid = c.point_at(0.5 * (tw[0] + tw[1]));
                let d = w[1] - w[0];
                let s = ((mid - w[0]).dot(d) / d.length_squared()).clamp(0.0, 1.0);
                assert!(mid.distance_to(w[0] + d * s) <= chord + 1e-9);
            }
        }
        assert!(c.tessellate().len() == c.tessellate_with(&TessellationSpec::FACET).len());
    }

    #[test]
    fn line_and_arc_facets_are_unchanged() {
        let arc = Arc::from_center(Plane::XY, 5000.0, Angle::ZERO, Angle::from_deg(90.0)).unwrap();
        assert_eq!(
            Curve::Arc(arc).tessellate(),
            arc.tessellate(TESSELLATION_ANGLE)
        );
        assert_eq!(Curve::Arc(arc).tessellate().len(), 13);
    }

    #[test]
    fn plane_through_points_detects_collinear_and_twisted() {
        let line = [
            Point3::ORIGIN,
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
        ];
        assert_eq!(plane_through_points(&line), Err(GeomError::Degenerate));
        let twisted = [
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 1000.0, 50.0),
        ];
        assert_eq!(plane_through_points(&twisted), Err(GeomError::NotPlanar));
    }
}

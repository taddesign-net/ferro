use super::curve::plane_through_points;
use super::{Curve, CurveLoop, GeomError, Line, Plane, TessellationSpec};
use crate::math::{BoundingBox3, Point3, Transform};
use serde::{Deserialize, Serialize};

/// Connected curves, open or closed, planar or not (Rhino polycurve,
/// ADR 0014 §1.7): each curve's end meets the next start within
/// `VERTEX_TOL`. A polyline is a chain of `Line`s; a single curve is a
/// chain of one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ChainRecord", into = "ChainRecord")]
pub struct CurveChain {
    curves: Vec<Curve>,
}

#[derive(Serialize, Deserialize)]
struct ChainRecord {
    curves: Vec<Curve>,
}

impl TryFrom<ChainRecord> for CurveChain {
    type Error = GeomError;
    fn try_from(r: ChainRecord) -> Result<CurveChain, GeomError> {
        CurveChain::from_curves(r.curves)
    }
}

impl From<CurveChain> for ChainRecord {
    fn from(c: CurveChain) -> ChainRecord {
        ChainRecord { curves: c.curves }
    }
}

impl CurveChain {
    /// Validates that there is at least one curve (`Degenerate`) and that
    /// each end meets the next start within `VERTEX_TOL`
    /// (`LoopNotConnected`).
    pub fn from_curves(curves: Vec<Curve>) -> Result<CurveChain, GeomError> {
        if curves.is_empty() {
            return Err(GeomError::Degenerate);
        }
        if curves
            .windows(2)
            .any(|w| !w[0].end().is_almost_equal(w[1].start()))
        {
            return Err(GeomError::LoopNotConnected);
        }
        Ok(CurveChain { curves })
    }

    /// Polyline through `points` (open; repeat the first point to close
    /// it). Fails with `Degenerate` below two points and `ShortCurve` for a
    /// segment shorter than `SHORT_CURVE_TOL`.
    pub fn from_polyline(points: &[Point3]) -> Result<CurveChain, GeomError> {
        if points.len() < 2 {
            return Err(GeomError::Degenerate);
        }
        let curves = points
            .windows(2)
            .map(|w| Line::from_points(w[0], w[1]).map(Curve::Line))
            .collect::<Result<Vec<_>, _>>()?;
        Self::from_curves(curves)
    }

    /// The curves in order.
    pub fn curves(&self) -> &[Curve] {
        &self.curves
    }
    /// The curves, consuming the chain.
    pub fn into_curves(self) -> Vec<Curve> {
        self.curves
    }
    /// First point.
    pub fn start(&self) -> Point3 {
        self.curves[0].start()
    }
    /// Last point.
    pub fn end(&self) -> Point3 {
        self.curves[self.curves.len() - 1].end()
    }
    /// `true` when the last end meets the first start within `VERTEX_TOL`.
    pub fn is_closed(&self) -> bool {
        self.start().is_almost_equal(self.end())
    }
    /// Total exact length (mm).
    pub fn length(&self) -> f64 {
        self.curves.iter().map(Curve::length).sum()
    }

    /// The curve index and its own parameter at the fraction `s ∈ [0, 1]`
    /// of the chain's length.
    pub fn locate(&self, s: f64) -> (usize, f64) {
        let total = self.length();
        let mut left = s.clamp(0.0, 1.0) * total;
        for (i, c) in self.curves.iter().enumerate() {
            let l = c.length();
            if left <= l || i + 1 == self.curves.len() {
                return (i, param_at_length(c, left.clamp(0.0, l), l));
            }
            left -= l;
        }
        (self.curves.len() - 1, 1.0)
    }

    /// Point at the fraction `s ∈ [0, 1]` of the chain's length.
    pub fn point_at(&self, s: f64) -> Point3 {
        let (i, t) = self.locate(s);
        self.curves[i].point_at(t)
    }

    /// Same chain traversed the other way.
    pub fn reversed(&self) -> CurveChain {
        CurveChain {
            curves: self.curves.iter().rev().map(Curve::reversed).collect(),
        }
    }

    /// Every curve transformed (see `Curve::transformed`).
    pub fn transformed(&self, t: &Transform) -> Result<CurveChain, GeomError> {
        let curves = self
            .curves
            .iter()
            .map(|c| c.transformed(t))
            .collect::<Result<Vec<_>, _>>()?;
        Self::from_curves(curves)
    }

    /// Box containing every curve.
    pub fn bounding_box(&self) -> BoundingBox3 {
        let first = self.curves[0].bounding_box();
        self.curves[1..]
            .iter()
            .fold(first, |b, c| b.union(c.bounding_box()))
    }

    /// Polyline at the facet preset (see `Curve::tessellate`), shared
    /// joints listed once, both ends included.
    pub fn tessellate(&self) -> Vec<Point3> {
        self.join_points(|c| c.tessellate())
    }

    /// Polyline under `spec`, shared joints listed once, both ends included.
    pub fn tessellate_with(&self, spec: &TessellationSpec) -> Vec<Point3> {
        self.join_points(|c| c.tessellate_with(spec))
    }

    fn join_points(&self, f: impl Fn(&Curve) -> Vec<Point3>) -> Vec<Point3> {
        let mut out = Vec::new();
        for (i, c) in self.curves.iter().enumerate() {
            let pts = f(c);
            out.extend_from_slice(if i == 0 { &pts[..] } else { &pts[1..] });
        }
        out
    }

    /// The plane of a planar chain. Fails with `Degenerate` when all curves
    /// are collinear and `NotPlanar` when they are not coplanar.
    pub fn plane(&self) -> Result<Plane, GeomError> {
        let mut pts = self.tessellate();
        for c in &self.curves {
            if let Curve::Nurbs(n) = c {
                pts.extend_from_slice(n.control_points());
            }
        }
        plane_through_points(&pts)
    }

    /// The closed chain as a loop. Fails with `LoopNotClosed` when open.
    pub fn to_loop(&self) -> Result<CurveLoop, GeomError> {
        CurveLoop::from_curves(self.curves.clone())
    }
}

impl From<Curve> for CurveChain {
    fn from(c: Curve) -> CurveChain {
        CurveChain { curves: vec![c] }
    }
}

impl From<CurveLoop> for CurveChain {
    fn from(l: CurveLoop) -> CurveChain {
        CurveChain {
            curves: l.curves().to_vec(),
        }
    }
}

/// Parameter of `c` at arc length `s` from its start (`l` its length):
/// exact for lines and arcs, bisection on the exact length for NURBS.
fn param_at_length(c: &Curve, s: f64, l: f64) -> f64 {
    if l <= 0.0 {
        return 0.0;
    }
    let Curve::Nurbs(_) = c else {
        return (s / l).clamp(0.0, 1.0);
    };
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let mid = 0.5 * (lo + hi);
        if c.length_between(0.0, mid) < s {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, NurbsCurve};
    use crate::math::{tol, Angle, UnitVec3, Vec3};

    fn chain() -> CurveChain {
        let a = Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap();
        let arc = Arc::from_three_points(
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1500.0, 500.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
        )
        .unwrap();
        let n = NurbsCurve::clamped_uniform(
            3,
            vec![
                Point3::new(1000.0, 1000.0, 0.0),
                Point3::new(500.0, 1500.0, 300.0),
                Point3::new(0.0, 800.0, 600.0),
                Point3::new(-200.0, 400.0, 900.0),
            ],
        )
        .unwrap();
        CurveChain::from_curves(vec![a.into(), arc.into(), n.into()]).unwrap()
    }

    #[test]
    fn chain_validates_and_measures() {
        let c = chain();
        assert!(!c.is_closed());
        let sum: f64 = c.curves().iter().map(Curve::length).sum();
        assert!(tol::eq_len(c.length(), sum));
        assert!(c.point_at(0.0).is_almost_equal(c.start()));
        assert!(c.point_at(1.0).is_almost_equal(c.end()));
        assert_eq!(c.plane(), Err(GeomError::NotPlanar));
        let r = c.reversed();
        assert!(r.start().is_almost_equal(c.end()));
        let pts = c.tessellate_with(&TessellationSpec::DISPLAY);
        assert!(pts[0].is_almost_equal(c.start()));
        assert!(pts[pts.len() - 1].is_almost_equal(c.end()));
        assert_eq!(CurveChain::from_curves(vec![]), Err(GeomError::Degenerate));
    }

    #[test]
    fn connection_tolerance_edges() {
        for (gap, ok) in [(0.005, true), (0.01, true), (0.02, false)] {
            let a = Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap();
            let b = Line::from_points(
                Point3::new(1000.0 + gap, 0.0, 0.0),
                Point3::new(1000.0, 1000.0, 0.0),
            )
            .unwrap();
            assert_eq!(
                CurveChain::from_curves(vec![a.into(), b.into()]).is_ok(),
                ok,
                "gap {gap}"
            );
        }
    }

    #[test]
    fn non_planar_closed_chain_is_a_loop() {
        let pts = [
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 300.0),
            Point3::new(0.0, 1000.0, 0.0),
            Point3::ORIGIN,
        ];
        let c = CurveChain::from_polyline(&pts).unwrap();
        assert!(c.is_closed());
        let l = c.to_loop().unwrap();
        assert_eq!(l.plane(), Err(GeomError::NotPlanar));
        assert!(CurveChain::from_polyline(&pts[..3])
            .unwrap()
            .to_loop()
            .is_err());
    }

    #[test]
    fn transformed_far_and_rotated_keeps_length() {
        let c = chain();
        for deg in [0.0, 30.0, 45.0] {
            let t = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                .then(&Transform::translation(Vec3::new(5.0e6, 0.0, 0.0)));
            let m = c.transformed(&t).unwrap();
            assert!(tol::eq_len(m.length(), c.length()));
            assert!(m.end().is_almost_equal(t.apply(c.end())));
        }
    }

    #[test]
    fn serde_round_trip_validates() {
        let c = chain();
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(serde_json::from_value::<CurveChain>(v).unwrap(), c);
        let bad = serde_json::json!({"curves": []});
        assert!(serde_json::from_value::<CurveChain>(bad).is_err());
    }
}

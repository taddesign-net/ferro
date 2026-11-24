//! Model curves (ADR 0014 §4.1) and the `drive` relationship (§6.3).
//!
//! A [`ModelCurve`] is visible 3D model geometry (Revit `ModelCurve`, a
//! model line; category `ModelLines`): a chain of curves end to end, open
//! or closed, planar or not. It has no solid; its length is exact. While a
//! Form is edited, a curve drawn in it is hosted by that Form
//! (`Element::host_id`) and goes with it.
//!
//! A `drive` row `[model curve, element]` makes the element's location
//! curve follow the model curve at every transaction ([`drive_updates`]).
//! Editing the driven element's curve directly removes the row with the
//! warning `ferro.model.drive_removed`; deleting the model curve deletes the
//! row and the element keeps its last curve.
//!
//! The chain holds lines, arcs and NURBS curves, stored as `curves` (the
//! saved form of a `CurveChain`).

use super::{Document, ElementBody, ElementId, RelationshipKind, Uid, EXTENT_LIMIT_MM};
use crate::geom::{Curve, GeomError};
use crate::math::{tol, Point3, Transform, Vec3};
use serde::{Deserialize, Serialize};

/// Most curves in one model curve's chain.
pub const MAX_CHAIN_CURVES: usize = 10_000;

/// A model line: a chain of curves, each `end()` within `VERTEX_TOL` of the
/// next `start()` (mm, model coordinates). Built with
/// [`ModelCurve::from_curves`]; a loaded one is checked by
/// [`ModelCurve::validate`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelCurve {
    curves: Vec<Curve>,
}

impl ModelCurve {
    /// A model curve along `curves`, in order.
    ///
    /// # Errors
    /// See [`ModelCurve::validate`].
    pub fn from_curves(curves: Vec<Curve>) -> Result<ModelCurve, GeomError> {
        let m = ModelCurve { curves };
        m.validate()?;
        Ok(m)
    }

    /// Check the chain: one to [`MAX_CHAIN_CURVES`] curves
    /// (`ferro.geom.degenerate`), each at least `SHORT_CURVE_TOL` long with
    /// finite points (`ferro.geom.short_curve`), within 10 km of the
    /// Internal Origin (`ferro.geom.degenerate`), and connected end to start
    /// within `VERTEX_TOL` (`ferro.geom.loop_not_connected`).
    pub fn validate(&self) -> Result<(), GeomError> {
        if self.curves.is_empty() || self.curves.len() > MAX_CHAIN_CURVES {
            return Err(GeomError::Degenerate);
        }
        for c in &self.curves {
            let l = c.length();
            if !l.is_finite() || l < tol::SHORT_CURVE_TOL {
                return Err(GeomError::ShortCurve);
            }
            let far = |p: Point3| {
                !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite())
                    || p.x.abs() > EXTENT_LIMIT_MM
                    || p.y.abs() > EXTENT_LIMIT_MM
                    || p.z.abs() > EXTENT_LIMIT_MM
            };
            if far(c.start()) || far(c.end()) || far(c.point_at(0.5)) {
                return Err(GeomError::Degenerate);
            }
        }
        if self
            .curves
            .windows(2)
            .any(|w| !w[0].end().is_almost_equal(w[1].start()))
        {
            return Err(GeomError::LoopNotConnected);
        }
        Ok(())
    }

    /// The curves of the chain, in order.
    pub fn curves(&self) -> &[Curve] {
        &self.curves
    }

    /// Start of the first curve (mm).
    pub fn start(&self) -> Point3 {
        self.curves.first().map_or(Point3::ORIGIN, Curve::start)
    }

    /// End of the last curve (mm).
    pub fn end(&self) -> Point3 {
        self.curves.last().map_or(Point3::ORIGIN, Curve::end)
    }

    /// Exact length (mm): the sum of the curves' lengths.
    pub fn length(&self) -> f64 {
        self.curves.iter().map(Curve::length).sum()
    }

    /// `true` when the chain ends where it starts (within `VERTEX_TOL`).
    pub fn is_closed(&self) -> bool {
        self.start().is_almost_equal(self.end())
    }

    /// The same chain run the other way.
    pub fn reversed(&self) -> ModelCurve {
        ModelCurve {
            curves: self.curves.iter().rev().map(Curve::reversed).collect(),
        }
    }

    /// The chain under `t`.
    ///
    /// # Errors
    /// `ferro.geom.degenerate` for an arc under a transform that is not
    /// conformal (arcs stay arcs only under rigid motions and uniform
    /// scaling), or what [`ModelCurve::validate`] refuses afterwards.
    pub fn transformed(&self, t: &Transform) -> Result<ModelCurve, GeomError> {
        let curves = self
            .curves
            .iter()
            .map(|c| c.transformed(t))
            .collect::<Result<Vec<_>, _>>()?;
        ModelCurve::from_curves(curves)
    }

    /// Points along the chain at the facet preset (each curve's
    /// tessellation, joints once), for drawing and picking (mm).
    pub fn polyline(&self) -> Vec<Point3> {
        let mut out: Vec<Point3> = Vec::new();
        for c in &self.curves {
            let pts = c.tessellate();
            let skip = usize::from(!out.is_empty());
            out.extend(pts.into_iter().skip(skip));
        }
        out
    }

    /// The location curve this chain gives a wall it drives (ADR 0014
    /// §6.3; walls ignore z, ADR 0001): its single curve on the plan
    /// (z = 0).
    ///
    /// # Errors
    /// A message when the chain has more than one curve, or holds an arc or
    /// NURBS curve that is not horizontal (a wall has one location curve
    /// and no sloped base yet).
    pub fn wall_curve(&self) -> Result<Curve, String> {
        let [c] = self.curves.as_slice() else {
            return Err(format!(
                "a wall follows one curve; this model curve has {}",
                self.curves.len()
            ));
        };
        match c {
            Curve::Line(l) => {
                let f = |p: Point3| Point3::new(p.x, p.y, 0.0);
                crate::geom::Line::from_points(f(l.start()), f(l.end()))
                    .map(Curve::Line)
                    .map_err(|e| format!("its plan is too short: {e}"))
            }
            Curve::Arc(a) => {
                if !a.normal().as_vec().is_parallel(Vec3::Z) {
                    return Err("a wall cannot follow an arc that is not horizontal".into());
                }
                let down = Transform::translation(Vec3::new(0.0, 0.0, -a.center().z));
                c.transformed(&down).map_err(|e| e.to_string())
            }
            Curve::Nurbs(n) => {
                let z = n.control_points().first().map_or(0.0, |p| p.z);
                if n.control_points()
                    .iter()
                    .any(|p| (p.z - z).abs() > tol::VERTEX_TOL)
                {
                    return Err("a wall cannot follow a curve that is not horizontal".into());
                }
                let down = Transform::translation(Vec3::new(0.0, 0.0, -z));
                c.transformed(&down).map_err(|e| e.to_string())
            }
        }
    }
}

/// Check a `drive` row against `doc` (called by `Relationship::validate`,
/// which has checked the count and that both elements exist): the first is
/// a model curve, the second a wall (the element with a location curve)
/// that no other `drive` row drives. `Err` is the message of
/// `ferro.model.invalid_relationship`.
pub(crate) fn validate_drive(r: &super::Relationship, doc: &Document) -> Result<(), String> {
    let [driver, driven] = r.elements[..] else {
        return Err("a drive relationship links 2 elements".into());
    };
    let (Some(d), Some(w)) = (doc.get(driver), doc.get(driven)) else {
        return Err("a drive relationship links existing elements".into());
    };
    if !matches!(d.body, ElementBody::ModelCurve(_)) {
        return Err(format!(
            "{} cannot drive: the first element of a drive row is a model curve",
            d.label()
        ));
    }
    if !matches!(w.body, ElementBody::Wall(_)) {
        return Err(format!(
            "{} has no location curve to drive (walls have one)",
            w.label()
        ));
    }
    if let Some(o) = doc.relationships().find(|o| {
        o.uid != r.uid && o.kind == RelationshipKind::Drive && o.elements.get(1) == Some(&driven)
    }) {
        return Err(format!(
            "{} is already driven by the drive relationship {}",
            w.label(),
            o.uid
        ));
    }
    Ok(())
}

/// What the `drive` rows (ADR 0014 §6.3) do in one transaction, from the
/// document before it (`base`) and the working copy (`work`): computed by
/// [`drive_updates`], applied by the transaction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DriveUpdates {
    /// Walls whose location curve becomes the driving curve's.
    pub walls: Vec<(ElementId, Curve)>,
    /// Rows to remove, with the driven element: its curve was edited
    /// directly (`ferro.model.drive_removed`).
    pub removed: Vec<(Uid, ElementId)>,
    /// Driven elements that keep their last curve because the driving
    /// chain cannot be followed (`ferro.model.drive_unsupported`), with why.
    pub unsupported: Vec<(ElementId, String)>,
}

/// The `drive` rows' effect: for each row `[model curve, wall]` in `work`,
/// the wall takes the model curve's [`ModelCurve::wall_curve`]; but when the
/// row was already in `base`, the model curve is unchanged and the wall's
/// curve changed, the wall was edited directly and the row goes instead.
/// Rows whose elements are missing or of the wrong kind are skipped (row
/// validation refuses them; a delete removes them).
pub fn drive_updates(base: &Document, work: &Document) -> DriveUpdates {
    let mut out = DriveUpdates::default();
    for r in work
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Drive)
    {
        let [driver, driven] = r.elements[..] else {
            continue;
        };
        let (Some(d), Some(w)) = (work.get(driver), work.get(driven)) else {
            continue;
        };
        let (ElementBody::ModelCurve(m), ElementBody::Wall(wall)) = (&d.body, &w.body) else {
            continue;
        };
        if base.relationship(r.uid).is_some() {
            let driver_same = base.get(driver).is_some_and(|b| b.body == d.body);
            let wall_moved = base
                .get(driven)
                .and_then(|b| b.as_wall())
                .is_some_and(|b| b.curve != wall.curve);
            if driver_same && wall_moved {
                out.removed.push((r.uid, driven));
                continue;
            }
        }
        match m.wall_curve() {
            Ok(c) if c != wall.curve => out.walls.push((driven, c)),
            Ok(_) => {}
            Err(why) => out.unsupported.push((driven, why)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line, Plane};
    use crate::math::{Angle, UnitVec3};

    fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
        Curve::Line(
            Line::from_points(Point3::new(a[0], a[1], a[2]), Point3::new(b[0], b[1], b[2]))
                .unwrap(),
        )
    }

    #[test]
    fn a_chain_of_lines_and_an_arc_is_valid_with_its_exact_length() {
        let arc = Arc::from_center(
            Plane::from_origin_normal(Point3::new(1000.0, 1000.0, 0.0), UnitVec3::Z),
            1000.0,
            Angle::from_deg(-90.0),
            Angle::from_deg(90.0),
        )
        .unwrap();
        let m = ModelCurve::from_curves(vec![
            line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]),
            Curve::Arc(arc),
        ])
        .unwrap();
        let expected = 1000.0 + std::f64::consts::FRAC_PI_2 * 1000.0;
        assert!((m.length() - expected).abs() < 1e-9);
        assert!(!m.is_closed());
        let r = m.reversed();
        assert!(r.start().is_almost_equal(m.end()));
        assert!((r.length() - m.length()).abs() < 1e-9);
        assert!(m.polyline().len() > 3);
    }

    #[test]
    fn degenerate_chains_are_refused() {
        assert_eq!(
            ModelCurve::from_curves(vec![]).unwrap_err(),
            GeomError::Degenerate
        );
        // A 1 mm gap.
        let gap = ModelCurve::from_curves(vec![
            line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]),
            line([1001.0, 0.0, 0.0], [2000.0, 0.0, 0.0]),
        ]);
        assert_eq!(gap.unwrap_err(), GeomError::LoopNotConnected);
        // Beyond 10 km.
        let far = ModelCurve::from_curves(vec![line([0.0, 0.0, 0.0], [2.0e7, 0.0, 0.0])]);
        assert_eq!(far.unwrap_err(), GeomError::Degenerate);
    }

    #[test]
    fn joints_within_vertex_tol_connect() {
        let ok = ModelCurve::from_curves(vec![
            line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]),
            line([1000.005, 0.0, 0.0], [2000.0, 0.0, 0.0]),
        ]);
        assert!(ok.is_ok());
        let gap = ModelCurve::from_curves(vec![
            line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]),
            line([1000.02, 0.0, 0.0], [2000.0, 0.0, 0.0]),
        ]);
        assert_eq!(gap.unwrap_err(), GeomError::LoopNotConnected);
    }

    #[test]
    fn a_wall_follows_one_horizontal_curve_on_the_plan() {
        let m =
            ModelCurve::from_curves(vec![line([0.0, 0.0, 500.0], [3000.0, 0.0, 800.0])]).unwrap();
        let c = m.wall_curve().unwrap();
        assert!(c.start().is_almost_equal(Point3::new(0.0, 0.0, 0.0)));
        assert!(c.end().is_almost_equal(Point3::new(3000.0, 0.0, 0.0)));
        let raised = Arc::from_center(
            Plane::from_origin_normal(Point3::new(0.0, 0.0, 700.0), UnitVec3::Z),
            2000.0,
            Angle::ZERO,
            Angle::from_deg(90.0),
        )
        .unwrap();
        let m = ModelCurve::from_curves(vec![Curve::Arc(raised)]).unwrap();
        assert!(m.wall_curve().unwrap().start().z.abs() < tol::VERTEX_TOL);
        let upright = Arc::from_center(
            Plane::from_origin_normal(Point3::ORIGIN, UnitVec3::X),
            2000.0,
            Angle::ZERO,
            Angle::from_deg(90.0),
        )
        .unwrap();
        let m = ModelCurve::from_curves(vec![Curve::Arc(upright)]).unwrap();
        assert!(m.wall_curve().is_err());
        let two = ModelCurve::from_curves(vec![
            line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0]),
            line([1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0]),
        ])
        .unwrap();
        assert!(two.wall_curve().is_err());
    }

    #[test]
    fn a_vertical_line_has_no_plan() {
        let m = ModelCurve::from_curves(vec![line([0.0, 0.0, 0.0], [0.0, 0.0, 3000.0])]).unwrap();
        assert!(m.wall_curve().is_err());
    }

    #[test]
    fn transformed_moves_the_chain_far_and_rotated() {
        let m = ModelCurve::from_curves(vec![line([0.0, 0.0, 0.0], [1000.0, 0.0, 0.0])]).unwrap();
        let t = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(30.0))
            .then(&Transform::translation(Vec3::new(5.0e6, 5.0e6, 0.0)));
        let moved = m.transformed(&t).unwrap();
        assert!((moved.length() - 1000.0).abs() < 1e-6);
        assert!(moved
            .start()
            .is_almost_equal(Point3::new(5.0e6, 5.0e6, 0.0)));
    }
}

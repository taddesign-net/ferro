//! Reference planes (ADR 0015 §5, D-16): named planes in 3D for alignment
//! and as work planes. A datum: no body geometry, not exported to IFC.

use super::generate::GenIssue;
use super::{Element, EXTENT_LIMIT_MM};
use crate::geom::Plane;
use crate::math::{tol, Length, Point3, Vec3};
use serde::{Deserialize, Serialize};

/// Half sizes of the drawn rectangle along the plane's x and y axes (mm).
/// The plane itself is infinite.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HalfSize {
    pub u: Length,
    pub v: Length,
}

/// A reference plane: `origin` on it, unit `normal`, and the unit in-plane
/// `x_dir` (perpendicular to the normal). Commands store both normalised.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferencePlane {
    pub origin: Point3,
    pub normal: Vec3,
    pub x_dir: Vec3,
    pub half_size: HalfSize,
}

/// Unit normal and unit in-plane x direction from a normal and an x hint
/// (projected onto the plane). `None` when the normal is zero or the hint
/// lies along it.
pub fn plane_frame(normal: Vec3, x_hint: Vec3) -> Option<(Vec3, Vec3)> {
    let n = normal.normalize()?.as_vec();
    let x = x_hint - n * x_hint.dot(n);
    if x.length() <= tol::ANGLE_TOL * x_hint.length().max(1.0) {
        return None;
    }
    Some((n, x.normalize()?.as_vec()))
}

impl ReferencePlane {
    /// The plane as a frame: x along `x_dir`, y = normal × x. Fails with
    /// `ferro.geom.degenerate` when the stored directions are unusable.
    pub fn plane(&self) -> Result<Plane, crate::geom::GeomError> {
        let (n, x) =
            plane_frame(self.normal, self.x_dir).ok_or(crate::geom::GeomError::Degenerate)?;
        Plane::from_frame(self.origin, x, n.cross(x))
    }

    /// Corners of the drawn rectangle, counter-clockwise about the normal.
    pub fn corners(&self) -> Option<[Point3; 4]> {
        let p = self.plane().ok()?;
        let (u, v) = (self.half_size.u.mm(), self.half_size.v.mm());
        let at = |a: f64, b: f64| p.to_world(crate::math::Point2::new(a, b));
        Some([at(-u, -v), at(u, -v), at(u, v), at(-u, v)])
    }
}

/// Problems of a reference plane: `ferro.reference_plane.degenerate` (zero
/// or parallel directions, a drawn size under 0.5 mm) and
/// `ferro.model.out_of_extent` (beyond 10 km). Both are errors.
pub fn reference_plane_issues(e: &Element, r: &ReferencePlane) -> Vec<GenIssue> {
    let mut out = Vec::new();
    let small =
        |x: Length| !x.mm().is_finite() || 2.0 * x.mm() + tol::PARAM_TOL < tol::SHORT_CURVE_TOL;
    if r.plane().is_err() || small(r.half_size.u) || small(r.half_size.v) {
        out.push(GenIssue::error(
            "ferro.reference_plane.degenerate",
            format!(
                "{}: a reference plane needs a normal, an x direction across it and a size of at least 0.5 mm",
                e.label()
            ),
            e.id,
        ));
        return out;
    }
    let far = r.corners().is_none_or(|cs| {
        cs.iter().any(|p| {
            [p.x, p.y, p.z]
                .iter()
                .any(|c| !c.is_finite() || c.abs() > EXTENT_LIMIT_MM)
        })
    });
    if far {
        out.push(GenIssue::error(
            "ferro.model.out_of_extent",
            "geometry must stay within 10 km of the Internal Origin (D-05)",
            e.id,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, ElementBody, ElementId, Uid};

    fn rp(origin: Point3, normal: Vec3, x: Vec3, half: f64) -> ReferencePlane {
        ReferencePlane {
            origin,
            normal,
            x_dir: x,
            half_size: HalfSize {
                u: Length::from_mm(half),
                v: Length::from_mm(half),
            },
        }
    }

    fn codes(r: ReferencePlane) -> Vec<&'static str> {
        let e = Element {
            id: ElementId(1),
            uid: Uid(1),
            category: Category::ReferencePlanes,
            name: None,
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::ReferencePlane(r.clone()),
            pinned: false,
            workset: None,
        };
        reference_plane_issues(&e, &r)
            .iter()
            .map(|i| i.code)
            .collect()
    }

    #[test]
    fn frame_projects_the_hint_and_corners_follow() {
        let (n, x) =
            plane_frame(Vec3::new(0.0, 0.0, 2.0), Vec3::new(1.0, 0.0, 1.0)).expect("frame");
        assert!(n.is_almost_equal(Vec3::Z) && x.is_almost_equal(Vec3::X));
        let r = rp(Point3::new(0.0, 0.0, 1000.0), Vec3::Y, Vec3::X, 500.0);
        let cs = r.corners().expect("corners");
        assert!(cs.iter().all(|p| p.y.abs() < 1e-9));
        assert!((cs[2].x - 500.0).abs() < 1e-9 && (cs[2].z - 500.0).abs() < 1e-9);
        assert!(codes(r).is_empty());
        // 30° tilt about X.
        let a = 30f64.to_radians();
        assert!(codes(rp(
            Point3::ORIGIN,
            Vec3::new(0.0, -a.sin(), a.cos()),
            Vec3::X,
            500.0
        ))
        .is_empty());
    }

    #[test]
    fn degenerate_planes_fail() {
        for r in [
            rp(Point3::ORIGIN, Vec3::ZERO, Vec3::X, 500.0),
            rp(Point3::ORIGIN, Vec3::Z, Vec3::Z, 500.0),
            rp(Point3::ORIGIN, Vec3::Z, Vec3::ZERO, 500.0),
            rp(Point3::ORIGIN, Vec3::Z, Vec3::X, 0.0),
        ] {
            assert_eq!(codes(r), ["ferro.reference_plane.degenerate"]);
        }
    }

    #[test]
    fn tolerance_edges_and_five_km() {
        // Drawn size 0.5 mm (half 0.25): 0.005 / 0.01 / 0.02 mm less fails.
        for d in [0.005, 0.01, 0.02] {
            assert!(!codes(rp(Point3::ORIGIN, Vec3::Z, Vec3::X, (0.5 - d) / 2.0)).is_empty());
            assert!(codes(rp(Point3::ORIGIN, Vec3::Z, Vec3::X, (0.5 + d) / 2.0)).is_empty());
        }
        assert!(codes(rp(Point3::new(5.0e6, 0.0, 0.0), Vec3::X, Vec3::Y, 1000.0)).is_empty());
        assert_eq!(
            codes(rp(
                Point3::new(EXTENT_LIMIT_MM, 0.0, 0.0),
                Vec3::Z,
                Vec3::X,
                1000.0
            )),
            ["ferro.model.out_of_extent"]
        );
    }
}

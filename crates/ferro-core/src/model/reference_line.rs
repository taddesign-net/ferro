//! Reference lines and reference points (ADR 0003 §1, ADR 0030 amendment 1
//! §8): infinite alignment lines and alignment points, category
//! `ReferencePlanes`. Saved and selectable, no body, not exported to IFC.

use super::generate::GenIssue;
use super::{Element, EXTENT_LIMIT_MM};
use crate::math::{Point3, Vec3};
use serde::{Deserialize, Serialize};

/// An infinite line through `origin` along the unit `direction` (mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceLine {
    pub origin: Point3,
    pub direction: Vec3,
}

/// A point used for alignment and snapping (mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferencePoint {
    pub point: Point3,
}

impl ReferenceLine {
    /// The line through `origin` along `direction`; `None` when the
    /// direction is (near) zero.
    pub fn new(origin: Point3, direction: Vec3) -> Option<ReferenceLine> {
        if direction.is_zero() {
            return None;
        }
        Some(ReferenceLine {
            origin,
            direction: direction.normalize()?.as_vec(),
        })
    }

    /// Closest point of the line to `p`.
    pub fn closest_point(&self, p: Point3) -> Point3 {
        self.origin + self.direction * (p - self.origin).dot(self.direction)
    }
}

fn far(p: Point3) -> bool {
    [p.x, p.y, p.z]
        .iter()
        .any(|c| !c.is_finite() || c.abs() > EXTENT_LIMIT_MM)
}

fn out_of_extent(e: &Element) -> GenIssue {
    GenIssue::error(
        "ferro.model.out_of_extent",
        "geometry must stay within 10 km of the Internal Origin (D-05)",
        e.id,
    )
}

/// Problems of a reference line: `ferro.geom.degenerate` (no direction)
/// and `ferro.model.out_of_extent` (origin beyond 10 km). Both are errors.
pub fn reference_line_issues(e: &Element, r: &ReferenceLine) -> Vec<GenIssue> {
    if r.direction.is_zero()
        || ![r.direction.x, r.direction.y, r.direction.z]
            .iter()
            .all(|c| c.is_finite())
    {
        return vec![GenIssue::error(
            "ferro.geom.degenerate",
            format!("{}: a reference line needs a direction", e.label()),
            e.id,
        )];
    }
    if far(r.origin) {
        return vec![out_of_extent(e)];
    }
    Vec::new()
}

/// Problems of a reference point: `ferro.model.out_of_extent` (beyond 10 km).
pub fn reference_point_issues(e: &Element, r: &ReferencePoint) -> Vec<GenIssue> {
    if far(r.point) {
        return vec![out_of_extent(e)];
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_normalises_and_refuses_zero_direction() {
        let l =
            ReferenceLine::new(Point3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 3.0, 4.0)).expect("line");
        assert!(l.direction.is_almost_equal(Vec3::new(0.0, 0.6, 0.8)));
        let q = l.closest_point(Point3::new(100.0, 3.0, 4.0));
        assert!(q.is_almost_equal(Point3::new(0.0, 3.0, 4.0)));
        assert!(ReferenceLine::new(Point3::ORIGIN, Vec3::new(0.0, 0.0, 0.0)).is_none());
        assert!(ReferenceLine::new(Point3::ORIGIN, Vec3::new(1e-9, 0.0, 0.0)).is_none());
    }
}

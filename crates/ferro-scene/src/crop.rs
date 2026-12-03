//! Crop regions of plan and section views (ADR 0021 §3.1, §9): the frame a
//! region is measured in, its corners and clip planes in the model, a
//! region round some bounds, and a region with one edge moved.

use ferro_core::math::tol::SHORT_CURVE_TOL;
use ferro_core::model::view::{CropRegion, View, ViewCamera, ViewType};
use ferro_core::{BoundingBox3, Point3, UnitVec3};

/// Edge of a crop region: the side of `min[0]`, `max[0]`, `min[1]`, `max[1]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CropEdge {
    /// The `min[0]` side (left on screen).
    Left,
    /// The `max[0]` side (right on screen).
    Right,
    /// The `min[1]` side (bottom on screen).
    Bottom,
    /// The `max[1]` side (top on screen).
    Top,
}

impl CropEdge {
    /// The four edges, in the order above.
    pub const ALL: [CropEdge; 4] = [
        CropEdge::Left,
        CropEdge::Right,
        CropEdge::Bottom,
        CropEdge::Top,
    ];

    /// Stable name for UI script keys (`left`, `right`, `bottom`, `top`).
    pub fn name(self) -> &'static str {
        match self {
            CropEdge::Left => "left",
            CropEdge::Right => "right",
            CropEdge::Bottom => "bottom",
            CropEdge::Top => "top",
        }
    }
}

/// The plane a view's crop region is measured in: a plan's model x / y at
/// the cut height, or a section plane's right and up from its point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CropFrame {
    /// Where region coordinates (0, 0) sit, model mm.
    pub origin: Point3,
    /// Direction of region axis 0 (screen right).
    pub right: UnitVec3,
    /// Direction of region axis 1 (screen up).
    pub up: UnitVec3,
}

impl CropFrame {
    /// The frame of `view`, `None` for a 3D view. `level_elevation_mm`
    /// places a plan's frame at its cut height.
    pub fn of(view: &View, level_elevation_mm: f64) -> Option<CropFrame> {
        match &view.view_type {
            ViewType::View3D { .. } => None,
            ViewType::PlanView { view_range } => Some(CropFrame {
                origin: Point3::new(0.0, 0.0, level_elevation_mm + view_range.cut_height.mm()),
                right: UnitVec3::X,
                up: UnitVec3::Y,
            }),
            ViewType::SectionView { section_plane, .. } => {
                let up = ViewCamera::section(section_plane).up;
                let right = up.cross(section_plane.normal)?;
                let up = section_plane.normal.cross(right)?;
                Some(CropFrame {
                    origin: section_plane.point,
                    right,
                    up,
                })
            }
        }
    }

    /// The model point at region coordinates (`u`, `v`), mm.
    pub fn to_world(&self, u: f64, v: f64) -> Point3 {
        self.origin + self.right * u + self.up * v
    }

    /// Region coordinates of model point `p` (projected on the frame), mm.
    pub fn to_local(&self, p: Point3) -> [f64; 2] {
        let d = p - self.origin;
        [d.dot(self.right.as_vec()), d.dot(self.up.as_vec())]
    }

    /// Normal of the frame's plane (towards the viewer of a section).
    pub fn normal(&self) -> UnitVec3 {
        self.right.cross(self.up).unwrap_or(UnitVec3::Z)
    }

    /// Corners of `r` in the model, counter-clockwise from (min, min).
    pub fn corners(&self, r: &CropRegion) -> [Point3; 4] {
        [
            self.to_world(r.min[0], r.min[1]),
            self.to_world(r.max[0], r.min[1]),
            self.to_world(r.max[0], r.max[1]),
            self.to_world(r.min[0], r.max[1]),
        ]
    }

    /// The four half-spaces `r` keeps, one per edge in [`CropEdge::ALL`]
    /// order, as (outward normal, offset): a point `p` is cropped away when
    /// `normal · p > offset` (model mm, from the model origin).
    pub fn clip_planes(&self, r: &CropRegion) -> [(UnitVec3, f64); 4] {
        CropEdge::ALL.map(|e| {
            let (n, at) = match e {
                CropEdge::Left => (-self.right, -r.min[0]),
                CropEdge::Right => (self.right, r.max[0]),
                CropEdge::Bottom => (-self.up, -r.min[1]),
                CropEdge::Top => (self.up, r.max[1]),
            };
            let o = self.origin - Point3::ORIGIN;
            (n, at + n.as_vec().dot(o))
        })
    }

    /// `true` if model point `p` lies inside `r` (seen along the normal).
    pub fn keeps(&self, r: &CropRegion, p: Point3) -> bool {
        let [u, v] = self.to_local(p);
        u >= r.min[0] && u <= r.max[0] && v >= r.min[1] && v <= r.max[1]
    }

    /// A region round `b` seen in this frame, padded by `share` of its size
    /// per side and at least `min_pad_mm`; `None` if it is not valid.
    pub fn region_round(
        &self,
        b: &BoundingBox3,
        share: f64,
        min_pad_mm: f64,
    ) -> Option<CropRegion> {
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for x in [b.min.x, b.max.x] {
            for y in [b.min.y, b.max.y] {
                for z in [b.min.z, b.max.z] {
                    let l = self.to_local(Point3::new(x, y, z));
                    for k in 0..2 {
                        min[k] = min[k].min(l[k]);
                        max[k] = max[k].max(l[k]);
                    }
                }
            }
        }
        for k in 0..2 {
            let pad = ((max[k] - min[k]) * share).max(min_pad_mm);
            min[k] -= pad;
            max[k] += pad;
        }
        let r = CropRegion { min, max };
        r.validate().ok().map(|_| r)
    }
}

/// `r` with edge `e` moved to region coordinate `at`, mm. The edge stops
/// short of the opposite one, so the region stays valid.
pub fn crop_with_edge(r: &CropRegion, e: CropEdge, at: f64) -> CropRegion {
    let gap = SHORT_CURVE_TOL * 10.0;
    let mut out = *r;
    match e {
        CropEdge::Left => out.min[0] = at.min(r.max[0] - gap),
        CropEdge::Right => out.max[0] = at.max(r.min[0] + gap),
        CropEdge::Bottom => out.min[1] = at.min(r.max[1] - gap),
        CropEdge::Top => out.max[1] = at.max(r.min[1] + gap),
    }
    out
}

/// Region coordinate of edge `e` of `r`, mm.
pub fn crop_edge_at(r: &CropRegion, e: CropEdge) -> f64 {
    match e {
        CropEdge::Left => r.min[0],
        CropEdge::Right => r.max[0],
        CropEdge::Bottom => r.min[1],
        CropEdge::Top => r.max[1],
    }
}

/// Middle of edge `e` of `r` and the outward direction there, model.
pub fn crop_edge_handle(f: &CropFrame, r: &CropRegion, e: CropEdge) -> (Point3, UnitVec3) {
    let mid = [(r.min[0] + r.max[0]) * 0.5, (r.min[1] + r.max[1]) * 0.5];
    match e {
        CropEdge::Left => (f.to_world(r.min[0], mid[1]), -f.right),
        CropEdge::Right => (f.to_world(r.max[0], mid[1]), f.right),
        CropEdge::Bottom => (f.to_world(mid[0], r.min[1]), -f.up),
        CropEdge::Top => (f.to_world(mid[0], r.max[1]), f.up),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::model::view::SectionPlane;
    use ferro_core::Length;

    fn region(min: [f64; 2], max: [f64; 2]) -> CropRegion {
        CropRegion { min, max }
    }

    fn plan() -> CropFrame {
        CropFrame {
            origin: Point3::new(0.0, 0.0, 1200.0),
            right: UnitVec3::X,
            up: UnitVec3::Y,
        }
    }

    fn section(normal: UnitVec3) -> View {
        let plane = SectionPlane {
            point: Point3::new(1000.0, 2000.0, 0.0),
            normal,
        };
        View::new(
            ViewType::SectionView {
                section_plane: plane,
                depth: Length::from_mm(5000.0),
            },
            ViewCamera::section(&plane),
        )
    }

    #[test]
    fn crop_region_clip_planes_keep_the_inside_of_a_plan() {
        let f = plan();
        let r = region([0.0, 0.0], [4000.0, 3000.0]);
        let cut = |p: Point3| {
            f.clip_planes(&r)
                .iter()
                .any(|(n, w)| n.as_vec().dot(p - Point3::ORIGIN) > *w)
        };
        assert!(
            !cut(Point3::new(2000.0, 1500.0, -9000.0)),
            "any height is kept"
        );
        assert!(cut(Point3::new(4001.0, 1500.0, 0.0)));
        assert!(cut(Point3::new(2000.0, -1.0, 0.0)));
        assert!(
            !cut(Point3::new(4000.0, 3000.0, 0.0)),
            "the edge itself is kept"
        );
        assert!(f.keeps(&r, Point3::new(10.0, 10.0, 99.0)));
    }

    #[test]
    fn crop_region_of_a_section_runs_right_and_up_on_screen() {
        // Looking from +Y towards -Y: model -X is to the right, Z is up.
        let f = CropFrame::of(&section(UnitVec3::Y), 0.0).unwrap();
        assert!((f.right.as_vec() - (-UnitVec3::X).as_vec()).length() < 1e-12);
        assert!((f.up.as_vec() - UnitVec3::Z.as_vec()).length() < 1e-12);
        assert!((f.normal().as_vec() - UnitVec3::Y.as_vec()).length() < 1e-12);
        let r = region([-500.0, 0.0], [500.0, 3000.0]);
        let c = f.corners(&r);
        assert!(c[0].distance_to(Point3::new(1500.0, 2000.0, 0.0)) < 1e-9);
        assert!(c[2].distance_to(Point3::new(500.0, 2000.0, 3000.0)) < 1e-9);
        // A plan section (normal Z) still has a frame.
        assert!(CropFrame::of(&section(UnitVec3::Z), 0.0).is_some());
    }

    #[test]
    fn crop_region_round_bounds_pads_five_percent_and_a_minimum() {
        let f = plan();
        let b = BoundingBox3 {
            min: Point3::new(0.0, 0.0, 0.0),
            max: Point3::new(20_000.0, 4000.0, 3000.0),
        };
        let r = f.region_round(&b, 0.05, 500.0).unwrap();
        assert!((r.min[0] + 1000.0).abs() < 1e-9 && (r.max[0] - 21_000.0).abs() < 1e-9);
        assert!((r.min[1] + 500.0).abs() < 1e-9, "the 500 mm minimum: {r:?}");
        // A flat box seen edge-on still gets a valid region from the pad.
        let flat = BoundingBox3 {
            min: Point3::new(0.0, 0.0, 0.0),
            max: Point3::new(0.0, 0.0, 0.0),
        };
        assert!(f.region_round(&flat, 0.05, 500.0).is_some());
        assert!(f.region_round(&flat, 0.05, 0.0).is_none());
    }

    #[test]
    fn crop_region_edge_moves_one_side_and_stops_short_of_the_other() {
        let r = region([0.0, 0.0], [4000.0, 3000.0]);
        let m = crop_with_edge(&r, CropEdge::Right, 5000.0);
        assert_eq!(m, region([0.0, 0.0], [5000.0, 3000.0]));
        assert!((crop_edge_at(&m, CropEdge::Right) - 5000.0).abs() < 1e-12);
        let squashed = crop_with_edge(&r, CropEdge::Top, -100.0);
        assert!(squashed.validate().is_ok(), "{squashed:?}");
        let near = crop_with_edge(&r, CropEdge::Left, 4000.0 - SHORT_CURVE_TOL);
        assert!(near.validate().is_ok(), "tolerance edge: {near:?}");
        let (p, n) = crop_edge_handle(&plan(), &r, CropEdge::Bottom);
        assert!(p.distance_to(Point3::new(2000.0, 0.0, 1200.0)) < 1e-9);
        assert!((n.as_vec() + UnitVec3::Y.as_vec()).length() < 1e-12);
    }
}

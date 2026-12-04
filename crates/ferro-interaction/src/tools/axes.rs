//! The Axes tool (SketchUp *Axes*, M7-24.10.2): sets the active view's
//! axis frame, which red / green / blue inference, the arrow locks and the
//! shape tools follow. App state per view, never saved; *Reset Axes* goes
//! back to the model axes.

use super::shapes::MethodName;
use ferro_core::geom::Plane;
use ferro_core::model::ElementId;
use ferro_core::{Point3, Vec3};
use ferro_snap::{SnapKind, SnapResult};
use std::collections::HashMap;

/// Axes: origin, red, green; or *Align to face* (one click on a face or
/// one of its edges).
pub const AXES_METHODS: [MethodName; 2] = [
    MethodName {
        key: "axes.points",
        label: "Origin, red, green",
    },
    MethodName {
        key: "axes.face",
        label: "Align to face",
    },
];

/// The axis frame of each view this session (`None` key: the in-memory
/// default 3D view); a view without one uses the model axes.
#[derive(Debug, Clone, Default)]
pub struct ViewAxes {
    frames: HashMap<Option<ElementId>, Plane>,
}

impl ViewAxes {
    /// The frame of `view`, if set.
    pub fn get(&self, view: Option<ElementId>) -> Option<Plane> {
        self.frames.get(&view).copied()
    }
    /// Set the frame of `view`.
    pub fn set(&mut self, view: Option<ElementId>, frame: Plane) {
        self.frames.insert(view, frame);
    }
    /// Back to the model axes in `view`; `true` when a frame was set.
    pub fn reset(&mut self, view: Option<ElementId>) -> bool {
        self.frames.remove(&view).is_some()
    }
}

/// *Align to face* from a click: origin at the point, blue the face's
/// normal, red along the clicked edge of the face, else the current red
/// (`frame`'s, or model X) laid into the face. `None` off a face.
pub fn align_to_face(s: &SnapResult, frame: Option<&Plane>) -> Option<Plane> {
    let n = s.normal.filter(|_| s.face.is_some())?;
    let red = match (s.kind, s.edge_dir) {
        (SnapKind::OnEdge | SnapKind::Midpoint, Some(d)) => d.as_vec(),
        _ => frame.map_or(Vec3::X, |f| f.x_axis().as_vec()),
    };
    Some(ferro_snap::frame::on_face(s.point, n, red))
}

/// The frame of the three picks (origin, red, green), as the tool's
/// third click makes it.
pub fn from_picks(origin: Point3, red: Point3, green: Point3) -> Option<Plane> {
    ferro_snap::frame::from_picks(origin, red, green)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::topo::FaceId;
    use ferro_core::UnitVec3;

    fn on(kind: SnapKind, normal: Option<UnitVec3>, edge: Option<UnitVec3>) -> SnapResult {
        SnapResult {
            point: Point3::new(10.0, 20.0, 3000.0),
            kind,
            element: Some(ElementId(4)),
            face: normal.map(|_| FaceId(2)),
            normal,
            edge_dir: edge,
        }
    }

    #[test]
    fn views_keep_their_own_frames_and_reset_alone() {
        let mut a = ViewAxes::default();
        let f = from_picks(
            Point3::ORIGIN,
            Point3::new(1.0, 1.0, 0.0),
            Point3::new(-1.0, 1.0, 0.0),
        )
        .unwrap();
        a.set(Some(ElementId(7)), f);
        assert_eq!(a.get(Some(ElementId(7))), Some(f));
        assert_eq!(a.get(None), None, "the other view keeps the model axes");
        assert!(!a.reset(None));
        assert!(a.reset(Some(ElementId(7))));
        assert_eq!(a.get(Some(ElementId(7))), None);
    }

    #[test]
    fn align_to_face_takes_the_clicked_edge_or_the_current_red() {
        let edge = Vec3::new(1.0, 1.0, 0.0).normalize().unwrap();
        let p = align_to_face(&on(SnapKind::OnEdge, Some(UnitVec3::Z), Some(edge)), None).unwrap();
        assert!(p.x_axis().as_vec().is_almost_equal(edge.as_vec()));
        assert!(p.normal().as_vec().is_almost_equal(Vec3::Z));
        assert!(p.origin().is_almost_equal(Point3::new(10.0, 20.0, 3000.0)));
        let wall = align_to_face(&on(SnapKind::OnFace, Some(-UnitVec3::Y), None), None).unwrap();
        assert!(wall.x_axis().as_vec().is_almost_equal(Vec3::X));
        assert!(wall.normal().as_vec().is_almost_equal(-Vec3::Y));
        assert!(align_to_face(&on(SnapKind::Ground, None, None), None).is_none());
    }
}

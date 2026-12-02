//! The axis frame of a view (M7-24.10.2): red, green and blue inference
//! and the arrow locks run along its X, Y and normal instead of the model
//! axes. The *Axes* tool builds it with [`from_picks`] or [`on_face`].

use ferro_core::geom::Plane;
use ferro_core::{Point3, UnitVec3, Vec3};

/// The frame of the Axes tool's picks: the origin, a point on the red axis,
/// a point toward green (made square to red). `None` when the points do not
/// span a plane.
pub fn from_picks(origin: Point3, red: Point3, green: Point3) -> Option<Plane> {
    Plane::from_frame(origin, red - origin, green - origin).ok()
}

/// The frame of *Align to face*: origin at `point`, blue along the face
/// `normal`, red the projection of `red` (the current red axis) into the
/// face, or the plane's own rule when `red` is along the normal.
pub fn on_face(point: Point3, normal: UnitVec3, red: Vec3) -> Plane {
    let n = normal.as_vec();
    Plane::from_frame(point, red - n * red.dot(n), n.cross(red))
        .unwrap_or_else(|_| Plane::from_origin_normal(point, normal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{snap, Axis, Projector, Ray, SnapKind, SnapLine, SnapPoint, SnapScene};
    use crate::{SnapEdge, SnapSettings};
    use ferro_core::model::ElementId;

    /// Plan view: 1 px = 10 mm, screen y down = model −y.
    struct Top;
    impl Projector for Top {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
        }
    }

    fn snap_at(
        sc: &SnapScene,
        x: f64,
        y: f64,
        anchor: Option<Point3>,
        frame: Option<Plane>,
    ) -> crate::SnapResult {
        let ray = Ray {
            origin: Point3::new(x, y, 100_000.0),
            dir: -UnitVec3::Z,
        };
        let settings = SnapSettings {
            frame,
            ..Default::default()
        };
        snap(
            sc,
            &ray,
            Top.project(Point3::new(x, y, 0.0)).unwrap(),
            &Top,
            anchor,
            &settings,
        )
        .expect("snap")
    }

    fn rotated(deg: f64, origin: Point3) -> Plane {
        let a = deg.to_radians();
        Plane::from_frame(
            origin,
            Vec3::new(a.cos(), a.sin(), 0.0),
            Vec3::new(-a.sin(), a.cos(), 0.0),
        )
        .unwrap()
    }

    #[test]
    fn frame_axis_inference_runs_along_a_30_degree_frame() {
        let sc = SnapScene::default();
        let f = rotated(30.0, Point3::ORIGIN);
        let a = Point3::new(1000.0, 1000.0, 0.0);
        // 3 m along the frame's red from the anchor, 40 mm (4 px) off it.
        let red = f.x_axis().as_vec();
        let green = f.y_axis().as_vec();
        let near = a + red * 3000.0 + green * 40.0;
        let s = snap_at(&sc, near.x, near.y, Some(a), Some(f));
        assert_eq!(s.kind, SnapKind::OnAxis(Axis::X), "{s:?}");
        assert!(
            (s.point - a).cross(red).length() < 1e-6,
            "on the frame's red"
        );
        let near = a - green * 2000.0 + red * 30.0;
        let s = snap_at(&sc, near.x, near.y, Some(a), Some(f));
        assert_eq!(s.kind, SnapKind::OnAxis(Axis::Y));
        assert!((s.point - a).dot(red).abs() < 1e-6, "on the frame's green");
        // The model's X from the anchor is no longer an axis.
        let s = snap_at(&sc, 4000.0, 1030.0, Some(a), Some(f));
        assert_eq!(s.kind, SnapKind::Ground, "{s:?}");
        // Blue is the frame's normal.
        assert!(Axis::Z.dir_in(Some(&f)).as_vec().is_almost_equal(Vec3::Z));
        // At 5 km from the origin the inference is as exact.
        let far = Point3::new(5.0e6, -5.0e6, 0.0);
        let f = rotated(30.0, far);
        let near = far + red * 3000.0 + green * 40.0;
        let s = snap_at(&sc, near.x, near.y, Some(far), Some(f));
        assert_eq!(s.kind, SnapKind::OnAxis(Axis::X));
        assert!((s.point - far).cross(red).length() < 1e-5);
    }

    #[test]
    fn frame_reset_gives_the_model_axes_again() {
        let sc = SnapScene::default();
        let a = Point3::ORIGIN;
        let s = snap_at(&sc, 4000.0, 30.0, Some(a), None);
        assert_eq!(s.kind, SnapKind::OnAxis(Axis::X));
        assert!(s.point.y.abs() < 1e-9);
        for ax in [Axis::X, Axis::Y, Axis::Z] {
            assert_eq!(ax.dir_in(None), ax.dir());
        }
        // An edge along the frame's red is neither parallel nor
        // perpendicular inference: those are the frame's own axes.
        let f = rotated(30.0, Point3::ORIGIN);
        let settings = SnapSettings {
            frame: Some(f),
            reference: Some(f.x_axis()),
            ..Default::default()
        };
        let p = Point3::ORIGIN + f.y_axis().as_vec() * 2000.0 + f.x_axis().as_vec() * 30.0;
        let ray = Ray {
            origin: Point3::new(p.x, p.y, 100_000.0),
            dir: -UnitVec3::Z,
        };
        let s = snap(&sc, &ray, Top.project(p).unwrap(), &Top, Some(a), &settings).unwrap();
        assert_eq!(s.kind, SnapKind::OnAxis(Axis::Y), "{s:?}");
    }

    #[test]
    fn frame_from_picks_and_on_face() {
        let o = Point3::new(100.0, 200.0, 0.0);
        let f = from_picks(
            o,
            o + Vec3::new(3.0, 3.0, 0.0),
            o + Vec3::new(-1.0, 5.0, 0.0),
        )
        .unwrap();
        assert!(f
            .x_axis()
            .as_vec()
            .is_almost_equal(Vec3::new(1.0, 1.0, 0.0).normalize().unwrap().as_vec()));
        assert!(
            f.normal().as_vec().is_almost_equal(Vec3::Z),
            "green made square, blue up"
        );
        assert!(
            from_picks(o, o + Vec3::X, o + Vec3::X * 2.0).is_none(),
            "collinear"
        );
        assert!(from_picks(o, o, o + Vec3::Y).is_none(), "red on the origin");
        // A wall face facing −Y: blue out of the face, red stays model X.
        let w = on_face(o, -UnitVec3::Y, Vec3::X);
        assert!(w.normal().as_vec().is_almost_equal(-Vec3::Y));
        assert!(w.x_axis().as_vec().is_almost_equal(Vec3::X));
        assert!(w.origin().is_almost_equal(o));
        // A top face with red along the normal: the plane's own rule.
        let t = on_face(o, UnitVec3::Z, Vec3::Z);
        assert!(t.normal().as_vec().is_almost_equal(Vec3::Z));
    }

    fn line(origin: Point3, dir: Vec3, id: u64) -> SnapLine {
        SnapLine {
            origin,
            dir: dir.normalize().unwrap(),
            element: ElementId(id),
        }
    }

    #[test]
    fn frame_reference_lines_and_points_snap_and_cross() {
        let sc = SnapScene {
            lines: vec![
                line(Point3::new(0.0, 1000.0, 0.0), Vec3::X, 7),
                line(Point3::new(2000.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0), 8),
            ],
            points: vec![SnapPoint {
                point: Point3::new(-3000.0, -3000.0, 0.0),
                kind: SnapKind::ReferencePoint,
                element: Some(ElementId(9)),
                edge_dir: None,
            }],
            edges: vec![SnapEdge {
                a: Point3::new(-5000.0, -6000.0, 0.0),
                b: Point3::new(-5000.0, 6000.0, 0.0),
                element: ElementId(1),
            }],
            ..Default::default()
        };
        // On the line, far beyond where anything was drawn: lines are infinite.
        let s = snap_at(&sc, 40_000.0, 1030.0, None, None);
        assert_eq!(s.kind, SnapKind::OnReferenceLine);
        assert_eq!(s.element, Some(ElementId(7)));
        assert!((s.point.y - 1000.0).abs() < 1e-6);
        assert_eq!(s.kind.label(), "On Reference Line");
        // Two reference lines cross at (3000, 1000).
        let s = snap_at(&sc, 3040.0, 1030.0, None, None);
        assert_eq!(s.kind, SnapKind::Intersection, "{s:?}");
        assert!(
            s.point.distance_to(Point3::new(3000.0, 1000.0, 0.0)) < 1e-3,
            "{:?}",
            s.point
        );
        // A reference line crosses an edge at (−5000, 1000).
        let s = snap_at(&sc, -4970.0, 1040.0, None, None);
        assert_eq!(s.kind, SnapKind::Intersection);
        assert!(s.point.distance_to(Point3::new(-5000.0, 1000.0, 0.0)) < 1e-3);
        // A reference point.
        let s = snap_at(&sc, -2960.0, -3030.0, None, None);
        assert_eq!(s.kind, SnapKind::ReferencePoint);
        assert!(s.point.is_almost_equal(Point3::new(-3000.0, -3000.0, 0.0)));
        // Off everything: the ground.
        assert_eq!(
            snap_at(&sc, 0.0, -5000.0, None, None).kind,
            SnapKind::Ground
        );
    }
}

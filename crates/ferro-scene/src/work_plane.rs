//! The *Show Work Plane* grid (ADR 0037 §1): the active view's work plane
//! drawn as a light grid over the part of it the view can see. View
//! geometry only: never a draw record, so never picked or snapped.

use ferro_core::geom::Plane;
use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::{Point2, Point3, UnitVec3};

/// Grid spacing in the work plane's frame (mm).
pub const GRID_STEP: f64 = 1000.0;
/// Most grid lines per direction: a plane seen edge-on is cut to this.
pub const MAX_LINES: usize = 200;

/// The plane of the work plane set on `view` (`None` = the default 3D view,
/// which has no element and so no work plane).
pub fn view_work_plane(doc: &Document, view: Option<ElementId>) -> Option<Plane> {
    let id = doc.get(view?)?.as_view()?.work_plane?;
    match &doc.get(id)?.body {
        ElementBody::WorkPlane(w) => Some(w.plane),
        _ => None,
    }
}

/// Where rays from the view (origin, unit direction) meet `plane`, in its
/// frame: a ray that misses it, or meets it beyond `far` mm, contributes
/// the plane point under its point at `far`, so a plane seen at a grazing
/// angle still gets a bounded area.
pub fn visible_region(plane: &Plane, rays: &[(Point3, UnitVec3)], far: f64) -> Vec<Point2> {
    rays.iter()
        .map(|&(o, d)| {
            let denom = d.as_vec().dot(plane.normal().as_vec());
            let t = if denom.abs() > 1e-12 {
                -plane.signed_distance_to(o) / denom
            } else {
                f64::INFINITY
            };
            let p = if t >= 0.0 && t <= far {
                o + d.as_vec() * t
            } else {
                plane.project(o + d.as_vec() * far)
            };
            plane.to_local(p)
        })
        .collect()
}

/// Grid segments (model mm) on `plane`: lines every [`GRID_STEP`] of its
/// frame, covering `region` (plane coordinates) rounded out to whole cells,
/// at most [`MAX_LINES`] per direction around the region's centre.
pub fn plane_grid(plane: &Plane, region: &[Point2]) -> Vec<[Point3; 2]> {
    let Some(first) = region.first() else {
        return Vec::new();
    };
    let (mut lo, mut hi) = (*first, *first);
    for p in region {
        lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
        hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
    }
    let span = |a: f64, b: f64| {
        let half = (MAX_LINES as f64 - 1.0) * 0.5 * GRID_STEP;
        let mid = (a + b) * 0.5;
        let (a, b) = (a.max(mid - half), b.min(mid + half));
        (
            (a / GRID_STEP).floor() as i64,
            (b / GRID_STEP).ceil() as i64,
        )
    };
    let (x0, x1) = span(lo.x, hi.x);
    let (y0, y1) = span(lo.y, hi.y);
    let at =
        |u: i64, v: i64| plane.to_world(Point2::new(u as f64 * GRID_STEP, v as f64 * GRID_STEP));
    let mut out = Vec::new();
    for i in x0..=x1 {
        out.push([at(i, y0), at(i, y1)]);
    }
    for j in y0..=y1 {
        out.push([at(x0, j), at(x1, j)]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
    use ferro_core::Vec3;
    use serde_json::{json, Value};

    fn run(s: &mut Session, tool: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(tool, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
        .output
    }

    fn id(v: &Value) -> ElementId {
        serde_json::from_value(v.clone()).unwrap()
    }

    fn session() -> Session {
        Session::new(Document::new("t"), Box::new(SequentialIds::new(1)))
    }

    fn down(x: f64, y: f64) -> (Point3, UnitVec3) {
        (Point3::new(x, y, 50_000.0), -UnitVec3::Z)
    }

    #[test]
    fn no_work_plane_draws_nothing() {
        let mut s = session();
        let v = id(&run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["element"]);
        assert_eq!(view_work_plane(s.doc(), Some(v)), None);
        assert_eq!(view_work_plane(s.doc(), None), None);
        assert!(plane_grid(&Plane::XY, &[]).is_empty());
    }

    #[test]
    fn a_work_plane_on_a_30_degree_face_draws_its_grid_in_that_plane() {
        let mut s = session();
        let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let v = id(&run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["element"]);
        let o = run(
            &mut s,
            "create_work_plane",
            json!({"host": {"plane": {"origin": {"x": 0, "y": 0, "z": 1000},
                                      "x_axis": {"x": 1, "y": 0, "z": 0},
                                      "y_axis": {"x": 0, "y": c, "z": sn}}},
                   "view": v}),
        );
        let _ = o;
        let plane = view_work_plane(s.doc(), Some(v)).expect("set on the view");
        let rays: Vec<_> = [
            (-4000.0, -3000.0),
            (4000.0, -3000.0),
            (4000.0, 3000.0),
            (-4000.0, 3000.0),
        ]
        .iter()
        .map(|&(x, y)| down(x, y))
        .collect();
        let region = visible_region(&plane, &rays, 1e6);
        let grid = plane_grid(&plane, &region);
        assert!(!grid.is_empty());
        for [a, b] in &grid {
            for p in [a, b] {
                assert!(
                    plane.signed_distance_to(*p).abs() < 1e-6,
                    "{p:?} off the plane"
                );
            }
            // Lines run along the plane's frame, on whole metres.
            let (la, lb) = (plane.to_local(*a), plane.to_local(*b));
            let along_x = (la.y - lb.y).abs() < 1e-6;
            let along_y = (la.x - lb.x).abs() < 1e-6;
            assert!(along_x != along_y);
            let k = if along_x { la.y } else { la.x } / GRID_STEP;
            assert!((k - k.round()).abs() < 1e-9);
        }
        // Covers what the rays see: 8 m in x, the 6 m footprint stretched by
        // 1 / cos 30° in the plane's y.
        let n_x = grid
            .iter()
            .filter(|[a, b]| (plane.to_local(*a).x - plane.to_local(*b).x).abs() < 1e-6)
            .count();
        assert_eq!(n_x, 9);
        let n_y = grid.len() - n_x;
        assert_eq!(n_y, ((3000.0 / c / GRID_STEP).ceil() as usize) * 2 + 1);
        let tilt = plane.normal().as_vec().dot(Vec3::Z);
        assert!((tilt - c).abs() < 1e-9);
    }

    #[test]
    fn a_moved_host_level_moves_the_grid() {
        let mut s = session();
        let l = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": 3000}),
        )["element"]);
        let v = id(&run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["element"]);
        run(
            &mut s,
            "create_work_plane",
            json!({"host": {"level": l}, "view": v}),
        );
        let z = |s: &Session| {
            let p = view_work_plane(s.doc(), Some(v)).unwrap();
            let g = plane_grid(
                &p,
                &visible_region(&p, &[down(0.0, 0.0), down(2000.0, 2000.0)], 1e6),
            );
            g[0][0].z
        };
        assert!((z(&s) - 3000.0).abs() < 1e-9);
        run(
            &mut s,
            "set_level_elevation",
            json!({"level": l, "elevation": 4500}),
        );
        assert!((z(&s) - 4500.0).abs() < 1e-9, "follows on the next frame");
    }

    #[test]
    fn the_grid_is_never_a_pick_or_snap_target() {
        let mut s = session();
        let v = id(&run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["element"]);
        let before = crate::DisplayScene::from_document(s.doc());
        let n = before.records().count();
        run(
            &mut s,
            "create_work_plane",
            json!({"host": {"plane": {"origin": {"x": 0, "y": 0, "z": 0},
            "x_axis": {"x": 1, "y": 0, "z": 0}, "y_axis": {"x": 0, "y": 1, "z": 0}}}, "view": v}),
        );
        // No draw record (what picking and snapping read) for the work
        // plane: the grid is view geometry built each frame.
        let after = crate::DisplayScene::from_document(s.doc());
        assert_eq!(after.records().count(), n);
    }

    #[test]
    fn an_edge_on_plane_is_cut_to_the_line_cap() {
        let p = Plane::from_frame(Point3::ORIGIN, Vec3::X, Vec3::Z).unwrap();
        // Rays parallel to the plane: bounded by `far`.
        let rays = [
            (Point3::new(-1e9, -10.0, 0.0), UnitVec3::Y),
            (Point3::new(1e9, -10.0, 0.0), UnitVec3::Y),
        ];
        let g = plane_grid(&p, &visible_region(&p, &rays, 1e5));
        assert!(g.len() <= 2 * (MAX_LINES + 2), "{}", g.len());
    }
}

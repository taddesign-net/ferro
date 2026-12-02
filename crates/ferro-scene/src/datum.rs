//! Datum draw records: what a renderer needs to draw a grid or a reference
//! plane, which have no body. Pure data in model mm: a grid is its chain at
//! its bottom (its extent's, else the lowest level) with a bubble at its
//! end; a reference plane is its closed outline.

use ferro_core::geom::Curve;
use ferro_core::model::grid::Grid;
use ferro_core::model::reference_plane::ReferencePlane;
use ferro_core::model::{Document, Element, ElementBody, ElementId};
use ferro_core::{BoundingBox3, Point3};

/// What to draw for one grid or reference plane. Derived data, never saved.
#[derive(Debug, Clone, PartialEq)]
pub struct DatumRecord {
    /// The grid or reference plane.
    pub element: ElementId,
    /// Model points, mm: a grid's chain, or a plane's closed outline (the
    /// first point again at the end).
    pub polyline: Vec<Point3>,
    /// A grid's name shown in its bubble at the last point; `None` for a
    /// reference plane.
    pub bubble: Option<String>,
}

impl DatumRecord {
    /// Bounding box of the drawn points; `None` when there are none.
    pub fn bounding_box(&self) -> Option<BoundingBox3> {
        BoundingBox3::from_points(self.polyline.iter().copied())
    }
}

/// The elevation grids without an extent are drawn at: the lowest level,
/// else 0 (mm).
pub fn ground_z(doc: &Document) -> f64 {
    let z = doc
        .levels()
        .into_iter()
        .filter_map(|e| e.as_level().map(|l| l.elevation.mm()))
        .fold(f64::INFINITY, f64::min);
    if z.is_finite() {
        z
    } else {
        0.0
    }
}

/// Points along a grid curve at height `z`, mm: the ends of a line, 24
/// steps along an arc.
fn curve_points(c: &Curve, z: f64) -> Vec<Point3> {
    let n = if matches!(c, Curve::Line(_)) { 1 } else { 24 };
    (0..=n)
        .map(|i| {
            let p = c.point_at(i as f64 / n as f64);
            Point3::new(p.x, p.y, z)
        })
        .collect()
}

/// The model points of grid `g`'s chain at its bottom (`ground` mm when it
/// has no extent); shared chain points appear once.
pub fn grid_path(g: &Grid, ground: f64) -> Vec<Point3> {
    let z = g.extent.map(|x| x.bottom.mm()).unwrap_or(ground);
    let mut out: Vec<Point3> = Vec::new();
    for p in g.curves.iter().flat_map(|c| curve_points(c, z)) {
        if out
            .last()
            .is_some_and(|q| q.distance_to(p) <= ferro_core::math::tol::VERTEX_TOL)
        {
            continue;
        }
        out.push(p);
    }
    out
}

/// The closed outline of reference plane `rp` (5 points, the first again).
pub fn plane_outline(rp: &ReferencePlane) -> [Point3; 5] {
    let y = rp.normal.cross(rp.x_dir);
    let (u, v) = (rp.half_size.u.mm(), rp.half_size.v.mm());
    [(-u, -v), (u, -v), (u, v), (-u, v), (-u, -v)].map(|(a, b)| rp.origin + rp.x_dir * a + y * b)
}

/// The record of one element (`ground` from [`ground_z`]), or `None` when it
/// is not a datum or has fewer than two points.
pub fn datum_record(e: &Element, ground: f64) -> Option<DatumRecord> {
    let (polyline, bubble) = match &e.body {
        ElementBody::Grid(g) => (
            grid_path(g, ground),
            Some(e.name.clone().unwrap_or_default()),
        ),
        ElementBody::ReferencePlane(rp) => (plane_outline(rp).to_vec(), None),
        _ => return None,
    };
    (polyline.len() >= 2).then_some(DatumRecord {
        element: e.id,
        polyline,
        bubble,
    })
}

/// Records of every grid and reference plane of `doc`, ordered by id.
pub fn datum_records(doc: &Document) -> Vec<DatumRecord> {
    let ground = ground_z(doc);
    doc.elements()
        .filter_map(|e| datum_record(e, ground))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::geom::Line;
    use ferro_core::model::grid::GridExtent;
    use ferro_core::model::reference_plane::HalfSize;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::{Length, Session, Vec3};
    use serde_json::json;

    #[test]
    fn a_grid_lies_at_its_extent_bottom_or_the_ground() {
        let line = Line::from_points(
            Point3::new(0.0, 0.0, 500.0),
            Point3::new(0.0, 6000.0, 500.0),
        )
        .expect("a line");
        let mut g = Grid {
            curves: vec![Curve::Line(line)],
            extent: None,
        };
        let p = grid_path(&g, -300.0);
        assert_eq!(p.len(), 2);
        assert!(p.iter().all(|q| (q.z + 300.0).abs() < 1e-9), "{p:?}");
        g.extent = Some(GridExtent {
            bottom: Length::from_mm(1000.0),
            top: Length::from_mm(4000.0),
        });
        assert!(grid_path(&g, 0.0)
            .iter()
            .all(|q| (q.z - 1000.0).abs() < 1e-9));
        // Degenerate: no curves, nothing to draw.
        g.curves.clear();
        assert!(grid_path(&g, 0.0).is_empty());
    }

    #[test]
    fn a_chained_grid_shares_its_joints_once() {
        let a = Line::from_points(Point3::ORIGIN, Point3::new(5000.0, 0.0, 0.0)).expect("a");
        // Within VERTEX_TOL of the first end: the same joint.
        let b = Line::from_points(
            Point3::new(5000.0 + 1e-7, 0.0, 0.0),
            Point3::new(5000.0, 4000.0, 0.0),
        )
        .expect("b");
        let g = Grid {
            curves: vec![Curve::Line(a), Curve::Line(b)],
            extent: None,
        };
        assert_eq!(grid_path(&g, 0.0).len(), 3);
    }

    #[test]
    fn a_reference_plane_outline_is_its_closed_rectangle() {
        let rp = ReferencePlane {
            origin: Point3::new(0.0, 0.0, 1000.0),
            normal: Vec3::new(0.0, -1.0, 0.0),
            x_dir: Vec3::new(1.0, 0.0, 0.0),
            half_size: HalfSize {
                u: Length::from_mm(2000.0),
                v: Length::from_mm(1000.0),
            },
        };
        let o = plane_outline(&rp);
        assert!(o[0].distance_to(o[4]) < 1e-9);
        assert!(
            (o[0].x + 2000.0).abs() < 1e-9 && o[0].z.abs() < 1e-9,
            "{o:?}"
        );
        assert!(
            (o[2].x - 2000.0).abs() < 1e-9 && (o[2].z - 2000.0).abs() < 1e-9,
            "{o:?}"
        );
    }

    #[test]
    fn records_name_grids_and_skip_other_elements_far_from_the_origin() {
        let mut s = Session::new(Document::new("d"), Box::new(SequentialIds::new(1)));
        let x0 = 5_000_000.0;
        for (tool, args) in [
            ("create_level", json!({"name": "L0", "elevation": -450})),
            (
                "create_grid",
                json!({"start": {"x": x0, "y": 0, "z": 0}, "end": {"x": x0, "y": 9000, "z": 0}}),
            ),
            (
                "create_reference_plane",
                json!({"points": [{"x": x0, "y": 0, "z": 0}, {"x": x0 + 6000.0, "y": 0, "z": 0},
                             {"x": x0, "y": 0, "z": 3000}]}),
            ),
            (
                "create_box",
                json!({"origin": {"x": x0, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
            ),
        ] {
            let cmd = AnyCommand::from_tool(tool, &args).expect("arguments");
            s.execute(cmd, &ExecContext::user()).expect("runs");
        }
        let r = datum_records(s.doc());
        assert_eq!(r.len(), 2, "{r:?}");
        let grid = r.iter().find(|r| r.bubble.is_some()).expect("grid");
        assert_eq!(grid.bubble.as_deref(), Some("1"));
        assert!(grid.polyline.iter().all(|p| (p.z + 450.0).abs() < 1e-9));
        assert!((grid.polyline[0].x - x0).abs() < 1e-9);
        let plane = r.iter().find(|r| r.bubble.is_none()).expect("plane");
        assert_eq!(plane.polyline.len(), 5);
        let bb = plane.bounding_box().expect("bounds");
        assert!(bb.min.y.abs() < 1e-6 && bb.max.y.abs() < 1e-6, "{bb:?}");
        assert!((bb.center().x - x0).abs() < 7000.0, "{bb:?}");
    }
}

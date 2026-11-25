//! Datum overlay: grids and reference planes have no 3D body, so the
//! viewport draws them with the egui painter after the 3D pass, like the
//! annotation overlay. A grid is a dashed line at its bottom (its extent's,
//! else the lowest level) with its name in a bubble at its end; a reference
//! plane is its dashed outline. Selected datums take the selection colour.

use crate::app::FerroApp;
use crate::camera::FrameCamera;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Shape, Stroke};
use ferro_core::geom::Curve;
use ferro_core::model::grid::Grid;
use ferro_core::model::reference_plane::ReferencePlane;
use ferro_core::model::{Document, ElementBody};
use ferro_core::Point3;
use ferro_snap::Projector;

/// Radius of a grid bubble, points.
const BUBBLE: f32 = 10.0;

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

/// The elevation grids without an extent are drawn at: the lowest level,
/// else 0 (mm).
fn grid_z(doc: &Document) -> f64 {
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

/// The model points of grid `g`'s chain, at its bottom.
pub(crate) fn grid_path(g: &Grid, ground: f64) -> Vec<Point3> {
    let z = g.extent.map(|x| x.bottom.mm()).unwrap_or(ground);
    g.curves.iter().flat_map(|c| curve_points(c, z)).collect()
}

/// The closed outline of reference plane `rp` (5 points, the first again).
pub(crate) fn plane_outline(rp: &ReferencePlane) -> [Point3; 5] {
    let y = rp.normal.cross(rp.x_dir);
    let (u, v) = (rp.half_size.u.mm(), rp.half_size.v.mm());
    [(-u, -v), (u, -v), (u, v), (-u, v), (-u, -v)].map(|(a, b)| rp.origin + rp.x_dir * a + y * b)
}

fn project_all(fc: &FrameCamera, pts: &[Point3]) -> Option<Vec<Pos2>> {
    let v: Vec<Pos2> = pts
        .iter()
        .filter_map(|p| fc.project(*p))
        .map(|q| Pos2::new(q[0], q[1]))
        .collect();
    (v.len() == pts.len() && v.len() >= 2).then_some(v)
}

impl FerroApp {
    /// Paint the grids and reference planes over the 3D image in `rect`.
    pub(crate) fn datum_overlay(&self, ui: &egui::Ui, rect: Rect) {
        let doc = self.doc();
        let hidden = self.hidden_elements();
        let fc = self.frame_camera(rect);
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let ground = grid_z(doc);
        for e in doc.elements() {
            if hidden.contains(&e.id) {
                continue;
            }
            let color = if self.selection.contains(&e.id) {
                theme.accent
            } else {
                theme.text_weak
            };
            let stroke = Stroke::new(1.2, color);
            match &e.body {
                ElementBody::Grid(g) => {
                    let Some(pts) = project_all(&fc, &grid_path(g, ground)) else {
                        continue;
                    };
                    painter.extend(Shape::dashed_line(&pts, stroke, 14.0, 5.0));
                    let (a, b) = (pts[pts.len() - 2], pts[pts.len() - 1]);
                    let c = b + (b - a).normalized() * BUBBLE;
                    painter.circle(c, BUBBLE, theme.bg, stroke);
                    painter.text(
                        c,
                        Align2::CENTER_CENTER,
                        e.name.as_deref().unwrap_or_default(),
                        FontId::proportional(11.0),
                        color,
                    );
                }
                ElementBody::ReferencePlane(rp) => {
                    if let Some(pts) = project_all(&fc, &plane_outline(rp)) {
                        painter.extend(Shape::dashed_line(&pts, stroke, 6.0, 4.0));
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::geom::Line;
    use ferro_core::model::grid::GridExtent;
    use ferro_core::model::reference_plane::HalfSize;
    use ferro_core::{Length, Vec3};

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
}

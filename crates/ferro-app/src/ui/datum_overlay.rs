//! Datum overlay: grids and reference planes have no 3D body, so the
//! viewport draws them with the egui painter after the 3D pass, like the
//! annotation overlay, from `ferro_scene::datum` records. A grid is a dashed
//! line with its name in a bubble at its end; a reference plane is its
//! dashed outline. Selected datums take the selection colour. Lines are
//! clipped to the viewport before dashing, so zooming close never makes
//! millions of dashes.

use super::viewport::OverlayHit;
use crate::app::FerroApp;
use crate::camera::FrameCamera;
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Shape, Stroke};
use ferro_core::Point3;
use ferro_scene::datum::{datum_records, DatumRecord};
use ferro_snap::Projector;

/// Radius of a grid bubble, points.
const BUBBLE: f32 = 10.0;

/// Points a clipped line may run past the viewport edge.
const MARGIN: f32 = 32.0;

/// The visible runs of model polyline `pts` on screen: consecutive clipped
/// segments joined. `true` when some of it was cut away.
pub(crate) fn screen_runs(fc: &FrameCamera, pts: &[Point3]) -> (Vec<Vec<Pos2>>, bool) {
    let same = |s: Pos2, p: Point3| {
        fc.project(p)
            .is_some_and(|q| s.distance(Pos2::new(q[0], q[1])) < 0.5)
    };
    let mut runs: Vec<Vec<Pos2>> = Vec::new();
    let mut clipped = false;
    let mut joined = false;
    for w in pts.windows(2) {
        let Some([a, b]) = fc.clip_segment(w[0], w[1], MARGIN) else {
            clipped = true;
            joined = false;
            continue;
        };
        let (a, b) = (Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1]));
        let (start, end) = (same(a, w[0]), same(b, w[1]));
        clipped |= !(start && end);
        match runs.last_mut() {
            Some(run) if joined && start => run.push(b),
            _ => runs.push(vec![a, b]),
        }
        joined = end;
    }
    (runs, clipped)
}

/// One datum on screen: its dashed runs, and its hit shape (the runs'
/// segments and the bubble).
pub(crate) struct DatumShape {
    pub runs: Vec<Vec<Pos2>>,
    pub hit: OverlayHit,
}

/// Where datum `r` shows in the viewport `rect` of `fc`; `None` when
/// nothing of it is on screen.
pub(crate) fn datum_shape(fc: &FrameCamera, r: &DatumRecord, rect: Rect) -> Option<DatumShape> {
    let (runs, clipped) = screen_runs(fc, &r.polyline);
    let mut hit = OverlayHit::new(r.element, clipped);
    for run in &runs {
        hit.segments.extend(run.windows(2).map(|w| [w[0], w[1]]));
    }
    if r.bubble.is_some() {
        let n = r.polyline.len();
        let ends = fc
            .project(r.polyline[n - 2])
            .zip(fc.project(r.polyline[n - 1]));
        if let Some((a, b)) = ends {
            let (a, b) = (Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1]));
            let dir = (b - a).normalized();
            let c = if dir.x.is_finite() {
                b + dir * BUBBLE
            } else {
                b
            };
            if rect.expand(BUBBLE).contains(c) {
                hit.discs.push((c, BUBBLE));
            }
        }
    }
    (!hit.is_empty()).then_some(DatumShape { runs, hit })
}

impl FerroApp {
    /// Paint the grids and reference planes over the 3D image in `rect`;
    /// returns their screen shapes for picking.
    pub(crate) fn datum_overlay(&self, ui: &egui::Ui, rect: Rect) -> Vec<OverlayHit> {
        let doc = self.doc();
        let hidden = self.hidden_elements();
        let fc = self.frame_camera(rect);
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let mut hits = Vec::new();
        for r in datum_records(doc) {
            if hidden.contains(&r.element) {
                continue;
            }
            let Some(shape) = datum_shape(&fc, &r, rect) else {
                continue;
            };
            let color = if self.interaction.selection().contains(&r.element) {
                theme.accent
            } else {
                theme.text_weak
            };
            let stroke = Stroke::new(1.2, color);
            let (dash, gap) = if r.bubble.is_some() {
                (14.0, 5.0)
            } else {
                (6.0, 4.0)
            };
            for run in &shape.runs {
                painter.extend(Shape::dashed_line(run, stroke, dash, gap));
            }
            if let (Some(name), Some((c, rad))) = (&r.bubble, shape.hit.discs.first()) {
                painter.circle(*c, *rad, theme.bg, stroke);
                painter.text(
                    *c,
                    Align2::CENTER_CENTER,
                    name,
                    FontId::proportional(11.0),
                    color,
                );
                let at = Rect::from_center_size(*c, egui::Vec2::splat(rad * 2.0));
                super::drawn::note(ui, &format!("datum:grid:{name}"), "", at);
            }
            if r.bubble.is_none() {
                // UI scripts click a plane at the middle of its longest edge.
                let longest = shape
                    .hit
                    .segments
                    .iter()
                    .max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1])));
                if let Some([a, b]) = longest {
                    let name = doc
                        .get(r.element)
                        .and_then(|e| e.name.clone())
                        .unwrap_or_else(|| r.element.0.to_string());
                    let at = Rect::from_center_size(a.lerp(*b, 0.5), egui::Vec2::splat(6.0));
                    super::drawn::note(ui, &format!("datum:plane:{name}"), "", at);
                }
            }
            hits.push(shape.hit);
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use crate::ui::viewport::overlay_pick;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::{Document, ElementId, Session};
    use serde_json::json;

    const RECT: [f32; 4] = [0.0, 0.0, 1200.0, 800.0];

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, egui::vec2(RECT[2], RECT[3]))
    }

    fn run(s: &mut Session, tool: &str, args: serde_json::Value) -> ElementId {
        let cmd = AnyCommand::from_tool(tool, &args).expect("arguments");
        let o = s.execute(cmd, &ExecContext::user()).expect("runs");
        serde_json::from_value(o.output["element"].clone()).expect("element")
    }

    /// A 9 m grid at `deg` from +Y and a 6 m vertical reference plane,
    /// starting at (`x0`, 0).
    fn datums(x0: f64, deg: f64) -> (Document, ElementId, ElementId) {
        let mut s = Session::new(Document::new("d"), Box::new(SequentialIds::new(1)));
        let a = deg.to_radians();
        let p = |x: f64, y: f64, z: f64| json!({"x": x0 + x, "y": y, "z": z});
        let grid = run(
            &mut s,
            "create_grid",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(9000.0 * a.sin(), 9000.0 * a.cos(), 0.0)}),
        );
        let plane = run(
            &mut s,
            "create_reference_plane",
            json!({"points": [p(-3000.0, -2000.0, 0.0), p(3000.0, -2000.0, 0.0), p(-3000.0, -2000.0, 3000.0)]}),
        );
        (s.doc().clone(), grid, plane)
    }

    /// A camera looking at (`x0`, 4500) from above at 30° and yaw `yaw`.
    fn camera(x0: f64, yaw: f64, parallel: bool) -> FrameCamera {
        let cam = OrbitCamera {
            target: Point3::new(x0, 2000.0, 0.0),
            yaw: yaw.to_radians(),
            distance: 25_000.0,
            parallel,
            ..Default::default()
        };
        let origin = Point3::new((x0 / 10_000.0).round() * 10_000.0, 0.0, 0.0);
        FrameCamera::new(&cam, origin, RECT)
    }

    fn shapes(doc: &Document, fc: &FrameCamera) -> Vec<OverlayHit> {
        datum_records(doc)
            .iter()
            .filter_map(|r| datum_shape(fc, r, rect()))
            .map(|s| s.hit)
            .collect()
    }

    #[test]
    fn grid_bubbles_and_reference_planes_are_pickable_at_the_origin_and_5_km() {
        for x0 in [0.0, 5_000_000.0] {
            for deg in [0.0, 30.0, 45.0] {
                for parallel in [false, true] {
                    let (doc, grid, plane) = datums(x0, deg);
                    let fc = camera(x0, -60.0, parallel);
                    let hits = shapes(&doc, &fc);
                    let g = hits.iter().find(|h| h.element == grid).expect("grid shown");
                    let (c, _) = g.discs[0];
                    assert_eq!(overlay_pick(&hits, c), Some(grid), "bubble at {x0} {deg}°");
                    // The grid line's midpoint, 3 points off the line.
                    let [a, b] = g.segments[0];
                    let mid = a + (b - a) * 0.5 + egui::vec2(0.0, 3.0);
                    assert_eq!(overlay_pick(&hits, mid), Some(grid), "line at {x0} {deg}°");
                    // The middle of the plane's first outline edge.
                    let rec = datum_records(&doc);
                    let o = &rec
                        .iter()
                        .find(|r| r.element == plane)
                        .expect("plane")
                        .polyline;
                    let q = fc.project(Point3::midpoint(o[0], o[1])).expect("on screen");
                    assert_eq!(
                        overlay_pick(&hits, Pos2::new(q[0], q[1])),
                        Some(plane),
                        "plane at {x0} {deg}°"
                    );
                    // Empty space: nothing.
                    assert_eq!(overlay_pick(&hits, Pos2::new(5.0, 5.0)), None);
                }
            }
        }
    }

    #[test]
    fn the_bubble_sits_past_the_grid_end_along_its_direction() {
        let (doc, grid, _) = datums(0.0, 0.0);
        let fc = camera(0.0, -90.0, true);
        let hits = shapes(&doc, &fc);
        let g = hits.iter().find(|h| h.element == grid).expect("grid");
        let end = fc.project(Point3::new(0.0, 9000.0, 0.0)).expect("end");
        let (c, r) = g.discs[0];
        // Seen from -Y the grid runs up the screen; its bubble is above.
        assert!(c.y < end[1]);
        assert!(
            (c.distance(Pos2::new(end[0], end[1])) - r).abs() < 0.5,
            "{c:?} {end:?}"
        );
    }

    #[test]
    fn zooming_close_keeps_lines_clipped_to_the_viewport() {
        let (doc, _, _) = datums(0.0, 30.0);
        // 60 mm from a point on the grid line, looking along it.
        let cam = OrbitCamera {
            target: Point3::new(1500.0 * 0.5, 1500.0 * 0.866, 0.0),
            yaw: (-60f64).to_radians(),
            pitch: 0.05,
            distance: 60.0,
            ..Default::default()
        };
        let fc = FrameCamera::new(&cam, Point3::ORIGIN, RECT);
        let hits = shapes(&doc, &fc);
        let total: f32 = hits
            .iter()
            .flat_map(|h| h.segments.iter())
            .map(|[a, b]| a.distance(*b))
            .sum();
        assert!(total < 20_000.0, "dash length bounded: {total}");
        for h in &hits {
            for [a, b] in &h.segments {
                assert!(rect().expand(MARGIN + 1.0).contains(*a), "{a:?}");
                assert!(rect().expand(MARGIN + 1.0).contains(*b), "{b:?}");
            }
        }
        // Degenerate: a camera far below looking away sees nothing.
        let away = OrbitCamera {
            target: Point3::new(0.0, -1_000_000.0, 0.0),
            yaw: (90f64).to_radians(),
            pitch: 0.0,
            distance: 100.0,
            ..Default::default()
        };
        let fc = FrameCamera::new(&away, Point3::new(0.0, -1_000_000.0, 0.0), RECT);
        assert!(shapes(&doc, &fc).is_empty());
    }
}

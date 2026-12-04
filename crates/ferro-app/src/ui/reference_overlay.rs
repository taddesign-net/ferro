//! Reference overlay: reference lines and reference points (Tape and
//! Protractor results, ADR 0003 §1) have no body, so the viewport draws them
//! with the egui painter after the 3D pass, like the datum overlay. A
//! reference line is infinite: a thin dashed line clipped to the viewport.
//! A reference point is a small cross. Hovered and selected ones take the
//! accent colour; their screen shapes feed picking and window selection.

use super::viewport::{overlay_pick, OverlayHit};
use crate::app::FerroApp;
use crate::camera::FrameCamera;
use eframe::egui::{self, Pos2, Rect, Shape, Stroke};
use ferro_core::{Document, ElementBody, ElementId};
use ferro_snap::Projector;
use std::collections::HashSet;

/// Half length of the drawn piece of an infinite reference line, mm: far
/// past the 10 km model extent, so the line always leaves the viewport.
const REACH: f64 = 100_000_000.0;

/// Points a clipped line may run past the viewport edge.
const MARGIN: f32 = 32.0;

/// Half size of a reference point's cross, points.
const CROSS: f32 = 5.0;

/// One reference element on screen.
pub(crate) struct ReferenceShape {
    /// The visible line pieces (one for a line, two for a cross), points.
    pub segments: Vec<[Pos2; 2]>,
    /// What picking and window selection test.
    pub hit: OverlayHit,
    /// `true` for a reference point.
    pub point: bool,
}

/// Screen length (points) under which a reference line is drawn as a
/// cross: it runs along the view direction.
const END_ON: f32 = 1.0;

/// A cross of element `id` centred on `c`; `None` off the viewport `rect`.
/// `clipped` keeps it out of selection windows (an infinite line).
fn cross(id: ElementId, c: Pos2, rect: Rect, clipped: bool) -> Option<ReferenceShape> {
    if !rect.expand(CROSS).contains(c) {
        return None;
    }
    let (dx, dy) = (egui::vec2(CROSS, 0.0), egui::vec2(0.0, CROSS));
    let segments = vec![[c - dx, c + dx], [c - dy, c + dy]];
    let mut hit = OverlayHit::new(id, clipped);
    hit.segments.extend(segments.iter().copied());
    Some(ReferenceShape {
        segments,
        hit,
        point: true,
    })
}

/// Where reference element `id` of `doc` shows in the viewport of `fc`;
/// `None` when it is not a reference line / point or nothing of it is on
/// screen.
pub(crate) fn reference_shape(
    fc: &FrameCamera,
    doc: &Document,
    id: ElementId,
    rect: Rect,
) -> Option<ReferenceShape> {
    match &doc.get(id)?.body {
        ElementBody::ReferenceLine(l) => {
            let a = l.origin + l.direction * -REACH;
            let b = l.origin + l.direction * REACH;
            let [a, b] = fc.clip_segment(a, b, MARGIN)?;
            let seg = [Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1])];
            // Seen end-on (along the view direction) the line is a point.
            if seg[0].distance(seg[1]) < END_ON {
                return cross(id, seg[0].lerp(seg[1], 0.5), rect, true);
            }
            // An infinite line never fits in a selection window.
            let mut hit = OverlayHit::new(id, true);
            hit.segments.push(seg);
            Some(ReferenceShape {
                segments: vec![seg],
                hit,
                point: false,
            })
        }
        ElementBody::ReferencePoint(p) => {
            let q = fc.project(p.point)?;
            cross(id, Pos2::new(q[0], q[1]), rect, false)
        }
        _ => None,
    }
}

/// The reference lines and points of `doc` on screen, skipping `hidden`.
pub(crate) fn reference_shapes(
    fc: &FrameCamera,
    doc: &Document,
    hidden: &HashSet<ElementId>,
    rect: Rect,
) -> Vec<ReferenceShape> {
    doc.elements()
        .filter(|e| {
            matches!(
                e.body,
                ElementBody::ReferenceLine(_) | ElementBody::ReferencePoint(_)
            ) && !hidden.contains(&e.id)
        })
        .filter_map(|e| reference_shape(fc, doc, e.id, rect))
        .collect()
}

/// The point a UI script clicks on a reference line: the middle of its
/// visible piece, inside `rect`.
fn click_point(seg: [Pos2; 2], rect: Rect) -> Pos2 {
    let mid = seg[0].lerp(seg[1], 0.5);
    if rect.contains(mid) {
        return mid;
    }
    rect.clamp(mid)
}

impl FerroApp {
    /// Paint the reference lines and points over the 3D image in `rect`;
    /// returns their screen shapes for picking.
    pub(crate) fn reference_overlay(&self, ui: &egui::Ui, rect: Rect) -> Vec<OverlayHit> {
        let doc = self.doc();
        let fc = self.frame_camera(rect);
        let shapes = reference_shapes(&fc, doc, &self.hidden_elements(), rect);
        if shapes.is_empty() {
            return Vec::new();
        }
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let hits: Vec<OverlayHit> = shapes.iter().map(|s| s.hit.clone()).collect();
        let hovered = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|p| rect.contains(*p))
            .and_then(|p| overlay_pick(&hits, p));
        for s in &shapes {
            let e = s.hit.element;
            let stroke = if self.interaction.selection().contains(&e) {
                Stroke::new(1.6, theme.accent)
            } else if hovered == Some(e) {
                Stroke::new(1.6, theme.accent.gamma_multiply(0.7))
            } else {
                Stroke::new(1.0, theme.text_weak)
            };
            let name = doc
                .get(e)
                .and_then(|el| el.name.clone())
                .unwrap_or_else(|| e.0.to_string());
            if s.point {
                for seg in &s.segments {
                    painter.line_segment(*seg, stroke);
                }
                let c = s.segments[0][0].lerp(s.segments[0][1], 0.5);
                let at = Rect::from_center_size(c, egui::Vec2::splat(6.0));
                let kind = if s.hit.clipped { "refline" } else { "refpoint" };
                super::drawn::note(ui, &format!("datum:{kind}:{name}"), "", at);
            } else {
                for seg in &s.segments {
                    painter.extend(Shape::dashed_line(seg, stroke, 8.0, 4.0));
                }
                let at = Rect::from_center_size(
                    click_point(s.segments[0], rect),
                    egui::Vec2::splat(6.0),
                );
                super::drawn::note(ui, &format!("datum:refline:{name}"), "", at);
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::{Point3, Session};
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

    /// A reference line through (`x0`, 0) at `deg` from +X and a reference
    /// point at (`x0` + 2000, 3000).
    fn refs(x0: f64, deg: f64) -> (Document, ElementId, ElementId) {
        let mut s = Session::new(Document::new("r"), Box::new(SequentialIds::new(1)));
        let a = deg.to_radians();
        let line = run(
            &mut s,
            "create_reference_line",
            json!({"origin": {"x": x0, "y": 0.0, "z": 0.0},
                   "direction": {"x": a.cos(), "y": a.sin(), "z": 0.0}}),
        );
        let point = run(
            &mut s,
            "create_reference_point",
            json!({"point": {"x": x0 + 2000.0, "y": 3000.0, "z": 0.0}}),
        );
        (s.doc().clone(), line, point)
    }

    fn camera(x0: f64, parallel: bool) -> FrameCamera {
        let cam = OrbitCamera {
            target: Point3::new(x0, 1000.0, 0.0),
            yaw: (-60f64).to_radians(),
            distance: 20_000.0,
            parallel,
            ..Default::default()
        };
        let origin = Point3::new((x0 / 10_000.0).round() * 10_000.0, 0.0, 0.0);
        FrameCamera::new(&cam, origin, RECT)
    }

    fn hits(doc: &Document, fc: &FrameCamera, hidden: &HashSet<ElementId>) -> Vec<OverlayHit> {
        reference_shapes(fc, doc, hidden, rect())
            .into_iter()
            .map(|s| s.hit)
            .collect()
    }

    #[test]
    fn lines_and_points_are_pickable_in_both_projections_at_the_origin_and_5_km() {
        for x0 in [0.0, 5_000_000.0] {
            for deg in [0.0, 30.0, 90.0] {
                for parallel in [false, true] {
                    let (doc, line, point) = refs(x0, deg);
                    let fc = camera(x0, parallel);
                    let h = hits(&doc, &fc, &HashSet::new());
                    assert_eq!(h.len(), 2, "{x0} {deg}° {parallel}");
                    // A point on the line, 1 km along it, 3 points off.
                    let a = deg.to_radians();
                    let on = Point3::new(x0 + 1000.0 * a.cos(), 1000.0 * a.sin(), 0.0);
                    let q = fc.project(on).expect("on screen");
                    let p = Pos2::new(q[0], q[1] + 3.0);
                    assert_eq!(overlay_pick(&h, p), Some(line), "line {x0} {deg}°");
                    let q = fc
                        .project(Point3::new(x0 + 2000.0, 3000.0, 0.0))
                        .expect("on screen");
                    let p = Pos2::new(q[0] + 2.0, q[1] - 2.0);
                    assert_eq!(overlay_pick(&h, p), Some(point), "point {x0} {deg}°");
                    assert_eq!(overlay_pick(&h, Pos2::new(3.0, 797.0)), None);
                }
            }
        }
    }

    #[test]
    fn an_infinite_line_is_clipped_to_the_viewport_and_never_window_selected() {
        for (deg, parallel) in [0.0, 30.0, 45.0]
            .into_iter()
            .flat_map(|d| [(d, false), (d, true)])
        {
            let (doc, line, point) = refs(0.0, deg);
            let fc = camera(0.0, parallel);
            let h = hits(&doc, &fc, &HashSet::new());
            let l = h.iter().find(|x| x.element == line).expect("line");
            for [a, b] in &l.segments {
                assert!(rect().expand(MARGIN + 1.0).contains(*a), "{a:?}");
                assert!(rect().expand(MARGIN + 1.0).contains(*b), "{b:?}");
            }
            // It crosses the whole screen: a window around everything
            // cannot hold it, a crossing touches it.
            assert!(!l.in_selection_rect(rect(), true));
            assert!(l.in_selection_rect(rect(), false));
            let p = h.iter().find(|x| x.element == point).expect("point");
            assert!(p.in_selection_rect(rect(), true));
        }
    }

    #[test]
    fn a_line_along_the_view_direction_draws_as_a_pickable_cross() {
        for parallel in [false, true] {
            let mut s = Session::new(Document::new("r"), Box::new(SequentialIds::new(1)));
            // Vertical through the target, seen from straight above.
            let line = run(
                &mut s,
                "create_reference_line",
                json!({"origin": {"x": 1000.0, "y": 500.0, "z": 0.0},
                       "direction": {"x": 0.0, "y": 0.0, "z": 1.0}}),
            );
            let doc = s.doc().clone();
            let cam = OrbitCamera {
                target: Point3::new(1000.0, 500.0, 0.0),
                pitch: std::f64::consts::FRAC_PI_2,
                distance: 20_000.0,
                parallel,
                ..Default::default()
            };
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, RECT);
            let shapes = reference_shapes(&fc, &doc, &HashSet::new(), rect());
            let sh = shapes
                .iter()
                .find(|x| x.hit.element == line)
                .expect("shown");
            assert!(sh.point, "a cross, parallel = {parallel}");
            assert_eq!(sh.segments.len(), 2);
            let q = fc
                .project(Point3::new(1000.0, 500.0, 0.0))
                .expect("on screen");
            let c = Pos2::new(q[0], q[1]);
            let hits: Vec<OverlayHit> = shapes.iter().map(|x| x.hit.clone()).collect();
            assert_eq!(overlay_pick(&hits, c + egui::vec2(2.0, 2.0)), Some(line));
            // Still an infinite line: never inside a selection window.
            assert!(!sh.hit.in_selection_rect(rect(), true));
            assert!(sh.hit.in_selection_rect(rect(), false));
        }
    }

    #[test]
    fn hidden_references_and_off_screen_points_are_not_drawn() {
        let (doc, line, point) = refs(0.0, 0.0);
        let fc = camera(0.0, false);
        let hidden: HashSet<ElementId> = [line].into_iter().collect();
        let h = hits(&doc, &fc, &hidden);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].element, point);
        // Degenerate: a camera looking away sees neither.
        let away = OrbitCamera {
            target: Point3::new(0.0, -1_000_000.0, 0.0),
            yaw: (90f64).to_radians(),
            pitch: 0.0,
            distance: 100.0,
            ..Default::default()
        };
        let fc = FrameCamera::new(&away, Point3::new(0.0, -1_000_000.0, 0.0), RECT);
        let shown: Vec<ElementId> = hits(&doc, &fc, &HashSet::new())
            .iter()
            .map(|x| x.element)
            .collect();
        assert!(!shown.contains(&point), "{shown:?}");
    }

    #[test]
    fn zoomed_close_along_the_line_it_stays_one_bounded_segment() {
        let (doc, line, _) = refs(0.0, 30.0);
        let cam = OrbitCamera {
            target: Point3::new(1500.0 * 0.866, 1500.0 * 0.5, 0.0),
            yaw: (-150f64).to_radians(),
            pitch: 0.05,
            distance: 60.0,
            ..Default::default()
        };
        let fc = FrameCamera::new(&cam, Point3::ORIGIN, RECT);
        let h = hits(&doc, &fc, &HashSet::new());
        if let Some(l) = h.iter().find(|x| x.element == line) {
            assert_eq!(l.segments.len(), 1);
            let [a, b] = l.segments[0];
            assert!(a.distance(b) < 3000.0, "{a:?} {b:?}");
        }
    }
}

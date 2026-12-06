//! Annotation overlay (ADR 0016 §8, wave 1): text notes, dimensions and
//! tags drawn with the egui painter after the 3D pass and before edit
//! handles, always on top. Paper-basis sizes (text, arrowheads, ticks, tag
//! frames) are paper mm × the view's scale in parallel views (plan,
//! section, parallel 3D) and a constant screen size in perspective (1 paper
//! mm = 1 mm on screen at 100 % UI scale; ADR 0021 §3); model text scales
//! with the camera. `plane` facing `model` text is scene text, painted on
//! its plane in the 3D pass (viewport `scene_text`); `plane` facing paper
//! text is rotated to its projected baseline.
//!
//! The bundled Noto Sans faces (regular, bold, italic, bold italic; SIL Open
//! Font License, `assets/fonts/OFL.txt`) are registered on first use. Every
//! font name falls back to them.

use super::datum_overlay::screen_runs;
use super::viewport::OverlayHit;
use crate::app::FerroApp;
use crate::camera::FrameCamera;
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Shape, Stroke, Vec2};
use ferro_core::model::annotation_tag::TagFrame;
use ferro_core::model::text_note::{
    Arrowhead, HorizontalAlign, TextFacing, TextSizeBasis, VerticalAlign,
};
use ferro_core::model::{Document, Element, ElementBody};
use ferro_core::{Point3, Vec3};
use ferro_scene::annotation::{annotation_records, AnnotationRecord, AnnotationText};
use ferro_snap::Projector;

/// Screen points per paper millimetre at 100 % UI scale (96 dpi).
pub(crate) const POINTS_PER_MM: f32 = 96.0 / 25.4;

const FACES: [(&str, &[u8]); 4] = [
    (
        "ferro-annotation-regular",
        include_bytes!("../../assets/fonts/NotoSans-Regular.ttf"),
    ),
    (
        "ferro-annotation-bold",
        include_bytes!("../../assets/fonts/NotoSans-Bold.ttf"),
    ),
    (
        "ferro-annotation-italic",
        include_bytes!("../../assets/fonts/NotoSans-Italic.ttf"),
    ),
    (
        "ferro-annotation-bold-italic",
        include_bytes!("../../assets/fonts/NotoSans-BoldItalic.ttf"),
    ),
];

/// Register the bundled faces, each as its own font family (once per
/// context).
pub(crate) fn install_fonts(ctx: &egui::Context) {
    let flag = egui::Id::unique("ferro-annotation-fonts");
    if ctx.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false) {
        return;
    }
    for (name, bytes) in FACES {
        ctx.add_font(egui::epaint::text::FontInsert::new(
            name,
            egui::FontData::from_static(bytes),
            vec![egui::epaint::text::InsertFontFamily {
                family: FontFamily::Name(name.into()),
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    }
    ctx.data_mut(|d| d.insert_temp(flag, true));
}

/// The family of the bundled face for bold / italic.
pub(crate) fn face(bold: bool, italic: bool) -> FontFamily {
    let i = usize::from(bold) + 2 * usize::from(italic);
    let name = ["regular", "bold", "italic", "bold-italic"][i];
    FontFamily::Name(format!("ferro-annotation-{name}").into())
}

/// Screen length (points) of `mm` model millimetres at `anchor` along
/// `right` (a unit vector across the screen).
fn projected(fc: &FrameCamera, mm: f64, anchor: Point3, right: Vec3) -> Option<f32> {
    let a = fc.project(anchor)?;
    let b = fc.project(anchor + right * mm)?;
    Some(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())
}

/// Screen points per paper mm at `anchor`: [`POINTS_PER_MM`] without a
/// `paper` scale (perspective), else that many model mm projected.
fn paper_points(fc: &FrameCamera, paper: Option<f64>, anchor: Point3, right: Vec3) -> Option<f32> {
    match paper {
        None => Some(POINTS_PER_MM),
        Some(n) => projected(fc, n, anchor, right),
    }
}

/// Screen size (points) of a text `height` mm at `anchor`: paper mm ×
/// [`paper_points`] for paper, projected for model.
fn screen_height(
    fc: &FrameCamera,
    basis: TextSizeBasis,
    height: f64,
    anchor: Point3,
    right: Vec3,
    paper: Option<f64>,
) -> Option<f32> {
    match basis {
        TextSizeBasis::Paper => Some(height as f32 * paper_points(fc, paper, anchor, right)?),
        TextSizeBasis::Model => projected(fc, height, anchor, right),
    }
}

fn pos(p: [f32; 2]) -> Pos2 {
    Pos2::new(p[0], p[1])
}

/// Angle (radians, screen) of a plane text's baseline, kept readable
/// (between -90° and 90°); 0 for camera facing.
fn baseline_angle(fc: &FrameCamera, facing: TextFacing, anchor: Point3) -> f32 {
    let TextFacing::Plane { x_dir, .. } = facing else {
        return 0.0;
    };
    let (Some(a), Some(b)) = (fc.project(anchor), fc.project(anchor + x_dir * 100.0)) else {
        return 0.0;
    };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    if dx.abs() < 1e-3 && dy.abs() < 1e-3 {
        return 0.0;
    }
    let mut ang = dy.atan2(dx);
    if ang > std::f32::consts::FRAC_PI_2 {
        ang -= std::f32::consts::PI;
    } else if ang < -std::f32::consts::FRAC_PI_2 {
        ang += std::f32::consts::PI;
    }
    ang
}

fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c - v.y * s, v.x * s + v.y * c)
}

/// Draw one text block; returns its screen rectangle (unrotated frame).
#[allow(clippy::too_many_arguments)]
fn draw_text(
    painter: &egui::Painter,
    fc: &FrameCamera,
    r: &AnnotationRecord,
    t: &AnnotationText,
    size: f32,
    angle: f32,
    color: Color32,
) -> Option<Rect> {
    let anchor = pos(fc.project(t.anchor)?);
    let family = face(r.format.bold, r.format.italic);
    let mut job = egui::text::LayoutJob::default();
    let underline = if r.format.underline {
        Stroke::new((size / 14.0).max(1.0), color)
    } else {
        Stroke::NONE
    };
    let fmt = egui::TextFormat {
        font_id: FontId::new(size, family),
        color,
        underline,
        ..Default::default()
    };
    job.append(&t.lines.join("\n"), 0.0, fmt);
    if let Some(w) = r.width {
        let scale = size / r.height.max(1e-6) as f32;
        job.wrap.max_width = (w as f32 * scale).max(size);
    }
    job.halign = match t.align.horizontal {
        HorizontalAlign::Left => egui::Align::LEFT,
        HorizontalAlign::Center => egui::Align::Center,
        HorizontalAlign::Right => egui::Align::RIGHT,
    };
    let galley = painter.layout_job(job);
    let sz = galley.size();
    let dx = match t.align.horizontal {
        HorizontalAlign::Left => 0.0,
        HorizontalAlign::Center => sz.x * 0.5,
        HorizontalAlign::Right => sz.x,
    };
    let dy = match t.align.vertical {
        VerticalAlign::Top => 0.0,
        VerticalAlign::Middle => sz.y * 0.5,
        VerticalAlign::Bottom => sz.y,
    };
    // Center / right alignment lays rows out around x = 0.
    let row_shift = match t.align.horizontal {
        HorizontalAlign::Left => 0.0,
        HorizontalAlign::Center => sz.x * 0.5,
        HorizontalAlign::Right => sz.x,
    };
    let offset = Vec2::new(row_shift - dx, -dy);
    let origin = anchor + rotate(offset, angle);
    let shape = egui::epaint::TextShape::new(origin, galley, color).with_angle(angle);
    painter.add(shape);
    Some(Rect::from_min_size(anchor + Vec2::new(-dx, -dy), sz))
}

/// Draw a dimension mark; `k` scales its paper size (1 at screen size).
fn draw_mark(
    painter: &egui::Painter,
    fc: &FrameCamera,
    at: Point3,
    dir: Vec3,
    kind: Arrowhead,
    stroke: Stroke,
    k: f32,
) {
    let Some(p) = fc.project(at) else {
        return;
    };
    let back = fc.project(at - dir);
    let d = match back {
        Some(b) => Vec2::new(p[0] - b[0], p[1] - b[1]),
        None => Vec2::X,
    };
    let d = if d.length() > 1e-3 {
        d.normalized()
    } else {
        Vec2::X
    };
    let p = pos(p);
    let n = Vec2::new(-d.y, d.x);
    match kind {
        Arrowhead::Arrow => {
            let a = p - d * (9.0 * k) + n * (3.5 * k);
            let b = p - d * (9.0 * k) - n * (3.5 * k);
            painter.add(Shape::convex_polygon(
                vec![p, a, b],
                stroke.color,
                Stroke::NONE,
            ));
        }
        Arrowhead::Tick => {
            let t = rotate(d, std::f32::consts::FRAC_PI_4) * (5.0 * k);
            painter.line_segment(
                [p - t, p + t],
                Stroke::new(stroke.width * 1.6, stroke.color),
            );
        }
        Arrowhead::Dot => {
            painter.circle_filled(p, 2.5 * k, stroke.color);
        }
        Arrowhead::Omitted => {}
    }
}

/// Draw a tag frame round `r`; `k` scales its paper margin.
fn draw_frame(painter: &egui::Painter, frame: TagFrame, r: Rect, stroke: Stroke, k: f32) {
    let r = r.expand(3.0 * k);
    match frame {
        TagFrame::None => {}
        TagFrame::Box => {
            painter.rect_stroke(r, 0.0, stroke, egui::StrokeKind::Outside);
        }
        TagFrame::Circle => {
            painter.circle_stroke(r.center(), r.width().max(r.height()) * 0.5, stroke);
        }
        TagFrame::Ellipse => {
            painter.add(Shape::ellipse_stroke(r.center(), r.size() * 0.6, stroke));
        }
    }
}

impl FerroApp {
    /// Paint the annotation of the active view (and model annotation) over
    /// the 3D image in `rect`; returns their screen shapes for picking.
    pub(crate) fn annotation_overlay(&self, ui: &egui::Ui, rect: Rect) -> Vec<OverlayHit> {
        install_fonts(ui.ctx());
        let doc = self.doc();
        let records = annotation_records(doc);
        let mut hits = Vec::new();
        if records.is_empty() {
            return hits;
        }
        let fc = self.frame_camera(rect);
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let hidden = self.hidden_elements();
        let view = self.active_view();
        let yaw = self.camera.yaw;
        let right = Vec3::new(-yaw.sin(), yaw.cos(), 0.0);
        let view_scale = view
            .and_then(|v| doc.get(v))
            .and_then(|e| e.as_view())
            .map(|v| v.scale);
        let paper = ferro_scene::annotation::paper_scale(view_scale, self.camera.parallel);
        // Paper size relative to the screen size at an anchor.
        let k = |at: Point3| paper_points(&fc, paper, at, right).map_or(1.0, |p| p / POINTS_PER_MM);
        for r in &records {
            if hidden.contains(&r.element) || r.view.is_some_and(|v| Some(v) != view) {
                continue;
            }
            let color = if self.interaction.selection().contains(&r.element) {
                theme.primary
            } else {
                theme.text
            };
            let stroke = Stroke::new(1.2, color);
            let mut hit = OverlayHit::new(r.element, false);
            for pl in &r.polylines {
                let (runs, clipped) = screen_runs(&fc, pl);
                hit.clipped |= clipped;
                for run in runs {
                    hit.segments.extend(run.windows(2).map(|w| [w[0], w[1]]));
                    painter.add(Shape::line(run, stroke));
                }
            }
            for m in &r.marks {
                draw_mark(&painter, &fc, m.at, m.dir, m.kind, stroke, k(m.at));
            }
            for t in &r.texts {
                // Drawn on its plane in the 3D pass (viewport `scene_text`).
                if ferro_scene::annotation::is_scene_text(r) {
                    continue;
                }
                let Some(size) = screen_height(&fc, r.basis, r.height, t.anchor, right, paper)
                else {
                    continue;
                };
                // Too small to read or absurdly large: not drawn.
                if !(2.0..=2000.0).contains(&size) {
                    continue;
                }
                let angle = baseline_angle(&fc, r.facing, t.anchor);
                if let Some(bb) = draw_text(&painter, &fc, r, t, size, angle, color) {
                    if self.text_edit.as_ref().is_some_and(|e| e.note == r.element) {
                        let placed = super::text_edit::TextPlacement {
                            rect: bb,
                            size,
                            align: match t.align.horizontal {
                                HorizontalAlign::Left => egui::Align::LEFT,
                                HorizontalAlign::Center => egui::Align::Center,
                                HorizontalAlign::Right => egui::Align::RIGHT,
                            },
                            bold: r.format.bold,
                            italic: r.format.italic,
                        };
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(super::text_edit::placement_id(), (r.element, placed))
                        });
                    }
                    draw_frame(&painter, r.frame, bb, stroke, k(t.anchor));
                    hit.rects.push(bb);
                    let first = t.lines.first().map_or("", String::as_str);
                    super::drawn::note(ui, &format!("annotation:{first}"), "", bb);
                }
            }
            if !hit.is_empty() {
                hits.push(hit);
            }
        }
        hits
    }
}

/// Read-only Properties rows of an annotation element: the shown text,
/// measured values, label, size.
pub(crate) fn property_rows(ui: &mut egui::Ui, doc: &Document, e: &Element) {
    let Some(r) = ferro_scene::annotation::annotation_record(doc, e) else {
        return;
    };
    // A text note's Text is the grid's editable row.
    if !matches!(e.body, ElementBody::TextNote(_)) {
        let shown: Vec<String> = r.texts.iter().map(|t| t.lines.join(" / ")).collect();
        let what = match &e.body {
            ElementBody::Dimension(_) => "Value",
            ElementBody::AnnotationTag(_) => "Label",
            _ => "Text",
        };
        ui.label(what);
        ui.label(shown.join(", "));
        ui.end_row();
    }
    ui.label("Height");
    let basis = match r.basis {
        TextSizeBasis::Paper => "paper",
        TextSizeBasis::Model => "model",
    };
    ui.label(format!("{} mm ({basis})", r.height));
    ui.end_row();
    let mut style = Vec::new();
    for (on, s) in [
        (r.format.bold, "bold"),
        (r.format.italic, "italic"),
        (r.format.underline, "underline"),
    ] {
        if on {
            style.push(s);
        }
    }
    ui.label("Format");
    ui.label(if style.is_empty() {
        "regular".to_string()
    } else {
        style.join(", ")
    });
    ui.end_row();
    ui.label("Scope");
    ui.label(match r.view {
        Some(v) => doc.get(v).map_or_else(|| v.to_string(), |v| v.label()),
        None => "model".into(),
    });
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_bundled_and_named_per_style() {
        for (_, bytes) in FACES {
            assert!(bytes.len() > 100_000, "a real font file");
            assert_eq!(&bytes[..4], &[0, 1, 0, 0], "TrueType");
        }
        assert_eq!(
            face(true, true),
            FontFamily::Name("ferro-annotation-bold-italic".into())
        );
        assert_eq!(
            face(false, false),
            FontFamily::Name("ferro-annotation-regular".into())
        );
    }

    #[test]
    fn paper_text_keeps_its_screen_size_while_zooming() {
        let mut cam = crate::camera::OrbitCamera::default();
        let anchor = Point3::new(2000.0, 2000.0, 0.0);
        let size = |cam: &crate::camera::OrbitCamera, basis| {
            let fc = FrameCamera::new(cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
            screen_height(&fc, basis, 250.0, anchor, Vec3::X, None).expect("visible")
        };
        let paper = size(&cam, TextSizeBasis::Paper);
        let model = size(&cam, TextSizeBasis::Model);
        cam.zoom(2.0, None);
        let zoomed = size(&cam, TextSizeBasis::Paper);
        assert!(
            (zoomed - paper).abs() < 1e-4,
            "paper: constant, {zoomed} vs {paper}"
        );
        assert!(
            size(&cam, TextSizeBasis::Model) > model * 1.5,
            "model: grows"
        );
        assert!((paper - 250.0 * POINTS_PER_MM).abs() < 1e-3);
    }

    #[test]
    fn fonts_install_once_and_lay_out_vietnamese() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        install_fonts(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let g = ui.painter().layout_no_wrap(
                "Tầng một ĐƯỜNG".into(),
                FontId::new(14.0, face(true, false)),
                Color32::BLACK,
            );
            assert!(g.size().x > 50.0);
        });
        out.textures_delta.set.clear();
        out.textures_delta.free.clear();
    }

    fn record(lines: &[&str], bold: bool, italic: bool) -> AnnotationRecord {
        AnnotationRecord {
            element: ferro_core::ElementId(7),
            category: ferro_core::model::Category::TextNotes,
            view: None,
            facing: TextFacing::Camera,
            texts: vec![AnnotationText {
                anchor: Point3::new(2000.0, 2000.0, 0.0),
                align: Default::default(),
                lines: lines.iter().map(|l| l.to_string()).collect(),
            }],
            format: ferro_core::model::text_note::TextFormat {
                bold,
                italic,
                underline: true,
                case: Default::default(),
            },
            height: 3.5,
            basis: TextSizeBasis::Paper,
            width: None,
            font: "Arial".into(),
            polylines: Vec::new(),
            marks: Vec::new(),
            frame: TagFrame::None,
        }
    }

    /// The screen box of each record's text, laid out in a headless frame.
    fn boxes(fc: &FrameCamera, records: &[AnnotationRecord]) -> Vec<Rect> {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let mut out_rects = Vec::new();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            for r in records {
                let size = r.height as f32 * POINTS_PER_MM;
                let bb = draw_text(ui.painter(), fc, r, &r.texts[0], size, 0.0, Color32::BLACK);
                out_rects.push(bb.expect("drawn"));
            }
        });
        out.textures_delta.set.clear();
        out.textures_delta.free.clear();
        out_rects
    }

    #[test]
    fn annotation_text_boxes_are_picked_and_empty_text_draws_nothing_wide() {
        let cam = crate::camera::OrbitCamera::default();
        let fc = FrameCamera::new(&cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
        let regular = record(&["Level one"], false, false);
        let bold = record(&["Level one"], true, false);
        let empty = record(&[""], false, false);
        let b = boxes(&fc, &[regular, bold, empty]);
        // Bold is wider than regular: the bold face is the one laid out.
        assert!(b[1].width() > b[0].width() + 1.0, "{b:?}");
        let mut hit = OverlayHit::new(ferro_core::ElementId(7), false);
        hit.rects.push(b[0]);
        let hits = [hit];
        assert_eq!(
            crate::ui::viewport::overlay_pick(&hits, b[0].center()),
            Some(ferro_core::ElementId(7))
        );
        assert_eq!(
            crate::ui::viewport::overlay_pick(&hits, b[0].right_bottom() + Vec2::splat(20.0)),
            None
        );
        // Degenerate: empty text has no width to pick.
        assert!(b[2].width() < 1.0, "{:?}", b[2]);
    }

    #[test]
    fn model_text_keeps_its_size_5_km_from_the_origin() {
        let size_at = |x0: f64| {
            let cam = crate::camera::OrbitCamera {
                target: Point3::new(x0 + 2000.0, 2000.0, 0.0),
                ..Default::default()
            };
            let origin = Point3::new((x0 / 10_000.0).round() * 10_000.0, 0.0, 0.0);
            let fc = FrameCamera::new(&cam, origin, [0.0, 0.0, 800.0, 600.0]);
            let anchor = Point3::new(x0 + 2000.0, 2000.0, 0.0);
            let model = screen_height(&fc, TextSizeBasis::Model, 250.0, anchor, Vec3::X, None);
            let paper = screen_height(&fc, TextSizeBasis::Paper, 2.5, anchor, Vec3::X, None);
            (model.expect("model"), paper.expect("paper"))
        };
        let (m0, p0) = size_at(0.0);
        let (m5, p5) = size_at(5_000_000.0);
        assert!((m0 - m5).abs() / m0 < 1e-3, "{m0} vs {m5}");
        assert!((p0 - p5).abs() < 1e-4, "{p0} vs {p5}");
    }

    #[test]
    fn view_scale_draws_paper_text_at_paper_times_scale_in_parallel_views() {
        use ferro_scene::annotation::paper_scale;
        let anchor = Point3::new(2000.0, 2000.0, 0.0);
        let at = |parallel: bool, distance: f64, scale: u32| {
            let cam = crate::camera::OrbitCamera {
                target: anchor,
                distance,
                parallel,
                ..Default::default()
            };
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
            let paper = paper_scale(Some(scale), parallel);
            let text = screen_height(&fc, TextSizeBasis::Paper, 2.5, anchor, Vec3::X, paper);
            let model = |mm| screen_height(&fc, TextSizeBasis::Model, mm, anchor, Vec3::X, None);
            (
                text.expect("text"),
                model(250.0).expect("250"),
                model(125.0).expect("125"),
            )
        };
        // Plan-like parallel view at 1 : 100: 2.5 paper mm is 250 model mm.
        let (t, m250, _) = at(true, 20_000.0, 100);
        assert!((t - m250).abs() / m250 < 1e-4, "{t} vs {m250}");
        // At 1 : 50 the same text is 125 model mm.
        let (t, _, m125) = at(true, 20_000.0, 50);
        assert!((t - m125).abs() / m125 < 1e-4, "{t} vs {m125}");
        // It zooms with the model in a parallel view.
        let (near, _, _) = at(true, 10_000.0, 100);
        let (far, _, _) = at(true, 40_000.0, 100);
        assert!(near > far * 3.0, "{near} vs {far}");
        // Perspective keeps the screen size whatever the scale or zoom.
        let (p1, _, _) = at(false, 10_000.0, 100);
        let (p2, _, _) = at(false, 40_000.0, 50);
        assert!((p1 - p2).abs() < 1e-4, "{p1} vs {p2}");
        assert!((p1 - 2.5 * POINTS_PER_MM).abs() < 1e-4);
    }
}

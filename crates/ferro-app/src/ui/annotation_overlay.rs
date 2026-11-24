//! Annotation overlay (ADR 0016 §8, wave 1): text notes, dimensions and
//! tags drawn with the egui painter after the 3D pass and before edit
//! handles, always on top. Paper text keeps a constant screen size (1 paper
//! mm = 1 mm on screen at 100 % UI scale); model text scales with the
//! camera; `plane` facing text is rotated to its projected baseline.
//!
//! The bundled Noto Sans faces (regular, bold, italic, bold italic; SIL Open
//! Font License, `assets/fonts/OFL.txt`) are registered on first use. Every
//! font name falls back to them.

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

/// Screen size (points) of a text `height` mm at `anchor`: constant for
/// paper, projected for model (`right` is a unit vector across the screen).
fn screen_height(
    fc: &FrameCamera,
    basis: TextSizeBasis,
    height: f64,
    anchor: Point3,
    right: Vec3,
) -> Option<f32> {
    match basis {
        TextSizeBasis::Paper => Some(height as f32 * POINTS_PER_MM),
        TextSizeBasis::Model => {
            let a = fc.project(anchor)?;
            let b = fc.project(anchor + right * height)?;
            Some(((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt())
        }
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

fn draw_mark(
    painter: &egui::Painter,
    fc: &FrameCamera,
    at: Point3,
    dir: Vec3,
    kind: Arrowhead,
    stroke: Stroke,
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
            let a = p - d * 9.0 + n * 3.5;
            let b = p - d * 9.0 - n * 3.5;
            painter.add(Shape::convex_polygon(
                vec![p, a, b],
                stroke.color,
                Stroke::NONE,
            ));
        }
        Arrowhead::Tick => {
            let t = rotate(d, std::f32::consts::FRAC_PI_4) * 5.0;
            painter.line_segment(
                [p - t, p + t],
                Stroke::new(stroke.width * 1.6, stroke.color),
            );
        }
        Arrowhead::Dot => {
            painter.circle_filled(p, 2.5, stroke.color);
        }
        Arrowhead::Omitted => {}
    }
}

fn draw_frame(painter: &egui::Painter, frame: TagFrame, r: Rect, stroke: Stroke) {
    let r = r.expand(3.0);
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
    /// the 3D image in `rect`.
    pub(crate) fn annotation_overlay(&self, ui: &egui::Ui, rect: Rect) {
        install_fonts(ui.ctx());
        let doc = self.doc();
        let records = annotation_records(doc);
        if records.is_empty() {
            return;
        }
        let fc = self.frame_camera(rect);
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let hidden = self.hidden_elements();
        let view = self.active_view();
        let yaw = self.camera.yaw;
        let right = Vec3::new(-yaw.sin(), yaw.cos(), 0.0);
        for r in &records {
            if hidden.contains(&r.element) || r.view.is_some_and(|v| Some(v) != view) {
                continue;
            }
            let color = if self.selection.contains(&r.element) {
                theme.primary
            } else {
                theme.text
            };
            let stroke = Stroke::new(1.2, color);
            for pl in &r.polylines {
                let pts: Vec<Pos2> = pl.iter().filter_map(|p| fc.project(*p)).map(pos).collect();
                if pts.len() == pl.len() && pts.len() >= 2 {
                    painter.add(Shape::line(pts, stroke));
                }
            }
            for m in &r.marks {
                draw_mark(&painter, &fc, m.at, m.dir, m.kind, stroke);
            }
            for t in &r.texts {
                let Some(size) = screen_height(&fc, r.basis, r.height, t.anchor, right) else {
                    continue;
                };
                // Too small to read or absurdly large: not drawn.
                if !(2.0..=2000.0).contains(&size) {
                    continue;
                }
                let angle = baseline_angle(&fc, r.facing, t.anchor);
                if let Some(bb) = draw_text(&painter, &fc, r, t, size, angle, color) {
                    draw_frame(&painter, r.frame, bb, stroke);
                }
            }
        }
    }
}

/// Read-only Properties rows of an annotation element: the shown text,
/// measured values, label, size.
pub(crate) fn property_rows(ui: &mut egui::Ui, doc: &Document, e: &Element) {
    let Some(r) = ferro_scene::annotation::annotation_record(doc, e) else {
        return;
    };
    let shown: Vec<String> = r.texts.iter().map(|t| t.lines.join(" / ")).collect();
    let what = match &e.body {
        ElementBody::Dimension(_) => "Value",
        ElementBody::AnnotationTag(_) => "Label",
        _ => "Text",
    };
    ui.label(what);
    ui.label(shown.join(", "));
    ui.end_row();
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
            screen_height(&fc, basis, 250.0, anchor, Vec3::X).expect("visible")
        };
        let paper = size(&cam, TextSizeBasis::Paper);
        let model = size(&cam, TextSizeBasis::Model);
        cam.zoom(2.0, None);
        assert_eq!(size(&cam, TextSizeBasis::Paper), paper, "paper: constant");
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
}

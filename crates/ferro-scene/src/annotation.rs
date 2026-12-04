//! Annotation draw records (ADR 0016 §8): what a renderer needs to draw a
//! text note, a dimension or an annotation tag. Pure data: the shown string
//! (after `display_text`), format, height and basis, anchors and model-space
//! polylines. No GPU or font types; the app measures and draws the text.

use ferro_core::model::annotation_tag::{annotation_tag_type, tag_anchor, tag_label, TagFrame};
use ferro_core::model::dimension::{Dimension, DimensionKind};
use ferro_core::model::text_note::{
    display_text, text_note_type, Arrowhead, TextAlign, TextFacing, TextFormat, TextSizeBasis,
    VerticalAlign, DEFAULT_FONT,
};
use ferro_core::model::{AnnotationScope, Category, Document, Element, ElementBody, ElementId};
use ferro_core::{Point3, Vec3};

/// One block of text to draw: its anchor and lines (as shown).
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationText {
    /// Anchor point, model mm.
    pub anchor: Point3,
    /// Which point of the text box is at the anchor.
    pub align: TextAlign,
    /// Shown lines (case applied), top to bottom.
    pub lines: Vec<String>,
}

/// An end mark (arrowhead, tick, dot) at `at`, pointing along `dir`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationMark {
    pub at: Point3,
    pub dir: Vec3,
    pub kind: Arrowhead,
}

/// What to draw for one annotation element. Derived data, never saved.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnotationRecord {
    pub element: ElementId,
    pub category: Category,
    /// The owner view of view annotation; `None` = shown in every view.
    pub view: Option<ElementId>,
    pub facing: TextFacing,
    pub texts: Vec<AnnotationText>,
    /// Bold, italic, underline and case, overrides applied.
    pub format: TextFormat,
    /// Text height, mm (paper or model as `basis`).
    pub height: f64,
    pub basis: TextSizeBasis,
    /// Wrap width, mm in the same basis; `None` = no wrap.
    pub width: Option<f64>,
    /// Font name (the app falls back to its bundled font).
    pub font: String,
    /// Leaders, dimension and witness lines, model mm.
    pub polylines: Vec<Vec<Point3>>,
    pub marks: Vec<AnnotationMark>,
    /// Frame around the text (tags).
    pub frame: TagFrame,
}

/// Records of every annotation element of `doc`, ordered by id.
pub fn annotation_records(doc: &Document) -> Vec<AnnotationRecord> {
    doc.elements()
        .filter_map(|e| annotation_record(doc, e))
        .collect()
}

fn lines(s: &str) -> Vec<String> {
    s.split('\n').map(str::to_string).collect()
}

fn record(
    e: &Element,
    scope: AnnotationScope,
    facing: TextFacing,
    format: TextFormat,
    height: f64,
    basis: TextSizeBasis,
    font: String,
) -> AnnotationRecord {
    AnnotationRecord {
        element: e.id,
        category: e.category,
        view: scope.view(),
        facing,
        texts: Vec::new(),
        format,
        height,
        basis,
        width: None,
        font,
        polylines: Vec::new(),
        marks: Vec::new(),
        frame: TagFrame::None,
    }
}

fn leader_mark(points: &[Point3], kind: Arrowhead) -> Option<AnnotationMark> {
    let n = points.len();
    if n < 2 {
        return None;
    }
    Some(AnnotationMark {
        at: points[n - 1],
        dir: points[n - 1] - points[n - 2],
        kind,
    })
}

/// The record of one element, or `None` when it is not annotation.
pub fn annotation_record(doc: &Document, e: &Element) -> Option<AnnotationRecord> {
    match &e.body {
        ElementBody::TextNote(t) => {
            let ty = text_note_type(doc, e);
            let format = t.format.resolve(&ty.map(|x| x.format).unwrap_or_default());
            let basis = ty.map_or(t.scope.default_basis(), |x| x.size_basis);
            let height = t.height.or(ty.map(|x| x.height)).map_or(2.5, |h| h.mm());
            let font = ty.map_or(DEFAULT_FONT.to_string(), |x| x.font.clone());
            let arrow = ty.map_or(Arrowhead::Arrow, |x| x.leader_arrowhead);
            let mut r = record(e, t.scope, t.facing, format, height, basis, font);
            r.width = t.width.map(|w| w.mm());
            r.texts.push(AnnotationText {
                anchor: t.origin,
                align: t.align,
                lines: lines(&display_text(&t.content, format.case)),
            });
            for l in &t.leaders {
                let mut pl = vec![t.origin];
                pl.extend(l.elbow);
                pl.push(l.end);
                r.marks.extend(leader_mark(&pl, arrow));
                r.polylines.push(pl);
            }
            Some(r)
        }
        ElementBody::Dimension(d) => Some(dimension_record(doc, e, d)),
        ElementBody::AnnotationTag(t) => {
            let ty = annotation_tag_type(doc, e);
            let format = t.format.resolve(&ty.map(|x| x.format).unwrap_or_default());
            let basis = ty.map_or(t.scope.default_basis(), |x| x.size_basis);
            let height = t.height.or(ty.map(|x| x.height)).map_or(2.5, |h| h.mm());
            let font = ty.map_or(DEFAULT_FONT.to_string(), |x| x.font.clone());
            let mut r = record(e, t.scope, t.facing, format, height, basis, font);
            r.frame = ty.map_or(TagFrame::None, |x| x.frame);
            r.texts.push(AnnotationText {
                anchor: t.head,
                align: TextAlign {
                    horizontal: ferro_core::model::text_note::HorizontalAlign::Center,
                    vertical: VerticalAlign::Middle,
                },
                lines: lines(&display_text(&tag_label(doc, e), format.case)),
            });
            if t.leader {
                let end = t
                    .end
                    .or_else(|| doc.get(t.tagged).and_then(tag_anchor))
                    .unwrap_or(t.head);
                let mut pl = vec![t.head];
                pl.extend(t.elbow);
                pl.push(end);
                if end.distance_to(t.head) > 0.0 {
                    r.marks.extend(leader_mark(&pl, Arrowhead::Arrow));
                    r.polylines.push(pl);
                }
            }
            Some(r)
        }
        _ => None,
    }
}

fn dimension_record(doc: &Document, e: &Element, d: &Dimension) -> AnnotationRecord {
    let ty = match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::DimensionType(t)) => Some(t),
        _ => None,
    };
    let format = d.format.resolve(&ty.map(|x| x.format).unwrap_or_default());
    let basis = ty.map_or(d.scope.default_basis(), |x| x.size_basis);
    let height = d.height.or(ty.map(|x| x.height)).map_or(2.5, |h| h.mm());
    let font = ty.map_or(DEFAULT_FONT.to_string(), |x| x.font.clone());
    let tick = ty.map_or(Arrowhead::Tick, |x| x.tick_mark);
    let n = d.unit_normal().unwrap_or(Vec3::Z);
    // Text lies in the dimension plane along the dimension line.
    let mut r = record(e, d.scope, TextFacing::Camera, format, height, basis, font);
    let pts = d.points();
    let above = TextAlign {
        horizontal: ferro_core::model::text_note::HorizontalAlign::Center,
        vertical: VerticalAlign::Bottom,
    };
    match d.kind {
        DimensionKind::Angular if pts.len() == 3 => {
            let (c, a, b) = (pts[0], pts[1] - pts[0], pts[2] - pts[0]);
            let radius = if d.offset.mm() > 0.0 {
                d.offset.mm()
            } else {
                0.5 * a.length().min(b.length())
            };
            let (Some(ua), Some(angle)) = (a.normalize(), a.angle_to(b)) else {
                return r;
            };
            let ua = ua.as_vec();
            let perp = n.cross(ua);
            let perp = if perp.dot(b) < 0.0 { -perp } else { perp };
            let arc: Vec<Point3> = (0..=24)
                .map(|i| {
                    let t = angle * i as f64 / 24.0;
                    c + (ua * t.cos() + perp * t.sin()) * radius
                })
                .collect();
            let mid = arc[12];
            r.marks.extend(leader_mark(
                &arc[..2].iter().rev().copied().collect::<Vec<_>>(),
                tick,
            ));
            r.marks.extend(leader_mark(&arc[23..], tick));
            r.polylines.push(arc);
            r.texts.push(AnnotationText {
                anchor: mid,
                align: above,
                lines: vec![d.label(doc, 0)],
            });
        }
        _ => {
            let segs = d.segments();
            if let Some(x) = segs.first().and_then(|s| (s[1] - s[0]).normalize()) {
                let x_dir = x.as_vec();
                r.facing = TextFacing::Plane {
                    x_dir,
                    up: n.cross(x_dir),
                };
            }
            for (i, s) in segs.iter().enumerate() {
                let dir = s[1] - s[0];
                r.polylines.push(vec![s[0], s[1]]);
                r.marks.push(AnnotationMark {
                    at: s[0],
                    dir: -dir,
                    kind: tick,
                });
                r.marks.push(AnnotationMark {
                    at: s[1],
                    dir,
                    kind: tick,
                });
                r.texts.push(AnnotationText {
                    anchor: Point3::midpoint(s[0], s[1]),
                    align: above,
                    lines: vec![d.label(doc, i)],
                });
            }
            for (p, s) in pts
                .iter()
                .zip(segs.iter().map(|s| s[0]).chain(segs.last().map(|s| s[1])))
            {
                if p.distance_to(s) > 0.0 {
                    r.polylines.push(vec![*p, s]);
                }
            }
        }
    }
    r
}

/// Scale a view without a `View` element (the default 3D view) draws at:
/// 1 : 100, the `View.scale` default.
pub const DEFAULT_VIEW_SCALE: u32 = 100;

/// Whether `r`'s text is scene text (ADR 0016 §8 wave 2): `plane` facing
/// with `model` basis is painted on its plane in the 3D pass, depth tested;
/// everything else is overlay text.
pub fn is_scene_text(r: &AnnotationRecord) -> bool {
    matches!(r.facing, TextFacing::Plane { .. }) && r.basis == TextSizeBasis::Model
}

/// Model mm per paper mm for paper-basis annotation in a view (ADR 0021
/// §3, ADR 0016 §3.3): the view's scale *n* in a parallel view (plan,
/// section, parallel 3D), `None` in a perspective view, which keeps paper
/// text at a constant screen size. `view_scale` is `None` for the default
/// 3D view.
pub fn paper_scale(view_scale: Option<u32>, parallel: bool) -> Option<f64> {
    parallel.then(|| f64::from(view_scale.unwrap_or(DEFAULT_VIEW_SCALE)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, tool: &str, args: Value) -> ElementId {
        let cmd = AnyCommand::from_tool(tool, &args).expect("arguments");
        let o = s.execute(cmd, &ExecContext::user()).expect("runs");
        serde_json::from_value(o.output["element"].clone()).expect("element")
    }

    fn p(x: f64, y: f64) -> Value {
        json!({"x": x, "y": y, "z": 0.0})
    }

    #[test]
    fn records_carry_shown_text_format_and_lines() {
        let mut s = Session::new(Document::new("a"), Box::new(SequentialIds::new(1)));
        let view = run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        );
        let note = run(
            &mut s,
            "create_text_note",
            json!({"content": "tầng một\nline", "scope": {"view": view}, "origin": p(0.0, 0.0),
                   "format": {"bold": true, "underline": true, "case": "upper"},
                   "leaders": [{"end": p(1000.0, 0.0)}]}),
        );
        let dim = run(
            &mut s,
            "create_dimension",
            json!({"start": p(0.0, 0.0), "end": p(2000.0, 0.0), "offset": 500}),
        );
        let doc = s.doc().clone();
        let r = annotation_record(&doc, doc.get(note).expect("note")).expect("record");
        assert_eq!(r.view, Some(view));
        assert_eq!(r.texts[0].lines, ["TẦNG MỘT", "LINE"]);
        assert!(r.format.bold && r.format.underline && !r.format.italic);
        assert_eq!(r.basis, TextSizeBasis::Paper);
        assert_eq!(r.height, 2.5);
        assert_eq!(r.polylines.len(), 1);
        assert_eq!(r.marks[0].kind, Arrowhead::Arrow);
        let d = annotation_record(&doc, doc.get(dim).expect("dim")).expect("record");
        assert_eq!(d.view, None);
        assert_eq!(d.basis, TextSizeBasis::Model);
        assert_eq!(d.texts.len(), 1);
        assert!(d.texts[0].lines[0].contains("2000"), "{:?}", d.texts);
        // Dimension line plus two witness lines; two ticks.
        assert_eq!(d.polylines.len(), 3);
        assert_eq!(d.marks.len(), 2);
        assert!((d.polylines[0][0].y - 500.0).abs() < 1e-9);
        assert_eq!(annotation_records(&doc).len(), 2);
    }

    #[test]
    fn tag_records_show_the_label_and_angular_dimensions_an_arc() {
        let mut s = Session::new(Document::new("b"), Box::new(SequentialIds::new(1)));
        let bx = run(
            &mut s,
            "create_box",
            json!({"origin": p(0.0, 0.0), "width": 1000, "depth": 1000, "height": 1000}),
        );
        let tag = run(
            &mut s,
            "create_annotation_tag",
            json!({"tagged": bx, "scope": "model", "leader": true, "head": {"x": 2000.0, "y": 2000.0, "z": 500.0}}),
        );
        let a = 30f64.to_radians();
        let ang = run(
            &mut s,
            "create_dimension",
            json!({"kind": "angular", "references": [
                {"kind": "point", "at": p(0.0, 0.0)}, {"kind": "point", "at": p(1000.0, 0.0)},
                {"kind": "point", "at": p(1000.0 * a.cos(), 1000.0 * a.sin())}]}),
        );
        let doc = s.doc().clone();
        let t = annotation_record(&doc, doc.get(tag).expect("tag")).expect("record");
        assert_eq!(t.texts[0].lines, ["?"]);
        assert_eq!(t.frame, TagFrame::Box);
        assert_eq!(t.polylines.len(), 1, "leader to the box centre");
        let g = annotation_record(&doc, doc.get(ang).expect("dim")).expect("record");
        assert_eq!(g.polylines[0].len(), 25);
        assert!(g.texts[0].lines[0].contains("30"), "{:?}", g.texts);
        assert!(annotation_record(&doc, doc.get(bx).expect("box")).is_none());
    }

    #[test]
    fn scene_text_is_plane_facing_model_text_only() {
        let mut r = AnnotationRecord {
            element: ElementId(1),
            category: Category::TextNotes,
            view: None,
            facing: TextFacing::Plane {
                x_dir: Vec3::X,
                up: Vec3::Z,
            },
            texts: Vec::new(),
            format: TextFormat::default(),
            height: 400.0,
            basis: TextSizeBasis::Model,
            width: None,
            font: DEFAULT_FONT.into(),
            polylines: Vec::new(),
            marks: Vec::new(),
            frame: TagFrame::None,
        };
        assert!(is_scene_text(&r));
        r.basis = TextSizeBasis::Paper;
        assert!(!is_scene_text(&r), "paper text stays overlay");
        r.basis = TextSizeBasis::Model;
        r.facing = TextFacing::Camera;
        assert!(!is_scene_text(&r), "camera facing stays overlay");
    }

    #[test]
    fn paper_scale_is_the_view_scale_in_parallel_views_only() {
        assert_eq!(paper_scale(Some(100), true), Some(100.0));
        assert_eq!(paper_scale(Some(50), true), Some(50.0));
        assert_eq!(paper_scale(None, true), Some(100.0), "the default 3D view");
        assert_eq!(
            paper_scale(Some(50), false),
            None,
            "perspective: screen size"
        );
        // 2.5 mm paper text at 1 : 100 is 250 mm in the model, at 1 : 50 125 mm.
        assert!((2.5 * paper_scale(Some(100), true).unwrap() - 250.0).abs() < 1e-12);
        assert!((2.5 * paper_scale(Some(50), true).unwrap() - 125.0).abs() < 1e-12);
    }
}

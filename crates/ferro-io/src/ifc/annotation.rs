//! IFC for annotation (ADR 0016 §7): text notes, dimensions and tags as
//! `IfcAnnotation`s in their storey, with an `Annotation` representation of
//! `IfcTextLiteralWithExtent`s styled by `IfcTextStyle` and
//! `IfcGeometricCurveSet`s of leaders, dimension and witness lines.

use super::{derived, f, ids, ifc_guid, s, Writer};
use ferro_core::math::{Point3, Vec3};
use ferro_core::model::annotation_tag::{annotation_tag_type, tag_anchor, tag_label};
use ferro_core::model::dimension::DimensionKind;
use ferro_core::model::text_note::{
    display_text, text_note_type, AnnotationScope, HorizontalAlign, TextCase, TextFacing,
    TextFormat, TextSizeBasis, VerticalAlign,
};
use ferro_core::model::{Document, Element, ElementBody, ElementId};
use std::collections::HashMap;

/// Which annotation an IFC export writes (ADR 0016 §7).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IfcOptions {
    /// Also write view-scope annotation and tags (IFC has no views).
    pub view_annotation: bool,
}

/// Average advance of a glyph, in text heights, for the stored extent.
const ADVANCE: f64 = 0.6;
/// Line pitch, in text heights.
const LINE_PITCH: f64 = 1.2;

/// One resolved text: what to write and how it looks.
struct Text {
    literal: String,
    origin: Point3,
    x_dir: Vec3,
    normal: Vec3,
    horizontal: HorizontalAlign,
    vertical: VerticalAlign,
    width: Option<f64>,
    font: String,
    height: f64,
    format: TextFormat,
}

/// The annotation elements `options` exports, in document order.
pub(super) fn exported<'a>(
    doc: &'a Document,
    options: &IfcOptions,
) -> impl Iterator<Item = &'a Element> + 'a {
    let view = options.view_annotation;
    doc.elements().filter(move |e| match &e.body {
        ElementBody::TextNote(t) => view || t.scope == AnnotationScope::Model,
        ElementBody::Dimension(d) => view || d.scope == AnnotationScope::Model,
        ElementBody::AnnotationTag(_) => view,
        _ => false,
    })
}

/// The level an annotation is contained by: its own, else its view's.
pub(super) fn level_of(doc: &Document, e: &Element) -> Option<ElementId> {
    let scope = ferro_core::model::text_note::annotation_scope(e)?;
    e.level_id.or_else(|| {
        scope
            .view()
            .and_then(|v| doc.get(v))
            .and_then(|v| v.level_id)
    })
}

/// Model height (mm) of a text `height` on `basis` in `scope`: paper text
/// in a view is drawn at paper × the view's scale.
fn model_height(doc: &Document, height: f64, basis: TextSizeBasis, scope: AnnotationScope) -> f64 {
    let scale = match (basis, scope.view().and_then(|v| doc.get(v))) {
        (TextSizeBasis::Paper, Some(v)) => v.as_view().map_or(1, |v| v.scale.max(1)),
        _ => 1,
    };
    height * f64::from(scale)
}

/// The baseline and normal of a facing; a camera facing is written as plan text.
fn frame(facing: &TextFacing) -> (Vec3, Vec3) {
    match facing {
        TextFacing::Plane { x_dir, up } => {
            let x = x_dir.normalize().map_or(Vec3::X, |u| u.as_vec());
            let n = x.cross(*up).normalize().map_or(Vec3::Z, |u| u.as_vec());
            (x, n)
        }
        TextFacing::Camera => (Vec3::X, Vec3::Z),
    }
}

/// Write every exported annotation; returns `(level, product)` pairs for
/// containment. The `Annotation` subcontext is made only when there is one.
pub(super) fn write(
    w: &mut Writer,
    doc: &Document,
    options: &IfcOptions,
    ctx: usize,
) -> Vec<(Option<ElementId>, usize)> {
    let elements: Vec<&Element> = exported(doc, options).collect();
    if elements.is_empty() {
        return Vec::new();
    }
    let ann_ctx = w.add(format!(
        "IFCGEOMETRICREPRESENTATIONSUBCONTEXT('Annotation','Model',*,*,*,*,#{ctx},$,.MODEL_VIEW.,$)"
    ));
    let mut styles: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for e in elements {
        let (object_type, texts, curves) = match &e.body {
            ElementBody::TextNote(t) => {
                let ty = text_note_type(doc, e);
                let base = ty.map(|t| t.format).unwrap_or_default();
                let format = t.format.resolve(&base);
                let basis = ty.map_or(t.scope.default_basis(), |t| t.size_basis);
                let h = t.height.or(ty.map(|t| t.height)).map_or(2.5, |h| h.mm());
                let (x_dir, normal) = frame(&t.facing);
                let text = Text {
                    literal: display_text(&t.content, format.case),
                    origin: t.origin,
                    x_dir,
                    normal,
                    horizontal: t.align.horizontal,
                    vertical: t.align.vertical,
                    width: t.width.map(|w| w.mm()),
                    font: ty.map_or_else(String::new, |t| t.font.clone()),
                    height: model_height(doc, h, basis, t.scope),
                    format,
                };
                let leaders = t
                    .leaders
                    .iter()
                    .map(|l| {
                        let mut p = vec![t.origin];
                        p.extend(l.elbow);
                        p.push(l.end);
                        p
                    })
                    .collect();
                ("TextNote", vec![text], leaders)
            }
            ElementBody::Dimension(d) => {
                let ty = e
                    .type_id
                    .and_then(|t| doc.get(t))
                    .and_then(|t| match &t.body {
                        ElementBody::DimensionType(t) => Some(t),
                        _ => None,
                    });
                let base = ty.map(|t| t.format).unwrap_or_default();
                let format = d.format.resolve(&base);
                let basis = ty.map_or(d.scope.default_basis(), |t| t.size_basis);
                let h = d.height.or(ty.map(|t| t.height)).map_or(2.5, |h| h.mm());
                let height = model_height(doc, h, basis, d.scope);
                let font = ty.map_or_else(String::new, |t| t.font.clone());
                let normal = d.unit_normal().unwrap_or(Vec3::Z);
                let points = d.points();
                let mut texts = Vec::new();
                let mut curves = Vec::new();
                let segments = d.segments();
                if d.kind == DimensionKind::Angular {
                    if points.len() == 3 {
                        curves.push(vec![points[1], points[0], points[2]]);
                        let x_dir = (points[1] - points[0])
                            .normalize()
                            .map_or(Vec3::X, |u| u.as_vec());
                        texts.push(Text {
                            literal: display_text(&d.label(doc, 0), format.case),
                            origin: points[0],
                            x_dir,
                            normal,
                            horizontal: HorizontalAlign::Left,
                            vertical: VerticalAlign::Bottom,
                            width: None,
                            font: font.clone(),
                            height,
                            format,
                        });
                    }
                } else if let (Some(first), Some(last)) = (segments.first(), segments.last()) {
                    curves.push(vec![first[0], last[1]]);
                    let mut ends = vec![first[0]];
                    ends.extend(segments.iter().map(|sg| sg[1]));
                    for (p, q) in points.iter().zip(ends) {
                        if (q - *p).length() > ferro_core::math::tol::VERTEX_TOL {
                            curves.push(vec![*p, q]);
                        }
                    }
                    let x_dir = (first[1] - first[0])
                        .normalize()
                        .map_or(Vec3::X, |u| u.as_vec());
                    for (i, sg) in segments.iter().enumerate() {
                        texts.push(Text {
                            literal: display_text(&d.label(doc, i), format.case),
                            origin: Point3::midpoint(sg[0], sg[1]),
                            x_dir,
                            normal,
                            horizontal: HorizontalAlign::Center,
                            vertical: VerticalAlign::Bottom,
                            width: None,
                            font: font.clone(),
                            height,
                            format,
                        });
                    }
                }
                ("Dimension", texts, curves)
            }
            ElementBody::AnnotationTag(t) => {
                let ty = annotation_tag_type(doc, e);
                let base = ty.map(|t| t.format).unwrap_or_default();
                let format = t.format.resolve(&base);
                let basis = ty.map_or(t.scope.default_basis(), |t| t.size_basis);
                let h = t.height.or(ty.map(|t| t.height)).map_or(2.5, |h| h.mm());
                let (x_dir, normal) = frame(&t.facing);
                let text = Text {
                    literal: display_text(&tag_label(doc, e), format.case),
                    origin: t.head,
                    x_dir,
                    normal,
                    horizontal: HorizontalAlign::Center,
                    vertical: VerticalAlign::Middle,
                    width: None,
                    font: ty.map_or_else(String::new, |t| t.font.clone()),
                    height: model_height(doc, h, basis, t.scope),
                    format,
                };
                let mut curves = Vec::new();
                let end = t.end.or_else(|| doc.get(t.tagged).and_then(tag_anchor));
                if let (true, Some(end)) = (t.leader, end) {
                    let mut p = vec![t.head];
                    p.extend(t.elbow);
                    p.push(end);
                    curves.push(p);
                }
                ("Tag", vec![text], curves)
            }
            _ => continue,
        };
        let mut items = Vec::new();
        for t in &texts {
            items.push(literal(w, t, &mut styles));
        }
        if !curves.is_empty() {
            let mut lines = Vec::new();
            for c in &curves {
                let pts: Vec<usize> = c.iter().map(|p| w.point(p.x, p.y, p.z)).collect();
                lines.push(w.add(format!("IFCPOLYLINE(({}))", ids(&pts))));
            }
            items.push(w.add(format!("IFCGEOMETRICCURVESET(({}))", ids(&lines))));
        }
        if items.is_empty() {
            continue;
        }
        let rep = w.add(format!(
            "IFCSHAPEREPRESENTATION(#{ann_ctx},'Annotation','Annotation',({}))",
            ids(&items)
        ));
        let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let pl = w.placement(None, 0.0);
        let id = w.add(format!(
            "IFCANNOTATION({},$,{},$,{},#{pl},#{shape})",
            s(&ifc_guid(e.uid.0)),
            s(&e.label()),
            s(object_type)
        ));
        let uid_prop = w.add(format!(
            "IFCPROPERTYSINGLEVALUE('FerroUid',$,IFCIDENTIFIER({}),$)",
            s(&e.uid.to_string())
        ));
        let pset = w.add(format!(
            "IFCPROPERTYSET({},$,'Pset_FerroCommon',$,(#{uid_prop}))",
            s(&derived(&format!("pset:{}", e.uid)))
        ));
        w.add(format!(
            "IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{id}),#{pset})",
            s(&derived(&format!("relpset:{}", e.uid)))
        ));
        out.push((level_of(doc, e), id));
    }
    out
}

/// `IfcBoxAlignment` of an alignment.
fn box_alignment(h: HorizontalAlign, v: VerticalAlign) -> &'static str {
    match (v, h) {
        (VerticalAlign::Top, HorizontalAlign::Left) => "top-left",
        (VerticalAlign::Top, HorizontalAlign::Center) => "top-middle",
        (VerticalAlign::Top, HorizontalAlign::Right) => "top-right",
        (VerticalAlign::Middle, HorizontalAlign::Left) => "middle-left",
        (VerticalAlign::Middle, HorizontalAlign::Center) => "center",
        (VerticalAlign::Middle, HorizontalAlign::Right) => "middle-right",
        (VerticalAlign::Bottom, HorizontalAlign::Left) => "bottom-left",
        (VerticalAlign::Bottom, HorizontalAlign::Center) => "bottom-middle",
        (VerticalAlign::Bottom, HorizontalAlign::Right) => "bottom-right",
    }
}

/// One styled `IfcTextLiteralWithExtent`; text styles are shared.
fn literal(w: &mut Writer, t: &Text, styles: &mut HashMap<String, usize>) -> usize {
    let lines: Vec<&str> = t.literal.split('\n').collect();
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let size_x = t
        .width
        .unwrap_or(longest as f64 * ADVANCE * t.height)
        .max(t.height * ADVANCE);
    let size_y = lines.len() as f64 * LINE_PITCH * t.height;
    let o = w.point(t.origin.x, t.origin.y, t.origin.z);
    let axis = w.dir(t.normal.x, t.normal.y, t.normal.z);
    let refd = w.dir(t.x_dir.x, t.x_dir.y, t.x_dir.z);
    let place = w.add(format!("IFCAXIS2PLACEMENT3D(#{o},#{axis},#{refd})"));
    let extent = w.add(format!("IFCPLANAREXTENT({},{})", f(size_x), f(size_y)));
    let item = w.add(format!(
        "IFCTEXTLITERALWITHEXTENT({},#{place},.RIGHT.,#{extent},{})",
        s(&t.literal),
        s(box_alignment(t.horizontal, t.vertical))
    ));
    let align = match t.horizontal {
        HorizontalAlign::Left => "left",
        HorizontalAlign::Center => "center",
        HorizontalAlign::Right => "right",
    };
    let fm = t.format;
    let key = format!(
        "{}|{}|{}|{}|{}|{:?}|{align}",
        t.font,
        f(t.height),
        fm.bold,
        fm.italic,
        fm.underline,
        fm.case
    );
    let style = match styles.get(&key) {
        Some(&st) => st,
        None => {
            let family = if t.font.trim().is_empty() {
                "Noto Sans".to_string()
            } else {
                t.font.clone()
            };
            let font = w.add(format!(
                "IFCTEXTSTYLEFONTMODEL({},({}),{},$,{},IFCLENGTHMEASURE({}))",
                s(&family),
                s(&family),
                s(if fm.italic { "italic" } else { "normal" }),
                s(if fm.bold { "700" } else { "normal" }),
                f(t.height)
            ));
            let transform = match fm.case {
                TextCase::AsTyped => "$".to_string(),
                TextCase::Upper => s("uppercase"),
                TextCase::Lower => s("lowercase"),
                TextCase::Title => s("capitalize"),
            };
            let decoration = if fm.underline {
                s("underline")
            } else {
                "$".into()
            };
            let model = w.add(format!(
                "IFCTEXTSTYLETEXTMODEL($,{},{decoration},$,$,{transform},$)",
                s(align)
            ));
            let st = w.add(format!("IFCTEXTSTYLE($,$,#{model},#{font},.T.)"));
            styles.insert(key, st);
            st
        }
    };
    w.add(format!("IFCSTYLEDITEM(#{item},(#{style}),$)"));
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_alignment_has_its_box_alignment() {
        assert_eq!(
            box_alignment(HorizontalAlign::Center, VerticalAlign::Middle),
            "center"
        );
        assert_eq!(
            box_alignment(HorizontalAlign::Right, VerticalAlign::Top),
            "top-right"
        );
        assert_eq!(
            box_alignment(HorizontalAlign::Left, VerticalAlign::Bottom),
            "bottom-left"
        );
    }

    #[test]
    fn a_tilted_frame_keeps_its_baseline_and_a_camera_facing_reads_in_plan() {
        let (x, n) = frame(&TextFacing::Plane {
            x_dir: Vec3::new(2.0, 0.0, 0.0),
            up: Vec3::new(0.0, 0.0, 5.0),
        });
        assert!((x - Vec3::X).length() < 1e-12);
        assert!((n - Vec3::new(0.0, -1.0, 0.0)).length() < 1e-12);
        assert_eq!(frame(&TextFacing::Camera), (Vec3::X, Vec3::Z));
    }

    use crate::ifc::tests::house;
    use crate::{export_ifc, export_ifc_with};
    use ferro_core::model::Category;
    use ferro_core::ops::{AnyCommand, ExecContext};
    use serde_json::{json, Value};

    fn run(s: &mut ferro_core::Session, name: &str, args: Value) -> ElementId {
        let o = s
            .execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        serde_json::from_value(o.output["element"].clone()).unwrap()
    }

    fn p(x: f64, y: f64, z: f64) -> Value {
        json!({"x": x, "y": y, "z": z})
    }

    /// The house with a model text note, a view text note, a model
    /// dimension across a wall and a door tag in a plan of the first level.
    pub(crate) fn annotated() -> ferro_core::Session {
        let mut s = house();
        let doc = s.doc();
        let level = doc
            .levels()
            .into_iter()
            .find(|l| l.label() == "Tầng 1")
            .unwrap()
            .id;
        let wall = doc.elements().find(|e| e.as_wall().is_some()).unwrap().id;
        let door = doc
            .elements()
            .find(|e| e.category == Category::Doors && !e.is_definition())
            .unwrap()
            .id;
        let view = run(
            &mut s,
            "create_view",
            json!({"name": "Mặt bằng 1", "view_type": "plan_view", "level": level}),
        );
        run(
            &mut s,
            "create_text_note",
            json!({"content": "Phòng khách", "scope": "model",
            "origin": p(4000.0, 3000.0, 0.0), "format": {"case": "upper", "bold": true},
            "leaders": [{"end": p(5000.0, 2000.0, 0.0)}]}),
        );
        run(
            &mut s,
            "create_text_note",
            json!({"content": "ghi chú\nhai dòng", "scope": {"view": view},
            "origin": p(1000.0, 1000.0, 0.0), "align": {"horizontal": "center", "vertical": "top"}}),
        );
        run(
            &mut s,
            "create_dimension",
            json!({"references": [
            {"kind": "element", "element": wall, "anchor": "face_exterior"},
            {"kind": "element", "element": wall, "anchor": "face_interior"}], "offset": 500}),
        );
        run(
            &mut s,
            "create_annotation_tag",
            json!({"tagged": door, "scope": {"view": view}, "leader": true}),
        );
        s
    }

    fn count(text: &str, entity: &str) -> usize {
        text.matches(&format!("={entity}(")).count()
    }

    #[test]
    fn model_text_and_dimensions_export_by_default_view_annotation_on_request() {
        let s = annotated();
        let plain = export_ifc(s.doc(), None).unwrap();
        assert_eq!(
            count(&plain, "IFCANNOTATION"),
            2,
            "model text note and dimension"
        );
        assert!(
            plain.contains(&super::s("PHÒNG KHÁCH")),
            "display text, upper case"
        );
        assert!(plain.contains("'Dimension'") && plain.contains("'TextNote'"));
        assert!(!plain.contains("'Tag'"));
        assert_eq!(count(&plain, "IFCTEXTLITERALWITHEXTENT"), 2);
        assert!(plain.contains(
            "IFCTEXTSTYLEFONTMODEL('Noto Sans',('Noto Sans'),'normal',$,'700',IFCLENGTHMEASURE("
        ));
        assert!(plain.contains(",'uppercase',$)"), "TextTransform");
        assert_eq!(count(&plain, "IFCGEOMETRICREPRESENTATIONSUBCONTEXT"), 2);
        assert!(plain.contains("'Annotation','Annotation'"));

        let all = export_ifc_with(
            s.doc(),
            None,
            &IfcOptions {
                view_annotation: true,
            },
            None,
        )
        .unwrap();
        assert_eq!(count(&all, "IFCANNOTATION"), 4);
        assert!(
            all.contains(&super::s("ghi chú\nhai dòng")),
            "line break kept"
        );
        assert!(all.contains(",'top-middle')"), "box alignment from align");
        assert!(all.contains("'Tag'"));
        // Every annotation is contained in the first storey.
        let storey = s
            .doc()
            .levels()
            .into_iter()
            .find(|l| l.label() == "Tầng 1")
            .unwrap();
        let storey_line = all
            .lines()
            .find(|l| l.contains("IFCBUILDINGSTOREY(") && l.contains(&ifc_guid(storey.uid.0)))
            .unwrap();
        let storey_ref = storey_line.split('=').next().unwrap().to_string();
        let contain = all
            .lines()
            .find(|l| {
                l.contains("IFCRELCONTAINEDINSPATIALSTRUCTURE(")
                    && l.ends_with(&format!(",{storey_ref});"))
            })
            .unwrap();
        for l in all.lines().filter(|l| l.contains("=IFCANNOTATION(")) {
            let r = l.split('=').next().unwrap();
            assert!(
                contain.contains(&format!("{r},")) || contain.contains(&format!("{r})")),
                "{l} not in {contain}"
            );
        }
    }

    #[test]
    fn a_dimension_writes_its_line_witness_lines_and_measured_text() {
        let ses = annotated();
        let s_ = &ses;
        let text = export_ifc(s_.doc(), None).unwrap();
        let dim = text
            .lines()
            .find(|l| l.contains("=IFCANNOTATION(") && l.contains("'Dimension'"))
            .unwrap();
        assert!(dim.contains(&ifc_guid(
            s_.doc()
                .elements()
                .find(|e| matches!(e.body, ElementBody::Dimension(_)))
                .unwrap()
                .uid
                .0
        )));
        // 220 mm wall: the label is the project's formatted length.
        let d = s_
            .doc()
            .elements()
            .find(|e| matches!(e.body, ElementBody::Dimension(_)))
            .unwrap();
        let label = match &d.body {
            ElementBody::Dimension(x) => x.label(s_.doc(), 0),
            _ => unreachable!(),
        };
        assert!(
            text.contains(&format!("IFCTEXTLITERALWITHEXTENT({},", s(&label))),
            "{label}"
        );
        assert_eq!(
            count(&text, "IFCGEOMETRICCURVESET"),
            2,
            "dimension lines and the leader"
        );
        assert!(text.contains("'bottom-middle'"));
    }

    /// Writes the full export of [`annotated`] for an external validator
    /// (`FERRO_IFC_OUT=<path>`; `cargo test -p ferro-io write_annotated_ifc -- --ignored`).
    #[test]
    #[ignore]
    fn write_annotated_ifc() {
        let s = annotated();
        let text = export_ifc_with(
            s.doc(),
            None,
            &IfcOptions {
                view_annotation: true,
            },
            None,
        )
        .unwrap();
        let path = std::env::var("FERRO_IFC_OUT").unwrap_or_else(|_| "annotated.ifc".into());
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn no_annotation_writes_nothing_new() {
        let text = export_ifc(house().doc(), None).unwrap();
        assert_eq!(count(&text, "IFCANNOTATION"), 0);
        assert_eq!(count(&text, "IFCGEOMETRICREPRESENTATIONSUBCONTEXT"), 1);
        assert!(!text.contains("IFCTEXTSTYLE"));
    }

    #[test]
    fn view_paper_text_is_written_at_the_view_scale() {
        let s = annotated();
        let all = export_ifc_with(
            s.doc(),
            None,
            &IfcOptions {
                view_annotation: true,
            },
            None,
        )
        .unwrap();
        let view = s.doc().elements().find_map(|e| e.as_view()).unwrap();
        let h = 2.5 * f64::from(view.scale);
        assert!(
            all.contains(&format!("IFCLENGTHMEASURE({}))", f(h))),
            "paper 2.5 mm x 1:{}",
            view.scale
        );
    }
}

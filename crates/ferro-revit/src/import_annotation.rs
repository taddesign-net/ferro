//! Revit → Ferro for annotation (ADR 0016 §7): text notes of plan views as
//! view text notes in the Ferro plan view of the same level; dimensions and
//! tags when every reference resolves to an imported element. Everything
//! else is reported in `ImportReport.warnings`, never skipped silently.

use super::{differs, Importer};
use crate::mm;
use ferro_core::math::{Point3, Vec3};
use ferro_core::model::dimension::{anchors_for, resolve_anchor, DimensionReference};
use ferro_core::model::text_note::{display_text, TextCase, TextFacing};
use ferro_core::model::view::ViewType;
use ferro_core::model::{ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Annotation read from Revit; lengths in feet, text sizes on paper.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RevitAnnotation {
    /// The owner views of the annotation below.
    #[serde(default)]
    pub views: Vec<RevitView>,
    #[serde(default)]
    pub text_note_types: Vec<RevitTextNoteType>,
    #[serde(default)]
    pub text_notes: Vec<RevitTextNote>,
    #[serde(default)]
    pub dimensions: Vec<RevitDimension>,
    #[serde(default)]
    pub tags: Vec<RevitTag>,
}

/// A Revit view that owns annotation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitView {
    pub unique_id: String,
    pub name: String,
    /// `plan` for a floor plan; else the Revit `ViewType` name, lower case.
    pub kind: String,
    /// `GenLevel` of a plan view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_unique_id: Option<String>,
    /// View scale, 1 : `scale`.
    #[serde(default = "default_scale")]
    pub scale: u32,
}

fn default_scale() -> u32 {
    100
}

fn arrow() -> String {
    "arrow".into()
}

fn transparent() -> String {
    "transparent".into()
}

/// A Revit `TextNoteType`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitTextNoteType {
    pub unique_id: String,
    #[serde(default)]
    pub ferro_uid: Option<String>,
    pub name: String,
    #[serde(default)]
    pub font: String,
    /// `TEXT_SIZE`, paper feet.
    pub size: f64,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    /// `arrow`, `dot`, `tick` or `none`.
    #[serde(default = "arrow")]
    pub arrowhead: String,
    /// `opaque` or `transparent`.
    #[serde(default = "transparent")]
    pub background: String,
}

/// A text note leader: end and optional elbow, feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitLeader {
    pub end: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<[f64; 3]>,
}

/// A Revit `TextNote`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitTextNote {
    pub unique_id: String,
    #[serde(default)]
    pub ferro_uid: Option<String>,
    pub view_unique_id: String,
    pub type_unique_id: String,
    /// `Coord`, feet.
    pub position: [f64; 3],
    /// Wrap width on paper, feet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// What Revit shows.
    pub text: String,
    /// Ferro content stored on the element by an earlier sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// Ferro case stored with `content`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<String>,
    #[serde(default)]
    pub all_caps: bool,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    /// `left`, `center` or `right`.
    #[serde(default = "left")]
    pub horizontal: String,
    /// `top`, `middle` or `bottom`.
    #[serde(default = "top")]
    pub vertical: String,
    /// Baseline angle in the plan, radians.
    #[serde(default)]
    pub rotation: f64,
    #[serde(default)]
    pub leaders: Vec<RevitLeader>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

fn left() -> String {
    "left".into()
}

fn top() -> String {
    "top".into()
}

/// One reference of a Revit dimension: its element and the Ferro anchor
/// the add-in recognised (empty when none).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitDimensionReference {
    pub element_unique_id: String,
    #[serde(default)]
    pub anchor: String,
}

/// A Revit `Dimension`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitDimension {
    pub unique_id: String,
    #[serde(default)]
    pub ferro_uid: Option<String>,
    pub view_unique_id: String,
    /// `linear`, `aligned`, or the Revit `DimensionShape` name.
    #[serde(default = "linear")]
    pub shape: String,
    /// Two points on the dimension line, feet.
    pub line: [[f64; 3]; 2],
    pub references: Vec<RevitDimensionReference>,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_override: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

fn linear() -> String {
    "linear".into()
}

/// A Revit `IndependentTag` or room tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitTag {
    pub unique_id: String,
    #[serde(default)]
    pub ferro_uid: Option<String>,
    pub view_unique_id: String,
    /// The tagged element; `None` for a linked or missing one.
    #[serde(default)]
    pub tagged_unique_id: Option<String>,
    /// `TagHeadPosition`, feet.
    pub head: [f64; 3],
    #[serde(default)]
    pub leader: bool,
    /// Free leader end, feet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<[f64; 3]>,
    /// `TagOrientation.Vertical`.
    #[serde(default)]
    pub vertical: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
}

fn p3(p: [f64; 3]) -> Point3 {
    Point3::new(mm(p[0]), mm(p[1]), mm(p[2]))
}

fn near(a: Point3, b: Point3) -> bool {
    !differs(a.x, b.x) && !differs(a.y, b.y) && !differs(a.z, b.z)
}

fn near_opt(a: Option<Point3>, b: Option<Point3>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => near(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// The plan frame of a baseline angle (radians).
fn plane(rotation: f64) -> TextFacing {
    let (s, c) = rotation.sin_cos();
    TextFacing::Plane {
        x_dir: Vec3::new(c, s, 0.0),
        up: Vec3::new(-s, c, 0.0),
    }
}

/// The plan angle of a facing (0 for camera facing).
fn angle(f: &TextFacing) -> f64 {
    match f {
        TextFacing::Plane { x_dir, .. } if x_dir.x.hypot(x_dir.y) > 1e-9 => x_dir.y.atan2(x_dir.x),
        _ => 0.0,
    }
}

fn same_angle(a: f64, b: f64) -> bool {
    let d = (a - b).rem_euclid(std::f64::consts::TAU);
    d.min(std::f64::consts::TAU - d) < 1e-6
}

fn case_of(name: &str) -> Option<TextCase> {
    serde_json::from_value(json!(name)).ok()
}

/// Content and case of a Revit note: the stored Ferro ones while Revit
/// still shows them, else Revit's text (all caps as `upper`).
fn content_and_case(n: &RevitTextNote) -> (String, TextCase) {
    if let (Some(content), Some(case)) = (&n.content, n.case.as_deref().and_then(case_of)) {
        let shown = match case {
            TextCase::Lower | TextCase::Title => display_text(content, case),
            TextCase::AsTyped | TextCase::Upper => content.clone(),
        };
        if shown == n.text && (case == TextCase::Upper) == n.all_caps {
            return (content.clone(), case);
        }
    }
    let case = if n.all_caps {
        TextCase::Upper
    } else {
        TextCase::AsTyped
    };
    (n.text.clone(), case)
}

/// A Ferro type of a Revit text note type: the type and, for a height
/// variant (`<type uid>:<paper mm>`), the paper height (mm).
#[derive(Clone, Copy)]
struct NoteType {
    id: ElementId,
    paper_mm: Option<f64>,
}

impl Importer<'_> {
    fn of_kind(&self, id: ElementId, f: fn(&ElementBody) -> bool) -> bool {
        self.doc().get(id).is_some_and(|e| f(&e.body))
    }

    /// The Ferro plan view and its scale for an annotation in Revit view
    /// `view`; `None` after reporting why.
    fn annotation_view(
        &mut self,
        views: &HashMap<&str, &RevitView>,
        plan_views: &mut HashMap<String, ElementId>,
        what: &str,
        view: &str,
    ) -> Option<(ElementId, u32)> {
        let Some(v) = views.get(view).copied() else {
            self.report.warnings.push(format!(
                "{what}: its Revit view {view} was not read; not imported"
            ));
            return None;
        };
        let level = v
            .level_unique_id
            .as_ref()
            .and_then(|l| self.ids.get(l).copied());
        let (Some(level), true) = (level, v.kind == "plan") else {
            self.report.warnings.push(format!(
                "{what}: in Revit {} view {:?}; only plan views of imported levels are imported",
                v.kind, v.name
            ));
            return None;
        };
        if let Some(&id) = plan_views.get(&v.unique_id) {
            return Some((id, v.scale));
        }
        let doc = self.doc();
        let of_level: Vec<_> = doc
            .views()
            .into_iter()
            .filter(|e| e.level_id == Some(level))
            .filter(|e| {
                e.as_view()
                    .is_some_and(|x| matches!(x.view_type, ViewType::PlanView { .. }))
            })
            .collect();
        let found = of_level
            .iter()
            .find(|e| e.name.as_deref() == Some(v.name.as_str()))
            .or(of_level.first())
            .map(|e| e.id);
        let id = match found {
            Some(id) => id,
            None => {
                let out = self.run(
                    "create_view",
                    json!({"name": v.name, "view_type": "plan_view", "level": level, "scale": v.scale.max(1)}),
                )?;
                serde_json::from_value(out["element"].clone()).ok()?
            }
        };
        plan_views.insert(v.unique_id.clone(), id);
        Some((id, v.scale))
    }

    fn text_note_types(&mut self, types: &[RevitTextNoteType]) -> HashMap<String, NoteType> {
        let is_type = |b: &ElementBody| matches!(b, ElementBody::TextNoteType(_));
        let mut out = HashMap::new();
        for t in types {
            // A height variant made by `revit_plan`: its base type and size.
            let variant = t.ferro_uid.as_deref().and_then(|u| u.split_once(':'));
            if let Some((base, _)) = variant {
                if let Some(id) = self
                    .by_uid(&Some(base.to_string()))
                    .filter(|&id| self.of_kind(id, is_type))
                {
                    out.insert(
                        t.unique_id.clone(),
                        NoteType {
                            id,
                            paper_mm: Some(mm(t.size)),
                        },
                    );
                    continue;
                }
            }
            let existing = self
                .by_uid(&t.ferro_uid)
                .filter(|&id| self.of_kind(id, is_type))
                .or_else(|| {
                    self.doc()
                        .elements()
                        .find(|e| is_type(&e.body) && e.name.as_deref() == Some(t.name.as_str()))
                        .map(|e| e.id)
                });
            let id = match existing {
                Some(id) => {
                    if t.ferro_uid.is_none() {
                        let uid = self
                            .doc()
                            .get(id)
                            .map(|e| e.uid.to_string())
                            .unwrap_or_default();
                        self.report.created.push((t.unique_id.clone(), uid));
                    }
                    Some(id)
                }
                None => {
                    let mut args = json!({
                        "name": t.name, "height": mm(t.size), "size_basis": "paper",
                        "format": {"bold": t.bold, "italic": t.italic, "underline": t.underline},
                        "leader_arrowhead": t.arrowhead, "background": t.background,
                    });
                    if !t.font.is_empty() {
                        args["font"] = json!(t.font);
                    }
                    self.create(&t.unique_id, "create_text_note_type", args)
                }
            };
            if let Some(id) = id {
                out.insert(t.unique_id.clone(), NoteType { id, paper_mm: None });
            }
        }
        out
    }

    /// Text notes of plan views, as view text notes.
    fn text_notes(
        &mut self,
        a: &RevitAnnotation,
        views: &HashMap<&str, &RevitView>,
        plan_views: &mut HashMap<String, ElementId>,
    ) {
        let types = self.text_note_types(&a.text_note_types);
        for n in &a.text_notes {
            let what = format!("text note {}", n.unique_id);
            let Some(&ty) = types.get(&n.type_unique_id) else {
                self.report.warnings.push(format!(
                    "{what}: its text note type is not in Ferro; not imported"
                ));
                continue;
            };
            let Some((view, scale)) =
                self.annotation_view(views, plan_views, &what, &n.view_unique_id)
            else {
                continue;
            };
            let Some(base) = self.doc().get(ty.id).and_then(|e| match &e.body {
                ElementBody::TextNoteType(t) => Some(t.clone()),
                _ => None,
            }) else {
                continue;
            };
            // Ferro sizes are in the type's basis: paper, or model at 1 : scale.
            let per_paper = match base.size_basis {
                ferro_core::model::text_note::TextSizeBasis::Paper => 1.0,
                ferro_core::model::text_note::TextSizeBasis::Model => f64::from(scale.max(1)),
            };
            let height = ty.paper_mm.map(|h| h * per_paper);
            let width = n.width.map(|w| mm(w) * per_paper);
            let (content, case) = content_and_case(n);
            let pick = |v: bool, of_type: bool| (v != of_type).then_some(v);
            let format = json!({
                "bold": pick(n.bold, base.format.bold),
                "italic": pick(n.italic, base.format.italic),
                "underline": pick(n.underline, base.format.underline),
                "case": (case != base.format.case).then_some(case),
            });
            let leaders: Vec<Value> = n
                .leaders
                .iter()
                .map(|l| json!({"end": p3(l.end), "elbow": l.elbow.map(p3)}))
                .collect();
            let origin = p3(n.position);
            let align = json!({"horizontal": n.horizontal, "vertical": n.vertical});
            match self.by_uid(&n.ferro_uid) {
                Some(id) => {
                    self.ids.insert(n.unique_id.clone(), id);
                    let Some((cur, cur_type)) = self.doc().get(id).and_then(|e| match &e.body {
                        ElementBody::TextNote(t) => Some((t.clone(), e.type_id)),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let mut args = json!({"text_note": id});
                    let mut changed = false;
                    let mut set = |k: &str, v: Value| {
                        args[k] = v;
                        changed = true;
                    };
                    let cur_case = cur.format.resolve(&base.format).case;
                    if cur.content != content || cur_case != case {
                        set("content", json!(content));
                    }
                    if cur_type != Some(ty.id) {
                        set("text_note_type", json!(ty.id));
                    }
                    let same_view_level = cur
                        .scope
                        .view()
                        .and_then(|v| self.doc().get(v))
                        .map(|v| v.level_id)
                        == self.doc().get(view).map(|v| v.level_id);
                    if !same_view_level {
                        set("scope", json!({"view": view}));
                    }
                    if !near(cur.origin, origin) {
                        set("origin", json!(origin));
                    }
                    if !same_angle(angle(&cur.facing), n.rotation) {
                        set("facing", json!(plane(n.rotation)));
                    }
                    if serde_json::to_value(cur.align).ok().as_ref() != Some(&align) {
                        set("align", align.clone());
                    }
                    // Revit always wraps; a Ferro note without a width keeps none.
                    if let (Some(c), Some(w)) = (cur.width, width) {
                        if differs(c.mm(), w) {
                            set("width", json!(w));
                        }
                    }
                    let same_leaders = cur.leaders.len() == n.leaders.len()
                        && cur.leaders.iter().zip(&n.leaders).all(|(c, l)| {
                            near(c.end, p3(l.end)) && near_opt(c.elbow, l.elbow.map(p3))
                        });
                    if !same_leaders {
                        set("leaders", json!(leaders));
                    }
                    let cur_fmt = cur.format.resolve(&base.format);
                    if (
                        cur_fmt.bold,
                        cur_fmt.italic,
                        cur_fmt.underline,
                        cur_fmt.case,
                    ) != (n.bold, n.italic, n.underline, case)
                    {
                        set("format", format.clone());
                    }
                    let cur_height = cur.height.map(|h| h.mm());
                    let height_changed = match (cur_height, height) {
                        (Some(a), Some(b)) => differs(a, b),
                        (None, None) => false,
                        _ => true,
                    };
                    if height_changed {
                        set("height", json!(height));
                    }
                    if changed {
                        self.update("set_text_note", args);
                    }
                }
                None => {
                    let mut args = json!({
                        "content": content, "scope": {"view": view}, "origin": origin,
                        "text_note_type": ty.id, "facing": plane(n.rotation), "align": align,
                        "leaders": leaders, "format": format,
                    });
                    if let Some(w) = width {
                        args["width"] = json!(w);
                    }
                    if let Some(h) = height {
                        args["height"] = json!(h);
                    }
                    self.create(&n.unique_id, "create_text_note", args);
                }
            }
        }
    }

    /// The Ferro references of a Revit dimension, placed from the line
    /// origin `at`; `None` after reporting the first that does not resolve.
    fn dimension_references(
        &mut self,
        d: &RevitDimension,
        at: Point3,
    ) -> Option<Vec<DimensionReference>> {
        let mut out = Vec::new();
        for r in &d.references {
            let doc = self.doc();
            let found = self
                .ids
                .get(&r.element_unique_id)
                .copied()
                .and_then(|id| doc.get(id))
                .filter(|e| anchors_for(doc, e).contains(&r.anchor.as_str()))
                .and_then(|e| resolve_anchor(doc, e.id, &r.anchor, at).map(|p| (e.id, p)));
            let Some((element, p)) = found else {
                let anchor = if r.anchor.is_empty() {
                    "a reference Ferro has no anchor for"
                } else {
                    r.anchor.as_str()
                };
                self.report.warnings.push(format!(
                    "dimension {}: reference {} ({anchor}) does not resolve to an imported element; not imported",
                    d.unique_id, r.element_unique_id
                ));
                return None;
            };
            out.push(DimensionReference::Element {
                element,
                anchor: r.anchor.clone(),
                at: p,
            });
        }
        Some(out)
    }

    /// Linear and aligned dimensions whose references all resolve.
    fn dimensions(
        &mut self,
        a: &RevitAnnotation,
        views: &HashMap<&str, &RevitView>,
        plan_views: &mut HashMap<String, ElementId>,
    ) {
        for d in &a.dimensions {
            let what = format!("dimension {}", d.unique_id);
            if d.shape != "linear" && d.shape != "aligned" {
                self.report.warnings.push(format!(
                    "{what}: {} dimensions are not imported (only linear and aligned)",
                    d.shape
                ));
                continue;
            }
            if d.references.len() < 2 {
                self.report
                    .warnings
                    .push(format!("{what}: fewer than two references; not imported"));
                continue;
            }
            let Some((view, _)) = self.annotation_view(views, plan_views, &what, &d.view_unique_id)
            else {
                continue;
            };
            let (a0, a1) = (p3(d.line[0]), p3(d.line[1]));
            let Some(dir) = Vec3::new(a1.x - a0.x, a1.y - a0.y, 0.0)
                .normalize()
                .map(|u| u.as_vec())
            else {
                self.report.warnings.push(format!(
                    "{what}: its line has no direction in the plan; not imported"
                ));
                continue;
            };
            let Some(refs) = self.dimension_references(d, a0) else {
                continue;
            };
            let p0 = refs[0].at();
            let offset = (a0 - p0).dot(Vec3::Z.cross(dir));
            let texts =
                json!({"prefix": d.prefix, "suffix": d.suffix, "text_override": d.text_override});
            match self.by_uid(&d.ferro_uid) {
                Some(id) => {
                    self.ids.insert(d.unique_id.clone(), id);
                    let Some(cur) = self.doc().get(id).and_then(|e| match &e.body {
                        ElementBody::Dimension(x) => Some(x.clone()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let same_refs = cur.references.len() == refs.len()
                        && cur.references.iter().zip(&refs).all(|(c, r)| match (c, r) {
                            (
                                DimensionReference::Element {
                                    element: e1,
                                    anchor: a1,
                                    ..
                                },
                                DimensionReference::Element {
                                    element: e2,
                                    anchor: a2,
                                    ..
                                },
                            ) => e1 == e2 && a1 == a2,
                            _ => false,
                        });
                    let cur_dir = cur
                        .direction
                        .and_then(|v| v.normalize())
                        .map(|u| u.as_vec());
                    let same_dir = cur_dir.is_some_and(|c| c.cross(dir).length() < 1e-6);
                    let same = same_refs
                        && same_dir
                        && !differs(cur.offset.mm(), offset)
                        && cur.prefix == d.prefix
                        && cur.suffix == d.suffix
                        && cur.text_override == d.text_override;
                    if !same {
                        let mut args = texts;
                        args["dimension"] = json!(id);
                        args["references"] = json!(refs);
                        args["direction"] = json!(dir);
                        args["offset"] = json!(offset);
                        self.update("set_dimension", args);
                    }
                }
                None => {
                    let mut args = texts;
                    args["kind"] = json!("linear");
                    args["references"] = json!(refs);
                    args["scope"] = json!({"view": view});
                    args["direction"] = json!(dir);
                    args["offset"] = json!(offset);
                    self.create(&d.unique_id, "create_dimension", args);
                }
            }
        }
    }

    /// Tags whose tagged element was imported.
    fn tags(
        &mut self,
        a: &RevitAnnotation,
        views: &HashMap<&str, &RevitView>,
        plan_views: &mut HashMap<String, ElementId>,
    ) {
        for t in &a.tags {
            let what = format!("tag {}", t.unique_id);
            let tagged = t
                .tagged_unique_id
                .as_ref()
                .and_then(|u| self.ids.get(u).copied());
            let Some(tagged) = tagged else {
                self.report.warnings.push(format!(
                    "{what}: its tagged element {} is not in Ferro; not imported",
                    t.tagged_unique_id
                        .as_deref()
                        .unwrap_or("(linked or missing)")
                ));
                continue;
            };
            let Some((view, _)) = self.annotation_view(views, plan_views, &what, &t.view_unique_id)
            else {
                continue;
            };
            let head = p3(t.head);
            let end = t.end.filter(|_| t.leader).map(p3);
            let elbow = t.elbow.filter(|_| t.leader).map(p3);
            let rotation = if t.vertical {
                std::f64::consts::FRAC_PI_2
            } else {
                0.0
            };
            match self.by_uid(&t.ferro_uid) {
                Some(id) => {
                    self.ids.insert(t.unique_id.clone(), id);
                    let Some(cur) = self.doc().get(id).and_then(|e| match &e.body {
                        ElementBody::AnnotationTag(x) => Some(x.clone()),
                        _ => None,
                    }) else {
                        continue;
                    };
                    let cur_vertical =
                        angle(&cur.facing).sin().abs() > std::f64::consts::FRAC_1_SQRT_2;
                    let same = cur.tagged == tagged
                        && near(cur.head, head)
                        && cur.leader == t.leader
                        && near_opt(cur.end, end)
                        && near_opt(cur.elbow, elbow)
                        && cur_vertical == t.vertical;
                    if cur.tagged != tagged {
                        self.report.warnings.push(format!(
                            "{what}: tags another element in Revit; Ferro keeps its tagged element"
                        ));
                    }
                    if !same {
                        let mut args = json!({"annotation_tag": id, "head": head, "leader": t.leader, "end": end, "elbow": elbow});
                        if cur_vertical != t.vertical {
                            args["facing"] = json!(plane(rotation));
                        }
                        self.update("set_annotation_tag", args);
                    }
                }
                None => {
                    self.create(
                        &t.unique_id,
                        "create_annotation_tag",
                        json!({"tagged": tagged, "scope": {"view": view}, "head": head,
                            "facing": plane(rotation), "leader": t.leader, "end": end, "elbow": elbow}),
                    );
                }
            }
        }
    }

    /// Text notes, then dimensions and tags (after every element they name).
    pub(super) fn annotation(&mut self, a: &RevitAnnotation) {
        let views: HashMap<&str, &RevitView> =
            a.views.iter().map(|v| (v.unique_id.as_str(), v)).collect();
        let mut plan_views = HashMap::new();
        self.text_notes(a, &views, &mut plan_views);
        self.dimensions(a, &views, &mut plan_views);
        self.tags(a, &views, &mut plan_views);
    }
}

/// Whether `body` is annotation an import may delete.
pub(super) fn deletable(body: &ElementBody) -> bool {
    matches!(
        body,
        ElementBody::TextNote(_) | ElementBody::Dimension(_) | ElementBody::AnnotationTag(_)
    )
}

/// The elements whose delete takes this body with it (a tag's tagged
/// element; a dimension keeps its last points).
pub(super) fn refers(body: &ElementBody) -> Vec<ElementId> {
    match body {
        ElementBody::AnnotationTag(t) => vec![t.tagged],
        _ => Vec::new(),
    }
}

/// (Revit unique id, Ferro uid, pinned) of annotation whose pin is known.
pub(super) fn pins(a: &RevitAnnotation) -> Vec<(&str, Option<&str>, bool)> {
    let n = a
        .text_notes
        .iter()
        .map(|x| (&x.unique_id, &x.ferro_uid, x.pinned));
    let d = a
        .dimensions
        .iter()
        .map(|x| (&x.unique_id, &x.ferro_uid, x.pinned));
    let t = a
        .tags
        .iter()
        .map(|x| (&x.unique_id, &x.ferro_uid, x.pinned));
    n.chain(d)
        .chain(t)
        .filter_map(|(u, f, p)| p.map(|p| (u.as_str(), f.as_deref(), p)))
        .collect()
}

/// Ferro uids the snapshot's annotation holds.
pub(super) fn present(a: &RevitAnnotation) -> impl Iterator<Item = &str> {
    a.text_note_types
        .iter()
        .map(|x| &x.ferro_uid)
        .chain(a.text_notes.iter().map(|x| &x.ferro_uid))
        .chain(a.dimensions.iter().map(|x| &x.ferro_uid))
        .chain(a.tags.iter().map(|x| &x.ferro_uid))
        .filter_map(|u| u.as_deref())
}

#[cfg(test)]
#[path = "import_annotation_tests.rs"]
mod tests;

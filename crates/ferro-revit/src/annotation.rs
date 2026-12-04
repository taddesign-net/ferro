//! Revit link for annotation (ADR 0016 §7): text note types, text notes,
//! dimension types, dimensions and tags as add-in operations. Lengths in
//! feet; text sizes are Revit paper sizes.
//!
//! Ferro views are not sent, so an annotation goes to the Revit plan view of
//! a level: a view-scope annotation to its Ferro plan view's level, a
//! model-scope one to its own level.

use crate::ft;
use crate::plan::{p3, r, RevitOp};
use ferro_core::math::{Point3, Vec3};
use ferro_core::model::annotation_tag::tag_anchor;
use ferro_core::model::dimension::{DimensionKind, DimensionReference};
use ferro_core::model::text_note::{
    display_text, text_note_type, AnnotationScope, TextCase, TextFacing, TextSizeBasis,
};
use ferro_core::model::view::{ViewType, DEFAULT_VIEW_SCALE};
use ferro_core::model::{Document, Element, ElementBody};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Warning code: a model text note with no plan view to go to (ADR 0016 §7).
pub const MODEL_TEXT_NOT_SENT: &str = "ferro.revit.model_text_not_sent";
/// Warning code: a dimension Revit cannot rebuild from references.
pub const DIMENSION_NOT_SENT: &str = "ferro.revit.dimension_not_sent";
/// Warning code: a text note or tag in a view Revit does not get yet, or a
/// tag on an element that is not sent.
pub const ANNOTATION_NOT_SENT: &str = "ferro.revit.annotation_not_sent";

/// Anchors with a Revit `Reference`: wall side faces
/// (`HostObjectUtils.GetSideFaces`), grid curves, and family instance
/// references (`FamilyInstanceReferenceType` `CenterLeftRight`, `Left`,
/// `Right`).
const SENT_ANCHORS: [&str; 6] = [
    "face_exterior",
    "face_interior",
    "datum",
    "center",
    "edge_left",
    "edge_right",
];

fn is_false(b: &bool) -> bool {
    !*b
}

/// A duplicated `TextNoteType` (`TEXT_FONT`, `TEXT_SIZE`,
/// `TEXT_STYLE_BOLD` / `ITALIC` / `UNDERLINE`, `LEADER_ARROWHEAD`,
/// `TEXT_BACKGROUND`). Height overrides get their own type
/// (`"<type> 3.5 mm"`, uid `<type uid>:<paper mm>`): Revit has no instance size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpTextNoteType {
    pub uid: String,
    pub signature: String,
    pub name: String,
    pub font: String,
    /// Paper height, feet.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// `arrow`, `dot`, `tick` or `none`.
    pub arrowhead: String,
    /// `opaque` or `transparent`.
    pub background: String,
}

/// A leader: its end and optional elbow, feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpLeader {
    pub end: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<[f64; 3]>,
}

/// `TextNote.Create(doc, planViewOfLevel, position, width, text, options)`;
/// `AddLeader` per leader; whole-text `FormattedText` bold / italic /
/// underline / all caps. `content` and `case` are stored on the element so
/// a re-sync restores them (`text` is what Revit shows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpTextNote {
    pub uid: String,
    pub signature: String,
    pub level_uid: String,
    pub type_uid: String,
    pub position: [f64; 3],
    /// Wrap width on paper, feet; `None` = no wrap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    pub text: String,
    pub content: String,
    /// `as_typed`, `upper`, `lower` or `title`.
    pub case: String,
    pub all_caps: bool,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// `left`, `center` or `right` (`HorizontalTextAlignment`).
    pub horizontal: String,
    /// `top`, `middle` or `bottom` (`VerticalTextAlignment`).
    pub vertical: String,
    /// Rotation in the plan, radians (`TextNoteOptions.Rotation`).
    pub rotation: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaders: Vec<OpLeader>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
}

/// A duplicated linear `DimensionType` (`TEXT_FONT`, `TEXT_SIZE`, bold /
/// italic / underline, tick mark by name).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpDimensionType {
    pub uid: String,
    pub signature: String,
    pub name: String,
    pub font: String,
    /// Paper height, feet.
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// `arrow`, `dot`, `tick` or `none`.
    pub tick_mark: String,
}

/// One associative reference: a sent element and its anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpDimensionReference {
    pub element_uid: String,
    pub anchor: String,
}

/// `doc.Create.NewDimension(planViewOfLevel, line, references)` from the
/// anchors' `Reference`s; then `Prefix`, `Suffix`, `ValueOverride`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpDimension {
    pub uid: String,
    pub signature: String,
    pub level_uid: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_uid: Option<String>,
    /// The dimension line, feet.
    pub line: [[f64; 3]; 2],
    pub references: Vec<OpDimensionReference>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_override: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
}

/// `IndependentTag.Create(doc, planViewOfLevel, reference, leader,
/// TM_ADDBY_CATEGORY, orientation, head)` with the first loaded tag family
/// of the category (rooms: `NewRoomTag`); leader end and elbow when free.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpAnnotationTag {
    pub uid: String,
    pub signature: String,
    pub level_uid: String,
    pub tagged_uid: String,
    /// The tagged element's `BuiltInCategory` name.
    pub category: String,
    pub head: [f64; 3],
    pub leader: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<[f64; 3]>,
    /// `TagOrientation`: `Vertical` when the text runs along plan Y.
    pub vertical: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
}

fn name_of<T: Serialize>(v: &T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn pt(p: Point3) -> [f64; 3] {
    p3(p.x, p.y, p.z)
}

/// Paper height (feet) of a text `height` (mm) on `basis` at 1 : `scale`.
fn paper_ft(height: f64, basis: TextSizeBasis, scale: u32) -> f64 {
    let mm = match basis {
        TextSizeBasis::Paper => height,
        TextSizeBasis::Model => height / f64::from(scale.max(1)),
    };
    r(ft(mm))
}

/// Plan rotation (radians) of a facing: a plane's baseline angle, 0 for a
/// camera facing.
fn rotation(facing: &TextFacing) -> f64 {
    match facing {
        TextFacing::Plane { x_dir, .. } if x_dir.x.hypot(x_dir.y) > 1e-9 => {
            (x_dir.y.atan2(x_dir.x) * 1e9).round() / 1e9
        }
        _ => 0.0,
    }
}

/// Where an annotation goes: the level uid of its Revit plan view and the
/// view's scale; `None` when it has none.
fn placement(doc: &Document, e: &Element, scope: AnnotationScope) -> Option<(String, u32)> {
    match scope {
        AnnotationScope::View(v) => {
            let ve = doc.get(v)?;
            let view = ve.as_view()?;
            ve.level_id
                .filter(|_| matches!(view.view_type, ViewType::PlanView { .. }))
                .and_then(|l| doc.get(l))
                .map(|l| (l.uid.to_string(), view.scale))
        }
        AnnotationScope::Model => e
            .level_id
            .and_then(|l| doc.get(l))
            .map(|l| (l.uid.to_string(), DEFAULT_VIEW_SCALE)),
    }
}

/// Annotation operations: `(types, annotation, warnings)`. Types go before
/// everything, annotation after every element it names; `sent` holds the
/// uids of the elements the plan sends.
pub(crate) fn annotation_ops(
    doc: &Document,
    sent: &HashSet<String>,
) -> (Vec<RevitOp>, Vec<RevitOp>, Vec<RevitOp>) {
    let mut types = Vec::new();
    let mut ops = Vec::new();
    let mut sized: HashSet<String> = HashSet::new();
    let (mut model_text, mut dims, mut other) = (0usize, 0usize, 0usize);

    for e in doc.elements() {
        match &e.body {
            ElementBody::TextNoteType(t) => types.push(RevitOp::TextNoteType(OpTextNoteType {
                uid: e.uid.to_string(),
                signature: String::new(),
                name: e.label(),
                font: t.font.clone(),
                size: paper_ft(t.height.mm(), t.size_basis, DEFAULT_VIEW_SCALE),
                bold: t.format.bold,
                italic: t.format.italic,
                underline: t.format.underline,
                arrowhead: name_of(&t.leader_arrowhead),
                background: name_of(&t.background),
            })),
            ElementBody::DimensionType(t) => types.push(RevitOp::DimensionType(OpDimensionType {
                uid: e.uid.to_string(),
                signature: String::new(),
                name: e.label(),
                font: t.font.clone(),
                size: paper_ft(t.height.mm(), t.size_basis, DEFAULT_VIEW_SCALE),
                bold: t.format.bold,
                italic: t.format.italic,
                underline: t.format.underline,
                tick_mark: name_of(&t.tick_mark),
            })),
            ElementBody::TextNote(t) => {
                let Some((level_uid, scale)) = placement(doc, e, t.scope) else {
                    match t.scope {
                        AnnotationScope::Model => model_text += 1,
                        AnnotationScope::View(_) => other += 1,
                    }
                    continue;
                };
                let (Some(ty), Some(type_el)) =
                    (text_note_type(doc, e), e.type_id.and_then(|t| doc.get(t)))
                else {
                    other += 1;
                    continue;
                };
                let format = t.format.resolve(&ty.format);
                let height = t.height.unwrap_or(ty.height).mm();
                let size = paper_ft(height, ty.size_basis, scale);
                let type_size = paper_ft(ty.height.mm(), ty.size_basis, DEFAULT_VIEW_SCALE);
                let type_uid = if (size - type_size).abs() < 1e-9 {
                    type_el.uid.to_string()
                } else {
                    let paper_mm = (size * 304.8 * 100.0).round() / 100.0;
                    let uid = format!("{}:{paper_mm}", type_el.uid);
                    if sized.insert(uid.clone()) {
                        types.push(RevitOp::TextNoteType(OpTextNoteType {
                            uid: uid.clone(),
                            signature: String::new(),
                            name: format!("{} {paper_mm} mm", type_el.label()),
                            font: ty.font.clone(),
                            size,
                            bold: ty.format.bold,
                            italic: ty.format.italic,
                            underline: ty.format.underline,
                            arrowhead: name_of(&ty.leader_arrowhead),
                            background: name_of(&ty.background),
                        }));
                    }
                    uid
                };
                let text = match format.case {
                    TextCase::Lower | TextCase::Title => display_text(&t.content, format.case),
                    TextCase::AsTyped | TextCase::Upper => t.content.clone(),
                };
                ops.push(RevitOp::TextNote(OpTextNote {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    level_uid,
                    type_uid,
                    position: pt(t.origin),
                    width: t.width.map(|w| paper_ft(w.mm(), ty.size_basis, scale)),
                    text,
                    content: t.content.clone(),
                    case: name_of(&format.case),
                    all_caps: format.case == TextCase::Upper,
                    bold: format.bold,
                    italic: format.italic,
                    underline: format.underline,
                    horizontal: name_of(&t.align.horizontal),
                    vertical: name_of(&t.align.vertical),
                    rotation: rotation(&t.facing),
                    leaders: t
                        .leaders
                        .iter()
                        .map(|l| OpLeader {
                            end: pt(l.end),
                            elbow: l.elbow.map(pt),
                        })
                        .collect(),
                    pinned: e.pinned,
                }));
            }
            ElementBody::Dimension(d) => {
                let plan = d
                    .unit_normal()
                    .is_some_and(|n| n.cross(Vec3::Z).length() < 1e-6);
                let refs: Option<Vec<OpDimensionReference>> = d
                    .references
                    .iter()
                    .map(|rf| match rf {
                        DimensionReference::Element {
                            element, anchor, ..
                        } => doc
                            .get(*element)
                            .map(|x| x.uid.to_string())
                            .filter(|u| sent.contains(u))
                            .filter(|_| SENT_ANCHORS.contains(&anchor.as_str()))
                            .map(|element_uid| OpDimensionReference {
                                element_uid,
                                anchor: anchor.clone(),
                            }),
                        DimensionReference::Point { .. } => None,
                    })
                    .collect();
                let segments = d.segments();
                let place = placement(doc, e, d.scope);
                let (Some(refs), Some((level_uid, _)), true, Some(first), Some(last)) =
                    (refs, place, plan, segments.first(), segments.last())
                else {
                    dims += 1;
                    continue;
                };
                if d.kind == DimensionKind::Angular {
                    dims += 1;
                    continue;
                }
                ops.push(RevitOp::Dimension(OpDimension {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    level_uid,
                    type_uid: e
                        .type_id
                        .and_then(|t| doc.get(t))
                        .filter(|t| matches!(t.body, ElementBody::DimensionType(_)))
                        .map(|t| t.uid.to_string()),
                    line: [pt(first[0]), pt(last[1])],
                    references: refs,
                    prefix: d.prefix.clone(),
                    suffix: d.suffix.clone(),
                    text_override: d.text_override.clone(),
                    pinned: e.pinned,
                }));
            }
            ElementBody::AnnotationTag(t) => {
                let tagged = doc
                    .get(t.tagged)
                    .filter(|x| sent.contains(&x.uid.to_string()));
                let (Some(tagged), Some((level_uid, _))) = (tagged, placement(doc, e, t.scope))
                else {
                    other += 1;
                    continue;
                };
                let along_y = rotation(&t.facing).sin().abs() > std::f64::consts::FRAC_1_SQRT_2;
                ops.push(RevitOp::AnnotationTag(OpAnnotationTag {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    level_uid,
                    tagged_uid: tagged.uid.to_string(),
                    category: tagged.category.revit_builtin().into(),
                    head: pt(t.head),
                    leader: t.leader,
                    end: t
                        .leader
                        .then(|| t.end.or_else(|| tag_anchor(tagged)))
                        .flatten()
                        .map(pt),
                    elbow: t.leader.then_some(t.elbow).flatten().map(pt),
                    vertical: along_y,
                    pinned: e.pinned,
                }));
            }
            _ => {}
        }
    }

    let mut warnings = Vec::new();
    if model_text > 0 {
        warnings.push(RevitOp::Warning {
            code: MODEL_TEXT_NOT_SENT.into(),
            message: format!(
                "{model_text} model text note(s) have no level, so no plan view to go to; they are not sent"
            ),
        });
    }
    if dims > 0 {
        warnings.push(RevitOp::Warning {
            code: DIMENSION_NOT_SENT.into(),
            message: format!(
                "{dims} dimension(s) are not sent: Revit needs references to sent walls, grids, doors or windows, in a plan"
            ),
        });
    }
    if other > 0 {
        warnings.push(RevitOp::Warning {
            code: ANNOTATION_NOT_SENT.into(),
            message: format!(
                "{other} text note(s) / tag(s) are not sent: they are in a section or 3D view, or tag an element Revit does not get"
            ),
        });
    }
    (types, ops, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::{plan, RevitRecord, RevitState};
    use ferro_core::model::{Category, ElementId};
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, name: &str, args: Value) -> ElementId {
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

    struct Fx {
        s: Session,
        level: ElementId,
        wall: ElementId,
        door: ElementId,
        plan_view: ElementId,
        section: ElementId,
    }

    fn fixture() -> Fx {
        let mut s = Session::new(Document::new("Annotated"), Box::new(SequentialIds::new(1)));
        let level = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        run(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": 3000}),
        );
        let wall = run(
            &mut s,
            "create_wall",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": level}),
        );
        let door = run(
            &mut s,
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 1500}),
        );
        let plan_view = run(
            &mut s,
            "create_view",
            json!({"name": "L1 plan", "view_type": "plan_view", "level": level, "scale": 50}),
        );
        let section = run(
            &mut s,
            "create_view",
            json!({"name": "S1", "view_type": "section_view",
                "section_plane": {"point": p(0.0, 2000.0, 0.0), "normal": p(0.0, 1.0, 0.0)}}),
        );
        Fx {
            s,
            level,
            wall,
            door,
            plan_view,
            section,
        }
    }

    fn ops(s: &Session) -> Vec<RevitOp> {
        plan(s.doc(), &RevitState::default(), None)
    }

    fn uid(s: &Session, id: ElementId) -> String {
        s.doc().get(id).unwrap().uid.to_string()
    }

    fn warning<'a>(ops: &'a [RevitOp], code: &str) -> Option<&'a str> {
        ops.iter().find_map(|o| match o {
            RevitOp::Warning { code: c, message } if c == code => Some(message.as_str()),
            _ => None,
        })
    }

    #[test]
    fn text_notes_go_to_the_plan_of_their_level_with_type_case_and_leaders() {
        let mut f = fixture();
        let view_note = run(
            &mut f.s,
            "create_text_note",
            json!({"content": "Phòng ngủ", "scope": {"view": f.plan_view}, "origin": p(1000.0, 1000.0, 0.0),
                "format": {"case": "title", "bold": true}, "align": {"horizontal": "center", "vertical": "middle"},
                "facing": {"kind": "plane", "x_dir": p(0.0, 1.0, 0.0), "up": p(-1.0, 0.0, 0.0)},
                "leaders": [{"end": p(2000.0, 0.0, 0.0), "elbow": p(1500.0, 500.0, 0.0)}]}),
        );
        let model_note = run(
            &mut f.s,
            "create_text_note",
            json!({"content": "Entrance", "scope": "model", "origin": p(3000.0, -1000.0, 0.0),
                "format": {"case": "upper"}, "height": 500}),
        );
        let ops = ops(&f.s);
        let notes: Vec<&OpTextNote> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::TextNote(t) => Some(t),
                _ => None,
            })
            .collect();
        assert_eq!(notes.len(), 2);
        let v = notes
            .iter()
            .find(|t| t.uid == uid(&f.s, view_note))
            .unwrap();
        assert_eq!(v.level_uid, uid(&f.s, f.level), "the plan view's level");
        assert_eq!(v.text, "Phòng Ngủ", "title case is sent transformed");
        assert_eq!(
            (v.content.as_str(), v.case.as_str()),
            ("Phòng ngủ", "title")
        );
        assert!(v.bold && !v.all_caps);
        assert_eq!(
            (v.horizontal.as_str(), v.vertical.as_str()),
            ("center", "middle")
        );
        assert!((v.rotation - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert_eq!(v.leaders.len(), 1);
        assert_eq!(v.leaders[0].end, p3(2000.0, 0.0, 0.0));
        assert_eq!(v.leaders[0].elbow, Some(p3(1500.0, 500.0, 0.0)));
        let note_type = v
            .type_uid
            .parse::<ferro_core::model::Uid>()
            .ok()
            .and_then(|u| f.s.doc().find_uid(u));
        assert!(
            note_type.is_some_and(|t| matches!(t.body, ElementBody::TextNoteType(_))),
            "the note's own type"
        );

        let m = notes
            .iter()
            .find(|t| t.uid == uid(&f.s, model_note))
            .unwrap();
        assert_eq!(
            m.text, "Entrance",
            "upper case goes as All Caps on the typed text"
        );
        assert!(m.all_caps);
        assert_eq!(m.rotation, 0.0, "camera facing reads in plan");
        // 500 mm model text at 1 : 100 is 5 mm on paper: its own sized type.
        assert!(m.type_uid.ends_with(":5"), "{}", m.type_uid);
        let sized = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::TextNoteType(t) if t.uid == m.type_uid => Some(t),
                _ => None,
            })
            .expect("the sized type is sent");
        assert!((sized.size - r(ft(5.0))).abs() < 1e-12);
        assert!(sized.name.ends_with(" 5 mm"), "{}", sized.name);
        // Types before notes.
        let first_note = ops
            .iter()
            .position(|o| matches!(o, RevitOp::TextNote(_)))
            .unwrap();
        let last_type = ops
            .iter()
            .rposition(|o| matches!(o, RevitOp::TextNoteType(_)))
            .unwrap();
        assert!(last_type < first_note);
        assert!(warning(&ops, MODEL_TEXT_NOT_SENT).is_none());
        assert!(warning(&ops, ANNOTATION_NOT_SENT).is_none());
    }

    #[test]
    fn dimensions_go_with_their_references_and_the_rest_is_reported() {
        let mut f = fixture();
        let faces = run(
            &mut f.s,
            "create_dimension",
            json!({"references": [
                {"kind": "element", "element": f.wall, "anchor": "face_exterior"},
                {"kind": "element", "element": f.wall, "anchor": "face_interior"}],
                "offset": 600, "prefix": "W ", "suffix": "!"}),
        );
        let door = run(
            &mut f.s,
            "create_dimension",
            json!({"references": [
                {"kind": "element", "element": f.door, "anchor": "edge_left"},
                {"kind": "element", "element": f.door, "anchor": "edge_right"}],
                "scope": {"view": f.plan_view}, "text_override": "door"}),
        );
        // Point references, a wall's location end and a tilted plane: not sent.
        run(
            &mut f.s,
            "create_dimension",
            json!({"start": p(0.0, -1000.0, 0.0), "end": p(4000.0, -1000.0, 0.0)}),
        );
        run(
            &mut f.s,
            "create_dimension",
            json!({"references": [
                {"kind": "element", "element": f.wall, "anchor": "location_start"},
                {"kind": "element", "element": f.wall, "anchor": "location_end"}]}),
        );
        let ops = ops(&f.s);
        let dims: Vec<&OpDimension> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::Dimension(d) => Some(d),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 2);
        let a = dims.iter().find(|d| d.uid == uid(&f.s, faces)).unwrap();
        assert_eq!(a.level_uid, uid(&f.s, f.level));
        assert_eq!(
            a.references
                .iter()
                .map(|r| (r.element_uid.clone(), r.anchor.as_str()))
                .collect::<Vec<_>>(),
            [
                (uid(&f.s, f.wall), "face_exterior"),
                (uid(&f.s, f.wall), "face_interior")
            ]
        );
        assert_eq!((a.prefix.as_str(), a.suffix.as_str()), ("W ", "!"));
        assert!(a.type_uid.is_some());
        let d = f.s.doc().get(faces).unwrap();
        let ElementBody::Dimension(body) = &d.body else {
            unreachable!()
        };
        let sg = body.segments();
        assert_eq!(a.line, [pt(sg[0][0]), pt(sg[0][1])]);
        let b = dims.iter().find(|d| d.uid == uid(&f.s, door)).unwrap();
        assert_eq!(b.text_override.as_deref(), Some("door"));
        assert_eq!(b.references[0].element_uid, uid(&f.s, f.door));
        // After the wall and door they name.
        let wall_at = ops
            .iter()
            .position(|o| o.uid() == uid(&f.s, f.wall))
            .unwrap();
        let door_at = ops
            .iter()
            .position(|o| o.uid() == uid(&f.s, f.door))
            .unwrap();
        let dim_at = ops
            .iter()
            .position(|o| matches!(o, RevitOp::Dimension(_)))
            .unwrap();
        assert!(wall_at < dim_at && door_at < dim_at);
        let w = warning(&ops, DIMENSION_NOT_SENT).expect("reported");
        assert!(w.starts_with("2 dimension(s)"), "{w}");
    }

    #[test]
    fn tags_name_their_element_and_category() {
        let mut f = fixture();
        let tag = run(
            &mut f.s,
            "create_annotation_tag",
            json!({"tagged": f.door, "scope": {"view": f.plan_view}, "head": p(1500.0, 800.0, 0.0), "leader": true}),
        );
        let ops = ops(&f.s);
        let t = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::AnnotationTag(t) => Some(t),
                _ => None,
            })
            .expect("a tag op");
        assert_eq!(t.uid, uid(&f.s, tag));
        assert_eq!(t.tagged_uid, uid(&f.s, f.door));
        assert_eq!(t.category, Category::Doors.revit_builtin());
        assert_eq!(t.level_uid, uid(&f.s, f.level));
        assert_eq!(t.head, p3(1500.0, 800.0, 0.0));
        assert!(t.leader && t.end.is_some() && !t.vertical);
        let door_at = ops
            .iter()
            .position(|o| o.uid() == uid(&f.s, f.door))
            .unwrap();
        let tag_at = ops
            .iter()
            .position(|o| matches!(o, RevitOp::AnnotationTag(_)))
            .unwrap();
        assert!(door_at < tag_at);
    }

    #[test]
    fn annotation_in_a_section_is_reported_not_sent() {
        let mut f = fixture();
        run(
            &mut f.s,
            "create_text_note",
            json!({"content": "Section note", "scope": {"view": f.section}, "origin": p(0.0, 2000.0, 1000.0)}),
        );
        run(
            &mut f.s,
            "create_annotation_tag",
            json!({"tagged": f.door, "scope": {"view": f.section}}),
        );
        let ops = ops(&f.s);
        assert!(!ops
            .iter()
            .any(|o| matches!(o, RevitOp::TextNote(_) | RevitOp::AnnotationTag(_))));
        let w = warning(&ops, ANNOTATION_NOT_SENT).expect("reported");
        assert!(w.starts_with("2 "), "{w}");
        assert!(
            matches!(&ops[0], RevitOp::Warning { .. }),
            "warnings come first"
        );
    }

    #[test]
    fn model_text_without_a_level_is_reported() {
        let mut s = Session::new(Document::new("Empty"), Box::new(SequentialIds::new(1)));
        run(
            &mut s,
            "create_text_note",
            json!({"content": "Site", "scope": "model", "origin": p(0.0, 0.0, 0.0)}),
        );
        let ops = ops(&s);
        let note = s
            .doc()
            .elements()
            .find(|e| matches!(e.body, ElementBody::TextNote(_)))
            .unwrap();
        assert_eq!(note.level_id, None, "no level to take");
        let w = warning(&ops, MODEL_TEXT_NOT_SENT).expect("reported");
        assert!(w.starts_with("1 model text note(s)"), "{w}");
        assert!(!ops.iter().any(|o| matches!(o, RevitOp::TextNote(_))));
    }

    #[test]
    fn unchanged_annotation_sends_nothing_and_an_edit_resends_only_it() {
        let mut f = fixture();
        let note = run(
            &mut f.s,
            "create_text_note",
            json!({"content": "A", "scope": {"view": f.plan_view}, "origin": p(0.0, 0.0, 0.0)}),
        );
        let first = ops(&f.s);
        let state = RevitState {
            elements: first
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().into(),
                    unique_id: format!("r-{}", o.uid()),
                    signature: o.signature().into(),
                })
                .collect(),
        };
        assert!(plan(f.s.doc(), &state, None)
            .iter()
            .all(|o| matches!(o, RevitOp::Warning { .. })));
        run(
            &mut f.s,
            "set_text_note",
            json!({"text_note": note, "content": "B"}),
        );
        let again = plan(f.s.doc(), &state, None);
        let changed: Vec<&str> = again
            .iter()
            .map(|o| o.uid())
            .filter(|u| !u.is_empty())
            .collect();
        assert_eq!(changed, [uid(&f.s, note)]);
    }
}

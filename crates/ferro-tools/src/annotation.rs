//! Annotation tools (ADR 0016): text notes, dimensions, annotation tags and
//! their types. Schemas, nested unit conversion and summaries.

use super::{id, length, parse_length, parse_point, point, tool};
use ferro_core::model::annotation_tag::tag_label;
use ferro_core::model::text_note::{display_text, text_note_type};
use ferro_core::model::{Document, Element, ElementBody};
use serde_json::{json, Map, Value};

const CODES_TEXT: &str = "Fails with ferro.annotation.empty_text, text_too_long (over 4096 characters), invalid_text_height (paper 0.5 to 100 mm, model 1 mm to 100 m), invalid_text_width, invalid_text_frame (x_dir / up zero or parallel), leader_too_short (an end within 0.01 mm of the text), too_many_leaders (over 16), ferro.model.not_a_view, ferro.model.wrong_type (not a text note type), ferro.model.out_of_extent.";

fn scope() -> Value {
    json!({"description": "Where it lives: {\"view\": view id} (shown only in that view, deleted with it; Revit view-specific) or \"model\" (3D, every view).", "oneOf": [
        {"type": "string", "enum": ["model"]},
        {"type": "object", "properties": {"view": id("View id")}, "required": ["view"]}]})
}

fn facing() -> Value {
    json!({"type": "object", "description": "camera: upright, always facing the screen (default). plane: lying in the plane of x_dir (baseline) and up, e.g. on a face.", "properties": {
        "kind": {"type": "string", "enum": ["camera", "plane"]},
        "x_dir": point("Baseline direction"),
        "up": point("Up direction of the letters")}, "required": ["kind"]})
}

fn format(nullable: bool) -> Value {
    let b = if nullable {
        json!(["boolean", "null"])
    } else {
        json!("boolean")
    };
    let c = if nullable {
        json!({"type": ["string", "null"], "enum": ["as_typed", "upper", "lower", "title", null], "description": "Case shown; the text itself is never rewritten"})
    } else {
        json!({"type": "string", "enum": ["as_typed", "upper", "lower", "title"], "description": "Case shown; the text itself is never rewritten"})
    };
    let note = if nullable {
        "Whole-text format overrides; null clears one (the type's value applies), omitted keeps it."
    } else {
        "Whole-text format; unset fields come from the type."
    };
    json!({"type": "object", "description": note, "properties": {
        "bold": {"type": b.clone()}, "italic": {"type": b.clone()}, "underline": {"type": b},
        "case": c}})
}

fn leaders() -> Value {
    json!({"type": "array", "maxItems": 16, "description": "Leader lines from the text (Revit leaders): free end, optional elbow.", "items": {"type": "object", "properties": {
        "end": point("Arrow end"), "elbow": point("Elbow"), "side": {"type": "string", "enum": ["left", "right", "auto"]}}, "required": ["end"]}})
}

fn align() -> Value {
    json!({"type": "object", "description": "Which point of the text box is at origin (default top left).", "properties": {
        "horizontal": {"type": "string", "enum": ["left", "center", "right"]},
        "vertical": {"type": "string", "enum": ["top", "middle", "bottom"]}}})
}

fn basis() -> Value {
    json!({"type": "string", "enum": ["paper", "model"], "description": "paper: height is the printed height (constant screen size until views have a scale). model: real height in the model."})
}

fn nullable_length(desc: &str) -> Value {
    json!({"type": ["number", "string", "null"], "description": format!("{desc}. Length: number = millimetres, or a string with units; null clears it.")})
}

fn nullable_point(desc: &str) -> Value {
    json!({"type": ["array", "null"], "items": {"type": ["number", "string"]}, "minItems": 2, "maxItems": 3, "description": format!("{desc} [x, y, z] in millimetres; null clears it.")})
}

fn references() -> Value {
    json!({"type": "array", "description": "Witness points in order: {\"kind\": \"point\", \"at\": [x, y, z]} or an associative {\"kind\": \"element\", \"element\": id, \"anchor\": name, \"at\"?: [x, y, z]}. Wall face anchors measure at `at` projected onto the wall, clamped to it (default the wall's start): give `at` for a place along the wall. Anchors: wall location_start, location_end, face_exterior, face_interior, core_exterior, core_interior; level / grid datum; door / window center, edge_left, edge_right. Aligned / linear: 2 or more (a chain); angular: 3 (vertex, then one point on each arm).", "items": {"type": "object", "properties": {
        "kind": {"type": "string", "enum": ["point", "element"]},
        "at": point("Witness point (point), or where along the wall a wall face anchor measures (element)"),
        "element": id("Referenced element"),
        "anchor": {"type": "string"}}, "required": ["kind"]}})
}

fn label() -> Value {
    json!({"type": "array", "description": "Label values in order: key = name, type_name or a parameter key (ferro.common.mark, ferro.common.type_mark…), read from the element, else its type; empty values are left out.", "items": {"type": "object", "properties": {
        "key": {"type": "string"}, "prefix": {"type": "string"}, "suffix": {"type": "string"}}, "required": ["key"]}})
}

fn frame() -> Value {
    json!({"type": "string", "enum": ["none", "box", "circle", "ellipse"]})
}

fn arrowhead() -> Value {
    json!({"type": "string", "enum": ["arrow", "dot", "tick", "none"]})
}

/// `create_text_note`.
pub(super) fn create_text_note() -> Value {
    tool("create_text_note", &format!("Place a text note (Revit Text, SketchUp text). content: plain text, \\n for new lines. Default type: \"2.5 mm\" paper text for view scope, \"Model 250 mm\" for model scope (created on first use). Format applies to the whole note. Returns {{element}}. {CODES_TEXT}"),
        json!({"content": {"type": "string"}, "scope": scope(), "origin": point("Anchor point"), "text_note_type": id("Text note type id"), "facing": facing(), "align": align(), "width": length(), "leaders": leaders(), "format": format(false), "height": length(), "name": {"type": "string"}}),
        &["content", "scope", "origin"])
}

/// `set_text_note`.
pub(super) fn set_text_note() -> Value {
    tool("set_text_note", &format!("Change a text note: any field of create_text_note; omitted fields keep their value; null clears width, height and each format field (e.g. {{\"format\": {{\"bold\": null}}}} = bold from the type). Moving goes through move_elements. Returns {{element}}. Also fails with ferro.annotation.not_a_text_note. {CODES_TEXT}"),
        json!({"text_note": id("Text note id"), "content": {"type": "string"}, "scope": scope(), "origin": point("Anchor point"), "text_note_type": id("Text note type id"), "facing": facing(), "align": align(), "width": nullable_length("Wrap width"), "leaders": leaders(), "format": format(true), "height": nullable_length("Height override")}),
        &["text_note"])
}

/// `create_text_note_type`.
pub(super) fn create_text_note_type() -> Value {
    tool("create_text_note_type", "Create a text note type (Revit TextNoteType): height, size basis (default paper), font (default the bundled Noto Sans), format, leader arrowhead, background. Returns {element}. Fails with ferro.model.invalid_name, duplicate_name, ferro.annotation.invalid_text_height.",
        json!({"name": {"type": "string"}, "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(false), "leader_arrowhead": arrowhead(), "background": {"type": "string", "enum": ["opaque", "transparent"]}}),
        &["name", "height"])
}

/// `set_text_note_type`.
pub(super) fn set_text_note_type() -> Value {
    tool("set_text_note_type", "Edit a text note type in place (Revit Edit Type): same id and uid, every note of the type follows (one undo step). Omitted fields keep their value; format fields set or null to turn off. Returns {element, instances}. Fails with ferro.model.wrong_type, invalid_name, duplicate_name, ferro.annotation.invalid_text_height (also when a note's height override does not fit a new basis).",
        json!({"text_note_type": id("Text note type id"), "name": {"type": "string"}, "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(true), "leader_arrowhead": arrowhead(), "background": {"type": "string", "enum": ["opaque", "transparent"]}}),
        &["text_note_type"])
}

/// `create_dimension`.
pub(super) fn create_dimension() -> Value {
    tool("create_dimension", "Create a dimension: either references (points or associative element anchors that follow the element) or start + end points. kind aligned (default: true distance), linear (along direction), angular. scope defaults to \"model\"; normal (the dimension plane) to +Z; offset moves the dimension line off the witness points. The value is always measured; text_override replaces it. When an anchor disappears later the dimension keeps its last points and warns ferro.annotation.dimension_reference_lost; deleting a referenced element turns its reference into a point. Wall face anchors measure at the reference's `at` projected onto the wall, clamped to it; give `at` for a place along the wall. Returns {element, values} (mm, radians for angular). Fails with ferro.annotation.invalid_dimension (too few references, coincident points within 0.01 mm, zero normal, linear without direction, unknown anchor), invalid_text_height, ferro.model.not_a_view, not_found, wrong_type, out_of_extent.",
        json!({"kind": {"type": "string", "enum": ["aligned", "linear", "angular"]}, "references": references(), "start": point("First witness point"), "end": point("Second witness point"), "scope": scope(), "normal": point("Dimension plane normal"), "direction": point("Measured direction (linear)"), "offset": length(), "dimension_type": id("Dimension type id"), "text_override": {"type": "string"}, "prefix": {"type": "string"}, "suffix": {"type": "string"}, "format": format(false), "height": length(), "name": {"type": "string"}}),
        &[])
}

/// `set_dimension`.
pub(super) fn set_dimension() -> Value {
    tool("set_dimension", "Change a dimension: any field of create_dimension except start / end; omitted fields keep their value; null clears direction, text_override, height and each format field. Returns {element, values}. Fails as create_dimension, plus ferro.model.wrong_type when it is not a dimension.",
        json!({"dimension": id("Dimension id"), "kind": {"type": "string", "enum": ["aligned", "linear", "angular"]}, "references": references(), "scope": scope(), "normal": point("Dimension plane normal"), "direction": nullable_point("Measured direction (linear)"), "offset": length(), "dimension_type": id("Dimension type id"), "text_override": {"type": ["string", "null"]}, "prefix": {"type": "string"}, "suffix": {"type": "string"}, "format": format(true), "height": nullable_length("Text height override")}),
        &["dimension"])
}

/// `create_dimension_type`.
pub(super) fn create_dimension_type() -> Value {
    tool("create_dimension_type", "Create a dimension type (Revit DimensionType): text height and basis, font, format, tick mark, witness-line gap and extension. Units and rounding come from the project units. Returns {element}. Fails with ferro.model.invalid_name, duplicate_name, ferro.annotation.invalid_text_height, invalid_dimension (negative gap or extension).",
        json!({"name": {"type": "string"}, "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(false), "tick_mark": arrowhead(), "witness_gap": length(), "witness_extension": length()}),
        &["name", "height"])
}

/// `set_dimension_type`.
pub(super) fn set_dimension_type() -> Value {
    tool("set_dimension_type", "Edit a dimension type in place: same id and uid, every dimension of the type follows. Omitted fields keep their value. Returns {element, instances}. Fails as create_dimension_type, plus ferro.model.wrong_type.",
        json!({"dimension_type": id("Dimension type id"), "name": {"type": "string"}, "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(true), "tick_mark": arrowhead(), "witness_gap": length(), "witness_extension": length()}),
        &["dimension_type"])
}

/// `create_annotation_tag`.
pub(super) fn create_annotation_tag() -> Value {
    tool("create_annotation_tag", "Tag one element (Revit Tag: door tag, room tag…): the label shows its data (default: Mark for doors / windows and most elements, Type Mark for walls, name for rooms); \"?\" while the value is empty. The tag is deleted with the element. head defaults to the centre of the element. Default type: one per category, created on first use. Returns {element}. Fails with ferro.annotation.not_taggable (types, materials, views, levels, annotation; a tag type of another category; no head and no geometry), leader_too_short, invalid_text_frame, invalid_text_height, ferro.model.not_a_view, wrong_type, not_found.",
        json!({"tagged": id("Element to tag"), "scope": scope(), "head": point("Label position"), "facing": facing(), "leader": {"type": "boolean"}, "end": point("Leader end (default: the element)"), "elbow": point("Leader elbow"), "annotation_tag_type": id("Annotation tag type id"), "format": format(false), "height": length(), "name": {"type": "string"}}),
        &["tagged", "scope"])
}

/// `create_annotation_tags`.
pub(super) fn create_annotation_tags() -> Value {
    tool("create_annotation_tags", "Tag All (Revit): tag every untagged element of the categories in a view, in one undo step; elements hidden in the view, already tagged in it or without geometry are skipped. Returns {elements} (the new tags). Fails with ferro.model.not_a_view, ferro.annotation.not_taggable.",
        json!({"view": id("View id"), "categories": {"type": "array", "items": {"type": "string"}, "description": "Categories to tag, e.g. [\"doors\", \"windows\"]"}, "leader": {"type": "boolean"}}),
        &["view", "categories"])
}

/// `set_annotation_tag`.
pub(super) fn set_annotation_tag() -> Value {
    tool("set_annotation_tag", "Change a tag: head, leader (end / elbow; null clears), facing, scope, type, format. Omitted fields keep their value. Returns {element}. Fails as create_annotation_tag, plus ferro.model.wrong_type when it is not a tag.",
        json!({"annotation_tag": id("Annotation tag id"), "head": point("Label position"), "facing": facing(), "leader": {"type": "boolean"}, "end": nullable_point("Leader end"), "elbow": nullable_point("Leader elbow"), "scope": scope(), "annotation_tag_type": id("Annotation tag type id"), "format": format(true), "height": nullable_length("Text height override")}),
        &["annotation_tag"])
}

/// `create_annotation_tag_type`.
pub(super) fn create_annotation_tag_type() -> Value {
    tool("create_annotation_tag_type", "Create an annotation tag type for one category: label keys with prefix / suffix (default as the category's default tag), text height (default 2.5 mm paper), format and frame. Returns {element}. Fails with ferro.model.invalid_name, duplicate_name, ferro.annotation.not_taggable (category or blank key), invalid_text_height.",
        json!({"name": {"type": "string"}, "tagged_category": {"type": "string", "description": "Category tagged, e.g. doors"}, "label": label(), "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(false), "frame": frame()}),
        &["name", "tagged_category"])
}

/// `set_annotation_tag_type`.
pub(super) fn set_annotation_tag_type() -> Value {
    tool("set_annotation_tag_type", "Edit an annotation tag type in place (its category stays): label, height, basis, font, format, frame. Omitted fields keep their value. Returns {element, instances}. Fails as create_annotation_tag_type, plus ferro.model.wrong_type.",
        json!({"annotation_tag_type": id("Annotation tag type id"), "name": {"type": "string"}, "label": label(), "height": length(), "size_basis": basis(), "font": {"type": "string"}, "format": format(true), "frame": frame()}),
        &["annotation_tag_type"])
}

fn convert_points(obj: &mut Map<String, Value>, fields: &[&str]) -> Result<(), String> {
    for f in fields {
        if let Some(v) = obj.get(*f).cloned().filter(|v| !v.is_null()) {
            obj.insert((*f).into(), parse_point(&v, f)?);
        }
    }
    Ok(())
}

/// Convert the nested points and lengths of annotation arguments: leader
/// ends and elbows, reference points, facing vectors, witness lengths.
pub(super) fn normalize(obj: &mut Map<String, Value>) -> Result<(), String> {
    if let Some(Value::Array(ls)) = obj.get_mut("leaders") {
        for l in ls.iter_mut() {
            if let Some(m) = l.as_object_mut() {
                convert_points(m, &["end", "elbow"])?;
            }
        }
    }
    if let Some(Value::Array(rs)) = obj.get_mut("references") {
        for r in rs.iter_mut() {
            if let Some(m) = r.as_object_mut() {
                convert_points(m, &["at"])?;
            }
        }
    }
    if let Some(Value::Object(m)) = obj.get_mut("facing") {
        convert_points(m, &["x_dir", "up"])?;
    }
    for f in ["witness_gap", "witness_extension"] {
        if let Some(v) = obj.get(f).cloned() {
            obj.insert(f.into(), json!(parse_length(&v, f)?));
        }
    }
    Ok(())
}

/// Summary fields of an annotation element (body, shown text, type).
pub(super) fn summary(doc: &Document, e: &Element, m: &mut Map<String, Value>) {
    m.insert("type".into(), json!(e.type_id));
    match &e.body {
        ElementBody::TextNote(t) => {
            let f = text_note_type(doc, e)
                .map(|ty| t.format.resolve(&ty.format))
                .unwrap_or_default();
            m.insert("text".into(), json!(display_text(&t.content, f.case)));
            m.insert("annotation".into(), json!(t));
        }
        ElementBody::Dimension(d) => {
            m.insert("values".into(), json!(d.values()));
            let labels: Vec<String> = (0..d.values().len()).map(|i| d.label(doc, i)).collect();
            m.insert("labels".into(), json!(labels));
            m.insert("annotation".into(), json!(d));
        }
        ElementBody::AnnotationTag(t) => {
            m.insert("label".into(), json!(tag_label(doc, e)));
            m.insert("annotation".into(), json!(t));
        }
        ElementBody::TextNoteType(t) => {
            m.insert("annotation".into(), json!(t));
            m.remove("type");
        }
        ElementBody::DimensionType(t) => {
            m.insert("annotation".into(), json!(t));
            m.remove("type");
        }
        ElementBody::AnnotationTagType(t) => {
            m.insert("annotation".into(), json!(t));
            m.remove("type");
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::{Document, Session};
    use serde_json::json;

    #[test]
    fn nested_points_and_lengths_take_units() {
        let args = json!({"content": "A", "scope": "model", "origin": [0, 0, "1m"],
            "leaders": [{"end": ["2m", 0], "elbow": [500, 500, 0]}],
            "facing": {"kind": "plane", "x_dir": [1, 0, 0], "up": [0, 0, 1]}});
        let n = super::super::normalize(&args).expect("normalised");
        assert_eq!(n["origin"]["z"], 1000.0);
        assert_eq!(n["leaders"][0]["end"]["x"], 2000.0);
        assert_eq!(n["facing"]["up"]["z"], 1.0);
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let cmd = AnyCommand::from_tool("create_text_note", &n).expect("command");
        s.execute(cmd, &ExecContext::user()).expect("runs");
        let d = super::super::normalize(
            &json!({"references": [{"kind": "point", "at": ["1m", 0, 0]}],
            "witness_gap": "2cm"}),
        )
        .expect("normalised");
        assert_eq!(d["references"][0]["at"]["x"], 1000.0);
        assert_eq!(d["witness_gap"], 20.0);
    }

    /// A wall face anchor measures where `at` falls along the wall: from
    /// the face at x = 3 m to a point 5 m north it is about 5 m, not the
    /// diagonal from the wall's start.
    #[test]
    fn dimension_face_anchor_measures_at_at() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let call = |s: &mut Session, name: &str, args: serde_json::Value| {
            crate::call(s, &ExecContext::user(), name, &args)
                .expect("handled")
                .unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        let wall = call(
            &mut s,
            "create_wall",
            json!({"start": [0, 0], "end": ["6m", 0], "height": "3m"}),
        )["result"]["element"]
            .clone();
        let d = call(
            &mut s,
            "create_dimension",
            json!({"references": [
                {"kind": "element", "element": wall, "anchor": "face_exterior", "at": ["3m", 0, 0]},
                {"kind": "point", "at": ["3m", "5m", 0]}]}),
        );
        let v = d["result"]["values"][0].as_f64().expect("value");
        assert!((4500.0..5500.0).contains(&v), "{v}");
    }

    #[test]
    fn every_annotation_tool_has_a_command() {
        for t in [
            super::create_text_note(),
            super::set_text_note(),
            super::create_text_note_type(),
            super::set_text_note_type(),
            super::create_dimension(),
            super::set_dimension(),
            super::create_dimension_type(),
            super::set_dimension_type(),
            super::create_annotation_tag(),
            super::create_annotation_tags(),
            super::set_annotation_tag(),
            super::create_annotation_tag_type(),
            super::set_annotation_tag_type(),
        ] {
            let name = t["name"].as_str().expect("name");
            assert!(AnyCommand::NAMES.contains(&name), "{name}");
        }
    }
}

//! Annotation tags (ADR 0016 §6, Revit `IndependentTag` / `RoomTag`): a
//! label showing data of one tagged element, drawn with an
//! [`AnnotationTagType`]. The label is derived ([`tag_label`]), never
//! stored. A tag is deleted with its tagged element.

use super::text_note::{
    check_extent, check_height, AnnotationError, AnnotationScope, TextFacing, TextFormat,
    TextFormatOverride, TextSizeBasis, DEFAULT_FONT,
};
use super::{keys, Category, Document, Element, ElementBody, ElementId};
use crate::math::{tol, Length, Point3, Transform};
use serde::{Deserialize, Serialize};

/// Label key for the element's name.
pub const LABEL_NAME: &str = "name";
/// Label key for the name of the element's type.
pub const LABEL_TYPE_NAME: &str = "type_name";

/// The frame drawn around a tag label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagFrame {
    #[default]
    None,
    Box,
    Circle,
    Ellipse,
}

/// One value of a tag label: a key (`name`, `type_name` or a parameter key,
/// read from the element, else from its type) with prefix and suffix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TagLabelPart {
    pub key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
}

impl TagLabelPart {
    /// A part showing `key` with no prefix or suffix.
    pub fn key(key: &str) -> Self {
        TagLabelPart {
            key: key.into(),
            prefix: String::new(),
            suffix: String::new(),
        }
    }
}

/// An annotation tag type (system type; category `AnnotationTags`): the
/// category it tags, its label, text settings and frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationTagType {
    /// The category of the elements this type tags.
    pub tagged_category: Category,
    pub label: Vec<TagLabelPart>,
    pub font: String,
    pub height: Length,
    pub size_basis: TextSizeBasis,
    #[serde(default)]
    pub format: TextFormat,
    #[serde(default)]
    pub frame: TagFrame,
}

impl AnnotationTagType {
    /// The default type for `target` (ADR 0016 §6): mark for doors, windows
    /// and most elements, name for rooms, type mark for walls; 2.5 mm paper
    /// text.
    pub fn default_for(target: Category) -> Self {
        let (label, frame) = match target {
            Category::Rooms => (vec![TagLabelPart::key(LABEL_NAME)], TagFrame::None),
            Category::Walls => (vec![TagLabelPart::key(keys::TYPE_MARK)], TagFrame::Box),
            Category::Doors | Category::Windows => {
                (vec![TagLabelPart::key(keys::MARK)], TagFrame::Circle)
            }
            _ => (vec![TagLabelPart::key(keys::MARK)], TagFrame::Box),
        };
        AnnotationTagType {
            tagged_category: target,
            label,
            font: DEFAULT_FONT.into(),
            height: Length::from_mm(2.5),
            size_basis: TextSizeBasis::Paper,
            format: TextFormat::default(),
            frame,
        }
    }

    /// Fails with `ferro.annotation.invalid_text_height`, or
    /// `ferro.annotation.not_taggable` when `target` cannot be tagged or the
    /// label has no part or a blank key.
    pub fn validate(&self) -> Result<(), AnnotationError> {
        check_height(self.height, self.size_basis)?;
        if !is_taggable_category(self.tagged_category) {
            return Err(AnnotationError::new(
                "ferro.annotation.not_taggable",
                format!("{} cannot be tagged", self.tagged_category),
            ));
        }
        if self.label.is_empty() || self.label.iter().any(|p| p.key.trim().is_empty()) {
            return Err(AnnotationError::new(
                "ferro.annotation.not_taggable",
                "a tag label needs at least one key, none blank",
            ));
        }
        Ok(())
    }
}

/// Name of the default tag type for `target`, e.g. `"Doors Tag"`.
pub fn default_type_name(target: Category) -> String {
    let s = target.to_string();
    let words: Vec<String> = s
        .split('_')
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect();
    format!("{} Tag", words.join(" "))
}

/// An annotation tag (category `AnnotationTags`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationTag {
    /// The tagged element (an element reference, not a host).
    pub tagged: ElementId,
    pub scope: AnnotationScope,
    /// Label position, mm.
    pub head: Point3,
    #[serde(default)]
    pub facing: TextFacing,
    /// Whether a leader is drawn from the head.
    #[serde(default)]
    pub leader: bool,
    /// Free leader end, mm; `None` = the tagged element's location.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Point3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<Point3>,
    #[serde(default, skip_serializing_if = "TextFormatOverride::is_empty")]
    pub format: TextFormatOverride,
    /// Text height override, mm; `None` = the type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Length>,
}

impl AnnotationTag {
    /// Placement points: head, then elbow and end when set.
    pub fn points(&self) -> Vec<Point3> {
        let mut v = vec![self.head];
        v.extend(self.elbow);
        v.extend(self.end);
        v
    }

    /// Fails with `ferro.annotation.invalid_text_frame`,
    /// `ferro.annotation.invalid_text_height`,
    /// `ferro.annotation.leader_too_short` (end or elbow within `VERTEX_TOL`
    /// of the head) or `ferro.model.out_of_extent`.
    pub fn validate(&self, basis: TextSizeBasis) -> Result<(), AnnotationError> {
        self.facing.validate()?;
        if let Some(h) = self.height {
            check_height(h, basis)?;
        }
        for p in self.elbow.iter().chain(self.end.iter()) {
            if p.distance_to(self.head) <= tol::VERTEX_TOL {
                return Err(AnnotationError::new(
                    "ferro.annotation.leader_too_short",
                    "a leader point must be more than 0.01 mm from the tag head",
                ));
            }
        }
        check_extent(&self.points())
    }

    /// Apply a rigid transform to the head, leader points and facing.
    pub fn transform(&mut self, t: &Transform) {
        self.head = t.apply(self.head);
        self.end = self.end.map(|p| t.apply(p));
        self.elbow = self.elbow.map(|p| t.apply(p));
        self.facing = self.facing.transformed(t);
    }
}

/// `true` for categories whose elements can be tagged: elements placed in
/// the model (not types, materials, phases, views, design options, levels
/// or other annotation).
pub fn is_taggable_category(c: Category) -> bool {
    !c.is_annotation()
        && !matches!(
            c,
            Category::Levels
                | Category::Materials
                | Category::Phases
                | Category::Views
                | Category::DesignOptions
        )
}

/// `true` when `e` can be tagged: a placed element of a taggable category.
pub fn is_taggable(e: &Element) -> bool {
    is_taggable_category(e.category) && !e.is_definition()
}

/// Where a tag on `e` points by default: the centre of its bounding box;
/// `None` when it has no geometry.
pub fn tag_anchor(e: &Element) -> Option<Point3> {
    let b = e.bounding_box()?;
    Some(Point3::midpoint(b.min, b.max))
}

/// Tags of `element`: they are deleted with it.
pub fn tags_of(doc: &Document, element: ElementId) -> Vec<ElementId> {
    doc.by_category(Category::AnnotationTags)
        .filter(|e| matches!(&e.body, ElementBody::AnnotationTag(t) if t.tagged == element))
        .map(|e| e.id)
        .collect()
}

/// The value of label key `key` on `e`: `name`, `type_name`, else the
/// parameter on the element, else on its type; empty when unset.
pub fn label_value(doc: &Document, e: &Element, key: &str) -> String {
    let ty = e.type_id.and_then(|t| doc.get(t));
    match key {
        LABEL_NAME => e.name.clone().unwrap_or_default(),
        LABEL_TYPE_NAME => ty.and_then(|t| t.name.clone()).unwrap_or_default(),
        _ => e
            .param(key)
            .or_else(|| ty.and_then(|t| t.param(key)))
            .map(|v| v.display())
            .unwrap_or_default(),
    }
}

/// The label a tag shows (derived): each part's prefix + value + suffix,
/// parts with an empty value left out, joined by spaces; `"?"` when every
/// value is empty or the tag has no type (Revit shows `?`).
pub fn tag_label(doc: &Document, tag: &Element) -> String {
    let ElementBody::AnnotationTag(t) = &tag.body else {
        return String::new();
    };
    let (Some(e), Some(ty)) = (doc.get(t.tagged), annotation_tag_type(doc, tag)) else {
        return "?".into();
    };
    let parts: Vec<String> = ty
        .label
        .iter()
        .filter_map(|p| {
            let v = label_value(doc, e, &p.key);
            (!v.is_empty()).then(|| format!("{}{}{}", p.prefix, v, p.suffix))
        })
        .collect();
    if parts.is_empty() {
        "?".into()
    } else {
        parts.join(" ")
    }
}

/// The tag type of `tag`, if it has one.
pub fn annotation_tag_type<'a>(doc: &'a Document, tag: &Element) -> Option<&'a AnnotationTagType> {
    match doc.get(tag.type_id?).map(|t| &t.body) {
        Some(ElementBody::AnnotationTagType(t)) => Some(t),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_types_and_names() {
        assert_eq!(default_type_name(Category::Doors), "Doors Tag");
        assert_eq!(
            default_type_name(Category::StructuralColumns),
            "Structural Columns Tag"
        );
        let d = AnnotationTagType::default_for(Category::Doors);
        assert_eq!(d.label[0].key, keys::MARK);
        assert!(d.validate().is_ok());
        let w = AnnotationTagType::default_for(Category::Walls);
        assert_eq!(w.label[0].key, keys::TYPE_MARK);
        assert_eq!(
            AnnotationTagType::default_for(Category::Rooms).label[0].key,
            LABEL_NAME
        );
        let v = AnnotationTagType::default_for(Category::Views);
        assert_eq!(
            v.validate().unwrap_err().code,
            "ferro.annotation.not_taggable"
        );
    }

    #[test]
    fn taggable_categories() {
        assert!(is_taggable_category(Category::Doors));
        assert!(is_taggable_category(Category::Forms));
        assert!(!is_taggable_category(Category::TextNotes));
        assert!(!is_taggable_category(Category::AnnotationTags));
        assert!(!is_taggable_category(Category::Levels));
        assert!(!is_taggable_category(Category::Views));
    }
}

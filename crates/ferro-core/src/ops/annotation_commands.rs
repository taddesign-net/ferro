//! Annotation commands (ADR 0016 §4): text notes, dimensions, annotation
//! tags and their system types (type edits follow ADR 0018: the type keeps
//! its id and uid, omitted fields keep their value).
//!
//! Lengths are mm, points mm. A type left out is the document's default of
//! the right size basis, created on first use (text: "2.5 mm", "3.5 mm",
//! "5 mm" paper and "Model 250 mm"; dimensions: "Linear 2.5 mm" and
//! "Model 250 mm"; tags: one per tagged category).

use super::{CommandError, Transaction};
use crate::math::{Length, Point3, Vec3};
use crate::model::annotation_tag::{
    default_type_name, is_taggable, is_taggable_category, tag_anchor, AnnotationTag,
    AnnotationTagType, TagFrame, TagLabelPart,
};
use crate::model::dimension::{
    anchors_for, resolve_anchor, Dimension, DimensionKind, DimensionReference, DimensionType,
    DEFAULT_DIMENSION_TYPES,
};
use crate::model::text_note::{
    check_height, clean_content, level_for_z, AnnotationError, AnnotationScope, Arrowhead, Leader,
    TextAlign, TextBackground, TextCase, TextFacing, TextFormat, TextFormatOverride, TextNote,
    TextNoteType, TextSizeBasis, DEFAULT_MODEL_TYPE, DEFAULT_PAPER_TYPES,
};
use crate::model::{Category, Element, ElementBody, ElementId};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

use super::commands::{Command, CommandOutput};

/// A missing key means "leave unchanged", `null` means "clear".
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn ae(e: AnnotationError) -> CommandError {
    CommandError::new(e.code, e.message)
}

fn ae_on(id: ElementId) -> impl Fn(AnnotationError) -> CommandError {
    move |e| ae(e).on(id)
}

/// Changes to a [`TextFormatOverride`]: a value sets the override, `null`
/// clears it (the type's value applies), a missing key keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextFormatPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub bold: Option<Option<bool>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub italic: Option<Option<bool>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub underline: Option<Option<bool>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub case: Option<Option<TextCase>>,
}

impl TextFormatPatch {
    fn apply(&self, f: &mut TextFormatOverride) {
        if let Some(v) = self.bold {
            f.bold = v;
        }
        if let Some(v) = self.italic {
            f.italic = v;
        }
        if let Some(v) = self.underline {
            f.underline = v;
        }
        if let Some(v) = self.case {
            f.case = v;
        }
    }
    fn apply_full(&self, f: &mut TextFormat) {
        let mut o = TextFormatOverride::default();
        self.apply(&mut o);
        *f = o.resolve(f);
    }
}

// ------------------------------------------------------------------ shared

fn check_scope(tx: &Transaction, scope: AnnotationScope) -> Result<(), CommandError> {
    if let AnnotationScope::View(v) = scope {
        if tx.element(v)?.as_view().is_none() {
            return Err(err("ferro.model.not_a_view", format!("{v} is not a view")).on(v));
        }
    }
    Ok(())
}

/// The level of a model annotation placed at `p`; none for view scope.
fn scope_level(tx: &Transaction, scope: AnnotationScope, p: Point3) -> Option<ElementId> {
    match scope {
        AnnotationScope::Model => level_for_z(tx.doc(), p.z),
        AnnotationScope::View(_) => None,
    }
}

fn check_type_name(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
    same_kind: impl Fn(&ElementBody) -> bool,
) -> Result<String, CommandError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(err(
            "ferro.model.invalid_name",
            "a type name cannot be blank",
        ));
    }
    if tx
        .doc()
        .elements()
        .any(|e| same_kind(&e.body) && e.name.as_deref() == Some(n) && Some(e.id) != except)
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{n:?} already exists"),
        ));
    }
    Ok(n.to_string())
}

fn instances(tx: &Transaction, ty: ElementId) -> usize {
    tx.doc()
        .elements()
        .filter(|e| e.type_id == Some(ty) && e.id != ty)
        .count()
}

fn set_type_id(tx: &mut Transaction, id: ElementId, ty: ElementId) -> Result<(), CommandError> {
    tx.modify(id, |e| {
        e.type_id = Some(ty);
        Ok(())
    })
}

fn is_text_type(b: &ElementBody) -> bool {
    matches!(b, ElementBody::TextNoteType(_))
}
fn is_dimension_type(b: &ElementBody) -> bool {
    matches!(b, ElementBody::DimensionType(_))
}
fn is_tag_type(b: &ElementBody) -> bool {
    matches!(b, ElementBody::AnnotationTagType(_))
}

/// A text note type by id, or `ferro.model.wrong_type`.
fn text_type(tx: &Transaction, id: ElementId) -> Result<TextNoteType, CommandError> {
    match &tx.element(id)?.body {
        ElementBody::TextNoteType(t) => Ok(t.clone()),
        _ => Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not a text note type"),
        )
        .on(id)),
    }
}

fn dimension_type(tx: &Transaction, id: ElementId) -> Result<DimensionType, CommandError> {
    match &tx.element(id)?.body {
        ElementBody::DimensionType(t) => Ok(t.clone()),
        _ => Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not a dimension type"),
        )
        .on(id)),
    }
}

fn tag_type(tx: &Transaction, id: ElementId) -> Result<AnnotationTagType, CommandError> {
    match &tx.element(id)?.body {
        ElementBody::AnnotationTagType(t) => Ok(t.clone()),
        _ => Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not an annotation tag type"),
        )
        .on(id)),
    }
}

/// The first type (lowest id) of a kind with this basis, or the defaults
/// created now.
fn default_type(
    tx: &mut Transaction,
    basis: TextSizeBasis,
    dimension: bool,
) -> Result<ElementId, CommandError> {
    let found = tx.doc().elements().find(|e| match &e.body {
        ElementBody::TextNoteType(t) => !dimension && t.size_basis == basis,
        ElementBody::DimensionType(t) => dimension && t.size_basis == basis,
        _ => false,
    });
    if let Some(e) = found {
        return Ok(e.id);
    }
    let named = |tx: &Transaction, n: &str| {
        tx.doc().elements().any(|e| {
            e.name.as_deref() == Some(n)
                && if dimension {
                    is_dimension_type(&e.body)
                } else {
                    is_text_type(&e.body)
                }
        })
    };
    let mut first = None;
    if dimension {
        for (n, h, b) in DEFAULT_DIMENSION_TYPES.iter().filter(|t| t.2 == basis) {
            if named(tx, n) {
                continue;
            }
            let id = tx.create(
                Category::Dimensions,
                Some((*n).into()),
                None,
                ElementBody::DimensionType(DimensionType::new(*h, *b)),
            )?;
            first.get_or_insert(id);
        }
    } else {
        let list: Vec<(&str, f64)> = match basis {
            TextSizeBasis::Paper => DEFAULT_PAPER_TYPES.to_vec(),
            TextSizeBasis::Model => vec![DEFAULT_MODEL_TYPE],
        };
        for (n, h) in list {
            if named(tx, n) {
                continue;
            }
            let id = tx.create(
                Category::TextNotes,
                Some(n.into()),
                None,
                ElementBody::TextNoteType(TextNoteType::new(h, basis)),
            )?;
            first.get_or_insert(id);
        }
    }
    first.ok_or_else(|| {
        err(
            "ferro.model.duplicate_name",
            "the default type names are taken by types of another size basis",
        )
    })
}

/// The tag type for `target`: the first whose target it is, or a default
/// created now.
fn default_tag_type(tx: &mut Transaction, target: Category) -> Result<ElementId, CommandError> {
    let found = tx.doc().elements().find(
        |e| matches!(&e.body, ElementBody::AnnotationTagType(t) if t.tagged_category == target),
    );
    if let Some(e) = found {
        return Ok(e.id);
    }
    let mut name = default_type_name(target);
    let mut n = 2;
    while tx
        .doc()
        .elements()
        .any(|e| is_tag_type(&e.body) && e.name.as_deref() == Some(name.as_str()))
    {
        name = format!("{} {n}", default_type_name(target));
        n += 1;
    }
    tx.create(
        Category::AnnotationTags,
        Some(name),
        None,
        ElementBody::AnnotationTagType(AnnotationTagType::default_for(target)),
    )
}

// --------------------------------------------------------------- text notes

/// Create a text note type (ADR 0016 §3.1). `size_basis` defaults to paper.
/// Fails with `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.annotation.invalid_text_height`. Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTextNoteType {
    pub name: String,
    pub height: Length,
    #[serde(default)]
    pub size_basis: TextSizeBasis,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormat>,
    #[serde(default)]
    pub leader_arrowhead: Option<Arrowhead>,
    #[serde(default)]
    pub background: Option<TextBackground>,
}

impl Command for CreateTextNoteType {
    const NAME: &'static str = "create_text_note_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = check_type_name(tx, &self.name, None, is_text_type)?;
        check_height(self.height, self.size_basis).map_err(ae)?;
        let mut t = TextNoteType::new(self.height.mm(), self.size_basis);
        t.height = self.height;
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        t.format = self.format.unwrap_or_default();
        t.leader_arrowhead = self.leader_arrowhead.unwrap_or_default();
        t.background = self.background.unwrap_or_default();
        let id = tx.create(
            Category::TextNotes,
            Some(name),
            None,
            ElementBody::TextNoteType(t),
        )?;
        Ok(json!({ "element": id }))
    }
}

fn clean_font(f: &str) -> Result<String, CommandError> {
    let f = f.trim();
    if f.is_empty() || f.chars().count() > 256 {
        return Err(err(
            "ferro.model.invalid_name",
            "a font name is 1 to 256 characters",
        ));
    }
    Ok(f.to_string())
}

/// Edit a text note type in place (ADR 0018): omitted fields keep their
/// value; `format` fields set, or `null` to turn off. Instance height
/// overrides must fit the (new) basis. Fails with `ferro.model.wrong_type`,
/// `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.annotation.invalid_text_height`. Returns `{element, instances}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetTextNoteType {
    pub text_note_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub size_basis: Option<TextSizeBasis>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormatPatch>,
    #[serde(default)]
    pub leader_arrowhead: Option<Arrowhead>,
    #[serde(default)]
    pub background: Option<TextBackground>,
}

impl Command for SetTextNoteType {
    const NAME: &'static str = "set_text_note_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.text_note_type;
        let mut t = text_type(tx, id)?;
        let name = match &self.name {
            Some(n) => Some(check_type_name(tx, n, Some(id), is_text_type)?),
            None => None,
        };
        if let Some(h) = self.height {
            t.height = h;
        }
        if let Some(b) = self.size_basis {
            t.size_basis = b;
        }
        check_height(t.height, t.size_basis).map_err(ae_on(id))?;
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        if let Some(p) = &self.format {
            p.apply_full(&mut t.format);
        }
        if let Some(a) = self.leader_arrowhead {
            t.leader_arrowhead = a;
        }
        if let Some(b) = self.background {
            t.background = b;
        }
        let users: Vec<Element> = tx
            .doc()
            .elements()
            .filter(|e| e.type_id == Some(id))
            .cloned()
            .collect();
        for u in &users {
            if let ElementBody::TextNote(n) = &u.body {
                n.validate(t.size_basis).map_err(ae_on(u.id))?;
            }
        }
        tx.modify(id, |e| {
            e.body = ElementBody::TextNoteType(t);
            if let Some(n) = name {
                e.name = Some(n);
            }
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": instances(tx, id) }))
    }
}

/// Create a text note (ADR 0016 §3). `scope` is `{"view": id}` or
/// `"model"`; `text_note_type` defaults to the paper "2.5 mm" type for view
/// scope and the "Model 250 mm" type for model scope. Fails with
/// `ferro.annotation.empty_text`, `text_too_long`, `invalid_text_height`,
/// `invalid_text_width`, `invalid_text_frame`, `leader_too_short`,
/// `too_many_leaders`, `ferro.model.not_a_view`, `ferro.model.wrong_type`,
/// `ferro.model.out_of_extent`. Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTextNote {
    pub content: String,
    pub scope: AnnotationScope,
    pub origin: Point3,
    #[serde(default)]
    pub text_note_type: Option<ElementId>,
    #[serde(default)]
    pub facing: Box<TextFacing>,
    #[serde(default)]
    pub align: TextAlign,
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub leaders: Vec<Leader>,
    #[serde(default)]
    pub format: TextFormatOverride,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateTextNote {
    const NAME: &'static str = "create_text_note";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_scope(tx, self.scope)?;
        let ty = match self.text_note_type {
            Some(t) => {
                text_type(tx, t)?;
                t
            }
            None => default_type(tx, self.scope.default_basis(), false)?,
        };
        let basis = text_type(tx, ty)?.size_basis;
        let note = TextNote {
            content: clean_content(&self.content).map_err(ae)?,
            scope: self.scope,
            origin: self.origin,
            facing: *self.facing,
            align: self.align,
            width: self.width,
            leaders: self.leaders.clone(),
            format: self.format,
            height: self.height,
        };
        note.validate(basis).map_err(ae)?;
        let level = scope_level(tx, self.scope, self.origin);
        let id = tx.create(
            Category::TextNotes,
            self.name.clone(),
            level,
            ElementBody::TextNote(note),
        )?;
        set_type_id(tx, id, ty)?;
        Ok(json!({ "element": id }))
    }
}

/// Change a text note (ADR 0016 §4). Omitted fields keep their value;
/// `null` clears `width`, `height` and each `format` field (the type's value
/// applies). Fails as `create_text_note`, plus
/// `ferro.annotation.not_a_text_note`. Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetTextNote {
    pub text_note: ElementId,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub text_note_type: Option<ElementId>,
    #[serde(default)]
    pub scope: Option<AnnotationScope>,
    #[serde(default)]
    pub origin: Option<Point3>,
    #[serde(default)]
    pub facing: Option<Box<TextFacing>>,
    #[serde(default)]
    pub align: Option<TextAlign>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub width: Option<Option<Length>>,
    #[serde(default)]
    pub leaders: Option<Vec<Leader>>,
    #[serde(default)]
    pub format: Option<TextFormatPatch>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub height: Option<Option<Length>>,
}

impl Command for SetTextNote {
    const NAME: &'static str = "set_text_note";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.text_note;
        let e = tx.element(id)?;
        let ElementBody::TextNote(mut n) = e.body.clone() else {
            return Err(err(
                "ferro.annotation.not_a_text_note",
                format!("{} is not a text note", e.label()),
            )
            .on(id));
        };
        let mut ty = e.type_id;
        if let Some(t) = self.text_note_type {
            text_type(tx, t)?;
            ty = Some(t);
        }
        if let Some(c) = &self.content {
            n.content = clean_content(c).map_err(ae_on(id))?;
        }
        if let Some(s) = self.scope {
            check_scope(tx, s)?;
            n.scope = s;
        }
        if let Some(o) = self.origin {
            n.origin = o;
        }
        if let Some(f) = &self.facing {
            n.facing = **f;
        }
        if let Some(a) = self.align {
            n.align = a;
        }
        if let Some(w) = self.width {
            n.width = w;
        }
        if let Some(l) = &self.leaders {
            n.leaders = l.clone();
        }
        if let Some(p) = &self.format {
            p.apply(&mut n.format);
        }
        if let Some(h) = self.height {
            n.height = h;
        }
        let ty = match ty {
            Some(t) => t,
            None => default_type(tx, n.scope.default_basis(), false)?,
        };
        let basis = text_type(tx, ty)?.size_basis;
        n.validate(basis).map_err(ae_on(id))?;
        let level = scope_level(tx, n.scope, n.origin);
        tx.modify(id, |e| {
            e.body = ElementBody::TextNote(n);
            e.type_id = Some(ty);
            e.level_id = level;
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

// --------------------------------------------------------------- dimensions

/// Create a dimension type (ADR 0016 §5.4). `size_basis` defaults to paper.
/// Fails with `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.annotation.invalid_text_height`,
/// `ferro.annotation.invalid_dimension` (negative gap or extension).
/// Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateDimensionType {
    pub name: String,
    pub height: Length,
    #[serde(default)]
    pub size_basis: TextSizeBasis,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormat>,
    #[serde(default)]
    pub tick_mark: Option<Arrowhead>,
    #[serde(default)]
    pub witness_gap: Option<Length>,
    #[serde(default)]
    pub witness_extension: Option<Length>,
}

impl Command for CreateDimensionType {
    const NAME: &'static str = "create_dimension_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = check_type_name(tx, &self.name, None, is_dimension_type)?;
        let mut t = DimensionType::new(self.height.mm(), self.size_basis);
        t.height = self.height;
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        t.format = self.format.unwrap_or_default();
        if let Some(m) = self.tick_mark {
            t.tick_mark = m;
        }
        if let Some(g) = self.witness_gap {
            t.witness_gap = g;
        }
        if let Some(x) = self.witness_extension {
            t.witness_extension = x;
        }
        t.validate().map_err(ae)?;
        let id = tx.create(
            Category::Dimensions,
            Some(name),
            None,
            ElementBody::DimensionType(t),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a dimension type in place (ADR 0018). Fails as
/// `create_dimension_type`, plus `ferro.model.wrong_type`. Returns
/// `{element, instances}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetDimensionType {
    pub dimension_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub size_basis: Option<TextSizeBasis>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormatPatch>,
    #[serde(default)]
    pub tick_mark: Option<Arrowhead>,
    #[serde(default)]
    pub witness_gap: Option<Length>,
    #[serde(default)]
    pub witness_extension: Option<Length>,
}

impl Command for SetDimensionType {
    const NAME: &'static str = "set_dimension_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.dimension_type;
        let mut t = dimension_type(tx, id)?;
        let name = match &self.name {
            Some(n) => Some(check_type_name(tx, n, Some(id), is_dimension_type)?),
            None => None,
        };
        if let Some(h) = self.height {
            t.height = h;
        }
        if let Some(b) = self.size_basis {
            t.size_basis = b;
        }
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        if let Some(p) = &self.format {
            p.apply_full(&mut t.format);
        }
        if let Some(m) = self.tick_mark {
            t.tick_mark = m;
        }
        if let Some(g) = self.witness_gap {
            t.witness_gap = g;
        }
        if let Some(x) = self.witness_extension {
            t.witness_extension = x;
        }
        t.validate().map_err(ae_on(id))?;
        let users: Vec<Element> = tx
            .doc()
            .elements()
            .filter(|e| e.type_id == Some(id))
            .cloned()
            .collect();
        for u in &users {
            if let ElementBody::Dimension(d) = &u.body {
                d.validate(t.size_basis).map_err(ae_on(u.id))?;
            }
        }
        tx.modify(id, |e| {
            e.body = ElementBody::DimensionType(t);
            if let Some(n) = name {
                e.name = Some(n);
            }
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": instances(tx, id) }))
    }
}

/// Resolve the anchors of element references (their `at` is filled in).
/// Fails with `ferro.model.not_found` or `ferro.annotation.invalid_dimension`
/// (an anchor the element does not have, or cannot place now).
fn resolve_references(
    tx: &Transaction,
    refs: &[DimensionReference],
) -> Result<Vec<DimensionReference>, CommandError> {
    let mut out = Vec::with_capacity(refs.len());
    for r in refs {
        match r {
            DimensionReference::Point { .. } => out.push(r.clone()),
            DimensionReference::Element {
                element,
                anchor,
                at,
            } => {
                let e = tx.element(*element)?;
                if !anchors_for(tx.doc(), e).contains(&anchor.as_str()) {
                    return Err(err(
                        "ferro.annotation.invalid_dimension",
                        format!(
                            "{} has no anchor {anchor:?} (it has: {})",
                            e.label(),
                            anchors_for(tx.doc(), e).join(", ")
                        ),
                    )
                    .on(*element));
                }
                let p = resolve_anchor(tx.doc(), *element, anchor, *at).ok_or_else(|| {
                    err(
                        "ferro.annotation.invalid_dimension",
                        format!("{anchor} of {} cannot be placed now", e.label()),
                    )
                    .on(*element)
                })?;
                out.push(DimensionReference::Element {
                    element: *element,
                    anchor: anchor.clone(),
                    at: p,
                });
            }
        }
    }
    Ok(out)
}

/// Create a dimension (ADR 0003 §2, ADR 0016 §5). Either `references`
/// (`{"kind": "point", "at": [x, y, z]}` or `{"kind": "element", "element":
/// id, "anchor": "location_start"}`) or, as ADR 0003, `start` + `end`.
/// `scope` defaults to `"model"`, `normal` to +Z, `kind` to `aligned`.
/// A wall face anchor measures at the reference's `at` projected onto the
/// wall, clamped to it (default the origin): give `at` for a place along
/// the wall.
/// Fails with `ferro.annotation.invalid_dimension`,
/// `ferro.annotation.invalid_text_height`, `ferro.model.not_a_view`,
/// `ferro.model.wrong_type`, `ferro.model.not_found`,
/// `ferro.model.out_of_extent`. Returns `{element, values}` (mm, or radians
/// for angular).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateDimension {
    #[serde(default)]
    pub kind: DimensionKind,
    #[serde(default)]
    pub references: Option<Vec<DimensionReference>>,
    #[serde(default)]
    pub start: Option<Point3>,
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default = "model_scope")]
    pub scope: AnnotationScope,
    #[serde(default)]
    pub normal: Option<Box<Vec3>>,
    #[serde(default)]
    pub direction: Option<Box<Vec3>>,
    #[serde(default)]
    pub offset: Length,
    #[serde(default)]
    pub dimension_type: Option<ElementId>,
    #[serde(flatten)]
    pub text: Box<DimensionText>,
}

/// The text fields of `create_dimension` (and its name).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DimensionText {
    #[serde(default)]
    pub text_override: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub suffix: Option<String>,
    #[serde(default)]
    pub format: TextFormatOverride,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub name: Option<String>,
}

fn model_scope() -> AnnotationScope {
    AnnotationScope::Model
}

impl Command for CreateDimension {
    const NAME: &'static str = "create_dimension";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_scope(tx, self.scope)?;
        let refs = match (&self.references, self.start, self.end) {
            (Some(r), None, None) => r.clone(),
            (None, Some(a), Some(b)) => vec![
                DimensionReference::Point { at: a },
                DimensionReference::Point { at: b },
            ],
            _ => {
                return Err(err(
                    "ferro.annotation.invalid_dimension",
                    "give either references or start and end",
                ))
            }
        };
        let ty = match self.dimension_type {
            Some(t) => {
                dimension_type(tx, t)?;
                t
            }
            None => default_type(tx, self.scope.default_basis(), true)?,
        };
        let basis = dimension_type(tx, ty)?.size_basis;
        let d = Dimension {
            kind: self.kind,
            references: resolve_references(tx, &refs)?,
            scope: self.scope,
            normal: self.normal.as_deref().copied().unwrap_or(Vec3::Z),
            direction: self.direction.as_deref().copied(),
            offset: self.offset,
            text_override: self.text.text_override.clone(),
            prefix: self.text.prefix.clone().unwrap_or_default(),
            suffix: self.text.suffix.clone().unwrap_or_default(),
            format: self.text.format,
            height: self.text.height,
        };
        d.validate(basis).map_err(ae)?;
        let values = d.values();
        let level = scope_level(tx, self.scope, d.points()[0]);
        let id = tx.create(
            Category::Dimensions,
            self.text.name.clone(),
            level,
            ElementBody::Dimension(d),
        )?;
        set_type_id(tx, id, ty)?;
        Ok(json!({ "element": id, "values": values }))
    }
}

/// Change a dimension (ADR 0016 §5). Omitted fields keep their value;
/// `null` clears `direction`, `text_override`, `height` and each `format`
/// field. Fails as `create_dimension`, plus `ferro.model.wrong_type` when
/// `dimension` is not a dimension. Returns `{element, values}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetDimension {
    pub dimension: ElementId,
    #[serde(default)]
    pub kind: Option<DimensionKind>,
    #[serde(default)]
    pub references: Option<Vec<DimensionReference>>,
    #[serde(default)]
    pub scope: Option<AnnotationScope>,
    #[serde(default)]
    pub normal: Option<Vec3>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub direction: Option<Option<Vec3>>,
    #[serde(default)]
    pub offset: Option<Length>,
    #[serde(default)]
    pub dimension_type: Option<ElementId>,
    #[serde(flatten)]
    pub text: Box<DimensionTextPatch>,
}

/// The text fields of `set_dimension`: a missing key keeps the value,
/// `null` clears `text_override`, `height` and each `format` field.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct DimensionTextPatch {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub text_override: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<TextFormatPatch>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub height: Option<Option<Length>>,
}

impl Command for SetDimension {
    const NAME: &'static str = "set_dimension";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.dimension;
        let e = tx.element(id)?;
        let ElementBody::Dimension(mut d) = e.body.clone() else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{} is not a dimension", e.label()),
            )
            .on(id));
        };
        let mut ty = e.type_id;
        if let Some(t) = self.dimension_type {
            dimension_type(tx, t)?;
            ty = Some(t);
        }
        if let Some(k) = self.kind {
            d.kind = k;
        }
        if let Some(r) = &self.references {
            d.references = resolve_references(tx, r)?;
        }
        if let Some(s) = self.scope {
            check_scope(tx, s)?;
            d.scope = s;
        }
        if let Some(n) = self.normal {
            d.normal = n;
        }
        if let Some(v) = self.direction {
            d.direction = v;
        }
        if let Some(o) = self.offset {
            d.offset = o;
        }
        let text = &self.text;
        if let Some(t) = &text.text_override {
            d.text_override = t.clone();
        }
        if let Some(p) = &text.prefix {
            d.prefix = p.clone();
        }
        if let Some(s) = &text.suffix {
            d.suffix = s.clone();
        }
        if let Some(p) = &text.format {
            p.apply(&mut d.format);
        }
        if let Some(h) = text.height {
            d.height = h;
        }
        let ty = match ty {
            Some(t) => t,
            None => default_type(tx, d.scope.default_basis(), true)?,
        };
        let basis = dimension_type(tx, ty)?.size_basis;
        d.validate(basis).map_err(ae_on(id))?;
        let values = d.values();
        let level = scope_level(tx, d.scope, d.points()[0]);
        tx.modify(id, |e| {
            e.body = ElementBody::Dimension(d);
            e.type_id = Some(ty);
            e.level_id = level;
            Ok(())
        })?;
        Ok(json!({ "element": id, "values": values }))
    }
}

// --------------------------------------------------------------------- tags

/// Create an annotation tag type (ADR 0016 §6). `label` defaults to the
/// category's default (mark, type mark for walls, name for rooms),
/// `height` to 2.5 mm, `size_basis` to paper. Fails with
/// `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.annotation.invalid_text_height`, `ferro.annotation.not_taggable`.
/// Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAnnotationTagType {
    pub name: String,
    pub tagged_category: Category,
    #[serde(default)]
    pub label: Option<Vec<TagLabelPart>>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub size_basis: Option<TextSizeBasis>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormat>,
    #[serde(default)]
    pub frame: Option<TagFrame>,
}

impl Command for CreateAnnotationTagType {
    const NAME: &'static str = "create_annotation_tag_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = check_type_name(tx, &self.name, None, is_tag_type)?;
        let mut t = AnnotationTagType::default_for(self.tagged_category);
        if let Some(l) = &self.label {
            t.label = l.clone();
        }
        if let Some(h) = self.height {
            t.height = h;
        }
        if let Some(b) = self.size_basis {
            t.size_basis = b;
        }
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        if let Some(f) = self.format {
            t.format = f;
        }
        if let Some(f) = self.frame {
            t.frame = f;
        }
        t.validate().map_err(ae)?;
        let id = tx.create(
            Category::AnnotationTags,
            Some(name),
            None,
            ElementBody::AnnotationTagType(t),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit an annotation tag type in place (ADR 0018); its tagged category
/// does not change. Fails as `create_annotation_tag_type`, plus
/// `ferro.model.wrong_type`. Returns `{element, instances}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAnnotationTagType {
    pub annotation_tag_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub label: Option<Vec<TagLabelPart>>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub size_basis: Option<TextSizeBasis>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub format: Option<TextFormatPatch>,
    #[serde(default)]
    pub frame: Option<TagFrame>,
}

impl Command for SetAnnotationTagType {
    const NAME: &'static str = "set_annotation_tag_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.annotation_tag_type;
        let mut t = tag_type(tx, id)?;
        let name = match &self.name {
            Some(n) => Some(check_type_name(tx, n, Some(id), is_tag_type)?),
            None => None,
        };
        if let Some(l) = &self.label {
            t.label = l.clone();
        }
        if let Some(h) = self.height {
            t.height = h;
        }
        if let Some(b) = self.size_basis {
            t.size_basis = b;
        }
        if let Some(f) = &self.font {
            t.font = clean_font(f)?;
        }
        if let Some(p) = &self.format {
            p.apply_full(&mut t.format);
        }
        if let Some(f) = self.frame {
            t.frame = f;
        }
        t.validate().map_err(ae_on(id))?;
        let users: Vec<Element> = tx
            .doc()
            .elements()
            .filter(|e| e.type_id == Some(id))
            .cloned()
            .collect();
        for u in &users {
            if let ElementBody::AnnotationTag(g) = &u.body {
                g.validate(t.size_basis).map_err(ae_on(u.id))?;
            }
        }
        tx.modify(id, |e| {
            e.body = ElementBody::AnnotationTagType(t);
            if let Some(n) = name {
                e.name = Some(n);
            }
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": instances(tx, id) }))
    }
}

/// The tagged element, checked: exists and taggable.
fn taggable(tx: &Transaction, id: ElementId) -> Result<Element, CommandError> {
    let e = tx.element(id)?;
    if !is_taggable(e) {
        return Err(err(
            "ferro.annotation.not_taggable",
            format!("{} cannot be tagged", e.label()),
        )
        .on(id));
    }
    Ok(e.clone())
}

/// The tag type for `e`: `given` (checked: a tag type of `e`'s category)
/// or the category's default.
fn tag_type_for(
    tx: &mut Transaction,
    e: &Element,
    given: Option<ElementId>,
) -> Result<(ElementId, AnnotationTagType), CommandError> {
    let id = match given {
        Some(t) => t,
        None => default_tag_type(tx, e.category)?,
    };
    let t = tag_type(tx, id)?;
    if t.tagged_category != e.category {
        return Err(err(
            "ferro.annotation.not_taggable",
            format!(
                "tag type {id} tags {}, not {}",
                t.tagged_category, e.category
            ),
        )
        .on(e.id));
    }
    Ok((id, t))
}

/// Create an annotation tag on one element (ADR 0016 §6). `head` defaults
/// to the centre of the tagged element's bounding box; `scope` is
/// `{"view": id}` or `"model"`. Fails with `ferro.annotation.not_taggable`
/// (types, materials, views, levels, annotation; a tag type of another
/// category; no head and no geometry), `leader_too_short`,
/// `invalid_text_frame`, `invalid_text_height`, `ferro.model.not_a_view`,
/// `ferro.model.wrong_type`, `ferro.model.not_found`. Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAnnotationTag {
    pub tagged: ElementId,
    pub scope: AnnotationScope,
    #[serde(default)]
    pub head: Option<Point3>,
    #[serde(default)]
    pub facing: Box<TextFacing>,
    #[serde(default)]
    pub leader: bool,
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default)]
    pub elbow: Option<Point3>,
    #[serde(default)]
    pub annotation_tag_type: Option<ElementId>,
    #[serde(default)]
    pub format: TextFormatOverride,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateAnnotationTag {
    const NAME: &'static str = "create_annotation_tag";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_scope(tx, self.scope)?;
        let e = taggable(tx, self.tagged)?;
        let head = self.head.or_else(|| tag_anchor(&e)).ok_or_else(|| {
            err(
                "ferro.annotation.not_taggable",
                format!("{} has no geometry: give the tag a head", e.label()),
            )
            .on(e.id)
        })?;
        let (ty, t) = tag_type_for(tx, &e, self.annotation_tag_type)?;
        let tag = AnnotationTag {
            tagged: e.id,
            scope: self.scope,
            head,
            facing: *self.facing,
            leader: self.leader,
            end: self.end,
            elbow: self.elbow,
            format: self.format,
            height: self.height,
        };
        tag.validate(t.size_basis).map_err(ae)?;
        let level = scope_level(tx, self.scope, head);
        let id = tx.create(
            Category::AnnotationTags,
            self.name.clone(),
            level,
            ElementBody::AnnotationTag(tag),
        )?;
        set_type_id(tx, id, ty)?;
        Ok(json!({ "element": id }))
    }
}

/// Tag every untagged element of `categories` in a view (Revit *Tag All*),
/// in one transaction: elements hidden in the view, already tagged in it or
/// without geometry are skipped. Fails with `ferro.model.not_a_view`,
/// `ferro.annotation.not_taggable` (a category that cannot be tagged).
/// Returns `{elements}` (the new tags).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateAnnotationTags {
    pub view: ElementId,
    pub categories: Vec<Category>,
    #[serde(default)]
    pub leader: bool,
}

impl Command for CreateAnnotationTags {
    const NAME: &'static str = "create_annotation_tags";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_scope(tx, AnnotationScope::View(self.view))?;
        if let Some(c) = self.categories.iter().find(|c| !is_taggable_category(**c)) {
            return Err(err(
                "ferro.annotation.not_taggable",
                format!("{c} cannot be tagged"),
            ));
        }
        let view = tx.element(self.view)?.as_view().cloned();
        let tagged: Vec<ElementId> = tx
            .doc()
            .elements()
            .filter_map(|e| match &e.body {
                ElementBody::AnnotationTag(t) if t.scope == AnnotationScope::View(self.view) => {
                    Some(t.tagged)
                }
                _ => None,
            })
            .collect();
        let todo: Vec<(Element, Point3)> = tx
            .doc()
            .elements()
            .filter(|e| self.categories.contains(&e.category) && is_taggable(e))
            .filter(|e| !tagged.contains(&e.id))
            .filter(|e| !view.as_ref().is_some_and(|v| v.hides(e.id)))
            .filter_map(|e| tag_anchor(e).map(|p| (e.clone(), p)))
            .collect();
        let mut created = Vec::with_capacity(todo.len());
        for (e, head) in todo {
            let (ty, _) = tag_type_for(tx, &e, None)?;
            let id = tx.create(
                Category::AnnotationTags,
                None,
                None,
                ElementBody::AnnotationTag(AnnotationTag {
                    tagged: e.id,
                    scope: AnnotationScope::View(self.view),
                    head,
                    facing: TextFacing::Camera,
                    leader: self.leader,
                    end: None,
                    elbow: None,
                    format: TextFormatOverride::default(),
                    height: None,
                }),
            )?;
            set_type_id(tx, id, ty)?;
            created.push(id);
        }
        Ok(json!({ "elements": created }))
    }
}

/// Change an annotation tag: head, leader (`end` / `elbow`, `null` clears),
/// facing, scope, type, format. Omitted fields keep their value. Fails as
/// `create_annotation_tag`, plus `ferro.model.wrong_type` when
/// `annotation_tag` is not a tag. Returns `{element}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetAnnotationTag {
    pub annotation_tag: ElementId,
    #[serde(default)]
    pub head: Option<Point3>,
    #[serde(default)]
    pub facing: Option<Box<TextFacing>>,
    #[serde(default)]
    pub leader: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub end: Option<Option<Point3>>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub elbow: Option<Option<Point3>>,
    #[serde(default)]
    pub scope: Option<AnnotationScope>,
    #[serde(default)]
    pub annotation_tag_type: Option<ElementId>,
    #[serde(default)]
    pub format: Option<TextFormatPatch>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub height: Option<Option<Length>>,
}

impl Command for SetAnnotationTag {
    const NAME: &'static str = "set_annotation_tag";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.annotation_tag;
        let el = tx.element(id)?.clone();
        let ElementBody::AnnotationTag(mut t) = el.body.clone() else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{} is not an annotation tag", el.label()),
            )
            .on(id));
        };
        let tagged = tx.element(t.tagged)?.clone();
        let given = self.annotation_tag_type.or(el.type_id);
        let (ty, tt) = tag_type_for(tx, &tagged, given)?;
        if let Some(h) = self.head {
            t.head = h;
        }
        if let Some(f) = &self.facing {
            t.facing = **f;
        }
        if let Some(l) = self.leader {
            t.leader = l;
        }
        if let Some(e) = self.end {
            t.end = e;
        }
        if let Some(e) = self.elbow {
            t.elbow = e;
        }
        if let Some(s) = self.scope {
            check_scope(tx, s)?;
            t.scope = s;
        }
        if let Some(p) = &self.format {
            p.apply(&mut t.format);
        }
        if let Some(h) = self.height {
            t.height = h;
        }
        t.validate(tt.size_basis).map_err(ae_on(id))?;
        let level = scope_level(tx, t.scope, t.head);
        tx.modify(id, |e| {
            e.body = ElementBody::AnnotationTag(t);
            e.type_id = Some(ty);
            e.level_id = level;
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

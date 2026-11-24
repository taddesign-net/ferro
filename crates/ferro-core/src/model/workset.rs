//! Worksets (ADR 0020 §2, phase 1): the user worksets of a project and the
//! workset every element belongs to.
//!
//! A [`Workset`] is the body of an element of category `Worksets` (Revit:
//! a user workset of the `WorksetTable`). Elements of model categories
//! point at one through `Element::workset`; views, view annotation,
//! families and project standards belong to *derived* worksets that are
//! never stored ([`workset_of`]). A document without worksets carries no
//! workset data.

use super::{Category, Document, Element, ElementBody, ElementId};
use serde::{Deserialize, Serialize};

/// A user workset (Revit user-created workset). Its name is the element's
/// `name`. Worksets are ordered by `order` (then id); the commands keep
/// `order` equal to the position `0..n`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workset {
    pub order: u32,
    /// Shown in views that do not override it (Revit *Visible in all
    /// views*).
    #[serde(default = "yes")]
    pub visible_by_default: bool,
    /// The workset elements go to when no other is named; exactly one
    /// workset of a workshared document has it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_default: bool,
}

fn yes() -> bool {
    true
}

/// Kind of workset (Revit workset kinds). Only `User` worksets are
/// elements; the others are derived by [`workset_of`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorksetKind {
    User,
    View,
    Family,
    Standards,
}

/// The workset an element belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum WorksetRef {
    /// A user workset element; `None` in a document without worksets.
    User(Option<ElementId>),
    /// The view workset of a view ("View: <name>").
    View(ElementId),
    /// The family workset of a loaded family ("Family: <name>").
    Family(ElementId),
    /// "Project Standards": types, materials, phases, option sets, user
    /// worksets.
    Standards,
}

impl WorksetRef {
    /// The kind of this workset.
    pub fn kind(&self) -> WorksetKind {
        match self {
            WorksetRef::User(_) => WorksetKind::User,
            WorksetRef::View(_) => WorksetKind::View,
            WorksetRef::Family(_) => WorksetKind::Family,
            WorksetRef::Standards => WorksetKind::Standards,
        }
    }
}

/// How a view colours elements by worksharing data (Revit *Worksharing
/// Display*, ADR 0020 §2.8). Phase 1 draws `off` and `worksets`; the
/// others need a central (phase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorksharingDisplay {
    #[default]
    Off,
    Worksets,
    CheckoutStatus,
    Owners,
    ModelUpdates,
}

impl WorksharingDisplay {
    /// All modes, in menu order.
    pub const ALL: [WorksharingDisplay; 5] = [
        WorksharingDisplay::Off,
        WorksharingDisplay::CheckoutStatus,
        WorksharingDisplay::Owners,
        WorksharingDisplay::ModelUpdates,
        WorksharingDisplay::Worksets,
    ];

    /// `true` for the default mode (left out of files).
    pub fn is_off(&self) -> bool {
        *self == WorksharingDisplay::Off
    }

    /// `true` for the modes that read ownership from a central (phase 2).
    pub fn needs_central(self) -> bool {
        matches!(
            self,
            WorksharingDisplay::CheckoutStatus
                | WorksharingDisplay::Owners
                | WorksharingDisplay::ModelUpdates
        )
    }

    /// Label for menus (Revit names).
    pub fn label(self) -> &'static str {
        match self {
            WorksharingDisplay::Off => "Off",
            WorksharingDisplay::Worksets => "Worksets",
            WorksharingDisplay::CheckoutStatus => "Checkout Status",
            WorksharingDisplay::Owners => "Owners",
            WorksharingDisplay::ModelUpdates => "Model Updates",
        }
    }
}

/// A view's override of one workset's visibility (Revit *Visibility /
/// Graphics › Worksets*: *Show* / *Hide*; an absent entry is *Use Global
/// Setting*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorksetVisibility {
    pub workset: ElementId,
    pub shown: bool,
}

/// `true` for bodies that are project standards (types, materials,
/// phases, option sets and options, worksets).
fn is_standard(body: &ElementBody) -> bool {
    matches!(
        body,
        ElementBody::Material(_)
            | ElementBody::WallType(_)
            | ElementBody::FloorType(_)
            | ElementBody::Phase(_)
            | ElementBody::OptionSet(_)
            | ElementBody::DesignOption(_)
            | ElementBody::ColumnType(_)
            | ElementBody::BeamType(_)
            | ElementBody::RoofType(_)
            | ElementBody::CeilingType(_)
            | ElementBody::StairType(_)
            | ElementBody::RailingType(_)
            | ElementBody::TextNoteType(_)
            | ElementBody::DimensionType(_)
            | ElementBody::AnnotationTagType(_)
            | ElementBody::FoundationType(_)
            | ElementBody::MepCurveType(_)
            | ElementBody::MepSystemType(_)
            | ElementBody::Workset(_)
    )
}

/// The workset `e` belongs to (ADR 0020 §2.2), the one place the rule is
/// written: a view and its view-scope annotation → its view workset; a
/// family and its types → the family workset; other definitions →
/// standards; everything else → its user workset (`e.workset`).
pub fn workset_of(e: &Element) -> WorksetRef {
    if e.as_view().is_some() {
        return WorksetRef::View(e.id);
    }
    if let Some(v) = super::text_note::annotation_scope(e).and_then(|s| s.view()) {
        return WorksetRef::View(v);
    }
    match &e.body {
        ElementBody::Family(_) => WorksetRef::Family(e.id),
        ElementBody::FamilyType(t) => WorksetRef::Family(t.family),
        b if is_standard(b) => WorksetRef::Standards,
        _ => WorksetRef::User(e.workset),
    }
}

/// `true` when `e` takes a user workset (`Element::workset` is set for it
/// in a workshared document).
pub fn takes_user_workset(e: &Element) -> bool {
    matches!(workset_of(e), WorksetRef::User(_))
}

impl Element {
    /// The workset body, if this is a `Worksets` element.
    pub fn as_workset(&self) -> Option<&Workset> {
        match &self.body {
            ElementBody::Workset(w) => Some(w),
            _ => None,
        }
    }
}

impl Document {
    /// The user worksets in order (by `order`, then id). Empty in a
    /// document that is not workshared.
    pub fn worksets(&self) -> Vec<&Element> {
        let mut v: Vec<&Element> = self
            .by_category(Category::Worksets)
            .filter(|e| e.as_workset().is_some())
            .collect();
        v.sort_by_key(|e| (e.as_workset().map(|w| w.order).unwrap_or(u32::MAX), e.id));
        v
    }

    /// `true` once the document has a user workset.
    pub fn is_workshared(&self) -> bool {
        self.by_category(Category::Worksets).next().is_some()
    }

    /// The default workset (the one marked `is_default`, else the first);
    /// `None` when the document is not workshared.
    pub fn default_workset(&self) -> Option<ElementId> {
        let ws = self.worksets();
        ws.iter()
            .find(|e| e.as_workset().is_some_and(|w| w.is_default))
            .or(ws.first())
            .map(|e| e.id)
    }

    /// Whether elements of workset `ws` are shown in view `view`: the
    /// view's override, else the workset's `visible_by_default`. Unknown
    /// worksets are shown.
    pub fn workset_shown_in(&self, view: &super::View, ws: ElementId) -> bool {
        if let Some(o) = view.workset_visibility.iter().find(|o| o.workset == ws) {
            return o.shown;
        }
        self.get(ws)
            .and_then(|e| e.as_workset())
            .is_none_or(|w| w.visible_by_default)
    }
}

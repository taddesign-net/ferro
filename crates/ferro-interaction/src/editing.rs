//! Editing state (ADR 0010 §8, ADR 0030 amendment 1, ADR 0038 §5): what a
//! double-click or *Edit Type* is editing, which elements can be picked
//! meanwhile, and the element types that Type editing lists.

use ferro_core::model::{Category, Document, Element, ElementBody, ElementId};

/// What a double-click is editing (Form, Type or Element editing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditState {
    /// A Form is edited in place: faces / edges / corners pick, drawing
    /// tools draw into it (SketchUp group editing).
    Form(ElementId),
    /// A `FamilyType` is edited: its instances highlighted, the rest
    /// ghosted, the Type panel lists the category's types.
    Type {
        /// Category of the edited type's instances (walls, floors, …).
        category: Category,
        /// The edited type element.
        type_id: ElementId,
    },
    /// Any other element edited in place: selected with its grips, the
    /// rest ghosted.
    Element(ElementId),
}

/// Categories whose elements have types today (system family types,
/// D-70). Doors and windows have none yet.
pub const TYPED_CATEGORIES: [Category; 2] = [Category::Walls, Category::Floors];

/// Whether `e` is a type of `category` (a wall type for walls, a floor
/// type for floors).
pub fn is_type_of(e: &Element, category: Category) -> bool {
    matches!(
        (category, &e.body),
        (Category::Walls, ElementBody::WallType(_)) | (Category::Floors, ElementBody::FloorType(_))
    )
}

/// The category whose types `e` is one of, if `e` is a type.
pub fn type_category(e: &Element) -> Option<Category> {
    TYPED_CATEGORIES.into_iter().find(|c| is_type_of(e, *c))
}

/// Whether `e` can take a type of `category` (`set_element_type`): a
/// parametric wall / floor, or a Form classified as that category.
pub fn takes_type_of(e: &Element, category: Category) -> bool {
    match (&e.body, category) {
        (ElementBody::Wall(_), Category::Walls) | (ElementBody::Floor(_), Category::Floors) => true,
        (ElementBody::Form(_), c) => e.category == c && TYPED_CATEGORIES.contains(&c),
        _ => false,
    }
}

/// Double-click: Form editing for a Form, Element editing for any other
/// element with geometry (ADR 0030 amendment 1 §1), Type editing for a
/// type or a typed element without geometry. *Edit Type* opens Type
/// editing ([`type_target`]).
pub fn edit_target(doc: &Document, element: ElementId) -> Option<EditState> {
    let e = doc.get(element)?;
    if e.as_form().is_some() || type_category(e).is_some() {
        return typed_target(doc, element);
    }
    if e.geometry().is_some() && !e.is_definition() {
        return Some(EditState::Element(element));
    }
    typed_target(doc, element)
}

/// The Type editing that *Edit Type* opens for `element`, if it is typed.
pub fn type_target(doc: &Document, element: ElementId) -> Option<EditState> {
    match typed_target(doc, element)? {
        t @ EditState::Type { .. } => Some(t),
        _ => None,
    }
}

/// Form or Type editing for `element`, if it is a Form or typed.
fn typed_target(doc: &Document, element: ElementId) -> Option<EditState> {
    let e = doc.get(element)?;
    if e.as_form().is_some() {
        return Some(EditState::Form(element));
    }
    if let Some(category) = type_category(e) {
        return Some(EditState::Type {
            category,
            type_id: element,
        });
    }
    let category = TYPED_CATEGORIES
        .into_iter()
        .find(|c| takes_type_of(e, *c))?;
    let type_id = e
        .type_id
        .filter(|t| doc.get(*t).is_some_and(|t| is_type_of(t, category)))?;
    Some(EditState::Type { category, type_id })
}

/// Whether `element` may be picked while `editing`: the edited Form or
/// element, or an instance of the edited type. Anything when not editing.
pub fn editable(doc: &Document, editing: Option<EditState>, element: ElementId) -> bool {
    match editing {
        None => true,
        Some(EditState::Form(f)) | Some(EditState::Element(f)) => element == f,
        Some(EditState::Type { type_id, .. }) => {
            doc.get(element).is_some_and(|e| e.type_id == Some(type_id))
        }
    }
}

/// The element whose vertices, edges and faces are picked while
/// `editing`: a Form in Form editing or an element with geometry in
/// Element editing (ADR 0030 §2).
pub fn sub_editing(doc: &Document, editing: Option<EditState>) -> Option<ElementId> {
    match editing? {
        EditState::Form(e) | EditState::Element(e) => doc.get(e)?.geometry().map(|_| e),
        EditState::Type { .. } => None,
    }
}

/// Whether the edited type or element still exists (undo or a delete can
/// take it away; editing then ends).
pub fn still_there(doc: &Document, editing: EditState) -> bool {
    match editing {
        EditState::Type { category, type_id } => {
            doc.get(type_id).is_some_and(|e| is_type_of(e, category))
        }
        EditState::Form(e) | EditState::Element(e) => doc.contains(e),
    }
}

//! Openings read in their host wall's terms (ADR 0013 §8.4): a door or
//! window is either an `Opening` body (files before the migration) or a
//! wall-hosted `FamilyInstance` of category `Doors` or `Windows` whose
//! family has a host cut.

use super::bim::OpeningKind;
use super::family::{keys, FamilyHost};
use super::{family_instance, family_type, Category, Document, Element, ElementBody, ElementId};

/// A door or window placed in a wall, in the wall's frame (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpeningSize {
    pub kind: OpeningKind,
    /// The host wall, if any.
    pub host: Option<ElementId>,
    /// Distance along the host's location curve from its start to the
    /// opening centre (mm).
    pub position: f64,
    pub width: f64,
    pub height: f64,
    /// Bottom of the opening above the wall base (mm).
    pub sill: f64,
}

/// The kind of a door or window element: an `Opening` body, or a family
/// instance of category `Doors` / `Windows` hosted by walls with a host cut.
pub fn opening_kind(doc: &Document, e: &Element) -> Option<OpeningKind> {
    match &e.body {
        ElementBody::Opening(o) => Some(o.kind),
        ElementBody::FamilyInstance(_) => {
            let def = family_type::definition_of(doc, e)?;
            if def.host != FamilyHost::Wall || def.host_cut.is_none() {
                return None;
            }
            match e.category {
                Category::Doors => Some(OpeningKind::Door),
                Category::Windows => Some(OpeningKind::Window),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The placement and size of a door or window, or `None` for any other
/// element.
pub fn opening_size(doc: &Document, e: &Element) -> Option<OpeningSize> {
    let kind = opening_kind(doc, e)?;
    match &e.body {
        ElementBody::Opening(o) => Some(OpeningSize {
            kind,
            host: e.host_id,
            position: o.position.mm(),
            width: o.width.mm(),
            height: o.height.mm(),
            sill: o.sill.mm(),
        }),
        ElementBody::FamilyInstance(fi) => {
            let def = family_type::definition_of(doc, e);
            let (width, height) = match def.and_then(|d| d.direct_opening_size()) {
                Some(size) => size,
                None => (
                    family_type::length_by_key(doc, e, keys::WIDTH)?,
                    family_type::length_by_key(doc, e, keys::HEIGHT)?,
                ),
            };
            Some(OpeningSize {
                kind,
                host: e.host_id,
                position: fi.host.as_ref().map_or(0.0, |h| h.position.x),
                width,
                height,
                sill: family_instance::offset_of(def, e),
            })
        }
        _ => None,
    }
}

/// The doors and windows hosted by `wall`, in id order.
pub fn openings_of(doc: &Document, wall: ElementId) -> Vec<(ElementId, OpeningSize)> {
    doc.elements()
        .filter(|e| e.host_id == Some(wall))
        .filter_map(|e| Some((e.id, opening_size(doc, e)?)))
        .collect()
}

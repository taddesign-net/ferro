//! The `FamilyType` body (ADR 0013 §1): one named type of a loaded family
//! (Revit `FamilySymbol`). Its type parameter values are the element's
//! `params`, keyed by the family parameter keys; its name is the element
//! name.

use super::family::{Family, FamilyDefinition, FamilyInputs};
use super::{Document, Element, ElementBody, ElementId};
use serde::{Deserialize, Serialize};

/// A type of a loaded family; `family` is the `Family` element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyType {
    pub family: ElementId,
}

impl Element {
    /// The family body, if this is a `Family` element.
    pub fn as_family(&self) -> Option<&Family> {
        match &self.body {
            ElementBody::Family(f) => Some(&**f),
            _ => None,
        }
    }

    /// The family type body, if this is a `FamilyType` element.
    pub fn as_family_type(&self) -> Option<&FamilyType> {
        match &self.body {
            ElementBody::FamilyType(t) => Some(t),
            _ => None,
        }
    }
}

/// The family definition of a `Family`, `FamilyType` or `FamilyInstance`
/// element; `None` for anything else or a broken reference.
pub fn definition_of<'a>(doc: &'a Document, e: &'a Element) -> Option<&'a FamilyDefinition> {
    match &e.body {
        ElementBody::Family(f) => Some(&f.family),
        ElementBody::FamilyType(t) => doc.get(t.family)?.as_family().map(|f| &f.family),
        ElementBody::FamilyInstance(_) => {
            let t = doc.get(e.type_id?)?;
            definition_of(doc, t)
        }
        _ => None,
    }
}

/// The `Family` element id of a type or an instance.
pub fn family_of(doc: &Document, e: &Element) -> Option<ElementId> {
    match &e.body {
        ElementBody::Family(_) => Some(e.id),
        ElementBody::FamilyType(t) => Some(t.family),
        ElementBody::FamilyInstance(_) => family_of(doc, doc.get(e.type_id?)?),
        _ => None,
    }
}

/// The types of a family, in id order.
pub fn types_of(doc: &Document, family: ElementId) -> Vec<&Element> {
    doc.elements()
        .filter(|e| e.as_family_type().is_some_and(|t| t.family == family))
        .collect()
}

/// The values a placement of `instance` regenerates from: its own
/// parameters and its type's.
pub fn inputs_of(doc: &Document, instance: &Element) -> FamilyInputs {
    let type_values = instance
        .type_id
        .and_then(|t| doc.get(t))
        .map(|t| t.params.clone())
        .unwrap_or_default();
    FamilyInputs {
        type_values,
        instance_values: instance.params.clone(),
    }
}

/// The evaluated parameters of a type or an instance (by parameter name);
/// `None` when it has no family or does not regenerate.
pub fn evaluated(
    doc: &Document,
    e: &Element,
) -> Option<std::collections::BTreeMap<String, super::family::Evaluated>> {
    let def = definition_of(doc, e)?;
    let inputs = match &e.body {
        ElementBody::FamilyType(_) => FamilyInputs {
            type_values: e.params.clone(),
            instance_values: Default::default(),
        },
        ElementBody::FamilyInstance(_) => inputs_of(doc, e),
        _ => FamilyInputs::default(),
    };
    super::family::evaluate_parameters(def, &inputs).ok()
}

/// A length parameter of a type or an instance, read by key (mm).
pub fn length_by_key(doc: &Document, e: &Element, key: &str) -> Option<f64> {
    let def = definition_of(doc, e)?;
    let name = &def.parameter_by_key(key)?.name;
    evaluated(doc, e)?.get(name)?.mm()
}

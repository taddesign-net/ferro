//! Project parameters in IFC (ADR 0004 §2.3, ADR 0029 §3): each value of a
//! key with a project definition goes into a property set. A definition's
//! `ifc` mapping names the set and property; otherwise the set is named after
//! the definition's group as Revit's IFC export names it ("Phasing",
//! "Construction", "Identity Data"…) and the property is the key.

use super::{derived, f, ids, s, Writer};
use ferro_core::math::QuantitySpec;
use ferro_core::model::{Document, Element, ParamValue, ParameterDefinition, ParameterGroup};
use std::collections::BTreeMap;

/// Property set of a group's parameters: the group's title in Revit's
/// Properties palette, as Revit's IFC export writes it. Stable export
/// strings: never renamed.
pub(crate) fn group_property_set(g: ParameterGroup) -> &'static str {
    match g {
        ParameterGroup::Constraints => "Constraints",
        ParameterGroup::Construction => "Construction",
        ParameterGroup::Graphics => "Graphics",
        ParameterGroup::Text => "Text",
        ParameterGroup::Materials => "Materials and Finishes",
        ParameterGroup::Dimensions => "Dimensions",
        ParameterGroup::Structural => "Structural",
        ParameterGroup::Mep => "Mechanical",
        ParameterGroup::Analysis => "Energy Analysis",
        ParameterGroup::IdentityData => "Identity Data",
        ParameterGroup::Phasing => "Phasing",
        ParameterGroup::Data => "Other",
    }
}

/// `true` when the document defines project parameters (their quantities
/// may need the SI property units).
pub(super) fn has_project_parameters(doc: &Document) -> bool {
    !doc.project().parameter_definitions.is_empty()
}

/// The IFC value of a parameter (`IFCLABEL('x')`, `IFCLENGTHMEASURE(3.)`…)
/// in the file's units: mm, m², m³, rad, otherwise SI. `None` when it cannot
/// be written (not finite).
fn value(doc: &Document, v: &ParamValue) -> Option<String> {
    match v {
        ParamValue::Integer(i) => Some(format!("IFCINTEGER({i})")),
        ParamValue::Bool(b) => Some(format!("IFCBOOLEAN(.{}.)", if *b { "T" } else { "F" })),
        ParamValue::Text(t) => Some(format!("IFCTEXT({})", s(t))),
        ParamValue::Tags(t) => Some(format!("IFCTEXT({})", s(&t.join(", ")))),
        ParamValue::ElementRef(id) => doc
            .get(*id)
            .map(|e| format!("IFCIDENTIFIER({})", s(&e.uid.to_string()))),
        q => {
            let (spec, x) = q.as_quantity()?;
            let x = match spec {
                QuantitySpec::Area => x / 1e6,
                QuantitySpec::Volume => x / 1e9,
                _ => x,
            };
            x.is_finite()
                .then(|| format!("{}({})", spec.ifc_measure().to_uppercase(), f(x)))
        }
    }
}

/// Property sets of `e`'s project parameter values as (set name, entity), in
/// name order; empty when it has none. Their GlobalIds derive from the
/// element uid and the set name.
pub(super) fn property_sets(w: &mut Writer, doc: &Document, e: &Element) -> Vec<(String, usize)> {
    let defs: BTreeMap<&str, &ParameterDefinition> = doc
        .project()
        .parameter_definitions
        .iter()
        .map(|d| (d.key.as_str(), d))
        .collect();
    if defs.is_empty() {
        return Vec::new();
    }
    let mut sets: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (key, v) in &e.params {
        let Some(d) = defs.get(key.as_str()) else {
            continue;
        };
        let Some(value) = value(doc, v) else { continue };
        let (set, property) = match &d.ifc {
            Some(m) => (m.property_set.clone(), m.property.clone()),
            None => (group_property_set(d.group).to_string(), key.clone()),
        };
        let p = w.add(format!(
            "IFCPROPERTYSINGLEVALUE({},$,{value},$)",
            s(&property)
        ));
        sets.entry(set).or_default().push(p);
    }
    sets.into_iter()
        .map(|(name, props)| {
            let ps = w.add(format!(
                "IFCPROPERTYSET({},$,{},$,({}))",
                s(&derived(&format!("parampset:{}:{name}", e.uid))),
                s(&name),
                ids(&props)
            ));
            (name, ps)
        })
        .collect()
}

/// Property sets of `e`'s project parameters, attached to the product `id`.
pub(super) fn relate(w: &mut Writer, doc: &Document, e: &Element, id: usize) {
    for (name, ps) in property_sets(w, doc, e) {
        w.add(format!(
            "IFCRELDEFINESBYPROPERTIES({},$,$,$,(#{id}),#{ps})",
            s(&derived(&format!("relparampset:{}:{name}", e.uid)))
        ));
    }
}

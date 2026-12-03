//! User worksets as `IfcGroup`s with `ObjectType` `"Workset"` (ADR 0020 §10).

use super::{derived, ids, s, Writer};
use ferro_core::model::{Document, ElementId};
use std::collections::HashMap;

/// One `IfcGroup` per user workset and an `IfcRelAssignsToGroup` of its exported elements.
pub(super) fn write(w: &mut Writer, doc: &Document, ifc_of: &HashMap<ElementId, usize>) {
    for ws in doc.worksets() {
        let group = w.add(format!(
            "IFCGROUP({},$,{},$,'Workset')",
            s(&super::ifc_guid(ws.uid.0)),
            s(&ws.label())
        ));
        let members: Vec<usize> = doc
            .elements()
            .filter(|e| e.workset == Some(ws.id))
            .filter_map(|e| ifc_of.get(&e.id).copied())
            .collect();
        if !members.is_empty() {
            w.add(format!(
                "IFCRELASSIGNSTOGROUP({},$,$,$,({}),$,#{group})",
                s(&derived(&format!("workset:{}", ws.uid))),
                ids(&members)
            ));
        }
    }
}

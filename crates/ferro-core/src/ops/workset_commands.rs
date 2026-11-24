//! Workset commands (ADR 0020 §2.4, phase 1): the user worksets of a
//! project and the workset of each element. Each `NAME` is also the MCP
//! tool name.
//!
//! A document has no worksets until the first [`CreateWorkset`]; that one
//! becomes the default and every element that takes a user workset is
//! assigned to it (`Transaction::finish` does the assignment, so elements
//! created later go to the default workset too unless a command names
//! another).

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::model::workset::{takes_user_workset, workset_of, Workset};
use crate::model::{Category, Document, ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn not_a_workset(id: ElementId) -> CommandError {
    CommandError::new(
        "ferro.model.invalid_workset",
        format!("{id} is not a workset"),
    )
    .on(id)
}

fn require_workset(tx: &Transaction, id: ElementId) -> Result<(), CommandError> {
    match tx.element(id)?.as_workset() {
        Some(_) => Ok(()),
        None => Err(not_a_workset(id)),
    }
}

fn workset_ids(doc: &Document) -> Vec<ElementId> {
    doc.worksets().iter().map(|e| e.id).collect()
}

/// Names are trimmed, non-empty and unique ignoring case.
fn check_name_free(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
) -> Result<String, CommandError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::new(
            "ferro.model.invalid_name",
            "a workset needs a name",
        ));
    }
    let lower = name.to_lowercase();
    if tx.doc().by_category(Category::Worksets).any(|w| {
        Some(w.id) != except && w.name.as_deref().map(str::to_lowercase) == Some(lower.clone())
    }) {
        return Err(CommandError::new(
            "ferro.model.workset_name_taken",
            format!("a workset named {name:?} already exists"),
        ));
    }
    Ok(name.to_string())
}

fn edit_workset(
    tx: &mut Transaction,
    id: ElementId,
    f: impl FnOnce(&mut Workset),
) -> Result<(), CommandError> {
    tx.modify(id, |e| match &mut e.body {
        ElementBody::Workset(w) => {
            f(w);
            Ok(())
        }
        _ => Err(not_a_workset(e.id)),
    })
}

/// Keep `order` equal to the position and exactly one default (`default`,
/// or the current one, or the first).
fn renumber(tx: &mut Transaction, default: Option<ElementId>) -> Result<(), CommandError> {
    let ids = workset_ids(tx.doc());
    let default = default
        .filter(|d| ids.contains(d))
        .or_else(|| {
            tx.doc()
                .worksets()
                .iter()
                .find(|e| e.as_workset().is_some_and(|w| w.is_default))
                .map(|e| e.id)
        })
        .or(ids.first().copied());
    for (i, id) in ids.iter().enumerate() {
        let (order, is_default) = (i as u32, Some(*id) == default);
        let cur = tx.element(*id)?.as_workset().cloned();
        if cur.is_some_and(|w| w.order != order || w.is_default != is_default) {
            edit_workset(tx, *id, |w| {
                w.order = order;
                w.is_default = is_default;
            })?;
        }
    }
    Ok(())
}

/// Create a user workset at the end of the list (Revit *Worksets › New*).
/// The first workset of a document becomes the default and takes every
/// element that takes a user workset.
///
/// Fails with `ferro.model.invalid_name`, `ferro.model.workset_name_taken`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkset {
    pub name: String,
    #[serde(default = "yes")]
    pub visible_by_default: bool,
}

fn yes() -> bool {
    true
}

impl Command for CreateWorkset {
    const NAME: &'static str = "create_workset";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = check_name_free(tx, &self.name, None)?;
        let first = !tx.doc().is_workshared();
        let order = workset_ids(tx.doc()).len() as u32;
        let id = tx.create(
            Category::Worksets,
            Some(name),
            None,
            ElementBody::Workset(Workset {
                order,
                visible_by_default: self.visible_by_default,
                is_default: first,
            }),
        )?;
        renumber(tx, None)?;
        Ok(json!({ "element": id, "default": first }))
    }
}

/// Change a workset: `name`, `visible_by_default`, `is_default: true`
/// (makes it the default; the default cannot be unset, make another one
/// default instead).
///
/// Fails with `ferro.model.invalid_workset`, `ferro.model.invalid_name`,
/// `ferro.model.workset_name_taken`, `ferro.model.not_found`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWorkset {
    pub workset: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_by_default: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_default: Option<bool>,
}

impl Command for SetWorkset {
    const NAME: &'static str = "set_workset";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        require_workset(tx, self.workset)?;
        let name = match &self.name {
            Some(n) => Some(check_name_free(tx, n, Some(self.workset))?),
            None => None,
        };
        if self.is_default == Some(false) && tx.doc().default_workset() == Some(self.workset) {
            return Err(CommandError::new(
                "ferro.model.invalid_workset",
                "the default workset stays default until another is made default",
            )
            .on(self.workset));
        }
        let visible = self.visible_by_default;
        tx.modify(self.workset, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            if let (ElementBody::Workset(w), Some(v)) = (&mut e.body, visible) {
                w.visible_by_default = v;
            }
            Ok(())
        })?;
        let default = (self.is_default == Some(true)).then_some(self.workset);
        renumber(tx, default)?;
        Ok(json!({ "element": self.workset }))
    }
}

/// Delete a workset, moving its elements to `move_to` first (Revit asks
/// the same). The default workset cannot be deleted until another is
/// made default; the last workset cannot be deleted while elements take a
/// user workset.
///
/// Fails with `ferro.model.invalid_workset` (either id, or `move_to` is
/// the workset itself), `ferro.model.workset_in_use`,
/// `ferro.model.not_found`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeleteWorkset {
    pub workset: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_to: Option<ElementId>,
}

impl Command for DeleteWorkset {
    const NAME: &'static str = "delete_workset";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        require_workset(tx, self.workset)?;
        let users: Vec<ElementId> = tx
            .doc()
            .elements()
            .filter(|e| e.workset == Some(self.workset))
            .map(|e| e.id)
            .collect();
        let others = workset_ids(tx.doc()).len() > 1;
        if !others && tx.doc().elements().any(takes_user_workset) {
            return Err(CommandError::new(
                "ferro.model.workset_in_use",
                "the last workset holds the model; elements need a workset",
            )
            .on(self.workset));
        }
        if others && tx.doc().default_workset() == Some(self.workset) {
            return Err(CommandError::new(
                "ferro.model.workset_in_use",
                "make another workset the default before deleting this one",
            )
            .on(self.workset));
        }
        match self.move_to {
            Some(m) if m == self.workset => {
                return Err(CommandError::new(
                    "ferro.model.invalid_workset",
                    "move_to must be another workset",
                )
                .on(m))
            }
            Some(m) => require_workset(tx, m)?,
            None if !users.is_empty() => {
                return Err(CommandError::new(
                    "ferro.model.workset_in_use",
                    format!("{} elements are in this workset; name move_to", users.len()),
                )
                .on(self.workset))
            }
            None => {}
        }
        for u in &users {
            let to = self.move_to;
            tx.modify(*u, |e| {
                e.workset = to;
                Ok(())
            })?;
        }
        tx.delete(self.workset)?;
        renumber(tx, None)?;
        Ok(json!({ "deleted": self.workset, "moved": users }))
    }
}

/// Move elements to a workset (Revit *Workset* parameter). Elements that
/// belong to a derived workset (views, view annotation, families and
/// their types, other types, materials, phases, option sets) are refused;
/// hosted elements do not follow their host.
///
/// Fails with `ferro.model.invalid_workset`, `ferro.model.workset_not_user`,
/// `ferro.model.not_found`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetElementWorkset {
    pub elements: Vec<ElementId>,
    pub workset: ElementId,
}

impl Command for SetElementWorkset {
    const NAME: &'static str = "set_element_workset";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        require_workset(tx, self.workset)?;
        for id in &self.elements {
            let e = tx.element(*id)?;
            if !takes_user_workset(e) {
                let kind = serde_json::to_value(workset_of(e).kind())
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                return Err(CommandError::new(
                    "ferro.model.workset_not_user",
                    format!("{} belongs to its {kind} workset", e.label()),
                )
                .on(*id));
            }
            if e.workset != Some(self.workset) {
                let w = self.workset;
                tx.modify(*id, |e| {
                    e.workset = Some(w);
                    Ok(())
                })?;
            }
        }
        Ok(json!({ "elements": self.elements, "workset": self.workset }))
    }
}

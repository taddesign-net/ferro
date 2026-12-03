//! Solid tools on Forms (SketchUp Solid Tools, ADR 0030, M7-24.11): each
//! command is one transaction through the geometry kernel. Lengths in mm;
//! each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::algo::outer_shell_of;
use crate::model::{keys, ElementBody, ElementId, Form};
use crate::topo::Body;
use serde::{Deserialize, Serialize};
use serde_json::json;

fn form_body(tx: &Transaction, id: ElementId) -> Result<Body, CommandError> {
    tx.element(id)?
        .as_form()
        .map(|f| f.body.clone())
        .ok_or_else(|| {
            CommandError::new("ferro.model.not_a_form", format!("{id} is not a Form")).on(id)
        })
}

/// Keep only the outer shell of a Form (SketchUp Outer Shell, ADR 0030).
///
/// With `other`, the target's body becomes the outer shell of target ∪
/// other and `other` is deleted unless `keep_other`; without it, the
/// target alone is cleaned. Void shells and solids inside a void are
/// dropped. Faces of the target that survive keep their ids (D-25);
/// `lineage` and `faces` as for `unite_forms`. Closed solids with flat
/// faces only (mm).
///
/// Fails with `ferro.ops.same_element`, `ferro.model.not_found`,
/// `ferro.model.not_a_form`, `ferro.kernel.unavailable` (with `other`
/// only), or the kernel's codes (`ferro.kernel.not_solid`,
/// `ferro.kernel.invalid_result`, ...).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OuterShell {
    pub target: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<ElementId>,
    #[serde(default)]
    pub keep_other: bool,
}

impl Command for OuterShell {
    const NAME: &'static str = "outer_shell";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.other == Some(self.target) {
            return Err(CommandError::new(
                "ferro.ops.same_element",
                "the two Forms must be different",
            )
            .on(self.target));
        }
        let a = form_body(tx, self.target)?;
        let r = match self.other {
            Some(other) => {
                let b = form_body(tx, other)?;
                tx.kernel()?
                    .outer_shell(&a, &b)
                    .map_err(|e| CommandError::from(e).on(self.target).on(other))?
            }
            None => outer_shell_of(&a).map_err(|e| CommandError::from(e).on(self.target))?,
        };
        if r.body != a {
            tx.modify(self.target, |e| {
                e.body = ElementBody::Form(Form::new(r.body.clone()));
                Ok(())
            })?;
        }
        let other_deleted = match self.other {
            Some(other) if !self.keep_other => {
                tx.delete(other)?;
                true
            }
            _ => false,
        };
        Ok(json!({
            "element": self.target,
            "other_deleted": other_deleted,
            "lineage": r.lineage,
            "faces": r.faces,
        }))
    }
}

/// Split two Forms into three (SketchUp Split, ADR 0030 amendment 3).
///
/// The target becomes target − other, the other becomes other − target,
/// and a new Form holds target ∩ other with the target's category, level,
/// phase, workset, design option and material. A side piece that comes out
/// empty deletes its element. `lineage` gives each piece's lineage: the
/// target and the common piece in the target's id space, the other in its
/// own (`null` for a deleted piece). Closed solids with flat faces (mm).
///
/// Fails with `ferro.kernel.empty_result` when they do not overlap,
/// `ferro.ops.same_element`, `ferro.model.not_found`,
/// `ferro.model.not_a_form`, `ferro.kernel.unavailable`, or the kernel's
/// codes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitForms {
    pub target: ElementId,
    pub other: ElementId,
}

impl Command for SplitForms {
    const NAME: &'static str = "split_forms";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let (target, other) = (self.target, self.other);
        if target == other {
            return Err(CommandError::new(
                "ferro.ops.same_element",
                "the two Forms must be different",
            )
            .on(target));
        }
        let a = form_body(tx, target)?;
        let b = form_body(tx, other)?;
        let [a_only, common, b_only] = tx
            .kernel()?
            .split(&a, &b)
            .map_err(|e| CommandError::from(e).on(target).on(other))?;
        let common = common.ok_or_else(|| {
            CommandError::new("ferro.kernel.empty_result", "the two Forms do not overlap")
                .on(target)
                .on(other)
        })?;
        let workset = tx.element(target)?.workset;
        let piece = tx.duplicate(target)?;
        tx.modify(piece, |e| {
            e.name = None;
            e.type_id = None;
            e.workset = workset;
            e.params.retain(|k, _| k == keys::MATERIAL);
            e.body = ElementBody::Form(Form::new(common.body.clone()));
            Ok(())
        })?;
        let mut deleted = Vec::new();
        let mut side = |tx: &mut Transaction, id: ElementId, r: Option<_>| match r {
            Some(crate::algo::KernelResult { body, lineage, .. }) => {
                tx.modify(id, |e| {
                    e.body = ElementBody::Form(Form::new(body));
                    Ok(())
                })?;
                Ok::<_, CommandError>(json!(lineage))
            }
            None => {
                tx.delete(id)?;
                deleted.push(id);
                Ok(serde_json::Value::Null)
            }
        };
        let lt = side(tx, target, a_only)?;
        let lo = side(tx, other, b_only)?;
        Ok(json!({
            "element": target,
            "other": other,
            "common": piece,
            "deleted": deleted,
            "lineage": {"element": lt, "common": common.lineage, "other": lo},
        }))
    }
}

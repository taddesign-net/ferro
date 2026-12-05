//! Edge and face clean-up on Forms (ADR 0030 amendment 4): soft and hidden
//! edges, *Clean up* and *Make Faces*. Each command is one transaction;
//! each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::algo::KernelError;
use crate::model::{ElementBody, ElementId, Form};
use crate::topo::{Body, EdgeId, FaceId, TopoError};
use serde::{Deserialize, Serialize};
use serde_json::json;

const INVALID: &str = "ferro.model.invalid_parameter_value";

fn yes() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

fn form_body(tx: &Transaction, id: ElementId) -> Result<Body, CommandError> {
    tx.element(id)?
        .as_form()
        .map(|f| f.body.clone())
        .ok_or_else(|| {
            CommandError::new("ferro.model.not_a_form", format!("{id} is not a Form")).on(id)
        })
}

fn store(tx: &mut Transaction, id: ElementId, body: Body) -> Result<(), CommandError> {
    tx.modify(id, |e| {
        e.body = ElementBody::Form(Form::new(body));
        Ok(())
    })
}

/// Unknown edges are refused as `erase_edges` refuses them.
fn check_edges(body: &Body, id: ElementId, edges: &[EdgeId]) -> Result<(), CommandError> {
    if edges.is_empty() {
        return Err(CommandError::new(INVALID, "give at least one edge").on(id));
    }
    if edges.iter().any(|e| body.edge_faces(*e).is_none()) {
        return Err(CommandError::new("ferro.topo.not_found", "an edge does not exist").on(id));
    }
    Ok(())
}

/// A merge or new faces must leave a valid body, and a solid a solid.
fn check_result(before: &Body, after: &Body, id: ElementId) -> Result<(), CommandError> {
    let r = if before.is_closed() && after.is_closed() {
        after.validate_solid()
    } else {
        after.validate()
    };
    r.map_err(|e| CommandError::from(e).on(id))
}

/// Make edges of a Form soft (`soft: true`, default) or hard again
/// (SketchUp soften and smooth, ADR 0030 amendment 4 §5.1).
///
/// The faces joined through soft edges form one smooth group. Softening a
/// hidden edge shows it. Output: `element`, `edges`, and with `soft: false`
/// `still_soft`: the edges made hard whose two faces stay one group through
/// other soft edges (drawn, shading still smooth).
///
/// Fails with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.topo.not_found` (an unknown edge) or
/// `ferro.model.invalid_parameter_value` (no edges, or an edge without a
/// different face on each side).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoftenEdges {
    pub element: ElementId,
    pub edges: Vec<EdgeId>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub soft: bool,
}

impl Command for SoftenEdges {
    const NAME: &'static str = "soften_edges";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let mut body = form_body(tx, self.element)?;
        check_edges(&body, self.element, &self.edges)?;
        let still = body.set_soft(&self.edges, self.soft).map_err(|e| match e {
            TopoError::NotClosed => {
                CommandError::new(INVALID, "an edge has a face on one side only; a soft edge needs a different face on each side")
                    .on(self.element)
            }
            e => CommandError::from(e).on(self.element),
        })?;
        store(tx, self.element, body)?;
        let mut out = json!({"element": self.element, "edges": self.edges});
        if !self.soft {
            out["still_soft"] = json!(still);
        }
        Ok(out)
    }
}

/// Hide edges of a Form (`hidden: true`, default) or show them again
/// (SketchUp Hide on an edge, ADR 0030 amendment 4 §5.2).
///
/// A hidden edge stays in the body, its counts and booleans; it is drawn
/// only in editing. Hiding a soft edge makes it hard. Output: `element`,
/// `edges`.
///
/// Fails with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.topo.not_found` (an unknown edge) or
/// `ferro.model.invalid_parameter_value` (no edges).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HideEdges {
    pub element: ElementId,
    pub edges: Vec<EdgeId>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub hidden: bool,
}

impl Command for HideEdges {
    const NAME: &'static str = "hide_edges";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let mut body = form_body(tx, self.element)?;
        check_edges(&body, self.element, &self.edges)?;
        body.set_hidden(&self.edges, self.hidden)
            .map_err(|e| CommandError::from(e).on(self.element))?;
        store(tx, self.element, body)?;
        Ok(json!({"element": self.element, "edges": self.edges}))
    }
}

/// Merge adjacent faces of a Form that lie in one plane (*Clean up*,
/// SketchUp CleanUp, ADR 0030 amendment 4 §5.3).
///
/// The edges between them are erased and vertices left between two
/// collinear edges are dropped; with `faces`, only edges among those faces.
/// The merged face keeps the id of its largest piece; the others go to
/// `lineage` as deleted. Edges with a face on one side only stay. Nothing
/// to merge changes nothing. Output: `element`, `faces` (the merged-into
/// ids), `lineage`.
///
/// Fails with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.topo.not_found` (an unknown face) or a `ferro.topo.*` code when
/// the result would not be a valid body (nothing changed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeCoplanarFaces {
    pub element: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces: Option<Vec<FaceId>>,
}

impl Command for MergeCoplanarFaces {
    const NAME: &'static str = "merge_coplanar_faces";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let before = form_body(tx, self.element)?;
        let mut body = before.clone();
        let (faces, lineage) = body
            .merge_coplanar_faces(self.faces.as_deref())
            .map_err(|e| CommandError::from(e).on(self.element))?;
        if !faces.is_empty() {
            check_result(&before, &body, self.element)?;
            store(tx, self.element, body)?;
        }
        Ok(json!({"element": self.element, "faces": faces, "lineage": lineage}))
    }
}

/// Give each closed planar loop of open edges of a Form a face (*Make
/// Faces*, SketchUp Make Faces, ADR 0030 amendment 4 §5.4).
///
/// An open edge has a face on one side only; with `edges`, only those
/// count. A loop inside a new face in the same plane becomes its hole.
/// Loops that are not planar are skipped and listed. Output: `element`,
/// `faces` (new ids), `skipped` (the edges of each skipped loop).
///
/// Fails with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.topo.not_found` (an unknown edge),
/// `ferro.model.invalid_parameter_value` (a given edge has faces on both
/// sides), `ferro.kernel.empty_result` (no closed loop) or a `ferro.topo.*`
/// code when the result would not be a valid body (nothing changed).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFaces {
    pub element: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<EdgeId>>,
}

impl Command for CreateFaces {
    const NAME: &'static str = "create_faces";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let before = form_body(tx, self.element)?;
        if let Some(es) = &self.edges {
            check_edges(&before, self.element, es)?;
        }
        let mut body = before.clone();
        let (faces, skipped) = body
            .create_faces(self.edges.as_deref())
            .map_err(|e| match e {
                TopoError::NonManifold => {
                    CommandError::new(INVALID, "an edge already has a face on each side")
                        .on(self.element)
                }
                e => CommandError::from(e).on(self.element),
            })?;
        if faces.is_empty() && skipped.is_empty() {
            return Err(
                CommandError::new(KernelError::EMPTY_RESULT, "the edges close no loop")
                    .on(self.element),
            );
        }
        if !faces.is_empty() {
            check_result(&before, &body, self.element)?;
            store(tx, self.element, body)?;
        }
        Ok(json!({"element": self.element, "faces": faces, "skipped": skipped}))
    }
}

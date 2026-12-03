//! Solid tools on Forms (SketchUp Solid Tools, ADR 0030, M7-24.11): each
//! command is one transaction through the geometry kernel. Lengths in mm;
//! each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::algo::outer_shell_of;
use crate::math::{tol, Point3};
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

/// Imprint the lines where two Forms' faces cross on both (SketchUp
/// Intersect Faces, ADR 0030 amendment 3). Not a boolean: both bodies keep
/// their volume, their faces are split along the other's faces, each in its
/// own id space. Closed solids with flat faces (mm).
///
/// Output: `edges` (the imprinted edges of `element` and of `other`) and
/// `lineage` (`element`, `other`). Fails with `ferro.kernel.empty_result`
/// when no face crosses, `ferro.ops.same_element`, `ferro.model.not_found`,
/// `ferro.model.not_a_form`, `ferro.kernel.unavailable`, or the kernel's
/// codes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntersectFaces {
    pub target: ElementId,
    pub other: ElementId,
}

/// Edges of `new` that do not lie along an edge of `old`: the imprinted
/// lines (pieces of split old edges are not new lines).
pub(super) fn imprinted_edges(old: &Body, new: &Body) -> Vec<crate::topo::EdgeId> {
    let segs: Vec<(Point3, Point3)> = old.edges().map(|(_, a, b)| (a, b)).collect();
    let on_old = |p: Point3| {
        segs.iter().any(|(a, b)| {
            let d = *b - *a;
            let len2 = d.dot(d);
            let t = if len2 > 0.0 {
                ((p - *a).dot(d) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            p.distance_to(*a + d * t) <= tol::VERTEX_TOL
        })
    };
    let mut out: Vec<_> = new
        .edges()
        .filter(|(_, a, b)| !on_old(Point3::midpoint(*a, *b)))
        .map(|(e, _, _)| e)
        .collect();
    out.sort();
    out
}

impl Command for IntersectFaces {
    const NAME: &'static str = "intersect_faces";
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
        let [ra, rb] = tx
            .kernel()?
            .intersect_faces(&a, &b)
            .map_err(|e| CommandError::from(e).on(target).on(other))?;
        let (ea, eb) = (imprinted_edges(&a, &ra.body), imprinted_edges(&b, &rb.body));
        if ea.is_empty() && eb.is_empty() {
            return Err(CommandError::new(
                "ferro.kernel.empty_result",
                "the faces of the two Forms do not cross",
            )
            .on(target)
            .on(other));
        }
        for (id, r) in [(target, &ra), (other, &rb)] {
            let body = r.body.clone();
            tx.modify(id, |e| {
                e.body = ElementBody::Form(Form::new(body));
                Ok(())
            })?;
        }
        Ok(json!({
            "element": target,
            "other": other,
            "edges": {"element": ea, "other": eb},
            "lineage": {"element": ra.lineage, "other": rb.lineage},
        }))
    }
}

/// Chamfer solid edges of one Form (ADR 0030 amendment 3): each edge
/// becomes a planar face `distance` back along both of its faces, corners
/// where chamfered edges meet are bevelled. Faces cut back keep their ids;
/// chamfer faces are new. Closed solids with flat faces (mm).
///
/// Output: `element`, `lineage` and `faces` (the new chamfer faces). Fails
/// with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.model.invalid_parameter_value` (no edges, a distance not finite
/// or not above `VERTEX_TOL`, any `second_distance` until the kernel takes
/// two), `ferro.kernel.unavailable`, or the kernel's
/// codes (`ferro.kernel.failed` for an edge not in the body or a distance
/// the faces have no room for).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChamferEdges {
    pub element: ElementId,
    pub edges: Vec<crate::topo::EdgeId>,
    pub distance: crate::math::Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_distance: Option<crate::math::Length>,
}

impl Command for ChamferEdges {
    const NAME: &'static str = "chamfer_edges";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.element;
        let d = edge_args(id, &self.edges, self.distance.mm(), "chamfer distance")?;
        if self.second_distance.is_some() {
            return Err(CommandError::new(
                "ferro.model.invalid_parameter_value",
                "unequal chamfer distances (second_distance) are not supported yet",
            )
            .on(id));
        }
        let body = form_body(tx, id)?;
        let r = tx
            .kernel()?
            .chamfer_edges(&body, &self.edges, d)
            .map_err(|e| CommandError::from(e).on(id))?;
        edge_result(tx, id, r)
    }
}

/// Check the arguments of an edge command: at least one edge and a finite
/// `len` (mm) above `VERTEX_TOL`, named `what` in the message.
fn edge_args(
    id: ElementId,
    edges: &[crate::topo::EdgeId],
    len: f64,
    what: &str,
) -> Result<f64, CommandError> {
    if edges.is_empty() {
        return Err(CommandError::new(
            "ferro.model.invalid_parameter_value",
            "give at least one edge",
        )
        .on(id));
    }
    if !len.is_finite() || len <= tol::VERTEX_TOL {
        return Err(CommandError::new(
            "ferro.model.invalid_parameter_value",
            format!("the {what} must be a finite length above 0.01 mm"),
        )
        .on(id));
    }
    Ok(len)
}

/// Replace Form `id`'s body by `r` and give the edge / face command output:
/// `element`, `lineage` and `faces` (the new faces without a source).
fn edge_result(
    tx: &mut Transaction,
    id: ElementId,
    r: crate::algo::KernelResult,
) -> Result<CommandOutput, CommandError> {
    let faces: Vec<_> = r
        .lineage
        .created
        .iter()
        .filter(|(_, from)| from.is_none())
        .map(|(f, _)| *f)
        .collect();
    tx.modify(id, |e| {
        e.body = ElementBody::Form(Form::new(r.body.clone()));
        Ok(())
    })?;
    Ok(json!({
        "element": id,
        "lineage": r.lineage,
        "faces": faces,
    }))
}

/// Round solid edges of one Form (ADR 0030 amendment 3): each edge becomes
/// a round of `radius` between its two faces, faceted at the facet preset
/// with its facets one smooth group; where rounds meet the corner is filled
/// as one more. Faces cut back keep their ids; round and corner facets are
/// new. Closed solids with flat faces (mm).
///
/// Output: `element`, `lineage` and `faces` (the new round and corner
/// facets). Fails with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.model.invalid_parameter_value` (no edges, a radius not finite or
/// not above `VERTEX_TOL`), `ferro.kernel.unavailable`, or the kernel's
/// codes (`ferro.kernel.failed` for an edge not in the body, a radius too
/// small for its facets or one the faces have no room for).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilletEdges {
    pub element: ElementId,
    pub edges: Vec<crate::topo::EdgeId>,
    pub radius: crate::math::Length,
}

impl Command for FilletEdges {
    const NAME: &'static str = "fillet_edges";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.element;
        let r = edge_args(id, &self.edges, self.radius.mm(), "fillet radius")?;
        let body = form_body(tx, id)?;
        let out = tx
            .kernel()?
            .fillet_edges(&body, &self.edges, r)
            .map_err(|e| CommandError::from(e).on(id))?;
        edge_result(tx, id, out)
    }
}

/// Move faces of one Form together along their normals (SketchUp Joint
/// Push Pull, ADR 0030 amendment 3): `distance` mm, signed (+ outward), the
/// set moved as one, the faces around it extended or trimmed to meet it.
/// Every face that survives keeps its id. Closed solids with flat faces.
///
/// Output: `element`, `lineage` and `faces` (new faces, if any). Fails
/// with `ferro.model.not_found`, `ferro.model.not_a_form`,
/// `ferro.model.invalid_parameter_value` (no faces, a distance not finite
/// or within `VERTEX_TOL` of 0), `ferro.kernel.unavailable`, or the
/// kernel's codes (`ferro.kernel.failed` for a face not in the body or a
/// distance moving faces in past the material behind them).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThickenFaces {
    pub element: ElementId,
    pub faces: Vec<crate::topo::FaceId>,
    pub distance: crate::math::Length,
}

impl Command for ThickenFaces {
    const NAME: &'static str = "thicken_faces";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.element;
        let d = self.distance.mm();
        if self.faces.is_empty() {
            return Err(CommandError::new(
                "ferro.model.invalid_parameter_value",
                "give at least one face",
            )
            .on(id));
        }
        if !d.is_finite() || d.abs() <= tol::VERTEX_TOL {
            return Err(CommandError::new(
                "ferro.model.invalid_parameter_value",
                "the distance must be a finite length more than 0.01 mm either way",
            )
            .on(id));
        }
        let body = form_body(tx, id)?;
        let r = tx
            .kernel()?
            .thicken_faces(&body, &self.faces, d)
            .map_err(|e| CommandError::from(e).on(id))?;
        edge_result(tx, id, r)
    }
}

/// The path of [`FollowMe`]: edges of the same Form, or one model curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FollowPath {
    /// Edges of the Form, end to end in any order (an open or closed chain).
    Edges { edges: Vec<crate::topo::EdgeId> },
    /// A model curve, followed as drawn.
    Curve { curve: ElementId },
}

/// Sweep a face of a Form along a path and unite the result into the same
/// Form (SketchUp Follow Me, ADR 0030 amendment 3). The face's loops are
/// the profile (flat faces only); the path is edges of the Form (end to end,
/// open or closed, in any order) or a model curve, each followed from its
/// end nearest the face. Lines give an exact
/// mitred solid; a curved path goes through the kernel's sweep.
///
/// Output: `element`, `lineage` and `faces` (the new faces). Fails with
/// `ferro.model.not_found`, `ferro.model.not_a_form`, `ferro.model.wrong_type`
/// (a path curve that is not a model curve),
/// `ferro.model.invalid_parameter_value` (a face not in the Form or not
/// flat, no path edges, an edge not in the Form or given twice, a path
/// that branches or falls apart), `ferro.kernel.unavailable`, or the
/// kernel's codes (`ferro.kernel.failed` for a path turning too tightly for
/// the profile or a profile lying along it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FollowMe {
    pub element: ElementId,
    pub face: crate::topo::FaceId,
    pub path: FollowPath,
}

impl Command for FollowMe {
    const NAME: &'static str = "follow_me";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.element;
        let body = form_body(tx, id)?;
        let (profile, at) = face_profile(&body, self.face).map_err(|e| e.on(id))?;
        let path = match &self.path {
            FollowPath::Edges { edges } => edge_path(&body, edges, at).map_err(|e| e.on(id))?,
            FollowPath::Curve { curve } => match &tx.element(*curve)?.body {
                ElementBody::ModelCurve(m) => curve_path(m.curves(), at),
                _ => {
                    return Err(CommandError::new(
                        "ferro.model.wrong_type",
                        format!("{curve} is not a model curve"),
                    )
                    .on(*curve))
                }
            },
        };
        let kernel = tx.kernel()?;
        let swept = kernel
            .follow_me(&profile, &path)
            .map_err(|e| CommandError::from(e).on(id))?;
        let r = kernel
            .boolean(crate::algo::BooleanOp::Union, &body, &swept.body)
            .map_err(|e| CommandError::from(e).on(id))?;
        edge_result(tx, id, r)
    }
}

fn invalid(msg: String) -> CommandError {
    CommandError::new("ferro.model.invalid_parameter_value", msg)
}

/// The profile of flat face `f` of `body` and the centre of its outer loop.
fn face_profile(
    body: &Body,
    f: crate::topo::FaceId,
) -> Result<(crate::geom::Profile, Point3), CommandError> {
    use crate::geom::{CurveLoop, Profile, Surface};
    let face = body
        .face(f)
        .map_err(|_| invalid(format!("{f:?} is not a face of the Form")))?;
    let Surface::Plane(plane) = &face.surface else {
        return Err(invalid(format!("{f:?} is not flat")));
    };
    let outer_pts = body.loop_points(face.outer);
    let lp =
        |pts: &[Point3]| CurveLoop::from_polygon(pts).map_err(|e| invalid(format!("{f:?}: {e}")));
    let outer = lp(&outer_pts)?;
    let holes = face
        .holes
        .iter()
        .map(|h| lp(&body.loop_points(*h)))
        .collect::<Result<Vec<_>, _>>()?;
    let profile = Profile::from_loops(*plane, outer, holes)
        .map_err(|e| invalid(format!("{f:?} is not a usable profile: {e}")))?;
    let at = Point3::centroid(&outer_pts).ok_or_else(|| invalid(format!("{f:?} is empty")))?;
    Ok((profile, at))
}

/// A model curve's chain, reversed when its end is nearer `at` than its
/// start, so the path leaves from the face as edge paths do.
fn curve_path(curves: &[crate::geom::Curve], at: Point3) -> Vec<crate::geom::Curve> {
    let (Some(first), Some(last)) = (curves.first(), curves.last()) else {
        return Vec::new();
    };
    if last.end().distance_to(at) < first.start().distance_to(at) - tol::VERTEX_TOL {
        curves.iter().rev().map(|c| c.reversed()).collect()
    } else {
        curves.to_vec()
    }
}

/// `edges` of `body` as one chain of lines, starting at the end nearest
/// `at` (for a closed chain, the vertex nearest it).
fn edge_path(
    body: &Body,
    edges: &[crate::topo::EdgeId],
    at: Point3,
) -> Result<Vec<crate::geom::Curve>, CommandError> {
    use crate::topo::VertexId;
    use std::collections::{BTreeMap, BTreeSet};
    if edges.is_empty() {
        return Err(invalid("give at least one path edge".into()));
    }
    if edges.iter().collect::<BTreeSet<_>>().len() != edges.len() {
        return Err(invalid("a path edge is given twice".into()));
    }
    let mut next: BTreeMap<VertexId, Vec<(VertexId, usize)>> = BTreeMap::new();
    for (i, e) in edges.iter().enumerate() {
        let (a, b) = body
            .edge_vertices(*e)
            .ok_or_else(|| invalid(format!("{e:?} is not an edge of the Form")))?;
        next.entry(a).or_default().push((b, i));
        next.entry(b).or_default().push((a, i));
    }
    if next.values().any(|n| n.len() > 2) {
        return Err(invalid("the path branches".into()));
    }
    let point = |v: VertexId| {
        body.point(v)
            .ok_or_else(|| invalid(format!("vertex {v:?} is missing")))
    };
    let ends: Vec<VertexId> = next
        .iter()
        .filter(|(_, n)| n.len() == 1)
        .map(|(v, _)| *v)
        .collect();
    let candidates: Vec<VertexId> = if ends.is_empty() {
        next.keys().copied().collect()
    } else {
        ends
    };
    let mut start = candidates[0];
    let mut best = f64::INFINITY;
    for v in candidates {
        let d = point(v)?.distance_to(at);
        if d < best - tol::VERTEX_TOL {
            best = d;
            start = v;
        }
    }
    let mut used = vec![false; edges.len()];
    let mut curves = Vec::with_capacity(edges.len());
    let mut v = start;
    while let Some(&(w, i)) = next.get(&v).and_then(|n| n.iter().find(|(_, i)| !used[*i])) {
        used[i] = true;
        let line = crate::geom::Line::from_points(point(v)?, point(w)?)
            .map_err(|e| invalid(format!("{:?}: {e}", edges[i])))?;
        curves.push(crate::geom::Curve::Line(line));
        v = w;
    }
    if used.iter().any(|u| !u) {
        return Err(invalid("the path edges are not one connected chain".into()));
    }
    Ok(curves)
}

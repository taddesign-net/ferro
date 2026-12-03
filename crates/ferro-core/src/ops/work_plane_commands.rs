//! Work plane commands (ADR 0037 §2): `create_work_plane` and
//! `set_work_plane`. A view's work plane is set with `set_view`'s
//! `work_plane` key; a work plane is deleted with `delete_elements`, which
//! clears the views that point at it. Lengths in mm.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::Plane;
use crate::math::{Length, Point3, Vec3};
use crate::model::work_plane::{
    host_frame, shifted, FaceReference, ReferenceStatus, WorkPlane, WorkPlaneHost,
};
use crate::model::{Category, ElementBody, ElementId};
use crate::topo::FaceId;
use serde::{Deserialize, Serialize};
use serde_json::json;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn degenerate(msg: impl Into<String>) -> CommandError {
    err("ferro.work_plane.degenerate", msg)
}

/// What a work plane is hosted by, as given to a command: a level, a
/// reference plane, a face, an explicit frame or three points (a free
/// plane through them, x along a → b).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkPlaneHostArgs {
    Level(ElementId),
    ReferencePlane(ElementId),
    Face {
        element: ElementId,
        face: FaceId,
    },
    Plane {
        origin: Point3,
        x_axis: Vec3,
        y_axis: Vec3,
    },
    Points([Point3; 3]),
}

impl WorkPlaneHostArgs {
    /// The host and its frame. Fails with `ferro.model.not_found`,
    /// `ferro.model.not_a_level`, `ferro.model.wrong_type`,
    /// `ferro.reference.invalid`, `ferro.work_plane.host_not_planar`,
    /// `ferro.work_plane.degenerate`.
    fn resolve(&self, tx: &Transaction) -> Result<(WorkPlaneHost, Plane), CommandError> {
        let host = match self {
            WorkPlaneHostArgs::Level(id) => {
                tx.element(*id)?;
                WorkPlaneHost::Level(*id)
            }
            WorkPlaneHostArgs::ReferencePlane(id) => {
                tx.element(*id)?;
                WorkPlaneHost::ReferencePlane(*id)
            }
            WorkPlaneHostArgs::Face { element, face } => {
                tx.element(*element)?;
                WorkPlaneHost::Face(FaceReference {
                    element: *element,
                    face: *face,
                    status: ReferenceStatus::Exact,
                })
            }
            WorkPlaneHostArgs::Plane {
                origin,
                x_axis,
                y_axis,
            } => {
                let finite = [origin.x, origin.y, origin.z, x_axis.x, x_axis.y, x_axis.z]
                    .into_iter()
                    .chain([y_axis.x, y_axis.y, y_axis.z])
                    .all(f64::is_finite);
                if !finite {
                    return Err(degenerate("the plane needs finite numbers"));
                }
                WorkPlaneHost::Free(Plane::from_frame(*origin, *x_axis, *y_axis).map_err(|_| {
                    degenerate("x_axis and y_axis must be non-zero and not parallel")
                })?)
            }
            WorkPlaneHostArgs::Points([a, b, c]) => WorkPlaneHost::Free(
                Plane::from_three_points(*a, *b, *c)
                    .map_err(|_| degenerate("the three points are collinear or coincide"))?,
            ),
        };
        let id = match host {
            WorkPlaneHost::Level(id) | WorkPlaneHost::ReferencePlane(id) => Some(id),
            WorkPlaneHost::Face(r) => Some(r.element),
            WorkPlaneHost::Free(_) => None,
        };
        match host_frame(tx.doc(), &host) {
            Ok(Some(p)) => Ok((host, p)),
            Ok(None) => Err(err("ferro.model.not_found", "the host is missing")),
            Err((code, m)) => {
                let e = err(code, m);
                Err(match id {
                    Some(i) => e.on(i),
                    None => e,
                })
            }
        }
    }

    /// A default name from the host: its element's name, or "Work Plane".
    fn default_name(&self, tx: &Transaction) -> String {
        let named = |id: &ElementId| tx.doc().get(*id).and_then(|e| e.name.clone());
        match self {
            WorkPlaneHostArgs::Level(id) | WorkPlaneHostArgs::ReferencePlane(id) => named(id),
            WorkPlaneHostArgs::Face { element, .. } => named(element),
            _ => None,
        }
        .unwrap_or_else(|| "Work Plane".to_string())
    }
}

fn check_offset(o: Length) -> Result<(), CommandError> {
    if o.mm().is_finite() {
        Ok(())
    } else {
        Err(err(
            "ferro.model.invalid_value",
            "offset must be a finite length",
        ))
    }
}

fn name_taken(tx: &Transaction, name: &str, except: Option<ElementId>) -> bool {
    let n = name.trim().to_lowercase();
    tx.doc().by_category(Category::WorkPlanes).any(|e| {
        Some(e.id) != except
            && e.name.as_deref().map(|x| x.trim().to_lowercase()) == Some(n.clone())
    })
}

fn check_name(tx: &Transaction, name: &str, except: Option<ElementId>) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(err(
            "ferro.model.invalid_name",
            "a work plane name cannot be blank",
        ));
    }
    if name_taken(tx, name, except) {
        return Err(err(
            "ferro.work_plane.name_taken",
            format!("a work plane is already named \"{}\"", name.trim()),
        ));
    }
    Ok(())
}

fn plane_json(p: &Plane) -> serde_json::Value {
    json!({"origin": p.origin(), "x_axis": p.x_axis(), "y_axis": p.y_axis()})
}

fn set_view_work_plane(
    tx: &mut Transaction,
    view: ElementId,
    wp: ElementId,
) -> Result<(), CommandError> {
    if tx.element(view)?.as_view().is_none() {
        return Err(err("ferro.model.not_a_view", format!("{view} is not a view")).on(view));
    }
    tx.modify(view, |e| {
        if let ElementBody::View(v) = &mut e.body {
            v.work_plane = Some(wp);
        }
        Ok(())
    })
}

/// Create a work plane (Revit `SketchPlane.Create`, ADR 0037 §2) hosted by
/// a level, a reference plane, a planar face, an explicit frame or three
/// points, moved `offset` mm along its normal. With `view`, the same step
/// makes it that view's work plane. A blank name defaults to the host's
/// name (made unique). Returns `{element, plane}`.
///
/// Fails with `ferro.work_plane.degenerate` (collinear points, a zero or
/// parallel axis), `ferro.work_plane.host_not_planar` (a curved face),
/// `ferro.work_plane.name_taken`, `ferro.reference.invalid` (a face not in
/// the element's body), `ferro.model.not_found`, `ferro.model.not_a_level`,
/// `ferro.model.wrong_type`, `ferro.model.not_a_view`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkPlane {
    pub host: WorkPlaneHostArgs,
    #[serde(default)]
    pub offset: Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<ElementId>,
}

impl Command for CreateWorkPlane {
    const NAME: &'static str = "create_work_plane";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_offset(self.offset)?;
        let (host, frame) = self.host.resolve(tx)?;
        let name = match &self.name {
            Some(n) => {
                check_name(tx, n, None)?;
                n.trim().to_string()
            }
            None => {
                let base = self.host.default_name(tx);
                let mut n = base.clone();
                let mut k = 2;
                while name_taken(tx, &n, None) {
                    n = format!("{base} {k}");
                    k += 1;
                }
                n
            }
        };
        let plane = shifted(&frame, self.offset.mm());
        let id = tx.create(
            Category::WorkPlanes,
            Some(name),
            None,
            ElementBody::WorkPlane(WorkPlane {
                host,
                offset: self.offset,
                plane,
            }),
        )?;
        if let Some(v) = self.view {
            set_view_work_plane(tx, v, id)?;
        }
        Ok(json!({"element": id, "plane": plane_json(&plane)}))
    }
}

/// Change a work plane (ADR 0037 §2): its name, host or offset. The plane
/// is resolved again from the host; a face host becomes `exact` again.
/// Returns `{element, plane}`.
///
/// Fails as `create_work_plane`, and with `ferro.model.wrong_type` when
/// `work_plane` is not one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWorkPlane {
    pub work_plane: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<WorkPlaneHostArgs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Length>,
}

impl Command for SetWorkPlane {
    const NAME: &'static str = "set_work_plane";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.work_plane;
        let e = tx.element(id)?;
        let ElementBody::WorkPlane(mut wp) = e.body.clone() else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{} is not a work plane", e.label()),
            )
            .on(id));
        };
        if let Some(n) = &self.name {
            check_name(tx, n, Some(id))?;
        }
        if let Some(o) = self.offset {
            check_offset(o)?;
            wp.offset = o;
        }
        let frame = match &self.host {
            Some(h) => {
                let (host, frame) = h.resolve(tx)?;
                wp.host = host;
                Some(frame)
            }
            None => match &wp.host {
                // A lost face keeps its last frame until it is picked again.
                WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Lost => None,
                h => host_frame(tx.doc(), h).ok().flatten(),
            },
        };
        let frame = frame.unwrap_or_else(|| {
            shifted(
                &wp.plane,
                -match e.body {
                    ElementBody::WorkPlane(ref old) => old.offset.mm(),
                    _ => 0.0,
                },
            )
        });
        wp.plane = shifted(&frame, wp.offset.mm());
        let plane = wp.plane;
        let name = self.name.as_ref().map(|n| n.trim().to_string());
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            e.body = ElementBody::WorkPlane(wp);
            Ok(())
        })?;
        Ok(json!({"element": id, "plane": plane_json(&plane)}))
    }
}

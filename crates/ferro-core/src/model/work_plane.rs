//! Work planes (ADR 0037, D-106): the plane Revit-classic methods draw on in
//! a view (Revit `SketchPlane`). A work plane is hosted by a level, a
//! reference plane or a planar face, or is free; its `plane` is regenerated
//! from the host on every commit. A view points at one through
//! `View::work_plane`. Not drawn, not exported to IFC.
//!
//! The face host is the part of ADR 0027's `FaceReference` that exists
//! today: the element, the face id and the status. Rule 1 (the id is still
//! there with the same normal) keeps it `exact`; otherwise it is `lost` and
//! the last plane is kept (rule 4). Lineage and fingerprint matching come
//! with M5-29, which adds its keys to the same struct.
//!
//! Lengths in mm.

use super::{Document, Element, ElementBody, ElementId};
use crate::geom::Plane;
use crate::math::{tol, Length, UnitVec3};
use crate::topo::FaceId;
use serde::{Deserialize, Serialize};

/// How a stored face reference resolved (ADR 0027 §1; `unverified` comes
/// with M5-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceStatus {
    /// The face is still there (ADR 0027 §3 rule 1).
    #[default]
    Exact,
    /// No match: the last geometry is kept (rule 4).
    Lost,
}

impl ReferenceStatus {
    fn is_exact(&self) -> bool {
        *self == ReferenceStatus::Exact
    }
}

/// A stored reference to one face of one element's body (ADR 0027 §1,
/// without the fingerprint and piece flag M5-29 adds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaceReference {
    pub element: ElementId,
    pub face: FaceId,
    #[serde(default, skip_serializing_if = "ReferenceStatus::is_exact")]
    pub status: ReferenceStatus,
}

/// What a work plane is hosted by (ADR 0037 §1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkPlaneHost {
    /// A level's plane, x along model X.
    Level(ElementId),
    /// A reference plane's frame.
    ReferencePlane(ElementId),
    /// A planar face of an element.
    Face(FaceReference),
    /// An explicit frame (before the offset).
    Free(Plane),
}

/// A work plane (category `WorkPlanes`). Its name is the element's name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkPlane {
    pub host: WorkPlaneHost,
    /// Along the plane's normal (mm).
    #[serde(default)]
    pub offset: Length,
    /// The resolved plane: the host's frame moved by `offset`.
    pub plane: Plane,
}

/// `p` moved by `d` mm along its normal.
pub fn shifted(p: &Plane, d: f64) -> Plane {
    let o = p.origin() + p.normal() * d;
    Plane::from_frame(o, p.x_axis().as_vec(), p.y_axis().as_vec()).unwrap_or(*p)
}

/// The plane of a planar face of an element's current geometry.
pub fn face_plane(doc: &Document, r: &FaceReference) -> Option<Plane> {
    let e = doc.get(r.element)?;
    super::family_instance::face_plane(e.geometry()?, r.face)
}

fn parallel(a: UnitVec3, b: UnitVec3) -> bool {
    a.dot(b).abs() >= tol::ANGLE_TOL.cos()
}

/// The host's frame (before the offset). `Ok(None)` when the host element
/// is gone; `Err` (a code and message) when it cannot give a plane.
pub fn host_frame(
    doc: &Document,
    host: &WorkPlaneHost,
) -> Result<Option<Plane>, (&'static str, String)> {
    match host {
        WorkPlaneHost::Level(id) => match doc.get(*id) {
            None => Ok(None),
            Some(e) => match e.as_level() {
                Some(l) => Ok(Some(Plane::horizontal(l.elevation.mm()))),
                None => Err((
                    "ferro.model.not_a_level",
                    format!("{} is not a level", e.label()),
                )),
            },
        },
        WorkPlaneHost::ReferencePlane(id) => match doc.get(*id) {
            None => Ok(None),
            Some(e) => match &e.body {
                ElementBody::ReferencePlane(r) => r.plane().map(Some).map_err(|_| {
                    (
                        "ferro.work_plane.degenerate",
                        format!("{} has no usable frame", e.label()),
                    )
                }),
                _ => Err((
                    "ferro.model.wrong_type",
                    format!("{} is not a reference plane", e.label()),
                )),
            },
        },
        WorkPlaneHost::Face(r) => match doc.get(r.element) {
            None => Ok(None),
            Some(e) => {
                let g = e.geometry().ok_or_else(|| {
                    (
                        "ferro.reference.invalid",
                        format!("{} has no body geometry", e.label()),
                    )
                })?;
                let f = g.face(r.face).map_err(|_| {
                    (
                        "ferro.reference.invalid",
                        format!("{} has no face {}", e.label(), r.face),
                    )
                })?;
                match f.surface {
                    crate::geom::Surface::Plane(p) => Ok(Some(p)),
                    _ => Err((
                        "ferro.work_plane.host_not_planar",
                        format!("face {} of {} is not planar", r.face, e.label()),
                    )),
                }
            }
        },
        WorkPlaneHost::Free(p) => Ok(Some(*p)),
    }
}

/// What a commit changes on a work plane (ADR 0037 §4).
#[derive(Debug, Clone, PartialEq)]
pub struct Refreshed {
    pub work_plane: WorkPlane,
    /// Its face host was lost in this refresh (`ferro.reference.lost`).
    pub lost: bool,
}

/// Regenerate `wp` from its host: a level or reference plane gives its
/// frame; a face host keeps its id while the face is there with the same
/// normal (or exactly reversed), else becomes `lost` with the last plane; a
/// host element that is gone leaves the work plane `Free` with its last
/// frame. `None` when nothing changes.
pub fn refresh(doc: &Document, wp: &WorkPlane) -> Option<Refreshed> {
    let mut out = wp.clone();
    let mut lost = false;
    let base = match &wp.host {
        WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Lost => None,
        WorkPlaneHost::Face(r) => match doc.get(r.element) {
            None => {
                out.host = WorkPlaneHost::Free(shifted(&wp.plane, -wp.offset.mm()));
                None
            }
            Some(_) => match face_plane(doc, r) {
                Some(p) if parallel(p.normal(), wp.plane.normal()) => Some(p),
                _ => {
                    out.host = WorkPlaneHost::Face(FaceReference {
                        status: ReferenceStatus::Lost,
                        ..*r
                    });
                    lost = true;
                    None
                }
            },
        },
        host => match host_frame(doc, host) {
            Ok(Some(p)) => Some(p),
            Ok(None) => {
                out.host = WorkPlaneHost::Free(shifted(&wp.plane, -wp.offset.mm()));
                None
            }
            Err(_) => None,
        },
    };
    if let Some(p) = base {
        out.plane = shifted(&p, wp.offset.mm());
    }
    (out != *wp).then_some(Refreshed {
        work_plane: out,
        lost,
    })
}

/// `true` when `e` is a work plane.
pub fn is_work_plane(e: &Element) -> bool {
    matches!(e.body, ElementBody::WorkPlane(_))
}

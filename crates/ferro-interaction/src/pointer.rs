//! The pointer and the snap under it (ADR 0038 §3, §5): `Interaction`
//! runs `ferro_snap::snap`, the direction locks and the connector snap
//! itself, so a headless pick snaps as the app's does.

use crate::editing::{self, EditState};
use crate::projection::Projection;
use crate::tools::{MepTool, ToolState};
use ferro_core::geom::Plane;
use ferro_core::model::{Document, ElementId};
use ferro_core::{Point3, UnitVec3, Vec3};
use ferro_snap::connector::{snap_connector, ConnectorScene, OpenConnector};
use ferro_snap::{snap, Axis, Projector, Ray, SnapKind, SnapResult, SnapScene, SnapSettings};
use serde::{Deserialize, Serialize};

/// How near the cursor an open connector snaps (points).
const CONNECTOR_SNAP_PX: f32 = 12.0;

/// The modifier keys held with an input (macOS Cmd arrives as `ctrl`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    /// Shift: toggles a pick, locks the inferred direction.
    pub shift: bool,
    /// Ctrl (Cmd on macOS): adds a pick, copies while moving.
    pub ctrl: bool,
    /// Alt (Option on macOS).
    pub alt: bool,
}

/// Where the pointer is: the cursor in the view's points, the view's
/// projection and the modifiers held.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Pointer {
    /// The cursor position in points, in the same space as
    /// `projection.rect`.
    pub cursor: [f32; 2],
    /// The view the cursor is in.
    pub projection: Projection,
    /// The modifiers held.
    #[serde(default)]
    pub modifiers: Modifiers,
}

impl Pointer {
    /// The pointer over model point `point` (mm) in `projection`, as an
    /// agent's "click at (3000, 0, 0)". `None` when the point is behind
    /// the eye.
    pub fn at(point: Point3, projection: Projection) -> Option<Pointer> {
        Some(Pointer {
            cursor: projection.project(point)?,
            projection,
            modifiers: Modifiers::default(),
        })
    }

    /// The picking ray through the cursor (mm); `None` for a degenerate
    /// projection.
    pub fn ray(&self) -> Option<Ray> {
        self.projection.ray(self.cursor)
    }
}

/// What the host still owns that snapping reads: the active level, the
/// axis frame and the elements the view hides. Interim until the active
/// level, the axis frames and the view hiding move into `Interaction`
/// (ADR 0038 §5, M7-26.6).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SnapInputs {
    /// Active level (id, elevation mm): the ground the cursor falls to.
    pub level: Option<(ElementId, f64)>,
    /// The active view's axis frame (`None`: the model axes).
    pub frame: Option<Plane>,
    /// Elements the view hides: they never snap.
    pub hidden: Vec<ElementId>,
}

/// The snap under the pointer after the locks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hover {
    /// The picking ray (mm).
    pub ray: Ray,
    /// What the cursor snaps to, after the locks and the editing filter.
    pub snap: Option<SnapResult>,
    /// The element under the cursor before the editing filter.
    pub under: Option<ElementId>,
    /// Cursor distance to a polygon's first point (points), if any.
    pub near_first_px: Option<f32>,
    /// The open connector of the running MEP tool's domain under the
    /// cursor (ADR 0019 §12).
    pub connector: Option<OpenConnector>,
}

/// The direction locks (SketchUp inference locking).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Locks {
    /// An arrow key's axis (→ red, ← green, ↑ blue).
    pub axis: Option<Axis>,
    /// Shift held on an inferred direction: its kind and direction.
    pub shift: Option<(SnapKind, Vec3)>,
    /// ↓: parallel, then perpendicular, to the reference edge.
    pub edge: Option<SnapKind>,
}

impl Locks {
    /// Any lock holds.
    pub fn any(&self) -> bool {
        self.axis.is_some() || self.shift.is_some() || self.edge.is_some()
    }
}

/// The snap state kept between inputs: the scene caches, the last hovered
/// edge direction and the locks.
#[derive(Default)]
pub(crate) struct Snapper {
    scene: Option<(Document, Vec<ElementId>, SnapScene)>,
    connectors: Option<(Document, ConnectorScene)>,
    /// The last hovered edge direction: the reference for parallel and
    /// perpendicular inference.
    pub ref_dir: Option<UnitVec3>,
    pub locks: Locks,
}

/// The same document, element for element (cache key).
fn same_doc(a: &Document, b: &Document) -> bool {
    a.version() == b.version()
        && a.len() == b.len()
        && a.elements().all(|e| a.same_element(b, e.id))
}

impl Snapper {
    /// The snap scene of `doc` without `skip` while `edited` is edited,
    /// rebuilt when any of them changed.
    fn scene(
        &mut self,
        doc: &Document,
        skip: &[ElementId],
        edited: Option<ElementId>,
    ) -> &SnapScene {
        let stale = match &self.scene {
            Some((d, s, sc)) => !same_doc(d, doc) || s != skip || sc.editing != edited,
            None => true,
        };
        if stale {
            self.scene = None;
        }
        let (_, _, sc) = self.scene.get_or_insert_with(|| {
            (
                doc.clone(),
                skip.to_vec(),
                SnapScene::from_document_editing(doc, skip, edited),
            )
        });
        sc
    }

    /// The open connectors of `doc` (cached).
    fn connectors(&mut self, doc: &Document) -> &ConnectorScene {
        let stale = match &self.connectors {
            Some((d, _)) => !same_doc(d, doc),
            None => true,
        };
        if stale {
            self.connectors = None;
        }
        let (_, c) = self
            .connectors
            .get_or_insert_with(|| (doc.clone(), ConnectorScene::from_document(doc, &[])));
        c
    }

    fn settings(&self, inputs: &SnapInputs) -> SnapSettings {
        SnapSettings {
            ground_z: inputs.level.map_or(0.0, |l| l.1),
            reference: self.ref_dir,
            frame: inputs.frame,
            ..SnapSettings::default()
        }
    }

    /// The raw snap at `pointer`, from `anchor` (no locks, no filter).
    #[allow(clippy::too_many_arguments)]
    fn raw(
        &mut self,
        doc: &Document,
        pointer: &Pointer,
        ray: &Ray,
        anchor: Option<Point3>,
        skip: &[ElementId],
        editing: Option<EditState>,
        inputs: &SnapInputs,
    ) -> Option<SnapResult> {
        let settings = self.settings(inputs);
        let scene = self.scene(doc, skip, editing::sub_editing(doc, editing));
        snap(
            scene,
            ray,
            pointer.cursor,
            &pointer.projection,
            anchor,
            &settings,
        )
    }

    /// The snap of a press (the first pick of a drag): where the button
    /// went down, with no anchor, after the editing filter.
    pub fn press(
        &mut self,
        doc: &Document,
        pointer: &Pointer,
        tool: &ToolState,
        editing: Option<EditState>,
        inputs: &SnapInputs,
    ) -> Option<SnapResult> {
        let ray = pointer.ray()?;
        let skip = skip_of(tool, inputs);
        let mut s = self.raw(doc, pointer, &ray, None, &skip, editing, inputs);
        filter_editing(doc, editing, &mut s);
        s
    }

    /// The hover at `pointer`: the snap from the tool's anchor, the
    /// reference edge, Shift on the tool, the locks projected onto their
    /// line, the editing filter and the connector snap. `None` for a
    /// degenerate projection.
    pub fn hover(
        &mut self,
        doc: &Document,
        pointer: &Pointer,
        tool: &mut ToolState,
        editing: Option<EditState>,
        inputs: &SnapInputs,
    ) -> Option<Hover> {
        let ray = pointer.ray()?;
        let skip = skip_of(tool, inputs);
        let mut s = self.raw(doc, pointer, &ray, tool.anchor(), &skip, editing, inputs);
        if let Some(d) = s.and_then(|s| s.edge_dir) {
            self.ref_dir = Some(d);
        }
        let shift = pointer.modifiers.shift;
        let on_form = s
            .and_then(|s| s.element)
            .is_some_and(|e| doc.get(e).is_some_and(|x| x.as_form().is_some()));
        tool.hold_shift(shift && self.locks.shift.is_none(), s, on_form);
        if shift && tool.anchor().is_some() && tool.shift_face().is_none() {
            if self.locks.shift.is_none() {
                if let (Some(s), Some(a)) = (s, tool.anchor()) {
                    let lockable = matches!(
                        s.kind,
                        SnapKind::OnAxis(_) | SnapKind::Parallel | SnapKind::Perpendicular
                    );
                    if let (true, Some(d)) = (lockable, (s.point - a).normalize()) {
                        self.locks.shift = Some((s.kind, d.as_vec()));
                    }
                }
            }
        } else {
            self.locks.shift = None;
        }
        if let (Some((kind, d)), Some(anchor)) = (self.locked_line(inputs), tool.anchor()) {
            s = Some(on_line(s, &ray, anchor, kind, d));
        }
        let near_first_px = tool
            .polygon_first()
            .and_then(|f| pointer.projection.project(f))
            .map(|q| {
                ((q[0] - pointer.cursor[0]).powi(2) + (q[1] - pointer.cursor[1]).powi(2)).sqrt()
            });
        let under = s.and_then(|s| s.element);
        filter_editing(doc, editing, &mut s);
        let connector = match MepTool::of(tool.kind) {
            Some(t) if !self.locks.any() => snap_connector(
                self.connectors(doc),
                t.domain(),
                pointer.cursor,
                &pointer.projection,
                &|q| ray.param_of(q),
                CONNECTOR_SNAP_PX,
            ),
            _ => None,
        };
        Some(Hover {
            ray,
            snap: s,
            under,
            near_first_px,
            connector,
        })
    }

    /// The line an arrow, ↓ or Shift lock holds the pick to: its kind and
    /// direction.
    fn locked_line(&self, inputs: &SnapInputs) -> Option<(SnapKind, Vec3)> {
        let frame = inputs.frame.as_ref();
        let arrow = self
            .locks
            .axis
            .map(|axis| (SnapKind::OnAxis(axis), axis.dir_in(frame).as_vec()));
        let edge = match (self.locks.edge, self.ref_dir) {
            (Some(SnapKind::Parallel), Some(r)) => Some((SnapKind::Parallel, r.as_vec())),
            (Some(SnapKind::Perpendicular), Some(r)) => {
                let p = Axis::Z.dir_in(frame).as_vec().cross(r.as_vec());
                let p = if p.length() > 1e-9 {
                    p
                } else {
                    Axis::X.dir_in(frame).as_vec()
                };
                Some((SnapKind::Perpendicular, p))
            }
            _ => None,
        };
        arrow.or(edge).or(self.locks.shift)
    }

    /// An arrow key: lock to its axis, or release it when it holds.
    pub fn toggle_axis(&mut self, axis: Axis) {
        self.locks.axis = if self.locks.axis == Some(axis) {
            None
        } else {
            Some(axis)
        };
        self.locks.edge = None;
    }

    /// ↓: parallel to the reference edge, then perpendicular, then off.
    pub fn cycle_edge(&mut self) {
        self.locks.axis = None;
        self.locks.edge = match self.locks.edge {
            None => Some(SnapKind::Parallel),
            Some(SnapKind::Parallel) => Some(SnapKind::Perpendicular),
            _ => None,
        };
    }
}

/// What never snaps: the tool's moving elements and the hidden ones,
/// sorted.
fn skip_of(tool: &ToolState, inputs: &SnapInputs) -> Vec<ElementId> {
    let mut skip: Vec<ElementId> = tool.moving().to_vec();
    skip.extend(inputs.hidden.iter().copied());
    skip.sort();
    skip.dedup();
    skip
}

/// While editing, faces, edges and elements of anything but what is
/// edited are not picked; their points still snap.
fn filter_editing(doc: &Document, editing: Option<EditState>, s: &mut Option<SnapResult>) {
    if editing.is_none() {
        return;
    }
    if let Some(s) = s.as_mut() {
        if s.element
            .is_some_and(|e| !editing::editable(doc, editing, e))
        {
            s.element = None;
            s.face = None;
            s.normal = None;
        }
    }
}

/// The pick held to the line through `anchor` along `d`: a snapped point
/// projected onto it, else the line's point closest to the cursor ray.
fn on_line(
    s: Option<SnapResult>,
    ray: &Ray,
    anchor: Point3,
    kind: SnapKind,
    d: Vec3,
) -> SnapResult {
    let snapped = s.filter(|s| {
        !matches!(
            s.kind,
            SnapKind::Ground
                | SnapKind::OnFace
                | SnapKind::OnAxis(_)
                | SnapKind::Parallel
                | SnapKind::Perpendicular
        )
    });
    let point = match snapped {
        Some(s) => anchor + d * (s.point - anchor).dot(d),
        None => {
            let r = ray.dir.as_vec();
            let w = ray.origin - anchor;
            let (dr, rr, dw, rw) = (d.dot(r), r.dot(r), d.dot(w), r.dot(w));
            let den = rr - dr * dr;
            let t = if den.abs() < 1e-9 {
                0.0
            } else {
                (rr * dw - dr * rw) / den
            };
            anchor + d * t
        }
    };
    SnapResult {
        point,
        kind,
        element: None,
        face: None,
        normal: None,
        edge_dir: None,
    }
}

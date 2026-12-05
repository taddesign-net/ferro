//! Symbolic lines of family instances in plan and section views (ADR 0013
//! amendment *symbolic lines* §5).

use ferro_core::algo::Kernel;
use ferro_core::geom::Arc;
use ferro_core::math::tol::{ANGLE_TOL, VERTEX_TOL};
use ferro_core::model::family::{
    self, EvaluatedSymbolicLine, FamilyCache, SymbolicEdge, SymbolicPlane,
};
use ferro_core::model::family_instance::regenerate_instance_at;
use ferro_core::model::family_type::family_of;
use ferro_core::model::view::{DetailLevel, View, ViewType};
use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::topo::Body;
use ferro_core::{BoundingBox3, Point3, UnitVec3, Vec3};
use std::collections::BTreeMap;

/// Largest angle one straight piece of a drawn arc spans, radians (5°).
const ARC_STEP: f64 = 0.087_266_462_599_716_48;

/// Where a view draws symbolic lines; 3D views draw none.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SymbolicView {
    /// A plan view: `plan` lines of instances whose local Z is vertical,
    /// projected to the cut height. Heights are model z, mm.
    Plan {
        /// The cut height (level elevation plus the view range's cut), mm.
        cut_z: f64,
        /// The bottom of the view range, mm.
        bottom_z: f64,
        /// The top of the view range, mm.
        top_z: f64,
    },
    /// A section view: `front` lines of instances whose local Y is along
    /// the view direction, projected onto the section plane.
    Section {
        /// A point of the section plane (model mm).
        point: Point3,
        /// The normal of the side cut away.
        normal: UnitVec3,
    },
}

impl SymbolicView {
    /// The symbolic-line view of `view`; `level_elevation_mm` places a
    /// plan's range. `None` for a 3D view.
    pub fn of(view: &View, level_elevation_mm: f64) -> Option<SymbolicView> {
        match &view.view_type {
            ViewType::View3D { .. } => None,
            ViewType::PlanView { view_range } => Some(SymbolicView::Plan {
                cut_z: level_elevation_mm + view_range.cut_height.mm(),
                bottom_z: level_elevation_mm + view_range.bottom.mm(),
                top_z: level_elevation_mm + view_range.top.mm(),
            }),
            ViewType::SectionView { section_plane, .. } => Some(SymbolicView::Section {
                point: section_plane.point,
                normal: section_plane.normal,
            }),
        }
    }
}

/// One straight piece of a drawn symbolic line, in model mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SymbolicSegment {
    /// The instance the line belongs to (picking it picks this).
    pub element: ElementId,
    /// Start (mm).
    pub a: Point3,
    /// End (mm).
    pub b: Point3,
    /// Drawn dashed.
    pub dashed: bool,
}

/// An instance's placed lines and the axes that decide where they show.
#[derive(Debug, Clone)]
struct Placed {
    local_y: Vec3,
    local_z: Vec3,
    bounds: Option<BoundingBox3>,
    lines: Vec<EvaluatedSymbolicLine>,
}

/// The placed symbolic lines of every family instance of a document at
/// one detail level. Derived data, never saved; an instance is
/// regenerated only when it, its type, family or host changed.
#[derive(Debug, Default)]
pub struct SymbolicLines {
    doc: Option<Document>,
    detail: Option<family::DetailLevel>,
    placed: BTreeMap<ElementId, Placed>,
    cache: FamilyCache,
    revision: u64,
}

fn family_detail(d: DetailLevel) -> family::DetailLevel {
    match d {
        DetailLevel::Coarse => family::DetailLevel::Coarse,
        DetailLevel::Medium => family::DetailLevel::Medium,
        DetailLevel::Fine => family::DetailLevel::Fine,
    }
}

impl SymbolicLines {
    /// Move to `doc` at `detail`. Returns whether any instance's lines
    /// changed. An instance that fails to regenerate draws no lines.
    pub fn sync(
        &mut self,
        doc: &Document,
        detail: DetailLevel,
        kernel: Option<&dyn Kernel>,
    ) -> bool {
        let detail = family_detail(detail);
        let same_detail = self.detail == Some(detail);
        if same_detail && self.doc.as_ref().is_some_and(|p| crate::same_doc(p, doc)) {
            return false;
        }
        let prev = self.doc.take();
        let kept = |id: ElementId| -> bool {
            let Some(p) = prev.as_ref() else { return false };
            let Some(e) = doc.get(id) else { return false };
            let deps = [
                Some(id),
                e.type_id,
                family_of(doc, e),
                e.as_family_instance()
                    .and_then(|f| f.host.as_ref())
                    .map(|h| h.element),
            ];
            same_detail && deps.iter().flatten().all(|d| p.same_element(doc, *d))
        };
        let host_body = |id: ElementId| -> Option<Body> {
            let h = doc.get(id)?;
            match &h.body {
                ElementBody::Form(f) => Some(f.body.clone()),
                _ => h.geometry().cloned(),
            }
        };
        let mut placed = BTreeMap::new();
        let mut changed = false;
        for e in doc.elements().filter(|e| e.as_family_instance().is_some()) {
            if kept(e.id) {
                if let Some(p) = self.placed.remove(&e.id) {
                    placed.insert(e.id, p);
                }
                continue;
            }
            changed = true;
            let (r, _) = regenerate_instance_at(doc, e, &host_body, kernel, &self.cache, detail);
            let Some(r) = r.filter(|r| !r.symbolic_lines.is_empty()) else {
                continue;
            };
            let t = &r.placement.transform;
            placed.insert(
                e.id,
                Placed {
                    local_y: t.apply_vec(Vec3::Y),
                    local_z: t.apply_vec(Vec3::Z),
                    bounds: r.body.bounding_box(),
                    lines: r.symbolic_lines,
                },
            );
        }
        changed |= !self.placed.is_empty();
        self.placed = placed;
        self.doc = Some(doc.clone());
        self.detail = Some(detail);
        if changed {
            self.revision += 1;
        }
        changed
    }

    /// Increases whenever a sync changed any instance's lines.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The pieces `view` draws, in element order, skipping elements for
    /// which `skip` is true (hidden, closed worksets).
    pub fn segments(
        &self,
        view: &SymbolicView,
        skip: impl Fn(ElementId) -> bool,
    ) -> Vec<SymbolicSegment> {
        let mut out = Vec::new();
        for (id, p) in &self.placed {
            if skip(*id) {
                continue;
            }
            let (plane, project): (SymbolicPlane, Box<dyn Fn(Point3) -> Point3>) = match *view {
                SymbolicView::Plan {
                    cut_z,
                    bottom_z,
                    top_z,
                } => {
                    if !parallel(p.local_z, Vec3::Z) || !in_range(p, bottom_z, top_z) {
                        continue;
                    }
                    (
                        SymbolicPlane::Plan,
                        Box::new(move |q: Point3| Point3::new(q.x, q.y, cut_z)),
                    )
                }
                SymbolicView::Section { point, normal } => {
                    let n = normal.as_vec();
                    if !parallel(p.local_y, n) || !kept_side(p, point, n) {
                        continue;
                    }
                    (
                        SymbolicPlane::Front,
                        Box::new(move |q: Point3| q - n * (q - point).dot(n)),
                    )
                }
            };
            for line in p.lines.iter().filter(|l| l.plane == plane) {
                for edge in &line.edges {
                    let pts = edge_points(edge);
                    for w in pts.windows(2) {
                        let (a, b) = (project(w[0]), project(w[1]));
                        if a.distance_to(b) > VERTEX_TOL {
                            out.push(SymbolicSegment {
                                element: *id,
                                a,
                                b,
                                dashed: line.dashed,
                            });
                        }
                    }
                }
            }
        }
        out
    }
}

/// `a` ∥ `b` (either sense) within `ANGLE_TOL`; a zero vector never is.
pub(crate) fn parallel(a: Vec3, b: Vec3) -> bool {
    let (la, lb) = (a.length(), b.length());
    la > 0.0 && lb > 0.0 && a.cross(b).length() <= ANGLE_TOL * la * lb
}

/// The instance reaches the plan's view range (its body's z extent, or
/// its lines' when it has no body).
fn in_range(p: &Placed, bottom_z: f64, top_z: f64) -> bool {
    let (lo, hi) = match p.bounds {
        Some(b) => (b.min.z, b.max.z),
        None => {
            let zs = p
                .lines
                .iter()
                .flat_map(|l| &l.edges)
                .flat_map(|e| [e.start().z, e.end().z]);
            zs.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
                (lo.min(z), hi.max(z))
            })
        }
    };
    lo <= top_z + VERTEX_TOL && hi >= bottom_z - VERTEX_TOL
}

/// Some of the instance lies on the side a section keeps.
fn kept_side(p: &Placed, point: Point3, n: Vec3) -> bool {
    let Some(b) = p.bounds else { return true };
    let corners = [
        Point3::new(b.min.x, b.min.y, b.min.z),
        Point3::new(b.max.x, b.min.y, b.min.z),
        Point3::new(b.min.x, b.max.y, b.min.z),
        Point3::new(b.max.x, b.max.y, b.min.z),
        Point3::new(b.min.x, b.min.y, b.max.z),
        Point3::new(b.max.x, b.min.y, b.max.z),
        Point3::new(b.min.x, b.max.y, b.max.z),
        Point3::new(b.max.x, b.max.y, b.max.z),
    ];
    corners.iter().any(|c| (*c - point).dot(n) <= VERTEX_TOL)
}

/// The points an edge is drawn through: its ends, or its arc in pieces
/// of at most [`ARC_STEP`].
fn edge_points(e: &SymbolicEdge) -> Vec<Point3> {
    match *e {
        SymbolicEdge::Line { start, end } => vec![start, end],
        SymbolicEdge::Arc {
            start,
            through,
            end,
        } => Arc::from_three_points(start, through, end)
            .map(|a| a.tessellate(ARC_STEP))
            .unwrap_or_else(|_| vec![start, end]),
    }
}

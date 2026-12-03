use super::{CurveEdge, CurveEdgeId, EdgeId, FaceId, HalfEdgeId, LoopId, TopoError, VertexId};
use crate::geom::{polygon, Curve, Plane, Surface};
use crate::math::{tol, BoundingBox3, Point3, Transform, UnitVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Vertex {
    pub point: Point3,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HalfEdge {
    pub origin: VertexId,
    pub twin: Option<HalfEdgeId>,
    pub next: HalfEdgeId,
    pub prev: HalfEdgeId,
    pub loop_id: LoopId,
    pub edge: EdgeId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loop {
    pub first: HalfEdgeId,
    pub face: FaceId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Face {
    pub outer: LoopId,
    pub holes: Vec<LoopId>,
    pub surface: Surface,
    /// Faces sharing a smooth group render with shared normals (facets of one
    /// curved surface).
    pub smooth_group: Option<u32>,
}

/// Input for building a face: vertex loops in counter-clockwise order about
/// the outward normal (holes clockwise).
#[derive(Debug, Clone, PartialEq)]
pub struct FaceSpec {
    /// Keep this id (when rebuilding); `None` allocates a new one.
    pub id: Option<FaceId>,
    pub outer: Vec<VertexId>,
    pub holes: Vec<Vec<VertexId>>,
    /// `None` = plane through the outer loop.
    pub surface: Option<Surface>,
    /// Not kept by `rebuild`: groups follow the soft edges, and a face with no
    /// soft edge has none (a one-facet arc side too). A producer that makes
    /// soft edges passes these to [`Body::soften_spec_groups`].
    pub smooth_group: Option<u32>,
}

impl FaceSpec {
    pub fn new(outer: Vec<VertexId>) -> Self {
        FaceSpec {
            id: None,
            outer,
            holes: Vec::new(),
            surface: None,
            smooth_group: None,
        }
    }
}

/// A half-edge B-rep body. Maps are ordered for deterministic iteration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "BodyFile")]
pub struct Body {
    vertices: BTreeMap<VertexId, Vertex>,
    half_edges: BTreeMap<HalfEdgeId, HalfEdge>,
    edges: BTreeMap<EdgeId, [Option<HalfEdgeId>; 2]>,
    loops: BTreeMap<LoopId, Loop>,
    faces: BTreeMap<FaceId, Face>,
    /// Runs of edges that facet one exact curve (ADR 0030 amendment 2).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    curve_edges: BTreeMap<CurveEdgeId, CurveEdge>,
    /// Soft edges: drawn only in editing and wireframe; the faces either
    /// side form one smooth group (ADR 0030 amendment 4).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    soft_edges: BTreeSet<EdgeId>,
    /// Hidden edges: drawn only in editing (ADR 0030 amendment 4).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    hidden_edges: BTreeSet<EdgeId>,
    /// Single counter for all ids: an id is never reused (D-25).
    next_id: u32,
}

/// The stored form of a [`Body`]; reading it fills `soft_edges` of a body
/// saved before they existed.
#[derive(Deserialize)]
struct BodyFile {
    vertices: BTreeMap<VertexId, Vertex>,
    half_edges: BTreeMap<HalfEdgeId, HalfEdge>,
    edges: BTreeMap<EdgeId, [Option<HalfEdgeId>; 2]>,
    loops: BTreeMap<LoopId, Loop>,
    faces: BTreeMap<FaceId, Face>,
    #[serde(default)]
    curve_edges: BTreeMap<CurveEdgeId, CurveEdge>,
    #[serde(default)]
    soft_edges: BTreeSet<EdgeId>,
    #[serde(default)]
    hidden_edges: BTreeSet<EdgeId>,
    next_id: u32,
}

impl From<BodyFile> for Body {
    fn from(f: BodyFile) -> Body {
        let mut b = Body {
            vertices: f.vertices,
            half_edges: f.half_edges,
            edges: f.edges,
            loops: f.loops,
            faces: f.faces,
            curve_edges: f.curve_edges,
            soft_edges: f.soft_edges,
            hidden_edges: f.hidden_edges,
            next_id: f.next_id,
        };
        // Groups are derived from soft edges, so an empty set with grouped
        // faces is a body written before soft edges were stored (interop's
        // 12 → 13 migration gives the same set). Its group numbers stay as
        // written until the next rebuild.
        if b.soft_edges.is_empty() {
            b.soft_edges = b.same_group_edges();
        }
        b
    }
}

impl Default for Body {
    fn default() -> Self {
        Body {
            vertices: BTreeMap::new(),
            half_edges: BTreeMap::new(),
            edges: BTreeMap::new(),
            loops: BTreeMap::new(),
            faces: BTreeMap::new(),
            curve_edges: BTreeMap::new(),
            soft_edges: BTreeSet::new(),
            hidden_edges: BTreeSet::new(),
            next_id: 1,
        }
    }
}

impl Body {
    // ---------------------------------------------------------------- building

    /// Build a body from points and face loops given as indices into `points`.
    /// Returns the body and the face ids in input order.
    pub fn from_polygons(
        points: &[Point3],
        faces: &[Vec<usize>],
    ) -> Result<(Body, Vec<FaceId>), TopoError> {
        let mut b = Body::default();
        let vids: Vec<VertexId> = points.iter().map(|p| b.add_vertex(*p)).collect();
        let specs = faces
            .iter()
            .map(|f| {
                f.iter()
                    .map(|&i| {
                        vids.get(i)
                            .copied()
                            .ok_or_else(|| TopoError::NotFound(format!("point index {i}")))
                    })
                    .collect::<Result<Vec<_>, _>>()
                    .map(FaceSpec::new)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let vertices = b.vertices.clone();
        let ids = b.rebuild(vertices, specs)?;
        Ok((b, ids))
    }

    /// Allocate a new vertex (not yet used by any face).
    pub fn add_vertex(&mut self, p: Point3) -> VertexId {
        let id = VertexId(self.alloc());
        self.vertices.insert(id, Vertex { point: p });
        id
    }

    fn alloc(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Replace all faces. Vertices not referenced by any face are dropped.
    /// Edge, half-edge and loop ids are reused where the same vertex pair /
    /// face loop existed before, so ids stay stable across edits. A kept edge
    /// keeps its soft or hidden flag; a new edge is neither; smooth groups are
    /// then derived from the soft edges (ADR 0030 amendment 4 §2).
    pub fn rebuild(
        &mut self,
        vertices: BTreeMap<VertexId, Vertex>,
        specs: Vec<FaceSpec>,
    ) -> Result<Vec<FaceId>, TopoError> {
        // Previous ids keyed by geometry-independent keys.
        let old_edge: HashMap<(VertexId, VertexId), EdgeId> = self
            .half_edges
            .values()
            .map(|h| (self.edge_key(h), h.edge))
            .collect();
        let old_he: HashMap<(VertexId, VertexId), HalfEdgeId> = self
            .half_edges
            .iter()
            .map(|(id, h)| ((h.origin, self.half_edges[&h.next].origin), *id))
            .collect();
        let old_loops: HashMap<FaceId, Vec<LoopId>> = self
            .faces
            .iter()
            .map(|(fid, f)| {
                let mut v = vec![f.outer];
                v.extend(&f.holes);
                (*fid, v)
            })
            .collect();

        let mut nb = Body {
            vertices: BTreeMap::new(),
            half_edges: BTreeMap::new(),
            edges: BTreeMap::new(),
            loops: BTreeMap::new(),
            faces: BTreeMap::new(),
            curve_edges: BTreeMap::new(),
            soft_edges: BTreeSet::new(),
            hidden_edges: BTreeSet::new(),
            next_id: self.next_id,
        };
        let mut directed: HashMap<(VertexId, VertexId), HalfEdgeId> = HashMap::new();
        let mut face_ids = Vec::with_capacity(specs.len());

        for spec in specs {
            let fid = match spec.id {
                Some(id) => {
                    if nb.faces.contains_key(&id) {
                        return Err(TopoError::Corrupt(format!("duplicate face {id}")));
                    }
                    id
                }
                None => FaceId(nb.alloc()),
            };
            let reuse_loops = old_loops.get(&fid).cloned().unwrap_or_default();
            let mut loop_ids = Vec::new();
            for (li, verts) in std::iter::once(&spec.outer).chain(&spec.holes).enumerate() {
                Self::check_loop(verts, &vertices)?;
                let lid = match reuse_loops.get(li) {
                    Some(l) if !nb.loops.contains_key(l) => *l,
                    _ => LoopId(nb.alloc()),
                };
                let n = verts.len();
                let mut hes = Vec::with_capacity(n);
                for i in 0..n {
                    let key = (verts[i], verts[(i + 1) % n]);
                    if directed.contains_key(&key) {
                        return Err(TopoError::NonManifold);
                    }
                    let hid = match old_he.get(&key) {
                        Some(h) if !nb.half_edges.contains_key(h) => *h,
                        _ => HalfEdgeId(nb.alloc()),
                    };
                    directed.insert(key, hid);
                    hes.push(hid);
                }
                for i in 0..n {
                    nb.half_edges.insert(
                        hes[i],
                        HalfEdge {
                            origin: verts[i],
                            twin: None,
                            next: hes[(i + 1) % n],
                            prev: hes[(i + n - 1) % n],
                            loop_id: lid,
                            edge: EdgeId(0), // assigned below
                        },
                    );
                }
                nb.loops.insert(
                    lid,
                    Loop {
                        first: hes[0],
                        face: fid,
                    },
                );
                loop_ids.push(lid);
            }
            let surface = match spec.surface {
                Some(s) => s,
                None => {
                    let pts: Vec<Point3> = spec.outer.iter().map(|v| vertices[v].point).collect();
                    let n = polygon::polygon_normal(&pts).ok_or(TopoError::DegenerateLoop)?;
                    Surface::Plane(Plane::from_origin_normal(pts[0], n))
                }
            };
            nb.faces.insert(
                fid,
                Face {
                    outer: loop_ids[0],
                    holes: loop_ids[1..].to_vec(),
                    surface,
                    smooth_group: spec.smooth_group,
                },
            );
            face_ids.push(fid);
        }

        // Twins and edges.
        let keys: Vec<((VertexId, VertexId), HalfEdgeId)> =
            directed.iter().map(|(k, v)| (*k, *v)).collect();
        let mut sorted = keys;
        sorted.sort();
        for ((a, b), hid) in sorted {
            if nb.half_edges[&hid].edge != EdgeId(0) {
                continue;
            }
            let twin = directed.get(&(b, a)).copied();
            let key = if a < b { (a, b) } else { (b, a) };
            let eid = match old_edge.get(&key) {
                Some(e) if !nb.edges.contains_key(e) => *e,
                _ => EdgeId(nb.alloc()),
            };
            nb.edges.insert(eid, [Some(hid), twin]);
            if let Some(h) = nb.half_edges.get_mut(&hid) {
                h.edge = eid;
                h.twin = twin;
            }
            if let Some(t) = twin.and_then(|t| nb.half_edges.get_mut(&t)) {
                t.edge = eid;
                t.twin = Some(hid);
            }
        }

        // Keep only referenced vertices.
        for h in nb.half_edges.values() {
            if let Some(v) = vertices.get(&h.origin) {
                nb.vertices.insert(h.origin, v.clone());
            }
        }
        // Never move the counter backwards (allocations by the caller).
        nb.next_id = nb.next_id.max(self.next_id);
        // A curve edge survives only while all its edges do.
        nb.curve_edges = std::mem::take(&mut self.curve_edges)
            .into_iter()
            .filter(|(_, c)| c.edges.iter().all(|e| nb.edges.contains_key(e)))
            .collect();
        let soft: BTreeSet<EdgeId> = std::mem::take(&mut self.soft_edges)
            .into_iter()
            .filter(|e| nb.edge_faces_pair(*e).is_some())
            .collect();
        nb.hidden_edges = std::mem::take(&mut self.hidden_edges)
            .into_iter()
            .filter(|e| nb.edges.contains_key(e) && !soft.contains(e))
            .collect();
        nb.soft_edges = soft;
        nb.derive_smooth_groups();
        *self = nb;
        Ok(face_ids)
    }

    fn check_loop(
        verts: &[VertexId],
        vertices: &BTreeMap<VertexId, Vertex>,
    ) -> Result<(), TopoError> {
        if verts.len() < 3 {
            return Err(TopoError::DegenerateLoop);
        }
        let mut seen = std::collections::HashSet::new();
        for v in verts {
            if !vertices.contains_key(v) {
                return Err(TopoError::NotFound(format!("vertex {v}")));
            }
            if !seen.insert(*v) {
                return Err(TopoError::DegenerateLoop);
            }
        }
        Ok(())
    }

    fn edge_key(&self, h: &HalfEdge) -> (VertexId, VertexId) {
        let a = h.origin;
        let b = self.half_edges[&h.next].origin;
        if a < b {
            (a, b)
        } else {
            (b, a)
        }
    }

    /// The curve edges of this body, in id order.
    pub fn curve_edges(&self) -> impl Iterator<Item = (CurveEdgeId, &CurveEdge)> + '_ {
        self.curve_edges.iter().map(|(id, c)| (*id, c))
    }

    /// One curve edge.
    pub fn curve_edge(&self, id: CurveEdgeId) -> Result<&CurveEdge, TopoError> {
        self.curve_edges
            .get(&id)
            .ok_or_else(|| TopoError::NotFound(format!("curve edge {id}")))
    }

    /// The curve edge that edge `e` belongs to, if any (picking one edge of
    /// an arc picks the arc).
    pub fn curve_edge_of(&self, e: EdgeId) -> Option<CurveEdgeId> {
        self.curve_edges
            .iter()
            .find(|(_, c)| c.edges.contains(&e))
            .map(|(id, _)| *id)
    }

    /// Record `edges` (contiguous, in the curve's direction) as one curve
    /// edge of `curve`. Fails with `NotFound` for a missing edge and
    /// `Corrupt` when the edges are not contiguous, off the curve or already
    /// part of a curve edge.
    pub fn add_curve_edge(
        &mut self,
        curve: Curve,
        edges: Vec<EdgeId>,
    ) -> Result<CurveEdgeId, TopoError> {
        for e in &edges {
            if !self.edges.contains_key(e) {
                return Err(TopoError::NotFound(format!("edge {e}")));
            }
            if self.curve_edge_of(*e).is_some() {
                return Err(TopoError::Corrupt(format!(
                    "edge {e} is already in a curve edge"
                )));
            }
        }
        let id = CurveEdgeId(self.alloc());
        self.curve_edges.insert(id, CurveEdge { curve, edges });
        if let Err(e) = self.check_curve_edge(id) {
            self.curve_edges.remove(&id);
            return Err(e);
        }
        Ok(id)
    }

    /// Forget a curve edge; its edges stay as plain edges.
    pub fn remove_curve_edge(&mut self, id: CurveEdgeId) -> Option<CurveEdge> {
        self.curve_edges.remove(&id)
    }

    /// The two vertices of edge `e`.
    pub fn edge_vertices(&self, e: EdgeId) -> Option<(VertexId, VertexId)> {
        let h = &self.half_edges[&self.edges.get(&e)?[0]?];
        Some((h.origin, self.half_edges[&h.next].origin))
    }

    /// The edge joining vertices `a` and `b`, if any.
    pub fn edge_between(&self, a: VertexId, b: VertexId) -> Option<EdgeId> {
        self.half_edges.values().find_map(|h| {
            let o = self.half_edges[&h.next].origin;
            ((h.origin == a && o == b) || (h.origin == b && o == a)).then_some(h.edge)
        })
    }

    /// Vertices of a curve edge in curve order (a closed one does not repeat
    /// its first vertex); `None` if its edges are missing or not contiguous.
    pub fn curve_edge_vertices(&self, id: CurveEdgeId) -> Option<Vec<VertexId>> {
        let c = self.curve_edges.get(&id)?;
        let ends: Vec<(VertexId, VertexId)> = c
            .edges
            .iter()
            .map(|e| self.edge_vertices(*e))
            .collect::<Option<_>>()?;
        let (a, b) = *ends.first()?;
        let first = match ends.get(1) {
            Some(&(c2, d2)) if a == c2 || a == d2 => b,
            Some(_) => a,
            None => {
                let s = c.curve.start();
                let da = self.point(a)?.distance_to(s);
                let db = self.point(b)?.distance_to(s);
                if da <= db {
                    a
                } else {
                    b
                }
            }
        };
        let mut out = vec![first];
        let mut cur = first;
        for (x, y) in &ends {
            cur = if *x == cur {
                *y
            } else if *y == cur {
                *x
            } else {
                return None;
            };
            out.push(cur);
        }
        if out.len() > 2 && out.first() == out.last() {
            out.pop();
        }
        let mut seen = std::collections::HashSet::new();
        out.iter().all(|v| seen.insert(*v)).then_some(out)
    }

    /// Current faces as specs (with ids), for algorithms that rebuild.
    pub fn face_specs(&self) -> Vec<FaceSpec> {
        self.faces
            .iter()
            .map(|(fid, f)| FaceSpec {
                id: Some(*fid),
                outer: self.loop_vertices(f.outer),
                holes: f.holes.iter().map(|l| self.loop_vertices(*l)).collect(),
                surface: Some(f.surface),
                smooth_group: f.smooth_group,
            })
            .collect()
    }

    pub fn vertex_map(&self) -> BTreeMap<VertexId, Vertex> {
        self.vertices.clone()
    }

    // ------------------------------------------------- soft and hidden edges

    /// The soft edges, in id order (ADR 0030 amendment 4).
    pub fn soft_edges(&self) -> impl Iterator<Item = EdgeId> + '_ {
        self.soft_edges.iter().copied()
    }

    /// The hidden edges, in id order (ADR 0030 amendment 4).
    pub fn hidden_edges(&self) -> impl Iterator<Item = EdgeId> + '_ {
        self.hidden_edges.iter().copied()
    }

    /// Whether `e` is a soft edge.
    pub fn is_soft(&self, e: EdgeId) -> bool {
        self.soft_edges.contains(&e)
    }

    /// Whether `e` is a hidden edge.
    pub fn is_hidden(&self, e: EdgeId) -> bool {
        self.hidden_edges.contains(&e)
    }

    /// The faces on the two sides of edge `e` (`None` for an open side);
    /// `None` when the edge does not exist.
    pub fn edge_faces(&self, e: EdgeId) -> Option<[Option<FaceId>; 2]> {
        let hs = self.edges.get(&e)?;
        let face = |h: &Option<HalfEdgeId>| {
            h.and_then(|h| self.half_edges.get(&h))
                .and_then(|h| self.loops.get(&h.loop_id))
                .map(|l| l.face)
        };
        Some([face(&hs[0]), face(&hs[1])])
    }

    /// The two different faces of `e`, when it has a face on each side.
    fn edge_faces_pair(&self, e: EdgeId) -> Option<(FaceId, FaceId)> {
        match self.edge_faces(e)? {
            [Some(a), Some(b)] if a != b => Some((a, b)),
            _ => None,
        }
    }

    /// Edges whose two faces share a smooth group.
    fn same_group_edges(&self) -> BTreeSet<EdgeId> {
        let group = |f: FaceId| self.faces.get(&f).and_then(|f| f.smooth_group);
        self.edges
            .keys()
            .copied()
            .filter(|e| {
                self.edge_faces_pair(*e)
                    .is_some_and(|(a, b)| group(a).is_some() && group(a) == group(b))
            })
            .collect()
    }

    /// Set each face's smooth group from the soft edges: faces joined
    /// through soft edges form one group, numbered by its lowest face id; a
    /// face with no soft edge has none.
    fn derive_smooth_groups(&mut self) {
        let mut root: BTreeMap<FaceId, FaceId> = self.faces.keys().map(|f| (*f, *f)).collect();
        fn find(root: &mut BTreeMap<FaceId, FaceId>, f: FaceId) -> FaceId {
            let mut r = f;
            while let Some(&p) = root.get(&r) {
                if p == r {
                    break;
                }
                r = p;
            }
            root.insert(f, r);
            r
        }
        let pairs: Vec<(FaceId, FaceId)> = self
            .soft_edges
            .iter()
            .filter_map(|e| self.edge_faces_pair(*e))
            .collect();
        let mut joined = BTreeSet::new();
        for (a, b) in pairs {
            let (ra, rb) = (find(&mut root, a), find(&mut root, b));
            root.insert(ra.max(rb), ra.min(rb));
            joined.insert(a);
            joined.insert(b);
        }
        let ids: Vec<FaceId> = self.faces.keys().copied().collect();
        for f in ids {
            let r = find(&mut root, f);
            let g = joined.contains(&f).then_some(r.0);
            if let Some(face) = self.faces.get_mut(&f) {
                face.smooth_group = g;
            }
        }
    }

    /// Make soft every edge not in `kept` between two of `faces` whose
    /// `groups` entries (same order) are one smooth group: what fold,
    /// extrude and sweep call after `rebuild` for the faces they made, with
    /// `kept` the edge ids from before it (a kept edge keeps its flag).
    pub fn soften_spec_groups(
        &mut self,
        faces: &[FaceId],
        groups: &[Option<u32>],
        kept: &BTreeSet<EdgeId>,
    ) {
        let of: BTreeMap<FaceId, u32> = faces
            .iter()
            .zip(groups)
            .filter_map(|(f, g)| g.map(|g| (*f, g)))
            .collect();
        let add: Vec<EdgeId> = self
            .edges
            .keys()
            .copied()
            .filter(|e| {
                !kept.contains(e)
                    && self
                        .edge_faces_pair(*e)
                        .is_some_and(|(a, b)| of.get(&a).is_some_and(|g| of.get(&b) == Some(g)))
            })
            .collect();
        if add.is_empty() {
            return;
        }
        for e in add {
            self.hidden_edges.remove(&e);
            self.soft_edges.insert(e);
        }
        self.derive_smooth_groups();
    }

    /// Make `edges` soft (`soft`) or hard. Softening a hidden edge shows it.
    /// Returns the edges made hard whose two faces stay one smooth group
    /// through other soft edges. Every edge must exist and have a different
    /// face on each side; otherwise nothing changes.
    pub fn set_soft(&mut self, edges: &[EdgeId], soft: bool) -> Result<Vec<EdgeId>, TopoError> {
        for e in edges {
            if !self.edges.contains_key(e) {
                return Err(TopoError::NotFound(format!("edge {e}")));
            }
            if self.edge_faces_pair(*e).is_none() {
                return Err(TopoError::NotClosed);
            }
        }
        for e in edges {
            if soft {
                self.soft_edges.insert(*e);
                self.hidden_edges.remove(e);
            } else {
                self.soft_edges.remove(e);
            }
        }
        self.derive_smooth_groups();
        if soft {
            return Ok(Vec::new());
        }
        let group = |f: FaceId| self.faces.get(&f).and_then(|f| f.smooth_group);
        let mut still: Vec<EdgeId> = edges
            .iter()
            .copied()
            .filter(|e| {
                self.edge_faces_pair(*e)
                    .is_some_and(|(a, b)| group(a).is_some() && group(a) == group(b))
            })
            .collect();
        still.sort_unstable();
        still.dedup();
        Ok(still)
    }

    /// Hide `edges` (`hidden`) or show them. Hiding a soft edge makes it
    /// hard. Every edge must exist; otherwise nothing changes.
    pub fn set_hidden(&mut self, edges: &[EdgeId], hidden: bool) -> Result<(), TopoError> {
        if let Some(e) = edges.iter().find(|e| !self.edges.contains_key(e)) {
            return Err(TopoError::NotFound(format!("edge {e}")));
        }
        let mut regroup = false;
        for e in edges {
            if hidden {
                self.hidden_edges.insert(*e);
                regroup |= self.soft_edges.remove(e);
            } else {
                self.hidden_edges.remove(e);
            }
        }
        if regroup {
            self.derive_smooth_groups();
        }
        Ok(())
    }

    /// Allocate a fresh smooth-group number.
    pub fn alloc_smooth_group(&mut self) -> u32 {
        self.alloc()
    }

    // ---------------------------------------------------------------- queries

    pub fn face_ids(&self) -> impl Iterator<Item = FaceId> + '_ {
        self.faces.keys().copied()
    }
    pub fn face(&self, id: FaceId) -> Result<&Face, TopoError> {
        self.faces
            .get(&id)
            .ok_or_else(|| TopoError::NotFound(format!("face {id}")))
    }
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }
    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }
    pub fn point(&self, v: VertexId) -> Option<Point3> {
        self.vertices.get(&v).map(|x| x.point)
    }
    pub fn vertices(&self) -> impl Iterator<Item = (VertexId, Point3)> + '_ {
        self.vertices.iter().map(|(id, v)| (*id, v.point))
    }

    pub fn loop_vertices(&self, l: LoopId) -> Vec<VertexId> {
        let Some(lp) = self.loops.get(&l) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut h = lp.first;
        loop {
            let he = &self.half_edges[&h];
            out.push(he.origin);
            h = he.next;
            if h == lp.first || out.len() > self.half_edges.len() {
                break;
            }
        }
        out
    }

    pub fn loop_points(&self, l: LoopId) -> Vec<Point3> {
        self.loop_vertices(l)
            .iter()
            .map(|v| self.vertices[v].point)
            .collect()
    }

    /// Outer loop points of a face.
    pub fn face_points(&self, f: FaceId) -> Result<Vec<Point3>, TopoError> {
        Ok(self.loop_points(self.face(f)?.outer))
    }

    /// Area vector of a face: Σ over loops of ½ Σ pᵢ × pᵢ₊₁ (holes subtract
    /// because they run clockwise).
    pub fn face_area_vector(&self, f: FaceId) -> Result<Vec3, TopoError> {
        let face = self.face(f)?;
        let mut a = Vec3::ZERO;
        for l in std::iter::once(&face.outer).chain(&face.holes) {
            let pts = self.loop_points(*l);
            let o = pts[0];
            for i in 1..pts.len() - 1 {
                a += (pts[i] - o).cross(pts[i + 1] - o) * 0.5;
            }
        }
        Ok(a)
    }

    pub fn face_normal(&self, f: FaceId) -> Result<UnitVec3, TopoError> {
        match self.face(f)?.surface {
            Surface::Plane(p) => Ok(p.normal()),
            Surface::Cylinder(_) => self
                .face_area_vector(f)?
                .normalize()
                .ok_or(TopoError::DegenerateLoop),
        }
    }

    pub fn face_area(&self, f: FaceId) -> Result<f64, TopoError> {
        Ok(self.face_area_vector(f)?.length())
    }

    /// Triangles covering face `f` (holes supported), as vertex ids,
    /// counter-clockwise about the face normal: ear clipping in the face
    /// plane. Collinear boundary vertices may be left out of every triangle.
    ///
    /// Fails with `NotFound` for an unknown face and `DegenerateLoop` when
    /// the face cannot be triangulated.
    pub fn face_triangles(&self, f: FaceId) -> Result<Vec<[VertexId; 3]>, TopoError> {
        let face = self.face(f)?;
        let n = self.face_normal(f)?;
        let mut ids = self.loop_vertices(face.outer);
        let first = self
            .point(*ids.first().ok_or(TopoError::DegenerateLoop)?)
            .ok_or(TopoError::DegenerateLoop)?;
        let plane = Plane::from_origin_normal(first, n);
        let mut holes = Vec::new();
        for h in &face.holes {
            holes.push(ids.len());
            ids.extend(self.loop_vertices(*h));
        }
        let pts: Vec<Point3> = ids
            .iter()
            .map(|v| self.point(*v).ok_or(TopoError::DegenerateLoop))
            .collect::<Result<_, _>>()?;
        let flat: Vec<f64> = pts
            .iter()
            .flat_map(|p| {
                let q = plane.to_local(*p);
                [q.x, q.y]
            })
            .collect();
        let idx = earcutr::earcut(&flat, &holes, 2).map_err(|_| TopoError::DegenerateLoop)?;
        let mut tris = Vec::with_capacity(idx.len() / 3);
        for t in idx.chunks_exact(3) {
            let (a, b, c) = (pts[t[0]], pts[t[1]], pts[t[2]]);
            // earcut output winding is not guaranteed; orient to the normal.
            if (b - a).cross(c - a).dot(n.as_vec()) >= 0.0 {
                tris.push([ids[t[0]], ids[t[1]], ids[t[2]]]);
            } else {
                tris.push([ids[t[0]], ids[t[2]], ids[t[1]]]);
            }
        }
        Ok(tris)
    }

    /// Faces adjacent to `f` across its outer-loop edges, in loop order
    /// (`None` for open edges).
    pub fn neighbors(&self, f: FaceId) -> Result<Vec<Option<FaceId>>, TopoError> {
        let face = self.face(f)?;
        let first = self.loops[&face.outer].first;
        let mut out = Vec::new();
        let mut h = first;
        loop {
            let he = &self.half_edges[&h];
            out.push(he.twin.map(|t| {
                let lid = self.half_edges[&t].loop_id;
                self.loops[&lid].face
            }));
            h = he.next;
            if h == first {
                break;
            }
        }
        Ok(out)
    }

    /// All edges as segments, for rendering and snapping.
    pub fn edges(&self) -> impl Iterator<Item = (EdgeId, Point3, Point3)> + '_ {
        self.edges.iter().filter_map(|(eid, hs)| {
            let h = &self.half_edges[&hs[0]?];
            let a = self.vertices[&h.origin].point;
            let b = self.vertices[&self.half_edges[&h.next].origin].point;
            Some((*eid, a, b))
        })
    }

    /// `true` if every edge has two faces.
    pub fn is_closed(&self) -> bool {
        !self.half_edges.is_empty() && self.half_edges.values().all(|h| h.twin.is_some())
    }

    /// Signed volume (mm³) by the divergence theorem; meaningful when closed.
    pub fn volume(&self) -> f64 {
        self.faces
            .keys()
            .filter_map(|f| {
                let p = self.face_points(*f).ok()?[0];
                Some(p.to_vec().dot(self.face_area_vector(*f).ok()?))
            })
            .sum::<f64>()
            / 3.0
    }

    pub fn bounding_box(&self) -> Option<BoundingBox3> {
        BoundingBox3::from_points(self.vertices.values().map(|v| v.point))
    }

    // ---------------------------------------------------------------- edits

    /// Move vertices (ids unchanged). Planar face surfaces are refitted. A
    /// curve edge whose vertices all move by one vector moves with them; one
    /// moved otherwise becomes plain edges.
    pub fn move_vertices(&mut self, moves: &[(VertexId, Point3)]) -> Result<(), TopoError> {
        let mut delta: HashMap<VertexId, Vec3> = HashMap::new();
        for (v, p) in moves {
            let vx = self
                .vertices
                .get_mut(v)
                .ok_or_else(|| TopoError::NotFound(format!("vertex {v}")))?;
            delta.insert(*v, *p - vx.point);
            vx.point = *p;
        }
        let ids: Vec<CurveEdgeId> = self.curve_edges.keys().copied().collect();
        for id in ids {
            let verts = self.curve_edge_vertices(id).unwrap_or_default();
            let ds: Vec<Vec3> = verts
                .iter()
                .map(|v| delta.get(v).copied().unwrap_or(Vec3::ZERO))
                .collect();
            let Some(d) = ds.first().copied() else {
                continue;
            };
            let rigid = ds.iter().all(|x| (*x - d).length() <= tol::VERTEX_TOL);
            if rigid && d.length() <= tol::VERTEX_TOL {
                continue;
            }
            let moved = rigid
                .then(|| {
                    self.curve_edges[&id]
                        .curve
                        .transformed(&Transform::translation(d))
                })
                .and_then(Result::ok);
            match moved {
                Some(c) => {
                    if let Some(ce) = self.curve_edges.get_mut(&id) {
                        ce.curve = c;
                    }
                }
                None => {
                    self.curve_edges.remove(&id);
                }
            }
        }
        self.refit_planes();
        Ok(())
    }

    /// Apply a transform to all geometry.
    pub fn transform(&mut self, t: &Transform) {
        for v in self.vertices.values_mut() {
            v.point = t.apply(v.point);
        }
        self.curve_edges = std::mem::take(&mut self.curve_edges)
            .into_iter()
            .filter_map(|(id, mut c)| {
                c.curve = c.curve.transformed(t).ok()?;
                Some((id, c))
            })
            .collect();
        for f in self.faces.values_mut() {
            // Carry the plane frame along so its in-plane axis follows the
            // rotation (refit below snaps it to the moved points).
            if let Surface::Plane(pl) = &mut f.surface {
                if let Ok(moved) = pl.transformed(t) {
                    *pl = moved;
                }
            }
            if let Surface::Cylinder(c) = &mut f.surface {
                c.axis_origin = t.apply(c.axis_origin);
                if let Some(a) = t.apply_dir(c.axis) {
                    c.axis = a;
                }
                c.radius *= t.basis_x.length();
            }
        }
        if t.has_reflection() {
            // Reflection flips orientation: reverse every loop to stay outward.
            let specs: Vec<FaceSpec> = self
                .face_specs()
                .into_iter()
                .map(|mut s| {
                    s.outer.reverse();
                    s.holes.iter_mut().for_each(|h| h.reverse());
                    s.surface = match s.surface {
                        Some(Surface::Plane(_)) => None,
                        other => other,
                    };
                    s
                })
                .collect();
            let verts = self.vertices.clone();
            let _ = self.rebuild(verts, specs);
        }
        self.refit_planes();
    }

    fn refit_planes(&mut self) {
        let fids: Vec<FaceId> = self.faces.keys().copied().collect();
        for f in fids {
            if !self.faces[&f].surface.is_planar() {
                continue;
            }
            let pts = self.loop_points(self.faces[&f].outer);
            if let Some(n) = polygon::polygon_normal(&pts) {
                let old = match self.faces[&f].surface {
                    Surface::Plane(p) => p,
                    _ => unreachable!(),
                };
                // Keep the in-plane X axis when possible so textures don't
                // spin: the old axis projected into the new plane.
                let ox = old.x_axis().as_vec();
                let x = ox - n.as_vec() * ox.dot(n.as_vec());
                let pl = Plane::from_frame(pts[0], x, n.as_vec().cross(x))
                    .ok()
                    .filter(|p| p.normal().dot(n) > 1.0 - tol::ANGLE_TOL)
                    .unwrap_or_else(|| Plane::from_origin_normal(pts[0], n));
                if let Some(face) = self.faces.get_mut(&f) {
                    face.surface = Surface::Plane(pl);
                }
            }
        }
    }

    // ---------------------------------------------------------------- checks

    /// Validity of the body: links consistent, manifold, planar faces planar,
    /// no degenerate face, and no self-intersection (faces sharing no vertex
    /// do not touch; exact predicates, D-53). Fails with the matching
    /// `TopoError` (`SelfIntersecting` for the last rule).
    pub fn validate(&self) -> Result<(), TopoError> {
        let corrupt = |s: String| Err(TopoError::Corrupt(s));
        for (hid, h) in &self.half_edges {
            let Some(next) = self.half_edges.get(&h.next) else {
                return corrupt(format!("{hid}.next"));
            };
            if next.prev != *hid {
                return corrupt(format!("{hid}.next.prev"));
            }
            if next.loop_id != h.loop_id {
                return corrupt(format!("{hid} loop"));
            }
            if let Some(t) = h.twin {
                let Some(tw) = self.half_edges.get(&t) else {
                    return corrupt(format!("{hid}.twin"));
                };
                if tw.twin != Some(*hid) || tw.origin != next.origin || tw.edge != h.edge {
                    return Err(TopoError::NonManifold);
                }
            }
            if !self.vertices.contains_key(&h.origin) {
                return corrupt(format!("{hid}.origin"));
            }
        }
        for (fid, f) in &self.faces {
            for l in std::iter::once(&f.outer).chain(&f.holes) {
                if self.loops.get(l).map(|x| x.face) != Some(*fid) {
                    return corrupt(format!("{fid} loop {l}"));
                }
            }
            if let Surface::Plane(pl) = f.surface {
                for l in std::iter::once(&f.outer).chain(&f.holes) {
                    if self.loop_points(*l).iter().any(|p| !pl.contains(*p)) {
                        return Err(TopoError::NonPlanarFace(fid.to_string()));
                    }
                }
            }
            if self.face_area(*fid)? < tol::VERTEX_TOL * tol::VERTEX_TOL {
                return Err(TopoError::DegenerateLoop);
            }
        }
        for id in self.curve_edges.keys() {
            self.check_curve_edge(*id)?;
        }
        self.check_self_intersection()
    }

    /// A curve edge's edges exist and are contiguous, and its vertices lie on
    /// its curve within `VERTEX_TOL` plus the sagitta of a chord twice its
    /// longest edge (a vertex cut into a facet chord sits on the chord), and
    /// never less than the default facet's sagitta.
    fn check_curve_edge(&self, id: CurveEdgeId) -> Result<(), TopoError> {
        let c = &self.curve_edges[&id];
        let verts = self
            .curve_edge_vertices(id)
            .ok_or_else(|| TopoError::Corrupt(format!("curve edge {id} is not contiguous")))?;
        let pts: Vec<Point3> = verts.iter().filter_map(|v| self.point(*v)).collect();
        let slack = match &c.curve {
            Curve::Arc(a) => {
                let r = a.radius();
                let longest = pts
                    .iter()
                    .zip(pts.iter().cycle().skip(1))
                    .map(|(p, q)| p.distance_to(*q))
                    .fold(0.0, f64::max);
                let facet = r * (1.0 - (crate::geom::TESSELLATION_ANGLE * 0.5).cos());
                ((2.0 * longest).powi(2) / (8.0 * r)).max(facet)
            }
            _ => 0.0,
        };
        for (v, p) in verts.iter().zip(&pts) {
            let off = c.curve.closest_point(*p).distance_to(*p);
            if off > tol::VERTEX_TOL + slack {
                return Err(TopoError::Corrupt(format!(
                    "curve edge {id}: vertex {v} is {off:.3} mm off its curve"
                )));
            }
        }
        Ok(())
    }

    /// Faces meet only along shared edges and vertices (D-11): two planar
    /// faces that share no vertex must not touch at all. Decided with exact
    /// predicates (D-53) on the faces' triangles, after a sweep over face
    /// bounding boxes and a per-triangle box test.
    ///
    /// Limitations: faces sharing a vertex are not compared, curved faces
    /// are skipped, and so are faces that cannot be triangulated.
    fn check_self_intersection(&self) -> Result<(), TopoError> {
        struct Item {
            face: FaceId,
            verts: std::collections::BTreeSet<VertexId>,
            tris: Vec<([Point3; 3], BoundingBox3)>,
            bb: BoundingBox3,
        }
        let mut items: Vec<Item> = Vec::new();
        for (fid, f) in &self.faces {
            if !f.surface.is_planar() {
                continue;
            }
            let Ok(tris) = self.face_triangles(*fid) else {
                continue;
            };
            let mut out = Vec::with_capacity(tris.len());
            for t in tris {
                let (Some(a), Some(b), Some(c)) =
                    (self.point(t[0]), self.point(t[1]), self.point(t[2]))
                else {
                    continue;
                };
                let p = [a, b, c];
                if crate::geom::predicates::triangle_is_degenerate(p) {
                    continue;
                }
                if let Some(bb) = BoundingBox3::from_points(p) {
                    out.push((p, bb));
                }
            }
            let Some(bb) = out.iter().map(|t| t.1).reduce(BoundingBox3::union) else {
                continue;
            };
            let verts = std::iter::once(&f.outer)
                .chain(&f.holes)
                .flat_map(|l| self.loop_vertices(*l))
                .collect();
            items.push(Item {
                face: *fid,
                verts,
                tris: out,
                bb,
            });
        }
        // Sweep along x (stable sort: deterministic order).
        items.sort_by(|a, b| a.bb.min.x.total_cmp(&b.bb.min.x));
        for i in 0..items.len() {
            let a = &items[i];
            for b in &items[i + 1..] {
                if b.bb.min.x > a.bb.max.x {
                    break;
                }
                if !a.bb.intersects(b.bb) || a.verts.intersection(&b.verts).next().is_some() {
                    continue;
                }
                for (ta, ba) in &a.tris {
                    for (tb, bbx) in &b.tris {
                        if ba.intersects(*bbx)
                            && crate::geom::predicates::triangles_intersect(*ta, *tb)
                        {
                            let (x, y) = if a.face < b.face {
                                (a.face, b.face)
                            } else {
                                (b.face, a.face)
                            };
                            return Err(TopoError::SelfIntersecting(format!("faces {x} and {y}")));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Validity as a solid: structurally valid, closed and outward-facing (D-11).
    pub fn validate_solid(&self) -> Result<(), TopoError> {
        self.validate()?;
        if !self.is_closed() {
            return Err(TopoError::NotClosed);
        }
        if self.volume() <= 0.0 {
            return Err(TopoError::InwardFacing);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    /// Axis-aligned box `w × d × h` at the origin, outward faces.
    pub(crate) fn box_body(w: f64, d: f64, h: f64) -> (Body, Vec<FaceId>) {
        let p = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(w, 0.0, 0.0),
            Point3::new(w, d, 0.0),
            Point3::new(0.0, d, 0.0),
            Point3::new(0.0, 0.0, h),
            Point3::new(w, 0.0, h),
            Point3::new(w, d, h),
            Point3::new(0.0, d, h),
        ];
        let faces = vec![
            vec![0, 3, 2, 1], // bottom
            vec![4, 5, 6, 7], // top
            vec![0, 1, 5, 4], // south
            vec![1, 2, 6, 5], // east
            vec![2, 3, 7, 6], // north
            vec![3, 0, 4, 7], // west
        ];
        Body::from_polygons(&p, &faces).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::box_body;
    use super::*;

    /// An edge of `b` with a face on each side, and its two faces.
    fn inner_edge(b: &Body) -> (EdgeId, FaceId, FaceId) {
        b.edges
            .keys()
            .find_map(|e| b.edge_faces_pair(*e).map(|(f, g)| (*e, f, g)))
            .expect("an inner edge")
    }

    #[test]
    fn soft_edges_set_the_groups_and_survive_a_rebuild_that_keeps_their_ids() {
        let (mut b, _) = box_body(1000.0, 1000.0, 1000.0);
        let start = b.clone();
        let (e, f, g) = inner_edge(&b);
        assert!(b.set_soft(&[e], true).unwrap().is_empty());
        let group = b.face(f).unwrap().smooth_group;
        assert_eq!(group, Some(f.0.min(g.0)));
        assert_eq!(b.face(g).unwrap().smooth_group, group);
        b.set_hidden(&[e], true).unwrap();
        assert!(b.is_hidden(e) && !b.is_soft(e), "hiding hardens");
        assert_eq!(b.face(f).unwrap().smooth_group, None);
        b.set_soft(&[e], true).unwrap();
        assert!(b.is_soft(e) && !b.is_hidden(e), "softening shows");
        // Same faces rebuilt: same edge ids, same flags.
        let (v, specs) = (b.vertex_map(), b.face_specs());
        b.rebuild(v, specs).unwrap();
        assert!(b.is_soft(e));
        assert_eq!(b.face(g).unwrap().smooth_group, group);
        assert!(b.set_soft(&[e], false).unwrap().is_empty());
        assert_eq!(b, start, "hard again: the body as it was");
        assert_eq!(
            b.set_soft(&[EdgeId(99_999)], true),
            Err(TopoError::NotFound("edge e99999".into()))
        );
    }

    #[test]
    fn a_body_saved_without_soft_edges_reads_them_from_its_groups() {
        let (mut b, _) = box_body(1000.0, 1000.0, 1000.0);
        let (e, _, _) = inner_edge(&b);
        b.set_soft(&[e], true).unwrap();
        let mut hidden_too = b.clone();
        let other = b.edges.keys().copied().find(|x| *x != e).unwrap();
        hidden_too.set_hidden(&[other], true).unwrap();
        let text = serde_json::to_string(&hidden_too).unwrap();
        assert!(text.contains("\"soft_edges\"") && text.contains("\"hidden_edges\""));
        let back: Body = serde_json::from_str(&text).unwrap();
        assert_eq!(back, hidden_too, "round trip");
        // An older file: groups stored, no soft_edges key.
        let mut v: serde_json::Value = serde_json::to_value(&b).unwrap();
        v.as_object_mut().unwrap().remove("soft_edges");
        let old: Body = serde_json::from_value(v).unwrap();
        assert_eq!(old, b, "soft edges read from the groups");
        let (plain, _) = box_body(1000.0, 1000.0, 1000.0);
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("soft_edges") && !text.contains("hidden_edges"));
    }

    #[test]
    fn box_is_a_valid_solid() {
        let (b, _) = box_body(4000.0, 3000.0, 2800.0);
        b.validate_solid().unwrap();
        assert_eq!(
            (b.vertex_count(), b.edge_count(), b.face_count()),
            (8, 12, 6)
        );
        assert!((b.volume() - 4000.0 * 3000.0 * 2800.0).abs() < 1.0);
    }

    #[test]
    fn inverted_box_is_rejected() {
        let (b, _) = box_body(1000.0, 1000.0, 1000.0);
        let specs: Vec<FaceSpec> = b
            .face_specs()
            .into_iter()
            .map(|mut s| {
                s.outer.reverse();
                s.surface = None;
                s
            })
            .collect();
        let mut inv = b.clone();
        inv.rebuild(b.vertex_map(), specs).unwrap();
        assert_eq!(inv.validate_solid(), Err(TopoError::InwardFacing));
    }

    #[test]
    fn single_face_is_open_but_valid() {
        let (b, _) = Body::from_polygons(
            &[
                Point3::ORIGIN,
                Point3::new(1000.0, 0.0, 0.0),
                Point3::new(1000.0, 1000.0, 0.0),
            ],
            &[vec![0, 1, 2]],
        )
        .unwrap();
        b.validate().unwrap();
        assert!(!b.is_closed());
        assert_eq!(b.validate_solid(), Err(TopoError::NotClosed));
    }

    #[test]
    fn same_direction_edge_twice_is_non_manifold() {
        let p = [
            Point3::ORIGIN,
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(0.0, 1.0, 0.0),
            Point3::new(0.0, -1.0, 0.0),
        ];
        assert_eq!(
            Body::from_polygons(&p, &[vec![0, 1, 2], vec![0, 1, 3]]).map(|_| ()),
            Err(TopoError::NonManifold)
        );
    }

    #[test]
    fn degenerate_loops_fail() {
        let p = [Point3::ORIGIN, Point3::new(1.0, 0.0, 0.0)];
        assert_eq!(
            Body::from_polygons(&p, &[vec![0, 1]]).map(|_| ()),
            Err(TopoError::DegenerateLoop)
        );
    }

    #[test]
    fn rebuild_keeps_face_and_edge_ids() {
        let (mut b, ids) = box_body(1000.0, 1000.0, 1000.0);
        let edges_before: Vec<EdgeId> = b.edges().map(|e| e.0).collect();
        let specs = b.face_specs();
        b.rebuild(b.vertex_map(), specs).unwrap();
        assert_eq!(b.face_ids().collect::<Vec<_>>(), {
            let mut s = ids.clone();
            s.sort();
            s
        });
        assert_eq!(b.edges().map(|e| e.0).collect::<Vec<_>>(), edges_before);
    }

    #[test]
    fn neighbors_of_box_top_are_the_four_sides() {
        let (b, ids) = box_body(1000.0, 1000.0, 1000.0);
        let n = b.neighbors(ids[1]).unwrap();
        assert_eq!(n.len(), 4);
        assert!(n.iter().all(|f| f.is_some() && *f != Some(ids[0])));
    }

    #[test]
    fn reflection_keeps_solid_outward() {
        let (mut b, _) = box_body(1000.0, 2000.0, 3000.0);
        b.transform(&Transform::mirror(Point3::ORIGIN, UnitVec3::X));
        b.validate_solid().unwrap();
        assert!(b.volume() > 0.0);
    }

    /// Two boxes as one body (two shells), the second shifted by `dx`.
    fn two_boxes(dx: f64) -> Body {
        let (a, _) = box_body(1000.0, 1000.0, 1000.0);
        let mut p: Vec<Point3> = Vec::new();
        let mut faces: Vec<Vec<usize>> = Vec::new();
        for shift in [0.0, dx] {
            let mut map = std::collections::BTreeMap::new();
            for (v, q) in a.vertices() {
                map.insert(v, p.len());
                p.push(q + Vec3::new(shift, 0.0, 0.0));
            }
            for s in a.face_specs() {
                faces.push(s.outer.iter().map(|v| map[v]).collect());
            }
        }
        Body::from_polygons(&p, &faces).unwrap().0
    }

    #[test]
    fn interpenetrating_shells_are_self_intersecting() {
        let b = two_boxes(500.0);
        assert!(b.is_closed() && b.volume() > 0.0);
        assert!(matches!(
            b.validate_solid(),
            Err(TopoError::SelfIntersecting(_))
        ));
        assert_eq!(
            b.validate().map_err(|e| e.code()),
            Err("ferro.topo.self_intersecting")
        );
    }

    #[test]
    fn separate_shells_are_valid_and_touching_ones_are_not() {
        two_boxes(2000.0).validate_solid().unwrap();
        // Tolerance edge: exactly touching (coplanar faces, no shared vertex)
        // vs a hair apart.
        assert!(matches!(
            two_boxes(1000.0).validate(),
            Err(TopoError::SelfIntersecting(_))
        ));
        two_boxes(1000.0 + 1e-9).validate_solid().unwrap();
    }

    #[test]
    fn face_triangles_follow_the_face_normal() {
        let (b, ids) = box_body(1000.0, 1000.0, 1000.0);
        let t = b.face_triangles(ids[1]).unwrap();
        assert_eq!(t.len(), 2);
        let n = b.face_normal(ids[1]).unwrap().as_vec();
        for tri in t {
            let p: Vec<Point3> = tri.iter().map(|v| b.point(*v).unwrap()).collect();
            assert!((p[1] - p[0]).cross(p[2] - p[0]).dot(n) > 0.0);
        }
    }

    #[test]
    fn body_roundtrips_through_json() {
        let (b, _) = box_body(1000.0, 1000.0, 1000.0);
        let back: Body = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back, b);
    }

    /// A 24-sided prism of radius 600 and height 1000 with its top ring kept
    /// as one closed curve edge.
    fn ring_prism() -> (Body, CurveEdgeId, Vec<VertexId>) {
        use crate::geom::Arc;
        let n = 24;
        let r = 600.0;
        let at = |i: usize, z: f64| {
            let a = std::f64::consts::TAU * i as f64 / n as f64;
            Point3::new(r * a.cos(), r * a.sin(), z)
        };
        let mut pts: Vec<Point3> = (0..n).map(|i| at(i, 0.0)).collect();
        pts.extend((0..n).map(|i| at(i, 1000.0)));
        let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
        for i in 0..n {
            let j = (i + 1) % n;
            faces.push(vec![i, j, n + j, n + i]);
        }
        let (mut b, _) = Body::from_polygons(&pts, &faces).unwrap();
        let top: Vec<VertexId> = b
            .vertices()
            .filter(|(_, p)| p.z > 500.0)
            .map(|(v, _)| v)
            .collect();
        let edges: Vec<EdgeId> = (0..n)
            .map(|i| b.edge_between(top[i], top[(i + 1) % n]).unwrap())
            .collect();
        let plane = Plane::from_frame(Point3::new(0.0, 0.0, 1000.0), Vec3::X, Vec3::Y).unwrap();
        let c = Arc::circle(plane, r).unwrap();
        let id = b.add_curve_edge(Curve::Arc(c), edges).unwrap();
        (b, id, top)
    }

    #[test]
    fn curve_edge_validate_fails_on_a_moved_facet_vertex() {
        let (mut b, id, top) = ring_prism();
        b.validate_solid().unwrap();
        assert_eq!(b.curve_edge_vertices(id).unwrap().len(), 24);
        // Tolerance edge: 0.005 mm off stays valid.
        let mut nudged = b.clone();
        nudged.vertices.get_mut(&top[3]).unwrap().point.x += 0.005;
        nudged.validate().unwrap();
        // Moving one facet vertex well off the arc (not through
        // move_vertices, which would drop the curve edge) is caught.
        let p = b.point(top[3]).unwrap();
        b.vertices.get_mut(&top[3]).unwrap().point = Point3::new(p.x * 1.1, p.y * 1.1, p.z);
        // (The side quad bends too, so check the curve edge rule itself.)
        assert!(b.validate().is_err());
        let e = b.check_curve_edge(id).unwrap_err();
        assert_eq!(e.code(), "ferro.topo.corrupt");
    }

    #[test]
    fn curve_edge_moves_rigidly_and_drops_on_a_bend() {
        let (b, id, top) = ring_prism();
        // Push / pull of the top: every vertex moves by one vector.
        let mut up = b.clone();
        let moves: Vec<(VertexId, Point3)> = top
            .iter()
            .map(|v| (*v, up.point(*v).unwrap() + Vec3::new(0.0, 0.0, 300.0)))
            .collect();
        up.move_vertices(&moves).unwrap();
        up.validate_solid().unwrap();
        assert!((up.curve_edge(id).unwrap().curve.start().z - 1300.0).abs() < 1e-9);
        // One vertex alone: the ring is no arc any more.
        let mut bent = b.clone();
        let p = bent.point(top[0]).unwrap();
        bent.move_vertices(&[(top[0], p + Vec3::new(50.0, 0.0, 0.0))])
            .unwrap();
        assert!(bent.curve_edge(id).is_err());
        assert_eq!(
            bent.edge_count(),
            b.edge_count(),
            "edges stay as plain edges"
        );
    }

    #[test]
    fn curve_edge_follows_a_transform_far_away() {
        let (mut b, id, _) = ring_prism();
        let t = Transform::rotation(
            Point3::ORIGIN,
            Vec3::new(1.0, 1.0, 0.0).normalize().unwrap(),
            crate::math::Angle::from_deg(30.0),
        )
        .then(&Transform::translation(Vec3::new(5e6, -5e6, 0.0)));
        b.transform(&t);
        b.validate_solid().unwrap();
        assert!(b.curve_edge(id).is_ok());
    }

    #[test]
    fn curve_edge_round_trips_and_old_files_load() {
        let (b, id, _) = ring_prism();
        let json = serde_json::to_string(&b).unwrap();
        assert!(json.contains("\"curve_edges\""));
        let back: Body = serde_json::from_str(&json).unwrap();
        assert_eq!(back, b);
        assert!(back.curve_edge(id).is_ok());
        // A body without curve edges writes no key, and a file without the
        // key (written before ADR 0030 amendment 2) loads.
        let (plain, _) = box_body(1000.0, 1000.0, 1000.0);
        let old = serde_json::to_string(&plain).unwrap();
        assert!(!old.contains("curve_edges"));
        let loaded: Body = serde_json::from_str(&old).unwrap();
        assert_eq!(loaded.curve_edges().count(), 0);
        assert_eq!(loaded, plain);
    }

    #[test]
    fn curve_edge_refuses_bad_edges() {
        let (mut b, id, top) = ring_prism();
        let c = b.curve_edge(id).unwrap().clone();
        // Already in a curve edge.
        assert!(b.add_curve_edge(c.curve.clone(), vec![c.edges[0]]).is_err());
        b.remove_curve_edge(id);
        // Not contiguous.
        let e = b.add_curve_edge(c.curve.clone(), vec![c.edges[0], c.edges[5]]);
        assert_eq!(e.unwrap_err().code(), "ferro.topo.corrupt");
        // A missing edge.
        let e = b.add_curve_edge(c.curve.clone(), vec![EdgeId(999_999)]);
        assert_eq!(e.unwrap_err().code(), "ferro.topo.not_found");
        // A rebuild that removes one of its edges drops it.
        let again = b.add_curve_edge(c.curve.clone(), c.edges.clone()).unwrap();
        let mut specs = b.face_specs();
        let top_face = specs
            .iter()
            .position(|s| s.outer.contains(&top[0]) && s.outer.contains(&top[12]))
            .unwrap();
        // Split the top face along a diameter: the ring edges survive.
        let f = specs.remove(top_face);
        let (half_a, half_b): (Vec<VertexId>, Vec<VertexId>) = {
            let o = &f.outer;
            let i0 = o.iter().position(|v| *v == top[0]).unwrap();
            let rot: Vec<VertexId> = o[i0..].iter().chain(&o[..i0]).copied().collect();
            (
                rot[..=12].to_vec(),
                rot[12..].iter().chain(&rot[..1]).copied().collect(),
            )
        };
        specs.push(FaceSpec::new(half_a));
        specs.push(FaceSpec::new(half_b));
        let verts = b.vertex_map();
        b.rebuild(verts, specs).unwrap();
        assert!(b.curve_edge(again).is_ok(), "all its edges survive");
        b.validate_solid().unwrap();
    }
}

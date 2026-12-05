use super::{Body, EdgeId, FaceId, FaceSpec, Lineage, TopoError, VertexId};
use crate::geom::{polygon, predicates, Plane, Surface};
use crate::math::{tol, Point3, Vec3};
use std::collections::{BTreeMap, BTreeSet};

/// Newell area vector of a closed point loop: its length is the area, its
/// direction the loop's normal by the right-hand rule.
fn area_vector(pts: &[Point3]) -> Vec3 {
    let n = pts.len();
    let mut v = Vec3::ZERO;
    for i in 0..n {
        let (a, b) = (pts[i].to_vec(), pts[(i + 1) % n].to_vec());
        v += a.cross(b);
    }
    v * 0.5
}

/// The plane of a planar face, `None` for a curved one.
fn face_plane(body: &Body, f: FaceId) -> Option<Plane> {
    match body.face(f).ok()?.surface {
        Surface::Plane(p) => Some(p),
        _ => None,
    }
}

/// Two planar faces lie in one plane (normals within `ANGLE_TOL`, every
/// vertex of each within `VERTEX_TOL` of the other's plane).
fn coplanar(body: &Body, a: FaceId, b: FaceId) -> bool {
    let (Some(pa), Some(pb)) = (face_plane(body, a), face_plane(body, b)) else {
        return false;
    };
    if pa.normal().dot(pb.normal()) < tol::ANGLE_TOL.cos() {
        return false;
    }
    let on = |p: &Plane, f: FaceId| {
        body.face_points(f)
            .map(|pts| {
                pts.iter()
                    .all(|q| p.signed_distance_to(*q).abs() <= tol::VERTEX_TOL)
            })
            .unwrap_or(false)
    };
    on(&pa, b) && on(&pb, a)
}

/// Directed vertex pairs of every face loop, with their face.
fn directed(body: &Body) -> BTreeMap<(VertexId, VertexId), FaceId> {
    let mut m = BTreeMap::new();
    for f in body.face_ids() {
        let Ok(face) = body.face(f) else { continue };
        for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let vs = body.loop_vertices(l);
            for i in 0..vs.len() {
                m.insert((vs[i], vs[(i + 1) % vs.len()]), f);
            }
        }
    }
    m
}

/// Chain directed segments into closed loops. A start vertex with more than
/// one segment leaving it, or a chain that does not close, gives no loop.
fn chain(segs: &[(VertexId, VertexId)]) -> (Vec<Vec<VertexId>>, bool) {
    let mut out: BTreeMap<VertexId, Vec<VertexId>> = BTreeMap::new();
    for (a, b) in segs {
        out.entry(*a).or_default().push(*b);
    }
    let mut used: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
    let mut loops = Vec::new();
    let mut clean = true;
    for &(a, b) in segs {
        if used.contains(&(a, b)) {
            continue;
        }
        let mut lp = vec![a];
        let mut cur = (a, b);
        let closed = loop {
            used.insert(cur);
            if cur.1 == a {
                break true;
            }
            lp.push(cur.1);
            match out.get(&cur.1).map(Vec::as_slice) {
                Some([n]) if !used.contains(&(cur.1, *n)) => cur = (cur.1, *n),
                _ => break false,
            }
        };
        if closed && out.get(&a).is_some_and(|v| v.len() == 1) && lp.len() >= 3 {
            loops.push(lp);
        } else {
            clean = false;
        }
    }
    (loops, clean)
}

/// `p` lies strictly inside the planar loop `poly` (in `plane`'s frame).
fn inside(plane: &Plane, p: Point3, poly: &[Point3]) -> bool {
    let q: Vec<_> = poly.iter().map(|x| plane.to_local(*x)).collect();
    predicates::point_in_polygon(plane.to_local(p), &q)
}

impl Body {
    /// Merge adjacent faces that lie in one plane (SketchUp CleanUp, ADR
    /// 0030 amendment 4): the edges between them are erased and vertices
    /// left between two collinear edges are dropped. With `only`, just edges
    /// between two of those faces count. The merged face keeps the id of its
    /// largest piece. Returns the merged-into faces (empty: nothing changed)
    /// and the lineage. A region whose boundary touches itself at a vertex
    /// is left as it is.
    pub fn merge_coplanar_faces(
        &mut self,
        only: Option<&[FaceId]>,
    ) -> Result<(Vec<FaceId>, Lineage), TopoError> {
        if let Some(fs) = only {
            for f in fs {
                self.face(*f)?;
            }
        }
        let counts = |f: FaceId| only.is_none_or(|fs| fs.contains(&f));
        let dir = directed(self);
        // Union of coplanar neighbours.
        let mut root: BTreeMap<FaceId, FaceId> = self.face_ids().map(|f| (f, f)).collect();
        fn find(root: &BTreeMap<FaceId, FaceId>, mut f: FaceId) -> FaceId {
            while let Some(&p) = root.get(&f) {
                if p == f {
                    break;
                }
                f = p;
            }
            f
        }
        for (&(a, b), &f) in &dir {
            let Some(&g) = dir.get(&(b, a)) else { continue };
            if f >= g || !counts(f) || !counts(g) || !coplanar(self, f, g) {
                continue;
            }
            let (rf, rg) = (find(&root, f), find(&root, g));
            if rf != rg {
                root.insert(rf.max(rg), rf.min(rg));
            }
        }
        let mut groups: BTreeMap<FaceId, Vec<FaceId>> = BTreeMap::new();
        for f in self.face_ids() {
            groups.entry(find(&root, f)).or_default().push(f);
        }
        let mut specs: BTreeMap<FaceId, FaceSpec> = self
            .face_specs()
            .into_iter()
            .filter_map(|s| s.id.map(|id| (id, s)))
            .collect();
        let mut merged = Vec::new();
        let mut lineage = Lineage::default();
        for members in groups.values().filter(|m| m.len() > 1) {
            let set: BTreeSet<FaceId> = members.iter().copied().collect();
            let segs: Vec<(VertexId, VertexId)> = dir
                .iter()
                .filter(|(_, f)| set.contains(f))
                .filter(|((a, b), _)| dir.get(&(*b, *a)).is_none_or(|g| !set.contains(g)))
                .map(|(k, _)| *k)
                .collect();
            let (loops, clean) = chain(&segs);
            let Some(plane) = face_plane(self, members[0]) else {
                continue;
            };
            let n = plane.normal().as_vec();
            let pts = |lp: &[VertexId]| -> Vec<Point3> {
                lp.iter().filter_map(|v| self.point(*v)).collect()
            };
            let (outer, holes): (Vec<_>, Vec<_>) = loops
                .into_iter()
                .partition(|lp| area_vector(&pts(lp)).dot(n) > 0.0);
            if !clean || outer.len() != 1 {
                continue;
            }
            let keep = *members
                .iter()
                .max_by(|a, b| {
                    let area = |f: &FaceId| self.face_area(*f).unwrap_or(0.0);
                    area(a).total_cmp(&area(b)).then(b.cmp(a))
                })
                .unwrap_or(&members[0]);
            for f in members.iter().filter(|f| **f != keep) {
                specs.remove(f);
                lineage.deleted.push(*f);
            }
            if let Some(s) = specs.get_mut(&keep) {
                s.outer = outer.into_iter().next().unwrap_or_default();
                s.holes = holes;
            }
            merged.push(keep);
        }
        if merged.is_empty() {
            return Ok((Vec::new(), Lineage::default()));
        }
        // Drop vertices with exactly two neighbours in a straight line, if
        // they lie on a merged face.
        let on_merged: BTreeSet<VertexId> = merged
            .iter()
            .filter_map(|f| specs.get(f))
            .flat_map(|s| s.outer.iter().chain(s.holes.iter().flatten()).copied())
            .collect();
        loop {
            let mut nb: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
            for s in specs.values() {
                for lp in std::iter::once(&s.outer).chain(&s.holes) {
                    for i in 0..lp.len() {
                        let (a, b) = (lp[i], lp[(i + 1) % lp.len()]);
                        nb.entry(a).or_default().insert(b);
                        nb.entry(b).or_default().insert(a);
                    }
                }
            }
            let straight = |v: VertexId| {
                let ns: Vec<VertexId> = nb.get(&v)?.iter().copied().collect();
                let [a, b] = ns[..] else { return None };
                let (p, q, m) = (self.point(a)?, self.point(b)?, self.point(v)?);
                let d = (q - p).normalize()?;
                let off = (m - p) - d.as_vec() * (m - p).dot(d.as_vec());
                ((m - p).dot(d.as_vec()) > 0.0
                    && (q - m).dot(d.as_vec()) > 0.0
                    && off.length() <= tol::VERTEX_TOL)
                    .then_some(())
            };
            let Some(v) = on_merged.iter().copied().find(|v| {
                straight(*v).is_some()
                    && specs.values().all(|s| {
                        std::iter::once(&s.outer)
                            .chain(&s.holes)
                            .all(|lp| !lp.contains(v) || lp.len() > 3)
                    })
            }) else {
                break;
            };
            for s in specs.values_mut() {
                s.outer.retain(|x| *x != v);
                for h in &mut s.holes {
                    h.retain(|x| *x != v);
                }
            }
        }
        let verts = self.vertex_map();
        let ids: Vec<FaceId> = specs.keys().copied().collect();
        self.rebuild(verts, specs.into_values().collect())?;
        lineage.kept = ids;
        Ok((merged, lineage))
    }

    /// Give each closed planar loop of open edges a face (SketchUp Make
    /// Faces, ADR 0030 amendment 4). An open edge has a face on one side
    /// only; with `edges`, only those count (each must exist and be open).
    /// A loop inside a new face in the same plane becomes its hole. Returns
    /// the new faces and the loops skipped as not planar (their edges);
    /// `Ok` with both empty means no closed loop was found. A loop whose
    /// face would lie on the face across its edges is no loop.
    pub fn create_faces(
        &mut self,
        edges: Option<&[EdgeId]>,
    ) -> Result<(Vec<FaceId>, Vec<Vec<EdgeId>>), TopoError> {
        let open: Vec<EdgeId> = match edges {
            Some(es) => {
                for e in es {
                    match self.edge_faces(*e) {
                        None => return Err(TopoError::NotFound(format!("edge {e}"))),
                        Some([Some(_), Some(_)]) => return Err(TopoError::NonManifold),
                        _ => {}
                    }
                }
                let mut v = es.to_vec();
                v.sort_unstable();
                v.dedup();
                v
            }
            None => self
                .edges()
                .map(|(e, _, _)| e)
                .filter(|e| matches!(self.edge_faces(*e), Some([_, None]) | Some([None, _])))
                .collect(),
        };
        let dir = directed(self);
        let mut segs = Vec::new();
        for e in &open {
            let Some((a, b)) = self.edge_vertices(*e) else {
                continue;
            };
            // The new face runs against the existing half-edge.
            if dir.contains_key(&(a, b)) {
                segs.push((b, a));
            } else {
                segs.push((a, b));
            }
        }
        let (loops, _) = chain(&segs);
        let pts =
            |lp: &[VertexId]| -> Vec<Point3> { lp.iter().filter_map(|v| self.point(*v)).collect() };
        let mut skipped = Vec::new();
        let mut flat: Vec<(Vec<VertexId>, Plane, f64)> = Vec::new();
        for lp in loops {
            let p = pts(&lp);
            let plane = polygon::polygon_normal(&p).map(|n| Plane::from_origin_normal(p[0], n));
            match plane {
                Some(pl)
                    if p.iter()
                        .all(|q| pl.signed_distance_to(*q).abs() <= tol::VERTEX_TOL) =>
                {
                    // A face lying back on the face across its edges (the
                    // boundary of a lone sheet) closes nothing.
                    let n = lp.len();
                    let doubled = (0..n).any(|i| {
                        dir.get(&(lp[(i + 1) % n], lp[i])).is_some_and(|f| {
                            face_plane(self, *f).is_some_and(|o| {
                                o.normal().dot(pl.normal()) <= -tol::ANGLE_TOL.cos()
                                    && p.iter()
                                        .all(|q| o.signed_distance_to(*q).abs() <= tol::VERTEX_TOL)
                            })
                        })
                    });
                    if !doubled {
                        let area = area_vector(&p).length();
                        flat.push((lp, pl, area));
                    }
                }
                _ => {
                    let n = lp.len();
                    skipped.push(
                        (0..n)
                            .filter_map(|i| self.edge_between(lp[i], lp[(i + 1) % n]))
                            .collect(),
                    );
                }
            }
        }
        flat.sort_by(|a, b| b.2.total_cmp(&a.2));
        let mut new: Vec<FaceSpec> = Vec::new();
        let mut planes: Vec<Plane> = Vec::new();
        for (lp, pl, _) in flat {
            let p = pts(&lp);
            let host = (0..new.len()).find(|&k| {
                let o = &planes[k];
                o.normal().dot(pl.normal()) <= -tol::ANGLE_TOL.cos()
                    && p.iter()
                        .all(|q| o.signed_distance_to(*q).abs() <= tol::VERTEX_TOL)
                    && inside(o, p[0], &pts(&new[k].outer))
            });
            match host {
                Some(k) => new[k].holes.push(lp),
                None => {
                    new.push(FaceSpec::new(lp));
                    planes.push(pl);
                }
            }
        }
        if new.is_empty() {
            return Ok((Vec::new(), skipped));
        }
        let mut specs = self.face_specs();
        let first = specs.len();
        specs.extend(new);
        let verts = self.vertex_map();
        let ids = self.rebuild(verts, specs)?;
        Ok((ids[first..].to_vec(), skipped))
    }
}

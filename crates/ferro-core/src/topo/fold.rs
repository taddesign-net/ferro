use super::{Body, EdgeId, FaceId, FaceSpec, Lineage, TopoError, VertexId};
use crate::geom::{polygon, predicates, Plane, Surface};
use crate::math::{tol, BoundingBox3, Point2, Point3};
use std::collections::BTreeSet;

/// The points lie in one plane within `limit` (the plane through the first
/// point with the Newell normal, as `Body::refit_planes` fits it).
fn flat_within(pts: &[Point3], limit: f64) -> bool {
    let Some(n) = polygon::polygon_normal(pts) else {
        return false;
    };
    let plane = Plane::from_origin_normal(pts[0], n);
    pts.iter()
        .all(|p| plane.signed_distance_to(*p).abs() <= limit)
}

/// Ear clipping of a simple polygon given counter-clockwise or clockwise in
/// 2D, keeping every vertex (collinear ones included) so that triangles meet
/// the boundary only at their own corners. Ears at `first` vertices are cut
/// before others. `None` when no ear is found (the polygon is not simple).
fn ear_clip(pts: &[Point2], first: &[bool]) -> Option<Vec<[usize; 3]>> {
    let ccw = predicates::signed_area2(pts) > 0.0;
    let turn = |a: Point2, b: Point2, c: Point2| {
        let o = predicates::orient2d(a, b, c);
        if ccw {
            o
        } else {
            -o
        }
    };
    let mut ring: Vec<usize> = (0..pts.len()).collect();
    let mut out = Vec::with_capacity(pts.len().saturating_sub(2));
    while ring.len() > 3 {
        let n = ring.len();
        let is_ear = |k: usize| {
            let (p, i, q) = (ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]);
            if turn(pts[p], pts[i], pts[q]) <= 0.0 {
                return false;
            }
            let t = [pts[p], pts[i], pts[q]];
            ring.iter()
                .filter(|j| ![p, i, q].contains(j))
                .all(|j| !predicates::point_in_triangle(pts[*j], t))
        };
        let k = (0..n)
            .find(|k| first[ring[*k]] && is_ear(*k))
            .or_else(|| (0..n).find(|k| is_ear(*k)))?;
        out.push([ring[(k + n - 1) % n], ring[k], ring[(k + 1) % n]]);
        ring.remove(k);
    }
    (turn(pts[ring[0]], pts[ring[1]], pts[ring[2]]) > 0.0).then(|| {
        out.push([ring[0], ring[1], ring[2]]);
        out
    })
}

/// Join two pieces across the one diagonal they share; `None` when they share
/// no diagonal or more than one.
fn join(a: &[usize], b: &[usize]) -> Option<Vec<usize>> {
    let edges = |r: &[usize]| -> Vec<(usize, usize)> {
        (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).collect()
    };
    let eb = edges(b);
    let shared: Vec<(usize, usize)> = edges(a)
        .into_iter()
        .filter(|(x, y)| eb.contains(&(*y, *x)))
        .collect();
    let [(x, y)] = shared[..] else {
        return None;
    };
    let common = a.iter().filter(|v| b.contains(v)).count();
    if common != 2 {
        return None;
    }
    // a runs ... x y ...; b runs ... y x ...: walk a from y round to x, then b
    // from x round to y without its ends.
    let ia = a.iter().position(|v| *v == y)?;
    let ib = b.iter().position(|v| *v == x)?;
    let mut out: Vec<usize> = (0..a.len()).map(|k| a[(ia + k) % a.len()]).collect();
    out.extend((1..b.len() - 1).map(|k| b[(ib + k) % b.len()]));
    Some(out)
}

impl Body {
    /// Fold every planar face whose points no longer lie in one plane into
    /// flat pieces (ADR 0030 §6, owner D3): the face is cut into triangles in
    /// its plane in `before` (same topology, positions before the edit), the
    /// moved corners cut off first, and neighbouring triangles that stay in
    /// one plane are joined again. The pieces share one smooth group, so the
    /// new edges between them are soft. The largest piece keeps the face id;
    /// the others are reported in `created` with the face as parent.
    /// Faces that collapsed (no normal) are left for the caller to refuse.
    ///
    /// Fails with `NonPlanarFace` for a bent face with holes or one whose
    /// outline in `before` cannot be cut, and `NotFound` when `before` lacks
    /// a face or vertex.
    pub fn fold_bent_faces(&mut self, before: &Body) -> Result<Lineage, TopoError> {
        let mut lineage = Lineage::default();
        let mut specs = Vec::new();
        let mut parents: Vec<Option<FaceId>> = Vec::new();
        for spec in self.face_specs() {
            let fid = spec.id.ok_or(TopoError::DegenerateLoop)?;
            let pts = self.spec_points(&spec.outer)?;
            let planar = spec.surface.is_none_or(|s| s.is_planar());
            // A collapsed face is not bent: the caller refuses it by name.
            let collapsed = polygon::polygon_normal(&pts).is_none();
            if !planar || collapsed || flat_within(&pts, tol::VERTEX_TOL) {
                lineage.kept.push(fid);
                specs.push(spec);
                parents.push(None);
                continue;
            }
            if !spec.holes.is_empty() {
                return Err(TopoError::NonPlanarFace(fid.to_string()));
            }
            let pieces = self.fold_pieces(before, fid, &spec.outer, &pts)?;
            let keep = (0..pieces.len())
                .max_by(|i, j| {
                    let area = |k: usize| {
                        let p: Vec<Point3> = pieces[k].iter().map(|i| pts[*i]).collect();
                        polygon::polygon_area(&p)
                    };
                    area(*i).total_cmp(&area(*j)).then(j.cmp(i))
                })
                .unwrap_or(0);
            let group = match spec.smooth_group {
                Some(g) => g,
                None => self.alloc_smooth_group(),
            };
            lineage.kept.push(fid);
            for (k, piece) in pieces.iter().enumerate() {
                let mut s = FaceSpec::new(piece.iter().map(|i| spec.outer[*i]).collect());
                s.smooth_group = Some(group);
                if k == keep {
                    s.id = Some(fid);
                    parents.push(None);
                } else {
                    parents.push(Some(fid));
                }
                specs.push(s);
            }
        }
        if parents.iter().all(Option::is_none) {
            return Ok(Lineage {
                kept: lineage.kept,
                ..Lineage::default()
            });
        }
        let groups: Vec<Option<u32>> = specs.iter().map(|s| s.smooth_group).collect();
        let pieces: Vec<bool> = specs.iter().map(|s| s.id.is_none()).collect();
        let kept: BTreeSet<EdgeId> = self.edges().map(|(e, _, _)| e).collect();
        let vertices = self.vertex_map();
        let ids = self.rebuild(vertices, specs)?;
        // The pieces of a folded face (the kept piece is the one with the
        // face's id among them) are joined by soft edges.
        let folded: BTreeSet<FaceId> = ids
            .iter()
            .zip(&parents)
            .filter_map(|(id, p)| p.map(|p| [*id, p]))
            .flatten()
            .collect();
        let (made, made_groups): (Vec<FaceId>, Vec<Option<u32>>) = ids
            .iter()
            .zip(&groups)
            .zip(&pieces)
            .filter(|((id, _), piece)| **piece || folded.contains(id))
            .map(|((id, g), _)| (*id, *g))
            .unzip();
        self.soften_spec_groups(&made, &made_groups, &kept);
        for (id, parent) in ids.into_iter().zip(parents) {
            if let Some(p) = parent {
                lineage.created.push((id, Some(p)));
            }
        }
        Ok(lineage)
    }

    fn spec_points(&self, loop_: &[VertexId]) -> Result<Vec<Point3>, TopoError> {
        loop_
            .iter()
            .map(|v| {
                self.point(*v)
                    .ok_or_else(|| TopoError::NotFound(format!("vertex {v}")))
            })
            .collect()
    }

    /// Flat pieces (indices into `outer`) of the bent face `fid`.
    fn fold_pieces(
        &self,
        before: &Body,
        fid: FaceId,
        outer: &[VertexId],
        pts: &[Point3],
    ) -> Result<Vec<Vec<usize>>, TopoError> {
        let Surface::Plane(plane) = before.face(fid)?.surface else {
            return Err(TopoError::NonPlanarFace(fid.to_string()));
        };
        let old = before.spec_points(outer)?;
        let flat: Vec<Point2> = old.iter().map(|p| plane.to_local(*p)).collect();
        let moved: Vec<bool> = old
            .iter()
            .zip(pts)
            .map(|(o, p)| o.distance_to(*p) > tol::VERTEX_TOL)
            .collect();
        let tris =
            ear_clip(&flat, &moved).ok_or_else(|| TopoError::NonPlanarFace(fid.to_string()))?;
        let mut pieces: Vec<Vec<usize>> = tris.iter().map(|t| t.to_vec()).collect();
        'grow: loop {
            for i in 0..pieces.len() {
                for j in i + 1..pieces.len() {
                    let Some(joined) = join(&pieces[i], &pieces[j]) else {
                        continue;
                    };
                    let p: Vec<Point3> = joined.iter().map(|k| pts[*k]).collect();
                    if flat_within(&p, 0.5 * tol::VERTEX_TOL) {
                        pieces[i] = joined;
                        pieces.remove(j);
                        continue 'grow;
                    }
                }
            }
            break;
        }
        Ok(pieces)
    }

    /// Exact check that the `faces` meet every other face only along shared
    /// edges and corners, and that each of them is a simple polygon in its
    /// plane (D-11, D-53). Unlike `validate`, faces sharing a corner are
    /// compared too: both are cut into triangles that keep every vertex, and
    /// two triangles may touch only at the corners they share. A face with
    /// holes is compared only with faces it shares no vertex with.
    ///
    /// Fails with `SelfIntersecting` naming the two faces (or one face).
    pub fn check_faces_apart(&self, faces: &BTreeSet<FaceId>) -> Result<(), TopoError> {
        struct Cut {
            face: FaceId,
            verts: BTreeSet<VertexId>,
            /// Triangles keep every vertex (`true`), or come from
            /// `face_triangles` (a face with holes, `false`).
            full: bool,
            tris: Vec<([VertexId; 3], [Point3; 3], BoundingBox3)>,
            bb: Option<BoundingBox3>,
        }
        let mut cuts = Vec::new();
        for f in self.face_ids().collect::<Vec<_>>() {
            let face = self.face(f)?;
            if !face.surface.is_planar() {
                continue;
            }
            let outer = self.loop_vertices(face.outer);
            let pts = self.spec_points(&outer)?;
            let full_tris = if face.holes.is_empty() {
                let n = self.face_normal(f)?;
                let plane = Plane::from_origin_normal(pts[0], n);
                let flat: Vec<Point2> = pts.iter().map(|p| plane.to_local(*p)).collect();
                if faces.contains(&f) && !predicates::polygon_is_simple(&flat) {
                    return Err(TopoError::SelfIntersecting(format!("face {f}")));
                }
                ear_clip(&flat, &vec![false; flat.len()]).map(|t| {
                    t.iter()
                        .map(|[a, b, c]| [outer[*a], outer[*b], outer[*c]])
                        .collect()
                })
            } else {
                None
            };
            let (full, ids): (bool, Vec<[VertexId; 3]>) = match full_tris {
                Some(t) => (true, t),
                None => (false, self.face_triangles(f).unwrap_or_default()),
            };
            let mut tris = Vec::new();
            for t in ids {
                let p = [
                    self.spec_points(&t[..1])?[0],
                    self.spec_points(&t[1..2])?[0],
                    self.spec_points(&t[2..])?[0],
                ];
                if predicates::triangle_is_degenerate(p) {
                    continue;
                }
                if let Some(bb) = BoundingBox3::from_points(p) {
                    tris.push((t, p, bb));
                }
            }
            let bb = tris.iter().map(|t| t.2).reduce(BoundingBox3::union);
            let mut verts: BTreeSet<VertexId> = outer.into_iter().collect();
            for h in &face.holes {
                verts.extend(self.loop_vertices(*h));
            }
            cuts.push(Cut {
                face: f,
                verts,
                full,
                tris,
                bb,
            });
        }
        for (i, a) in cuts.iter().enumerate() {
            if !faces.contains(&a.face) {
                continue;
            }
            for (j, b) in cuts.iter().enumerate() {
                if i == j || (faces.contains(&b.face) && j < i) {
                    continue;
                }
                let (Some(ba), Some(bb)) = (a.bb, b.bb) else {
                    continue;
                };
                if !ba.intersects(bb) {
                    continue;
                }
                let share = a.verts.intersection(&b.verts).next().is_some();
                if share && !(a.full && b.full) {
                    continue;
                }
                for (ta, pa, xa) in &a.tris {
                    for (tb, pb, xb) in &b.tris {
                        if xa.intersects(*xb) && triangles_meet_apart(*ta, *pa, *tb, *pb) {
                            let (x, y) = (a.face.min(b.face), a.face.max(b.face));
                            return Err(TopoError::SelfIntersecting(format!("faces {x} and {y}")));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Exact: do two triangles meet anywhere but at the corners they share
/// (corners are shared when their vertex ids are equal)?
fn triangles_meet_apart(
    ta: [VertexId; 3],
    pa: [Point3; 3],
    tb: [VertexId; 3],
    pb: [Point3; 3],
) -> bool {
    let shared: Vec<usize> = (0..3).filter(|i| tb.contains(&ta[*i])).collect();
    let rest_a: Vec<usize> = (0..3).filter(|i| !tb.contains(&ta[*i])).collect();
    let rest_b: Vec<usize> = (0..3).filter(|i| !ta.contains(&tb[*i])).collect();
    match shared.len() {
        0 => predicates::triangles_intersect(pa, pb),
        // Two triangles with one common corner meet elsewhere exactly when
        // the far side of one meets the other.
        1 => {
            predicates::segment_meets_triangle(pa[rest_a[0]], pa[rest_a[1]], pb)
                || predicates::segment_meets_triangle(pb[rest_b[0]], pb[rest_b[1]], pa)
        }
        // A common edge: they overlap only when folded flat onto each other.
        2 => {
            let (u, v) = (pa[shared[0]], pa[shared[1]]);
            let (a, c) = (pa[rest_a[0]], pb[rest_b[0]]);
            predicates::coplanar_same_side(u, v, a, c)
        }
        _ => true,
    }
}

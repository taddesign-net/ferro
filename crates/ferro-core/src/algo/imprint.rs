//! Imprint: split a planar face by curves drawn on it (SketchUp's "sticky"
//! geometry). The face boundary and the new segments form a planar
//! arrangement; its bounded regions inside the face become the new faces.
//!
//! One algorithm covers a chord across a face, a shape inside it (it becomes
//! a hole plus a new face), shapes touching or crossing the boundary, and
//! crossing lines. Segments that do not close a region (dangling lines) are
//! dropped: Ferro bodies have no loose edges.
//!
//! Arcs are faceted and each kept as one `CurveEdge` (ADR 0030 amendment 2);
//! a curve edge cut by an imprint is split in two, reported in the lineage.

use super::AlgoError;
use crate::geom::{predicates, Arc, Curve, CurveChain, Plane};
use crate::math::{tol, Point2, Point3};
use crate::topo::{Body, CurveEdgeId, EdgeId, FaceId, FaceSpec, Lineage, VertexId};
use std::collections::{BTreeMap, HashMap};

/// Result of [`imprint_face`].
#[derive(Debug, Clone, PartialEq)]
pub struct Imprinted {
    /// Faces covering the original face; the first keeps the original id.
    pub faces: Vec<FaceId>,
    /// Faces bounded (at least partly) by the new curves: the ones a user
    /// typically pushes or pulls next.
    pub new_faces: Vec<FaceId>,
    /// Curve edges made from the imprinted arcs, in curve order.
    pub curve_edges: Vec<CurveEdgeId>,
}

/// 2D node index.
type Node = usize;

struct Arrangement {
    pts: Vec<Point2>,
    edges: Vec<(Node, Node)>,
}

impl Arrangement {
    fn node(&mut self, p: Point2) -> Node {
        if let Some(i) = self
            .pts
            .iter()
            .position(|q| q.distance_to(p) <= tol::VERTEX_TOL)
        {
            return i;
        }
        self.pts.push(p);
        self.pts.len() - 1
    }
}

fn seg_intersection(a: Point2, b: Point2, c: Point2, d: Point2) -> Vec<(f64, f64)> {
    // Parameters (t on ab, u on cd) of intersection points, including
    // collinear overlap end points.
    let r = b - a;
    let s = d - c;
    let den = r.perp_dot(s);
    let qp = c - a;
    let mut out = Vec::new();
    let eps = 1e-12;
    if den.abs() > eps * r.length().max(1.0) * s.length().max(1.0) {
        let t = qp.perp_dot(s) / den;
        let u = qp.perp_dot(r) / den;
        let tt = tol::VERTEX_TOL / r.length().max(1e-9);
        let tu = tol::VERTEX_TOL / s.length().max(1e-9);
        if t >= -tt && t <= 1.0 + tt && u >= -tu && u <= 1.0 + tu {
            out.push((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)));
        }
        return out;
    }
    // Parallel: collinear?
    let dist = qp.perp_dot(r).abs() / r.length().max(1e-9);
    if dist > tol::VERTEX_TOL {
        return out;
    }
    let rr = r.dot(r).max(1e-18);
    let ss = s.dot(s).max(1e-18);
    let t_c = qp.dot(r) / rr;
    let t_d = (d - a).dot(r) / rr;
    for t in [t_c, t_d] {
        if (-1e-9..=1.0 + 1e-9).contains(&t) {
            let p = a + r * t;
            out.push((t.clamp(0.0, 1.0), ((p - c).dot(s) / ss).clamp(0.0, 1.0)));
        }
    }
    for (u, p) in [(0.0, a), (1.0, b)] {
        let uu = (p - c).dot(s) / ss;
        if (-1e-9..=1.0 + 1e-9).contains(&uu) {
            out.push((u, uu.clamp(0.0, 1.0)));
        }
    }
    out
}

fn area(poly: &[Point2]) -> f64 {
    predicates::signed_area2(poly) * 0.5
}

/// A point strictly inside a simple polygon given counter-clockwise: just
/// left of the middle of its longest edge.
fn interior_point(poly: &[Point2]) -> Point2 {
    let n = poly.len();
    let (mut best, mut len) = (0, -1.0);
    for i in 0..n {
        let l = poly[i].distance_to(poly[(i + 1) % n]);
        if l > len {
            best = i;
            len = l;
        }
    }
    let a = poly[best];
    let b = poly[(best + 1) % n];
    let m = Point2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
    let d = b - a;
    let left = crate::math::Vec2::new(-d.y, d.x) * (1.0 / len.max(1e-9));
    // Small enough to stay inside thin regions, large enough for robustness.
    m + left * (tol::VERTEX_TOL * 2.0).max(len * 1e-6)
}

fn inside(p: Point2, outer: &[Point2], holes: &[Vec<Point2>]) -> bool {
    predicates::point_in_polygon(p, outer)
        && !holes.iter().any(|h| predicates::point_in_polygon(p, h))
}

/// Split face `face` of `body` by the polyline `curve` (closed if `closed`),
/// whose points must lie on the face's plane. Neighbouring faces get the new
/// boundary vertices too, so the body stays manifold.
///
/// Fails with `Unsupported` for curved faces, `NotPlanar`
/// (`ferro.geom.not_planar`) when a point is off the face's plane by more
/// than 10 × `VERTEX_TOL`, `Degenerate` when the curve
/// splits nothing, and `SelfIntersecting` (`ferro.geom.self_intersecting_profile`)
/// when a closed curve crosses or touches itself.
pub fn imprint_face(
    body: &mut Body,
    face: FaceId,
    curve: &[Point3],
    closed: bool,
) -> Result<(Imprinted, Lineage), AlgoError> {
    let before: Vec<(CurveEdgeId, Curve, Vec<Point3>)> = body
        .curve_edges()
        .map(|(id, c)| (id, c.curve.clone()))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|(id, c)| {
            let pts = body
                .curve_edge_vertices(id)?
                .iter()
                .filter_map(|v| body.point(*v))
                .collect();
            Some((id, c, pts))
        })
        .collect();
    let (imp, mut lineage) = imprint_polyline(body, face, curve, closed)?;
    // Curve edges whose edges the imprint cut were dropped by the rebuild:
    // trace their pieces again and keep each as a sub-curve.
    for (old, c, pts) in before {
        if body.curve_edge(old).is_ok() {
            continue;
        }
        lineage.curve_edges_deleted.push(old);
        let closed = c.is_closed();
        for piece in trace(body, &pts, closed) {
            if let Some(id) = attach(body, &c, &piece)? {
                lineage.curve_edges_created.push((id, Some(old)));
            }
        }
    }
    Ok((imp, lineage))
}

/// Split face `face` of `body` by connected lines and arcs (`curves`, closed
/// or open, on the face's plane), like [`imprint_face`]. Arcs are faceted by
/// `Curve::tessellate`, or into `segments` per full turn when given, and each
/// arc (each piece, where other edges cross it) is kept as one `CurveEdge`.
/// Fails as [`imprint_face`].
pub fn imprint_curves(
    body: &mut Body,
    face: FaceId,
    curves: &CurveChain,
    segments: Option<u32>,
) -> Result<(Imprinted, Lineage), AlgoError> {
    let mut poly: Vec<Point3> = Vec::new();
    let mut spans: Vec<(&Curve, usize, usize)> = Vec::new();
    for c in curves.curves() {
        let pts = match (c, segments) {
            (Curve::Arc(a), Some(n)) => a.tessellate(std::f64::consts::TAU / f64::from(n.max(3))),
            _ => c.tessellate(),
        };
        let start = poly.len().saturating_sub(1);
        let skip = usize::from(!poly.is_empty());
        poly.extend(pts.into_iter().skip(skip));
        spans.push((c, start, poly.len() - 1));
    }
    let closed = curves.is_closed();
    if closed && poly.len() > 3 {
        poly.pop();
    }
    let (mut imp, mut lineage) = imprint_face(body, face, &poly, closed)?;
    let n = poly.len();
    for (c, a, b) in spans {
        if !matches!(c, Curve::Arc(_)) {
            continue;
        }
        let pts: Vec<Point3> = (a..=b).map(|i| poly[i % n]).collect();
        let whole = c.is_closed();
        for piece in trace(body, &pts, whole) {
            if let Some(id) = attach(body, c, &piece)? {
                imp.curve_edges.push(id);
                lineage.curve_edges_created.push((id, None));
            }
        }
    }
    Ok((imp, lineage))
}

/// One run of a traced curve: vertices in curve order, and whether it is the
/// whole closed curve.
struct Piece {
    vertices: Vec<VertexId>,
    closed: bool,
}

/// The runs of body edges that follow the polyline `pts` (closed if
/// `closed`): vertices lying on each segment, in order, joined by edges.
/// A run breaks where no edge joins two of them, and at a vertex that the
/// imprint added inside a segment where other edges meet (a crossing).
fn trace(body: &Body, pts: &[Point3], closed: bool) -> Vec<Piece> {
    let verts: Vec<(VertexId, Point3)> = body.vertices().collect();
    let mut adj: HashMap<VertexId, Vec<VertexId>> = HashMap::new();
    let mut edge: HashMap<(VertexId, VertexId), EdgeId> = HashMap::new();
    for (e, _, _) in body.edges() {
        if let Some((a, b)) = body.edge_vertices(e) {
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
            edge.insert((a.min(b), a.max(b)), e);
        }
    }
    let m = pts.len();
    let segs = if closed { m } else { m.saturating_sub(1) };
    // (vertex, is a polyline point)
    let mut seq: Vec<(VertexId, bool)> = Vec::new();
    for i in 0..segs {
        let (p, q) = (pts[i], pts[(i + 1) % m]);
        let d = q - p;
        let l2 = d.length_squared();
        if l2 <= 0.0 {
            continue;
        }
        let mut on: Vec<(f64, VertexId, bool)> = verts
            .iter()
            .filter_map(|(v, x)| {
                let t = (*x - p).dot(d) / l2;
                let foot = p + d * t.clamp(0.0, 1.0);
                (foot.distance_to(*x) <= tol::VERTEX_TOL).then(|| {
                    let orig =
                        x.distance_to(p) <= tol::VERTEX_TOL || x.distance_to(q) <= tol::VERTEX_TOL;
                    (t, *v, orig)
                })
            })
            .collect();
        on.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, v, orig) in on {
            if seq.last().map(|s| s.0) != Some(v) {
                seq.push((v, orig));
            }
        }
    }
    if closed && seq.len() > 1 && seq.first().map(|s| s.0) == seq.last().map(|s| s.0) {
        seq.pop();
    }
    let n = seq.len();
    if n < 2 {
        return Vec::new();
    }
    let links = if closed { n } else { n - 1 };
    let joined = |k: usize| {
        let (a, b) = (seq[k].0, seq[(k + 1) % n].0);
        edge.contains_key(&(a.min(b), a.max(b)))
    };
    let cut_at = |k: usize| {
        let (v, orig) = seq[k % n];
        !orig && adj.get(&v).map_or(0, Vec::len) > 2
    };
    let start = if closed {
        match (0..n)
            .find(|k| !joined(*k))
            .map(|k| k + 1)
            .or_else(|| (0..n).find(|k| cut_at(*k)))
        {
            Some(s) => s,
            None => {
                return vec![Piece {
                    vertices: seq.iter().map(|s| s.0).collect(),
                    closed: true,
                }];
            }
        }
    } else {
        0
    };
    let mut out = Vec::new();
    let mut cur: Vec<VertexId> = vec![seq[start % n].0];
    for j in 0..links {
        let k = (start + j) % n;
        if !joined(k) {
            if cur.len() >= 2 {
                out.push(std::mem::take(&mut cur));
            }
            cur = vec![seq[(k + 1) % n].0];
            continue;
        }
        cur.push(seq[(k + 1) % n].0);
        if j + 1 < links && cut_at(k + 1) {
            out.push(std::mem::take(&mut cur));
            cur = vec![seq[(k + 1) % n].0];
        }
    }
    if cur.len() >= 2 {
        out.push(cur);
    }
    out.into_iter()
        .map(|vertices| Piece {
            vertices,
            closed: false,
        })
        .collect()
}

/// Keep `piece` as one curve edge of the part of `curve` it covers. Arcs
/// only; a piece too short for an arc, or off it, stays plain edges (`None`).
fn attach(body: &mut Body, curve: &Curve, piece: &Piece) -> Result<Option<CurveEdgeId>, AlgoError> {
    let Curve::Arc(arc) = curve else {
        return Ok(None);
    };
    let pt = |v: VertexId| body.point(v).ok_or(AlgoError::Unsupported("vertex lost"));
    let vs = &piece.vertices;
    let sub = if piece.closed {
        Some(*arc)
    } else {
        let (p0, p1) = (pt(vs[0])?, pt(vs[vs.len() - 1])?);
        if arc.is_closed() {
            // A piece of a full circle may run across its seam.
            let mid = if vs.len() > 2 {
                pt(vs[vs.len() / 2])?
            } else {
                Point3::new(
                    (p0.x + p1.x) * 0.5,
                    (p0.y + p1.y) * 0.5,
                    (p0.z + p1.z) * 0.5,
                )
            };
            let on = |p: Point3| arc.point_at(arc.closest_param(p));
            Arc::from_three_points(on(p0), on(mid), on(p1)).ok()
        } else {
            arc.sub_arc(arc.closest_param(p0), arc.closest_param(p1))
                .ok()
        }
    };
    let Some(sub) = sub else {
        return Ok(None);
    };
    let k = if piece.closed { vs.len() } else { vs.len() - 1 };
    let mut edges = Vec::with_capacity(k);
    for i in 0..k {
        let (a, b) = (vs[i], vs[(i + 1) % vs.len()]);
        edges.push(
            body.edge_between(a, b)
                .ok_or(AlgoError::Unsupported("curve edge lost an edge"))?,
        );
    }
    // A piece that no longer follows its curve stays plain edges.
    Ok(body.add_curve_edge(Curve::Arc(sub), edges).ok())
}

/// [`imprint_face`] without the curve edge bookkeeping.
fn imprint_polyline(
    body: &mut Body,
    face: FaceId,
    curve: &[Point3],
    closed: bool,
) -> Result<(Imprinted, Lineage), AlgoError> {
    let f = body.face(face)?.clone();
    if !f.surface.is_planar() {
        return Err(AlgoError::Unsupported("imprint on curved faces"));
    }
    if curve.len() < 2 {
        return Err(AlgoError::Unsupported("a curve needs at least two points"));
    }
    let n = body.face_normal(face)?;
    let loops: Vec<Vec<VertexId>> = std::iter::once(f.outer)
        .chain(f.holes.iter().copied())
        .map(|l| body.loop_vertices(l))
        .collect();
    let p0 = body
        .point(loops[0][0])
        .ok_or(AlgoError::Unsupported("empty face"))?;
    let plane = Plane::from_origin_normal(p0, n);
    for p in curve {
        if plane.signed_distance_to(*p).abs() > tol::VERTEX_TOL * 10.0 {
            return Err(crate::geom::GeomError::NotPlanar.into());
        }
    }
    let to2 = |p: Point3| plane.to_local(p);
    if closed {
        // A closed curve that crosses or touches itself (a bow-tie) would
        // leave a pinched region: refuse it with exact predicates (D-53). A
        // repeated closing point is tolerated.
        let mut c2: Vec<Point2> = curve.iter().map(|p| to2(*p)).collect();
        if c2.len() > 3 && c2[0].distance_to(c2[c2.len() - 1]) <= tol::VERTEX_TOL {
            c2.pop();
        }
        if c2.len() >= 3
            && !predicates::points_are_collinear(&c2)
            && !predicates::polygon_is_simple(&c2)
        {
            return Err(crate::geom::GeomError::SelfIntersecting.into());
        }
    }
    let outer2: Vec<Point2> = loops[0]
        .iter()
        .map(|v| to2(body.point(*v).expect("v")))
        .collect();
    let holes2: Vec<Vec<Point2>> = loops[1..]
        .iter()
        .map(|l| l.iter().map(|v| to2(body.point(*v).expect("v"))).collect())
        .collect();
    // Orientation of the face loops in this frame must be CCW for the outer.
    let flip = area(&outer2) < 0.0;
    let fix = |mut p: Vec<Point2>, ccw: bool| {
        if (area(&p) > 0.0) != ccw {
            p.reverse();
        }
        p
    };
    let outer_ccw = fix(outer2.clone(), true);
    let holes_cw: Vec<Vec<Point2>> = holes2.iter().map(|h| fix(h.clone(), false)).collect();
    let holes_ccw: Vec<Vec<Point2>> = holes2.iter().map(|h| fix(h.clone(), true)).collect();
    let _ = flip;

    // Input segments.
    let mut segs: Vec<(Point2, Point2, bool)> = Vec::new(); // (a, b, is_new)
    for lp in std::iter::once(&outer_ccw).chain(holes_cw.iter()) {
        for i in 0..lp.len() {
            segs.push((lp[i], lp[(i + 1) % lp.len()], false));
        }
    }
    let c2: Vec<Point2> = curve.iter().map(|p| to2(*p)).collect();
    let m = c2.len();
    let count = if closed { m } else { m - 1 };
    for i in 0..count {
        let (a, b) = (c2[i], c2[(i + 1) % m]);
        if a.distance_to(b) > tol::VERTEX_TOL {
            segs.push((a, b, true));
        }
    }

    // Split every segment at all intersections.
    let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segs.len()];
    for i in 0..segs.len() {
        for j in (i + 1)..segs.len() {
            for (t, u) in seg_intersection(segs[i].0, segs[i].1, segs[j].0, segs[j].1) {
                cuts[i].push(t);
                cuts[j].push(u);
            }
        }
    }
    let mut arr = Arrangement {
        pts: Vec::new(),
        edges: Vec::new(),
    };
    let mut is_new_edge: HashMap<(Node, Node), bool> = HashMap::new();
    for (i, (a, b, new)) in segs.iter().enumerate() {
        let mut ts = cuts[i].clone();
        ts.sort_by(|x, y| x.total_cmp(y));
        let pts: Vec<Point2> = ts.iter().map(|t| *a + (*b - *a) * *t).collect();
        for w in pts.windows(2) {
            let (na, nb) = (arr.node(w[0]), arr.node(w[1]));
            if na == nb {
                continue;
            }
            let key = (na.min(nb), na.max(nb));
            if let Some(flag) = is_new_edge.get_mut(&key) {
                *flag = *flag && *new; // a boundary edge stays a boundary edge
                continue;
            }
            // New pieces outside the face are dropped.
            if *new {
                let mid = Point2::new((w[0].x + w[1].x) * 0.5, (w[0].y + w[1].y) * 0.5);
                let on_boundary = segs.iter().any(|(sa, sb, sn)| {
                    !sn && seg_intersection(*sa, *sb, mid, mid).len() == 1
                        && (mid - *sa).perp_dot(*sb - *sa).abs() / (*sb - *sa).length().max(1e-9)
                            <= tol::VERTEX_TOL
                });
                if !on_boundary && !inside(mid, &outer_ccw, &holes_ccw) {
                    continue;
                }
            }
            is_new_edge.insert(key, *new);
            arr.edges.push(key);
        }
    }

    // Drop dangling edges (degree 1), repeatedly.
    loop {
        let mut deg = vec![0usize; arr.pts.len()];
        for (a, b) in &arr.edges {
            deg[*a] += 1;
            deg[*b] += 1;
        }
        let before = arr.edges.len();
        arr.edges.retain(|(a, b)| deg[*a] > 1 && deg[*b] > 1);
        if arr.edges.len() == before {
            break;
        }
    }
    if !arr
        .edges
        .iter()
        .any(|k| is_new_edge.get(k).copied().unwrap_or(false))
    {
        return Err(crate::geom::GeomError::Degenerate.into());
    }

    // Half-edge face extraction: at each node, outgoing edges sorted by angle;
    // the next edge after arriving along (u→v) is the one just clockwise of
    // (v→u) around v, which traces regions counter-clockwise.
    let mut out_edges: BTreeMap<Node, Vec<Node>> = BTreeMap::new();
    for (a, b) in &arr.edges {
        out_edges.entry(*a).or_default().push(*b);
        out_edges.entry(*b).or_default().push(*a);
    }
    let ang = |from: Node, to: Node| {
        let d = arr.pts[to] - arr.pts[from];
        d.y.atan2(d.x)
    };
    for (v, list) in out_edges.iter_mut() {
        let v = *v;
        list.sort_by(|a, b| ang(v, *a).total_cmp(&ang(v, *b)));
    }
    let mut used: std::collections::HashSet<(Node, Node)> = Default::default();
    let mut cycles: Vec<Vec<Node>> = Vec::new();
    let directed: Vec<(Node, Node)> = arr
        .edges
        .iter()
        .flat_map(|(a, b)| [(*a, *b), (*b, *a)])
        .collect();
    for start in directed {
        if used.contains(&start) {
            continue;
        }
        let mut cyc = Vec::new();
        let (mut u, mut v) = start;
        loop {
            used.insert((u, v));
            cyc.push(u);
            let list = &out_edges[&v];
            let i = list.iter().position(|x| *x == u).expect("edge listed");
            // Previous in CCW order = next clockwise.
            let w = list[(i + list.len() - 1) % list.len()];
            u = v;
            v = w;
            if (u, v) == start || cyc.len() > arr.edges.len() * 2 + 2 {
                break;
            }
        }
        cycles.push(cyc);
    }
    let poly = |c: &[Node]| c.iter().map(|i| arr.pts[*i]).collect::<Vec<_>>();
    let mut faces2: Vec<(Vec<Node>, Vec<Vec<Node>>)> = Vec::new();
    let mut outers: Vec<Vec<Node>> = Vec::new(); // negative cycles (component boundaries)
    for c in cycles {
        let p = poly(&c);
        let a = area(&p);
        if a > tol::VERTEX_TOL * tol::VERTEX_TOL {
            if inside(interior_point(&p), &outer_ccw, &holes_ccw) {
                faces2.push((c, Vec::new()));
            }
        } else if a < 0.0 {
            outers.push(c);
        }
    }
    // A component boundary lying inside a region is a hole of the smallest
    // such region (nested shapes, original holes).
    for c in outers {
        let p = poly(&c);
        let probe = p[0];
        let mut best: Option<(usize, f64)> = None;
        for (i, (fc, _)) in faces2.iter().enumerate() {
            if fc.iter().any(|n| c.contains(n)) {
                continue; // same component
            }
            let fp = poly(fc);
            if predicates::point_in_polygon(probe, &fp) {
                let a = area(&fp);
                if best.is_none_or(|(_, ba)| a < ba) {
                    best = Some((i, a));
                }
            }
        }
        if let Some((i, _)) = best {
            faces2[i].1.push(c);
        }
    }
    if faces2.len() < 2 {
        return Err(crate::geom::GeomError::Degenerate.into());
    }

    // Back to 3D: reuse existing vertices where positions match.
    let mut vmap = body.vertex_map();
    let existing: Vec<(VertexId, Point3)> = body.vertices().collect();
    let mut node_vid: HashMap<Node, VertexId> = HashMap::new();
    let mut new_vertices: Vec<(VertexId, Point3)> = Vec::new();
    for (i, p2) in arr.pts.iter().enumerate() {
        let p3 = plane.to_world(*p2);
        let vid = match existing
            .iter()
            .find(|(_, q)| q.distance_to(p3) <= tol::VERTEX_TOL)
        {
            Some((v, _)) => *v,
            None => {
                let v = body.add_vertex(p3);
                vmap.insert(v, crate::topo::Vertex { point: p3 });
                new_vertices.push((v, p3));
                v
            }
        };
        node_vid.insert(i, vid);
    }
    // Keep the original id on the largest region.
    faces2.sort_by(|a, b| area(&poly(&b.0)).total_cmp(&area(&poly(&a.0))));
    let mut specs: Vec<FaceSpec> = body
        .face_specs()
        .into_iter()
        .filter(|s| s.id != Some(face))
        .collect();
    let first_new = specs.len();
    let mut new_flags = Vec::new();
    for (k, (c, holes)) in faces2.iter().enumerate() {
        let touches_new = c.iter().zip(c.iter().cycle().skip(1)).any(|(a, b)| {
            is_new_edge
                .get(&((*a).min(*b), (*a).max(*b)))
                .copied()
                .unwrap_or(false)
        }) || holes.iter().any(|h| {
            h.iter().zip(h.iter().cycle().skip(1)).any(|(a, b)| {
                is_new_edge
                    .get(&((*a).min(*b), (*a).max(*b)))
                    .copied()
                    .unwrap_or(false)
            })
        });
        new_flags.push(touches_new && k > 0);
        let mut spec = FaceSpec::new(c.iter().map(|i| node_vid[i]).collect());
        spec.holes = holes
            .iter()
            .map(|h| h.iter().map(|i| node_vid[i]).collect())
            .collect();
        spec.id = if k == 0 { Some(face) } else { None };
        spec.surface = Some(f.surface);
        specs.push(spec);
    }
    // New vertices on the old boundary must also appear in neighbour loops.
    for s in specs[..first_new].iter_mut() {
        for lp in std::iter::once(&mut s.outer).chain(s.holes.iter_mut()) {
            let mut out = Vec::with_capacity(lp.len());
            for i in 0..lp.len() {
                let (a, b) = (lp[i], lp[(i + 1) % lp.len()]);
                out.push(a);
                let (pa, pb) = (vmap[&a].point, vmap[&b].point);
                let ab = pb - pa;
                let l2 = ab.length_squared();
                if l2 <= 0.0 {
                    continue;
                }
                let mut on: Vec<(f64, VertexId)> = new_vertices
                    .iter()
                    .filter_map(|(v, p)| {
                        let t = (*p - pa).dot(ab) / l2;
                        let d = (pa + ab * t).distance_to(*p);
                        (t > 1e-9 && t < 1.0 - 1e-9 && d <= tol::VERTEX_TOL).then_some((t, *v))
                    })
                    .collect();
                on.sort_by(|x, y| x.0.total_cmp(&y.0));
                out.extend(on.into_iter().map(|(_, v)| v));
            }
            *lp = out;
        }
    }
    let ids = body.rebuild(vmap, specs)?;
    let faces: Vec<FaceId> = ids[first_new..].to_vec();
    let new_faces: Vec<FaceId> = faces
        .iter()
        .zip(&new_flags)
        .filter(|(_, n)| **n)
        .map(|(f, _)| *f)
        .collect();
    let lineage = Lineage {
        kept: vec![face],
        created: faces[1..].iter().map(|f2| (*f2, Some(face))).collect(),
        deleted: Vec::new(),
        ..Default::default()
    };
    Ok((
        Imprinted {
            faces,
            new_faces,
            curve_edges: Vec::new(),
        },
        lineage,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topo::tests_support::box_body;

    fn top(b: &Body) -> FaceId {
        b.face_ids()
            .find(|f| b.face_normal(*f).unwrap().as_vec().z > 0.9)
            .unwrap()
    }

    #[test]
    fn rectangle_inside_a_face_becomes_hole_plus_face() {
        let (mut b, _) = box_body(4000.0, 3000.0, 1000.0);
        let t = top(&b);
        let r = [
            Point3::new(1000.0, 1000.0, 1000.0),
            Point3::new(2000.0, 1000.0, 1000.0),
            Point3::new(2000.0, 2000.0, 1000.0),
            Point3::new(1000.0, 2000.0, 1000.0),
        ];
        let (res, _) = imprint_face(&mut b, t, &r, true).unwrap();
        assert_eq!(res.faces.len(), 2);
        assert_eq!(res.faces[0], t, "original id kept on the larger face");
        assert_eq!(res.new_faces.len(), 1);
        b.validate_solid().unwrap();
        assert_eq!(b.face_count(), 7);
        assert!((b.face_area(res.new_faces[0]).unwrap() - 1e6).abs() < 1e-6);
        assert_eq!(b.face(t).unwrap().holes.len(), 1);
        assert!((b.volume() - 4000.0 * 3000.0 * 1000.0).abs() < 1.0);
    }

    #[test]
    fn chord_splits_a_face_in_two() {
        let (mut b, _) = box_body(4000.0, 3000.0, 1000.0);
        let t = top(&b);
        let line = [
            Point3::new(1500.0, 0.0, 1000.0),
            Point3::new(1500.0, 3000.0, 1000.0),
        ];
        let (res, _) = imprint_face(&mut b, t, &line, false).unwrap();
        assert_eq!(res.faces.len(), 2);
        b.validate_solid().unwrap();
        // Side faces got the new vertices (no T-junctions).
        let areas: Vec<f64> = res.faces.iter().map(|f| b.face_area(*f).unwrap()).collect();
        assert!((areas[0] - 2500.0 * 3000.0).abs() < 1e-6);
        assert!((areas[1] - 1500.0 * 3000.0).abs() < 1e-6);
    }

    #[test]
    fn shape_touching_the_boundary_and_crossing_lines() {
        let (mut b, _) = box_body(4000.0, 3000.0, 1000.0);
        let t = top(&b);
        // A rectangle sitting on the y = 0 edge (like a door outline).
        let r = [
            Point3::new(1000.0, 0.0, 1000.0),
            Point3::new(2000.0, 0.0, 1000.0),
            Point3::new(2000.0, 1000.0, 1000.0),
            Point3::new(1000.0, 1000.0, 1000.0),
        ];
        let (res, _) = imprint_face(&mut b, t, &r, true).unwrap();
        assert_eq!(res.faces.len(), 2);
        b.validate_solid().unwrap();
        // An X across the remaining big face makes four more regions.
        let big = res.faces[0];
        let x1 = [
            Point3::new(0.0, 3000.0, 1000.0),
            Point3::new(4000.0, 1500.0, 1000.0),
        ];
        imprint_face(&mut b, big, &x1, false).unwrap();
        b.validate_solid().unwrap();
        assert!((b.volume() - 4000.0 * 3000.0 * 1000.0).abs() < 1.0);
    }

    use crate::geom::{Arc, Curve, CurveChain};
    use crate::math::{Angle, Transform, Vec3};

    /// The top face of a 4000 × 3000 × 1000 box tilted by `deg` about X and
    /// moved `far` mm away, with the transform to place drawn points.
    fn rig(deg: f64, far: f64) -> (Body, FaceId, Transform) {
        let (mut b, _) = box_body(4000.0, 3000.0, 1000.0);
        let t0 = top(&b);
        let t = Transform::rotation(
            Point3::ORIGIN,
            Vec3::X.normalize().unwrap(),
            Angle::from_deg(deg),
        )
        .then(&Transform::translation(Vec3::new(far, far, 0.0)));
        b.transform(&t);
        (b, t0, t)
    }

    fn arc3(t: &Transform, a: [f64; 2], m: [f64; 2], c: [f64; 2]) -> CurveChain {
        let p = |q: [f64; 2]| t.apply(Point3::new(q[0], q[1], 1000.0));
        let arc = Arc::from_three_points(p(a), p(m), p(c)).unwrap();
        CurveChain::from_curves(vec![Curve::Arc(arc)]).unwrap()
    }

    /// Edges of faces `f` and `g` that both use.
    fn shared_edges(b: &Body, f: FaceId, g: FaceId) -> Vec<crate::topo::EdgeId> {
        let edges_of = |x: FaceId| -> std::collections::BTreeSet<crate::topo::EdgeId> {
            let vs = b.loop_vertices(b.face(x).unwrap().outer);
            (0..vs.len())
                .filter_map(|i| b.edge_between(vs[i], vs[(i + 1) % vs.len()]))
                .collect()
        };
        edges_of(f).intersection(&edges_of(g)).copied().collect()
    }

    #[test]
    fn edge_to_edge_arc_splits_a_face_and_stays_one_curve_edge() {
        for deg in [0.0, 30.0, 45.0] {
            for far in [0.0, 5_000_000.0] {
                let (mut b, t, xf) = rig(deg, far);
                let chain = arc3(&xf, [1000.0, 0.0], [2000.0, 1000.0], [3000.0, 0.0]);
                let (res, lin) = imprint_curves(&mut b, t, &chain, None).unwrap();
                b.validate_solid().unwrap();
                assert_eq!(res.faces.len(), 2, "{deg}° {far}");
                assert_eq!(res.curve_edges.len(), 1, "{deg}° {far}");
                let id = res.curve_edges[0];
                assert_eq!(lin.curve_edges_created, vec![(id, None)]);
                let ce = b.curve_edge(id).unwrap();
                // Every edge between the two faces is the arc, and only it.
                let mut shared = shared_edges(&b, res.faces[0], res.faces[1]);
                let mut mine = ce.edges.clone();
                shared.sort();
                mine.sort();
                assert_eq!(shared, mine, "{deg}° {far}");
                assert!(ce.edges.len() > 4, "faceted");
                for e in &ce.edges {
                    assert_eq!(b.curve_edge_of(*e), Some(id));
                }
                let Curve::Arc(a) = &ce.curve else {
                    panic!("arc kept")
                };
                assert!((a.radius() - 1000.0).abs() < 1e-6);
                assert!((a.sweep().rad() - std::f64::consts::PI).abs() < 1e-9);
                assert!((b.volume() - 1.2e10).abs() < 1e-3 * 1.2e10 * 1e-6 + 10.0);
            }
        }
    }

    #[test]
    fn a_cut_splits_a_curve_edge_with_lineage() {
        for (deg, far) in [(0.0, 0.0), (30.0, 5_000_000.0), (45.0, 0.0)] {
            let (mut b, t, xf) = rig(deg, far);
            let chain = arc3(&xf, [1000.0, 0.0], [2000.0, 1000.0], [3000.0, 0.0]);
            let (res, _) = imprint_curves(&mut b, t, &chain, None).unwrap();
            let old = res.curve_edges[0];
            let full = match &b.curve_edge(old).unwrap().curve {
                Curve::Arc(a) => a.length(),
                _ => unreachable!(),
            };
            // A straight line across the half-disc and the arc, top to bottom.
            let line = [
                xf.apply(Point3::new(2100.0, 0.0, 1000.0)),
                xf.apply(Point3::new(2100.0, 3000.0, 1000.0)),
            ];
            let big = res.faces[0];
            let (_, lin) = imprint_face(&mut b, big, &line, false).unwrap();
            b.validate_solid().unwrap();
            assert_eq!(lin.curve_edges_deleted, vec![old], "{deg}°");
            assert_eq!(lin.curve_edges_created.len(), 2, "{deg}°");
            assert!(lin.curve_edges_created.iter().all(|(_, p)| *p == Some(old)));
            assert!(b.curve_edge(old).is_err());
            let lens: f64 = lin
                .curve_edges_created
                .iter()
                .map(|(id, _)| match &b.curve_edge(*id).unwrap().curve {
                    Curve::Arc(a) => {
                        assert!((a.radius() - 1000.0).abs() < 1e-6);
                        a.length()
                    }
                    _ => panic!("arc"),
                })
                .sum();
            assert!((lens - full).abs() < 1e-6, "{lens} vs {full}");
        }
    }

    #[test]
    fn a_circle_inside_a_face_is_one_closed_curve_edge() {
        let (mut b, t, xf) = rig(30.0, 5_000_000.0);
        let plane = crate::geom::Plane::from_origin_normal(
            xf.apply(Point3::new(2000.0, 1500.0, 1000.0)),
            b.face_normal(t).unwrap(),
        );
        let c = Arc::circle(plane, 600.0).unwrap();
        let chain = CurveChain::from_curves(vec![Curve::Arc(c)]).unwrap();
        let (res, _) = imprint_curves(&mut b, t, &chain, Some(24)).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(res.new_faces.len(), 1);
        assert_eq!(res.curve_edges.len(), 1);
        let ce = b.curve_edge(res.curve_edges[0]).unwrap();
        assert_eq!(ce.edges.len(), 24);
        assert!(ce.curve.is_closed());
    }

    #[test]
    fn an_arc_tangent_to_an_edge_stays_one_curve_edge() {
        // r = 2500, lowest point (2000, 0) touches the y = 0 edge.
        let (mut b, t, xf) = rig(0.0, 0.0);
        let chain = arc3(&xf, [0.0, 1000.0], [2000.0, 0.0], [4000.0, 1000.0]);
        // Default facets: the tangent point is no facet vertex, so the arc
        // passes just inside the edge.
        let (res, _) = imprint_curves(&mut b, t, &chain, None).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(res.faces.len(), 2);
        assert_eq!(res.curve_edges.len(), 1);
        // 24 per turn puts a facet vertex on the tangent point: the face
        // splits in three and the arc still is one curve edge.
        let (mut b, t, xf) = rig(45.0, 5_000_000.0);
        let chain = arc3(&xf, [0.0, 1000.0], [2000.0, 0.0], [4000.0, 1000.0]);
        let (res, _) = imprint_curves(&mut b, t, &chain, Some(24)).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(res.faces.len(), 3);
        assert_eq!(res.curve_edges.len(), 1);
    }

    #[test]
    fn a_crossing_line_already_there_splits_the_new_arc() {
        let (mut b, t, xf) = rig(0.0, 0.0);
        let line = [
            Point3::new(2000.0, 0.0, 1000.0),
            Point3::new(2000.0, 3000.0, 1000.0),
        ];
        let (res, _) = imprint_face(&mut b, t, &line, false).unwrap();
        // The arc crosses x = 2000 at its top; drawn on one half, only the
        // part on that half imprints, as one curve edge ending on the line.
        let chain = arc3(&xf, [1000.0, 0.0], [2000.0, 1000.0], [3000.0, 0.0]);
        let (r, _) = imprint_curves(&mut b, res.faces[0], &chain, None).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(r.faces.len(), 2);
        assert_eq!(r.curve_edges.len(), 1);
        let Curve::Arc(a) = &b.curve_edge(r.curve_edges[0]).unwrap().curve else {
            panic!("arc")
        };
        assert!((a.sweep().rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn a_radius_at_short_curve_tol_still_imprints() {
        let (mut b, t, _) = rig(0.0, 0.0);
        let plane = crate::geom::Plane::from_origin_normal(
            Point3::new(2000.0, 1500.0, 1000.0),
            b.face_normal(t).unwrap(),
        );
        // Six facets of exactly SHORT_CURVE_TOL.
        let c = Arc::circle(plane, tol::SHORT_CURVE_TOL).unwrap();
        let chain = CurveChain::from_curves(vec![Curve::Arc(c)]).unwrap();
        let (res, _) = imprint_curves(&mut b, t, &chain, Some(6)).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(res.curve_edges.len(), 1);
        assert_eq!(b.curve_edge(res.curve_edges[0]).unwrap().edges.len(), 6);
    }

    #[test]
    fn lines_in_a_chain_stay_plain_edges() {
        let (mut b, t, _) = rig(0.0, 0.0);
        let p = |x: f64, y: f64| Point3::new(x, y, 1000.0);
        let chain = CurveChain::from_curves(vec![
            Curve::Line(crate::geom::Line::from_points(p(1000.0, 0.0), p(1000.0, 1000.0)).unwrap()),
            Curve::Arc(
                Arc::from_three_points(p(1000.0, 1000.0), p(1500.0, 1500.0), p(2000.0, 1000.0))
                    .unwrap(),
            ),
            Curve::Line(crate::geom::Line::from_points(p(2000.0, 1000.0), p(2000.0, 0.0)).unwrap()),
        ])
        .unwrap();
        let (res, _) = imprint_curves(&mut b, t, &chain, None).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(res.faces.len(), 2);
        assert_eq!(res.curve_edges.len(), 1);
        let n = b.curve_edge(res.curve_edges[0]).unwrap().edges.len();
        let shared = shared_edges(&b, res.faces[0], res.faces[1]).len();
        assert_eq!(shared, n + 2, "the two lines are plain edges");
    }

    #[test]
    fn degenerate_and_off_plane_curves_fail() {
        let (mut b, _) = box_body(1000.0, 1000.0, 1000.0);
        let t = top(&b);
        // A dangling line that does not reach the boundary splits nothing.
        let dangling = [
            Point3::new(200.0, 200.0, 1000.0),
            Point3::new(500.0, 500.0, 1000.0),
        ];
        let err = imprint_face(&mut b, t, &dangling, false).unwrap_err();
        assert_eq!(err.code(), "ferro.geom.degenerate");
        let off = [
            Point3::new(0.0, 500.0, 900.0),
            Point3::new(1000.0, 500.0, 900.0),
        ];
        let err = imprint_face(&mut b, t, &off, false).unwrap_err();
        assert_eq!(err.code(), "ferro.geom.not_planar");
        // Tolerance edge: a chord ending 0.005 mm from the boundary still snaps.
        let near = [
            Point3::new(500.0, 0.005, 1000.0),
            Point3::new(500.0, 1000.0, 1000.0),
        ];
        imprint_face(&mut b, t, &near, false).unwrap();
        b.validate_solid().unwrap();
        assert_eq!(b.face_count(), 7);
    }

    // ------------------------------------------- soft edges (amendment 4 §2)

    use crate::math::{tol, UnitVec3};
    use crate::topo::EdgeId;

    const SIDES: usize = 8;
    const R: f64 = 1000.0;
    const H: f64 = 1000.0;

    /// 0°, 30° and 45° about Z, the last 5 km from the origin.
    const PLACES: [(f64, f64); 3] = [(0.0, 0.0), (30.0, 0.0), (45.0, 5.0e6)];

    /// An 8-sided prism (radius `R`, height `H`) with every side edge soft,
    /// placed, with the transform to place drawn points.
    fn soft_prism(deg: f64, far: f64) -> (Body, Transform) {
        let mut pts = Vec::new();
        for z in [0.0, H] {
            for k in 0..SIDES {
                let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
                pts.push(Point3::new(R * a.cos(), R * a.sin(), z));
            }
        }
        let mut faces = vec![
            (0..SIDES).rev().collect::<Vec<_>>(),
            (SIDES..2 * SIDES).collect(),
        ];
        for k in 0..SIDES {
            let j = (k + 1) % SIDES;
            faces.push(vec![k, j, SIDES + j, SIDES + k]);
        }
        let (mut b, _) = Body::from_polygons(&pts, &faces).unwrap();
        let t = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
            .then(&Transform::translation(Vec3::new(far, far, 0.0)));
        b.transform(&t);
        let sides: Vec<EdgeId> = (0..SIDES).map(|k| side(&b, &t, k)).collect();
        b.set_soft(&sides, true).unwrap();
        (b, t)
    }

    /// The point on side edge `k` at height `z`, placed.
    fn on_side(t: &Transform, k: usize, z: f64) -> Point3 {
        let a = std::f64::consts::TAU * k as f64 / SIDES as f64;
        t.apply(Point3::new(R * a.cos(), R * a.sin(), z))
    }

    /// The edge from `p` to `q` (either way, within 1e-3 mm).
    fn edge_at(b: &Body, p: Point3, q: Point3) -> EdgeId {
        let near = |a: Point3, c: Point3| a.distance_to(c) < 1e-3;
        b.edges()
            .find(|(_, a, c)| (near(*a, p) && near(*c, q)) || (near(*a, q) && near(*c, p)))
            .map(|(e, _, _)| e)
            .unwrap_or_else(|| panic!("no edge {p:?} {q:?}"))
    }

    /// Side edge `k`, bottom to top.
    fn side(b: &Body, t: &Transform, k: usize) -> EdgeId {
        edge_at(b, on_side(t, k, 0.0), on_side(t, k, H))
    }

    /// The side face between side edges 0 and 1.
    fn side0(b: &Body, t: &Transform) -> FaceId {
        let a = std::f64::consts::TAU / (2.0 * SIDES as f64);
        let out = t.apply_vec(Vec3::new(a.cos(), a.sin(), 0.0));
        b.face_ids()
            .max_by(|x, y| {
                let sx = b.face_normal(*x).unwrap().as_vec().dot(out);
                let sy = b.face_normal(*y).unwrap().as_vec().dot(out);
                sx.total_cmp(&sy)
            })
            .unwrap()
    }

    /// Drawn in every style: neither soft nor hidden.
    fn drawn(b: &Body, e: EdgeId) -> bool {
        !b.is_soft(e) && !b.is_hidden(e)
    }

    #[test]
    fn an_imprint_line_across_a_softened_side_is_hard_and_drawn() {
        for (deg, far) in PLACES {
            let what = format!("{deg}° {far}");
            let (mut b, t) = soft_prism(deg, far);
            let old: Vec<EdgeId> = (0..SIDES).map(|k| side(&b, &t, k)).collect();
            let f = side0(&b, &t);
            let (a, c) = (on_side(&t, 0, 500.0), on_side(&t, 1, 400.0));
            let (res, _) = imprint_face(&mut b, f, &[a, c], false).unwrap();
            b.validate_solid().unwrap();
            assert_eq!(res.faces.len(), 2, "{what}");
            assert!(drawn(&b, edge_at(&b, a, c)), "{what}: the line is drawn");
            // The two soft edges the line ends on were split: their ids are
            // gone and the pieces are new edges, so drawn too.
            for (k, mid) in [(0, a), (1, c)] {
                assert!(b.edge_faces(old[k]).is_none(), "{what}: side {k} split");
                let lo = edge_at(&b, on_side(&t, k, 0.0), mid);
                let hi = edge_at(&b, mid, on_side(&t, k, H));
                assert!(drawn(&b, lo) && drawn(&b, hi), "{what}: side {k} pieces");
            }
            // Every other side edge keeps its id and its flag.
            for (k, e) in old.iter().enumerate().skip(2) {
                assert!(b.is_soft(*e), "{what}: side {k} stays soft");
            }
            assert_eq!(b.soft_edges().count(), SIDES - 2, "{what}");
            assert_eq!(b.hidden_edges().count(), 0, "{what}");
            for g in &res.faces {
                assert_eq!(b.face(*g).unwrap().smooth_group, None, "{what}: {g}");
            }
        }
    }

    #[test]
    fn an_imprint_that_splits_no_soft_edge_keeps_every_side_soft() {
        for (deg, far) in PLACES {
            let what = format!("{deg}° {far}");
            let (mut b, t) = soft_prism(deg, far);
            let old: Vec<EdgeId> = (0..SIDES).map(|k| side(&b, &t, k)).collect();
            // A diagonal from corner to corner: no edge is split.
            let f = side0(&b, &t);
            let (a, c) = (on_side(&t, 0, 0.0), on_side(&t, 1, H));
            let (res, _) = imprint_face(&mut b, f, &[a, c], false).unwrap();
            b.validate_solid().unwrap();
            assert!(
                drawn(&b, edge_at(&b, a, c)),
                "{what}: the diagonal is drawn"
            );
            assert!(old.iter().all(|e| b.is_soft(*e)), "{what}: sides stay soft");
            assert_eq!(b.soft_edges().count(), SIDES, "{what}");
            // Known limit (amendment 4 §2): the halves still shade with the
            // ring through the soft sides, so they keep its smooth group.
            let ring = b.face(side0(&b, &t)).unwrap().smooth_group;
            assert!(ring.is_some(), "{what}");
            for g in &res.faces {
                assert_eq!(b.face(*g).unwrap().smooth_group, ring, "{what}: {g}");
            }
            // A rectangle inside the lower half: four drawn edges, the sides
            // still soft.
            let lower = *res
                .faces
                .iter()
                .find(|g| {
                    let vs = b.loop_vertices(b.face(**g).unwrap().outer);
                    vs.iter()
                        .any(|v| b.point(*v).unwrap().distance_to(on_side(&t, 1, 0.0)) < 1e-3)
                })
                .unwrap();
            let pt =
                |u: f64, z: f64| on_side(&t, 0, z) + (on_side(&t, 1, z) - on_side(&t, 0, z)) * u;
            let r = [
                pt(0.6, 100.0),
                pt(0.9, 100.0),
                pt(0.9, 300.0),
                pt(0.6, 300.0),
            ];
            imprint_face(&mut b, lower, &r, true).unwrap();
            b.validate_solid().unwrap();
            for i in 0..4 {
                assert!(drawn(&b, edge_at(&b, r[i], r[(i + 1) % 4])), "{what}: {i}");
            }
            assert!(old.iter().all(|e| b.is_soft(*e)), "{what}: sides stay soft");
        }
    }

    #[test]
    fn a_line_end_near_a_corner_at_the_tolerance_edge() {
        for (deg, far) in PLACES {
            // 0.5 × VERTEX_TOL from the corner lands on it: side 0 is not
            // split and stays soft. 10 × VERTEX_TOL splits it: hard pieces.
            for (d, split) in [
                (0.5 * tol::VERTEX_TOL, false),
                (10.0 * tol::VERTEX_TOL, true),
            ] {
                let what = format!("{deg}° {far} d {d}");
                let (mut b, t) = soft_prism(deg, far);
                let s0 = side(&b, &t, 0);
                let f = side0(&b, &t);
                let (a, c) = (on_side(&t, 0, d), on_side(&t, 1, 400.0));
                imprint_face(&mut b, f, &[a, c], false).unwrap();
                b.validate_solid().unwrap();
                assert_eq!(b.edge_faces(s0).is_none(), split, "{what}: side 0 split");
                assert_eq!(b.is_soft(s0), !split, "{what}: side 0 soft");
                // Unsplit, the line starts at the corner it snapped to.
                let start = if split { a } else { on_side(&t, 0, 0.0) };
                assert!(
                    drawn(&b, edge_at(&b, start, c)),
                    "{what}: the line is drawn"
                );
                assert_eq!(b.soft_edges().count(), SIDES - 1 - split as usize, "{what}");
            }
        }
    }

    #[test]
    fn a_point_off_the_face_plane_at_the_tolerance_edge() {
        // The check allows 10 × VERTEX_TOL: 5 × imprints, 20 × is refused
        // as not planar and leaves the body as it was.
        for deg in [0.0, 30.0, 45.0] {
            for far in [0.0, 5_000_000.0] {
                for (k, ok) in [(5.0, true), (20.0, false)] {
                    let what = format!("{deg}° {far} {k} × VERTEX_TOL");
                    let (mut b, t, xf) = rig(deg, far);
                    let n = xf.apply_vec(Vec3::Z);
                    let line = [
                        xf.apply(Point3::new(1500.0, 0.0, 1000.0)),
                        xf.apply(Point3::new(1500.0, 3000.0, 1000.0)) + n * (k * tol::VERTEX_TOL),
                    ];
                    let before = b.clone();
                    let r = imprint_face(&mut b, t, &line, false);
                    if ok {
                        assert!(r.is_ok(), "{what}: {r:?}");
                        b.validate_solid().unwrap();
                        assert_eq!(b.face_count(), 7, "{what}");
                    } else {
                        let err = r.unwrap_err();
                        assert_eq!(err.code(), "ferro.geom.not_planar", "{what}");
                        assert_eq!(b, before, "{what}: unchanged");
                    }
                }
            }
        }
    }

    #[test]
    fn a_curve_that_splits_nothing_is_degenerate_and_changes_nothing() {
        for deg in [0.0, 30.0, 45.0] {
            for far in [0.0, 5_000_000.0] {
                // On the 4000 × 3000 top: a line inside, a spur from the
                // y = 0 edge, a line along that edge, and a closed sliver
                // whose area is under VERTEX_TOL² (no region to split off).
                let cases: [(&str, Vec<[f64; 2]>, bool); 4] = [
                    ("inside", vec![[1000.0, 1000.0], [2000.0, 2000.0]], false),
                    ("spur", vec![[1500.0, 0.0], [1500.0, 1500.0]], false),
                    ("on an edge", vec![[1000.0, 0.0], [3000.0, 0.0]], false),
                    (
                        "sliver",
                        vec![[1000.0, 1000.0], [2000.0, 1000.0], [1500.0, 1000.0 + 1e-7]],
                        true,
                    ),
                ];
                for (name, pts, closed) in cases {
                    let what = format!("{deg}° {far} {name}");
                    let (mut b, t, xf) = rig(deg, far);
                    let curve: Vec<Point3> = pts
                        .iter()
                        .map(|q| xf.apply(Point3::new(q[0], q[1], 1000.0)))
                        .collect();
                    let before = b.clone();
                    let err = imprint_face(&mut b, t, &curve, closed).unwrap_err();
                    assert_eq!(err.code(), "ferro.geom.degenerate", "{what}");
                    assert_eq!(b, before, "{what}: unchanged");
                }
            }
        }
    }
}

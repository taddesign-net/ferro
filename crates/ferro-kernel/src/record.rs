//! Ferro `Body` ↔ solidcore B-rep record (schema 4, STEP names) for planar
//! bodies: every face a plane, every edge a straight segment. The record is
//! written in its canonical order (regions → shells → faces → edges →
//! vertices by first appearance), so the kernel takes it as it is.

use ferro_core::algo::{shell_nesting, KernelError};
use ferro_core::geom::{polygon, Plane};
use ferro_core::math::{tol, Point3, Vec3};
use ferro_core::topo::{Body, FaceId, VertexId};
use solidcore_record::brep::{
    Brep, Curve, Curve2, Edge, EdgeUseRef, Face, Loop, OrientedEdge, OrientedFace, Region, Shell,
    Surface, Vertex, VERSION,
};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// The tolerance solidcore gives its own primitives (mm); the record's
/// vertices and edges get at least this, more where a Ferro face is flat
/// only within `VERTEX_TOL`.
const KERNEL_TOL: f64 = 2e-5;

fn arr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn pt(a: [f64; 3]) -> Point3 {
    Point3::new(a[0], a[1], a[2])
}

fn index(i: usize) -> Result<u32, KernelError> {
    u32::try_from(i)
        .map_err(|_| KernelError::new(KernelError::UNSUPPORTED, "the body is too large"))
}

fn not_solid(e: impl std::fmt::Display) -> KernelError {
    KernelError::new(
        KernelError::NOT_SOLID,
        format!("the operand is not a valid solid: {e}"),
    )
}

/// A record of `body` and, for each record face and edge, the Ferro face
/// it is and the Ferro vertices the edge runs between.
pub(crate) struct Record {
    pub(crate) brep: Brep,
    pub(crate) faces: Vec<FaceId>,
    pub(crate) edges: Vec<(VertexId, VertexId)>,
}

/// The shells of `body` in canonical order (first appearance walking the
/// regions) and the record's regions over them as (shells, void): the
/// infinite region around the top-level shells, then one region per shell,
/// enclosed by it, with the shells directly inside it. A shell with negative
/// volume bounds a void region.
///
/// # Errors
/// `ferro.kernel.not_solid` when the nesting is not material and void in
/// turn (a void at the top level, a void inside a void, a solid inside a
/// solid).
#[allow(clippy::type_complexity)]
fn regions(body: &Body) -> Result<(Vec<Vec<FaceId>>, Vec<(Vec<usize>, bool)>), KernelError> {
    let nest = shell_nesting(body);
    let solid: Vec<bool> = nest.iter().map(|n| n.volume > 0.0).collect();
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); nest.len()];
    let mut top = Vec::new();
    for (i, n) in nest.iter().enumerate() {
        match &n.parent {
            Some(p) if solid[*p] != solid[i] => inside[*p].push(i),
            None if solid[i] => top.push(i),
            _ => {
                return Err(not_solid(
                    "its shells do not nest as material and void in turn",
                ))
            }
        }
    }
    // Breadth first from the infinite region: the order shells first appear.
    let mut order: Vec<usize> = Vec::with_capacity(nest.len());
    let mut queue: VecDeque<usize> = top.iter().copied().collect();
    while let Some(i) = queue.pop_front() {
        order.push(i);
        queue.extend(inside[i].iter().copied());
    }
    let mut at = vec![0usize; nest.len()];
    for (k, i) in order.iter().enumerate() {
        at[*i] = k;
    }
    let mut regions = vec![(top.iter().map(|i| at[*i]).collect(), false)];
    for i in &order {
        let mut shells = vec![at[*i]];
        shells.extend(inside[*i].iter().map(|j| at[*j]));
        regions.push((shells, !solid[*i]));
    }
    let shells = order.into_iter().map(|i| nest[i].faces.clone()).collect();
    Ok((shells, regions))
}

/// `body` as a solidcore record.
///
/// # Errors
/// `ferro.kernel.not_solid` when `body` fails `validate_solid`;
/// `ferro.kernel.unsupported` for a face that is not flat within
/// `VERTEX_TOL` (curved).
pub(crate) fn body_to_record(body: &Body) -> Result<Record, KernelError> {
    body.validate_solid().map_err(not_solid)?;
    let mut loops: BTreeMap<FaceId, Vec<Vec<VertexId>>> = BTreeMap::new();
    for f in body.face_ids() {
        let face = body.face(f).map_err(not_solid)?;
        let ls = std::iter::once(&face.outer)
            .chain(&face.holes)
            .map(|l| body.loop_vertices(*l))
            .collect();
        loops.insert(f, ls);
    }
    let point = |v: VertexId| {
        body.point(v)
            .ok_or_else(|| not_solid(format!("vertex {v} missing")))
    };

    // Each face's plane: through the outer loop's centroid, Newell normal.
    let mut planes: BTreeMap<FaceId, Plane> = BTreeMap::new();
    let mut slack: BTreeMap<VertexId, f64> = BTreeMap::new();
    for (f, ls) in &loops {
        let outer: Vec<Point3> = ls[0].iter().map(|v| point(*v)).collect::<Result<_, _>>()?;
        let n = polygon::polygon_normal(&outer)
            .ok_or_else(|| not_solid(format!("face {f} is degenerate")))?;
        let c = Point3::centroid(&outer).ok_or_else(|| not_solid(format!("face {f} is empty")))?;
        let pl = Plane::from_origin_normal(c, n);
        for v in ls.iter().flatten() {
            let d = pl.signed_distance_to(point(*v)?).abs();
            if d > tol::VERTEX_TOL {
                return Err(KernelError::new(
                    KernelError::UNSUPPORTED,
                    format!("face {f} is curved; the kernel seam carries flat faces only"),
                ));
            }
            let s = slack.entry(*v).or_insert(0.0);
            *s = s.max(d);
        }
        planes.insert(*f, pl);
    }
    let vtol = |v: VertexId| KERNEL_TOL.max(slack.get(&v).copied().unwrap_or(0.0) * 1.5);

    let (shells_f, region_of) = regions(body)?;

    let mut faces_out: Vec<Face> = Vec::new();
    let mut face_ids: Vec<FaceId> = Vec::new();
    // Edge by undirected vertex pair: (record index, start vertex, end vertex).
    let mut edge_of: HashMap<(VertexId, VertexId), usize> = HashMap::new();
    let mut edges: Vec<(VertexId, VertexId, Vec<EdgeUseRef>)> = Vec::new();
    let mut shells_out: Vec<Shell> = Vec::new();
    for s in &shells_f {
        let mut oriented = Vec::with_capacity(s.len());
        for f in s {
            let fi = faces_out.len();
            let pl = planes[f];
            let (o, x, y) = (pl.origin(), pl.x_axis().as_vec(), pl.y_axis().as_vec());
            let uv = |p: Point3| -> [f64; 2] {
                let d: Vec3 = p - o;
                [d.dot(x), d.dot(y)]
            };
            let mut dom = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
            let mut rec_loops = Vec::new();
            for (li, l) in loops[f].iter().enumerate() {
                let mut uses = Vec::with_capacity(l.len());
                for k in 0..l.len() {
                    let (a, b) = (l[k], l[(k + 1) % l.len()]);
                    let key = if a < b { (a, b) } else { (b, a) };
                    let e = match edge_of.get(&key) {
                        Some(e) => *e,
                        None => {
                            edges.push((a, b, Vec::new()));
                            edge_of.insert(key, edges.len() - 1);
                            edges.len() - 1
                        }
                    };
                    let (start, end) = (edges[e].0, edges[e].1);
                    let forward = start == a;
                    let (ps, pe) = (uv(point(start)?), uv(point(end)?));
                    for q in [ps, pe] {
                        for (c, dd) in dom.iter_mut().enumerate() {
                            dd[0] = dd[0].min(q[c]);
                            dd[1] = dd[1].max(q[c]);
                        }
                    }
                    edges[e].2.push(EdgeUseRef {
                        face: index(fi)?,
                        r#loop: index(li)?,
                        position: index(k)?,
                        upper: !forward,
                    });
                    uses.push(OrientedEdge {
                        edge: index(e)?,
                        forward,
                        pcurve: Curve2::Spline {
                            knots: vec![0.0, 0.0, 1.0, 1.0],
                            points: vec![ps, pe],
                        },
                    });
                }
                rec_loops.push(Loop::Edges { edges: uses });
            }
            faces_out.push(Face {
                surface: Surface::Plane {
                    origin: arr(o),
                    u_axis: [x.x, x.y, x.z],
                    v_axis: [y.x, y.y, y.z],
                },
                nurbs: None,
                domain: dom,
                loops: rec_loops,
            });
            face_ids.push(*f);
            oriented.push(OrientedFace {
                face: index(fi)?,
                forward: true,
            });
        }
        shells_out.push(Shell::Faces {
            faces: oriented,
            wires: Vec::new(),
        });
    }

    // Vertices by first appearance walking edges (start, end).
    let mut vi: HashMap<VertexId, u32> = HashMap::new();
    let mut verts: Vec<Vertex> = Vec::new();
    for (a, b, _) in &edges {
        for v in [*a, *b] {
            if let std::collections::hash_map::Entry::Vacant(slot) = vi.entry(v) {
                slot.insert(index(verts.len())?);
                verts.push(Vertex {
                    point: arr(point(v)?),
                    tolerance: vtol(v),
                });
            }
        }
    }
    let edge_ends: Vec<(VertexId, VertexId)> = edges.iter().map(|(a, b, _)| (*a, *b)).collect();
    let mut rec_edges = Vec::with_capacity(edges.len());
    for (a, b, uses) in edges {
        rec_edges.push(Edge {
            curve: Curve::Line {
                start: arr(point(a)?),
                end: arr(point(b)?),
            },
            nurbs: None,
            interval: [0.0, 1.0],
            vertices: [vi[&a], vi[&b]],
            tolerance: vtol(a).max(vtol(b)),
            uses,
        });
    }
    let regions = region_of
        .iter()
        .map(|(shells, void)| {
            Ok(Region {
                shells: shells.iter().map(|s| index(*s)).collect::<Result<_, _>>()?,
                void: *void,
            })
        })
        .collect::<Result<Vec<_>, KernelError>>()?;
    Ok(Record {
        brep: Brep {
            version: VERSION,
            tolerance: KERNEL_TOL,
            regions,
            shells: shells_out,
            faces: faces_out,
            edges: rec_edges,
            vertices: verts,
        },
        faces: face_ids,
        edges: edge_ends,
    })
}

fn bad(what: &str) -> KernelError {
    KernelError::new(
        KernelError::INVALID_RESULT,
        format!("the kernel's result record is inconsistent ({what})"),
    )
}

/// Whether record edge `e` is a straight segment between its vertices: a
/// line, a polyline or spline whose control points all lie on the segment
/// (within `VERTEX_TOL`, so the curve does too), or the intersection of two
/// planes. A chamfer writes its straight edges in these other forms.
fn straight(rec: &Brep, e: &Edge) -> bool {
    let ends = (
        rec.vertices.get(e.vertices[0] as usize),
        rec.vertices.get(e.vertices[1] as usize),
    );
    let (Some(a), Some(b)) = ends else {
        return false;
    };
    let (a, b) = (pt(a.point), pt(b.point));
    let ab = b - a;
    let len2 = ab.length_squared();
    let on = |q: [f64; 3]| {
        let q = pt(q);
        let t = if len2 > 0.0 {
            ((q - a).dot(ab) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (a + ab * t).distance_to(q) <= tol::VERTEX_TOL
    };
    let flat = |s: &Surface| matches!(s, Surface::Plane { .. } | Surface::PlaneThrough { .. });
    match &e.curve {
        Curve::Line { .. } => true,
        Curve::Polyline { points } | Curve::Spline { points, .. } => points.iter().all(|q| on(*q)),
        Curve::RationalSpline { homogeneous, .. } => homogeneous
            .iter()
            .all(|h| h[3] > 0.0 && on([h[0] / h[3], h[1] / h[3], h[2] / h[3]])),
        Curve::SurfaceIntersection { surfaces, .. } => surfaces.iter().all(|s| flat(s)),
        Curve::Circle { .. } | Curve::Ellipse { .. } => false,
    }
}

/// The loops of every face of a planar result record (outer loop first,
/// counter-clockwise about the outward normal; holes clockwise), in record
/// order.
///
/// # Errors
/// `ferro.kernel.unsupported` for a curved face or edge, or a face used on
/// both sides (a sheet); `ferro.kernel.invalid_result` for indices out of
/// range or a face without an outer loop.
pub(crate) fn record_faces(rec: &Brep) -> Result<Vec<Vec<Vec<Point3>>>, KernelError> {
    let mut side: Vec<Option<bool>> = vec![None; rec.faces.len()];
    for s in &rec.shells {
        if let Shell::Faces { faces, .. } = s {
            for of in faces {
                let slot = side
                    .get_mut(of.face as usize)
                    .ok_or_else(|| bad("shell face"))?;
                if slot.is_some() {
                    return Err(KernelError::new(
                        KernelError::UNSUPPORTED,
                        "the result has a sheet face (used on both sides)",
                    ));
                }
                *slot = Some(of.forward);
            }
        }
    }
    let mut out = Vec::with_capacity(rec.faces.len());
    for (fi, face) in rec.faces.iter().enumerate() {
        let natural = match &face.surface {
            Surface::Plane { u_axis, v_axis, .. } => {
                pt(*u_axis).to_vec().cross(pt(*v_axis).to_vec())
            }
            Surface::PlaneThrough {
                origin,
                u_point,
                v_point,
            } => (pt(*u_point) - pt(*origin)).cross(pt(*v_point) - pt(*origin)),
            _ => {
                return Err(KernelError::new(
                    KernelError::UNSUPPORTED,
                    "the result has a curved face; the kernel seam carries flat faces only",
                ))
            }
        };
        let forward = side
            .get(fi)
            .copied()
            .flatten()
            .ok_or_else(|| bad("face in no shell"))?;
        let normal = if forward { natural } else { natural * -1.0 };
        let mut loops: Vec<Vec<Point3>> = Vec::new();
        for l in &face.loops {
            let Loop::Edges { edges } = l else { continue };
            let mut pts = Vec::with_capacity(edges.len());
            for u in edges {
                let e = rec.edges.get(u.edge as usize).ok_or_else(|| bad("edge"))?;
                if !straight(rec, e) {
                    return Err(KernelError::new(
                        KernelError::UNSUPPORTED,
                        "the result has a curved edge; the kernel seam carries straight edges only",
                    ));
                }
                let v = if u.forward {
                    e.vertices[0]
                } else {
                    e.vertices[1]
                };
                let p = rec.vertices.get(v as usize).ok_or_else(|| bad("vertex"))?;
                pts.push(pt(p.point));
            }
            if !forward {
                pts.reverse();
            }
            loops.push(pts);
        }
        // The outer loop runs counter-clockwise about the outward normal.
        let area = |l: &Vec<Point3>| -> f64 {
            let Some(&o) = l.first() else { return 0.0 };
            let mut a = Vec3::ZERO;
            for i in 1..l.len().saturating_sub(1) {
                a += (l[i] - o).cross(l[i + 1] - o);
            }
            a.dot(normal)
        };
        let outer = loops
            .iter()
            .enumerate()
            .filter(|(_, l)| area(l) > 0.0)
            .max_by(|x, y| area(x.1).total_cmp(&area(y.1)))
            .map(|(i, _)| i)
            .ok_or_else(|| bad("face without an outer loop"))?;
        let o = loops.remove(outer);
        loops.insert(0, o);
        out.push(loops);
    }
    Ok(out)
}

//! Snap one operand to another at Ferro's tolerance before a kernel call
//! (D-06): kernels keep a 0.001 mm gap or skin that Ferro treats as nothing,
//! so a face of the tool within `VERTEX_TOL` of a plane of the target is
//! moved onto that plane first, and a vertex near an exact curve of the
//! target (a `CurveEdge`, ADR 0030 amendment 2) onto that curve.

use crate::geom::{Curve, Surface};
use crate::math::{tol, Point3, Vec3};
use crate::topo::{Body, TopoError, VertexId};
use std::collections::BTreeMap;

/// A plane constraint `n · x = d` (unit `n`, mm).
#[derive(Debug, Clone, Copy)]
struct Constraint {
    n: Vec3,
    d: f64,
}

/// Solve the 3×3 system `m x = r` (Cramer's rule); `None` when singular.
fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(m);
    if d.abs() < 1e-9 {
        return None;
    }
    let mut out = [0.0; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let mut mc = m;
        for row in 0..3 {
            mc[row][c] = r[row];
        }
        *o = det(mc) / d;
    }
    Some(out)
}

/// The point nearest `p` on every plane of `cs` (independent planes only,
/// at most three): `x = p − Σ λᵢ nᵢ` with `(N Nᵀ) λ = N p − d`.
fn project(p: Point3, cs: &[Constraint]) -> Point3 {
    let mut chosen: Vec<Constraint> = Vec::new();
    for c in cs {
        if chosen.len() == 3 {
            break;
        }
        let independent = match chosen.as_slice() {
            [] => true,
            [a] => a.n.cross(c.n).length() > 1e-3,
            [a, b] => a.n.cross(b.n).dot(c.n).abs() > 1e-3,
            _ => false,
        };
        if independent {
            chosen.push(*c);
        }
    }
    let k = chosen.len();
    let mut m = [[0.0; 3]; 3];
    let mut r = [0.0; 3];
    for i in 0..3 {
        if i < k {
            for j in 0..k {
                m[i][j] = chosen[i].n.dot(chosen[j].n);
            }
            r[i] = chosen[i].n.dot(p.to_vec()) - chosen[i].d;
        } else {
            m[i][i] = 1.0;
        }
    }
    let Some(l) = solve3(m, r) else { return p };
    let mut q = p;
    for i in 0..k {
        q -= chosen[i].n * l[i];
    }
    q
}

/// Off a plane constraint by more than this, a curve point breaks it (mm):
/// float noise of a point on the plane at 5 km is far below it.
const ON_PLANE: f64 = 1e-6;

/// The nearest point to `q` within `VERTEX_TOL` on one of `curves` (the
/// first curve on a tie) that keeps `q` on every plane of `cs`.
fn onto_curve(q: Point3, curves: &[&Curve], cs: &[Constraint]) -> Option<Point3> {
    curves
        .iter()
        .map(|c| c.closest_point(q))
        .filter(|c| c.distance_to(q) <= tol::VERTEX_TOL)
        .filter(|c| {
            cs.iter()
                .all(|k| (k.n.dot(c.to_vec()) - k.d).abs() <= ON_PLANE)
        })
        .min_by(|x, y| x.distance_to(q).total_cmp(&y.distance_to(q)))
}

/// `b` with its faces that lie within `VERTEX_TOL` (0.01 mm, D-06) of a
/// plane of `a` moved exactly onto that plane (vertices on several such
/// planes go to their common point), then its vertices within `VERTEX_TOL`
/// of a vertex of `a` moved onto it. Ids do not change; `a` is not touched.
/// A face counts as lying on a plane when every one of its vertices does
/// and its normal is parallel to the plane's (either side: a cutter flush
/// with a face faces the other way). Curved faces of `a` are ignored.
///
/// Between the two steps, a vertex of `b` within `VERTEX_TOL` of the exact
/// curve of a `CurveEdge` of `a`, and not of a vertex of `a`, moves onto the
/// nearest such curve, unless that would take it off a plane it was snapped
/// to. A curve edge of `b`
/// whose vertices move unevenly is dropped from the result
/// (`Body::move_vertices`); [`keep_tool_curve_edges`](super::KernelResult::keep_tool_curve_edges) reads
/// them from the unsnapped `b`.
///
/// Deterministic; O(faces(a) × faces(b) + vertices(b) × curve edges(a)).
///
/// # Errors
/// `TopoError::NotFound` only if `b` is corrupt (a face naming a missing
/// vertex).
pub fn snap_body_to_body(b: &Body, a: &Body) -> Result<Body, TopoError> {
    let planes: Vec<_> = a
        .face_ids()
        .filter_map(|f| match a.face(f).ok()?.surface {
            Surface::Plane(p) => Some(p),
            Surface::Cylinder(_) => None,
        })
        .collect();
    let mut constraints: BTreeMap<VertexId, Vec<Constraint>> = BTreeMap::new();
    for fb in b.face_ids() {
        let face = b.face(fb)?;
        let Ok(nb) = b.face_normal(fb) else { continue };
        let verts: Vec<VertexId> = std::iter::once(&face.outer)
            .chain(&face.holes)
            .flat_map(|l| b.loop_vertices(*l))
            .collect();
        for pa in &planes {
            if nb.dot(pa.normal()).abs() < 1.0 - 1e-6 {
                continue;
            }
            let on = verts.iter().all(|v| {
                b.point(*v)
                    .is_some_and(|p| pa.signed_distance_to(p).abs() <= tol::VERTEX_TOL)
            });
            if !on {
                continue;
            }
            let c = Constraint {
                n: pa.normal().as_vec(),
                d: pa.normal().as_vec().dot(pa.origin().to_vec()),
            };
            for v in &verts {
                let list = constraints.entry(*v).or_default();
                let same = list.iter().any(|o| {
                    o.n.cross(c.n).length() < 1e-9 && (o.d - c.d * o.n.dot(c.n)).abs() < 1e-9
                });
                if !same {
                    list.push(c);
                }
            }
        }
    }
    let curves: Vec<&Curve> = a.curve_edges().map(|(_, c)| &c.curve).collect();
    let vertex_of_a = |q: Point3| {
        a.vertices()
            .filter(|(_, pa)| pa.distance_to(q) <= tol::VERTEX_TOL)
            .min_by(|x, y| x.1.distance_to(q).total_cmp(&y.1.distance_to(q)))
            .map(|(_, pa)| pa)
    };
    let mut moves: Vec<(VertexId, Point3)> = Vec::new();
    for (v, p) in b.vertices() {
        let cs = constraints.get(&v).map(Vec::as_slice).unwrap_or_default();
        let q = if cs.is_empty() { p } else { project(p, cs) };
        // A vertex of `a` wins: a cut vertex sits on a facet chord, off the arc.
        let q = vertex_of_a(q)
            .or_else(|| onto_curve(q, &curves, cs).map(|c| vertex_of_a(c).unwrap_or(c)))
            .unwrap_or(q);
        if q.distance_to(p) > 0.0 {
            moves.push((v, q));
        }
    }
    let mut out = b.clone();
    if !moves.is_empty() {
        out.move_vertices(&moves)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::algo::imprint_face;
    use crate::algo::{imprint_curves, push_pull_face};
    use crate::geom::{Arc, CurveChain};
    use crate::math::{Angle, Transform, UnitVec3};
    use crate::topo::tests_support::box_body;
    use crate::topo::{CurveEdgeId, FaceId};

    /// A 1 m cube and a 200 mm cutter whose top is `dz` above the cube's top
    /// (negative: below), both turned `deg` about the Z axis through (500, 500).
    fn pair(dz: f64, deg: f64) -> (Body, Body) {
        let (mut a, _) = box_body(1000.0, 1000.0, 1000.0);
        let (mut b, _) = box_body(200.0, 200.0, 600.0);
        b.transform(&Transform::translation(Vec3::new(400.0, 400.0, 400.0 + dz)));
        let r = Transform::rotation(
            Point3::new(500.0, 500.0, 0.0),
            UnitVec3::Z,
            Angle::from_deg(deg),
        );
        a.transform(&r);
        b.transform(&r);
        (a, b)
    }

    fn top_z(b: &Body) -> f64 {
        b.bounding_box().unwrap().max.z
    }

    #[test]
    fn snap_moves_a_face_within_tolerance_onto_the_plane() {
        for deg in [0.0, 30.0, 45.0] {
            let (a, b) = pair(0.004, deg);
            let s = snap_body_to_body(&b, &a).unwrap();
            assert!((top_z(&s) - 1000.0).abs() < 1e-9, "{deg}: {}", top_z(&s));
            s.validate_solid().unwrap();
            // Ids are kept.
            assert_eq!(
                s.face_ids().collect::<Vec<_>>(),
                b.face_ids().collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn snap_leaves_faces_beyond_tolerance_alone() {
        let (a, b) = pair(0.02, 30.0);
        let s = snap_body_to_body(&b, &a).unwrap();
        assert_eq!(s, b);
    }

    #[test]
    fn snap_boundary_is_inclusive() {
        // 0.009 mm: inside the tolerance (an exact 0.01 rounds either way).
        let (a, b) = pair(-0.009, 0.0);
        let s = snap_body_to_body(&b, &a).unwrap();
        assert!((top_z(&s) - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn snap_of_a_body_far_away_changes_nothing() {
        let (a, _) = box_body(1000.0, 1000.0, 1000.0);
        let (mut b, _) = box_body(10.0, 10.0, 10.0);
        b.transform(&Transform::translation(Vec3::new(5e6, 5e6, 0.0)));
        assert_eq!(snap_body_to_body(&b, &a).unwrap(), b);
    }

    #[test]
    fn snap_projects_a_corner_onto_three_planes() {
        let (a, _) = box_body(1000.0, 1000.0, 1000.0);
        let (mut b, _) = box_body(500.0, 500.0, 500.0);
        b.transform(&Transform::translation(Vec3::new(
            500.006, 500.003, 499.995,
        )));
        let s = snap_body_to_body(&b, &a).unwrap();
        let bb = s.bounding_box().unwrap();
        assert!(
            (bb.min.x - 500.006).abs() < 1e-9,
            "inner faces are not on a plane of a"
        );
        assert!((bb.max.x - 1000.0).abs() < 1e-9);
        assert!((bb.max.y - 1000.0).abs() < 1e-9);
        assert!((bb.max.z - 1000.0).abs() < 1e-9);
    }

    /// A 4 × 3 × 1 m box with a half-disc arc (radius 1 m, centre
    /// (2000, 0, 1000)) imprinted edge to edge on its top; with the half
    /// disc's face and the arc's curve edge.
    fn arc_box() -> (Body, FaceId, CurveEdgeId) {
        let (mut a, f) = box_body(4000.0, 3000.0, 1000.0);
        let p = |x: f64, y: f64| Point3::new(x, y, 1000.0);
        let arc =
            Arc::from_three_points(p(1000.0, 0.0), p(2000.0, 1000.0), p(3000.0, 0.0)).unwrap();
        let chain = CurveChain::from_curves(vec![Curve::Arc(arc)]).unwrap();
        let (imp, _) = imprint_curves(&mut a, f[1], &chain, None).unwrap();
        (a, imp.new_faces[0], imp.curve_edges[0])
    }

    /// A box with corner `o` and edges `s` mm along `u`, `v` and `u × v`.
    fn block(o: Point3, u: Vec3, v: Vec3, s: f64) -> Body {
        let w = u.cross(v);
        let at = |i: f64, j: f64, k: f64| o + u * (i * s) + v * (j * s) + w * (k * s);
        let p = [
            at(0.0, 0.0, 0.0),
            at(1.0, 0.0, 0.0),
            at(1.0, 1.0, 0.0),
            at(0.0, 1.0, 0.0),
            at(0.0, 0.0, 1.0),
            at(1.0, 0.0, 1.0),
            at(1.0, 1.0, 1.0),
            at(0.0, 1.0, 1.0),
        ];
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ];
        Body::from_polygons(&p, &faces).unwrap().0
    }

    /// The vertex of `b` nearest `p`.
    fn nearest(b: &Body, p: Point3) -> Point3 {
        b.vertices()
            .map(|(_, q)| q)
            .min_by(|x, y| x.distance_to(p).total_cmp(&y.distance_to(p)))
            .unwrap()
    }

    /// The arc of `a`'s curve edge `id`, a point on it halfway along its
    /// first facet (as far from the facets as it gets), and the outward
    /// radial direction there.
    fn mid_facet(a: &Body, id: CurveEdgeId) -> (Curve, Point3, Vec3) {
        let c = a.curve_edge(id).unwrap().curve.clone();
        let vs = a.curve_edge_vertices(id).unwrap();
        let (v0, v1) = (a.point(vs[0]).unwrap(), a.point(vs[1]).unwrap());
        let m = c.closest_point(v0 + (v1 - v0) * 0.5);
        let Curve::Arc(arc) = &c else { panic!("arc") };
        let out = (m - arc.center()).normalize().unwrap().as_vec();
        (c, m, out)
    }

    #[test]
    fn snap_moves_a_vertex_near_an_exact_arc_onto_it() {
        for deg in [0.0, 30.0, 45.0] {
            for far in [0.0, 5_000_000.0] {
                let (mut a, _, id) = arc_box();
                let (_, m, out) = mid_facet(&a, id);
                let x = m + out * 0.006;
                let mut b = block(x, out, Vec3::Z.cross(out), 100.0);
                let t = Transform::rotation(Point3::ORIGIN, UnitVec3::X, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, far, 0.0)));
                a.transform(&t);
                b.transform(&t);
                let x = t.apply(x);
                let s = snap_body_to_body(&b, &a).unwrap();
                let q = nearest(&s, x);
                let arc = &a.curve_edge(id).unwrap().curve;
                let what = format!("{deg}° {far}");
                assert!(
                    arc.closest_point(q).distance_to(q) < 1e-6,
                    "{what}: on the arc"
                );
                assert!(
                    (q.distance_to(x) - 0.006).abs() < 1e-6,
                    "{what}: moved radially"
                );
                // Not onto a facet vertex: the arc is ~8 mm off its facets here.
                assert!(a.vertices().all(|(_, p)| p.distance_to(q) > 1.0), "{what}");
            }
        }
    }

    #[test]
    fn snap_leaves_a_vertex_beyond_tolerance_of_an_arc_alone() {
        let (a, _, id) = arc_box();
        let (_, m, out) = mid_facet(&a, id);
        let b = block(m + out * 0.02, out, Vec3::Z.cross(out), 100.0);
        assert_eq!(snap_body_to_body(&b, &a).unwrap(), b);
    }

    #[test]
    fn snap_keeps_a_vertex_on_a_facet_plane_it_lies_on() {
        // A half-disc boss: its side facets are planes of `a` through chords
        // of the arc at its foot. A tool face flush with a facet, its corner
        // 0.05 mm along the chord from a facet vertex: within VERTEX_TOL of the
        // arc, but moving there would take it off the facet plane.
        let (mut a, half, id) = arc_box();
        push_pull_face(&mut a, half, 300.0).unwrap();
        a.validate_solid().unwrap();
        let (arc, _, _) = mid_facet(&a, id);
        let vs = a.curve_edge_vertices(id).unwrap();
        let (v0, v1) = (a.point(vs[0]).unwrap(), a.point(vs[1]).unwrap());
        let u = (v1 - v0).normalize().unwrap().as_vec();
        let x = v0 + u * 0.05;
        let gap = arc.closest_point(x).distance_to(x);
        assert!(gap < tol::VERTEX_TOL && gap > 1e-4, "set-up: gap {gap}");
        let b = block(x, u, Vec3::Z, 50.0);
        let s = snap_body_to_body(&b, &a).unwrap();
        assert!(nearest(&s, x).distance_to(x) < 1e-9, "stays on the facet");
    }

    #[test]
    fn snap_with_no_curve_edges_is_unchanged() {
        // The plane and vertex steps alone, as before curve edges.
        let (a, _, id) = arc_box();
        let (_, m, out) = mid_facet(&a, id);
        let mut plain = a.clone();
        plain.remove_curve_edge(id);
        let b = block(m + out * 0.006, out, Vec3::Z.cross(out), 100.0);
        assert_eq!(snap_body_to_body(&b, &plain).unwrap(), b);
    }

    #[test]
    fn snap_prefers_a_cut_vertex_of_a_to_the_arc() {
        // A line from the arc's centre cuts the arc 0.107 mm along its first
        // facet: the cut vertex sits on the chord, ~0.007 mm off the arc. A tool
        // corner 0.009 mm further along the chord is within VERTEX_TOL of both;
        // moving it onto the arc first would leave it ~0.012 mm from the vertex.
        let (mut a, half, id) = arc_box();
        let vs = a.curve_edge_vertices(id).unwrap();
        let (v0, v1) = (a.point(vs[0]).unwrap(), a.point(vs[1]).unwrap());
        let u = (v1 - v0).normalize().unwrap().as_vec();
        let x = v0 + u * 0.107;
        imprint_face(&mut a, half, &[x, Point3::new(2000.0, 0.0, 1000.0)], false).unwrap();
        a.validate_solid().unwrap();
        let cut = nearest(&a, x);
        assert!(cut.distance_to(x) < 1e-9, "set-up: the cut vertex");
        let arcs: Vec<Curve> = a.curve_edges().map(|(_, c)| c.curve.clone()).collect();
        let gap = arcs
            .iter()
            .map(|c| c.closest_point(x).distance_to(x))
            .fold(f64::MAX, f64::min);
        assert!(gap > 0.005 && gap < 0.009, "set-up: gap {gap}");
        let corner = x + u * 0.009;
        let b = block(corner, u, Vec3::Z.cross(u), 50.0);
        let s = snap_body_to_body(&b, &a).unwrap();
        assert!(
            nearest(&s, corner).distance_to(cut) < 1e-9,
            "onto the cut vertex"
        );
    }
}

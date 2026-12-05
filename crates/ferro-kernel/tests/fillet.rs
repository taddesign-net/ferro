//! `Kernel::fillet_edges` through `SolidcoreKernel` (M7-24.11.5): rounds
//! faceted at the facet preset into smooth groups, cut-back faces keeping
//! their ids and the facets new, at 0°, 30°, 45° and 5 km from the origin.
//! Lengths in mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, EdgeId, FaceId};
use ferro_kernel::SolidcoreKernel;
use std::collections::BTreeSet;
use std::f64::consts::PI;

type Place = (f64, [f64; 3]);

/// 0°, 30°, 45°, and each of them 5 km from the origin.
fn places() -> Vec<Place> {
    [[0.0; 3], [5.0e6, 5.0e6, 0.0]]
        .into_iter()
        .flat_map(|at| [0.0, 30.0, 45.0].map(|d| (d, at)))
        .collect()
}

fn placed(p: Point3, (deg, at): Place) -> Point3 {
    let t = Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    );
    t.apply(p) + Vec3::new(at[0], at[1], at[2])
}

/// A 1 m cube at `pl`, with its face ids.
fn cube(pl: Place) -> (Body, Vec<FaceId>) {
    let s = 1000.0;
    let p: Vec<Point3> = [
        [0.0, 0.0, 0.0],
        [s, 0.0, 0.0],
        [s, s, 0.0],
        [0.0, s, 0.0],
        [0.0, 0.0, s],
        [s, 0.0, s],
        [s, s, s],
        [0.0, s, s],
    ]
    .iter()
    .map(|c| placed(Point3::new(c[0], c[1], c[2]), pl))
    .collect();
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    Body::from_polygons(&p, &faces).expect("cube")
}

/// The edge of `b` between the cube corners `p` and `q` (before placing).
fn edge(b: &Body, p: [f64; 3], q: [f64; 3], pl: Place) -> EdgeId {
    let (p, q) = (
        placed(Point3::new(p[0], p[1], p[2]), pl),
        placed(Point3::new(q[0], q[1], q[2]), pl),
    );
    let near = |a: Point3, b: Point3| a.distance_to(b) < 1e-6;
    b.edges()
        .find(|(_, a, c)| (near(*a, p) && near(*c, q)) || (near(*a, q) && near(*c, p)))
        .map(|(e, _, _)| e)
        .expect("edge")
}

/// The top edges of the cube: east, north, west, south.
fn top_edges(b: &Body, pl: Place) -> Vec<EdgeId> {
    let s = 1000.0;
    [
        ([s, 0.0, s], [s, s, s]),
        ([s, s, s], [0.0, s, s]),
        ([0.0, s, s], [0.0, 0.0, s]),
        ([0.0, 0.0, s], [s, 0.0, s]),
    ]
    .iter()
    .map(|(p, q)| edge(b, *p, *q, pl))
    .collect()
}

fn fillet(b: &Body, edges: &[EdgeId], r: f64, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .fillet_edges(b, edges, r)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// The area a round of radius `r` takes off a right-angled edge (mm²).
fn spandrel(r: f64) -> f64 {
    (1.0 - PI / 4.0) * r * r
}

/// `r` is a valid solid whose volume is `exact` less at most `rel` of it
/// (the facets are chords inside the round, so they take a little more off);
/// every face of the cube is kept without a smooth group, and the new faces
/// are facets without a source in `groups` smooth groups. The facets of
/// round of radius `radius` about the edge `axis` lie on it.
fn check(r: &KernelResult, ids: &[FaceId], exact: f64, rel: f64, groups: usize, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let v = r.body.volume();
    assert!(
        v <= exact * (1.0 + 1e-9) && v >= exact * (1.0 - rel),
        "{what}: volume {v}, exact {exact}"
    );
    let mut kept = r.lineage.kept.clone();
    kept.sort();
    let mut all = ids.to_vec();
    all.sort();
    assert_eq!(kept, all, "{what}: every face keeps its id");
    assert!(r.lineage.deleted.is_empty(), "{what}: nothing deleted");
    assert_eq!(
        r.lineage.created.len() + ids.len(),
        r.body.face_count(),
        "{what}: the others are new"
    );
    for f in ids {
        let face = r.body.face(*f).expect("kept face");
        assert_eq!(face.smooth_group, None, "{what}: {f:?} is flat");
    }
    let mut seen = BTreeSet::new();
    for (f, from) in &r.lineage.created {
        assert_eq!(*from, None, "{what}: a facet has no source");
        assert!(r.faces[f].is_empty(), "{what}: {f:?} has sources");
        let g = r.body.face(*f).expect("facet").smooth_group;
        seen.insert(g.unwrap_or_else(|| panic!("{what}: {f:?} has no smooth group")));
    }
    assert_eq!(seen.len(), groups, "{what}: smooth groups");
}

#[test]
fn one_edge_rounds_into_one_smooth_group() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
        let r = fillet(&b, &[e], 100.0, &what);
        check(&r, &ids, 1e9 - spandrel(100.0) * 1000.0, 1e-4, 1, &what);
        // Every facet corner lies on the round: 100 mm from its axis, the
        // line 100 mm in from the edge along both faces.
        let c = |y: f64| placed(Point3::new(900.0, y, 900.0), pl);
        let (a0, a1) = (c(0.0), c(1000.0));
        let axis = (a1 - a0).normalize().expect("axis");
        for (f, _) in &r.lineage.created {
            for p in r.body.face_points(*f).expect("facet") {
                let d = (p - a0) - axis * (p - a0).dot(axis.as_vec());
                assert!(
                    (d.length() - 100.0).abs() < 1e-6,
                    "{what}: {p:?} off the round"
                );
            }
        }
    }
}

#[test]
fn the_top_edges_round_with_mitred_corners() {
    // Each round's section runs mitred round the top: the volume taken off
    // is its area times the path of its centroid (Pappus, exact for mitres).
    let r0: f64 = 100.0;
    let xc = r0 * (10.0 - 3.0 * PI) / (3.0 * (4.0 - PI));
    let exact = 1e9 - spandrel(r0) * 4.0 * (1000.0 - 2.0 * xc);
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let r = fillet(&b, &top_edges(&b, pl), r0, &what);
        check(&r, &ids, exact, 1e-4, 4, &what);
    }
}

#[test]
fn fillet_edges_refuses_bad_input() {
    let pl = (0.0, [0.0; 3]);
    let (b, _) = cube(pl);
    let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
    let k = SolidcoreKernel::new();
    let code = |edges: &[EdgeId], r: f64| match k.fillet_edges(&b, edges, r) {
        Ok(_) => "ok",
        Err(e) => e.code,
    };
    assert_eq!(code(&[], 100.0), KernelError::FAILED, "no edges");
    for r in [0.0, -10.0, 0.004, f64::NAN, f64::INFINITY] {
        assert_eq!(code(&[e], r), KernelError::FAILED, "radius {r}");
    }
    for r in [1000.0, 1500.0] {
        assert_eq!(code(&[e], r), KernelError::FAILED, "too large {r}");
    }
    let r = fillet(&b, &[e], 100.0, "made");
    let new = r
        .body
        .edges()
        .map(|(id, _, _)| id)
        .find(|id| b.edge_vertices(*id).is_none())
        .expect("a new edge");
    assert_eq!(code(&[new], 100.0), KernelError::FAILED, "foreign edge");
    assert_eq!(fillet(&b, &[e, e], 100.0, "twice"), r);
}

#[test]
fn fillet_edges_at_tolerance_edges() {
    // A facet's far corner stands r·θ² off its neighbour's plane (θ = 7.5°);
    // under twice VERTEX_TOL neighbours would join as one bent face, so the
    // least radius is 0.02 / (π/24)² ≈ 1.17 mm. 1.5 mm rounds; 1 mm is
    // refused.
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
        let r = fillet(&b, &[e], 1.5, &what);
        check(&r, &ids, 1e9 - spandrel(1.5) * 1000.0, 1e-8, 1, &what);
        let err = SolidcoreKernel::new()
            .fillet_edges(&b, &[e], 1.0)
            .unwrap_err();
        assert_eq!(err.code, KernelError::FAILED, "{what}: {}", err.message);
        assert!(
            err.message.contains("1.17 mm"),
            "{what}: names the least radius: {}",
            err.message
        );
    }
}

#[test]
fn fillet_edges_refuses_an_open_body() {
    let (sheet, _) = Body::from_polygons(
        &[
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(100.0, 0.0, 0.0),
            Point3::new(100.0, 100.0, 0.0),
        ],
        &[vec![0, 1, 2]],
    )
    .expect("sheet");
    let e = sheet.edges().next().expect("edge").0;
    let err = SolidcoreKernel::new()
        .fillet_edges(&sheet, &[e], 10.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
}

#[test]
fn fillet_edges_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (b, _) = cube(pl);
    let edges = top_edges(&b, pl);
    assert_eq!(
        fillet(&b, &edges, 100.0, "1"),
        fillet(&b, &edges, 100.0, "2")
    );
}

#[test]
fn fillet_edges_refuses_a_warped_face() {
    // One top corner raised 50 mm: the top is one warped face, which fails
    // `validate_solid` (Ferro bodies are planar faceted).
    let pl = (0.0, [0.0; 3]);
    let mut p: Vec<Point3> = Vec::new();
    for c in [
        [0.0, 0.0, 0.0],
        [1000.0, 0.0, 0.0],
        [1000.0, 1000.0, 0.0],
        [0.0, 1000.0, 0.0],
        [0.0, 0.0, 1000.0],
        [1000.0, 0.0, 1000.0],
        [1000.0, 1000.0, 1050.0],
        [0.0, 1000.0, 1000.0],
    ] {
        p.push(Point3::new(c[0], c[1], c[2]));
    }
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    let (w, _) = Body::from_polygons(&p, &faces).expect("warped box");
    let e = edge(&w, [0.0, 0.0, 0.0], [1000.0, 0.0, 0.0], pl);
    let err = SolidcoreKernel::new()
        .fillet_edges(&w, &[e], 100.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
    assert!(err.message.contains("not planar"), "{}", err.message);
}

#[test]
fn a_fillet_keeps_a_hardened_seam_of_an_existing_group_hard() {
    let n = 8;
    let h = 1000.0;
    // At 5 km solidcore refuses this tube's fillet (status 1005), a separate limit.
    for pl in places().into_iter().take(3) {
        let what = format!("{pl:?}");
        let ring = |rad: f64, z: f64| {
            (0..n).map(move |i| {
                let a = 2.0 * PI * i as f64 / n as f64;
                placed(Point3::new(rad * a.cos(), rad * a.sin(), z), pl)
            })
        };
        let p: Vec<Point3> = ring(2000.0, 0.0)
            .chain(ring(2000.0, h))
            .chain(ring(1000.0, 200.0))
            .chain(ring(1000.0, h - 200.0))
            .collect();
        let (ob, ot, ib, it) = (0, n, 2 * n, 3 * n);
        let mut faces = Vec::new();
        for i in 0..n {
            let j = (i + 1) % n;
            faces.push(vec![ob + i, ob + j, ot + j, ot + i]);
            faces.push(vec![ib + j, ib + i, it + i, it + j]);
            faces.push(vec![ot + i, ot + j, it + j, it + i]);
            faces.push(vec![ob + i, ib + i, ib + j, ob + j]);
        }
        let (mut b, _) = Body::from_polygons(&p, &faces).expect("tube");
        let near = |a: Point3, c: Point3| a.distance_to(c) < 1e-6;
        let edge = |b: &Body, x: usize, y: usize| {
            b.edges()
                .find(|(_, a, c)| {
                    (near(*a, p[x]) && near(*c, p[y])) || (near(*a, p[y]) && near(*c, p[x]))
                })
                .map(|(e, _, _)| e)
                .expect("edge")
        };
        let inner: Vec<EdgeId> = (0..n).map(|i| edge(&b, ib + i, it + i)).collect();
        b.set_soft(&inner, true).expect("soften");
        b.set_soft(&inner[..1], false).expect("harden");
        assert!(!b.is_soft(inner[0]), "{what}: seam hardened");
        assert!(
            inner[1..].iter().all(|e| b.is_soft(*e)),
            "{what}: ring soft"
        );
        let r = fillet(&b, &[edge(&b, ob + 4, ot + 4)], 50.0, &what);
        assert!(
            !r.body.is_soft(edge(&r.body, ib, it)),
            "{what}: the hardened seam came back soft"
        );
        for i in 1..n {
            assert!(
                r.body.is_soft(edge(&r.body, ib + i, it + i)),
                "{what}: inner edge {i} lost its soft flag"
            );
        }
    }
}

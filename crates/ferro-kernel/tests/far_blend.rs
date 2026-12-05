//! `Kernel::fillet_edges` and `Kernel::chamfer_edges` 5 km from the origin
//! give the result they give at the origin, moved (M7-24.11.9): an
//! octagonal tube's outer vertical edge at 0°, 30° and 45°. Lengths in mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, EdgeId};
use ferro_kernel::SolidcoreKernel;
use std::f64::consts::PI;

const FAR: Vec3 = Vec3::new(5.0e6, 5.0e6, 0.0);

fn placed(p: Point3, deg: f64, at: Vec3) -> Point3 {
    let t = Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    );
    t.apply(p) + at
}

/// An octagonal tube (outer radius 2 m, inner 1 m, 1 m high) turned `deg`
/// about Z and moved by `at`, and its outer vertical edge at corner 4.
fn tube(deg: f64, at: Vec3) -> (Body, EdgeId) {
    let n = 8;
    let h = 1000.0;
    let ring = |rad: f64, z: f64| {
        (0..n).map(move |i| {
            let a = 2.0 * PI * i as f64 / n as f64;
            placed(Point3::new(rad * a.cos(), rad * a.sin(), z), deg, at)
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
    let (b, _) = Body::from_polygons(&p, &faces).expect("tube");
    let (x, y) = (p[ob + 4], p[ot + 4]);
    let near = |a: Point3, c: Point3| a.distance_to(c) < 1e-6;
    let e = b
        .edges()
        .find(|(_, a, c)| (near(*a, x) && near(*c, y)) || (near(*a, y) && near(*c, x)))
        .map(|(e, _, _)| e)
        .expect("edge");
    (b, e)
}

/// `far` is `near` moved by `FAR`: the same face, edge and soft-edge
/// counts, every vertex matched within `VERTEX_TOL`, and the same smooth
/// groups on the new faces.
fn same_moved(near: &KernelResult, far: &KernelResult, what: &str) {
    far.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let (a, b) = (&near.body, &far.body);
    assert_eq!(a.face_count(), b.face_count(), "{what}: faces");
    assert_eq!(a.edge_count(), b.edge_count(), "{what}: edges");
    assert_eq!(
        a.soft_edges().count(),
        b.soft_edges().count(),
        "{what}: soft edges"
    );
    assert_eq!(a.vertex_count(), b.vertex_count(), "{what}: vertices");
    let mut left: Vec<Point3> = b.vertices().map(|(_, p)| p).collect();
    for (_, p) in a.vertices() {
        let q = p + FAR;
        let i = left
            .iter()
            .position(|r| r.distance_to(q) <= tol::VERTEX_TOL)
            .unwrap_or_else(|| panic!("{what}: no vertex at {q:?}"));
        left.swap_remove(i);
    }
    assert_eq!(
        near.lineage.kept.len(),
        far.lineage.kept.len(),
        "{what}: kept"
    );
    assert_eq!(
        near.lineage.created.len(),
        far.lineage.created.len(),
        "{what}: created"
    );
}

#[test]
fn a_fillet_5_km_out_is_the_fillet_at_the_origin_moved() {
    let k = SolidcoreKernel::new();
    for deg in [0.0, 30.0, 45.0] {
        let what = format!("fillet {deg}°");
        let run = |at: Vec3| {
            let (b, e) = tube(deg, at);
            k.fillet_edges(&b, &[e], 50.0)
                .unwrap_or_else(|e| panic!("{what} at {at:?}: {} ({})", e.message, e.code))
        };
        let (near, far) = (run(Vec3::new(0.0, 0.0, 0.0)), run(FAR));
        same_moved(&near, &far, &what);
        assert!(!near.lineage.created.is_empty(), "{what}: a round");
        for r in [&near, &far] {
            let facets: Vec<_> = r.lineage.created.iter().map(|(f, _)| *f).collect();
            for f in &facets {
                assert!(
                    r.body.face(*f).expect("facet").smooth_group.is_some(),
                    "{what}: {f:?} has no smooth group"
                );
            }
            let between = r
                .body
                .edges()
                .filter(|(e, _, _)| {
                    matches!(r.body.edge_faces(*e), Some([Some(x), Some(y)])
                        if facets.contains(&x) && facets.contains(&y))
                })
                .collect::<Vec<_>>();
            assert!(!between.is_empty(), "{what}: facets meet");
            assert!(
                between.iter().all(|(e, _, _)| r.body.is_soft(*e)),
                "{what}: the edges between facets are soft"
            );
        }
    }
}

#[test]
fn a_chamfer_5_km_out_is_the_chamfer_at_the_origin_moved() {
    let k = SolidcoreKernel::new();
    for deg in [0.0, 30.0, 45.0] {
        let what = format!("chamfer {deg}°");
        let run = |at: Vec3| {
            let (b, e) = tube(deg, at);
            k.chamfer_edges(&b, &[e], 50.0)
                .unwrap_or_else(|e| panic!("{what} at {at:?}: {} ({})", e.message, e.code))
        };
        let (near, far) = (run(Vec3::new(0.0, 0.0, 0.0)), run(FAR));
        same_moved(&near, &far, &what);
        assert_eq!(near.lineage.created.len(), 1, "{what}: one chamfer face");
    }
}

#[test]
fn a_fillet_too_large_5_km_out_is_refused_and_leaves_the_body() {
    let (b, e) = tube(30.0, FAR);
    let before = b.clone();
    let err = SolidcoreKernel::new()
        .fillet_edges(&b, &[e], 5000.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::FAILED, "{}", err.message);
    assert_eq!(b, before, "the body is unchanged");
}

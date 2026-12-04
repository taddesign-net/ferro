//! `Kernel::chamfer_edges` through `SolidcoreKernel` (M7-24.11.4): planar
//! chamfers with exact volumes, cut-back faces keeping their ids and the
//! chamfer faces new, at 0°, 30°, 45° and 5 km from the origin. Lengths in
//! mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, EdgeId, FaceId};
use ferro_kernel::SolidcoreKernel;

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

fn chamfer(b: &Body, edges: &[EdgeId], d: f64, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .chamfer_edges(b, edges, d)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// `r` is a valid solid of `volume` mm³ (within `rel`) with `faces` faces,
/// every face of the cube kept and the others new without a source.
fn check(r: &KernelResult, ids: &[FaceId], volume: f64, rel: f64, faces: usize, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < rel,
        "{what}: volume {v}, expected {volume}"
    );
    assert_eq!(r.body.face_count(), faces, "{what}: faces");
    let mut kept = r.lineage.kept.clone();
    kept.sort();
    let mut all = ids.to_vec();
    all.sort();
    assert_eq!(kept, all, "{what}: every face keeps its id");
    assert_eq!(r.lineage.created.len(), faces - ids.len(), "{what}: new");
    for (f, from) in &r.lineage.created {
        assert_eq!(*from, None, "{what}: a chamfer face has no source");
        assert!(r.faces[f].is_empty(), "{what}: {f:?} has sources");
    }
}

#[test]
fn one_edge_chamfers_into_one_new_face() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
        let r = chamfer(&b, &[e], 100.0, &what);
        check(&r, &ids, 1e9 - 0.5 * 100.0 * 100.0 * 1000.0, 1e-9, 7, &what);
    }
}

#[test]
fn the_top_edges_chamfer_with_mitred_corners() {
    // The top 100 mm becomes a frustum from the 1 m square to an 800 mm one.
    let (a1, a2, h): (f64, f64, f64) = (1e6, 800.0 * 800.0, 100.0);
    let frustum = h / 3.0 * (a1 + a2 + (a1 * a2).sqrt());
    let volume = 1e9 - (a1 * h - frustum);
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let r = chamfer(&b, &top_edges(&b, pl), 100.0, &what);
        check(&r, &ids, volume, 1e-9, 10, &what);
    }
}

#[test]
fn chamfer_edges_refuses_bad_input() {
    let pl = (0.0, [0.0; 3]);
    let (b, _) = cube(pl);
    let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
    let k = SolidcoreKernel::new();
    let code = |edges: &[EdgeId], d: f64| match k.chamfer_edges(&b, edges, d) {
        Ok(_) => "ok",
        Err(e) => e.code,
    };
    assert_eq!(code(&[], 100.0), KernelError::FAILED, "no edges");
    for d in [0.0, -10.0, f64::NAN, f64::INFINITY] {
        assert_eq!(code(&[e], d), KernelError::FAILED, "distance {d}");
    }
    // As wide as the faces or wider: a face would go (solidcore would cut
    // by the chamfer plane instead).
    for d in [1000.0, 1500.0] {
        assert_eq!(code(&[e], d), KernelError::FAILED, "too wide {d}");
    }
    // An edge the cube does not have (one the chamfer made).
    let r = chamfer(&b, &[e], 100.0, "made");
    let new = r
        .body
        .edges()
        .map(|(id, _, _)| id)
        .find(|id| b.edge_vertices(*id).is_none())
        .expect("a new edge");
    assert_eq!(code(&[new], 100.0), KernelError::FAILED, "foreign edge");
    // An edge named twice is chamfered once.
    let twice = chamfer(&b, &[e, e], 100.0, "twice");
    assert_eq!(twice, r);
}

#[test]
fn chamfer_edges_at_tolerance_edges() {
    // 0.02 mm (twice VERTEX_TOL) is a real chamfer face; 0.004 mm is below
    // VERTEX_TOL and refused rather than left as a sliver.
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let e = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 1000.0, 1000.0], pl);
        let r = chamfer(&b, &[e], 0.02, &what);
        check(&r, &ids, 1e9 - 0.5 * 0.02 * 0.02 * 1000.0, 1e-9, 7, &what);
        let err = SolidcoreKernel::new()
            .chamfer_edges(&b, &[e], 0.004)
            .unwrap_err();
        assert_eq!(err.code, KernelError::FAILED, "{what}: {}", err.message);
    }
}

#[test]
fn chamfer_edges_refuses_an_open_body() {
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
        .chamfer_edges(&sheet, &[e], 10.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
}

#[test]
fn chamfer_edges_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (b, _) = cube(pl);
    let edges = top_edges(&b, pl);
    assert_eq!(
        chamfer(&b, &edges, 100.0, "1"),
        chamfer(&b, &edges, 100.0, "2")
    );
}

#[test]
fn chamfer_edges_refuses_a_warped_face() {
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
        .chamfer_edges(&w, &[e], 100.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
    assert!(err.message.contains("not planar"), "{}", err.message);
}

//! `Kernel::thicken_faces` through `SolidcoreKernel` (M7-24.11.6): faces
//! moved along their normals as one joined set, exact volumes, every face
//! keeping its id, at 0°, 30°, 45° and 5 km from the origin. Lengths in mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, FaceId};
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

/// The cube's faces as `from_polygons` gives them.
const BOTTOM: usize = 0;
const TOP: usize = 1;
const EAST: usize = 3;

fn thicken(b: &Body, faces: &[FaceId], d: f64, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .thicken_faces(b, faces, d)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// `r` is a valid six-faced solid of `volume` mm³, every face of the cube
/// keeping its id and nothing new.
fn check(r: &KernelResult, ids: &[FaceId], volume: f64, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < 1e-9,
        "{what}: volume {v}, expected {volume}"
    );
    assert_eq!(r.body.face_count(), 6, "{what}: faces");
    let mut kept = r.lineage.kept.clone();
    kept.sort();
    let mut all = ids.to_vec();
    all.sort();
    assert_eq!(kept, all, "{what}: every face keeps its id");
    assert!(r.lineage.created.is_empty(), "{what}: nothing new");
    assert!(r.lineage.deleted.is_empty(), "{what}: nothing deleted");
}

#[test]
fn one_face_moves_out_and_in() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let up = thicken(&b, &[ids[TOP]], 100.0, &what);
        check(&up, &ids, 1.1e9, &format!("out {what}"));
        let down = thicken(&b, &[ids[TOP]], -100.0, &what);
        check(&down, &ids, 0.9e9, &format!("in {what}"));
        // The top stays flat and moves as a whole: 100 mm over the bottom's
        // plane plus the cube.
        let bottom = b.face(ids[BOTTOM]).expect("bottom").surface;
        let top = up.body.face_points(ids[TOP]).expect("top");
        let ferro_core::geom::Surface::Plane(pl0) = bottom else {
            panic!("{what}: a flat bottom")
        };
        for p in top {
            let d = pl0.signed_distance_to(p).abs();
            assert!((d - 1100.0).abs() < 1e-6, "{what}: {p:?} at {d}");
        }
    }
}

#[test]
fn joined_faces_move_together() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        let r = thicken(&b, &[ids[TOP], ids[EAST]], 100.0, &what);
        check(
            &r,
            &ids,
            1100.0 * 1000.0 * 1100.0,
            &format!("top+east {what}"),
        );
        let r = thicken(&b, &ids, 100.0, &what);
        check(&r, &ids, 1200.0f64.powi(3), &format!("all out {what}"));
        let r = thicken(&b, &ids, -100.0, &what);
        check(&r, &ids, 800.0f64.powi(3), &format!("all in {what}"));
    }
}

#[test]
fn thicken_faces_refuses_bad_input() {
    let pl = (0.0, [0.0; 3]);
    let (b, ids) = cube(pl);
    let k = SolidcoreKernel::new();
    let code = |faces: &[FaceId], d: f64| match k.thicken_faces(&b, faces, d) {
        Ok(_) => "ok",
        Err(e) => e.code,
    };
    assert_eq!(code(&[], 100.0), KernelError::FAILED, "no faces");
    for d in [
        0.0,
        0.004,
        -0.004,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(code(&[ids[TOP]], d), KernelError::FAILED, "distance {d}");
    }
    // In past the material behind: the top through the bottom.
    for d in [-1000.0, -1500.0] {
        assert_eq!(code(&[ids[TOP]], d), KernelError::FAILED, "too far in {d}");
    }
    assert_eq!(
        code(&[FaceId(9999)], 100.0),
        KernelError::FAILED,
        "foreign face"
    );
    // A face named twice moves once.
    assert_eq!(
        thicken(&b, &[ids[TOP], ids[TOP]], 100.0, "twice"),
        thicken(&b, &[ids[TOP]], 100.0, "once")
    );
}

#[test]
fn thicken_faces_at_tolerance_edges() {
    // 0.02 mm (twice VERTEX_TOL) either way is a real move; 0.004 mm is
    // below VERTEX_TOL and refused (bad input test).
    for pl in places() {
        let what = format!("{pl:?}");
        let (b, ids) = cube(pl);
        for d in [0.02, -0.02] {
            let r = thicken(&b, &[ids[TOP]], d, &what);
            check(&r, &ids, 1e9 + d * 1e6, &format!("{d} {what}"));
        }
    }
}

#[test]
fn thicken_faces_refuses_an_open_body() {
    let (sheet, sf) = Body::from_polygons(
        &[
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(100.0, 0.0, 0.0),
            Point3::new(100.0, 100.0, 0.0),
        ],
        &[vec![0, 1, 2]],
    )
    .expect("sheet");
    let f = sf[0];
    let err = SolidcoreKernel::new()
        .thicken_faces(&sheet, &[f], 10.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
}

#[test]
fn thicken_faces_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (b, ids) = cube(pl);
    assert_eq!(
        thicken(&b, &ids[..2], 100.0, "1"),
        thicken(&b, &ids[..2], 100.0, "2")
    );
}

#[test]
fn thicken_faces_refuses_a_warped_face() {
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
    let (w, wf) = Body::from_polygons(&p, &faces).expect("warped box");
    let _ = pl;
    let f = wf[0];
    let err = SolidcoreKernel::new()
        .thicken_faces(&w, &[f], 100.0)
        .unwrap_err();
    assert_eq!(err.code, KernelError::NOT_SOLID, "{}", err.message);
    assert!(err.message.contains("not planar"), "{}", err.message);
}

#[test]
fn the_origin_shift_leaves_untouched_vertices_bit_identical() {
    // The offset runs on a copy moved by whole metres; moving back must not
    // nudge the vertices the move does not touch (the bottom's, here), even
    // at odd fractions 5 km out and for a body across zero.
    let boxes: [(f64, [f64; 3], [f64; 3]); 3] = [
        (
            30.0,
            [5_000_123.456_789, 4_999_876.123_457, 12.345_678],
            [1234.567, 987.654_321, 1111.111],
        ),
        (
            45.0,
            [-4_999_999.987_654, 5_000_000.012_345, -0.333_333],
            [1000.001, 999.999, 1000.0007],
        ),
        (
            0.0,
            [-4500.25, -4500.75, -4500.125],
            [9000.5, 9000.25, 9000.125],
        ),
    ];
    for (deg, at, size) in boxes {
        let [sx, sy, sz] = size;
        let p: Vec<Point3> = [
            [0.0, 0.0, 0.0],
            [sx, 0.0, 0.0],
            [sx, sy, 0.0],
            [0.0, sy, 0.0],
            [0.0, 0.0, sz],
            [sx, 0.0, sz],
            [sx, sy, sz],
            [0.0, sy, sz],
        ]
        .iter()
        .map(|c| placed(Point3::new(c[0], c[1], c[2]), (deg, at)))
        .collect();
        let faces = vec![
            vec![0, 3, 2, 1],
            vec![4, 5, 6, 7],
            vec![0, 1, 5, 4],
            vec![1, 2, 6, 5],
            vec![2, 3, 7, 6],
            vec![3, 0, 4, 7],
        ];
        let (b, ids) = Body::from_polygons(&p, &faces).expect("box");
        let what = format!("{deg}° at {at:?}");
        let r = thicken(&b, &[ids[TOP]], 100.0, &what);
        let bits = |q: Point3| [q.x.to_bits(), q.y.to_bits(), q.z.to_bits()];
        let out: Vec<[u64; 3]> = r.body.vertices().map(|(_, q)| bits(q)).collect();
        for q in &p[..4] {
            assert!(out.contains(&bits(*q)), "{what}: {q:?} moved");
        }
    }
}

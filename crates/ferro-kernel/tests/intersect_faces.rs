//! `Kernel::intersect_faces` through `SolidcoreKernel` (M7-24.11.3): the
//! lines where two solids' faces cross imprinted on both, no volume change,
//! each result in its operand's id space, at 0°, 30°, 45° and 5 km from the
//! origin. Lengths in mm.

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

/// Axis-aligned box from `lo` to `hi`, turned `deg` about Z, moved to `at`;
/// with its face ids.
fn cuboid(lo: [f64; 3], hi: [f64; 3], (deg, at): Place) -> (Body, Vec<FaceId>) {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let p = [
        Point3::new(x0, y0, z0),
        Point3::new(x1, y0, z0),
        Point3::new(x1, y1, z0),
        Point3::new(x0, y1, z0),
        Point3::new(x0, y0, z1),
        Point3::new(x1, y0, z1),
        Point3::new(x1, y1, z1),
        Point3::new(x0, y1, z1),
    ];
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    let (mut b, ids) = Body::from_polygons(&p, &faces).expect("box");
    b.transform(&Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    ));
    b.transform(&Transform::translation(Vec3::new(at[0], at[1], at[2])));
    (b, ids)
}

fn intersect(a: &Body, b: &Body, what: &str) -> [KernelResult; 2] {
    SolidcoreKernel::new()
        .intersect_faces(a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// `r` is a valid solid with `src`'s volume and `faces` faces, every face
/// of `src` kept, and the new faces not from elsewhere.
fn check(r: &KernelResult, src: &Body, ids: &[FaceId], faces: usize, what: &str) {
    check_within(r, src, ids, faces, 1e-9, what);
}

/// As [`check`], with the volume within `rel` of `src`'s.
fn check_within(r: &KernelResult, src: &Body, ids: &[FaceId], faces: usize, rel: f64, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let (v, v0) = (r.body.volume(), src.volume());
    assert!(
        ((v - v0) / v0).abs() < rel,
        "{what}: volume {v}, expected {v0}"
    );
    assert_eq!(r.body.face_count(), faces, "{what}: faces");
    let mut kept = r.lineage.kept.clone();
    kept.sort();
    let mut all = ids.to_vec();
    all.sort();
    assert_eq!(kept, all, "{what}: every face keeps its id");
    assert!(r.lineage.deleted.is_empty(), "{what}: nothing deleted");
}

#[test]
fn a_box_through_a_face_imprints_both() {
    // b pokes through a's east face: a's east face gets b's section (a
    // rectangle inside a ring), b's four long faces are cut where they
    // pass a's east face.
    for pl in places() {
        let what = format!("{pl:?}");
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        let (b, fb) = cuboid([500.0, 250.0, 250.0], [1500.0, 750.0, 750.0], pl);
        let [ra, rb] = intersect(&a, &b, &what);
        check(&ra, &a, &fa, 7, &format!("a {what}"));
        check(&rb, &b, &fb, 10, &format!("b {what}"));
    }
}

#[test]
fn crossing_bars_imprint_a_loop_on_each() {
    // Two bars crossing in a plus, b thinner in z: b passes through a's two
    // y faces (each gets b's section, a rectangle inside a ring); b's four
    // long faces are cut twice where they pass a (three pieces each).
    for pl in places() {
        let what = format!("{pl:?}");
        let (a, fa) = cuboid([-1000.0, -100.0, -100.0], [1000.0, 100.0, 100.0], pl);
        let (b, fb) = cuboid([-100.0, -1000.0, -50.0], [100.0, 1000.0, 50.0], pl);
        let [ra, rb] = intersect(&a, &b, &what);
        check(&ra, &a, &fa, 6 + 2, &format!("a {what}"));
        check(&rb, &b, &fb, 6 + 4 * 2, &format!("b {what}"));
    }
}

#[test]
fn apart_and_equal_boxes_come_back_unchanged() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        let (apart, fp) = cuboid([2000.0, 0.0, 0.0], [3000.0, 1000.0, 1000.0], pl);
        let [ra, rb] = intersect(&a, &apart, &format!("apart {what}"));
        check(&ra, &a, &fa, 6, &format!("apart a {what}"));
        check(&rb, &apart, &fp, 6, &format!("apart b {what}"));
        let (same, fs) = cuboid([0.0; 3], [1000.0; 3], pl);
        let [ra, rb] = intersect(&a, &same, &format!("equal {what}"));
        check(&ra, &a, &fa, 6, &format!("equal a {what}"));
        check(&rb, &same, &fs, 6, &format!("equal b {what}"));
    }
}

#[test]
fn intersect_faces_at_tolerance_edges() {
    // b's west face 0.004 mm either side of a's east face is flush with it
    // (snapped, D-06): the boxes only touch, and the outline of the contact
    // is imprinted on a's east face (b's west face is that outline already).
    // 0.02 mm of overlap is a real crossing: b's long faces are cut too.
    for pl in places() {
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        for dx in [0.004, -0.004] {
            let what = format!("flush {dx} {pl:?}");
            let (b, fb) = cuboid([1000.0 + dx, 250.0, 250.0], [2000.0, 750.0, 750.0], pl);
            let [ra, rb] = intersect(&a, &b, &what);
            check(&ra, &a, &fa, 7, &format!("a {what}"));
            // b comes back snapped flush: its volume moves by the slab.
            check_within(&rb, &b, &fb, 6, 1e-5, &format!("b {what}"));
        }
        let what = format!("overlap 0.02 {pl:?}");
        let (b, fb) = cuboid([999.98, 250.0, 250.0], [2000.0, 750.0, 750.0], pl);
        let [ra, rb] = intersect(&a, &b, &what);
        check(&ra, &a, &fa, 7, &format!("a {what}"));
        check(&rb, &b, &fb, 10, &format!("b {what}"));
    }
}

#[test]
fn intersect_faces_refuses_an_open_operand() {
    let (a, _) = cuboid([0.0; 3], [1000.0; 3], (0.0, [0.0; 3]));
    let (sheet, _) = Body::from_polygons(
        &[
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(100.0, 0.0, 0.0),
            Point3::new(100.0, 100.0, 0.0),
        ],
        &[vec![0, 1, 2]],
    )
    .expect("sheet");
    let k = SolidcoreKernel::new();
    for (x, y) in [(&a, &sheet), (&sheet, &a)] {
        let e = k.intersect_faces(x, y).unwrap_err();
        assert_eq!(e.code, KernelError::NOT_SOLID, "{}", e.message);
    }
}

#[test]
fn intersect_faces_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (a, _) = cuboid([0.0; 3], [1000.0; 3], pl);
    let (b, _) = cuboid([500.0, 250.0, 250.0], [1500.0, 750.0, 750.0], pl);
    assert_eq!(intersect(&a, &b, "1"), intersect(&a, &b, "2"));
}

/// A 1 m box with one top corner raised 50 mm: its top is one warped
/// face. Ferro bodies are planar faceted (a curved surface is carried as flat
/// facets), so a warped face fails `validate_solid`: `not_solid`.
fn warped() -> Body {
    let mut p: Vec<Point3> = [
        [0.0, 0.0, 0.0],
        [1000.0, 0.0, 0.0],
        [1000.0, 1000.0, 0.0],
        [0.0, 1000.0, 0.0],
        [0.0, 0.0, 1000.0],
        [1000.0, 0.0, 1000.0],
        [1000.0, 1000.0, 1000.0],
        [0.0, 1000.0, 1000.0],
    ]
    .iter()
    .map(|c| Point3::new(c[0], c[1], c[2]))
    .collect();
    p[6] = Point3::new(1000.0, 1000.0, 1050.0);
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    Body::from_polygons(&p, &faces).expect("warped box").0
}

#[test]
fn intersect_faces_refuses_a_warped_face() {
    let (a, _) = cuboid(
        [500.0, 250.0, 250.0],
        [1500.0, 750.0, 750.0],
        (0.0, [0.0; 3]),
    );
    let w = warped();
    let k = SolidcoreKernel::new();
    for (x, y) in [(&a, &w), (&w, &a)] {
        let e = k.intersect_faces(x, y).unwrap_err();
        assert_eq!(e.code, KernelError::NOT_SOLID, "{}", e.message);
        assert!(e.message.contains("not planar"), "{}", e.message);
    }
}

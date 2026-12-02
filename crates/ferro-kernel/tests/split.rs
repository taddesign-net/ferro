//! `Kernel::split` through `SolidcoreKernel` (M7-24.11.2): the pieces
//! `[a − b, a ∩ b, b − a]` with exact volumes and each piece's ids in its
//! source's id space, at 0°, 30°, 45° and 5 km from the origin; operands
//! with an inner void too (M7-24.11.8). Lengths in mm.

use ferro_core::algo::{shell_nesting, BooleanOp, FaceSource, Kernel, KernelError, KernelResult};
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

fn split(a: &Body, b: &Body, what: &str) -> [Option<KernelResult>; 3] {
    SolidcoreKernel::new()
        .split(a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// `r` is a valid solid of `volume` mm³ whose kept faces are faces of `src`.
fn check(r: &Option<KernelResult>, volume: f64, src: &[FaceId], what: &str) {
    check_within(r, volume, 1e-9, src, what);
}

/// As [`check`], with the volume within `rel` of `volume`.
fn check_within(r: &Option<KernelResult>, volume: f64, rel: f64, src: &[FaceId], what: &str) {
    let r = r
        .as_ref()
        .unwrap_or_else(|| panic!("{what}: piece missing"));
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < rel,
        "{what}: volume {v}, expected {volume}"
    );
    assert!(!r.lineage.kept.is_empty(), "{what}: no ids kept");
    for f in &r.lineage.kept {
        assert!(src.contains(f), "{what}: {f:?} not from its source");
        assert!(r.body.face(*f).is_ok(), "{what}: kept {f:?} in the body");
    }
}

#[test]
fn overlapping_boxes_split_into_three_pieces() {
    for pl in places() {
        let what = format!("overlap {pl:?}");
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        let (b, fb) = cuboid([600.0, 0.0, 0.0], [1600.0, 1000.0, 1000.0], pl);
        let [p0, p1, p2] = split(&a, &b, &what);
        check(&p0, 6e8, &fa, &format!("{what} a−b"));
        check(&p1, 4e8, &fa, &format!("{what} a∩b"));
        check(&p2, 6e8, &fb, &format!("{what} b−a"));
        // b − a is in b's id space: b's east face is a face of b, kept.
        let r = p2.as_ref().expect("b−a");
        assert!(r.lineage.kept.contains(&fb[3]), "{what}");
        assert_eq!(r.faces[&fb[3]], vec![FaceSource::FromA(fb[3])], "{what}");
    }
}

#[test]
fn apart_boxes_have_no_common_piece() {
    for pl in places() {
        let what = format!("apart {pl:?}");
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        let (b, fb) = cuboid([3000.0; 3], [4000.0; 3], pl);
        let [p0, p1, p2] = split(&a, &b, &what);
        check(&p0, 1e9, &fa, &what);
        assert!(p1.is_none(), "{what}");
        check(&p2, 1e9, &fb, &what);
    }
}

#[test]
fn a_box_inside_leaves_a_void_and_no_outside_piece() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
    let (b, fb) = cuboid([400.0; 3], [600.0; 3], pl);
    let [p0, p1, p2] = split(&a, &b, "inside");
    check(&p0, 1e9 - 8e6, &fa, "inside a−b");
    // a ∩ b is b's shape, all its faces new from b in a's id space.
    let r = p1.as_ref().expect("a∩b");
    assert!((r.body.volume() - 8e6).abs() < 1e-3, "inside a∩b");
    assert!(r.lineage.kept.is_empty() && r.lineage.created.len() == 6);
    assert!(p2.is_none(), "inside: nothing of b is outside a");
    let _ = fb;
}

#[test]
fn equal_boxes_are_one_common_piece() {
    let pl = (45.0, [0.0; 3]);
    let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
    let (b, _) = cuboid([0.0; 3], [1000.0; 3], pl);
    let [p0, p1, p2] = split(&a, &b, "equal");
    assert!(p0.is_none() && p2.is_none());
    check(&p1, 1e9, &fa, "equal a∩b");
}

#[test]
fn split_at_tolerance_edges() {
    // b's west face 0.001 mm and 0.004 mm off a's east face is flush with
    // it: no common piece. 0.02 mm of overlap is a thin real piece.
    for pl in places() {
        for dx in [0.001, 0.004, -0.001] {
            let what = format!("flush {dx} {pl:?}");
            let (a, _) = cuboid([0.0; 3], [1000.0; 3], pl);
            let (b, _) = cuboid([1000.0 + dx, 0.0, 0.0], [2000.0, 1000.0, 1000.0], pl);
            let [p0, p1, p2] = split(&a, &b, &what);
            assert!(p0.is_some() && p2.is_some(), "{what}");
            assert!(p1.is_none(), "{what}: common piece within VERTEX_TOL");
        }
        let what = format!("overlap 0.02 {pl:?}");
        let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
        let (b, _) = cuboid([999.98, 0.0, 0.0], [2000.0, 1000.0, 1000.0], pl);
        let [_, p1, _] = split(&a, &b, &what);
        // 5 km out, a 0.02 mm slab carries the coordinates' rounding.
        check_within(&p1, 0.02 * 1e6, 1e-6, &fa, &what);
    }
}

#[test]
fn split_passes_on_boolean_errors() {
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
        let e = k.split(x, y).unwrap_err();
        assert_eq!(e.code, KernelError::NOT_SOLID);
    }
}

#[test]
fn boxes_touching_along_an_edge_split_into_themselves() {
    // Only their union is non-manifold; split takes no union.
    let pl = (0.0, [0.0; 3]);
    let (a, fa) = cuboid([0.0; 3], [1000.0; 3], pl);
    let (b, fb) = cuboid([1000.0, 1000.0, 0.0], [2000.0, 2000.0, 1000.0], pl);
    let [p0, p1, p2] = split(&a, &b, "edge");
    check(&p0, 1e9, &fa, "edge a−b");
    assert!(p1.is_none(), "edge: no common piece");
    check(&p2, 1e9, &fb, "edge b−a");
}

#[test]
fn split_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (a, _) = cuboid([0.0; 3], [1000.0; 3], pl);
    let (b, _) = cuboid([600.0, 300.0, 200.0], [1600.0, 1300.0, 1200.0], pl);
    assert_eq!(split(&a, &b, "1"), split(&a, &b, "2"));
}

/// The 3 m box with a 1 m void at its centre (26 m³), with its face ids
/// (the void's included).
fn hollow(pl: Place) -> (Body, Vec<FaceId>) {
    let (outer, _) = cuboid([0.0; 3], [3000.0; 3], pl);
    let (inner, _) = cuboid([1000.0; 3], [2000.0; 3], pl);
    let h = SolidcoreKernel::new()
        .boolean(BooleanOp::Difference, &outer, &inner)
        .expect("hollow")
        .body;
    let ids = h.face_ids().collect();
    (h, ids)
}

fn voids(r: &Option<KernelResult>) -> usize {
    r.as_ref().map_or(0, |r| {
        shell_nesting(&r.body)
            .iter()
            .filter(|n| n.volume < 0.0)
            .count()
    })
}

#[test]
fn a_hollow_operand_splits_with_its_void() {
    for pl in places() {
        let (h, fh) = hollow(pl);
        // Clear of the void: it stays in a − b.
        let what = format!("hollow side {pl:?}");
        let (b, fb) = cuboid([2500.0, 0.0, 0.0], [4000.0, 3000.0, 3000.0], pl);
        let [p0, p1, p2] = split(&h, &b, &what);
        check(&p0, 21.5e9, &fh, &format!("{what} a−b"));
        check(&p1, 4.5e9, &fh, &format!("{what} a∩b"));
        check(&p2, 9.0e9, &fb, &format!("{what} b−a"));
        assert_eq!([voids(&p0), voids(&p1), voids(&p2)], [1, 0, 0], "{what}");
        // Through the void: it opens, and the part of it inside b is a
        // separate solid of b − a.
        let what = format!("hollow through {pl:?}");
        let (b, fb) = cuboid([1500.0, 0.0, 0.0], [4500.0, 3000.0, 3000.0], pl);
        let [p0, p1, p2] = split(&h, &b, &what);
        check(&p0, 13.0e9, &fh, &format!("{what} a−b"));
        check(&p1, 13.0e9, &fh, &format!("{what} a∩b"));
        check(&p2, 14.0e9, &fb, &format!("{what} b−a"));
        assert_eq!([voids(&p0), voids(&p1), voids(&p2)], [0, 0, 0], "{what}");
        let shells = p2.as_ref().map_or(0, |r| shell_nesting(&r.body).len());
        assert_eq!(shells, 2, "{what}: b − a is two solids");
        // The hollow box as b.
        let what = format!("hollow as b {pl:?}");
        let (a, fa) = cuboid([2500.0, 0.0, 0.0], [4000.0, 3000.0, 3000.0], pl);
        let [p0, p1, p2] = split(&a, &h, &what);
        check(&p0, 9.0e9, &fa, &format!("{what} a−b"));
        check(&p1, 4.5e9, &fa, &format!("{what} a∩b"));
        check(&p2, 21.5e9, &fh, &format!("{what} b−a"));
        assert_eq!(voids(&p2), 1, "{what}");
    }
}

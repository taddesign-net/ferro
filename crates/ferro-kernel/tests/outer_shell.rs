//! `Kernel::outer_shell` through `SolidcoreKernel` (M7-24.11.1): a union
//! that closes a void keeps only the outer shell, at 0°, 30°, 45° and 5 km
//! from the origin, with `a`'s ids. Lengths in mm.

use ferro_core::algo::{BooleanOp, Kernel, KernelError, KernelResult};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, FaceId};
use ferro_kernel::SolidcoreKernel;

/// 0°, 30°, 45°, and each of them 5 km from the origin.
fn places() -> Vec<(f64, [f64; 3])> {
    [[0.0; 3], [5.0e6, 5.0e6, 0.0]]
        .into_iter()
        .flat_map(|at| [0.0, 30.0, 45.0].map(|d| (d, at)))
        .collect()
}

/// Axis-aligned box from `lo` to `hi`, turned `deg` about Z, moved to `at`.
fn cuboid(lo: [f64; 3], hi: [f64; 3], (deg, at): (f64, [f64; 3])) -> Body {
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
    let (mut b, _) = Body::from_polygons(&p, &faces).expect("box");
    b.transform(&Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    ));
    b.transform(&Transform::translation(Vec3::new(at[0], at[1], at[2])));
    b
}

/// A 1 m cube with an open pocket from the top, 800 × 800 × 900 mm.
fn cup(pl: (f64, [f64; 3])) -> Body {
    let k = SolidcoreKernel::new();
    let a = cuboid([0.0; 3], [1000.0; 3], pl);
    let pocket = cuboid([100.0; 3], [900.0, 900.0, 1100.0], pl);
    k.boolean(BooleanOp::Difference, &a, &pocket)
        .expect("cup")
        .body
}

fn ok(a: &Body, b: &Body, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .outer_shell(a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

fn check(r: &KernelResult, volume: f64, faces: usize, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid result: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < 1e-9,
        "{what}: volume {v}, expected {volume}"
    );
    assert_eq!(r.body.face_count(), faces, "{what}: face count");
    assert_eq!(r.faces.len(), faces, "{what}: every face has sources");
    for f in &r.lineage.kept {
        assert!(r.body.face(*f).is_ok(), "{what}: kept {f:?} is in the body");
    }
}

#[test]
fn a_lid_on_a_cup_closes_a_void_that_outer_shell_drops() {
    for pl in places() {
        let what = format!("lid {pl:?}");
        let a = cup(pl);
        let lid = cuboid([0.0, 0.0, 1000.0], [1000.0, 1000.0, 1100.0], pl);
        let union = SolidcoreKernel::new()
            .boolean(BooleanOp::Union, &a, &lid)
            .expect("union");
        assert!(union.body.face_count() > 6, "{what}: the union has a void");
        let r = ok(&a, &lid, &what);
        check(&r, 1.1e9, 6, &what);
        // The cup's bottom and its four sides keep their ids; the pocket's
        // faces are gone with the void.
        let a_ids: Vec<FaceId> = a.face_ids().collect();
        assert_eq!(r.lineage.kept.len(), 5, "{what}");
        assert!(r.lineage.kept.iter().all(|f| a_ids.contains(f)), "{what}");
        assert!(r.body.face_ids().all(|f| !r.lineage.deleted.contains(&f)));
        assert_eq!(r.lineage.kept.len() + r.lineage.deleted.len(), a_ids.len());
    }
}

#[test]
fn outer_shell_without_a_void_is_the_union() {
    for pl in places() {
        let what = format!("no void {pl:?}");
        let a = cuboid([0.0; 3], [1000.0; 3], pl);
        for b in [
            cuboid([500.0, 0.0, 0.0], [1500.0, 1000.0, 1000.0], pl),
            cuboid([3000.0; 3], [4000.0; 3], pl),
        ] {
            let k = SolidcoreKernel::new();
            let u = k.boolean(BooleanOp::Union, &a, &b).expect("union");
            assert_eq!(ok(&a, &b, &what), u, "{what}");
        }
    }
}

#[test]
fn a_solid_in_an_open_pocket_stays() {
    // Not enclosed: the pocket is open at the top.
    let pl = (30.0, [0.0; 3]);
    let a = cup(pl);
    let b = cuboid([300.0; 3], [700.0; 3], pl);
    let r = ok(&a, &b, "open pocket");
    check(&r, 1e9 - 800.0 * 800.0 * 900.0 + 6.4e7, 17, "open pocket");
}

#[test]
fn a_lid_within_tolerance_still_closes_the_void() {
    // 0.004 mm above the cup snaps flush; 0.02 mm leaves a gap: two shells.
    for (dz, faces) in [(0.004, 6), (0.02, 17)] {
        let pl = (45.0, [5.0e6, 5.0e6, 0.0]);
        let what = format!("lid {dz}");
        let a = cup(pl);
        let lid = cuboid([0.0, 0.0, 1000.0 + dz], [1000.0, 1000.0, 1100.0 + dz], pl);
        let r = ok(&a, &lid, &what);
        assert_eq!(r.body.face_count(), faces, "{what}");
        r.body.validate_solid().expect("valid");
    }
}

#[test]
fn outer_shell_errors_are_the_boolean_errors() {
    let a = cuboid([0.0; 3], [1000.0; 3], (0.0, [0.0; 3]));
    let edge = cuboid(
        [1000.0, 1000.0, 0.0],
        [2000.0, 2000.0, 1000.0],
        (0.0, [0.0; 3]),
    );
    let e = SolidcoreKernel::new().outer_shell(&a, &edge).unwrap_err();
    assert_eq!(e.code, KernelError::NON_MANIFOLD_RESULT);
}

#[test]
fn outer_shell_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let a = cup(pl);
    let lid = cuboid([0.0, 0.0, 1000.0], [1000.0, 1000.0, 1100.0], pl);
    assert_eq!(ok(&a, &lid, "1"), ok(&a, &lid, "2"));
}

#[test]
fn an_operand_with_a_void_is_taken() {
    // The seam refuses a body with a void as a boolean operand; outer_shell
    // drops the operands' voids first.
    let k = SolidcoreKernel::new();
    for pl in places() {
        let what = format!("hollow {pl:?}");
        let cube = cuboid([0.0; 3], [1000.0; 3], pl);
        let inner = cuboid([400.0; 3], [600.0; 3], pl);
        let hollow = k
            .boolean(BooleanOp::Difference, &cube, &inner)
            .expect("hollow")
            .body;
        let void: Vec<FaceId> = hollow
            .face_ids()
            .filter(|f| !cube.face_ids().any(|g| g == *f))
            .collect();
        assert_eq!(void.len(), 6, "{what}");
        let b = cuboid([500.0, 0.0, 0.0], [1500.0, 1000.0, 1000.0], pl);
        let r = ok(&hollow, &b, &what);
        check(&r, 1.5e9, 6, &what);
        for f in &void {
            assert!(r.lineage.deleted.contains(f), "{what}: void {f:?} deleted");
        }
        // And as the other operand.
        let r = ok(&b, &hollow, &what);
        check(&r, 1.5e9, 6, &what);
    }
}

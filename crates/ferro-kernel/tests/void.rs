//! Bodies with inner voids through the kernel seam (M7-24.11.8): a 3 m box
//! with a 1 m void at its centre, united, subtracted and intersected, at
//! 0°, 30°, 45° and 5 km from the origin. Lengths in mm, volumes in mm³.

use ferro_core::algo::{outer_shell_of, shell_nesting, BooleanOp, Kernel, KernelResult};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, FaceId};
use ferro_kernel::SolidcoreKernel;

const M3: f64 = 1.0e9;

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

/// The 3 m box from `x0` along X with a 1 m void at its centre (26 m³).
fn hollow(x0: f64, pl: (f64, [f64; 3])) -> Body {
    let outer = cuboid([x0, 0.0, 0.0], [x0 + 3000.0, 3000.0, 3000.0], pl);
    let inner = cuboid(
        [x0 + 1000.0, 1000.0, 1000.0],
        [x0 + 2000.0, 2000.0, 2000.0],
        pl,
    );
    SolidcoreKernel::new()
        .boolean(BooleanOp::Difference, &outer, &inner)
        .expect("hollow")
        .body
}

/// Number of void shells of `b`.
fn voids(b: &Body) -> usize {
    shell_nesting(b).iter().filter(|(_, v, _)| *v < 0.0).count()
}

fn run(op: BooleanOp, a: &Body, b: &Body, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .boolean(op, a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

fn check(r: &KernelResult, volume: f64, void_count: usize, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid result: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < 1e-9,
        "{what}: volume {v}, expected {volume}"
    );
    assert_eq!(voids(&r.body), void_count, "{what}: voids");
    assert_eq!(r.faces.len(), r.body.face_count(), "{what}: sources");
}

#[test]
fn void_outer_shell_with_and_without_other_is_the_solid_box() {
    let k = SolidcoreKernel::new();
    for pl in places() {
        let what = format!("outer shell {pl:?}");
        let h = hollow(0.0, pl);
        assert_eq!(voids(&h), 1, "{what}");
        let r = outer_shell_of(&h).expect("alone");
        check(&r, 27.0 * M3, 0, &what);
        let inside = cuboid([1200.0; 3], [1800.0; 3], pl);
        let r = k.outer_shell(&h, &inside).expect("with other");
        check(&r, 27.0 * M3, 0, &what);
        assert_eq!(r.body.face_count(), 6, "{what}");
    }
}

#[test]
fn void_unite_with_a_touching_box_keeps_the_void() {
    for pl in places() {
        let what = format!("unite {pl:?}");
        let h = hollow(0.0, pl);
        let side = cuboid([3000.0, 0.0, 0.0], [4000.0, 1000.0, 1000.0], pl);
        let r = run(BooleanOp::Union, &h, &side, &what);
        check(&r, 27.0 * M3, 1, &what);
        // The void's faces keep their ids.
        let void_a: Vec<FaceId> = shell_nesting(&h)
            .into_iter()
            .filter(|(_, v, _)| *v < 0.0)
            .flat_map(|(f, _, _)| f)
            .collect();
        assert_eq!(void_a.len(), 6, "{what}");
        for f in &void_a {
            assert!(r.lineage.kept.contains(f), "{what}: void face {f:?} kept");
        }
        // And as the other operand.
        let r = run(BooleanOp::Union, &side, &h, &what);
        check(&r, 27.0 * M3, 1, &what);
    }
}

#[test]
fn void_unite_of_two_hollow_boxes_keeps_both_voids() {
    for pl in places() {
        let what = format!("two hollow {pl:?}");
        let r = run(
            BooleanOp::Union,
            &hollow(0.0, pl),
            &hollow(3000.0, pl),
            &what,
        );
        check(&r, 52.0 * M3, 2, &what);
    }
}

#[test]
fn void_subtract_volumes() {
    for pl in places() {
        let h = hollow(0.0, pl);
        // A 500 mm slab off one side: the void stays.
        let what = format!("slab {pl:?}");
        let slab = cuboid([2500.0, -100.0, -100.0], [3100.0, 3100.0, 3100.0], pl);
        let r = run(BooleanOp::Difference, &h, &slab, &what);
        check(&r, 21.5 * M3, 1, &what);
        // A 600 mm square tunnel from the void out through the +X side:
        // 1000 × 600 × 600 of material goes and the void opens.
        let what = format!("tunnel {pl:?}");
        let tunnel = cuboid([1500.0, 1200.0, 1200.0], [3500.0, 1800.0, 1800.0], pl);
        let r = run(BooleanOp::Difference, &h, &tunnel, &what);
        check(&r, 25.64 * M3, 0, &what);
        // The hollow box as the cutter: what of a 1 m bar through it lies
        // outside the material (the 1 m inside the void) is left.
        let what = format!("hollow cutter {pl:?}");
        let bar = cuboid([-500.0, 1200.0, 1200.0], [3500.0, 1800.0, 1800.0], pl);
        let r = run(BooleanOp::Difference, &bar, &h, &what);
        check(&r, (500.0 + 1000.0 + 500.0) * 600.0 * 600.0, 0, &what);
    }
}

#[test]
fn void_intersect_volumes() {
    for pl in places() {
        let h = hollow(0.0, pl);
        // The lower 2.5 m: the void stays whole.
        let what = format!("lower {pl:?}");
        let lower = cuboid([-100.0, -100.0, 0.0], [3100.0, 3100.0, 2500.0], pl);
        let r = run(BooleanOp::Intersection, &h, &lower, &what);
        check(&r, 21.5 * M3, 1, &what);
        // Half the box: the cut runs through the void, which opens.
        let what = format!("half {pl:?}");
        let half = cuboid([-100.0, -100.0, -100.0], [1500.0, 3100.0, 3100.0], pl);
        let r = run(BooleanOp::Intersection, &h, &half, &what);
        check(&r, 13.0 * M3, 0, &what);
    }
}

#[test]
fn void_within_tolerance_of_a_face() {
    // A box 0.004 mm off the void's wall snaps flush and fills the void; at
    // 0.02 mm it stays a solid in the void, a gap apart.
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let h = hollow(0.0, pl);
    let fill = cuboid([1000.004, 1000.0, 1000.0], [2000.0; 3], pl);
    let r = run(BooleanOp::Union, &h, &fill, "0.004");
    check(&r, 27.0 * M3, 0, "0.004");
    let gap = cuboid([1000.02, 1000.02, 1000.02], [1999.98; 3], pl);
    let r = run(BooleanOp::Union, &h, &gap, "0.02");
    assert_eq!(voids(&r.body), 1, "0.02: the void stays around the solid");
    assert_eq!(shell_nesting(&r.body).len(), 3, "0.02: three shells");
}

#[test]
fn void_results_are_deterministic() {
    let pl = (45.0, [5.0e6, 5.0e6, 0.0]);
    let h = hollow(0.0, pl);
    let side = cuboid([3000.0, 0.0, 0.0], [4000.0, 1000.0, 1000.0], pl);
    assert_eq!(
        run(BooleanOp::Union, &h, &side, "1"),
        run(BooleanOp::Union, &h, &side, "2")
    );
}

//! Soft edges through `SolidcoreKernel::boolean` (M7-24.12.8, ADR 0030
//! amendment 4 §2): an edge on all or part of an operand's soft edge stays
//! soft, cut lines and every other new edge are hard, at 0°, 30°, 45° and
//! 5 km from the origin. Lengths in mm.

use ferro_core::algo::{BooleanOp, Kernel, KernelResult};
use ferro_core::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, EdgeId};
use ferro_kernel::SolidcoreKernel;

type Place = (f64, [f64; 3]);

const N: usize = 16;
const R: f64 = 300.0;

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

/// The cube from 0 to 1000 mm, placed.
fn cube(pl: Place) -> Body {
    cuboid([0.0; 3], [1000.0; 3], pl)
}

/// The axis-aligned box from `lo` to `hi`, placed.
fn cuboid(lo: [f64; 3], hi: [f64; 3], pl: Place) -> Body {
    let ([x0, y0, z0], [x1, y1, z1]) = (lo, hi);
    let p: Vec<Point3> = [
        [x0, y0, z0],
        [x1, y0, z0],
        [x1, y1, z0],
        [x0, y1, z0],
        [x0, y0, z1],
        [x1, y0, z1],
        [x1, y1, z1],
        [x0, y1, z1],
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
    Body::from_polygons(&p, &faces).expect("box").0
}

/// A 16-sided cylinder of radius `R` about the cube's vertical centre line
/// from `z0` to `z1`, its side seams soft, placed.
fn cylinder(z0: f64, z1: f64, pl: Place) -> Body {
    let ring = |z: f64| {
        (0..N).map(move |i| {
            let a = 2.0 * std::f64::consts::PI * i as f64 / N as f64;
            placed(Point3::new(500.0 + R * a.cos(), 500.0 + R * a.sin(), z), pl)
        })
    };
    let p: Vec<Point3> = ring(z0).chain(ring(z1)).collect();
    let mut faces = vec![(0..N).rev().collect::<Vec<_>>(), (N..2 * N).collect()];
    for i in 0..N {
        let j = (i + 1) % N;
        faces.push(vec![i, j, N + j, N + i]);
    }
    let (mut b, _) = Body::from_polygons(&p, &faces).expect("cylinder");
    let seams: Vec<EdgeId> = b
        .edges()
        .filter(|(_, u, v)| on_seam(*u, *v, pl))
        .map(|(e, _, _)| e)
        .collect();
    assert_eq!(seams.len(), N);
    b.set_soft(&seams, true).expect("soften");
    b
}

/// Whether the segment `u`–`v` is vertical at the cylinder's radius: on
/// one of its side seams.
fn on_seam(u: Point3, v: Point3, pl: Place) -> bool {
    let c = placed(Point3::new(500.0, 500.0, 0.0), pl);
    let flat = |p: Point3| Vec3::new(p.x - c.x, p.y - c.y, 0.0);
    (flat(u) - flat(v)).length() < tol::VERTEX_TOL && (flat(u).length() - R).abs() < tol::VERTEX_TOL
}

fn run(op: BooleanOp, a: &Body, b: &Body, what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .boolean(op, a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// Every seam piece of the result is soft and every other edge (cut lines,
/// cube edges, cap rims) is hard; `pieces` seam pieces in all.
fn check(r: &KernelResult, pieces: usize, pl: Place, what: &str) {
    r.body.validate_solid().expect("valid");
    let mut soft = 0;
    for (e, u, v) in r.body.edges() {
        let seam = on_seam(u, v, pl);
        assert_eq!(r.body.is_soft(e), seam, "{what}: edge {u:?}–{v:?}");
        soft += usize::from(seam);
    }
    assert_eq!(soft, pieces, "{what}: soft edges");
    assert_eq!(r.body.soft_edges().count(), pieces, "{what}: soft set");
    assert_eq!(r.body.hidden_edges().count(), 0, "{what}: hidden set");
}

#[test]
fn a_cylinder_through_a_box_keeps_its_seams_soft_and_its_cut_lines_hard() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (bx, cy) = (cube(pl), cylinder(-200.0, 1200.0, pl));
        use BooleanOp::{Difference, Intersection, Union};
        check(
            &run(Union, &bx, &cy, &what),
            2 * N,
            pl,
            &format!("{what} box ∪ cyl"),
        );
        check(
            &run(Union, &cy, &bx, &what),
            2 * N,
            pl,
            &format!("{what} cyl ∪ box"),
        );
        check(
            &run(Difference, &bx, &cy, &what),
            N,
            pl,
            &format!("{what} box − cyl"),
        );
        check(
            &run(Difference, &cy, &bx, &what),
            2 * N,
            pl,
            &format!("{what} cyl − box"),
        );
        check(
            &run(Intersection, &bx, &cy, &what),
            N,
            pl,
            &format!("{what} box ∩ cyl"),
        );
        check(
            &run(Intersection, &cy, &bx, &what),
            N,
            pl,
            &format!("{what} cyl ∩ box"),
        );
    }
}

#[test]
fn a_cylinder_flush_with_the_box_keeps_whole_seams_soft() {
    for pl in places() {
        let what = format!("{pl:?}");
        let (bx, cy) = (cube(pl), cylinder(0.0, 1000.0, pl));
        check(&run(BooleanOp::Difference, &bx, &cy, &what), N, pl, &what);
        check(&run(BooleanOp::Intersection, &cy, &bx, &what), N, pl, &what);
    }
}

#[test]
fn soft_seams_at_the_tolerance_edge() {
    // Caps half a tolerance past the box faces count as flush.
    let d = 0.5 * tol::VERTEX_TOL;
    for pl in places() {
        let what = format!("{pl:?}");
        let (bx, cy) = (cube(pl), cylinder(-d, 1000.0 + d, pl));
        check(&run(BooleanOp::Difference, &bx, &cy, &what), N, pl, &what);
    }
}

#[test]
fn operands_without_soft_edges_give_none() {
    for pl in places() {
        let what = format!("{pl:?}");
        let mut cy = cylinder(-200.0, 1200.0, pl);
        let seams: Vec<EdgeId> = cy.soft_edges().collect();
        cy.set_soft(&seams, false).expect("harden");
        for op in [
            BooleanOp::Union,
            BooleanOp::Difference,
            BooleanOp::Intersection,
        ] {
            let r = run(op, &cube(pl), &cy, &what);
            assert_eq!(r.body.soft_edges().count(), 0, "{what} {op:?}");
        }
    }
}

#[test]
fn soft_edges_of_a_boolean_are_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let (bx, cy) = (cube(pl), cylinder(-200.0, 1200.0, pl));
    let a = run(BooleanOp::Union, &bx, &cy, "first");
    let b = run(BooleanOp::Union, &bx, &cy, "second");
    assert_eq!(a.body, b.body);
    assert_eq!(
        a.body.soft_edges().collect::<Vec<_>>(),
        b.body.soft_edges().collect::<Vec<_>>()
    );
}

#[test]
fn a_kept_seam_beside_a_cut_face_turns_hard() {
    // The box's west face is the chord through seams 1 and 15: those seams
    // keep their vertices but now border the flat cut face.
    let x = 500.0 + R * (std::f64::consts::PI / 8.0).cos();
    for pl in places() {
        let what = format!("{pl:?}");
        let cy = cylinder(-200.0, 1200.0, pl);
        let bx = cuboid([x, -1000.0, -1000.0], [3000.0, 3000.0, 3000.0], pl);
        let r = run(BooleanOp::Difference, &cy, &bx, &what);
        r.body.validate_solid().expect("valid");
        let seam_at = |i: usize| {
            let a = 2.0 * std::f64::consts::PI * i as f64 / N as f64;
            let p = placed(
                Point3::new(500.0 + R * a.cos(), 500.0 + R * a.sin(), 0.0),
                pl,
            );
            r.body
                .edges()
                .find(|(_, u, v)| {
                    on_seam(*u, *v, pl)
                        && Vec3::new(u.x - p.x, u.y - p.y, 0.0).length() < tol::VERTEX_TOL
                })
                .map(|(e, _, _)| e)
                .unwrap_or_else(|| panic!("{what}: seam {i}"))
        };
        for i in [1, 15] {
            assert!(!r.body.is_soft(seam_at(i)), "{what}: seam {i} by the cut");
        }
        for i in 2..15 {
            assert!(r.body.is_soft(seam_at(i)), "{what}: seam {i}");
        }
        assert_eq!(r.body.soft_edges().count(), N - 3, "{what}: soft edges");
    }
}

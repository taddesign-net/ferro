//! Kernel phase 2 (ADR 0014 §5, M7-7.11.16) through `SolidcoreKernel`:
//! sweeps, pipes, revolves, lofts and curve extrusions of line / arc
//! profiles on line / arc rails. Each result is a valid closed solid with
//! the expected volume (facets inscribed at the facet preset, so within
//! 1 %), every face new in the lineage; degenerate inputs fail with their
//! codes. Lengths in mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::geom::{Arc, Curve, CurveLoop, Line, Plane, Profile};
use ferro_core::math::{Angle, Point3, UnitVec3, Vec3};
use ferro_kernel::SolidcoreKernel;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn k() -> SolidcoreKernel {
    SolidcoreKernel::new()
}

fn p(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

fn line(a: Point3, b: Point3) -> Curve {
    Curve::Line(Line::from_points(a, b).unwrap())
}

fn polygon(points: &[Point3]) -> Profile {
    Profile::from_outer(CurveLoop::from_polygon(points).unwrap()).unwrap()
}

/// A circle of `radius` about `center` square to `normal`, as a profile.
fn circle(center: Point3, normal: Vec3, radius: f64) -> Profile {
    let plane = Plane::from_origin_normal(center, normal.normalize().unwrap());
    let c = Arc::circle(plane, radius).unwrap();
    Profile::from_outer(CurveLoop::from_curves(vec![Curve::Arc(c)]).unwrap()).unwrap()
}

/// A `w` × `h` rectangle centred on `at`, in the plane x = `at.x` (square
/// to a rail along X).
fn yz_rect(at: Point3, w: f64, h: f64) -> Profile {
    let (y0, y1, z0, z1) = (
        at.y - w / 2.0,
        at.y + w / 2.0,
        at.z - h / 2.0,
        at.z + h / 2.0,
    );
    polygon(&[
        p(at.x, y0, z0),
        p(at.x, y1, z0),
        p(at.x, y1, z1),
        p(at.x, y0, z1),
    ])
}

/// The result is a valid closed solid, every face new, of `volume` within
/// 1 %.
fn check(r: &KernelResult, volume: f64) {
    r.body.validate_solid().unwrap();
    assert!(r.lineage.kept.is_empty() && r.lineage.deleted.is_empty());
    assert_eq!(r.lineage.created.len(), r.body.face_count());
    assert!(r.faces.values().all(Vec::is_empty));
    let v = r.body.volume();
    assert!(
        (v - volume).abs() / volume < 0.01,
        "volume {v} mm³, expected {volume} mm³"
    );
}

fn code(r: Result<KernelResult, KernelError>) -> &'static str {
    match r {
        Ok(_) => "ok",
        Err(e) => e.code,
    }
}

#[test]
fn sweep_a_rectangle_along_a_line_and_a_bend() {
    // Straight: a 100 × 50 bar, 1 m long.
    let rail = [line(p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0))];
    let r = k()
        .sweep_profile_rail(&yz_rect(p(0.0, 0.0, 0.0), 100.0, 50.0), &rail)
        .unwrap();
    check(&r, 5000.0 * 1000.0);

    // A line then a quarter turn of 1 m radius (Pappus: the profile is
    // centred on the rail).
    let quarter = Arc::from_center(
        Plane::from_origin_normal(p(1000.0, 1000.0, 0.0), UnitVec3::Z),
        1000.0,
        Angle::from_rad(-FRAC_PI_2),
        Angle::from_rad(FRAC_PI_2),
    )
    .unwrap();
    let rail = [
        line(p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)),
        Curve::Arc(quarter),
    ];
    let r = k()
        .sweep_profile_rail(&yz_rect(p(0.0, 0.0, 0.0), 100.0, 50.0), &rail)
        .unwrap();
    check(&r, 5000.0 * (1000.0 + FRAC_PI_2 * 1000.0));
    // The curved part is smooth: some faces share a smooth group.
    assert!(r.body.face_specs().iter().any(|f| f.smooth_group.is_some()));
}

#[test]
fn sweep_rail_degenerate_cases() {
    let rect = yz_rect(p(0.0, 0.0, 0.0), 100.0, 50.0);
    assert_eq!(
        code(k().sweep_profile_rail(&rect, &[])),
        KernelError::FAILED
    );
    // A gap of 1 mm between rail curves.
    let gap = [
        line(p(0.0, 0.0, 0.0), p(500.0, 0.0, 0.0)),
        line(p(501.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)),
    ];
    assert_eq!(
        code(k().sweep_profile_rail(&rect, &gap)),
        KernelError::FAILED
    );
    // A vertical rail has no Roadlike frame.
    let up = [line(p(0.0, 0.0, 0.0), p(0.0, 0.0, 1000.0))];
    let flat = polygon(&[
        p(-50.0, -25.0, 0.0),
        p(50.0, -25.0, 0.0),
        p(50.0, 25.0, 0.0),
        p(-50.0, 25.0, 0.0),
    ]);
    assert_eq!(
        code(k().sweep_profile_rail(&flat, &up)),
        KernelError::UNSUPPORTED
    );
}

#[test]
fn sweep_rail_tolerance_edge_gap_is_accepted() {
    // 0.005 mm < VERTEX_TOL: the curves meet.
    let rail = [
        line(p(0.0, 0.0, 0.0), p(500.0, 0.0, 0.0)),
        line(p(500.005, 0.0, 0.0), p(1000.0, 0.0, 0.0)),
    ];
    let r = k().sweep_profile_rail(&yz_rect(p(0.0, 0.0, 0.0), 100.0, 50.0), &rail);
    check(&r.unwrap(), 5000.0 * 1000.0);
    // 0.02 mm > VERTEX_TOL: a gap.
    let rail = [
        line(p(0.0, 0.0, 0.0), p(500.0, 0.0, 0.0)),
        line(p(500.02, 0.0, 0.0), p(1000.0, 0.0, 0.0)),
    ];
    let r = k().sweep_profile_rail(&yz_rect(p(0.0, 0.0, 0.0), 100.0, 50.0), &rail);
    assert_eq!(code(r), KernelError::FAILED);
}

#[test]
fn sweep_rail_rotated_and_far_from_the_origin() {
    for deg in [0.0_f64, 30.0, 45.0] {
        for o in [p(0.0, 0.0, 0.0), p(5.0e6, 5.0e6, 0.0)] {
            let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
            let d = Vec3::new(c, s, 0.0);
            let side = Vec3::new(-s, c, 0.0);
            let q = |u: f64, v: f64, w: f64| o + side * u + Vec3::Z * v + d * w;
            let rect = polygon(&[
                q(-50.0, -25.0, 0.0),
                q(50.0, -25.0, 0.0),
                q(50.0, 25.0, 0.0),
                q(-50.0, 25.0, 0.0),
            ]);
            let rail = [line(o, o + d * 1000.0)];
            let r = k().sweep_profile_rail(&rect, &rail).unwrap();
            check(&r, 5000.0 * 1000.0);
        }
    }
}

#[test]
fn pipe_along_a_line_and_its_degenerate_radii() {
    let rail = [line(p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0))];
    let r = k().pipe_rail(&rail, 20.0).unwrap();
    check(&r, PI * 400.0 * 1000.0);
    assert_eq!(code(k().pipe_rail(&rail, 0.0)), KernelError::FAILED);
    assert_eq!(code(k().pipe_rail(&rail, 0.0001)), KernelError::FAILED);
    assert_eq!(code(k().pipe_rail(&rail, f64::NAN)), KernelError::FAILED);
    assert_eq!(code(k().pipe_rail(&[], 20.0)), KernelError::FAILED);
}

#[test]
fn revolve_a_rectangle_full_and_half_turn() {
    // A 200 × 300 rectangle in the XZ plane, 1 m from the Z axis.
    let rect = polygon(&[
        p(1000.0, 0.0, 0.0),
        p(1200.0, 0.0, 0.0),
        p(1200.0, 0.0, 300.0),
        p(1000.0, 0.0, 300.0),
    ]);
    let ring = PI * (1200.0_f64.powi(2) - 1000.0_f64.powi(2)) * 300.0;
    let o = p(0.0, 0.0, 0.0);
    let full = k()
        .revolve_profile(&rect, o, UnitVec3::Z, Angle::from_rad(TAU))
        .unwrap();
    check(&full, ring);
    let half = k()
        .revolve_profile(&rect, o, UnitVec3::Z, Angle::from_rad(PI))
        .unwrap();
    check(&half, ring / 2.0);
    for bad in [0.0, -1.0, TAU + 0.1, f64::NAN] {
        assert_eq!(
            code(k().revolve_profile(&rect, o, UnitVec3::Z, Angle::from_rad(bad))),
            KernelError::FAILED,
            "{bad} rad"
        );
    }
}

#[test]
fn loft_two_squares_is_a_frustum() {
    let sq = |half: f64, z: f64| {
        polygon(&[
            p(-half, -half, z),
            p(half, -half, z),
            p(half, half, z),
            p(-half, half, z),
        ])
    };
    let r = k()
        .loft_profiles(&[sq(500.0, 0.0), sq(300.0, 1000.0)])
        .unwrap();
    let (a1, a2) = (1.0e6, 3.6e5);
    check(&r, 1000.0 / 3.0 * (a1 + a2 + f64::sqrt(a1 * a2)));
    assert_eq!(
        code(k().loft_profiles(&[sq(500.0, 0.0)])),
        KernelError::FAILED
    );
    assert_eq!(code(k().loft_profiles(&[])), KernelError::FAILED);
    let holed = Profile::from_loops(
        Plane::horizontal(0.0),
        CurveLoop::from_polygon(&[
            p(-500.0, -500.0, 0.0),
            p(500.0, -500.0, 0.0),
            p(500.0, 500.0, 0.0),
            p(-500.0, 500.0, 0.0),
        ])
        .unwrap(),
        vec![CurveLoop::from_polygon(&[
            p(-100.0, -100.0, 0.0),
            p(-100.0, 100.0, 0.0),
            p(100.0, 100.0, 0.0),
            p(100.0, -100.0, 0.0),
        ])
        .unwrap()],
    )
    .unwrap();
    assert_eq!(
        code(k().loft_profiles(&[holed, sq(300.0, 1000.0)])),
        KernelError::UNSUPPORTED
    );
}

#[test]
fn extrude_a_circle_straight_and_leaning() {
    let c = circle(p(0.0, 0.0, 0.0), Vec3::Z, 100.0);
    let v = PI * 1.0e4 * 500.0;
    check(
        &k().extrude_curve(&c, Vec3::new(0.0, 0.0, 500.0)).unwrap(),
        v,
    );
    // Leaning: the same volume (Cavalieri).
    check(
        &k().extrude_curve(&c, Vec3::new(200.0, 0.0, 500.0)).unwrap(),
        v,
    );
    assert_eq!(
        code(k().extrude_curve(&c, Vec3::new(500.0, 0.0, 0.0))),
        KernelError::FAILED
    );
    assert_eq!(
        code(k().extrude_curve(&c, Vec3::new(0.0, 0.0, 0.0001))),
        KernelError::FAILED
    );
}

#[test]
fn phase_two_results_are_deterministic() {
    let rail = [line(p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0))];
    let a = k().pipe_rail(&rail, 20.0).unwrap();
    let b = k().pipe_rail(&rail, 20.0).unwrap();
    assert_eq!(a.body, b.body);
}

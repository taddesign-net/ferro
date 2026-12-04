//! `Kernel::follow_me` through `SolidcoreKernel` (M7-24.11.7): a profile
//! carried along a path, exact and mitred for lines, through the sweep for
//! curves, at 0°, 30°, 45° and 5 km from the origin. Lengths in mm.

use ferro_core::algo::{Kernel, KernelError, KernelResult};
use ferro_core::geom::{Arc, Curve, CurveLoop, Line, Plane, Profile};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_kernel::SolidcoreKernel;
use std::collections::BTreeSet;

type Place = (f64, [f64; 3]);

/// 0°, 30°, 45°, and each of them 5 km from the origin.
fn places() -> Vec<Place> {
    [[0.0; 3], [5.0e6, 5.0e6, 0.0]]
        .into_iter()
        .flat_map(|at| [0.0, 30.0, 45.0].map(|d| (d, at)))
        .collect()
}

fn placed(p: [f64; 3], (deg, at): Place) -> Point3 {
    let t = Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    );
    t.apply(Point3::new(p[0], p[1], p[2])) + Vec3::new(at[0], at[1], at[2])
}

/// A polyline path through `pts`.
fn path(pts: &[[f64; 3]], pl: Place) -> Vec<Curve> {
    pts.windows(2)
        .map(|w| Curve::Line(Line::from_points(placed(w[0], pl), placed(w[1], pl)).expect("line")))
        .collect()
}

/// A `w` mm square centred on the origin in the plane x = 0, with a `hole`
/// mm square hole if any.
fn square(w: f64, hole: Option<f64>, pl: Place) -> Profile {
    let sq = |s: f64| {
        let h = s / 2.0;
        let p: Vec<Point3> = [[0.0, -h, -h], [0.0, h, -h], [0.0, h, h], [0.0, -h, h]]
            .iter()
            .map(|c| placed(*c, pl))
            .collect();
        CurveLoop::from_polygon(&p).expect("square")
    };
    let outer = sq(w);
    let plane = outer.plane().expect("plane");
    Profile::from_loops(plane, outer, hole.map(sq).into_iter().collect()).expect("profile")
}

/// A circle of radius `r` about the origin in the plane x = 0.
fn circle(r: f64, pl: Place) -> Profile {
    let c = placed([0.0; 3], pl);
    let n = (placed([1.0, 0.0, 0.0], pl) - c)
        .normalize()
        .expect("normal");
    let arc = Arc::circle(Plane::from_origin_normal(c, n), r).expect("circle");
    Profile::from_outer(CurveLoop::from_curves(vec![Curve::Arc(arc)]).expect("loop"))
        .expect("profile")
}

fn follow(p: &Profile, path: &[Curve], what: &str) -> KernelResult {
    SolidcoreKernel::new()
        .follow_me(p, path)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code))
}

/// `r` is a valid solid of `volume` mm³ (within `rel`) with `faces` faces,
/// all new, in `groups` smooth groups.
fn check(r: &KernelResult, volume: f64, rel: f64, faces: usize, groups: usize, what: &str) {
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid: {e}"));
    let v = r.body.volume();
    assert!(
        ((v - volume) / volume).abs() < rel,
        "{what}: volume {v}, expected {volume}"
    );
    assert_eq!(r.body.face_count(), faces, "{what}: faces");
    assert!(r.lineage.kept.is_empty(), "{what}: nothing kept");
    assert_eq!(r.lineage.created.len(), faces, "{what}: every face new");
    let seen: BTreeSet<u32> = r
        .lineage
        .created
        .iter()
        .filter_map(|(f, _)| r.body.face(*f).ok().and_then(|x| x.smooth_group))
        .collect();
    assert_eq!(seen.len(), groups, "{what}: smooth groups");
}

/// The area of `p`'s faceted outer loop (mm²).
fn faceted_area(p: &Profile) -> f64 {
    let poly = p.outer().local_polygon(p.plane());
    let n = poly.len();
    (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

#[test]
fn a_straight_path_extrudes_the_profile() {
    for pl in places() {
        let what = format!("{pl:?}");
        let r = follow(
            &square(100.0, None, pl),
            &path(&[[0.0; 3], [1000.0, 0.0, 0.0]], pl),
            &what,
        );
        check(&r, 1e7, 1e-9, 6, 0, &what);
        let holed = square(100.0, Some(50.0), pl);
        let r = follow(&holed, &path(&[[0.0; 3], [1000.0, 0.0, 0.0]], pl), &what);
        check(
            &r,
            (1e4 - 2500.0) * 1000.0,
            1e-9,
            10,
            0,
            &format!("holed {what}"),
        );
    }
}

#[test]
fn a_polyline_path_mitres_its_corners() {
    // The profile's centroid rides the path, so the volume is its area
    // times the path's length (Pappus, exact for mitres).
    let l = [
        [0.0; 3],
        [1000.0, 0.0, 0.0],
        [1000.0, 1000.0, 0.0],
        [1000.0, 1000.0, 800.0],
    ];
    for pl in places() {
        let what = format!("{pl:?}");
        let r = follow(&square(100.0, None, pl), &path(&l, pl), &what);
        // 4 sides × 3 segments + 2 caps, less the coplanar neighbours
        // joined: top and bottom across the first corner, ±x across the
        // second.
        check(&r, 1e4 * 2800.0, 1e-9, 4 * 3 + 2 - 4, 0, &what);
        // A circle: its facets, one smooth group per segment.
        let c = circle(50.0, pl);
        let r = follow(&c, &path(&l, pl), &what);
        let facets = c.outer().polygon().len();
        check(
            &r,
            faceted_area(&c) * 2800.0,
            1e-9,
            facets * 3 + 2,
            3,
            &format!("circle {what}"),
        );
    }
}

#[test]
fn a_closed_path_makes_a_ring() {
    let sq = [
        [0.0; 3],
        [1000.0, 0.0, 0.0],
        [1000.0, 1000.0, 0.0],
        [0.0, 1000.0, 0.0],
        [0.0; 3],
    ];
    for pl in places() {
        let what = format!("{pl:?}");
        // The profile sits half way along the first side, not at a corner.
        let p: Vec<[f64; 3]> = std::iter::once([500.0, 0.0, 0.0])
            .chain(sq[1..].iter().copied())
            .chain(std::iter::once([500.0, 0.0, 0.0]))
            .collect();
        let at = |c: [f64; 3]| [c[0] + 500.0, c[1], c[2]];
        let h = 50.0;
        let pts: Vec<Point3> = [[0.0, -h, -h], [0.0, h, -h], [0.0, h, h], [0.0, -h, h]]
            .iter()
            .map(|c| placed(at(*c), pl))
            .collect();
        let prof = Profile::from_outer(CurveLoop::from_polygon(&pts).expect("sq")).expect("p");
        let r = follow(&prof, &path(&p, pl), &what);
        // No caps; the ring's top and bottom are one face each, its inner
        // and outer walls four (the two halves of the first side joined).
        check(&r, 1e4 * 4000.0, 1e-9, 10, 0, &what);
    }
}

#[test]
fn a_curved_path_goes_through_the_sweep() {
    let pl = (0.0, [0.0; 3]);
    // A quarter circle about (0, 1000, 0), leaving the origin along X.
    let arc = Arc::from_three_points(
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1000.0 * 0.5f64.sqrt(), 1000.0 * (1.0 - 0.5f64.sqrt()), 0.0),
        Point3::new(1000.0, 1000.0, 0.0),
    )
    .expect("arc");
    let len = arc.length();
    let r = follow(&square(100.0, None, pl), &[Curve::Arc(arc)], "arc");
    r.body.validate_solid().expect("valid");
    let v = r.body.volume();
    assert!(((v - 1e4 * len) / (1e4 * len)).abs() < 1e-3, "volume {v}");
}

#[test]
fn follow_me_refuses_bad_input() {
    let pl = (0.0, [0.0; 3]);
    let k = SolidcoreKernel::new();
    let sq = square(100.0, None, pl);
    let code = |p: &Profile, path: &[Curve]| match k.follow_me(p, path) {
        Ok(_) => "ok",
        Err(e) => e.code,
    };
    assert_eq!(code(&sq, &[]), KernelError::FAILED, "no path");
    let mut gap = path(&[[0.0; 3], [1000.0, 0.0, 0.0]], pl);
    gap.extend(path(&[[1000.0, 1.0, 0.0], [1000.0, 1000.0, 0.0]], pl));
    assert_eq!(code(&sq, &gap), KernelError::FAILED, "gap");
    let back = path(&[[0.0; 3], [1000.0, 0.0, 0.0], [500.0, 0.0, 0.0]], pl);
    assert_eq!(code(&sq, &back), KernelError::FAILED, "turns back");
    let along = path(&[[0.0; 3], [0.0, 1000.0, 0.0]], pl);
    assert_eq!(
        code(&sq, &along),
        KernelError::FAILED,
        "profile along the path"
    );
    // A 30 mm jog under a 100 mm profile: the mitres cross inside it.
    let tight = path(
        &[
            [0.0; 3],
            [1000.0, 0.0, 0.0],
            [1000.0, 30.0, 0.0],
            [0.0, 30.0, 0.0],
        ],
        pl,
    );
    assert_eq!(code(&sq, &tight), KernelError::FAILED, "too tight");
}

#[test]
fn follow_me_at_tolerance_edges() {
    // Path ends 0.004 mm apart are joined; 0.02 mm is a gap.
    for pl in places() {
        let what = format!("{pl:?}");
        let sq = square(100.0, None, pl);
        for (dy, ok) in [(0.004, true), (0.02, false)] {
            let mut p = path(&[[0.0; 3], [1000.0, 0.0, 0.0]], pl);
            p.extend(path(&[[1000.0, dy, 0.0], [1000.0, 1000.0, 0.0]], pl));
            match SolidcoreKernel::new().follow_me(&sq, &p) {
                Ok(r) => {
                    assert!(ok, "{what}: {dy} joined");
                    r.body.validate_solid().expect("valid");
                    let v = r.body.volume();
                    assert!(((v - 2e7) / 2e7).abs() < 1e-5, "{what}: volume {v}");
                }
                Err(e) => {
                    assert!(!ok, "{what}: {dy}: {}", e.message);
                    assert_eq!(e.code, KernelError::FAILED, "{what}");
                }
            }
        }
    }
}

#[test]
fn follow_me_is_deterministic() {
    let pl = (30.0, [5.0e6, 5.0e6, 0.0]);
    let l = [[0.0; 3], [1000.0, 0.0, 0.0], [1000.0, 1000.0, 0.0]];
    let c = circle(50.0, pl);
    assert_eq!(
        follow(&c, &path(&l, pl), "1"),
        follow(&c, &path(&l, pl), "2")
    );
}

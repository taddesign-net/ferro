//! Boolean-identity fuzz through `SolidcoreKernel` (M5-17.2): seeded random
//! cases placed at 0°, 30° or 45° and at the origin or 5 km from it. Modes:
//! General (boxes, faceted cylinders and faceted spheres in random poses),
//! Coplanar (boxes and cylinders standing on one plane; a sphere has no
//! plane and only touches at its pole, which is the pinned, ignored
//! `boolean_identity_pole_touch` limit) and Touching (box faces against a
//! box face). Every case checks
//! `A ∪ B = B ∪ A`, `A − B − C = A − (B ∪ C)` and
//! `vol(A ∪ B) + vol(A ∩ B) = vol A + vol B`, every result a valid solid.
//! Lengths in mm.
//!
//! `FERRO_BOOLEAN_FUZZ_CASES` (default 24) and `FERRO_BOOLEAN_FUZZ_SEED`
//! widen the run; `FERRO_BOOLEAN_FUZZ_ONLY=<case seed>` reruns one case.

use ferro_core::algo::{BooleanOp, Kernel, KernelError};
use ferro_core::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::Body;
use ferro_kernel::SolidcoreKernel;

const DEFAULT_SEED: u64 = 0x5EED_1702;
const DEFAULT_CASES: u64 = 24;

/// SplitMix64: a small, fixed generator so a seed means the same case on
/// every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `[lo, hi)`.
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * ((self.next() >> 11) as f64 / (1u64 << 53) as f64)
    }

    fn pick(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn env_u64(key: &str) -> Option<u64> {
    let v = std::env::var(key).ok()?;
    let v = v.trim();
    match v.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => v.parse().ok(),
    }
}

/// The seed of case `i` of a run seeded `base`.
fn case_seed(base: u64, i: u64) -> u64 {
    Rng(base ^ i.wrapping_mul(0xA24B_AED4_963E_E407)).next()
}

/// A box of `size`, centred on the origin.
fn cuboid(size: [f64; 3]) -> Body {
    let [x, y, z] = size.map(|s| s / 2.0);
    let p = [
        Point3::new(-x, -y, -z),
        Point3::new(x, -y, -z),
        Point3::new(x, y, -z),
        Point3::new(-x, y, -z),
        Point3::new(-x, -y, z),
        Point3::new(x, -y, z),
        Point3::new(x, y, z),
        Point3::new(-x, y, z),
    ];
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

/// A cylinder of radius `r` and height `h` faceted into `n` sides, centred
/// on the origin, axis Z.
fn cylinder(r: f64, h: f64, n: usize) -> Body {
    let mut p = Vec::with_capacity(2 * n);
    for z in [-h / 2.0, h / 2.0] {
        for j in 0..n {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            p.push(Point3::new(r * a.cos(), r * a.sin(), z));
        }
    }
    let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
    for j in 0..n {
        let k = (j + 1) % n;
        faces.push(vec![j, k, n + k, n + j]);
    }
    Body::from_polygons(&p, &faces).expect("cylinder").0
}

/// A sphere of radius `r` faceted into `rings` bands of `n` sides (planar
/// trapezoids, triangles at the poles), centred on the origin.
fn sphere(r: f64, rings: usize, n: usize) -> Body {
    let mut p = vec![Point3::new(0.0, 0.0, r)];
    for i in 1..rings {
        let t = std::f64::consts::PI * i as f64 / rings as f64;
        for j in 0..n {
            let a = std::f64::consts::TAU * j as f64 / n as f64;
            p.push(Point3::new(
                r * t.sin() * a.cos(),
                r * t.sin() * a.sin(),
                r * t.cos(),
            ));
        }
    }
    let bottom = p.len();
    p.push(Point3::new(0.0, 0.0, -r));
    let at = |ring: usize, j: usize| 1 + (ring - 1) * n + j % n;
    let mut faces = Vec::new();
    for j in 0..n {
        faces.push(vec![0, at(1, j), at(1, j + 1)]);
        faces.push(vec![bottom, at(rings - 1, j + 1), at(rings - 1, j)]);
    }
    for i in 1..rings - 1 {
        for j in 0..n {
            faces.push(vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    Body::from_polygons(&p, &faces).expect("sphere").0
}

/// Total face area of `b` (mm²).
fn area(b: &Body) -> f64 {
    b.face_ids()
        .filter_map(|f| b.face_area_vector(f).ok())
        .map(|v| v.length())
        .sum()
}

fn turn(axis: UnitVec3, deg: f64) -> Transform {
    Transform::rotation(Point3::new(0.0, 0.0, 0.0), axis, Angle::from_deg(deg))
}

fn shift(x: f64, y: f64, z: f64) -> Transform {
    Transform::translation(Vec3::new(x, y, z))
}

/// One random shape, centred on the origin, and its half height (mm);
/// with `flat_bottom` only boxes and cylinders (a sphere on a plane only
/// touches it at its pole, see `boolean_identity_pole_touch`).
fn shape(rng: &mut Rng, flat_bottom: bool) -> (Body, f64, &'static str) {
    match rng.pick(if flat_bottom { 2 } else { 3 }) {
        0 => {
            let s = [
                rng.range(300.0, 1500.0),
                rng.range(300.0, 1500.0),
                rng.range(300.0, 1500.0),
            ];
            (cuboid(s), s[2] / 2.0, "box")
        }
        1 => {
            let h = rng.range(300.0, 1500.0);
            (
                cylinder(rng.range(200.0, 700.0), h, 12),
                h / 2.0,
                "cylinder",
            )
        }
        _ => {
            let r = rng.range(200.0, 700.0);
            (sphere(r, 6, 12), r, "sphere")
        }
    }
}

/// How the operands of a case meet.
#[derive(Clone, Copy, Debug)]
enum Mode {
    /// Random turns and offsets.
    General,
    /// Upright boxes and cylinders standing on one plane (coplanar bottom
    /// faces).
    Coplanar,
    /// Boxes `B` and `C` face to face with `A` (touching faces).
    Touching,
}

/// The three operands of the case seeded `seed`, and what they are.
fn case(seed: u64) -> ([Body; 3], String) {
    let mut rng = Rng(seed);
    let mode = match rng.pick(4) {
        0 => Mode::Coplanar,
        1 => Mode::Touching,
        _ => Mode::General,
    };
    let (frame_deg, far) =
        [(0.0, false), (30.0, false), (30.0, true), (45.0, true)][rng.pick(4) as usize];
    let frame = turn(UnitVec3::Z, frame_deg).then(&if far {
        shift(5.0e6, 5.0e6, 0.0)
    } else {
        shift(0.0, 0.0, 0.0)
    });
    let mut names = Vec::new();
    let mut bodies = Vec::new();
    match mode {
        Mode::Touching => {
            let s = [
                rng.range(400.0, 1500.0),
                rng.range(400.0, 1500.0),
                rng.range(400.0, 1500.0),
            ];
            bodies.push(cuboid(s));
            for side in [1.0, -1.0] {
                let t = [
                    rng.range(300.0, 1200.0),
                    rng.range(300.0, 1200.0),
                    rng.range(300.0, 1200.0),
                ];
                let mut b = cuboid(t);
                b.transform(&shift(
                    side * (s[0] + t[0]) / 2.0,
                    rng.range(-s[1] / 2.0, s[1] / 2.0),
                    rng.range(-s[2] / 2.0, s[2] / 2.0),
                ));
                bodies.push(b);
            }
            names.extend(["box", "box", "box"]);
        }
        Mode::Coplanar => {
            for k in 0..3 {
                let (mut b, half, name) = shape(&mut rng, true);
                let (x, y) = if k == 0 {
                    (0.0, 0.0)
                } else {
                    (rng.range(-600.0, 600.0), rng.range(-600.0, 600.0))
                };
                b.transform(&turn(UnitVec3::Z, rng.range(0.0, 90.0)));
                b.transform(&shift(x, y, half));
                bodies.push(b);
                names.push(name);
            }
        }
        Mode::General => {
            for k in 0..3 {
                let (mut b, _, name) = shape(&mut rng, false);
                b.transform(&turn(UnitVec3::X, rng.range(0.0, 180.0)));
                b.transform(&turn(UnitVec3::Z, rng.range(0.0, 180.0)));
                if k > 0 {
                    b.transform(&shift(
                        rng.range(-600.0, 600.0),
                        rng.range(-600.0, 600.0),
                        rng.range(-600.0, 600.0),
                    ));
                }
                bodies.push(b);
                names.push(name);
            }
        }
    }
    for b in &mut bodies {
        b.transform(&frame);
    }
    let what = format!(
        "{mode:?} {} / {} / {}, frame {frame_deg}°{}",
        names[0],
        names[1],
        names[2],
        if far { " at 5 km" } else { "" }
    );
    let [a, b, c]: [Body; 3] = bodies.try_into().unwrap_or_else(|_| unreachable!());
    ([a, b, c], what)
}

/// A boolean's result: a valid solid, or `None` when it is empty.
fn op(
    k: &SolidcoreKernel,
    name: &str,
    o: BooleanOp,
    a: &Body,
    b: &Body,
) -> Result<Option<Body>, String> {
    match k.boolean(o, a, b) {
        Ok(r) => {
            r.body
                .validate_solid()
                .map_err(|e| format!("{name} gave an invalid solid: {e}"))?;
            Ok(Some(r.body))
        }
        Err(e) if e.code == KernelError::EMPTY_RESULT => Ok(None),
        Err(e) => Err(format!("{name} failed: {} ({})", e.message, e.code)),
    }
}

fn vol(b: &Option<Body>) -> f64 {
    b.as_ref().map_or(0.0, Body::volume)
}

/// Check the three identities on one case.
fn identities(seed: u64) -> Result<(), String> {
    let ([a, b, c], what) = case(seed);
    let k = SolidcoreKernel::new();
    let at = |e: String| format!("{what}: {e}");
    // A volume error of VERTEX_TOL over every face of the operands.
    let slack = tol::VERTEX_TOL * (area(&a) + area(&b) + area(&c));
    let same = |x: f64, y: f64, name: &str| {
        if (x - y).abs() <= slack {
            Ok(())
        } else {
            Err(at(format!(
                "{name}: {x} vs {y} mm³ (off {}, slack {slack})",
                (x - y).abs()
            )))
        }
    };

    let ab = op(&k, "A ∪ B", BooleanOp::Union, &a, &b).map_err(at)?;
    let ba = op(&k, "B ∪ A", BooleanOp::Union, &b, &a).map_err(at)?;
    if ab.is_none() || ba.is_none() {
        return Err(at("a union is empty".into()));
    }
    same(vol(&ab), vol(&ba), "A ∪ B = B ∪ A")?;

    let both = op(&k, "A ∩ B", BooleanOp::Intersection, &a, &b).map_err(at)?;
    same(
        vol(&ab) + vol(&both),
        a.volume() + b.volume(),
        "vol(A ∪ B) + vol(A ∩ B) = vol A + vol B",
    )?;

    let a_b = op(&k, "A − B", BooleanOp::Difference, &a, &b).map_err(at)?;
    let a_b_c = match &a_b {
        Some(x) => op(&k, "(A − B) − C", BooleanOp::Difference, x, &c).map_err(at)?,
        None => None,
    };
    let bc = op(&k, "B ∪ C", BooleanOp::Union, &b, &c)
        .map_err(at)?
        .ok_or_else(|| at("B ∪ C is empty".into()))?;
    let a_bc = op(&k, "A − (B ∪ C)", BooleanOp::Difference, &a, &bc).map_err(at)?;
    same(vol(&a_b_c), vol(&a_bc), "A − B − C = A − (B ∪ C)")
}

#[test]
fn boolean_identity_fuzz() {
    let base = env_u64("FERRO_BOOLEAN_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let seeds: Vec<u64> = match env_u64("FERRO_BOOLEAN_FUZZ_ONLY") {
        Some(s) => vec![s],
        None => {
            let n = env_u64("FERRO_BOOLEAN_FUZZ_CASES").unwrap_or(DEFAULT_CASES);
            (0..n).map(|i| case_seed(base, i)).collect()
        }
    };
    let failures: Vec<String> = seeds
        .iter()
        .filter_map(|s| {
            identities(*s)
                .err()
                .map(|e| format!("case seed {s:#x}: {e}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} cases failed (rerun one with FERRO_BOOLEAN_FUZZ_ONLY=<case seed>):\n{}",
        failures.len(),
        seeds.len(),
        failures.join("\n")
    );
}

#[test]
fn boolean_identity_cases_cover_every_mode_shape_and_frame() {
    let what: Vec<String> = (0..DEFAULT_CASES)
        .map(|i| case(case_seed(DEFAULT_SEED, i)).1)
        .collect();
    for needle in [
        "General", "Coplanar", "Touching", "box", "cylinder", "sphere", "30°", "5 km",
    ] {
        assert!(
            what.iter().any(|w| w.contains(needle)),
            "no default case has {needle}: {what:#?}"
        );
    }
}

#[test]
fn boolean_identity_is_deterministic() {
    let k = SolidcoreKernel::new();
    let s = case_seed(DEFAULT_SEED, 0);
    let ([a, b, _], what) = case(s);
    let one = k.boolean(BooleanOp::Union, &a, &b);
    let two = k.boolean(BooleanOp::Union, &a, &b);
    assert_eq!(one, two, "{what}");
    let ([a2, b2, _], _) = case(s);
    assert_eq!(a, a2);
    assert_eq!(b, b2);
}

/// A 1 m cube less a sphere of radius 300 standing on its bottom face
/// (the pole on the face), lifted `lift` mm.
fn pole_touch(lift: f64) -> (Body, Body) {
    let mut a = cuboid([1000.0; 3]);
    a.transform(&shift(500.0, 500.0, 500.0));
    let mut b = sphere(300.0, 6, 12);
    b.transform(&shift(500.0, 500.0, 300.0 + lift));
    (a, b)
}

#[test]
fn boolean_identity_pole_touch_is_refused_and_a_lift_is_not() {
    // The pole on the face leaves `A − B` pinched at one vertex, which is
    // not a manifold solid: refused, never returned as a broken body.
    let k = SolidcoreKernel::new();
    let (a, b) = pole_touch(0.0);
    let e = k
        .boolean(BooleanOp::Difference, &a, &b)
        .expect_err("non-manifold");
    assert_eq!(e.code, KernelError::INVALID_RESULT, "{}", e.message);
    // Lifted 0.5 mm (above SHORT_CURVE_TOL), it is an ordinary cavity.
    let (a, b) = pole_touch(0.5);
    let r = op(&k, "A − B", BooleanOp::Difference, &a, &b)
        .unwrap()
        .expect("a cavity");
    assert!((r.volume() - (a.volume() - b.volume())).abs() < 1e-3 * b.volume());
}

#[test]
#[ignore = "known limit, M5-17.4: a sphere's pole touching a face leaves A − B non-manifold at one vertex, which Ferro bodies cannot hold (refused as ferro.kernel.invalid_result); before Coplanar mode was limited to flat-bottomed shapes, 9 of 200 fuzz cases failed this way"]
fn boolean_identity_pole_touch() {
    let k = SolidcoreKernel::new();
    let (a, b) = pole_touch(0.0);
    let r = op(&k, "A − B", BooleanOp::Difference, &a, &b)
        .unwrap()
        .expect("a cavity open at one point");
    assert!((r.volume() - (a.volume() - b.volume())).abs() < 1e-3 * b.volume());
}

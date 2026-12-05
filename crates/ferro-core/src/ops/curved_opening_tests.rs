//! Doors and windows in walls on NURBS and arc location curves (ADR 0001
//! amendment 1, M7-7.11.17) through the tool path, at 0° / 30° / 45° and
//! 5 km from the origin: the cut sits at the opening's station on both
//! offset faces, jambs square to the curve, the instance rigid in the
//! tangent frame, the cut following a curve edit, and the straight-wall
//! codes past the ends.

use super::scenario_common_tests::*;
use super::*;
use crate::algo::param_at_length;
use crate::geom::{Curve, TessellationSpec};
use crate::math::{tol, Angle, Point3, Transform, UnitVec3, Vec3};
use crate::model::family_instance::hand_of;
use crate::model::ElementId;
use serde_json::{json, Value};

const PLACEMENTS: [(f64, f64); 4] = [(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (30.0, 5_000_000.0)];
/// Generic wall: 200 mm on its centreline, 3 m high.
const HALF: f64 = 100.0;
const T: f64 = 200.0;
const H: f64 = 3000.0;

fn placed(deg: f64, x0: f64) -> Transform {
    Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
        .then(&Transform::translation(Vec3::new(x0, 0.0, 0.0)))
}

fn jp(t: &Transform, pts: &[(f64, f64, f64)]) -> Vec<Value> {
    pts.iter()
        .map(|&(x, y, z)| {
            let q = t.apply(Point3::new(x, y, z));
            p(q.x, q.y, q.z)
        })
        .collect()
}

const ARCH: [(f64, f64, f64); 4] = [
    (0.0, 0.0, 0.0),
    (2000.0, 1500.0, 0.0),
    (4000.0, 1200.0, 0.0),
    (6000.0, 0.0, 0.0),
];

/// A NURBS wall on a model curve through `pts` placed by `t`: (curve, wall).
fn nurbs_wall(s: &mut Session, t: &Transform, pts: &[(f64, f64, f64)]) -> (ElementId, ElementId) {
    let c = id(&run(
        s,
        "create_model_curve",
        json!({"through_points": jp(t, pts), "degree": 3}),
    ));
    let w = id(&run(
        s,
        "create_wall",
        json!({"start": jp(t, &[(0.0, -5000.0, 0.0)])[0], "end": jp(t, &[(4000.0, -5000.0, 0.0)])[0], "height": H}),
    ));
    let o = run(
        s,
        "create_relationship",
        json!({"kind": "drive", "elements": [c, w]}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert!(matches!(wall_curve(s, w), Curve::Nurbs(_)));
    (c, w)
}

fn wall_curve(s: &Session, w: ElementId) -> Curve {
    s.doc()
        .get(w)
        .and_then(|e| e.as_wall())
        .map(|w| w.curve.clone())
        .expect("a wall")
}

fn solid_volume(s: &Session, w: ElementId) -> f64 {
    let g = geometry(s, w);
    g.validate_solid().expect("valid solid");
    g.volume()
}

/// Plan point, unit tangent and left normal at station `u`, from the curve
/// itself (independent of the code under test).
fn frame(c: &Curve, u: f64) -> (Point3, Vec3, Vec3) {
    let t = param_at_length(c, u).expect("station on the curve");
    let q = c.point_at(t);
    let d = c.derivatives_at(t, 1)[0];
    let d = Vec3::new(d.x, d.y, 0.0);
    let d = d * (1.0 / d.length());
    (Point3::new(q.x, q.y, 0.0), d, Vec3::new(-d.y, d.x, 0.0))
}

/// The four corners where the jamb at station `u` meets both offset faces.
fn jamb(c: &Curve, u: f64, zb: f64, zt: f64) -> [Point3; 4] {
    let (q, _, n) = frame(c, u);
    let at = |off: f64, z: f64| Point3::new(q.x + n.x * off, q.y + n.y * off, z);
    [at(HALF, zb), at(HALF, zt), at(-HALF, zb), at(-HALF, zt)]
}

fn assert_vertices(s: &Session, w: ElementId, pts: &[Point3], at: &str) {
    let g = geometry(s, w);
    for q in pts {
        let d = g
            .vertices()
            .map(|(_, v)| v.distance_to(*q))
            .fold(f64::INFINITY, f64::min);
        assert!(
            d <= tol::VERTEX_TOL,
            "{at}: no vertex at {q:?} (nearest {d})"
        );
    }
}

/// Run `tool` and check undo / redo restore the documents exactly.
fn one_step(s: &mut Session, tool: &str, args: Value) -> Outcome {
    let before = snapshot(s);
    let o = expect_ok(s, tool, args);
    let after = snapshot(s);
    s.undo().expect("undo");
    assert_eq!(snapshot(s), before, "{tool}: undo");
    s.redo().expect("redo");
    assert_eq!(snapshot(s), after, "{tool}: redo");
    o
}

/// `tool` fails with `code` and leaves the document as it was.
fn refused(s: &mut Session, tool: &str, args: Value, code: &str) {
    let before = snapshot(s);
    expect_code(s, tool, args, code);
    assert_eq!(snapshot(s), before, "{tool}: rolled back");
}

fn opening(s: &mut Session, w: ElementId, kind: &str, pos: f64) -> ElementId {
    opening_with(s, json!({"wall": w, "kind": kind, "position": pos}))
}

#[test]
fn doors_and_windows_cut_nurbs_walls_at_their_station() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, w) = nurbs_wall(&mut s, &tr, &ARCH);
        let c = wall_curve(&s, w);
        let v0 = solid_volume(&s, w);
        // Door 900 × 2100 (a notch), window 1200 × 1200 on a 900 sill.
        let door = opening(&mut s, w, "door", 1500.0);
        let win = opening(&mut s, w, "window", 4500.0);
        let cut = v0 - solid_volume(&s, w);
        let exact = (900.0 * 2100.0 + 1200.0 * 1200.0) * T;
        assert!(
            (cut - exact).abs() / exact < 0.005,
            "{at}: cut {cut} vs {exact}"
        );
        let mut corners = Vec::new();
        corners.extend(jamb(&c, 1050.0, 0.0, 2100.0));
        corners.extend(jamb(&c, 1950.0, 0.0, 2100.0));
        corners.extend(jamb(&c, 3900.0, 900.0, 2100.0));
        corners.extend(jamb(&c, 5100.0, 900.0, 2100.0));
        assert_vertices(&s, w, &corners, &at);
        // Instances stay rigid in the tangent frame at their centre station.
        for (e, u, z) in [(door, 1500.0, 0.0), (win, 4500.0, 900.0)] {
            let fi = s
                .doc()
                .get(e)
                .and_then(|e| e.as_family_instance())
                .expect("instance")
                .clone();
            let (q, d, _) = frame(&c, u);
            let want = Point3::new(q.x, q.y, z);
            assert!(
                fi.point.distance_to(want) <= tol::VERTEX_TOL,
                "{at}: {:?}",
                fi.point
            );
            let hand = hand_of(Vec3::Z, fi.rotation);
            assert!(
                hand.dot(d) > 1.0 - 1e-9,
                "{at}: hand {hand:?} vs tangent {d:?}"
            );
            assert!(
                geometry(&s, e).face_ids().count() > 0,
                "{at}: instance body"
            );
        }
    }
}

#[test]
fn openings_follow_the_curve_when_it_changes() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (mc, w) = nurbs_wall(&mut s, &tr, &ARCH);
        let win = opening(&mut s, w, "window", 3000.0);
        let o = one_step(
            &mut s,
            "set_model_curve",
            json!({"model_curve": mc, "through_points": jp(&tr, &[(0.0, 0.0, 0.0), (2000.0, 2500.0, 0.0), (4000.0, 2200.0, 0.0), (7000.0, 0.0, 0.0)])}),
        );
        assert!(o.warnings.is_empty(), "{at}: {:?}", o.warnings);
        let c = wall_curve(&s, w);
        let mut corners = Vec::new();
        corners.extend(jamb(&c, 2400.0, 900.0, 2100.0));
        corners.extend(jamb(&c, 3600.0, 900.0, 2100.0));
        assert_vertices(&s, w, &corners, &at);
        let fi = s
            .doc()
            .get(win)
            .and_then(|e| e.as_family_instance())
            .expect("instance");
        let (q, _, _) = frame(&c, 3000.0);
        assert!(
            fi.point.distance_to(Point3::new(q.x, q.y, 900.0)) <= tol::VERTEX_TOL,
            "{at}: the window moved with its wall"
        );
        // Shortening the curve past the window warns with the straight code
        // and leaves the wall uncut.
        let o = one_step(
            &mut s,
            "set_model_curve",
            json!({"model_curve": mc, "through_points": jp(&tr, &[(0.0, 0.0, 0.0), (1000.0, 600.0, 0.0), (2000.0, 0.0, 0.0)])}),
        );
        assert!(
            o.warnings
                .iter()
                .any(|f| f.code == "ferro.opening.outside_host"),
            "{at}: {:?}",
            o.warnings
        );
        let len = wall_curve(&s, w).length();
        let v = solid_volume(&s, w);
        assert!(v > len * T * H * 0.995, "{at}: a warned opening is not cut");
    }
}

#[test]
fn openings_past_the_ends_refuse_with_the_straight_code() {
    for (deg, x0) in PLACEMENTS {
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, w) = nurbs_wall(&mut s, &tr, &ARCH);
        let len = wall_curve(&s, w).length();
        let args = |pos: f64, width: f64| json!({"wall": w, "kind": "window", "position": pos, "width": width});
        let code = "ferro.opening.outside_host";
        // Past the start, past the end, wider than the wall.
        refused(&mut s, "create_opening", args(400.0, 1000.0), code);
        refused(&mut s, "create_opening", args(len - 400.0, 1000.0), code);
        refused(&mut s, "create_opening", args(len * 0.5, len + 10.0), code);
        // The 1 mm end margin, either side of it (degenerate: at a wall end).
        refused(&mut s, "create_opening", args(500.0 + 0.99, 1000.0), code);
        refused(
            &mut s,
            "create_opening",
            args(len - 500.0 - 0.99, 1000.0),
            code,
        );
        let a = opening_with(&mut s, args(500.0 + 1.01, 1000.0));
        let b = opening_with(&mut s, args(len - 500.0 - 1.01, 1000.0));
        let c = wall_curve(&s, w);
        let mut corners = Vec::new();
        corners.extend(jamb(&c, 1.01, 900.0, 2100.0));
        corners.extend(jamb(&c, len - 1.01, 900.0, 2100.0));
        assert_vertices(&s, w, &corners, &format!("{deg}° / {x0}"));
        assert!(a != b);
        // Overlap keeps its code too.
        refused(
            &mut s,
            "create_opening",
            args(1200.0, 400.0),
            "ferro.opening.overlap",
        );
    }
}

fn opening_with(s: &mut Session, args: Value) -> ElementId {
    let o = one_step(s, "create_opening", args);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    id(&o)
}

#[test]
fn a_cut_across_a_tight_bend_stays_a_closed_solid() {
    // Radius of curvature down to a few hundred mm, still above the 100 mm
    // half thickness.
    let bend = [
        (0.0, 0.0, 0.0),
        (1500.0, 0.0, 0.0),
        (2200.0, 400.0, 0.0),
        (2500.0, 1100.0, 0.0),
        (2500.0, 3000.0, 0.0),
    ];
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, w) = nurbs_wall(&mut s, &tr, &bend);
        let c = wall_curve(&s, w);
        let max_k = c
            .tessellate_params_with(&TessellationSpec::FACET)
            .iter()
            .map(|t| c.curvature_at(*t))
            .fold(0.0, f64::max);
        assert!(max_k > 1.0 / 1000.0 && max_k < 1.0 / HALF, "{at}: {max_k}");
        let v0 = solid_volume(&s, w);
        // Centre the window on the tightest station.
        let t_max = c
            .tessellate_params_with(&TessellationSpec::FACET)
            .into_iter()
            .max_by(|a, b| c.curvature_at(*a).total_cmp(&c.curvature_at(*b)))
            .expect("params");
        let u = c.length_between(0.0, t_max);
        opening(&mut s, w, "window", u);
        let cut = v0 - solid_volume(&s, w);
        let exact = 1200.0 * 1200.0 * T;
        assert!(
            (cut - exact).abs() / exact < 0.01,
            "{at}: cut {cut} vs {exact}"
        );
        let mut corners = Vec::new();
        corners.extend(jamb(&c, u - 600.0, 900.0, 2100.0));
        corners.extend(jamb(&c, u + 600.0, 900.0, 2100.0));
        assert_vertices(&s, w, &corners, &at);
    }
}

#[test]
fn a_side_station_next_to_a_facet_station_keeps_the_exact_station() {
    let mut s = session();
    let (_, w) = nurbs_wall(&mut s, &placed(30.0, 5_000_000.0), &ARCH);
    let c = wall_curve(&s, w);
    let ts = c.tessellate_params_with(&TessellationSpec::FACET);
    let facet = c.length_between(0.0, ts[ts.len() / 2]);
    // One side 0.3 mm past a facet station (the facet station is dropped),
    // one 0.6 mm before another (kept: a 0.6 mm facet).
    let facet2 = c.length_between(0.0, ts[ts.len() / 2 + 6]);
    let (a, b) = (facet + 0.3, facet2 - 0.6);
    opening_with(
        &mut s,
        json!({"wall": w, "kind": "window", "position": (a + b) * 0.5, "width": b - a}),
    );
    let mut corners = Vec::new();
    corners.extend(jamb(&c, a, 900.0, 2100.0));
    corners.extend(jamb(&c, b, 900.0, 2100.0));
    assert_vertices(&s, w, &corners, "edge");
    solid_volume(&s, w);
}

#[test]
fn arc_walls_cut_openings_with_radial_jambs() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        // 170°: not a whole number of 7.5° facets, so the facet count of the
        // uncut wall does not hang on rounding.
        let on = |deg: f64| {
            let r = deg.to_radians();
            (5000.0 * r.cos(), 5000.0 * r.sin(), 0.0)
        };
        let pts = jp(&tr, &[on(0.0), on(85.0), on(170.0)]);
        let w = id(&run(
            &mut s,
            "create_arc_wall",
            json!({"start": pts[0], "mid": pts[1], "end": pts[2], "height": H}),
        ));
        let c = wall_curve(&s, w);
        let v0 = solid_volume(&s, w);
        opening(&mut s, w, "door", 2000.0);
        opening(&mut s, w, "window", 9000.0);
        let cut = v0 - solid_volume(&s, w);
        let exact = (900.0 * 2100.0 + 1200.0 * 1200.0) * T;
        assert!(
            (cut - exact).abs() / exact < 0.01,
            "{at}: cut {cut} vs {exact}"
        );
        let mut corners = Vec::new();
        corners.extend(jamb(&c, 1550.0, 0.0, 2100.0));
        corners.extend(jamb(&c, 2450.0, 0.0, 2100.0));
        corners.extend(jamb(&c, 8400.0, 900.0, 2100.0));
        corners.extend(jamb(&c, 9600.0, 900.0, 2100.0));
        assert_vertices(&s, w, &corners, &at);
        // Jambs are radial: both corners of a jamb lie on one line through
        // the centre.
        if let Curve::Arc(arc) = &c {
            let o = arc.center();
            let [e, _, i, _] = jamb(&c, 1550.0, 0.0, 2100.0);
            let (re, ri) = (
                Vec3::new(e.x - o.x, e.y - o.y, 0.0),
                Vec3::new(i.x - o.x, i.y - o.y, 0.0),
            );
            assert!(
                re.cross(ri).length() / (re.length() * ri.length()) < 1e-9,
                "{at}"
            );
        }
        refused(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "window", "position": c.length() - 100.0}),
            "ferro.opening.outside_host",
        );
    }
}

fn instance_points(s: &Session, e: ElementId) -> Vec<Point3> {
    geometry(s, e).vertices().map(|(_, v)| v).collect()
}

/// Every point of `after` is `before`'s mirror image in the vertical plane
/// through `o` with plan normal `n`.
fn mirrored(before: &[Point3], after: &[Point3], o: Point3, n: Vec3) -> bool {
    after.iter().all(|q| {
        let k = (q.x - o.x) * n.x + (q.y - o.y) * n.y;
        let m = Point3::new(q.x - 2.0 * k * n.x, q.y - 2.0 * k * n.y, q.z);
        before.iter().any(|b| b.distance_to(m) <= tol::VERTEX_TOL)
    })
}

#[test]
fn flips_and_host_offset_work_as_on_straight_walls() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, w) = nurbs_wall(&mut s, &tr, &ARCH);
        let c = wall_curve(&s, w);
        // Host offset: a 1200 sill puts the instance and the cut 1200 up.
        let win = opening_with(
            &mut s,
            json!({"wall": w, "kind": "window", "position": 3000, "sill": 1200}),
        );
        let (q, d, n) = frame(&c, 3000.0);
        let fi = s
            .doc()
            .get(win)
            .and_then(|e| e.as_family_instance())
            .expect("instance");
        assert!(
            fi.point.distance_to(Point3::new(q.x, q.y, 1200.0)) <= tol::VERTEX_TOL,
            "{at}"
        );
        let mut corners = Vec::new();
        corners.extend(jamb(&c, 2400.0, 1200.0, 2400.0));
        corners.extend(jamb(&c, 3600.0, 1200.0, 2400.0));
        assert_vertices(&s, w, &corners, &at);
        // Flips mirror the rigid instance in its tangent frame; the cut stays.
        let wall_before = geometry(&s, w);
        let o = Point3::new(q.x, q.y, 0.0);
        for (flip, normal) in [("flip_facing", n), ("flip_hand", d)] {
            let before = instance_points(&s, win);
            one_step(
                &mut s,
                "set_family_instance",
                json!({"element": win, flip: true}),
            );
            let after = instance_points(&s, win);
            assert!(mirrored(&before, &after, o, normal), "{at}: {flip}");
            assert_eq!(geometry(&s, w), wall_before, "{at}: {flip} keeps the cut");
        }
    }
}

#[test]
fn too_tall_refuses_on_create_and_warns_after_a_wall_edit() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, w) = nurbs_wall(&mut s, &tr, &ARCH);
        refused(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "window", "position": 3000, "sill": 900, "height": 2100}),
            "ferro.opening.too_tall",
        );
        opening(&mut s, w, "window", 3000.0);
        let v_cut = solid_volume(&s, w);
        let o = one_step(
            &mut s,
            "set_wall_height",
            json!({"wall": w, "height": 2000}),
        );
        assert!(
            o.warnings
                .iter()
                .any(|f| f.code == "ferro.opening.too_tall"),
            "{at}: {:?}",
            o.warnings
        );
        let len = wall_curve(&s, w).length();
        let v = solid_volume(&s, w);
        assert!(v > len * T * 2000.0 * 0.995 && v < v_cut, "{at}: not cut");
    }
}

/// Timing note (M7-7.11.22): regenerating a 40 m NURBS wall with 20
/// windows. Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn timing_twenty_openings_in_a_nurbs_wall() {
    let long = [
        (0.0, 0.0, 0.0),
        (10000.0, 3000.0, 0.0),
        (20000.0, -2000.0, 0.0),
        (30000.0, 2500.0, 0.0),
        (40000.0, 0.0, 0.0),
    ];
    let mut s = session();
    let (_, w) = nurbs_wall(&mut s, &placed(30.0, 0.0), &long);
    for i in 0..20 {
        opening(&mut s, w, "window", 1500.0 + 1900.0 * i as f64);
    }
    let runs = 10;
    let t = std::time::Instant::now();
    for _ in 0..runs {
        // Full generation of every wall body (the regeneration's work).
        let bodies = crate::model::generate::uncut_bodies(s.doc());
        assert!(bodies.contains_key(&w));
    }
    let ms = t.elapsed().as_secs_f64() * 1000.0 / runs as f64;
    println!("regenerate, 40 m NURBS wall, 20 windows: {ms:.1} ms per run");
}

/// The wall `w` of `s` with its location curve replaced by the model curve
/// `mc`'s (below the tool path: a drive refuses such a curve, files can
/// hold it), regenerated: the codes of `w`'s errors.
fn regenerated_with_curve(s: &Session, w: ElementId, mc: ElementId) -> Vec<&'static str> {
    let mut doc = s.doc().clone();
    let curve = match &doc.get(mc).expect("model curve").body {
        crate::model::ElementBody::ModelCurve(m) => m.curves()[0].clone(),
        _ => panic!("not a model curve"),
    };
    let mut e = doc.get(w).expect("wall").clone();
    if let crate::model::ElementBody::Wall(wall) = &mut e.body {
        wall.curve = curve;
    }
    doc.put(e);
    crate::model::generate::regenerate(&doc)
        .issues
        .into_iter()
        .filter(|i| i.element == w && i.is_error)
        .map(|i| i.code)
        .collect()
}

#[test]
fn self_crossing_and_hairpin_nurbs_walls_refuse_with_or_without_cuts() {
    // A hairpin (legs 150 mm apart, 200 mm wall; offset_too_large) and a
    // curve crossing its first leg with wide bends (self_intersecting; with
    // a window only the outline check sees it).
    let shapes: [&[(f64, f64, f64)]; 2] = [
        &[
            (0.0, 0.0, 0.0),
            (3000.0, 0.0, 0.0),
            (3075.0, 75.0, 0.0),
            (3000.0, 150.0, 0.0),
            (0.0, 150.0, 0.0),
        ],
        &[
            (0.0, 0.0, 0.0),
            (3000.0, 0.0, 0.0),
            (4000.0, 1000.0, 0.0),
            (3000.0, 2000.0, 0.0),
            (1500.0, 1000.0, 0.0),
            (1500.0, -1500.0, 0.0),
        ],
    ];
    for (deg, x0) in PLACEMENTS {
        let tr = placed(deg, x0);
        for pts in shapes {
            let at = format!("{deg}° / {x0} / {:?}", pts[2]);
            let mut codes = Vec::new();
            for case in ["plain", "window", "joined"] {
                let mut s = session();
                let (_, w) = nurbs_wall(&mut s, &tr, &ARCH);
                let bad = id(&run(
                    &mut s,
                    "create_model_curve",
                    json!({"through_points": jp(&tr, pts), "degree": 3}),
                ));
                match case {
                    "window" => {
                        opening(&mut s, w, "window", 1500.0);
                    }
                    "joined" => {
                        // A straight wall from the bad curve's start.
                        let a = tr.apply(Point3::new(0.0, 0.0, 0.0));
                        let b = tr.apply(Point3::new(0.0, -3000.0, 0.0));
                        run(
                            &mut s,
                            "create_wall",
                            json!({"start": p(a.x, a.y, 0.0), "end": p(b.x, b.y, 0.0), "height": H}),
                        );
                    }
                    _ => {}
                }
                let c = regenerated_with_curve(&s, w, bad);
                assert!(!c.is_empty(), "{at} / {case}: refused");
                codes.push(c);
            }
            assert!(codes.iter().all(|c| *c == codes[0]), "{at}: {codes:?}");
        }
    }
}

/// A session opened on a document holding one full-circle wall of radius
/// 5 m placed by `deg` / `x0` (no tool draws a closed wall; files hold
/// them): (session, wall, its curve).
fn ring_wall(deg: f64, x0: f64) -> (Session, ElementId, Curve) {
    let mut s = session();
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(x0, 0.0, 0.0), "end": p(x0 + 4000.0, 0.0, 0.0), "height": H}),
    ));
    let (sn, cs) = Angle::from_deg(deg).rad().sin_cos();
    let pl = crate::geom::Plane::from_frame(
        Point3::new(x0, 0.0, 0.0),
        Vec3::new(cs, sn, 0.0),
        Vec3::new(-sn, cs, 0.0),
    )
    .expect("plane");
    let curve = Curve::Arc(crate::geom::Arc::circle(pl, 5000.0).expect("circle"));
    let mut doc = s.doc().clone();
    let mut e = doc.get(w).expect("wall").clone();
    if let crate::model::ElementBody::Wall(wall) = &mut e.body {
        wall.curve = curve.clone();
    }
    doc.put(e);
    for (id, b) in crate::model::generate::regenerate(&doc).updates {
        let mut e = doc.get(id).expect("element").clone();
        crate::model::generate::set_geometry(&mut e, b);
        doc.put(e);
    }
    let s = Session::new(doc, Box::new(SequentialIds::new(1_765_000_000_000)));
    assert!(wall_curve(&s, w).is_closed());
    (s, w, curve)
}

#[test]
fn doors_straddling_the_seam_of_a_full_circle_wall_are_one_opening() {
    for (deg, x0) in PLACEMENTS {
        let (s0, w, c) = ring_wall(deg, x0);
        let len = c.length();
        let v0 = solid_volume(&s0, w);
        // Centred on the seam, mostly before / after it, a jamb on it, and
        // a position past the length or before 0 (taken modulo the length).
        for pos in [
            0.0,
            300.0,
            len - 300.0,
            450.0,
            len - 450.0,
            len + 300.0,
            -300.0,
        ] {
            let at = format!("{deg}° / {x0} / {pos:.1}");
            let mut s = Session::new(
                s0.doc().clone(),
                Box::new(SequentialIds::new(1_766_000_000_000)),
            );
            let door = opening(&mut s, w, "door", pos);
            let cut = v0 - solid_volume(&s, w);
            // The same door half a turn away (same facet alignment: the
            // ring has an even number of facets) cuts the same volume.
            let mut far = Session::new(
                s0.doc().clone(),
                Box::new(SequentialIds::new(1_767_000_000_000)),
            );
            opening(&mut far, w, "door", pos.rem_euclid(len) + len * 0.5);
            let cut_far = v0 - solid_volume(&far, w);
            assert!(
                (cut - cut_far).abs() / cut_far < 1e-6,
                "{at}: {cut} vs {cut_far} half a turn away"
            );
            // 1 %: the cut body's jamb stations lie on the circle, between
            // the uncut ring's facet points (a missing piece is ~50 %).
            let exact = 900.0 * 2100.0 * T;
            assert!(
                (cut - exact).abs() / exact < 0.01,
                "{at}: cut {cut} vs {exact}"
            );
            // Both jambs cut, one each side of the seam.
            let uc = pos.rem_euclid(len);
            let mut corners = Vec::new();
            for u in [uc - 450.0, uc + 450.0] {
                corners.extend(jamb(&c, u.rem_euclid(len), 0.0, 2100.0));
            }
            assert_vertices(&s, w, &corners, &at);
            // One instance, rigid at the wrapped centre station.
            let instances = s
                .doc()
                .elements()
                .filter(|e| e.as_family_instance().is_some())
                .count();
            assert_eq!(instances, 1, "{at}");
            let fi = s
                .doc()
                .get(door)
                .and_then(|e| e.as_family_instance())
                .expect("instance")
                .clone();
            let (q, d, _) = frame(&c, uc);
            assert!(
                fi.point.distance_to(q) <= tol::VERTEX_TOL,
                "{at}: {:?} vs {q:?}",
                fi.point
            );
            assert!(
                hand_of(Vec3::Z, fi.rotation).dot(d) > 1.0 - 1e-9,
                "{at}: hand"
            );
        }
    }
}

#[test]
fn checks_on_a_full_circle_wall_use_the_wrapped_range() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let (mut s, w, c) = ring_wall(deg, x0);
        let len = c.length();
        // A door just before the seam; a window across it overlaps it.
        opening(&mut s, w, "door", len - 600.0);
        let win = |pos: f64| json!({"wall": w, "kind": "window", "position": pos});
        refused(
            &mut s,
            "create_opening",
            win(300.0),
            "ferro.opening.overlap",
        );
        // 650 mm clear of the door across the seam: fine.
        opening_with(&mut s, win(1100.0));
        // Too tall across the seam.
        refused(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "window", "position": len * 0.5, "height": H}),
            "ferro.opening.too_tall",
        );
        // An opening as long as the wall, or within the margin of it,
        // meets itself across the seam.
        let (mut s, w, _) = ring_wall(deg, x0);
        for width in [len, len - 0.5] {
            refused(
                &mut s,
                "create_opening",
                json!({"wall": w, "kind": "window", "position": 0.0, "width": width}),
                "ferro.opening.overlap",
            );
        }
        // Most of the ring, across the seam: one cut in two pieces.
        let v0 = solid_volume(&s, w);
        opening_with(
            &mut s,
            json!({"wall": w, "kind": "window", "position": 0.0, "width": len - 2000.0}),
        );
        let cut = v0 - solid_volume(&s, w);
        let exact = (len - 2000.0) * 1200.0 * T;
        assert!(
            (cut - exact).abs() / exact < 0.01,
            "{at}: cut {cut} vs {exact}"
        );
    }
}

#[test]
fn openings_a_margin_apart_across_the_seam_of_a_full_circle_wall() {
    for (deg, x0) in PLACEMENTS {
        let (s0, w, c) = ring_wall(deg, x0);
        let len = c.length();
        for gap in [1.0, 1.0 + 1e-3, 1.0 - 1e-3] {
            // The gap on the seam, then one door across the seam and the
            // gap just after it.
            for (pa, pb) in [
                (len - gap * 0.5 - 450.0, gap * 0.5 + 450.0),
                (0.0, 450.0 + gap + 450.0),
            ] {
                let at = format!("{deg}° / {x0} / gap {gap} / {pa:.1}");
                let mut s = Session::new(
                    s0.doc().clone(),
                    Box::new(SequentialIds::new(1_768_000_000_000)),
                );
                opening(&mut s, w, "door", pa);
                let second = json!({"wall": w, "kind": "door", "position": pb});
                if gap < 1.0 {
                    refused(&mut s, "create_opening", second, "ferro.opening.overlap");
                    continue;
                }
                opening_with(&mut s, second);
                geometry(&s, w).validate_solid().expect("closed solid");
                let mut corners = Vec::new();
                for u in [pa - 450.0, pa + 450.0, pb - 450.0, pb + 450.0] {
                    corners.extend(jamb(&c, u.rem_euclid(len), 0.0, 2100.0));
                }
                assert_vertices(&s, w, &corners, &at);
            }
        }
    }
}

//! Wall-end joins of arc and NURBS walls (ADR 0001 amendment 2,
//! M7-7.11.18) through the tool path, at 0° / 30° / 45° and 5 km from the
//! origin: L mitres and butts with straight and arc walls, T-joins onto a
//! curved wall, corners at the exact face intersections shared by both
//! bodies, one undo step per join edit, and the square ends of the
//! tangent-continuous, near-parallel and far-apart cases.

use super::scenario_common_tests::*;
use super::*;
use crate::geom::Curve;
use crate::math::{tol, Angle, Point2, Point3, Transform, UnitVec3, Vec3};
use crate::model::generate::{plan_walls, wall_layout, WallLayout};
use crate::model::join::{wall_ends, EndCorners};
use crate::model::ElementId;
use serde_json::{json, Value};

const PLACEMENTS: [(f64, f64); 4] = [(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (30.0, 5_000_000.0)];
const H: f64 = 3000.0;

fn placed(deg: f64, x0: f64) -> Transform {
    Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
        .then(&Transform::translation(Vec3::new(x0, 0.0, 0.0)))
}

fn jp(t: &Transform, x: f64, y: f64) -> Value {
    let q = t.apply(Point3::new(x, y, 0.0));
    p(q.x, q.y, q.z)
}

const ARCH: [(f64, f64); 4] = [
    (0.0, 0.0),
    (2000.0, 1500.0),
    (4000.0, 1200.0),
    (6000.0, 0.0),
];

/// A NURBS wall on a model curve through `pts` placed by `t`: (curve, wall).
fn nurbs_wall(s: &mut Session, t: &Transform, pts: &[(f64, f64)]) -> (ElementId, ElementId) {
    let through: Vec<Value> = pts.iter().map(|&(x, y)| jp(t, x, y)).collect();
    let c = id(&run(
        s,
        "create_model_curve",
        json!({"through_points": through, "degree": 3}),
    ));
    let w = straight(s, t, (0.0, -9000.0), (4000.0, -9000.0));
    let o = run(
        s,
        "create_relationship",
        json!({"kind": "drive", "elements": [c, w]}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert!(matches!(layout(s, w).curve, Curve::Nurbs(_)));
    (c, w)
}

fn straight(s: &mut Session, t: &Transform, a: (f64, f64), b: (f64, f64)) -> ElementId {
    id(&run(
        s,
        "create_wall",
        json!({"start": jp(t, a.0, a.1), "end": jp(t, b.0, b.1), "height": H}),
    ))
}

fn arc(s: &mut Session, t: &Transform, a: (f64, f64), m: (f64, f64), b: (f64, f64)) -> ElementId {
    id(&run(
        s,
        "create_arc_wall",
        json!({"start": jp(t, a.0, a.1), "mid": jp(t, m.0, m.1), "end": jp(t, b.0, b.1), "height": H}),
    ))
}

fn layout(s: &Session, w: ElementId) -> WallLayout {
    let e = s.doc().get(w).expect("wall");
    wall_layout(s.doc(), e, e.as_wall().expect("wall")).expect("layout")
}

/// The inferred corners of `w`'s end `k` (0 = start).
fn corners(s: &Session, w: ElementId, k: usize) -> Option<EndCorners> {
    wall_ends(s.doc(), &plan_walls(s.doc())).corners[&w][k]
}

fn solid(s: &Session, w: ElementId) -> crate::topo::Body {
    let g = geometry(s, w);
    g.validate_solid().expect("valid solid");
    g
}

/// Signed offset of plan point `q` from `w`'s location curve (left +).
fn offset_from(lay: &WallLayout, q: Point2) -> f64 {
    let u = lay.station_of(q).expect("station");
    let (p, _, n) = lay.station(u).expect("frame");
    (q - p).dot(n)
}

/// The corner lies on face `off` of `w` within `VERTEX_TOL`.
fn on_face(lay: &WallLayout, q: Point2, off: f64, at: &str) {
    let o = offset_from(lay, q);
    assert!(
        (o - off).abs() <= tol::VERTEX_TOL,
        "{at}: offset {o} vs {off}"
    );
}

/// Both bodies have vertices at the two corners, bottom and top.
fn shared(s: &Session, walls: &[ElementId], c: EndCorners, at: &str) {
    for w in walls {
        let g = solid(s, *w);
        for q in [c.0, c.1] {
            for z in [0.0, H] {
                let want = Point3::new(q.x, q.y, z);
                let d = g
                    .vertices()
                    .map(|(_, v)| v.distance_to(want))
                    .fold(f64::INFINITY, f64::min);
                assert!(
                    d <= tol::VERTEX_TOL,
                    "{at}: wall {w} misses {want:?} by {d}"
                );
            }
        }
    }
}

/// Every vertex of `w` lies on the side of the line through the corners
/// given by `sign` (non-overlapping bodies), within `VERTEX_TOL`.
fn one_side(s: &Session, w: ElementId, c: EndCorners, sign: f64, at: &str) {
    let d = c.1 - c.0;
    let n = Point2::new(-d.y, d.x);
    let n = crate::math::Vec2::new(n.x, n.y) * (1.0 / d.length());
    for (_, v) in solid(s, w).vertices() {
        let k = (Point2::new(v.x, v.y) - c.0).dot(n) * sign;
        assert!(
            k >= -tol::VERTEX_TOL,
            "{at}: wall {w} crosses the joint by {k}"
        );
    }
}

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

/// The two walls of an L at `c` lie on opposite sides of its mitre.
fn opposite(s: &Session, a: ElementId, b: ElementId, c: EndCorners, at: &str) {
    let (va, vb) = (solid(s, a), solid(s, b));
    let d = c.1 - c.0;
    let n = crate::math::Vec2::new(-d.y, d.x) * (1.0 / d.length());
    let side = |g: &crate::topo::Body| {
        g.vertices()
            .map(|(_, v)| (Point2::new(v.x, v.y) - c.0).dot(n))
            .fold(0.0, |m: f64, k| if k.abs() > m.abs() { k } else { m })
    };
    let sign = side(&va).signum();
    assert!(side(&vb).signum() == -sign, "{at}: both walls on one side");
    one_side(s, a, c, sign, at);
    one_side(s, b, c, -sign, at);
}

#[test]
fn a_nurbs_wall_mitres_with_a_straight_wall() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        let before = geometry(&s, n);
        let w = id(&one_step(
            &mut s,
            "create_wall",
            json!({"start": jp(&tr, 6000.0, 0.0), "end": jp(&tr, 6000.0, -3000.0), "height": H}),
        ));
        assert_ne!(geometry(&s, n), before, "{at}: the NURBS wall regenerates");
        let c = corners(&s, n, 1).expect("NURBS end mitred");
        assert!(corners(&s, w, 0).is_some(), "{at}: straight start mitred");
        let ln = layout(&s, n);
        let lw = layout(&s, w);
        // NURBS end: the exterior corner on its exterior face and on the
        // straight wall's interior face (an L turns the faces).
        on_face(&ln, c.0, ln.ext, &at);
        on_face(&ln, c.1, ln.int, &at);
        for q in [c.0, c.1] {
            let o = offset_from(&lw, q);
            assert!(
                (o - lw.ext).abs() <= tol::VERTEX_TOL || (o - lw.int).abs() <= tol::VERTEX_TOL,
                "{at}: corner on a straight face ({o})"
            );
        }
        shared(&s, &[n, w], c, &at);
        opposite(&s, n, w, c, &at);
    }
}

#[test]
fn a_nurbs_wall_mitres_with_an_arc_wall() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        // An arc wall leaving the NURBS end and bending away (166°, not a
        // multiple of 7.5°).
        let a = arc(
            &mut s,
            &tr,
            (6000.0, 0.0),
            (7400.0, -2300.0),
            (6300.0, -4600.0),
        );
        let c = corners(&s, n, 1).expect("NURBS end mitred");
        let c2 = corners(&s, a, 0).expect("arc start mitred");
        assert!(
            c.0.distance_to(c2.1) <= tol::VERTEX_TOL && c.1.distance_to(c2.0) <= tol::VERTEX_TOL
                || c.0.distance_to(c2.0) <= tol::VERTEX_TOL
                    && c.1.distance_to(c2.1) <= tol::VERTEX_TOL,
            "{at}: one pair of corners: {c:?} / {c2:?}"
        );
        let (ln, la) = (layout(&s, n), layout(&s, a));
        on_face(&ln, c.0, ln.ext, &at);
        on_face(&ln, c.1, ln.int, &at);
        on_face(&la, c2.0, la.ext, &at);
        on_face(&la, c2.1, la.int, &at);
        shared(&s, &[n, a], c, &at);
        opposite(&s, n, a, c, &at);
    }
}

#[test]
fn a_join_row_butts_and_disallow_squares_in_one_step() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        let w = straight(&mut s, &tr, (6000.0, 0.0), (6000.0, -3000.0));
        let mitre = (geometry(&s, n), geometry(&s, w));
        // Butt: the straight wall runs through, the NURBS wall stops at it.
        one_step(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [w, n]}),
        );
        assert_ne!(geometry(&s, n), mitre.0, "{at}: NURBS wall regenerated");
        assert_ne!(geometry(&s, w), mitre.1, "{at}: straight wall regenerated");
        let c = corners(&s, n, 1).expect("butt");
        let lw = layout(&s, w);
        let (oe, oi) = (offset_from(&lw, c.0), offset_from(&lw, c.1));
        assert!((oe - oi).abs() <= tol::VERTEX_TOL, "{at}: both on one face");
        assert!(
            (oe - lw.ext).abs() <= tol::VERTEX_TOL || (oe - lw.int).abs() <= tol::VERTEX_TOL,
            "{at}: on a face of the through wall ({oe})"
        );
        let ln = layout(&s, n);
        on_face(&ln, c.0, ln.ext, &at);
        on_face(&ln, c.1, ln.int, &at);
        solid(&s, n);
        solid(&s, w);
        // Disallow at the NURBS end: both ends square, one step.
        one_step(
            &mut s,
            "set_wall",
            json!({"wall": n, "join_end": "disallow"}),
        );
        assert!(
            corners(&s, n, 1).is_none() && corners(&s, w, 0).is_none(),
            "{at}"
        );
        solid(&s, n);
        solid(&s, w);
    }
}

#[test]
fn a_straight_wall_tees_onto_a_nurbs_wall() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        let through = geometry(&s, n);
        let ln = layout(&s, n);
        let u = ln.length() * 0.4;
        let (p0, _, nn) = ln.station(u).expect("frame");
        // A stem leaving the exterior (left) side, square to the curve.
        let (q0, q1) = (p0, p0 + nn * 3000.0);
        let back = tr.inverse().expect("inverse");
        let local = |q: Point2| {
            let r = back.apply(Point3::new(q.x, q.y, 0.0));
            (r.x, r.y)
        };
        let stem = straight(&mut s, &tr, local(q0), local(q1));
        assert_eq!(
            geometry(&s, n),
            through,
            "{at}: the through wall is not cut"
        );
        let c = corners(&s, stem, 0).expect("T");
        on_face(&ln, c.0, ln.ext, &at);
        on_face(&ln, c.1, ln.ext, &at);
        for (_, v) in solid(&s, stem).vertices() {
            let o = offset_from(&ln, Point2::new(v.x, v.y));
            assert!(
                o >= ln.ext - tol::VERTEX_TOL,
                "{at}: the stem enters the wall ({o})"
            );
        }
    }
}

#[test]
fn an_arc_wall_tees_onto_a_straight_wall_and_mitres_with_one() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let base = straight(&mut s, &tr, (-3000.0, 0.0), (6000.0, 0.0));
        let a = arc(&mut s, &tr, (0.0, 0.0), (1700.0, 1100.0), (3100.0, 2900.0));
        let c = corners(&s, a, 0).expect("arc start on the straight wall: T");
        let lb = layout(&s, base);
        let (oe, oi) = (offset_from(&lb, c.0), offset_from(&lb, c.1));
        assert!((oe - lb.ext).abs() <= tol::VERTEX_TOL, "{at}: {oe}");
        assert!((oi - lb.ext).abs() <= tol::VERTEX_TOL, "{at}: {oi}");
        let la = layout(&s, a);
        on_face(&la, c.0, la.ext, &at);
        on_face(&la, c.1, la.int, &at);
        solid(&s, a);
        // An L at the arc's end with a straight wall.
        let w = straight(&mut s, &tr, (3100.0, 2900.0), (6000.0, 3500.0));
        let c = corners(&s, a, 1).expect("L");
        shared(&s, &[a, w], c, &at);
        opposite(&s, a, w, c, &at);
    }
}

#[test]
fn tangent_and_near_parallel_ends_stay_square() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        let ln = layout(&s, n);
        let (pe, de, _) = ln.station(ln.length()).expect("end");
        let back = tr.inverse().expect("inverse");
        let local = |q: Point2| {
            let r = back.apply(Point3::new(q.x, q.y, 0.0));
            (r.x, r.y)
        };
        // Tangent-continuous: a straight wall along the end tangent.
        let w = straight(&mut s, &tr, local(pe), local(pe + de * 3000.0));
        assert!(
            corners(&s, n, 1).is_none() && corners(&s, w, 0).is_none(),
            "{at}"
        );
        let (gn, gw) = (solid(&s, n), solid(&s, w));
        // The two square ends coincide: the faces line up.
        let ends: Vec<Point3> = [ln.ext, ln.int]
            .iter()
            .map(|off| {
                let q = pe + crate::math::Vec2::new(-de.y, de.x) * *off;
                Point3::new(q.x, q.y, 0.0)
            })
            .collect();
        for q in &ends {
            for g in [&gn, &gw] {
                assert!(
                    g.vertices()
                        .any(|(_, v)| v.distance_to(*q) <= tol::VERTEX_TOL),
                    "{at}: square end at {q:?}"
                );
            }
        }
        // Near-parallel: 0.02° off the tangent.
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
        let r = Angle::from_deg(0.02).rad();
        let dd = crate::math::Vec2::new(
            de.x * r.cos() - de.y * r.sin(),
            de.x * r.sin() + de.y * r.cos(),
        );
        let w = straight(&mut s, &tr, local(pe), local(pe + dd * 3000.0));
        assert!(
            corners(&s, n, 1).is_none() && corners(&s, w, 0).is_none(),
            "{at}"
        );
        solid(&s, n);
        solid(&s, w);
    }
}

#[test]
fn the_join_distance_edge_is_join_tol() {
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        for (gap, joins) in [(0.99, true), (1.01, false)] {
            let mut s = session();
            let (_, n) = nurbs_wall(&mut s, &tr, &ARCH);
            let w = straight(&mut s, &tr, (6000.0 + gap, 0.0), (6000.0 + gap, -3000.0));
            assert_eq!(corners(&s, n, 1).is_some(), joins, "{at}: gap {gap}");
            assert_eq!(corners(&s, w, 0).is_some(), joins, "{at}: gap {gap}");
            solid(&s, n);
            solid(&s, w);
        }
    }
}

#[test]
fn a_40_m_nurbs_wall_joins_at_its_far_end() {
    let long = [
        (0.0, 0.0),
        (10000.0, 3000.0),
        (20000.0, -2000.0),
        (30000.0, 2500.0),
        (40000.0, 0.0),
    ];
    for (deg, x0) in PLACEMENTS {
        let at = format!("{deg}° / {x0}");
        let tr = placed(deg, x0);
        let mut s = session();
        let (_, n) = nurbs_wall(&mut s, &tr, &long);
        assert!(layout(&s, n).length() > 40000.0, "{at}");
        let w = straight(&mut s, &tr, (40000.0, 0.0), (40000.0, -3000.0));
        let c = corners(&s, n, 1).expect("far end mitred, not square");
        let ln = layout(&s, n);
        on_face(&ln, c.0, ln.ext, &at);
        on_face(&ln, c.1, ln.int, &at);
        shared(&s, &[n, w], c, &at);
        opposite(&s, n, w, c, &at);
    }
}

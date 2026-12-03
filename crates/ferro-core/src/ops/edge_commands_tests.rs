//! `soften_edges`, `hide_edges`, `merge_coplanar_faces`, `create_faces`
//! (M7-24.12.1, ADR 0030 amendment 4): one transaction each, refusals
//! change nothing, undo restores the exact document.

use super::scenario_common_tests::*;
use super::*;
use crate::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use crate::model::{ElementBody, ElementId, Form};
use crate::topo::{Body, EdgeId, FaceId, FaceSpec, VertexId};
use serde_json::json;

/// Turned `deg` about Z, then moved `far` along x and y.
fn place(deg: f64, far: f64) -> Transform {
    Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    )
    .then(&Transform::translation(Vec3::new(far, far, 0.0)))
}

/// The placements every test runs at.
const PLACES: [(f64, f64); 3] = [(0.0, 0.0), (30.0, 0.0), (45.0, 5.0e6)];

/// A session holding one Form whose body is `body`.
fn with_form(body: Body) -> (Session, ElementId) {
    let mut s = session();
    let e = boxed(&mut s, [0.0; 3], 10.0, 10.0, 10.0);
    let mut doc = s.doc().clone();
    let mut el = doc.get(e).cloned().expect("the box");
    el.body = ElementBody::Form(Form::new(body));
    doc.put(el);
    (
        Session::new(doc, Box::new(SequentialIds::new(1_765_000_000_000))),
        e,
    )
}

/// Faces of a box `w × d × h` at the origin as point-index loops (outward).
const BOX_FACES: [[usize; 4]; 6] = [
    [0, 3, 2, 1],
    [4, 5, 6, 7],
    [0, 1, 5, 4],
    [1, 2, 6, 5],
    [2, 3, 7, 6],
    [3, 0, 4, 7],
];

fn box_points(w: f64, d: f64, h: f64) -> Vec<Point3> {
    let mut pts = Vec::new();
    for z in [0.0, h] {
        for (x, y) in [(0.0, 0.0), (w, 0.0), (w, d), (0.0, d)] {
            pts.push(Point3::new(x, y, z));
        }
    }
    pts
}

/// A box body `w × d × h`, faces in `BOX_FACES` order minus `skip`, placed.
fn box_body(w: f64, d: f64, h: f64, skip: &[usize], t: &Transform) -> Body {
    let faces: Vec<Vec<usize>> = BOX_FACES
        .iter()
        .enumerate()
        .filter(|(i, _)| !skip.contains(i))
        .map(|(_, f)| f.to_vec())
        .collect();
    let (mut b, _) = Body::from_polygons(&box_points(w, d, h), &faces).expect("box");
    b.transform(t);
    b
}

/// A prism over a regular `n`-gon of radius `r`, height `h`, placed.
fn prism(n: usize, r: f64, h: f64, t: &Transform) -> Body {
    let mut pts = Vec::new();
    for z in [0.0, h] {
        for k in 0..n {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            pts.push(Point3::new(r * a.cos(), r * a.sin(), z));
        }
    }
    let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (n..2 * n).collect()];
    for k in 0..n {
        let j = (k + 1) % n;
        faces.push(vec![k, j, n + j, n + k]);
    }
    let (mut b, _) = Body::from_polygons(&pts, &faces).expect("prism");
    b.transform(t);
    b
}

/// The edge between the two points (within 1 mm).
fn edge_at(b: &Body, a: Point3, c: Point3) -> EdgeId {
    b.edges()
        .find(|(_, p, q)| {
            (p.distance_to(a) < 1.0 && q.distance_to(c) < 1.0)
                || (p.distance_to(c) < 1.0 && q.distance_to(a) < 1.0)
        })
        .map(|(e, _, _)| e)
        .unwrap_or_else(|| panic!("no edge {a:?} {c:?}"))
}

/// The prism's vertical (side-to-side) edges, in order around.
fn side_edges(b: &Body, n: usize, r: f64, h: f64, t: &Transform) -> Vec<EdgeId> {
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            let (x, y) = (r * a.cos(), r * a.sin());
            edge_at(
                b,
                t.apply(Point3::new(x, y, 0.0)),
                t.apply(Point3::new(x, y, h)),
            )
        })
        .collect()
}

fn groups(b: &Body) -> Vec<Option<u32>> {
    b.face_ids()
        .map(|f| b.face(f).expect("face").smooth_group)
        .collect()
}

fn edge_ids(v: &serde_json::Value) -> Vec<EdgeId> {
    serde_json::from_value(v.clone()).expect("edge ids")
}

fn face_ids(v: &serde_json::Value) -> Vec<FaceId> {
    serde_json::from_value(v.clone()).expect("face ids")
}

/// Run `tool` and check that undo gives back the exact document.
fn run_undoable(s: &mut Session, tool: &str, args: serde_json::Value) -> Outcome {
    let before = snapshot(s);
    let o = expect_ok(s, tool, args.clone());
    s.undo().expect("undo");
    assert_eq!(snapshot(s), before, "{tool} {args}: undo byte-equal");
    s.redo().expect("redo");
    o
}

// ------------------------------------------------------------- soften_edges

#[test]
fn soften_edges_joins_faces_into_one_group_and_hard_again_restores_them() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let (n, r, h) = (8, 1000.0, 1500.0);
        let body = prism(n, r, h, &t);
        let start = body.clone();
        let (mut s, e) = with_form(body);
        let sides = side_edges(&start, n, r, h, &t);
        let o = run_undoable(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": sides}),
        );
        assert_eq!(edge_ids(&o.output["edges"]), sides);
        assert!(o.output.get("still_soft").is_none());
        let b = geometry(&s, e);
        assert!(sides.iter().all(|x| b.is_soft(*x)), "{deg}° {far}");
        let g = groups(&b);
        // Top and bottom stay hard; the eight sides are one group.
        assert_eq!(g.iter().filter(|x| x.is_none()).count(), 2, "{g:?}");
        let side_group = g.iter().flatten().next().copied();
        assert!(g.iter().flatten().all(|x| Some(*x) == side_group), "{g:?}");
        // One seam made hard: the ring still joins its faces.
        let o = run_undoable(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": [sides[0]], "soft": false}),
        );
        assert_eq!(edge_ids(&o.output["still_soft"]), vec![sides[0]]);
        let b = geometry(&s, e);
        assert!(!b.is_soft(sides[0]) && b.is_soft(sides[1]));
        // A second seam splits the ring in two groups.
        let o = run_undoable(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": [sides[4]], "soft": false}),
        );
        assert_eq!(edge_ids(&o.output["still_soft"]), Vec::<EdgeId>::new());
        let g = groups(&geometry(&s, e));
        let mut distinct: Vec<u32> = g.iter().flatten().copied().collect();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 2, "{g:?}");
        // All hard again: the body is the one we started with.
        run_undoable(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": sides, "soft": false}),
        );
        assert_eq!(geometry(&s, e), start, "{deg}° {far}: groups restored");
        assert_eq!(s.undo_depth(), 4);
    }
}

#[test]
fn soften_edges_refusals_change_nothing() {
    let t = place(30.0, 5.0e6);
    // An open box (no top): its rim edges have one face.
    let (mut s, e) = with_form(box_body(1000.0, 1000.0, 1000.0, &[1], &t));
    let b = geometry(&s, e);
    let rim = edge_at(
        &b,
        t.apply(Point3::new(0.0, 0.0, 1000.0)),
        t.apply(Point3::new(1000.0, 0.0, 1000.0)),
    );
    let side = edge_at(
        &b,
        t.apply(Point3::new(0.0, 0.0, 0.0)),
        t.apply(Point3::new(0.0, 0.0, 1000.0)),
    );
    let bad = "ferro.model.invalid_parameter_value";
    expect_code(
        &mut s,
        "soften_edges",
        json!({"element": e, "edges": [side, rim]}),
        bad,
    );
    expect_code(
        &mut s,
        "soften_edges",
        json!({"element": e, "edges": []}),
        bad,
    );
    expect_code(
        &mut s,
        "soften_edges",
        json!({"element": e, "edges": [999_999]}),
        "ferro.topo.not_found",
    );
    expect_code(
        &mut s,
        "hide_edges",
        json!({"element": e, "edges": [999_999]}),
        "ferro.topo.not_found",
    );
    expect_code(
        &mut s,
        "hide_edges",
        json!({"element": e, "edges": []}),
        bad,
    );
    let level = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L", "elevation": 0}),
    ));
    expect_code(
        &mut s,
        "soften_edges",
        json!({"element": level, "edges": [side]}),
        "ferro.model.not_a_form",
    );
    assert_eq!(s.undo_depth(), 1, "only the level");
}

// --------------------------------------------------------------- hide_edges

#[test]
fn hide_edges_flags_edges_and_soft_and_hidden_exclude_each_other() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let (mut s, e) = with_form(box_body(2000.0, 1000.0, 1000.0, &[], &t));
        let b = geometry(&s, e);
        let at = |x, y, z| t.apply(Point3::new(x, y, z));
        let front_top = edge_at(&b, at(0.0, 0.0, 1000.0), at(2000.0, 0.0, 1000.0));
        let corner = edge_at(&b, at(0.0, 0.0, 0.0), at(0.0, 0.0, 1000.0));
        run_undoable(
            &mut s,
            "hide_edges",
            json!({"element": e, "edges": [front_top]}),
        );
        let b = geometry(&s, e);
        assert!(b.is_hidden(front_top), "{deg}° {far}");
        assert_eq!((b.edge_count(), b.face_count()), (12, 6), "still counted");
        // Softening a hidden edge shows it; hiding a soft edge hardens it.
        run_undoable(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": [front_top, corner]}),
        );
        let b = geometry(&s, e);
        assert!(b.is_soft(front_top) && !b.is_hidden(front_top));
        run_undoable(
            &mut s,
            "hide_edges",
            json!({"element": e, "edges": [corner]}),
        );
        let b = geometry(&s, e);
        assert!(b.is_hidden(corner) && !b.is_soft(corner) && b.is_soft(front_top));
        run_undoable(
            &mut s,
            "hide_edges",
            json!({"element": e, "edges": [corner], "hidden": false}),
        );
        assert!(!geometry(&s, e).is_hidden(corner));
    }
}

#[test]
fn a_hidden_edge_keeps_its_flag_while_its_id_lives_and_comes_back_visible_when_renumbered() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let at = |x, y, z| t.apply(Point3::new(x, y, z));
        let (mut s, e) = with_form(box_body(2000.0, 1000.0, 1000.0, &[], &t));
        let b = geometry(&s, e);
        let bottom_front = edge_at(&b, at(0.0, 0.0, 0.0), at(2000.0, 0.0, 0.0));
        let top_back = edge_at(&b, at(0.0, 1000.0, 1000.0), at(2000.0, 1000.0, 1000.0));
        expect_ok(
            &mut s,
            "hide_edges",
            json!({"element": e, "edges": [bottom_front, top_back]}),
        );
        // Push the front face (a neighbour of the bottom-front edge) 300 out:
        // the front keeps its id, and so does the edge.
        let front = face_towards(&geometry(&s, e), t.apply_vec(Vec3::new(0.0, -1.0, 0.0)));
        expect_ok(
            &mut s,
            "push_pull_face",
            json!({"element": e, "face": front, "distance": 300}),
        );
        let b = geometry(&s, e);
        b.validate_solid().expect("solid");
        assert!(b.face(front).is_ok(), "front kept");
        assert!(
            b.is_hidden(bottom_front),
            "{deg}° {far}: kept id keeps the flag"
        );
        // Split the top with a line across it, then erase that line: the
        // top-back edge is split in two by the line's end, so its id is gone
        // and the pieces are new edges, not hidden.
        let top = face_towards(&b, Vec3::Z);
        expect_ok(
            &mut s,
            "imprint_face",
            json!({"element": e, "face": top, "points": [at(800.0, -300.0, 1000.0), at(800.0, 1000.0, 1000.0)]}),
        );
        let b = geometry(&s, e);
        assert!(b.edge_faces(top_back).is_none(), "{deg}° {far}: renumbered");
        assert_eq!(b.hidden_edges().count(), 1, "only the bottom-front edge");
        let line = edge_at(&b, at(800.0, -300.0, 1000.0), at(800.0, 1000.0, 1000.0));
        expect_ok(
            &mut s,
            "erase_edges",
            json!({"element": e, "edges": [line]}),
        );
        let b = geometry(&s, e);
        assert!(b.is_hidden(bottom_front));
        assert!(b.hidden_edges().all(|x| x == bottom_front), "{deg}° {far}");
    }
}

// ----------------------------------------------------- merge_coplanar_faces

#[test]
fn merge_coplanar_faces_on_an_imprinted_box_gives_six_faces_again() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let at = |x, y, z| t.apply(Point3::new(x, y, z));
        let (mut s, e) = with_form(box_body(2000.0, 1000.0, 1000.0, &[], &t));
        let start = geometry(&s, e);
        let top = face_towards(&start, Vec3::Z);
        let front = face_towards(&start, t.apply_vec(Vec3::new(0.0, -1.0, 0.0)));
        // A line across the top, nearer one end, and a rectangle on the front.
        expect_ok(
            &mut s,
            "imprint_face",
            json!({"element": e, "face": top, "points": [at(600.0, 0.0, 1000.0), at(600.0, 1000.0, 1000.0)]}),
        );
        expect_ok(
            &mut s,
            "imprint_face",
            json!({"element": e, "face": front, "closed": true, "points": [
                at(500.0, 0.0, 200.0), at(1500.0, 0.0, 200.0), at(1500.0, 0.0, 700.0), at(500.0, 0.0, 700.0)]}),
        );
        let split = geometry(&s, e);
        assert_eq!(split.face_count(), 8);
        let o = run_undoable(&mut s, "merge_coplanar_faces", json!({"element": e}));
        let b = geometry(&s, e);
        b.validate_solid().expect("solid");
        assert_eq!(
            (b.face_count(), b.edge_count(), b.vertex_count()),
            (6, 12, 8),
            "{deg}° {far}"
        );
        assert!(((b.volume() - 2.0e9) / 2.0e9).abs() < 1e-9);
        // The larger piece of each kept its id: the top and the front.
        let mut merged = face_ids(&o.output["faces"]);
        merged.sort();
        let mut want = vec![top, front];
        want.sort();
        assert_eq!(merged, want, "{deg}° {far}");
        let deleted = face_ids(&o.output["lineage"]["deleted"]);
        assert_eq!(deleted.len(), 2);
        assert!(deleted
            .iter()
            .all(|f| split.face(*f).is_ok() && b.face(*f).is_err()));
        // Nothing left to merge: no change, no undo step.
        let depth = s.undo_depth();
        let before = snapshot(&s);
        let o = expect_ok(&mut s, "merge_coplanar_faces", json!({"element": e}));
        assert_eq!(face_ids(&o.output["faces"]), Vec::<FaceId>::new());
        assert_eq!(snapshot(&s), before);
        assert_eq!(s.undo_depth(), depth, "{deg}° {far}: no undo step");
    }
}

#[test]
fn merge_coplanar_faces_with_faces_merges_only_among_them_and_keeps_open_edges() {
    let t = place(45.0, 5.0e6);
    let at = |x, y, z| t.apply(Point3::new(x, y, z));
    // No top: four open edges.
    let (mut s, e) = with_form(box_body(2000.0, 1000.0, 1000.0, &[1], &t));
    let open = |b: &Body| {
        b.edges()
            .filter(|(x, _, _)| matches!(b.edge_faces(*x), Some([_, None]) | Some([None, _])))
            .count()
    };
    let b = geometry(&s, e);
    assert_eq!(open(&b), 4);
    let front = face_towards(&b, t.apply_vec(Vec3::new(0.0, -1.0, 0.0)));
    let bottom = face_towards(&b, -Vec3::Z);
    expect_ok(
        &mut s,
        "imprint_face",
        json!({"element": e, "face": front, "points": [at(700.0, 0.0, 0.0), at(700.0, 0.0, 1000.0)]}),
    );
    expect_ok(
        &mut s,
        "imprint_face",
        json!({"element": e, "face": bottom, "points": [at(900.0, 0.0, 0.0), at(900.0, 1000.0, 0.0)]}),
    );
    assert_eq!(geometry(&s, e).face_count(), 7);
    // Only the front pieces.
    let b = geometry(&s, e);
    let fronts: Vec<FaceId> = b
        .face_ids()
        .filter(|f| {
            b.face_normal(*f)
                .is_ok_and(|n| n.as_vec().dot(t.apply_vec(Vec3::new(0.0, -1.0, 0.0))) > 0.999)
        })
        .collect();
    assert_eq!(fronts.len(), 2);
    let o = run_undoable(
        &mut s,
        "merge_coplanar_faces",
        json!({"element": e, "faces": fronts}),
    );
    assert_eq!(face_ids(&o.output["faces"]), vec![front]);
    let b = geometry(&s, e);
    assert_eq!(b.face_count(), 6, "the bottom stays split");
    assert_eq!(open(&b), 4, "open edges stay");
    b.validate().expect("valid open body");
    expect_code(
        &mut s,
        "merge_coplanar_faces",
        json!({"element": e, "faces": [999_999]}),
        "ferro.topo.not_found",
    );
}

/// A 2000 × 1000 slab whose top is two faces meeting at x = 1000, the
/// shared edge raised `dz`.
fn kinked_slab(dz: f64, t: &Transform) -> Body {
    let mut b = Body::default();
    let mut v = |x: f64, y: f64, z: f64| b.add_vertex(t.apply(Point3::new(x, y, z)));
    let lo: Vec<VertexId> = [
        (0.0, 0.0),
        (1000.0, 0.0),
        (2000.0, 0.0),
        (2000.0, 1000.0),
        (1000.0, 1000.0),
        (0.0, 1000.0),
    ]
    .iter()
    .map(|(x, y)| v(*x, *y, 0.0))
    .collect();
    let hi: Vec<VertexId> = [
        (0.0, 0.0, 500.0),
        (1000.0, 0.0, 500.0 + dz),
        (2000.0, 0.0, 500.0),
        (2000.0, 1000.0, 500.0),
        (1000.0, 1000.0, 500.0 + dz),
        (0.0, 1000.0, 500.0),
    ]
    .iter()
    .map(|(x, y, z)| v(*x, *y, *z))
    .collect();
    let mut specs = vec![
        FaceSpec::new(lo.iter().rev().copied().collect()),
        FaceSpec::new(vec![hi[0], hi[1], hi[4], hi[5]]),
        FaceSpec::new(vec![hi[1], hi[2], hi[3], hi[4]]),
    ];
    for k in 0..6 {
        let j = (k + 1) % 6;
        specs.push(FaceSpec::new(vec![lo[k], lo[j], hi[j], hi[k]]));
    }
    let verts = b.vertex_map();
    b.rebuild(verts, specs).expect("slab");
    b
}

#[test]
fn merge_coplanar_faces_at_the_tolerance_edge() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        // 0.0005 mm over 1000 mm is 5e-7 rad: inside ANGLE_TOL (1e-6).
        let (mut s, e) = with_form(kinked_slab(0.0005, &t));
        let o = expect_ok(&mut s, "merge_coplanar_faces", json!({"element": e}));
        assert_eq!(face_ids(&o.output["faces"]).len(), 3, "{deg}° {far}");
        // The top, front and back pieces each become one face.
        let b = geometry(&s, e);
        b.validate_solid().expect("solid");
        assert_eq!(b.face_count(), 6, "{deg}° {far}");
        // 0.005 mm is 5e-6 rad: outside, the top stays two faces.
        let (mut s, e) = with_form(kinked_slab(0.005, &t));
        let o = expect_ok(&mut s, "merge_coplanar_faces", json!({"element": e}));
        let b = geometry(&s, e);
        let tops = b
            .face_ids()
            .filter(|f| b.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
            .count();
        assert_eq!(tops, 2, "{deg}° {far}: {}", o.output);
    }
}

// ------------------------------------------------------------- create_faces

#[test]
fn create_faces_closes_an_open_box_and_refuses_what_is_not_a_loop() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let at = |x, y, z| t.apply(Point3::new(x, y, z));
        let (mut s, e) = with_form(box_body(2000.0, 1000.0, 1000.0, &[1], &t));
        let b = geometry(&s, e);
        let rim: Vec<EdgeId> = [(0.0, 0.0), (2000.0, 0.0), (2000.0, 1000.0), (0.0, 1000.0)]
            .iter()
            .zip([(2000.0, 0.0), (2000.0, 1000.0), (0.0, 1000.0), (0.0, 0.0)])
            .map(|((x0, y0), (x1, y1))| edge_at(&b, at(*x0, *y0, 1000.0), at(x1, y1, 1000.0)))
            .collect();
        let side = edge_at(&b, at(0.0, 0.0, 0.0), at(0.0, 0.0, 1000.0));
        let bad = "ferro.model.invalid_parameter_value";
        let empty = "ferro.kernel.empty_result";
        // Three of four rim edges do not close.
        expect_code(
            &mut s,
            "create_faces",
            json!({"element": e, "edges": &rim[..3]}),
            empty,
        );
        expect_code(
            &mut s,
            "create_faces",
            json!({"element": e, "edges": [side]}),
            bad,
        );
        expect_code(
            &mut s,
            "create_faces",
            json!({"element": e, "edges": [999_999]}),
            "ferro.topo.not_found",
        );
        let o = run_undoable(&mut s, "create_faces", json!({"element": e, "edges": rim}));
        let made = face_ids(&o.output["faces"]);
        assert_eq!(made.len(), 1, "{deg}° {far}");
        let b = geometry(&s, e);
        b.validate_solid().expect("closed again");
        assert!(((b.volume() - 2.0e9) / 2.0e9).abs() < 1e-9);
        let n = b.face_normal(made[0]).expect("normal").as_vec();
        assert!(n.z > 0.999_999, "faces up: {n:?}");
        // A closed solid has no open edge left.
        expect_code(&mut s, "create_faces", json!({"element": e}), empty);
        assert_eq!(s.undo_depth(), 1);
        // A lone sheet's boundary would only double the sheet.
        let sheet = id(&run(
            &mut s,
            "create_rectangle",
            json!({"origin": at(5000.0, 0.0, 0.0), "width": 1000, "depth": 1000}),
        ));
        expect_code(&mut s, "create_faces", json!({"element": sheet}), empty);
    }
}

/// An open crown: four triangles from an apex below to a rim whose second
/// and fourth corners are raised `dz`.
fn crown(dz: f64, t: &Transform) -> Body {
    let pts = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1000.0, 0.0, dz),
        Point3::new(1000.0, 1000.0, 0.0),
        Point3::new(0.0, 1000.0, dz),
        Point3::new(500.0, 500.0, -1000.0),
    ];
    let faces = vec![vec![4, 1, 0], vec![4, 2, 1], vec![4, 3, 2], vec![4, 0, 3]];
    let (mut b, _) = Body::from_polygons(&pts, &faces).expect("crown");
    b.transform(t);
    b
}

#[test]
fn create_faces_skips_a_loop_that_is_not_planar_at_the_tolerance_edge() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        // Two corners 0.008 mm off the plane through the first: inside
        // VERTEX_TOL (0.01 mm).
        let (mut s, e) = with_form(crown(0.008, &t));
        let o = run_undoable(&mut s, "create_faces", json!({"element": e}));
        assert_eq!(face_ids(&o.output["faces"]).len(), 1, "{deg}° {far}");
        geometry(&s, e).validate_solid().expect("closed");
        // 100 mm: skipped and listed, nothing changes, no undo step.
        let (mut s, e) = with_form(crown(100.0, &t));
        let before = snapshot(&s);
        // `with_form` leaves the box's quantities on the element; nothing
        // here changes it, so the document is not re-checked.
        let o = try_run(&mut s, "create_faces", json!({"element": e})).expect("skips");
        assert_eq!(face_ids(&o.output["faces"]), Vec::<FaceId>::new());
        let skipped: Vec<Vec<EdgeId>> =
            serde_json::from_value(o.output["skipped"].clone()).unwrap();
        assert_eq!(skipped.len(), 1);
        assert_eq!(skipped[0].len(), 4);
        assert_eq!(snapshot(&s), before);
        assert_eq!(s.undo_depth(), 0, "{deg}° {far}");
    }
}

/// A square ring 1000 × 1000 with a 400 × 400 hole through it, no top.
fn open_ring(t: &Transform) -> Body {
    let mut b = Body::default();
    let mut v = |x: f64, y: f64, z: f64| b.add_vertex(t.apply(Point3::new(x, y, z)));
    let sq = |lo: f64, hi: f64| [(lo, lo), (hi, lo), (hi, hi), (lo, hi)];
    let ob: Vec<VertexId> = sq(0.0, 1000.0)
        .iter()
        .map(|(x, y)| v(*x, *y, 0.0))
        .collect();
    let ot: Vec<VertexId> = sq(0.0, 1000.0)
        .iter()
        .map(|(x, y)| v(*x, *y, 500.0))
        .collect();
    let ib: Vec<VertexId> = sq(300.0, 700.0)
        .iter()
        .map(|(x, y)| v(*x, *y, 0.0))
        .collect();
    let it: Vec<VertexId> = sq(300.0, 700.0)
        .iter()
        .map(|(x, y)| v(*x, *y, 500.0))
        .collect();
    let mut bottom = FaceSpec::new(ob.iter().rev().copied().collect());
    bottom.holes.push(ib.clone());
    let mut specs = vec![bottom];
    for k in 0..4 {
        let j = (k + 1) % 4;
        specs.push(FaceSpec::new(vec![ob[k], ob[j], ot[j], ot[k]]));
        specs.push(FaceSpec::new(vec![ib[j], ib[k], it[k], it[j]]));
    }
    let verts = b.vertex_map();
    b.rebuild(verts, specs).expect("ring");
    b
}

#[test]
fn create_faces_makes_a_hole_from_a_loop_inside_the_new_face() {
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let (mut s, e) = with_form(open_ring(&t));
        let o = run_undoable(&mut s, "create_faces", json!({"element": e}));
        let made = face_ids(&o.output["faces"]);
        assert_eq!(made.len(), 1, "{deg}° {far}: one face with a hole");
        let b = geometry(&s, e);
        assert_eq!(b.face(made[0]).expect("face").holes.len(), 1);
        b.validate_solid().expect("closed");
        let want = (1000.0 * 1000.0 - 400.0 * 400.0) * 500.0;
        assert!(((b.volume() - want) / want).abs() < 1e-9, "{}", b.volume());
    }
}

#[test]
fn a_fold_softens_its_new_diagonals_and_keeps_a_hardened_seam_hard() {
    let (n, r, h) = (12, 1000.0, 1000.0);
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let (mut s, e) = with_form(prism(n, r, h, &t));
        let sides = side_edges(&geometry(&s, e), n, r, h, &t);
        expect_ok(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": sides}),
        );
        let o = expect_ok(
            &mut s,
            "soften_edges",
            json!({"element": e, "edges": [sides[0]], "soft": false}),
        );
        assert_eq!(edge_ids(&o.output["still_soft"]), vec![sides[0]]);
        let before = geometry(&s, e);
        let old: Vec<EdgeId> = before.edges().map(|(id, _, _)| id).collect();
        let top0 = t.apply(Point3::new(r, 0.0, h));
        let v = before
            .vertices()
            .find(|(_, p)| p.distance_to(top0) < 1.0)
            .map(|(v, _)| v)
            .expect("top vertex");
        // Pulling a top corner outward bends the two sides beside the seam
        // (the top stays flat): each folds into flat pieces.
        run_undoable(
            &mut s,
            "move_geometry",
            json!({"element": e, "vertices": [v], "vector": t.apply_vec(Vec3::new(200.0, 0.0, 0.0))}),
        );
        let b = geometry(&s, e);
        b.validate_solid().expect("solid");
        let new: Vec<EdgeId> = b
            .edges()
            .map(|(id, _, _)| id)
            .filter(|id| !old.contains(id))
            .collect();
        assert_eq!(new.len(), 2, "{deg}° {far}: two sides folded");
        for d in &new {
            assert!(b.is_soft(*d), "{deg}° {far}: fold diagonal {d} soft");
        }
        assert!(
            !b.is_soft(sides[0]),
            "{deg}° {far}: hardened seam stays hard"
        );
        for side in &sides[1..] {
            assert!(b.is_soft(*side), "{deg}° {far}: other seams stay soft");
        }
    }
}

#[test]
fn pushing_a_face_with_an_arc_gives_soft_arc_sides_and_hard_rings() {
    let (n, r, up) = (12, 1000.0, 500.0);
    for (deg, far) in PLACES {
        let t = place(deg, far);
        let at = |x: f64, y: f64, z: f64| t.apply(Point3::new(x, y, z));
        // A half disc: the arc in n segments, closed by its diameter.
        let pts: Vec<Point3> = (0..=n)
            .map(|k| {
                let a = std::f64::consts::PI * k as f64 / n as f64;
                Point3::new(r * a.cos(), r * a.sin(), 0.0)
            })
            .collect();
        let (mut sheet, _) =
            Body::from_polygons(&pts, &[(0..=n).collect::<Vec<_>>()]).expect("half disc");
        sheet.transform(&t);
        let (mut s, e) = with_form(sheet);
        let face = geometry(&s, e).face_ids().next().expect("face");
        run_undoable(
            &mut s,
            "push_pull_face",
            json!({"element": e, "face": face, "distance": up}),
        );
        let b = geometry(&s, e);
        b.validate_solid().expect("solid");
        for (k, p) in pts.iter().enumerate() {
            let vertical = edge_at(&b, at(p.x, p.y, 0.0), at(p.x, p.y, up));
            let arc_joint = k != 0 && k != n;
            assert_eq!(b.is_soft(vertical), arc_joint, "{deg}° {far}: vertical {k}");
            let q = pts[(k + 1) % pts.len()];
            for z in [0.0, up] {
                let ring = edge_at(&b, at(p.x, p.y, z), at(q.x, q.y, z));
                assert!(!b.is_soft(ring), "{deg}° {far}: ring {k} at {z} hard");
            }
        }
    }
}

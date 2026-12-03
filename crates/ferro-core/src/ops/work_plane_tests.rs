//! Work planes (M7-7.4.3.2, ADR 0037): each host kind at 0° / 30° / 45°
//! and 5 km out, the host lifecycle (level moved, host deleted, face lost),
//! the view field, refusals and undo.

use super::scenario_common_tests::*;
use super::*;
use crate::geom::Plane;
use crate::math::{tol, Point3, Vec3};
use crate::model::work_plane::{ReferenceStatus, WorkPlane, WorkPlaneHost};
use crate::model::{ElementBody, ElementId};
use serde_json::{json, Value};

const FAR: f64 = 5_000_000.0;

fn wp(s: &Session, id: ElementId) -> WorkPlane {
    match &s.doc().get(id).expect("work plane").body {
        ElementBody::WorkPlane(w) => w.clone(),
        b => panic!("{id} is a {}", b.kind()),
    }
}

fn plane(s: &Session, id: ElementId) -> Plane {
    wp(s, id).plane
}

fn create(s: &mut Session, args: Value) -> ElementId {
    id(&run(s, "create_work_plane", args))
}

fn same_normal(a: Vec3, b: Vec3) {
    let (a, b) = (a.normalize().expect("a"), b.normalize().expect("b"));
    assert!(a.dot(b) > 1.0 - 1e-9, "{a:?} vs {b:?}");
}

fn view_3d(s: &mut Session) -> ElementId {
    id(&run(
        s,
        "create_view",
        json!({"view_type": "view_3d", "name": "3D WP"}),
    ))
}

fn view_wp(s: &Session, v: ElementId) -> Option<ElementId> {
    s.doc()
        .get(v)
        .and_then(|e| e.as_view())
        .and_then(|v| v.work_plane)
}

#[test]
fn work_plane_on_a_level_follows_the_level() {
    let mut s = session();
    for z in [0.0, 3000.0, FAR] {
        let l = id(&run(
            &mut s,
            "create_level",
            json!({"name": format!("L {z}"), "elevation": z}),
        ));
        let w = create(&mut s, json!({"host": {"level": l}, "offset": 250}));
        let pl = plane(&s, w);
        assert!(tol::eq_len(pl.origin().z, z + 250.0));
        same_normal(pl.normal().as_vec(), Vec3::Z);
        same_normal(pl.x_axis().as_vec(), Vec3::X);
        assert_eq!(
            s.doc().get(w).and_then(|e| e.name.clone()),
            Some(format!("L {z}"))
        );
        // The level moves: the work plane follows, one undo step.
        let before = snapshot(&s);
        run(
            &mut s,
            "set_level_elevation",
            json!({"level": l, "elevation": z + 1000.0}),
        );
        assert!(tol::eq_len(plane(&s, w).origin().z, z + 1250.0));
        s.undo().expect("undo");
        assert_eq!(snapshot(&s), before);
    }
}

#[test]
fn work_plane_on_a_reference_plane_at_0_30_45_degrees_and_5_km() {
    let mut s = session();
    for (i, deg) in [0.0f64, 30.0, 45.0].into_iter().enumerate() {
        let a = deg.to_radians();
        let n = Vec3::new(0.0, a.cos(), a.sin());
        let o = Point3::new(FAR, FAR + i as f64 * 10_000.0, 1000.0);
        let r = id(&run(
            &mut s,
            "create_reference_plane",
            json!({"origin": o, "normal": n, "x_dir": {"x": 1, "y": 0, "z": 0}, "name": format!("RP {deg}")}),
        ));
        let w = create(
            &mut s,
            json!({"host": {"reference_plane": r}, "offset": -100}),
        );
        let pl = plane(&s, w);
        same_normal(pl.normal().as_vec(), n);
        same_normal(pl.x_axis().as_vec(), Vec3::X);
        assert!(tol::eq_len(pl.signed_distance_to(o), 100.0), "{deg}°");
        // The reference plane moves: the work plane follows.
        run(
            &mut s,
            "move_elements",
            json!({"elements": [r], "vector": {"x": 0, "y": 0, "z": 500}}),
        );
        let moved = o + Vec3::new(0.0, 0.0, 500.0);
        assert!(tol::eq_len(plane(&s, w).signed_distance_to(moved), 100.0));
        // Deleted: Free with its last frame.
        let last = plane(&s, w);
        run(&mut s, "delete_elements", json!({"elements": [r]}));
        let after = wp(&s, w);
        assert!(
            matches!(after.host, WorkPlaneHost::Free(_)),
            "{:?}",
            after.host
        );
        assert_eq!(after.plane, last);
        // And stays put on later commits.
        run(
            &mut s,
            "set_work_plane",
            json!({"work_plane": w, "name": format!("Free {deg}")}),
        );
        assert_eq!(plane(&s, w), last);
    }
}

#[test]
fn work_plane_on_a_face_at_0_30_45_degrees_and_5_km() {
    let mut s = session();
    for (i, deg) in [0.0f64, 30.0, 45.0].into_iter().enumerate() {
        let a = deg.to_radians();
        let at = [FAR, FAR + i as f64 * 10_000.0, 0.0];
        let b = boxed(&mut s, at, 2000.0, 1000.0, 1000.0);
        run(
            &mut s,
            "rotate_elements",
            json!({"elements": [b], "center": p(at[0], at[1], 0.0), "angle": a}),
        );
        let side_dir = Vec3::new(a.cos(), a.sin(), 0.0);
        let side = face_towards(&geometry(&s, b), side_dir);
        let top = face_towards(&geometry(&s, b), Vec3::Z);
        let ws = create(
            &mut s,
            json!({"host": {"face": {"element": b, "face": side}}}),
        );
        let wt = create(
            &mut s,
            json!({"host": {"face": {"element": b, "face": top}}, "offset": 50}),
        );
        same_normal(plane(&s, ws).normal().as_vec(), side_dir);
        for c in geometry(&s, b).face_points(side).expect("points") {
            assert!(plane(&s, ws).contains(c), "{deg}°");
        }
        assert!(tol::eq_len(plane(&s, wt).origin().z, 1050.0));
        // Pushing the top face up moves its work plane; the id stays.
        run(
            &mut s,
            "push_pull_face",
            json!({"element": b, "face": top, "distance": 300}),
        );
        assert!(tol::eq_len(plane(&s, wt).origin().z, 1350.0), "{deg}°");
        assert!(
            matches!(wp(&s, wt).host, WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Exact)
        );
    }
}

#[test]
fn a_lost_face_keeps_the_last_plane_and_warns() {
    let mut s = session();
    let b = boxed(&mut s, [0.0, 0.0, 0.0], 2000.0, 1000.0, 1000.0);
    let side = face_towards(&geometry(&s, b), Vec3::X);
    let top = face_towards(&geometry(&s, b), Vec3::Z);
    let ws = create(
        &mut s,
        json!({"host": {"face": {"element": b, "face": side}}}),
    );
    let wt = create(
        &mut s,
        json!({"host": {"face": {"element": b, "face": top}}}),
    );
    let last = plane(&s, ws);
    // Turning the box 30° turns the side face's normal: rule 1 no longer
    // holds and there is no fingerprint matching yet, so it is lost.
    let o = run(
        &mut s,
        "rotate_elements",
        json!({"elements": [b], "center": p(0.0, 0.0, 0.0), "angle": 30f64.to_radians()}),
    );
    let lost: Vec<_> = o
        .warnings
        .iter()
        .filter(|w| w.code == "ferro.reference.lost")
        .collect();
    assert_eq!(lost.len(), 1, "{:?}", o.warnings);
    assert!(lost[0].elements.contains(&ws));
    assert_eq!(plane(&s, ws), last);
    assert!(matches!(wp(&s, ws).host, WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Lost));
    // The top face keeps its normal: still exact.
    assert!(
        matches!(wp(&s, wt).host, WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Exact)
    );
    // Later commits keep it lost and quiet; picking the face again fixes it.
    let o = run(
        &mut s,
        "move_elements",
        json!({"elements": [b], "vector": {"x": 0, "y": 0, "z": 100}}),
    );
    assert!(o.warnings.iter().all(|w| w.code != "ferro.reference.lost"));
    assert_eq!(plane(&s, ws), last);
    let side2 = face_towards(
        &geometry(&s, b),
        Vec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0),
    );
    run(
        &mut s,
        "set_work_plane",
        json!({"work_plane": ws, "host": {"face": {"element": b, "face": side2}}}),
    );
    assert!(
        matches!(wp(&s, ws).host, WorkPlaneHost::Face(r) if r.status == ReferenceStatus::Exact)
    );
    // The host element deleted: Free with the last frame.
    let last = plane(&s, wt);
    run(&mut s, "delete_elements", json!({"elements": [b]}));
    assert!(matches!(wp(&s, wt).host, WorkPlaneHost::Free(_)));
    assert_eq!(plane(&s, wt), last);
}

#[test]
fn free_work_planes_from_a_frame_or_three_points() {
    let mut s = session();
    for deg in [0.0f64, 30.0, 45.0] {
        let a = deg.to_radians();
        let o = Point3::new(FAR, -FAR, 200.0);
        let x = Vec3::new(a.cos(), a.sin(), 0.0);
        let w = create(
            &mut s,
            json!({"host": {"plane": {"origin": o, "x_axis": x, "y_axis": {"x": 0, "y": 0, "z": 1}}}, "name": format!("F {deg}")}),
        );
        let pl = plane(&s, w);
        same_normal(pl.x_axis().as_vec(), x);
        assert!(pl.contains(o));
        let q = create(
            &mut s,
            json!({"host": {"points": [o, o + x * 1000.0, o + Vec3::new(0.0, 0.0, 1000.0)]}}),
        );
        same_normal(plane(&s, q).normal().as_vec(), pl.normal().as_vec());
    }
}

#[test]
fn a_view_points_at_its_work_plane_and_deleting_it_clears_the_view() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let v = view_3d(&mut s);
    let before = snapshot(&s);
    let w = create(&mut s, json!({"host": {"level": l}, "view": v}));
    assert_eq!(view_wp(&s, v), Some(w));
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "create with view is one undo step");
    s.redo().expect("redo");
    run(&mut s, "set_view", json!({"view": v, "work_plane": null}));
    assert_eq!(view_wp(&s, v), None);
    run(&mut s, "set_view", json!({"view": v, "work_plane": w}));
    assert_eq!(view_wp(&s, v), Some(w));
    let f = try_run(&mut s, "set_view", json!({"view": v, "work_plane": l})).unwrap_err();
    assert_eq!(f[0].code, "ferro.model.wrong_type");
    run(&mut s, "delete_elements", json!({"elements": [w]}));
    assert_eq!(view_wp(&s, v), None);
    // A level deleted with a work plane on it: the work plane goes Free.
    let w2 = create(&mut s, json!({"host": {"level": l}, "view": v}));
    run(&mut s, "delete_elements", json!({"elements": [l]}));
    assert!(matches!(wp(&s, w2).host, WorkPlaneHost::Free(_)));
    assert_eq!(view_wp(&s, v), Some(w2));
}

#[test]
fn work_plane_refusals_change_nothing() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let b = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let named = create(&mut s, json!({"host": {"level": l}, "name": "Deck"}));
    let o = p(0.0, 0.0, 0.0);
    let cases = [
        (
            "create_work_plane",
            json!({"host": {"points": [o, p(1000.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}}),
            "ferro.work_plane.degenerate",
        ),
        (
            "create_work_plane",
            json!({"host": {"points": [o, o, p(0.0, 1000.0, 0.0)]}}),
            "ferro.work_plane.degenerate",
        ),
        (
            "create_work_plane",
            json!({"host": {"plane": {"origin": o, "x_axis": {"x": 1, "y": 0, "z": 0}, "y_axis": {"x": 2, "y": 0, "z": 0}}}}),
            "ferro.work_plane.degenerate",
        ),
        (
            "create_work_plane",
            json!({"host": {"plane": {"origin": o, "x_axis": {"x": 0, "y": 0, "z": 0}, "y_axis": {"x": 0, "y": 1, "z": 0}}}}),
            "ferro.work_plane.degenerate",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": l}, "name": "deck"}),
            "ferro.work_plane.name_taken",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": b}}),
            "ferro.model.not_a_level",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": 9999}}),
            "ferro.model.not_found",
        ),
        (
            "create_work_plane",
            json!({"host": {"reference_plane": l}}),
            "ferro.model.wrong_type",
        ),
        (
            "create_work_plane",
            json!({"host": {"face": {"element": b, "face": 999}}}),
            "ferro.reference.invalid",
        ),
        (
            "create_work_plane",
            json!({"host": {"face": {"element": l, "face": 0}}}),
            "ferro.reference.invalid",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": l}, "view": b}),
            "ferro.model.not_a_view",
        ),
        (
            "set_work_plane",
            json!({"work_plane": l, "name": "x"}),
            "ferro.model.wrong_type",
        ),
        (
            "set_work_plane",
            json!({"work_plane": 9999}),
            "ferro.model.not_found",
        ),
        (
            "set_work_plane",
            json!({"work_plane": named, "name": " "}),
            "ferro.model.invalid_name",
        ),
    ];
    for (tool, args, code) in cases {
        let before = snapshot(&s);
        let f = try_run(&mut s, tool, args.clone()).unwrap_err();
        assert_eq!(f[0].code, code, "{tool} {args}: {f:?}");
        assert_eq!(snapshot(&s), before, "{tool} {args}");
    }
    // Default names are made unique.
    let a = create(&mut s, json!({"host": {"level": l}}));
    let c = create(&mut s, json!({"host": {"level": l}}));
    let name = |x: ElementId| s.doc().get(x).and_then(|e| e.name.clone());
    assert_eq!((name(a), name(c)), (Some("L1".into()), Some("L1 2".into())));
}

#[test]
fn work_plane_bodies_round_trip_old_views_load_and_refs_are_visited() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let b = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let top = face_towards(&geometry(&s, b), Vec3::Z);
    let v = view_3d(&mut s);
    let wl = create(&mut s, json!({"host": {"level": l}, "view": v}));
    let wf = create(
        &mut s,
        json!({"host": {"face": {"element": b, "face": top}}}),
    );
    for e in [wl, wf, v] {
        let body = &s.doc().get(e).expect("element").body;
        let text = serde_json::to_string(body).expect("json");
        let back: ElementBody = serde_json::from_str(&text).expect("back");
        assert_eq!(&back, body);
    }
    // Element references are visited (ids become uids in files).
    let refs = |e: ElementId| {
        let mut obj = serde_json::to_value(s.doc().get(e).expect("e"))
            .expect("json")
            .as_object()
            .cloned()
            .expect("object");
        let mut seen = Vec::new();
        crate::model::change::visit_element_refs::<()>(&mut obj, &mut |v, _| {
            seen.push(v.clone());
            Ok(())
        })
        .expect("visit");
        seen
    };
    assert!(refs(wl).contains(&json!(l)));
    assert!(refs(wf).contains(&json!(b)));
    assert!(refs(v).contains(&json!(wl)));
    // A view written before work planes existed still reads, with none.
    let mut old = serde_json::to_value(&s.doc().get(v).expect("view").body).expect("json");
    old.as_object_mut().expect("object").remove("work_plane");
    let back: ElementBody = serde_json::from_value(old).expect("old view");
    assert!(matches!(back, ElementBody::View(ref v) if v.work_plane.is_none()));
}

#[test]
fn a_free_work_plane_moves_and_a_hosted_one_follows_its_host() {
    let mut s = session();
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let hosted = create(&mut s, json!({"host": {"level": l}}));
    let free = create(
        &mut s,
        json!({"host": {"points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(0.0, 0.0, 1000.0)]}, "offset": 10}),
    );
    run(
        &mut s,
        "move_elements",
        json!({"elements": [free], "vector": {"x": 0, "y": 500, "z": 0}}),
    );
    let pl = plane(&s, free);
    assert!(
        tol::eq_len(pl.origin().y, 500.0 - 10.0),
        "{:?}",
        pl.origin()
    );
    run(
        &mut s,
        "rotate_elements",
        json!({"elements": [free], "center": p(0.0, 0.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
    );
    same_normal(plane(&s, free).x_axis().as_vec(), Vec3::Y);
    let before = snapshot(&s);
    let f = try_run(
        &mut s,
        "move_elements",
        json!({"elements": [hosted], "vector": {"x": 0, "y": 0, "z": 100}}),
    )
    .unwrap_err();
    assert_eq!(f[0].code, "ferro.model.not_movable");
    assert_eq!(snapshot(&s), before);
}

//! `push_pull_face` on a family instance (M7-24.25.3, ADR 0030 amendment 3
//! §11): a Direct family's form is edited through any instance, every
//! instance changes in one undo step, and amend-after-commit (undo, then
//! commit again) replaces the edit as one step.

use super::family_tests::{door, fixture, instance, load, table_json};
use super::scenario_common_tests::*;
use super::*;
use crate::math::{tol, Vec3};
use crate::model::family::codes;
use crate::model::ElementId;
use crate::topo::FaceId;
use serde_json::{json, Value};

/// Two doors of the Basic Door family in walls at 30° and 45° 5 km from
/// the origin, the second flipped; the family made Direct through the first.
fn direct_doors() -> (Session, ElementId, ElementId, ElementId) {
    let (mut s, l1, _) = fixture();
    let (o, r) = (5.0e6, 6000.0);
    let wall_at = |s: &mut Session, deg: f64, dx: f64| {
        let (sn, cs) = deg.to_radians().sin_cos();
        let w = id(&run(
            s,
            "create_wall",
            json!({"start": p(o + dx, o, 0.0), "end": p(o + dx + r * cs, o + r * sn, 0.0),
                   "level": l1, "height": 3000}),
        ));
        (w, p(o + dx + 0.5 * r * cs, o + 0.5 * r * sn, 0.0))
    };
    let (w30, w45) = (wall_at(&mut s, 30.0, 0.0), wall_at(&mut s, 45.0, 20_000.0));
    let (f, t) = door(&mut s);
    let place = |s: &mut Session, (wall, at): (ElementId, Value)| {
        id(&run(
            s,
            "place_family_instance",
            json!({"type": t, "point": at, "host": {"element": wall}}),
        ))
    };
    let (a, b) = (place(&mut s, w30), place(&mut s, w45));
    run(
        &mut s,
        "set_family_instance",
        json!({"element": b, "flip_hand": true, "flip_facing": true}),
    );
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": a, "source": "direct"}),
    );
    (s, f, a, b)
}

/// The face of instance `e` whose model normal is the instance's facing.
fn facing_face(s: &Session, e: ElementId) -> FaceId {
    let i = instance(s, e);
    let facing = i.to_model_vector(Vec3::Y);
    i.geometry
        .face_ids()
        .find(|&f| {
            i.geometry
                .face_normal(f)
                .is_ok_and(|n| (n.as_vec() - facing).length() < 1e-6)
        })
        .expect("a face along the facing")
}

fn vol(s: &Session, e: ElementId) -> f64 {
    instance(s, e).geometry.volume()
}

#[test]
fn push_pull_through_a_direct_family_instance_changes_every_instance_in_one_step() {
    let (mut s, f, a, b) = direct_doors();
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let (va, vb) = (vol(&s, a), vol(&s, b));
    let face = facing_face(&s, b);
    let pts0 = instance(&s, b).geometry.face_points(face).expect("face");
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": b, "face": face, "distance": 50}),
    );
    assert_eq!(o.output["family"], json!(f));
    assert_eq!(s.undo_depth(), depth + 1);
    let (da, db) = (vol(&s, a) - va, vol(&s, b) - vb);
    assert!(da > 1.0, "{da}");
    assert!(tol::eq_len(da, db), "{da} {db}");
    // Still instances of the same family, and the pulled face moved 50 mm
    // along b's facing, keeping its id.
    for e in [a, b] {
        assert!(s.doc().get(e).expect("door").as_family_instance().is_some());
    }
    let ib = instance(&s, b);
    let pull = ib.to_model_vector(Vec3::Y) * 50.0;
    let pts1 = ib.geometry.face_points(face).expect("face kept its id");
    for (q0, q1) in pts0.iter().zip(&pts1) {
        assert!(((*q1 - *q0) - pull).length() < tol::VERTEX_TOL);
    }
    // A pick on the other instance edits the same form.
    let fa = facing_face(&s, a);
    run(
        &mut s,
        "push_pull_face",
        json!({"element": a, "face": fa, "distance": 50}),
    );
    assert!(tol::eq_len(vol(&s, a) - va, 2.0 * da));
    assert!(tol::eq_len(vol(&s, b) - vb, 2.0 * db));
    s.undo().expect("undo");
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn session_amend_after_commit_replaces_a_family_push_pull_as_one_step() {
    let (mut s, _, a, b) = direct_doors();
    let depth = s.undo_depth();
    let (va, vb) = (vol(&s, a), vol(&s, b));
    let face = facing_face(&s, a);
    run(
        &mut s,
        "push_pull_face",
        json!({"element": a, "face": face, "distance": 50}),
    );
    let d50 = vol(&s, a) - va;
    // Amend (ADR 0012 §5): the commit is undone and committed again.
    s.undo().expect("undo");
    run(
        &mut s,
        "push_pull_face",
        json!({"element": a, "face": face, "distance": 80}),
    );
    assert_eq!(s.undo_depth(), depth + 1, "one step");
    assert_eq!(s.undo_name(), Some("push_pull_face"));
    let (da, db) = (vol(&s, a) - va, vol(&s, b) - vb);
    assert!(tol::eq_len(da, d50 * 80.0 / 50.0), "{da} {d50}");
    assert!(tol::eq_len(da, db));
    s.undo().expect("undo");
    assert!(tol::eq_len(vol(&s, a), va) && tol::eq_len(vol(&s, b), vb));
}

#[test]
fn push_pull_keeps_resizing_parametric_doors_and_refuses_other_parametric_families() {
    let (mut s, l1, wall) = fixture();
    let d = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 2000}),
    ));
    let geo = &instance(&s, d).geometry;
    let top = geo
        .face_ids()
        .max_by(|x, y| {
            let z = |f: FaceId| {
                geo.face_points(f).map_or(f64::MIN, |p| {
                    p.iter().map(|q| q.z).sum::<f64>() / p.len() as f64
                })
            };
            z(*x).total_cmp(&z(*y))
        })
        .expect("faces");
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": d, "face": top, "distance": 100}),
    );
    assert_eq!(o.output["mode"], json!("parameter"), "{}", o.output);

    let (_, t) = load(&mut s, table_json(1, false));
    let table = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t[0], "point": p(20_000.0, 0.0, 0.0), "level": l1}),
    ));
    let face = instance(&s, table)
        .geometry
        .face_ids()
        .next()
        .expect("face");
    let before = snapshot(&s);
    let f = try_run(
        &mut s,
        "push_pull_face",
        json!({"element": table, "face": face, "distance": 50}),
    )
    .unwrap_err();
    assert_eq!(f[0].code, codes::NOT_DIRECT);
    assert_eq!(snapshot(&s), before);
}

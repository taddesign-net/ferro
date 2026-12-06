//! `create_opening` / `set_opening` as wrappers over the built-in Basic Door
//! and Basic Window families (ADR 0013 §8).

use super::scenario_common_tests::snapshot;
use super::*;
use crate::math::tol;
use crate::model::opening::{opening_size, OpeningSize};
use crate::model::{family, family_type, Category, Document, ElementBody, ElementId};
use serde_json::{json, Value};

const T: f64 = 200.0;
const H: f64 = 3000.0;

fn session() -> Session {
    Session::new(
        Document::new("Test"),
        Box::new(SequentialIds::new(1_764_000_000_000)),
    )
}

fn try_run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    let cmd = AnyCommand::from_tool(tool, &args).expect("valid args");
    s.execute(cmd, &ExecContext::user())
}

fn run(s: &mut Session, tool: &str, args: Value) -> Outcome {
    match try_run(s, tool, args) {
        Ok(o) => o,
        Err(f) => panic!("{tool} failed: {f:?}"),
    }
}

fn code(s: &mut Session, tool: &str, args: Value) -> String {
    match try_run(s, tool, args) {
        Ok(_) => panic!("{tool} should fail"),
        Err(f) => f[0].code.clone(),
    }
}

fn id_at(o: &Outcome, key: &str) -> ElementId {
    serde_json::from_value(o.output[key].clone()).expect("id")
}

fn wall_at(s: &mut Session, start: [f64; 2], end: [f64; 2]) -> ElementId {
    id_at(
        &run(
            s,
            "create_wall",
            json!({"start": {"x": start[0], "y": start[1], "z": 0},
                   "end": {"x": end[0], "y": end[1], "z": 0}}),
        ),
        "element",
    )
}

fn volume(s: &Session, e: ElementId) -> f64 {
    let g = s.doc().get(e).expect("element").geometry().expect("body");
    g.validate_solid().expect("valid solid");
    g.volume()
}

fn size(s: &Session, e: ElementId) -> OpeningSize {
    opening_size(s.doc(), s.doc().get(e).expect("element")).expect("a door or window")
}

fn type_name(s: &Session, e: ElementId) -> String {
    let t = s.doc().get(e).and_then(|e| e.type_id).expect("typed");
    s.doc().get(t).and_then(|t| t.name.clone()).expect("named")
}

fn families(s: &Session) -> usize {
    s.doc()
        .elements()
        .filter(|e| e.as_family().is_some())
        .count()
}

#[test]
fn door_and_window_are_built_in_family_instances() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let o = run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500, "name": "D1"}),
    );
    let d = id_at(&o, "element");
    let win = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "window", "position": 4000}),
        ),
        "element",
    );
    let de = s.doc().get(d).expect("door");
    assert!(matches!(de.body, ElementBody::FamilyInstance(_)));
    assert_eq!(
        (de.category, de.host_id, de.name.as_deref()),
        (Category::Doors, Some(w), Some("D1"))
    );
    assert_eq!(de.type_id, Some(id_at(&o, "type")));
    // As `place_family_instance` (and the file migration) write it: a door
    // with a sill of 0 has no offset value.
    assert!(!de.params.contains_key(family::keys::OFFSET));
    let door_uid = family::basic_door().expect("door").family.uid;
    assert_eq!(
        family_type::definition_of(s.doc(), de).map(|d| d.uid),
        Some(door_uid)
    );
    assert_eq!(type_name(&s, d), "900 × 2100");
    assert_eq!(type_name(&s, win), "1200 × 1200");
    let ds = size(&s, d);
    assert_eq!(
        (ds.position, ds.width, ds.height, ds.sill),
        (1500.0, 900.0, 2100.0, 0.0)
    );
    let ws = size(&s, win);
    assert_eq!((ws.width, ws.height, ws.sill), (1200.0, 1200.0, 900.0));
    let full = 6000.0 * T * H;
    let expected = full - 900.0 * 2100.0 * T - 1200.0 * 1200.0 * T;
    assert!((volume(&s, w) - expected).abs() < 1.0);
    assert!(volume(&s, d) > 0.0 && volume(&s, win) > 0.0);
    // The built-ins are loaded once and a second door of the size reuses
    // its type.
    let d2 = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 2700}),
        ),
        "element",
    );
    assert_eq!(families(&s), 2);
    assert_eq!(
        s.doc().get(d2).and_then(|e| e.type_id),
        s.doc().get(d).and_then(|e| e.type_id)
    );
}

#[test]
fn the_wrapper_equals_place_family_instance_of_the_built_in_family() {
    let mut a = session();
    let wa = wall_at(&mut a, [0.0, 0.0], [5000.0, 0.0]);
    let wrapped = id_at(
        &run(
            &mut a,
            "create_opening",
            json!({"wall": wa, "kind": "window", "position": 2000, "width": 1500, "height": 1000, "sill": 800}),
        ),
        "element",
    );
    let mut b = session();
    let wb = wall_at(&mut b, [0.0, 0.0], [5000.0, 0.0]);
    let pkg = serde_json::to_value(family::basic_window().expect("window")).expect("json");
    let fam = id_at(
        &run(&mut b, "load_family", json!({"family": pkg, "types": []})),
        "family",
    );
    let t = id_at(
        &run(
            &mut b,
            "create_family_type",
            json!({"family": fam, "name": "1500 × 1000", "values": {"Width": 1500, "Height": 1000}}),
        ),
        "element",
    );
    let placed = id_at(
        &run(
            &mut b,
            "place_family_instance",
            json!({"type": t, "point": {"x": 2000, "y": 0, "z": 800}, "host": {"element": wb}, "offset": 800}),
        ),
        "element",
    );
    let (ea, eb) = (
        a.doc().get(wrapped).expect("a"),
        b.doc().get(placed).expect("b"),
    );
    assert_eq!(ea.body, eb.body);
    assert_eq!(ea.params, eb.params);
    assert_eq!((ea.host_id, ea.level_id), (eb.host_id, eb.level_id));
    assert!((volume(&a, wa) - volume(&b, wb)).abs() < tol::VERTEX_TOL);
}

#[test]
fn set_opening_moves_resizes_and_switches_type() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let d = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 1500}),
        ),
        "element",
    );
    let other = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 4500}),
        ),
        "element",
    );
    let first_type = s.doc().get(d).and_then(|e| e.type_id);
    run(
        &mut s,
        "set_opening",
        json!({"opening": d, "position": 2000, "width": 1000}),
    );
    let ds = size(&s, d);
    assert_eq!((ds.position, ds.width, ds.height), (2000.0, 1000.0, 2100.0));
    assert_eq!(type_name(&s, d), "1000 × 2100");
    // The other door keeps its type and size.
    assert_eq!(s.doc().get(other).and_then(|e| e.type_id), first_type);
    assert_eq!(size(&s, other).width, 900.0);
    let full = 6000.0 * T * H;
    let expected = full - 1000.0 * 2100.0 * T - 900.0 * 2100.0 * T;
    assert!((volume(&s, w) - expected).abs() < 1.0);
    // Back to 900 reuses the first type; a sill becomes the offset.
    run(
        &mut s,
        "set_opening",
        json!({"opening": d, "width": 900, "sill": 100}),
    );
    assert_eq!(s.doc().get(d).and_then(|e| e.type_id), first_type);
    assert_eq!(size(&s, d).sill, 100.0);
    // Only the size types that were asked for exist.
    let fam = family_type::family_of(s.doc(), s.doc().get(d).expect("door")).expect("family");
    assert_eq!(family_type::types_of(s.doc(), fam).len(), 2);
    let bad = code(&mut s, "set_opening", json!({"opening": w, "width": 900}));
    assert_eq!(bad, "ferro.model.not_an_opening");
}

#[test]
fn a_size_name_taken_by_another_size_gets_a_suffix() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let o = run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    );
    let t = id_at(&o, "type");
    run(
        &mut s,
        "set_family_type",
        json!({"type": t, "values": {"Width": 950}}),
    );
    let d2 = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 4000}),
        ),
        "element",
    );
    assert_eq!(type_name(&s, d2), "900 × 2100 (2)");
    assert_eq!(size(&s, d2).width, 900.0);
}

#[test]
fn curved_and_wrong_hosts_keep_their_codes() {
    let mut s = session();
    let arc = id_at(
        &run(
            &mut s,
            "create_arc_wall",
            json!({"start": {"x": 0, "y": 0, "z": 0}, "mid": {"x": 2000, "y": 1000, "z": 0},
                   "end": {"x": 4000, "y": 0, "z": 0}}),
        ),
        "element",
    );
    let level = id_at(
        &run(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": 3000}),
        ),
        "element",
    );
    // Arc walls host doors (ADR 0001 am. 1); past the end is the straight code.
    run(
        &mut s,
        "create_opening",
        json!({"wall": arc, "kind": "door", "position": 1000}),
    );
    let before = snapshot(&s);
    let fams = families(&s);
    let c = code(
        &mut s,
        "create_opening",
        json!({"wall": arc, "kind": "door", "position": 9000}),
    );
    assert_eq!(c, "ferro.opening.outside_host");
    let c = code(
        &mut s,
        "create_opening",
        json!({"wall": level, "kind": "window", "position": 1000}),
    );
    assert_eq!(c, "ferro.model.not_a_wall");
    // Nothing was loaded by the failed calls.
    assert_eq!(snapshot(&s), before);
    assert_eq!(families(&s), fams);
}

#[test]
fn width_at_the_wall_length_edge_and_degenerate_sizes() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [2000.0, 0.0]);
    let before = snapshot(&s);
    // 1 mm margin at each end: 1997 fits, 1999 does not.
    let c = code(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1000, "width": 1999}),
    );
    assert_eq!(c, "ferro.opening.outside_host");
    assert_eq!(snapshot(&s), before);
    for width in [0.0, 0.4, -900.0] {
        let c = code(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 1000, "width": width}),
        );
        assert_eq!(c, "ferro.opening.too_small", "width {width}");
    }
    let c = code(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1000, "height": H}),
    );
    assert_eq!(c, "ferro.opening.too_tall");
    assert_eq!(snapshot(&s), before);
    let d = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 1000, "width": 1997}),
        ),
        "element",
    );
    assert!((volume(&s, w) - (2000.0 * T * H - 1997.0 * 2100.0 * T)).abs() < 1.0);
    let c = code(&mut s, "set_opening", json!({"opening": d, "width": 0.2}));
    assert_eq!(c, "ferro.opening.too_small");
}

#[test]
fn slanted_walls_far_from_the_origin_are_cut_exactly() {
    for deg in [0.0_f64, 30.0, 45.0] {
        let mut s = session();
        let (c, sn) = (deg.to_radians().cos(), deg.to_radians().sin());
        let o = [5_000_000.0, -5_000_000.0];
        let len = 6000.0;
        let w = wall_at(&mut s, o, [o[0] + c * len, o[1] + sn * len]);
        let d = id_at(
            &run(
                &mut s,
                "create_opening",
                json!({"wall": w, "kind": "door", "position": 3000}),
            ),
            "element",
        );
        assert!((size(&s, d).position - 3000.0).abs() < tol::VERTEX_TOL);
        let expected = len * T * H - 900.0 * 2100.0 * T;
        assert!(
            (volume(&s, w) - expected).abs() < 1.0,
            "{deg}°: {} vs {expected}",
            volume(&s, w)
        );
        let bb = s.doc().get(d).and_then(|e| e.bounding_box()).expect("bbox");
        let mid = [o[0] + c * 3000.0, o[1] + sn * 3000.0];
        let centre = ((bb.min.x + bb.max.x) * 0.5, (bb.min.y + bb.max.y) * 0.5);
        assert!((centre.0 - mid[0]).abs() < tol::VERTEX_TOL, "{deg}°");
        assert!((centre.1 - mid[1]).abs() < tol::VERTEX_TOL, "{deg}°");
    }
}

#[test]
fn undo_removes_the_door_and_the_loaded_family() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let before = snapshot(&s);
    let d = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 3000}),
        ),
        "element",
    );
    let after = snapshot(&s);
    s.undo();
    assert_eq!(snapshot(&s), before);
    assert_eq!(families(&s), 0);
    s.redo();
    assert_eq!(snapshot(&s), after);
    run(&mut s, "set_opening", json!({"opening": d, "width": 1200}));
    s.undo();
    assert_eq!(snapshot(&s), after);
}

#[test]
fn push_pull_on_a_wall_jamb_resizes_the_family_door() {
    let mut s = session();
    let w = wall_at(&mut s, [0.0, 0.0], [6000.0, 0.0]);
    let d = id_at(
        &run(
            &mut s,
            "create_opening",
            json!({"wall": w, "kind": "door", "position": 3000}),
        ),
        "element",
    );
    // The jamb at u = 2550 faces +x (into the opening).
    let g = s
        .doc()
        .get(w)
        .and_then(|e| e.geometry())
        .expect("wall body");
    let jamb = g
        .face_ids()
        .find(|f| {
            let n = g.face_normal(*f).map(|n| n.as_vec()).unwrap_or_default();
            let c = crate::math::Point3::centroid(&g.face_points(*f).unwrap_or_default());
            n.x > 0.99 && c.is_some_and(|c| (c.x - 2550.0).abs() < 1.0)
        })
        .expect("jamb face");
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": w, "face": jamb, "distance": 100}),
    );
    assert_eq!(o.output["parameter"], "width");
    let ds = size(&s, d);
    assert!((ds.width - 800.0).abs() < 1e-6 && (ds.position - 3050.0).abs() < 1e-6);
    assert_eq!(type_name(&s, d), "800 × 2100");
}

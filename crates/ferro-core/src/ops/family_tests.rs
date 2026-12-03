//! Family commands (ADR 0013 §4, §7): load and reload, types, placement on
//! every host kind, host follow and delete rules, host cuts.

use super::scenario_common_tests::*;
use super::*;
use crate::math::tol;
use crate::model::family::{self, codes};
use crate::model::{ElementBody, ElementId};
use serde_json::{json, Value};

pub(super) fn table_json(version: u32, extra_param: bool) -> Value {
    let mut params = vec![
        json!({"name": "Width", "key": "ferro.family.width", "scope": "type",
               "data_type": {"quantity": "length"}, "default": 1200, "min": 400}),
        json!({"name": "Height", "key": "ferro.family.height", "scope": "type",
               "data_type": {"quantity": "length"}, "default": 750}),
    ];
    if extra_param {
        params.push(
            json!({"name": "Finish", "key": "family.finish", "scope": "instance",
                           "data_type": "text", "default": "oak"}),
        );
    }
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000aa",
            "name": "Table", "category": "furniture", "version": version,
            "parameters": params,
            "reference_planes": [
                {"name": "left", "normal": "x", "from": "center_lr", "value": "-Width / 2"},
                {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2"},
                {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"}
            ],
            "forms": [{"name": "block", "kind": "extrusion", "normal": "y",
                       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
                       "start": -400, "end": 400}]
        },
        "types": [
            {"name": "1200", "values": {"Width": 1200}},
            {"name": "1600", "values": {"Width": 1600}}
        ]
    })
}

pub(super) fn fixture() -> (Session, ElementId, ElementId) {
    let mut s = kernel_session();
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    (s, l1, wall)
}

pub(super) fn load(s: &mut Session, v: Value) -> (ElementId, Vec<ElementId>) {
    let o = run(s, "load_family", json!({ "family": v }));
    let f: ElementId = serde_json::from_value(o.output["family"].clone()).unwrap();
    let t: Vec<ElementId> = serde_json::from_value(o.output["types"].clone()).unwrap();
    (f, t)
}

pub(super) fn door(s: &mut Session) -> (ElementId, ElementId) {
    let pkg = serde_json::to_value(family::basic_door().unwrap()).unwrap();
    let (f, t) = load(s, pkg);
    (f, t[0])
}

pub(super) fn instance(s: &Session, e: ElementId) -> &crate::model::FamilyInstance {
    s.doc().get(e).and_then(|e| e.as_family_instance()).unwrap()
}

#[test]
fn load_family_adds_family_and_types_and_reload_keeps_instances() {
    let (mut s, l1, _) = fixture();
    let (f, types) = load(&mut s, table_json(1, true));
    assert_eq!(types.len(), 2);
    assert_eq!(s.doc().get(f).unwrap().body.kind(), "family");
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(10_000.0, 0.0, 0.0), "level": l1,
               "values": {"Finish": "walnut"}}),
    ));
    let uid = s.doc().get(inst).unwrap().uid;
    assert!(s
        .doc()
        .get(inst)
        .unwrap()
        .params
        .contains_key("family.finish"));
    // Same content again: nothing happens.
    let o = run(
        &mut s,
        "load_family",
        json!({"family": table_json(1, true)}),
    );
    assert_eq!(o.output["reloaded"], json!(false));
    // A new version without Finish: uids kept, the value dropped with a warning.
    let o = run(
        &mut s,
        "load_family",
        json!({"family": table_json(2, false)}),
    );
    assert_eq!(o.output["reloaded"], json!(true));
    assert!(o
        .warnings
        .iter()
        .any(|w| w.code == codes::PARAMETER_DROPPED));
    let e = s.doc().get(inst).unwrap();
    assert_eq!(e.uid, uid);
    assert!(!e.params.contains_key("family.finish"));
    // A reload that makes an instance fail rolls back.
    let mut bad = table_json(3, false);
    bad["family"]["parameters"][0]["min"] = json!(5000);
    let before = snapshot(&s);
    let fails = try_run(&mut s, "load_family", json!({ "family": bad })).unwrap_err();
    assert_eq!(fails[0].code, codes::VALUE_OUT_OF_RANGE);
    assert_eq!(snapshot(&s), before);
}

#[test]
fn load_family_failures() {
    let (mut s, _, _) = fixture();
    let mut wall_family = table_json(1, false);
    wall_family["family"]["category"] = json!("walls");
    let e = try_run(&mut s, "load_family", json!({ "family": wall_family })).unwrap_err();
    assert_eq!(e[0].code, codes::CATEGORY_NOT_LOADABLE);
    load(&mut s, table_json(1, false));
    let mut other = table_json(1, false);
    other["family"]["uid"] = json!("01934d2c-0000-7000-8000-0000000000bb");
    let e = try_run(&mut s, "load_family", json!({ "family": other.clone() })).unwrap_err();
    assert_eq!(e[0].code, codes::NAME_CONFLICT);
    let o = run(
        &mut s,
        "load_family",
        json!({"family": other, "as_name": "Table 2"}),
    );
    assert_eq!(o.output["reloaded"], json!(false));
    let mut dup = table_json(1, false);
    dup["family"]["uid"] = json!("01934d2c-0000-7000-8000-0000000000cc");
    dup["family"]["name"] = json!("Dup");
    dup["types"][1]["name"] = json!("1200");
    let e = try_run(&mut s, "load_family", json!({ "family": dup })).unwrap_err();
    assert_eq!(e[0].code, codes::DUPLICATE_TYPE_NAME);
}

#[test]
fn family_types_are_created_and_set_and_delete_cascades() {
    let (mut s, l1, _) = fixture();
    let (f, types) = load(&mut s, table_json(1, false));
    let t = id(&run(
        &mut s,
        "create_family_type",
        json!({"family": f, "name": "2000", "values": {"Width": "2m"}, "from_type": types[0]}),
    ));
    let w = |s: &Session, t: ElementId| {
        s.doc().get(t).unwrap().params["ferro.family.width"]
            .as_quantity()
            .unwrap()
            .1
    };
    assert!(tol::eq_len(w(&s, t), 2000.0));
    let e = try_run(
        &mut s,
        "create_family_type",
        json!({"family": f, "name": "2000"}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::DUPLICATE_TYPE_NAME);
    let e = try_run(
        &mut s,
        "create_family_type",
        json!({"family": l1, "name": "x"}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::NOT_A_FAMILY);
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(0.0, 5000.0, 0.0), "level": l1}),
    ));
    let bb = |s: &Session| s.doc().get(inst).unwrap().bounding_box().unwrap();
    assert!(tol::eq_len(bb(&s).max.x, 1000.0));
    let o = run(
        &mut s,
        "set_family_type",
        json!({"type": t, "name": "2400", "values": {"Width": 2400}}),
    );
    assert_eq!(o.output["instances"], json!(1));
    assert!(
        tol::eq_len(bb(&s).max.x, 1200.0),
        "the instance regenerated"
    );
    let e = try_run(
        &mut s,
        "set_family_type",
        json!({"type": t, "values": {"Width": 100}}),
    )
    .unwrap_err();
    assert_eq!(
        e[0].code,
        codes::VALUE_OUT_OF_RANGE,
        "a type that cannot be made"
    );
    // Deleting the type deletes its instances; deleting the family its types.
    run(&mut s, "delete_elements", json!({"elements": [t]}));
    assert!(s.doc().get(inst).is_none());
    run(&mut s, "delete_elements", json!({"elements": [f]}));
    assert!(types.iter().all(|t| s.doc().get(*t).is_none()));
}

#[test]
fn level_based_instances_follow_their_level_and_move_freely() {
    let (mut s, l1, _) = fixture();
    let (_, types) = load(&mut s, table_json(1, false));
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(1000.0, 5000.0, 200.0), "level": l1, "rotation": std::f64::consts::FRAC_PI_2}),
    ));
    assert!(tol::eq_len(instance(&s, inst).point.z, 200.0));
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l1, "elevation": 1000}),
    );
    assert!(
        tol::eq_len(instance(&s, inst).point.z, 1200.0),
        "follows its level"
    );
    run(
        &mut s,
        "move_elements",
        json!({"elements": [inst], "vector": {"x": 500, "y": 0, "z": 100}}),
    );
    let i = instance(&s, inst);
    assert!(tol::eq_len(i.point.x, 1500.0) && tol::eq_len(i.point.z, 1300.0));
    // Rotated a quarter turn: the 1200 width runs along Y.
    let bb = s.doc().get(inst).unwrap().bounding_box().unwrap();
    assert!(tol::eq_len(bb.max.y - bb.min.y, 1200.0));
    run(
        &mut s,
        "set_family_instance",
        json!({"element": inst, "flip_hand": true}),
    );
    assert!(instance(&s, inst).flip_hand);
}

#[test]
fn wall_hosted_doors_cut_their_wall_without_a_kernel_and_follow_it() {
    let mut s = Session::new(
        crate::model::Document::new("t"),
        Box::new(SequentialIds::new(1)),
    );
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    let (_, t) = door(&mut s);
    let faces = |s: &Session| s.doc().get(wall).unwrap().geometry().unwrap().face_count();
    let uncut = faces(&s);
    let d = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(1500.0, 0.0, 0.0), "host": {"element": wall}}),
    ));
    assert!(
        faces(&s) > uncut,
        "the door notches the wall with no kernel"
    );
    let e = s.doc().get(d).unwrap();
    assert_eq!(e.host_id, Some(wall));
    assert_eq!(e.level_id, Some(l1));
    let bb = e.bounding_box().unwrap();
    assert!(tol::eq_len(bb.min.x, 1060.0) && tol::eq_len(bb.max.x, 1940.0));
    assert!(tol::eq_len(bb.max.z, 2090.0));
    // Overlap reuses the opening code.
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(1700.0, 0.0, 0.0), "host": {"element": wall}}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, "ferro.opening.overlap");
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(1700.0, 0.0, 0.0)}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::HOST_REQUIRED);
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(1700.0, 0.0, 0.0), "host": {"element": l1}}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::WRONG_HOST);
    // Moving the wall moves the door.
    run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": {"x": 0, "y": 1000, "z": 0}}),
    );
    assert!(tol::eq_len(instance(&s, d).point.y, 1000.0));
    // Sliding the door alone keeps it in its wall.
    run(
        &mut s,
        "move_elements",
        json!({"elements": [d], "vector": {"x": 1000, "y": 300, "z": 0}}),
    );
    let i = instance(&s, d);
    assert!(tol::eq_len(i.point.x, 2500.0) && tol::eq_len(i.point.y, 1000.0));
    // Copying the wall copies its door into the copy.
    let o = run(
        &mut s,
        "copy_elements",
        json!({"elements": [wall], "vector": {"x": 0, "y": 5000, "z": 0}}),
    );
    let copies: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).unwrap();
    let copied_door = copies
        .iter()
        .find(|c| {
            s.doc()
                .get(**c)
                .is_some_and(|e| e.as_family_instance().is_some())
        })
        .copied()
        .unwrap();
    let new_wall = copies[0];
    assert_eq!(
        instance(&s, copied_door).host.as_ref().map(|h| h.element),
        Some(new_wall)
    );
    assert!(tol::eq_len(instance(&s, copied_door).point.y, 6000.0));
    // Deleting the wall deletes its doors.
    run(&mut s, "delete_elements", json!({"elements": [wall]}));
    assert!(s.doc().get(d).is_none());
}

#[test]
fn face_hosted_instances_follow_the_face_and_are_orphaned_with_a_warning() {
    let (mut s, l1, _) = fixture();
    let mut fam = table_json(1, false);
    fam["family"]["host"] = json!("face");
    let (_, types) = load(&mut s, fam);
    let bx = boxed(&mut s, [20_000.0, 0.0, 0.0], 2000.0, 2000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), crate::math::Vec3::Z);
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(21_000.0, 1000.0, 1000.0), "host": {"element": bx, "face": top}}),
    ));
    assert!(tol::eq_len(instance(&s, inst).point.z, 1000.0));
    assert_eq!(
        s.doc().get(inst).unwrap().host_id,
        None,
        "not deleted with a face"
    );
    run(
        &mut s,
        "move_elements",
        json!({"elements": [bx], "vector": {"x": 0, "y": 0, "z": 500}}),
    );
    assert!(
        tol::eq_len(instance(&s, inst).point.z, 1500.0),
        "follows the face"
    );
    let o = run(&mut s, "delete_elements", json!({"elements": [bx]}));
    assert!(o.warnings.iter().any(|w| w.code == codes::HOST_LOST));
    let i = instance(&s, inst);
    assert!(i.host.is_none());
    assert!(tol::eq_len(i.point.z, 1500.0), "orphaned in place");
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(0.0, 0.0, 0.0), "level": l1}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::HOST_REQUIRED);
}

#[test]
fn work_plane_instances_fall_back_to_their_level() {
    let (mut s, l1, _) = fixture();
    let mut fam = table_json(1, false);
    fam["family"]["host"] = json!("work_plane");
    let (_, types) = load(&mut s, fam);
    let bx = boxed(&mut s, [20_000.0, 0.0, 0.0], 2000.0, 2000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), crate::math::Vec3::Z);
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(21_000.0, 1000.0, 1000.0), "level": l1, "offset": 0,
               "host": {"element": bx, "face": top}}),
    ));
    assert!(tol::eq_len(instance(&s, inst).point.z, 1000.0));
    let o = run(&mut s, "delete_elements", json!({"elements": [bx]}));
    assert!(o.warnings.iter().any(|w| w.code == codes::HOST_LOST));
    assert!(tol::eq_len(instance(&s, inst).point.z, 0.0), "back on L1");
    // Without a host it is level-based.
    let free = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(0.0, 9000.0, 300.0), "level": l1}),
    ));
    assert!(tol::eq_len(instance(&s, free).point.z, 300.0));
}

#[test]
fn floor_hosted_instances_follow_the_floor_top_and_go_with_it() {
    let (mut s, l1, _) = fixture();
    let mut fam = table_json(1, false);
    fam["family"]["host"] = json!("floor");
    let (_, types) = load(&mut s, fam);
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x":0,"y":5000},{"x":4000,"y":5000},{"x":4000,"y":9000},{"x":0,"y":9000}], "level": l1}),
    ));
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(2000.0, 7000.0, 0.0), "host": {"element": floor}}),
    ));
    assert!(tol::eq_len(instance(&s, inst).point.z, 0.0));
    run(&mut s, "set_floor", json!({"floor": floor, "offset": 300}));
    assert!(
        tol::eq_len(instance(&s, inst).point.z, 300.0),
        "follows the top"
    );
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(2000.0, 7000.0, 0.0), "host": {"element": l1}}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, codes::WRONG_HOST);
    run(&mut s, "delete_elements", json!({"elements": [floor]}));
    assert!(s.doc().get(inst).is_none());
}

/// The floor drain of the kernel integration test
/// (`ferro-kernel/tests/family.rs`), here without a kernel: the cut is
/// skipped with one warning and the floor keeps its volume.
#[test]
fn a_forms_host_cut_without_a_kernel_warns_and_changes_nothing() {
    let mut s = Session::new(
        crate::model::Document::new("t"),
        Box::new(SequentialIds::new(1)),
    );
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let drain = json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000dd",
            "name": "Floor drain", "category": "generic_models", "host": "floor", "version": 1,
            "forms": [
                {"name": "grate", "kind": "extrusion", "normal": "z",
                 "profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]], "start": 0, "end": 10},
                {"name": "hole", "kind": "extrusion", "normal": "z", "void": true,
                 "profile": [[-80, -80], [80, -80], [80, 80], [-80, 80]], "start": -1000, "end": 1}
            ],
            "host_cut": {"kind": "forms", "forms": ["hole"]}
        },
        "types": [{"name": "Standard"}]
    });
    let (_, types) = load(&mut s, drain);
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x":0,"y":5000},{"x":4000,"y":5000},{"x":4000,"y":9000},{"x":0,"y":9000}], "level": l1}),
    ));
    let v0 = geometry(&s, floor).volume();
    let o = run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(2000.0, 7000.0, 0.0), "host": {"element": floor}}),
    );
    assert_eq!(
        o.warnings
            .iter()
            .filter(|w| w.code == "ferro.kernel.unavailable")
            .count(),
        1
    );
    assert!((geometry(&s, floor).volume() - v0).abs() < 1.0);
}

#[test]
fn mirroring_an_instance_flips_its_hand() {
    let (mut s, l1, _) = fixture();
    let (_, types) = load(&mut s, table_json(1, false));
    let inst = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(1000.0, 5000.0, 0.0), "level": l1}),
    ));
    run(
        &mut s,
        "mirror_elements",
        json!({"elements": [inst], "plane": {"point": p(0.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)}}),
    );
    let i = instance(&s, inst);
    assert!(i.flip_hand);
    assert!(tol::eq_len(i.point.x, -1000.0));
}

#[test]
fn undo_restores_exact_documents_for_family_commands() {
    let (mut s, l1, wall) = fixture();
    let before = s.doc().clone();
    let (f, types) = load(&mut s, table_json(1, false));
    let (_, door_t) = door(&mut s);
    for (tool, args) in [
        (
            "create_family_type",
            json!({"family": f, "name": "900", "values": {"Width": 900}}),
        ),
        (
            "set_family_type",
            json!({"type": types[0], "values": {"Height": 800}}),
        ),
        (
            "place_family_instance",
            json!({"type": types[1], "point": p(0.0, 9000.0, 0.0), "level": l1}),
        ),
        (
            "place_family_instance",
            json!({"type": door_t, "point": p(3000.0, 0.0, 0.0), "host": {"element": wall}}),
        ),
    ] {
        let a = s.doc().clone();
        run(&mut s, tool, args);
        let b = s.doc().clone();
        s.undo();
        assert_eq!(*s.doc(), a, "{tool} undo");
        s.redo();
        assert_eq!(*s.doc(), b, "{tool} redo");
    }
    for _ in 0..6 {
        s.undo();
    }
    assert_eq!(*s.doc(), before);
    let _ = ElementBody::FamilyType(crate::model::FamilyType { family: f });
}

#[test]
fn a_door_family_made_direct_and_pushed_changes_every_instance_in_one_undo_step() {
    let (mut s, _, wall) = fixture();
    let mut pkg = serde_json::to_value(family::basic_door().unwrap()).unwrap();
    pkg["family"]["parameters"].as_array_mut().unwrap().push(
        json!({"name": "Fire rating", "key": "family.fire_rating", "scope": "type",
                     "data_type": "text", "default": "EI 30"}),
    );
    let (f, t) = load(&mut s, pkg);
    let place = |s: &mut Session, x: f64| {
        id(&run(
            s,
            "place_family_instance",
            json!({"type": t[0], "point": p(x, 0.0, 0.0), "host": {"element": wall}}),
        ))
    };
    let (a, b) = (place(&mut s, 1500.0), place(&mut s, 4000.0));
    assert_eq!(
        crate::model::family_instance::instances_of(s.doc(), f),
        vec![a, b]
    );
    let def = |s: &Session| s.doc().get(f).unwrap().as_family().unwrap().family.clone();
    let vol = |s: &Session, e: ElementId| instance(s, e).geometry.volume();
    let parametric = def(&s);
    let (va, vb) = (vol(&s, a), vol(&s, b));
    let depth = s.undo_depth();

    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": a, "source": "direct"}),
    );
    let changed: Vec<ElementId> = serde_json::from_value(o.output["changed"].clone()).unwrap();
    assert_eq!(changed, vec![f, a, b]);
    let direct = def(&s);
    assert!(direct.is_direct() && !parametric.is_direct());
    assert_eq!(
        (direct.uid, &direct.name),
        (parametric.uid, &parametric.name)
    );
    assert!(direct.parameter("Width").is_none() && direct.parameter("Inset").is_none());
    assert!(direct.parameter("Fire rating").is_some() && direct.parameter("Offset").is_some());
    assert!(tol::eq_len(vol(&s, a), va) && tol::eq_len(vol(&s, b), vb));
    for e in [a, b] {
        assert_eq!(s.doc().get(e).unwrap().type_id, Some(t[0]));
    }
    assert_eq!(s.undo_depth(), depth + 1, "the conversion is one undo step");
    // Converting again changes nothing.
    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": b, "source": "direct"}),
    );
    assert_eq!(o.output["changed"], json!([]));

    // Finish: the edited body saved back through a reload, one undo step.
    let mut body = direct.direct_body().unwrap().clone();
    let face = body
        .face_ids()
        .find(|&fc| {
            body.face_normal(fc)
                .is_ok_and(|n| tol::eq_len(n.as_vec().dot(crate::math::Vec3::Y), 1.0))
        })
        .unwrap();
    crate::algo::push_pull_face(&mut body, face, 50.0).unwrap();
    let edited = direct.with_direct_body(body).unwrap();
    let catalog = s.doc().get(f).unwrap().as_family().unwrap().catalog.clone();
    let pkg = family::FamilyPackage {
        family: edited.clone(),
        types: catalog,
    };
    run(&mut s, "load_family", json!({"family": pkg, "types": []}));
    assert!(vol(&s, a) > va + 1.0 && vol(&s, b) > vb + 1.0);
    assert!(tol::eq_len(vol(&s, a), vol(&s, b)));
    assert_eq!(def(&s), edited);
    assert!(s.doc().get(a).unwrap().as_family_instance().is_some());
    s.undo();
    assert_eq!(def(&s), direct);
    assert!(tol::eq_len(vol(&s, a), va));
    while s.undo_depth() > depth {
        s.undo();
    }
    assert_eq!(def(&s), parametric);
    assert!(tol::eq_len(vol(&s, a), va));
}

#[test]
fn make_direct_drops_geometry_parameters_and_keeps_direct_families() {
    let pkg = family::basic_door().unwrap();
    let fam = family::Family {
        family: pkg.family,
        catalog: pkg.types,
    };
    let d = family::make_direct(&fam, &Default::default(), None).unwrap();
    assert!(d.dropped.contains(&"Width".to_string()));
    assert!(d
        .family
        .catalog
        .iter()
        .all(|t| !t.values.contains_key("Width")));
    let again = family::make_direct(&d.family, &Default::default(), None).unwrap();
    assert_eq!(again.family, d.family);
    assert!(again.dropped.is_empty());
    let e = fam
        .family
        .with_direct_body(crate::topo::Body::default())
        .unwrap_err();
    assert_eq!(e.code, codes::INVALID_DEFINITION);
}

#[test]
fn doors_of_a_direct_family_are_placed_resized_and_checked_by_its_geometry() {
    let (mut s, _, wall) = fixture();
    let door = |s: &mut Session, at: f64, extra: Value| {
        let mut args = json!({"wall": wall, "kind": "door", "position": at});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        try_run(s, "create_opening", args)
    };
    let a = id(&door(&mut s, 1500.0, json!({})).unwrap());
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": a, "source": "direct"}),
    );
    let o = door(&mut s, 4000.0, json!({})).unwrap();
    let b = id(&o);
    let size =
        |s: &Session, e| crate::model::opening::opening_size(s.doc(), s.doc().get(e).unwrap());
    let sb = size(&s, b).unwrap();
    assert!(tol::eq_len(sb.width, 900.0) && tol::eq_len(sb.height, 2100.0));
    assert!(tol::eq_len(sb.position, 4000.0));
    assert_eq!(size(&s, a).unwrap().width, sb.width);
    assert!(instance(&s, b).geometry.volume() > 1.0);

    let snap = snapshot(&s);
    let e = door(&mut s, 2500.0, json!({"width": 1000})).unwrap_err();
    assert_eq!(e[0].code, codes::PARAMETER_DROPPED);
    let e = try_run(&mut s, "set_opening", json!({"opening": b, "height": 2000})).unwrap_err();
    assert_eq!(e[0].code, codes::PARAMETER_DROPPED);
    assert_eq!(snapshot(&s), snap);
    run(
        &mut s,
        "set_opening",
        json!({"opening": b, "position": 4200}),
    );
    assert!(tol::eq_len(size(&s, b).unwrap().position, 4200.0));
    assert!(try_run(
        &mut s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 4300})
    )
    .is_err());
}

#[test]
fn family_direct_edit_through_one_instance_changes_every_instance() {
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
    let other = |s: &Session| s.doc().get(b).unwrap().clone();
    let e = crate::model::family_instance::direct_family_of(s.doc(), &other(&s)).unwrap_err();
    assert_eq!(e.code, codes::NOT_DIRECT);
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": a, "source": "direct"}),
    );
    let (fid, fam) = crate::model::family_instance::direct_family_of(s.doc(), &other(&s)).unwrap();
    assert_eq!(fid, f);
    let def = fam.family.clone();

    // A pick on b: its face whose model normal is the model facing of b.
    let bi = instance(&s, b).clone();
    let facing = bi.to_model_vector(crate::math::Vec3::Y);
    let picked = bi
        .geometry
        .face_ids()
        .find(|&fc| {
            bi.geometry
                .face_normal(fc)
                .is_ok_and(|n| (n.as_vec() - facing).length() < 1e-6)
        })
        .unwrap();
    let face = def.direct_face(picked).unwrap();
    let form = def.direct_body().unwrap();
    let local = form.face_normal(face).unwrap().as_vec();
    assert!((local - bi.to_family_vector(facing)).length() < 1e-6);
    let pull = facing * 50.0;
    let d = bi.to_family_vector(pull).dot(local);
    assert!(tol::eq_len(d, 50.0));
    let (edited, _) = def
        .edit_direct(|body| {
            crate::algo::push_pull_face(body, face, d)
                .map_err(|e| family::FamilyError::new(e.code(), e.to_string()))
        })
        .unwrap();
    assert!(edited.version > def.version);

    let vol = |s: &Session, e: ElementId| instance(s, e).geometry.volume();
    let (va, vb) = (vol(&s, a), vol(&s, b));
    let catalog = s.doc().get(f).unwrap().as_family().unwrap().catalog.clone();
    let pkg = family::FamilyPackage {
        family: edited,
        types: catalog,
    };
    run(&mut s, "load_family", json!({"family": pkg, "types": []}));
    assert!(vol(&s, a) > va + 1.0 && tol::eq_len(vol(&s, a), vol(&s, b)));
    assert!(tol::eq_len(vol(&s, b) - vb, vol(&s, a) - va));
    // The pulled face kept its id and moved 50 along b's model facing.
    let bi2 = instance(&s, b);
    let pts0 = bi.geometry.face_points(picked).unwrap();
    let pts1 = bi2.geometry.face_points(picked).unwrap();
    assert_eq!(pts0.len(), pts1.len());
    for (q0, q1) in pts0.iter().zip(&pts1) {
        assert!(((*q1 - *q0) - pull).length() < tol::VERTEX_TOL);
    }
}

fn fitting_json(domain: &str, part: &str) -> Value {
    let (_, _, text) = crate::model::mep::fitting::BUILTIN_FITTINGS
        .iter()
        .find(|(d, p, _)| *d == domain && *p == part)
        .expect("built-in fitting");
    serde_json::from_str(text).expect("fitting json")
}

#[test]
fn hostless_work_plane_instances_without_up_stay_on_their_level() {
    let (mut s, l1, _) = fixture();
    let mut fam = table_json(1, false);
    fam["family"]["host"] = json!("work_plane");
    let (_, types) = load(&mut s, fam);
    let free = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(0.0, 9000.0, 300.0), "level": l1}),
    ));
    assert!(instance(&s, free).up.is_none());
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l1, "elevation": 1000}),
    );
    assert!(
        tol::eq_len(instance(&s, free).point.z, 1300.0),
        "follows its level"
    );
}

#[test]
fn a_fitting_placed_by_hand_without_a_host_is_valid() {
    let (mut s, l1, _) = fixture();
    let fam = fitting_json("pipe", "elbow");
    assert_eq!(fam["family"]["host"], "work_plane");
    assert_eq!(fam["family"]["version"], 2);
    let (_, types) = load(&mut s, fam);
    let e = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": types[0], "point": p(1000.0, 9000.0, 2500.0), "level": l1}),
    ));
    assert!(instance(&s, e).host.is_none());
    assert!(tol::eq_len(instance(&s, e).point.z, 2500.0));
    assert!(geometry(&s, e).is_closed());
}

#[test]
fn routed_riser_and_tilted_fittings_keep_point_and_up_on_regeneration() {
    let (mut s, l1, _) = fixture();
    let mut fittings = Vec::new();
    for (y, end) in [
        (20_000.0, p(2000.0, 20_000.0, 3000.0)),
        (25_000.0, p(3000.0, 25_000.0, 1000.0)),
    ] {
        let o = run(
            &mut s,
            "create_pipe",
            json!({"level": l1, "points": [p(0.0, y, 500.0), p(2000.0, y, 500.0), end], "size": {"diameter": 50}}),
        );
        let f: Vec<ElementId> =
            serde_json::from_value(o.output["fittings"].clone()).expect("fittings");
        assert_eq!(f.len(), 1, "one elbow");
        fittings.push(f[0]);
    }
    for &f in &fittings {
        let fi = instance(&s, f);
        let up = fi.up.expect("routing sets up");
        assert!(!up.is_almost_equal(crate::math::Vec3::Z), "not upright");
        assert!(fi.host.is_none());
        let fam =
            crate::model::family_type::definition_of(s.doc(), s.doc().get(f).expect("fitting"))
                .expect("family");
        assert_eq!(fam.host, family::FamilyHost::WorkPlane);
    }
    let before: Vec<_> = fittings
        .iter()
        .map(|&f| {
            (
                instance(&s, f).point,
                instance(&s, f).up,
                geometry(&s, f).clone(),
            )
        })
        .collect();
    let regen = crate::model::generate::regenerate(s.doc());
    assert!(
        regen.updates.is_empty(),
        "regeneration changes {:?}",
        regen.updates.iter().map(|(id, _)| *id).collect::<Vec<_>>()
    );
    let after: Vec<_> = fittings
        .iter()
        .map(|&f| {
            (
                instance(&s, f).point,
                instance(&s, f).up,
                geometry(&s, f).clone(),
            )
        })
        .collect();
    assert_eq!(before, after);
}

//! In-place type edits (ADR 0018): `set_wall_type` / `set_floor_type` keep
//! the type's id and uid, every instance regenerates, one undo step.

use super::scenario_common_tests::*;
use super::*;
use crate::model::{keys, ElementId, ParamValue};
use serde_json::json;

struct Tx {
    s: Session,
    wt: ElementId,
    ft: ElementId,
    walls: [ElementId; 2],
    door: ElementId,
    floor: ElementId,
}

fn fixture() -> Tx {
    let mut s = session();
    let level = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let wt = id(&run(
        &mut s,
        "create_wall_type",
        json!({"name": "Ext 200", "thickness": 200}),
    ));
    id(&run(
        &mut s,
        "create_wall_type",
        json!({"name": "Int 100", "thickness": 100}),
    ));
    let ft = id(&run(
        &mut s,
        "create_floor_type",
        json!({"name": "Slab 200", "thickness": 200}),
    ));
    let w1 = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": level, "wall_type": wt}),
    ));
    let w2 = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(6000.0, 0.0, 0.0), "end": p(6000.0, 4000.0, 0.0), "level": level, "wall_type": wt}),
    ));
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w1, "kind": "door", "position": 1500}),
    ));
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000}], "level": level, "floor_type": ft}),
    ));
    Tx {
        s,
        wt,
        ft,
        walls: [w1, w2],
        door,
        floor,
    }
}

fn thickness(s: &Session, e: ElementId) -> f64 {
    match s.doc().get(e).and_then(|e| e.param(keys::THICKNESS)) {
        Some(ParamValue::Length(l)) => l.mm(),
        other => panic!("{e} has no thickness: {other:?}"),
    }
}

fn identity(s: &Session, e: ElementId) -> String {
    s.doc().get(e).map(|e| e.uid.to_string()).expect("element")
}

#[test]
fn set_wall_type_keeps_identity_and_regenerates_every_wall() {
    let mut t = fixture();
    let uid = identity(&t.s, t.wt);
    let before = snapshot(&t.s);
    let o = expect_ok(
        &mut t.s,
        "set_wall_type",
        json!({"wall_type": t.wt, "name": "Ext 340", "layers": [
            {"function": "finish", "thickness": 20},
            {"function": "structure", "thickness": 300},
            {"function": "finish", "thickness": 20}]}),
    );
    assert_eq!(id(&o), t.wt);
    assert_eq!(o.output["instances"], json!(2));
    assert_eq!(identity(&t.s, t.wt), uid);
    assert_eq!(
        t.s.doc().get(t.wt).and_then(|e| e.name.as_deref()),
        Some("Ext 340")
    );
    for w in t.walls {
        assert!((thickness(&t.s, w) - 340.0).abs() < 1e-9);
        assert_eq!(t.s.doc().get(w).and_then(|e| e.type_id), Some(t.wt));
        assert!(o.changed.modified.contains(&w), "{w} not regenerated");
        let bb = geometry(&t.s, w).bounding_box().expect("box");
        let s = bb.size();
        assert!((s.x.min(s.y) - 340.0).abs() < 1.0, "{w}: {s:?}");
    }
    assert!(t.s.doc().get(t.door).is_some(), "door still hosted");
    assert!(
        (thickness(&t.s, t.floor) - 200.0).abs() < 1e-9,
        "floor untouched"
    );

    // One undo step, exact.
    let after = snapshot(&t.s);
    assert_eq!(t.s.undo_name(), Some("set_wall_type"));
    t.s.undo().expect("undo");
    assert_eq!(snapshot(&t.s), before);
    t.s.redo().expect("redo");
    assert_eq!(snapshot(&t.s), after);
}

#[test]
fn set_floor_type_thickness_and_material_shortcut() {
    let mut t = fixture();
    let mat = id(&run(
        &mut t.s,
        "create_material",
        json!({"name": "Concrete", "color": "#808080"}),
    ));
    let uid = identity(&t.s, t.ft);
    let o = expect_ok(
        &mut t.s,
        "set_floor_type",
        json!({"floor_type": t.ft, "thickness": 300, "material": mat}),
    );
    assert_eq!(o.output["instances"], json!(1));
    assert_eq!(identity(&t.s, t.ft), uid);
    assert!((thickness(&t.s, t.floor) - 300.0).abs() < 1e-9);
    let bb = geometry(&t.s, t.floor).bounding_box().expect("box");
    assert!((bb.size().z - 300.0).abs() < 1e-6);
    let st = match &t.s.doc().get(t.ft).expect("type").body {
        crate::model::ElementBody::FloorType(f) => f.structure.clone(),
        b => panic!("{b:?}"),
    };
    assert_eq!(st.layers.len(), 1);
    assert_eq!(st.layers[0].material, Some(mat));
}

#[test]
fn rename_only_and_empty_edit_keep_the_structure() {
    let mut t = fixture();
    expect_ok(
        &mut t.s,
        "set_wall_type",
        json!({"wall_type": t.wt, "name": "Ext"}),
    );
    assert!((thickness(&t.s, t.walls[0]) - 200.0).abs() < 1e-9);
    // Its own name again, and nothing at all, are not errors.
    expect_ok(
        &mut t.s,
        "set_wall_type",
        json!({"wall_type": t.wt, "name": "Ext"}),
    );
    expect_ok(&mut t.s, "set_wall_type", json!({"wall_type": t.wt}));
    // Names are unique per kind only: a floor type may share it.
    expect_ok(
        &mut t.s,
        "set_floor_type",
        json!({"floor_type": t.ft, "name": "Ext"}),
    );
}

#[test]
fn degenerate_and_wrong_inputs_fail_and_roll_back() {
    let mut t = fixture();
    let (wt, ft, wall) = (t.wt, t.ft, t.walls[0]);
    let cases = [
        (
            "set_wall_type",
            json!({"wall_type": wall, "thickness": 100}),
            "ferro.model.wrong_type",
        ),
        (
            "set_wall_type",
            json!({"wall_type": ft, "thickness": 100}),
            "ferro.model.wrong_type",
        ),
        (
            "set_floor_type",
            json!({"floor_type": wt, "thickness": 100}),
            "ferro.model.wrong_type",
        ),
        (
            "set_wall_type",
            json!({"wall_type": 9999, "thickness": 100}),
            "ferro.model.not_found",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "layers": []}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "thickness": 100, "layers": [{"function": "structure", "thickness": 100}]}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "material": 1}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "layers": [{"function": "structure", "thickness": -10}, {"function": "finish", "thickness": 300}]}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "thickness": 0}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "thickness": 100, "material": wall}),
            "ferro.model.not_a_material",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "name": "Int 100"}),
            "ferro.model.duplicate_name",
        ),
        (
            "set_floor_type",
            json!({"floor_type": ft, "name": ""}),
            "ferro.model.invalid_name",
        ),
    ];
    for (tool, args, code) in cases {
        expect_code(&mut t.s, tool, args, code);
    }
}

#[test]
fn total_thickness_tolerance_edge() {
    let mut t = fixture();
    expect_code(
        &mut t.s,
        "set_floor_type",
        json!({"floor_type": t.ft, "layers": [
            {"function": "membrane", "thickness": 0},
            {"function": "structure", "thickness": 0.49}]}),
        "ferro.model.invalid_structure",
    );
    // A zero-thickness membrane is a valid layer; 0.51 mm in total is enough.
    expect_ok(
        &mut t.s,
        "set_floor_type",
        json!({"floor_type": t.ft, "layers": [
            {"function": "membrane", "thickness": 0},
            {"function": "structure", "thickness": 0.51}]}),
    );
    assert!((thickness(&t.s, t.floor) - 0.51).abs() < 1e-9);
}

#[test]
fn edits_apply_to_pinned_instances() {
    let mut t = fixture();
    run(
        &mut t.s,
        "set_pinned",
        json!({"elements": t.walls, "pinned": true}),
    );
    expect_ok(
        &mut t.s,
        "set_wall_type",
        json!({"wall_type": t.wt, "thickness": 250}),
    );
    assert!((thickness(&t.s, t.walls[1]) - 250.0).abs() < 1e-9);
}

#[test]
fn frozen_instances_keep_their_geometry() {
    let mut t = fixture();
    let frozen = t.walls[1];
    run(
        &mut t.s,
        "set_geometry_source",
        json!({"element": frozen, "source": "direct"}),
    );
    let before = geometry(&t.s, frozen).bounding_box().expect("box");
    expect_ok(
        &mut t.s,
        "set_wall_type",
        json!({"wall_type": t.wt, "thickness": 400}),
    );
    let after = geometry(&t.s, frozen).bounding_box().expect("box");
    assert!(before.min.is_almost_equal(after.min) && before.max.is_almost_equal(after.max));
    assert!((thickness(&t.s, t.walls[0]) - 400.0).abs() < 1e-9);
}

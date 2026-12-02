//! Family host cuts and voids through `SolidcoreKernel` (ADR 0013 §2.6,
//! §3): a floor drain cuts its floor, a family void is subtracted from its
//! solids, and a door cuts its wall with the same volume as an opening.
//! Lengths in mm.

use ferro_core::model::ElementId;
use ferro_core::ops::{AnyCommand, ExecContext, Failure, Outcome, SequentialIds};
use ferro_core::{Document, Session};
use ferro_kernel::SolidcoreKernel;
use serde_json::{json, Value};
use std::sync::Arc;

fn session() -> Session {
    Session::new(
        Document::new("Families"),
        Box::new(SequentialIds::new(1_764_000_000_000)),
    )
    .with_kernel(Arc::new(SolidcoreKernel::new()))
}

fn p(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

fn try_run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    let cmd = AnyCommand::from_tool(tool, &args).unwrap_or_else(|m| panic!("{tool}: {m}"));
    s.execute(cmd, &ExecContext::user())
}

fn run(s: &mut Session, tool: &str, args: Value) -> Outcome {
    try_run(s, tool, args.clone()).unwrap_or_else(|f| panic!("{tool} {args}: {f:?}"))
}

fn id(o: &Outcome) -> ElementId {
    serde_json::from_value(o.output["element"].clone()).expect("element")
}

fn volume(s: &Session, e: ElementId) -> f64 {
    s.doc()
        .get(e)
        .and_then(|e| e.geometry())
        .map(|g| g.volume())
        .unwrap_or(0.0)
}

fn first_type(o: &Outcome) -> ElementId {
    serde_json::from_value(o.output["types"][0].clone()).expect("type")
}

fn drain() -> Value {
    json!({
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
    })
}

#[test]
fn a_floor_drain_family_cuts_its_floor_with_the_kernel() {
    let mut s = session();
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let t = first_type(&run(&mut s, "load_family", json!({ "family": drain() })));
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x":0,"y":0},{"x":4000,"y":0},{"x":4000,"y":4000},{"x":0,"y":4000}], "level": l1}),
    ));
    let v0 = volume(&s, floor);
    let o = run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(2000.0, 2000.0, 0.0), "host": {"element": floor}}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let v1 = volume(&s, floor);
    assert!((v0 - v1 - 160.0 * 160.0 * 200.0).abs() < 1.0, "{v0} {v1}");
    // The grate itself is the instance body: 200 × 200 × 10.
    let inst = id(&o);
    assert!((volume(&s, inst) - 200.0 * 200.0 * 10.0).abs() < 1.0);
    // Moving the drain moves the hole; deleting it closes the floor.
    run(
        &mut s,
        "move_elements",
        json!({"elements": [inst], "vector": {"x": 500, "y": 0, "z": 0}}),
    );
    assert!((volume(&s, floor) - v1).abs() < 1.0);
    run(&mut s, "delete_elements", json!({"elements": [inst]}));
    assert!((volume(&s, floor) - v0).abs() < 1.0);
}

#[test]
fn family_voids_are_subtracted_from_its_solids() {
    let mut s = session();
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let planter = json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000ee",
            "name": "Planter", "category": "furniture", "version": 1,
            "forms": [
                {"name": "box", "kind": "extrusion", "normal": "z",
                 "profile": [[-500, -500], [500, -500], [500, 500], [-500, 500]], "start": 0, "end": 600},
                {"name": "soil", "kind": "extrusion", "normal": "z", "void": true,
                 "profile": [[-400, -400], [400, -400], [400, 400], [-400, 400]], "start": 100, "end": 700}
            ]
        },
        "types": [{"name": "1000"}]
    });
    let t = first_type(&run(&mut s, "load_family", json!({ "family": planter })));
    let o = run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(0.0, 0.0, 0.0), "level": l1}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let v = volume(&s, id(&o));
    let want = 1000.0 * 1000.0 * 600.0 - 800.0 * 800.0 * 500.0;
    assert!((v - want).abs() < 1.0, "{v} {want}");
}

#[test]
fn a_basic_door_cuts_its_wall_like_an_opening() {
    let door = serde_json::to_value(ferro_core::model::family::basic_door().unwrap()).unwrap();
    let mut a = session();
    let mut b = session();
    let mut walls = Vec::new();
    for s in [&mut a, &mut b] {
        let l1 = id(&run(
            s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ));
        walls.push(id(&run(
            s,
            "create_wall",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
        )));
    }
    run(
        &mut a,
        "create_opening",
        json!({"wall": walls[0], "kind": "door", "position": 2000}),
    );
    let t = first_type(&run(&mut b, "load_family", json!({ "family": door })));
    run(
        &mut b,
        "place_family_instance",
        json!({"type": t, "point": p(2000.0, 0.0, 0.0), "host": {"element": walls[1]}}),
    );
    assert!((volume(&a, walls[0]) - volume(&b, walls[1])).abs() < 1.0);
}

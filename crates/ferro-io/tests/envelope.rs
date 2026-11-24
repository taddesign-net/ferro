//! Roofs, ceilings and floor slopes in files (ADR 0015 §4, format 8): body
//! kind tags `roof`, `roof_type`, `ceiling`, `ceiling_type`, and the floor
//! `slope` (omitted when flat, so older floors write as before).

use ferro_core::model::{Document, ElementBody};
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::Session;
use ferro_io::{document_from_json, document_to_json, FORMAT_VERSION};
use serde_json::{json, Value};

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).unwrap_or_else(|m| panic!("{tool}: {m}"));
    s.execute(cmd, &ExecContext::user())
        .unwrap_or_else(|f| panic!("{tool} {args}: {f:?}"))
        .output
}

fn envelope() -> Session {
    let mut s = Session::new(Document::new("Envelope"), Box::new(SequentialIds::new(1)));
    let l1 = run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    )["element"]
        .clone();
    let l2 = run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    )["element"]
        .clone();
    let rect = json!([{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000},{"x":0,"y":4000}]);
    run(
        &mut s,
        "create_roof",
        json!({"points": rect, "level": l2, "overhang": 400, "cut_off": 900,
               "edges": [{}, {"defines_slope": false}, {}, {"defines_slope": false, "overhang": 0}]}),
    );
    run(
        &mut s,
        "create_roof",
        json!({"profile": [{"x":10000,"y":0,"z":0},{"x":10000,"y":2000,"z":1200},{"x":10000,"y":4000,"z":0}],
               "extrusion_start": -100, "extrusion_end": 5000, "level": l2}),
    );
    run(
        &mut s,
        "create_ceiling",
        json!({"points": rect, "level": l1, "slope": {"edge": 2, "angle": 0.1}}),
    );
    run(&mut s, "create_floor", json!({"points": rect, "level": l1}));
    run(
        &mut s,
        "create_floor",
        json!({"points": rect, "level": l2, "slope": {"edge": 1, "angle": -0.05}}),
    );
    s
}

#[test]
fn envelope_elements_round_trip_in_the_current_format() {
    let s = envelope();
    let text = document_to_json(s.doc()).expect("save");
    let root: Value = serde_json::from_str(&text).expect("json");
    assert_eq!(root["format_version"], json!(FORMAT_VERSION));
    for tag in [
        "\"roof\"",
        "\"roof_type\"",
        "\"ceiling\"",
        "\"ceiling_type\"",
        "\"footprint\"",
        "\"extrusion\"",
    ] {
        assert!(text.contains(tag), "{tag} written");
    }
    let back = document_from_json(&text).expect("load");
    assert_eq!(document_to_json(&back).expect("save again"), text);
    let kinds = |d: &Document| {
        let mut v: Vec<&'static str> = d.elements().map(|e| e.body.kind()).collect();
        v.sort_unstable();
        v
    };
    assert_eq!(kinds(&back), kinds(s.doc()));
    // Geometry is regenerated on load and matches.
    for e in s.doc().elements() {
        if matches!(
            e.body,
            ElementBody::Roof(_) | ElementBody::Ceiling(_) | ElementBody::Floor(_)
        ) {
            let other = back.elements().find(|b| b.uid == e.uid).expect("same uid");
            let (a, b) = (e.geometry().expect("a"), other.geometry().expect("b"));
            assert!((a.volume() - b.volume()).abs() < 1e-6 * a.volume().abs().max(1.0));
        }
    }
}

#[test]
fn flat_floors_write_no_slope_key() {
    let s = envelope();
    let text = document_to_json(s.doc()).expect("save");
    let root: Value = serde_json::from_str(&text).expect("json");
    let floors: Vec<&Value> = root["elements"]
        .as_array()
        .expect("elements")
        .iter()
        .filter(|e| e["body"]["kind"] == "floor")
        .collect();
    assert_eq!(floors.len(), 2);
    assert_eq!(
        floors
            .iter()
            .filter(|f| f["body"].get("slope").is_some())
            .count(),
        1
    );
}

//! Annotation (ADR 0016) through the file format: text notes, dimensions,
//! tags and their types save and load exactly, references as uids; IFC
//! leaves annotation out by default.

use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::Session;
use ferro_io::{document_from_json, document_to_json, export_ifc};
use serde_json::{json, Value};

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).expect("arguments");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

fn id(o: &Value) -> ElementId {
    serde_json::from_value(o["element"].clone()).expect("element")
}

fn p(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y, "z": 0.0})
}

fn annotated() -> Session {
    let mut s = Session::new(Document::new("A"), Box::new(SequentialIds::new(7)));
    let level = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0), "end": p(5000.0, 0.0), "level": level}),
    ));
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 1000}),
    ));
    let view = id(&run(
        &mut s,
        "create_view",
        json!({"name": "Plan", "view_type": "plan_view", "level": level}),
    ));
    run(
        &mut s,
        "create_text_note",
        json!({"content": "Cửa chính\nline 2", "scope": {"view": view}, "origin": p(500.0, -800.0),
               "leaders": [{"end": p(1000.0, 0.0), "elbow": p(800.0, -400.0)}],
               "format": {"bold": true, "case": "title"}, "align": {"horizontal": "center"}}),
    );
    run(
        &mut s,
        "create_text_note",
        json!({"content": "Model", "scope": "model", "origin": p(0.0, 2000.0),
               "facing": {"kind": "plane", "x_dir": p(1.0, 0.0), "up": p(0.0, 1.0)}}),
    );
    run(
        &mut s,
        "create_dimension",
        json!({"references": [{"kind": "element", "element": wall, "anchor": "location_start"},
                              {"kind": "element", "element": door, "anchor": "center"}], "offset": -600}),
    );
    run(
        &mut s,
        "create_annotation_tag",
        json!({"tagged": door, "scope": {"view": view}, "leader": true}),
    );
    s
}

#[test]
fn annotation_saves_and_loads_exactly() {
    let s = annotated();
    let text = document_to_json(s.doc()).expect("save");
    assert!(text.contains("\"kind\": \"text_note\"") || text.contains("\"kind\":\"text_note\""));
    assert!(text.contains("dimension_kind"));
    let back = document_from_json(&text).expect("load");
    for e in s.doc().elements() {
        assert_eq!(back.get(e.id), Some(e), "{}", e.label());
    }
    assert_eq!(document_to_json(&back).expect("save again"), text);
    let kinds: Vec<&str> = back.elements().map(|e| e.body.kind()).collect();
    for k in [
        "text_note",
        "text_note_type",
        "dimension",
        "dimension_type",
        "annotation_tag",
        "annotation_tag_type",
    ] {
        assert!(kinds.contains(&k), "{k} saved");
    }
}

#[test]
fn ifc_writes_model_annotation_by_default_and_view_annotation_on_request() {
    let s = annotated();
    let ifc = export_ifc(s.doc(), None).expect("ifc");
    assert!(ifc.contains("IFCDOOR"));
    // The model text note and the model dimension (ADR 0016 §7).
    assert_eq!(ifc.matches("=IFCANNOTATION(").count(), 2);
    assert!(!ifc.contains("'Tag'"));
    let all = ferro_io::export_ifc_with(
        s.doc(),
        None,
        &ferro_io::IfcOptions {
            view_annotation: true,
        },
        None,
    )
    .expect("ifc");
    assert_eq!(all.matches("=IFCANNOTATION(").count(), 4);
    let notes = s
        .doc()
        .elements()
        .filter(|e| matches!(e.body, ElementBody::TextNote(_)))
        .count();
    assert_eq!(notes, 2);
}

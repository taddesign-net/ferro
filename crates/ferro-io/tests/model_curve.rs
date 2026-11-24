//! Model curves and `drive` rows (ADR 0014 §4.4, M7-7.11.6) through the
//! file format: a chain of lines and an arc saves and loads exactly, the
//! drive row keeps its elements, a version 7 file loads unchanged, and IFC
//! leaves model curves out by default.

use ferro_core::model::{Document, ElementBody, ElementId, RelationshipKind};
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

fn p(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

fn with_curves() -> (Session, ElementId, ElementId) {
    let mut s = Session::new(Document::new("C"), Box::new(SequentialIds::new(7)));
    let chain = id(&run(
        &mut s,
        "create_model_curve",
        json!({"curves": [
            {"start": p(0.0, 0.0, 0.0), "end": p(3000.0, 0.0, 0.0)},
            {"start": p(3000.0, 0.0, 0.0), "mid": p(4000.0, 1000.0, 500.0), "end": p(3000.0, 2000.0, 1000.0)}
        ], "name": "Rail"}),
    ));
    let line = id(&run(
        &mut s,
        "create_model_curve",
        json!({"curves": [{"start": p(0.0, 5000.0, 0.0), "end": p(6000.0, 5000.0, 0.0)}]}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 8000.0, 0.0), "end": p(1000.0, 8000.0, 0.0)}),
    ));
    run(
        &mut s,
        "create_relationship",
        json!({"kind": "drive", "elements": [line, wall]}),
    );
    (s, chain, wall)
}

#[test]
fn model_curves_and_drive_rows_save_and_load_exactly() {
    let (s, chain, wall) = with_curves();
    let text = document_to_json(s.doc()).expect("save");
    assert!(text.contains("model_curve"));
    assert!(text.contains("model_lines"));
    assert!(text.contains("\"drive\""));
    let back = document_from_json(&text).expect("load");
    for e in s.doc().elements() {
        assert_eq!(back.get(e.id), Some(e), "{}", e.label());
    }
    assert_eq!(document_to_json(&back).expect("save again"), text);
    let ElementBody::ModelCurve(m) = &back.get(chain).expect("curve").body else {
        panic!("a model curve");
    };
    assert_eq!(m.curves().len(), 2);
    let rows: Vec<_> = back
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Drive)
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].elements[1], wall);
}

#[test]
fn a_version_7_file_loads_unchanged() {
    let mut s = Session::new(Document::new("Old"), Box::new(SequentialIds::new(7)));
    run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(4000.0, 0.0, 0.0)}),
    );
    let text = document_to_json(s.doc()).expect("save");
    let mut v: Value = serde_json::from_str(&text).expect("json");
    v["format_version"] = json!(7);
    let old = serde_json::to_string(&v).expect("json");
    let back = document_from_json(&old).expect("a v7 file loads");
    for e in s.doc().elements() {
        assert_eq!(back.get(e.id), Some(e), "{}", e.label());
    }
}

#[test]
fn ifc_leaves_model_curves_out_by_default() {
    let (s, _, _) = with_curves();
    let ifc = export_ifc(s.doc(), None).expect("ifc");
    assert!(ifc.contains("IFCWALL"));
    assert!(!ifc.contains("IFCANNOTATION"));
}

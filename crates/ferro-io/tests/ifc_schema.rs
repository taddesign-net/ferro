//! IFC4 (ADD2 TC1) attribute counts and inverse rules of the entities the exporter writes,
//! on a model with every tessellated kind (walls, doors, windows, floors,
//! roofs, stairs, Forms). Full schema and rule checks run in IfcOpenShell
//! on the file `write_tessellated_ifc` writes.

use ferro_core::model::Document;
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::Session;
use ferro_io::export_ifc;
use serde_json::{json, Value};

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).unwrap_or_else(|m| panic!("{tool}: {m}"));
    s.execute(cmd, &ExecContext::user())
        .unwrap_or_else(|f| panic!("{tool} {args}: {f:?}"))
        .output["element"]
        .clone()
}

fn model() -> Session {
    let mut s = Session::new(Document::new("Schema"), Box::new(SequentialIds::new(1)));
    let l1 = run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    );
    let l2 = run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    );
    run(
        &mut s,
        "create_walls",
        json!({"points": [{"x":0,"y":0,"z":0},{"x":6000,"y":0,"z":0},{"x":6000,"y":4000,"z":0},{"x":0,"y":4000,"z":0}],
            "closed": true, "level": l1, "top_level": l2}),
    );
    let rect = json!([{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000},{"x":0,"y":4000}]);
    run(&mut s, "create_floor", json!({"points": rect, "level": l1}));
    run(
        &mut s,
        "create_roof",
        json!({"points": rect, "level": l2, "overhang": 400}),
    );
    run(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": {"x": 10000.0, "y": 0.0, "z": 0.0}, "end": {"x": 12000.0, "y": 0.0, "z": 0.0}}],
            "height": 3000}),
    );
    run(
        &mut s,
        "create_box",
        json!({"origin": {"x": 20000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    );
    let wall = s
        .doc()
        .elements()
        .find(|e| e.as_wall().is_some())
        .map(|e| e.id)
        .unwrap();
    run(
        &mut s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 2000}),
    );
    s
}

/// The number of top-level attributes of the entity on a `#n=ENTITY(...);` line.
fn attribute_count(line: &str) -> usize {
    let body = line
        .split_once('(')
        .map(|(_, b)| b.trim_end_matches(';'))
        .unwrap_or_default();
    let body = body.strip_suffix(')').unwrap_or(body);
    let (mut depth, mut quoted, mut count) = (0i32, false, 1usize);
    for c in body.chars() {
        match c {
            '\'' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => count += 1,
            _ => {}
        }
    }
    count
}

#[test]
fn point_lists_have_the_ifc4_attribute_count() {
    let ifc = export_ifc(model().doc(), None).expect("ifc");
    let lists: Vec<&str> = ifc
        .lines()
        .filter(|l| l.contains("=IFCCARTESIANPOINTLIST3D("))
        .collect();
    assert!(lists.len() >= 5, "walls, floor, roof, stair, box, door");
    for l in lists {
        // IFC4 ADD2 TC1: CoordList only (TagList is IFC4.3).
        assert_eq!(attribute_count(l), 1, "{}", &l[..l.len().min(80)]);
    }
    for l in ifc
        .lines()
        .filter(|l| l.contains("=IFCTRIANGULATEDFACESET("))
    {
        assert_eq!(attribute_count(l), 5, "{}", &l[..l.len().min(80)]);
    }
}

#[test]
fn every_product_shape_belongs_to_a_product() {
    let ifc = export_ifc(model().doc(), None).expect("ifc");
    let shapes: Vec<&str> = ifc
        .lines()
        .filter(|l| l.contains("=IFCPRODUCTDEFINITIONSHAPE("))
        .filter_map(|l| l.split('=').next())
        .collect();
    assert!(!shapes.is_empty());
    for id in shapes {
        let used = ifc.lines().any(|l| {
            !l.starts_with(&format!("{id}="))
                && (l.contains(&format!("{id},")) || l.contains(&format!("{id})")))
        });
        // IFC4 inverse ShapeOfProduct SET [1:?]: an unused shape is invalid.
        assert!(used, "{id} is not any product's representation");
    }
    assert!(!ifc.contains("#0,") && !ifc.contains("#0)"));
}

#[test]
fn attribute_counting_skips_nested_lists_and_strings() {
    assert_eq!(attribute_count("#1=IFCX(((1.,2.),(3.,4.)));"), 1);
    assert_eq!(attribute_count("#1=IFCX(((1.,2.)),$);"), 2);
    assert_eq!(attribute_count("#1=IFCX('a,b',(1,2),$);"), 3);
}

/// Writes the export for IfcOpenShell (`FERRO_IFC_OUT=<path>`;
/// `cargo test -p ferro-io --test ifc_schema -- --ignored`).
#[test]
#[ignore]
fn write_tessellated_ifc() {
    let ifc = export_ifc(model().doc(), None).expect("ifc");
    let path = std::env::var("FERRO_IFC_OUT").unwrap_or_else(|_| "tessellated.ifc".into());
    std::fs::write(path, ifc).expect("write");
}

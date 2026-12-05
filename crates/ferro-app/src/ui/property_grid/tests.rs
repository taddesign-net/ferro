//! Every body with a schema gets editable rows that round-trip through its
//! own command, and every edited type duplicates through its create
//! command (ADR 0022 amendment 2).

use super::*;
use crate::app::FerroApp;
use ferro_core::model::Document;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;

fn p(x: f64, y: f64, z: f64) -> Value {
    json!([x, y, z])
}

fn exec(s: &mut Session, tool: &str, args: Value) -> Value {
    s.execute(
        AnyCommand::from_tool(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}")),
        &ExecContext::user(),
    )
    .unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
    .output
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).expect("element id")
}

fn first(v: &Value, key: &str) -> ElementId {
    serde_json::from_value(v[key][0].clone()).expect("first id")
}

/// One element of every kind the grid edits, and their types.
fn project() -> Session {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let s = &mut s;
    let l1 = id(&exec(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let l2 = id(&exec(
        s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    ));
    exec(s, "create_level", json!({"name": "L3", "elevation": 6000}));
    let mat = id(&exec(
        s,
        "create_material",
        json!({"name": "Concrete", "color": "#808080"}),
    ));
    exec(
        s,
        "create_material",
        json!({"name": "Steel", "color": "#404040"}),
    );
    let wall = id(&exec(
        s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    let wall2 = id(&exec(
        s,
        "create_wall",
        json!({"start": p(6000.0, 0.0, 0.0), "end": p(6000.0, 4000.0, 0.0), "level": l1, "top_level": l2}),
    ));
    let o = exec(
        s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 1500}),
    );
    let door = id(&o);
    let door_type: ElementId = serde_json::from_value(o["type"].clone()).expect("door type");
    let view = id(&exec(
        s,
        "create_view",
        json!({"name": "3D", "view_type": "view_3d"}),
    ));
    exec(
        s,
        "place_family_instance",
        json!({"type": door_type, "point": p(6000.0, 2000.0, 0.0), "host": {"element": wall2}}),
    );
    let ct = id(&exec(
        s,
        "create_column_type",
        json!({"name": "C 400", "profile": {"shape": "rectangle", "w": 400, "d": 400}, "material": mat}),
    ));
    exec(
        s,
        "create_column",
        json!({"location": p(40_000.0, 0.0, 0.0), "level": l1, "top_level": l2, "column_type": ct}),
    );
    let bt = id(&exec(
        s,
        "create_beam_type",
        json!({"name": "IPE 300", "profile": {"shape": "i", "h": 300, "b": 150, "tw": 7.1, "tf": 10.7}}),
    ));
    exec(
        s,
        "create_beam",
        json!({"start": p(40_000.0, 0.0, 0.0), "end": p(46_000.0, 0.0, 0.0), "level": l2, "beam_type": bt}),
    );
    exec(
        s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(-3000.0, -3000.0, 0.0), "level": l1}),
    );
    exec(
        s,
        "create_grid",
        json!({"start": p(40_000.0, -5000.0, 0.0), "end": p(40_000.0, 5000.0, 0.0)}),
    );
    exec(
        s,
        "create_reference_plane",
        json!({"origin": p(50_000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0), "name": "RP"}),
    );
    let rt = id(&exec(
        s,
        "create_roof_type",
        json!({"name": "Roof 250", "thickness": 250, "material": mat}),
    ));
    exec(
        s,
        "create_roof",
        json!({"points": [[0,0],[6000,0],[6000,4000],[0,4000]],
               "level": l2, "overhang": 300, "slope": 0.5, "roof_type": rt}),
    );
    let cet = id(&exec(
        s,
        "create_ceiling_type",
        json!({"name": "Board 20", "thickness": 20}),
    ));
    exec(
        s,
        "create_ceiling",
        json!({"points": [[0,0],[6000,0],[6000,4000],[0,4000]], "level": l1, "offset": 2700, "ceiling_type": cet}),
    );
    let stair = id(&exec(
        s,
        "create_stair",
        json!({"runs": [{"start": p(40_000.0, 5000.0, 0.0), "end": p(44_480.0, 5000.0, 0.0), "width": 1200}], "level": l1, "top_level": l2}),
    ));
    exec(s, "create_railing", json!({"host": stair, "side": "left"}));
    exec(
        s,
        "create_room",
        json!({"point": p(3000.0, 2500.0, 0.0), "level": l1, "number": "101"}),
    );
    exec(
        s,
        "create_text_note",
        json!({"content": "Note", "scope": {"view": view}, "origin": p(3000.0, -1500.0, 0.0)}),
    );
    exec(
        s,
        "create_dimension",
        json!({"references": [
            {"kind": "element", "element": wall, "anchor": "location_start"},
            {"kind": "element", "element": wall, "anchor": "location_end"}], "offset": -1000}),
    );
    exec(
        s,
        "create_annotation_tag",
        json!({"tagged": door, "scope": {"view": view}}),
    );
    exec(
        s,
        "create_model_curve",
        json!({"curves": [{"start": p(9000.0, 0.0, 0.0), "end": p(9000.0, 4000.0, 0.0)}]}),
    );
    let sys_type = id(&exec(
        s,
        "create_mep_system_type",
        json!({"name": "Sanitary", "classification": "sanitary"}),
    ));
    exec(
        s,
        "create_mep_system_type",
        json!({"name": "Vent", "classification": "vent"}),
    );
    exec(
        s,
        "create_mep_system_type",
        json!({"name": "Supply air", "classification": "supply_air"}),
    );
    let o = exec(
        s,
        "create_pipe",
        json!({"level": l1, "points": [p(0.0, 60_000.0, 3000.0), p(4000.0, 60_000.0, 3000.0)],
               "size": {"diameter": 50}, "system_type": sys_type}),
    );
    let pipe = first(&o, "curves");
    exec(
        s,
        "create_mep_system",
        json!({"system_type": sys_type, "elements": [pipe]}),
    );
    exec(
        s,
        "create_duct",
        json!({"level": l1, "points": [p(0.0, 66_000.0, 3000.0), p(4000.0, 66_000.0, 3000.0)], "size": {"width": 400, "height": 200}}),
    );
    exec(
        s,
        "create_flex_duct",
        json!({"level": l1, "points": [p(0.0, 72_000.0, 3000.0), p(1000.0, 72_500.0, 3000.0), p(2000.0, 72_000.0, 3000.0)], "size": {"diameter": 200}}),
    );
    exec(
        s,
        "create_stair_type",
        json!({"name": "Stringer stair", "stringer_width": 50, "stringer_depth": 250}),
    );
    exec(
        s,
        "create_text_note_type",
        json!({"name": "Note 5", "height": 5, "size_basis": "paper"}),
    );
    exec(
        s,
        "create_dimension_type",
        json!({"name": "Dim 3", "height": 3, "size_basis": "paper"}),
    );
    exec(
        s,
        "create_annotation_tag_type",
        json!({"name": "Door tag", "tagged_category": "doors"}),
    );
    exec(s, "create_workset", json!({"name": "Shell"}));
    std::mem::replace(
        s,
        Session::new(Document::new("x"), Box::new(SequentialIds::new(1))),
    )
}

/// A different valid value for `row`, in internal units.
fn other_value(doc: &Document, e: &Element, row: &Row) -> Value {
    match row.kind {
        RowValue::Quantity(QuantitySpec::Angle) => json!(row.value.as_f64().unwrap_or(0.0) + 0.1),
        RowValue::Quantity(_) => {
            let v = row.value.as_f64().unwrap_or(0.0);
            // Grow sizes a little; offsets move 10 mm.
            json!(if v > 20.0 { v * 1.1 } else { v + 10.0 })
        }
        RowValue::Count => json!(if matches!(e.body, ElementBody::Stair(_)) {
            18
        } else {
            1
        }),
        RowValue::Text => {
            let t = row.value.as_str().unwrap_or_default();
            json!(if t.is_empty() {
                "X".to_string()
            } else {
                format!("{t} 2")
            })
        }
        RowValue::OptionalText => json!("~"),
        RowValue::Bool => json!(!row.value.as_bool().unwrap_or(false)),
        RowValue::Choice(names) => {
            let cur = row.value.as_str().unwrap_or_default();
            json!(names.iter().find(|n| **n != cur).copied().unwrap_or(cur))
        }
        RowValue::Level | RowValue::Material | RowValue::SystemType => {
            let cur = row.value.as_u64();
            // The last one: the highest level (L3), so a top stays above
            // its base.
            let other = choices(doc, row.kind, row.owner)
                .into_iter()
                .map(|(id, _)| id.0)
                .rfind(|id| Some(*id) != cur);
            json!(other)
        }
        RowValue::Action => json!(true),
    }
}

/// Values equal for the row's kind (quantities within 1e-6).
fn same(kind: RowValue, a: &Value, b: &Value) -> bool {
    match kind {
        RowValue::Quantity(_) => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => (x - y).abs() < 1e-6,
            _ => false,
        },
        RowValue::Action => true,
        _ => a == b,
    }
}

#[test]
fn every_row_round_trips_through_its_command_as_one_undo_step() {
    let mut s = project();
    let ids: Vec<ElementId> = s.doc().elements().map(|e| e.id).collect();
    let mut kinds_seen = std::collections::BTreeSet::new();
    let mut failures = Vec::new();
    let mut checked = 0;
    for id in ids {
        let e = s.doc().get(id).expect("element").clone();
        let rows = rows(s.doc(), &e);
        if rows.is_empty() {
            continue;
        }
        let kind = serde_json::to_value(&e.body).expect("body")["kind"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        for (i, row) in rows.iter().enumerate() {
            let new = other_value(s.doc(), &e, row);
            let cmd = match row.command_for(new.clone()) {
                Ok(c) => c,
                Err(m) => {
                    failures.push(format!("{kind} {}: {m}", row.label));
                    continue;
                }
            };
            let before = s.doc().clone();
            let undo_depth = s.undo_name().map(str::to_string);
            if let Err(f) = s.execute(cmd, &ExecContext::user()) {
                // The command's own rules refuse these on purpose; the
                // panel shows the message.
                let expected = REFUSED
                    .iter()
                    .any(|(k, l, c)| *k == kind && *l == row.label && f[0].code == *c);
                if !expected {
                    failures.push(format!("{kind} {} = {new}: {f:?}", row.label));
                }
                continue;
            }
            // Round trip: the grid now shows the new value.
            let after = rows_of(&s, id);
            let shown = after
                .iter()
                .find(|r| r.label == row.label)
                .map(|r| r.value.clone());
            // MEP sizes snap to the type's segment sizes: the value moves.
            let snapped = kind == "mep_curve"
                && ["Diameter", "Width", "Height"]
                    .iter()
                    .any(|w| row.label.contains(w));
            let ok = match &shown {
                Some(v) if snapped => !same(row.kind, v, &row.value),
                Some(v) => same(row.kind, v, &new),
                None => false,
            };
            if !ok {
                failures.push(format!(
                    "{kind} {}: set {new}, shows {:?}",
                    row.label,
                    after.get(i).map(|r| &r.value)
                ));
                continue;
            }
            // One undo step restores the document.
            s.undo().expect("undo");
            assert_eq!(s.undo_name().map(str::to_string), undo_depth);
            assert_eq!(
                serde_json::to_value(s.doc()).ok(),
                serde_json::to_value(&before).ok(),
                "{kind} {}: undo",
                row.label
            );
            kinds_seen.insert(kind.clone());
            checked += 1;
        }
    }
    assert!(
        failures.is_empty(),
        "rows that do not round-trip:\n{}",
        failures.join("\n")
    );
    for k in [
        "column",
        "beam",
        "foundation",
        "grid",
        "reference_plane",
        "roof",
        "ceiling",
        "stair",
        "railing",
        "room",
        "text_note",
        "dimension",
        "annotation_tag",
        "model_curve",
        "family_instance",
        "mep_curve",
        "mep_system",
        "workset",
        "column_type",
        "beam_type",
        "roof_type",
        "ceiling_type",
        "stair_type",
        "railing_type",
        "text_note_type",
        "dimension_type",
        "annotation_tag_type",
        "foundation_type",
        "family_type",
        "mep_curve_type",
        "mep_system_type",
    ] {
        assert!(
            kinds_seen.contains(k),
            "{k} has no editable row that round-trips"
        );
    }
    assert!(checked > 100, "{checked} rows checked");
}

/// Edits the command refuses by design: (body kind, row, code).
const REFUSED: &[(&str, &str, &str)] = &[
    // A model-size text height is out of range on paper.
    (
        "dimension_type",
        "Size Basis",
        "ferro.annotation.invalid_text_height",
    ),
    (
        "text_note_type",
        "Size Basis",
        "ferro.annotation.invalid_text_height",
    ),
    (
        "annotation_tag_type",
        "Size Basis",
        "ferro.annotation.invalid_text_height",
    ),
    // A base moved above its own top constraint is refused.
    ("wall", "Base Constraint", "ferro.wall.no_height"),
    ("column", "Base Level", "ferro.column.no_height"),
    ("stair", "Base Level", "ferro.stair.no_height"),
    // The default workset stays default until another is made default.
    ("workset", "Default", "ferro.model.invalid_workset"),
];

fn rows_of(s: &Session, id: ElementId) -> Vec<Row> {
    s.doc()
        .get(id)
        .map(|e| rows(s.doc(), e))
        .unwrap_or_default()
}

#[test]
fn every_edited_type_duplicates_with_the_same_values() {
    let mut s = project();
    let types: Vec<Element> = s
        .doc()
        .elements()
        .filter(|e| is_edited_type(e))
        .cloned()
        .collect();
    assert!(types.len() >= 13, "{} types", types.len());
    for t in types {
        let name = unique_copy_name(s.doc(), &t);
        assert_ne!(name, t.label());
        let cmd = duplicate(&t, &name).unwrap_or_else(|| panic!("{}: no duplicate", t.label()));
        let out = s
            .execute(cmd, &ExecContext::user())
            .unwrap_or_else(|f| panic!("{}: {f:?}", t.label()))
            .output;
        let copy = s.doc().get(id(&out)).expect("copy").clone();
        assert_eq!(copy.name.as_deref(), Some(name.as_str()));
        assert_eq!(copy.category, t.category, "{}", t.label());
        assert_eq!(copy.body, t.body, "{}: same values", t.label());
        assert_eq!(copy.params, t.params, "{}: same parameters", t.label());
        // The copy is a sibling: listed with the original.
        assert!(sibling_types(s.doc(), &t)
            .iter()
            .any(|(i, _)| *i == copy.id));
        s.undo().expect("undo");
        assert!(s.doc().get(copy.id).is_none(), "one undo step");
    }
}

#[test]
fn name_rows_replace_the_generic_name_row_only_where_the_command_renames() {
    let s = project();
    let by_kind = |k: &str| {
        s.doc()
            .elements()
            .find(|e| {
                serde_json::to_value(&e.body)
                    .ok()
                    .and_then(|v| v["kind"].as_str().map(str::to_string))
                    .as_deref()
                    == Some(k)
            })
            .cloned()
            .expect(k)
    };
    for k in [
        "grid",
        "reference_plane",
        "workset",
        "mep_system",
        "stair_type",
    ] {
        assert!(edits_name(&by_kind(k)), "{k}");
    }
    for k in ["column", "family_instance", "room", "wall"] {
        assert!(!edits_name(&by_kind(k)), "{k}");
    }
    // Walls keep their own Type row (no grid one); levels have no grid.
    assert!(rows(s.doc(), &by_kind("wall"))
        .iter()
        .all(|r| r.command == "set_wall" && !r.label.contains("Type")));
    assert!(rows(s.doc(), &by_kind("level")).is_empty());
}

#[test]
fn keep_and_merge_arguments_preserve_the_rest_of_the_value() {
    let s = project();
    let col = s
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::Column(_)))
        .cloned()
        .expect("column");
    let rows = rows(s.doc(), &col);
    let level = rows
        .iter()
        .find(|r| r.label == "Top Level")
        .expect("top level");
    // Changing the top level sends the offset along.
    assert!(level.template.contains_key("top_offset"));
    let ct = s
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::ColumnType(_)))
        .cloned()
        .expect("column type");
    let w = super::rows(s.doc(), &ct)
        .into_iter()
        .find(|r| r.label == "Profile w")
        .expect("profile w");
    // A profile edit sends the whole profile with the new width.
    let AnyCommand::SetColumnType(c) = w.command_for(json!(500.0)).expect("command") else {
        panic!("set_column_type")
    };
    let p = serde_json::to_value(c.profile).expect("profile");
    assert_eq!(
        (p["shape"].as_str(), p["w"].as_f64(), p["d"].as_f64()),
        (Some("rectangle"), Some(500.0), Some(400.0))
    );
    // A circle profile has no width row.
    let mut circle = ct.clone();
    circle.body = serde_json::from_value(
        json!({"kind": "column_type", "profile": {"shape": "circle", "d": 300}}),
    )
    .expect("body");
    let no_w: Vec<String> = super::rows(s.doc(), &circle)
        .into_iter()
        .map(|r| r.label)
        .collect();
    assert!(no_w.iter().all(|l| l != "Profile w"));
    assert!(no_w.iter().any(|l| l == "Profile d"));
}

/// Every text drawn in a frame's shapes.
fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// Headless frames of the whole app (no GPU) with each element of the
/// fixture selected: Properties draws its generated rows and the Type
/// properties section, and the four manage windows open. Ignored like
/// `ui_smoke` (it starts Ferro Link and sets `FERRO_HOME`).
#[test]
#[ignore]
fn properties_and_manage_windows_draw_headless() {
    use eframe::App as _;
    let home = std::env::temp_dir().join(format!("ferro-ui-props-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let ctx = egui::Context::default();
    let mut app = FerroApp::with_context(&ctx, None);
    let mut frame = eframe::Frame::_new_kittest();
    let input = || egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1600.0, 3200.0),
        )),
        ..Default::default()
    };
    let mut frames = |app: &mut FerroApp, n: usize| -> Vec<String> {
        let mut all = Vec::new();
        for _ in 0..n {
            let mut out = ctx.run_ui(input(), |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            all = texts(&out.shapes);
        }
        all
    };
    app.new_document();
    let s = project();
    app.session.replace_document(s.doc().clone());
    app.refresh_view();
    frames(&mut app, 2);
    let column = s
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::Column(_)))
        .map(|e| e.id)
        .expect("column");
    let ids: Vec<ElementId> = s.doc().elements().map(|e| e.id).collect();
    for id in ids {
        *app.interaction.selection_mut() = [id].into_iter().collect();
        let shown = frames(&mut app, 2);
        let e = s.doc().get(id).expect("element");
        if id == column {
            for want in ["Base Offset", "Top Level", "Rotation"] {
                assert!(
                    shown.iter().any(|t| t == want),
                    "column row {want}: {shown:?}"
                );
            }
            assert!(
                shown
                    .iter()
                    .any(|t| t.starts_with("Type properties: C 400")),
                "type section: {shown:?}"
            );
            assert!(shown.iter().any(|t| t == "Profile w"));
            assert!(shown.iter().any(|t| t == "Duplicate…"));
        }
        if is_edited_type(e) {
            assert!(shown.iter().any(|t| t == "Type Name"), "{}", e.label());
        }
    }
    app.interaction.selection_mut().clear();
    app.manage.phases_open = true;
    app.manage.parameters_open = true;
    app.manage.load_family_open = true;
    app.manage.open_tag_all();
    let shown = frames(&mut app, 3);
    for want in [
        "Phases",
        "Project Parameters",
        "Load Family",
        "Tag All Not Tagged",
        "Add phase",
        "Add parameter",
        "Open file…",
    ] {
        assert!(shown.iter().any(|t| t == want), "{want}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn wall_and_floor_rows_edit_through_their_set_command() {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let w = id(&exec(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(5000.0, 0.0, 0.0)}),
    ));
    let edit = |s: &mut Session, e: ElementId, label: &str, v: Value| {
        let el = s.doc().get(e).expect("element").clone();
        let row = rows(s.doc(), &el)
            .into_iter()
            .find(|r| r.label == label)
            .unwrap_or_else(|| panic!("no {label} row"));
        s.execute(row.command_for(v).expect("command"), &ExecContext::user())
            .expect("edit runs");
    };
    let labels: Vec<String> = rows_of(&s, w).into_iter().map(|r| r.label).collect();
    assert!(
        labels.iter().any(|l| l == "Unconnected Height"),
        "{labels:?}"
    );
    assert!(!labels.iter().any(|l| l == "Top Offset"), "{labels:?}");
    edit(&mut s, w, "Unconnected Height", json!(3500.0));
    edit(&mut s, w, "Base Offset", json!(-100.0));
    edit(&mut s, w, "Location Line", json!("finish_exterior"));
    let body = body_json(s.doc().get(w).expect("wall"));
    assert!((body["top"]["height"].as_f64().expect("h") - 3500.0).abs() < 1e-9);
    assert!((body["base_offset"].as_f64().expect("o") + 100.0).abs() < 1e-9);
    assert_eq!(body["location_line"], "finish_exterior");

    let f = id(&exec(
        &mut s,
        "create_floor",
        json!({"points": [{"x": 0, "y": 0}, {"x": 4000, "y": 0}, {"x": 4000, "y": 4000}]}),
    ));
    edit(&mut s, f, "Height Offset From Level", json!(250.0));
    let body = body_json(s.doc().get(f).expect("floor"));
    assert!((body["offset"].as_f64().expect("offset") - 250.0).abs() < 1e-9);
}

#[test]
fn a_door_family_instance_edits_its_placement_and_size_through_set_opening() {
    let s = project();
    let door = s
        .doc()
        .elements()
        .find(|e| {
            ferro_core::model::opening::opening_kind(s.doc(), e)
                == Some(ferro_core::model::bim::OpeningKind::Door)
        })
        .expect("door");
    let labels: Vec<_> = rows(s.doc(), door)
        .into_iter()
        .filter(|r| r.command == "set_opening")
        .map(|r| r.label)
        .collect();
    assert_eq!(labels, ["Position", "Width", "Height", "Sill Height"]);
}

#[test]
fn every_row_has_a_group_and_a_readable_label() {
    use palette::{entries, group_rank, RowContent};
    let s = project();
    let doc = s.doc();
    let u = doc.project().settings.units.clone();
    let mut checked = 0;
    for e in doc.elements() {
        let grid = rows(doc, e);
        let list = entries(doc, &u, e, &grid);
        for x in &list {
            assert!(!x.label.is_empty(), "{}: empty label", e.label());
            assert!(
                !x.label.contains('.') && !x.label.contains('_'),
                "{}: raw key as label {:?}",
                e.label(),
                x.label
            );
            assert!(
                group_rank(x.group) < ParameterGroup::ALL.len(),
                "{}: {:?}",
                e.label(),
                x.group
            );
            checked += 1;
        }
        let ranks: Vec<usize> = list.iter().map(|x| group_rank(x.group)).collect();
        assert!(
            ranks.windows(2).all(|w| w[0] <= w[1]),
            "{}: groups out of order",
            e.label()
        );
        // Every grid row is listed once.
        let grid_items = list
            .iter()
            .filter(|x| matches!(x.item, RowContent::Grid(_)))
            .count();
        assert_eq!(grid_items, grid.len(), "{}", e.label());
    }
    assert!(checked > 200, "{checked} rows checked");

    let wall = doc
        .elements()
        .find(|e| matches!(e.body, ElementBody::Wall(_)))
        .expect("wall");
    let grid = rows(doc, wall);
    let list = entries(doc, &u, wall, &grid);
    assert_eq!(
        list[0].group,
        ParameterGroup::Constraints,
        "Constraints first"
    );
    let base = list
        .iter()
        .find(|x| x.label == "Base Constraint")
        .expect("Base Constraint");
    let RowContent::Grid(b) = base.item else {
        panic!("Base Constraint is editable");
    };
    assert_eq!(grid[b].kind, RowValue::Level, "a level combo");
    let height = list
        .iter()
        .find(|x| x.label == "Unconnected Height")
        .expect("Unconnected Height");
    assert_eq!(height.group, ParameterGroup::Constraints);
    let RowContent::Grid(i) = height.item else {
        panic!("Unconnected Height is editable");
    };
    assert_eq!(grid[i].value.as_f64(), Some(3000.0));
}

#[test]
fn base_constraint_lists_the_levels_and_moves_the_wall_in_one_step() {
    let mut s = project();
    let wall = s
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::Wall(_)))
        .expect("wall")
        .clone();
    let row = rows(s.doc(), &wall)
        .into_iter()
        .find(|r| r.label == "Base Constraint")
        .expect("Base Constraint row");
    assert_eq!(row.value, json!(wall.level_id));
    let levels = choices(s.doc(), row.kind, wall.id);
    let names: Vec<&str> = levels.iter().map(|(_, n)| n.as_str()).collect();
    assert_eq!(names, ["L1", "L2", "L3"], "the levels by name");
    let l2 = levels[1].0;
    let undo_before = s.undo_name().map(str::to_string);
    let cmd = row.command_for(json!(l2)).expect("set_wall with level");
    s.execute(cmd, &ExecContext::user()).expect("moves");
    assert_eq!(s.doc().get(wall.id).and_then(|e| e.level_id), Some(l2));
    assert_eq!(s.undo_name(), Some("set_wall"));
    s.undo().expect("undo");
    assert_eq!(s.doc().get(wall.id).and_then(|e| e.level_id), wall.level_id);
    assert_eq!(
        s.undo_name().map(str::to_string),
        undo_before,
        "one undo step"
    );
}

/// A door and a window placed by `create_opening` both show *Flip Facing*
/// and *Flip Hand* as checkboxes edited through `set_family_instance`;
/// ticking *Flip Hand* is one undo step that flips the instance's hand.
#[test]
fn property_grid_door_and_window_flip_rows_are_checkboxes() {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let l1 = id(&exec(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let wall = id(&exec(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    for (kind, at) in [("door", 1500), ("window", 4000)] {
        let e = id(&exec(
            &mut s,
            "create_opening",
            json!({"wall": wall, "kind": kind, "position": at}),
        ));
        let el = s.doc().get(e).expect("placed").clone();
        let rows = super::rows(s.doc(), &el);
        for label in ["Flip Facing", "Flip Hand"] {
            let r = rows
                .iter()
                .find(|r| r.label == label)
                .unwrap_or_else(|| panic!("{kind}: no {label} row"));
            assert_eq!(r.kind, RowValue::Bool, "{kind} {label}");
            assert_eq!(r.value, json!(false), "{kind} {label}");
            assert_eq!(r.command, "set_family_instance", "{kind} {label}");
        }
        let hand = rows.iter().find(|r| r.label == "Flip Hand").expect("row");
        let cmd = hand.command_for(json!(true)).expect("command");
        let steps = s.undo_depth();
        s.execute(cmd, &ExecContext::user()).expect("flip hand");
        assert_eq!(s.undo_depth(), steps + 1, "{kind}: one undo step");
        let flipped = match &s.doc().get(e).expect("still there").body {
            ElementBody::FamilyInstance(fi) => (fi.flip_hand, fi.flip_facing),
            b => panic!("{kind}: {b:?}"),
        };
        assert_eq!(flipped, (true, false), "{kind}: hand flipped, facing kept");
    }
}

#[test]
fn no_group_lists_the_same_name_twice() {
    use palette::{entries, RowContent};
    let s = project();
    let doc = s.doc();
    let u = doc.project().settings.units.clone();
    for e in doc.elements() {
        let grid = rows(doc, e);
        let list = entries(doc, &u, e, &grid);
        let mut seen = std::collections::BTreeSet::new();
        for x in &list {
            assert!(
                seen.insert((format!("{:?}", x.group), x.label.clone())),
                "{}: {:?} twice in {:?}",
                e.label(),
                x.label,
                x.group
            );
        }
        if matches!(e.body, ferro_core::model::ElementBody::TextNote(_)) {
            let text: Vec<_> = list.iter().filter(|x| x.label == "Text").collect();
            assert_eq!(text.len(), 1, "one Text row");
            assert!(matches!(text[0].item, RowContent::Grid(_)), "editable");
        }
    }
}

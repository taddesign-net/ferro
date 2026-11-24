//! Annotation scenarios (ADR 0016): text notes, dimensions and tags through
//! the tool path, with their failure codes, cascades, regeneration and
//! exact undo.

use super::scenario_common_tests::*;
use super::*;
use crate::model::annotation_tag::tag_label;
use crate::model::{
    keys, AnnotationScope, Category, DimensionReference, ElementBody, ElementId, TextCase,
    TextFacing,
};
use serde_json::{json, Value};

struct Ax {
    s: Session,
    level: ElementId,
    wall: ElementId,
    door: ElementId,
    view: ElementId,
}

fn fixture() -> Ax {
    let mut s = session();
    let level = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    );
    let wt = id(&run(
        &mut s,
        "create_wall_type",
        json!({"name": "Ext 300", "layers": [
            {"function": "finish", "thickness": 20},
            {"function": "structure", "thickness": 260},
            {"function": "finish", "thickness": 20}]}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": level, "wall_type": wt}),
    ));
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": wall, "kind": "door", "position": 1500}),
    ));
    let view = id(&run(
        &mut s,
        "create_view",
        json!({"name": "L1 plan", "view_type": "plan_view", "level": level}),
    ));
    Ax {
        s,
        level,
        wall,
        door,
        view,
    }
}

fn body(s: &Session, e: ElementId) -> ElementBody {
    s.doc().get(e).expect("element").body.clone()
}

fn text_note(f: &mut Ax, extra: Value) -> Result<Outcome, Vec<Failure>> {
    let mut a = json!({"content": "Phòng ngủ", "scope": {"view": f.view}, "origin": p(1000.0, 1000.0, 0.0)});
    for (k, v) in extra.as_object().expect("object") {
        a[k] = v.clone();
    }
    checked(&mut f.s, "create_text_note", a)
}

fn code(r: Result<Outcome, Vec<Failure>>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(f) => f[0].code.clone(),
    }
}

fn plane(x: Value, up: Value) -> Value {
    json!({"kind": "plane", "x_dir": x, "up": up})
}

// --------------------------------------------------------------- text notes

#[test]
fn text_note_basic_defaults_and_types() {
    let mut f = fixture();
    let n = id(&text_note(&mut f, json!({})).expect("created"));
    let e = f.s.doc().get(n).expect("note").clone();
    assert_eq!(e.category, Category::TextNotes);
    assert_eq!(e.level_id, None, "view text has no level");
    let ty = f.s.doc().get(e.type_id.expect("typed")).expect("type");
    assert_eq!(ty.name.as_deref(), Some("2.5 mm"));
    let names: Vec<_> =
        f.s.doc()
            .elements()
            .filter(|e| matches!(e.body, ElementBody::TextNoteType(_)))
            .filter_map(|e| e.name.clone())
            .collect();
    assert_eq!(names, ["2.5 mm", "3.5 mm", "5 mm"]);
    let m = id(&text_note(
        &mut f,
        json!({"scope": "model", "origin": p(0.0, 0.0, 3500.0),
               "facing": plane(p(1.0, 0.0, 0.0), p(0.0, 0.0, 1.0))}),
    )
    .expect("model text"));
    let me = f.s.doc().get(m).expect("note").clone();
    let model_type =
        f.s.doc()
            .get(me.type_id.expect("t"))
            .and_then(|t| t.name.clone());
    assert_eq!(model_type.as_deref(), Some("Model 250 mm"));
    let l2 =
        f.s.doc()
            .by_category(Category::Levels)
            .find(|l| l.name.as_deref() == Some("L2"))
            .map(|l| l.id);
    assert_eq!(me.level_id, l2, "level from the elevation rule");
    assert!(!crate::model::phase::is_phased_category(&me));
    expect_code(
        &mut f.s,
        "set_element_phase",
        json!({"elements": [m], "created": null}),
        "ferro.model.not_phased",
    );
}

#[test]
fn text_note_degenerate_inputs() {
    let mut f = fixture();
    let cases = [
        (json!({"content": " \n\t "}), "ferro.annotation.empty_text"),
        (
            json!({"content": "x".repeat(4097)}),
            "ferro.annotation.text_too_long",
        ),
        (json!({"content": format!("{}   ", "x".repeat(4096))}), "ok"),
        (
            json!({"facing": plane(p(0.0, 0.0, 0.0), p(0.0, 0.0, 1.0))}),
            "ferro.annotation.invalid_text_frame",
        ),
        (
            json!({"facing": plane(p(1.0, 0.0, 0.0), p(-3.0, 0.0, 0.0))}),
            "ferro.annotation.invalid_text_frame",
        ),
        (json!({"scope": {"view": f.wall}}), "ferro.model.not_a_view"),
        (json!({"scope": {"view": 9999}}), "ferro.model.not_found"),
        (json!({"text_note_type": f.wall}), "ferro.model.wrong_type"),
        (json!({"width": 0}), "ferro.annotation.invalid_text_width"),
        (
            json!({"origin": p(11_000_000.0, 0.0, 0.0)}),
            "ferro.model.out_of_extent",
        ),
        (json!({"origin": p(5_000_000.0, 0.0, 0.0)}), "ok"),
    ];
    for (args, want) in cases {
        assert_eq!(code(text_note(&mut f, args.clone())), want, "{args}");
    }
    let leaders: Vec<Value> = (0..17)
        .map(|i| json!({"end": p(i as f64 * 10.0, 5000.0, 0.0)}))
        .collect();
    assert_eq!(
        code(text_note(&mut f, json!({ "leaders": leaders }))),
        "ferro.annotation.too_many_leaders"
    );
}

#[test]
fn text_note_height_and_leader_tolerance_edges() {
    let mut f = fixture();
    let bad = "ferro.annotation.invalid_text_height";
    for (h, want) in [(0.5, "ok"), (100.0, "ok"), (0.49, bad), (100.5, bad)] {
        assert_eq!(
            code(text_note(&mut f, json!({ "height": h }))),
            want,
            "paper {h}"
        );
    }
    for (h, want) in [(1.0, "ok"), (100_000.0, "ok"), (0.9, bad)] {
        let r = text_note(&mut f, json!({"scope": "model", "height": h}));
        assert_eq!(code(r), want, "model {h}");
    }
    let short = "ferro.annotation.leader_too_short";
    for (d, want) in [(0.005, short), (0.01, short), (0.02, "ok")] {
        let r = text_note(
            &mut f,
            json!({"leaders": [{"end": p(1000.0 + d, 1000.0, 0.0)}]}),
        );
        assert_eq!(code(r), want, "leader {d}");
    }
    let a = 30f64.to_radians();
    let r = text_note(
        &mut f,
        json!({"facing": plane(p(a.cos(), a.sin(), 0.0), p(-a.sin(), a.cos(), 0.0))}),
    );
    assert_eq!(code(r), "ok", "30° baseline");
}

#[test]
fn set_text_note_overrides_clear_and_undo_exactly() {
    let mut f = fixture();
    let n = id(&text_note(&mut f, json!({"format": {"bold": true}})).expect("note"));
    let before = snapshot(&f.s);
    expect_ok(
        &mut f.s,
        "set_text_note",
        json!({"text_note": n, "format": {"bold": null, "case": "upper"}, "height": 5,
               "align": {"horizontal": "center"}}),
    );
    let ElementBody::TextNote(t) = body(&f.s, n) else {
        panic!("note");
    };
    assert_eq!(t.format.bold, None, "null clears the override");
    assert_eq!(t.format.case, Some(TextCase::Upper));
    assert_eq!(t.height.map(|h| h.mm()), Some(5.0));
    expect_ok(
        &mut f.s,
        "set_text_note",
        json!({"text_note": n, "height": null}),
    );
    let ElementBody::TextNote(t) = body(&f.s, n) else {
        panic!("note");
    };
    assert_eq!(t.height, None);
    f.s.undo().expect("undo");
    f.s.undo().expect("undo");
    assert_eq!(snapshot(&f.s), before, "exact undo");
    expect_code(
        &mut f.s,
        "set_text_note",
        json!({"text_note": f.wall, "content": "x"}),
        "ferro.annotation.not_a_text_note",
    );
    expect_code(
        &mut f.s,
        "set_text_note",
        json!({"text_note": n, "content": ""}),
        "ferro.annotation.empty_text",
    );
}

#[test]
fn text_note_types_edit_in_place() {
    let mut f = fixture();
    let n = id(&text_note(&mut f, json!({"height": 0.6})).expect("note"));
    let ty = f.s.doc().get(n).and_then(|e| e.type_id).expect("type");
    let uid = f.s.doc().get(ty).map(|e| e.uid);
    let o = expect_ok(
        &mut f.s,
        "set_text_note_type",
        json!({"text_note_type": ty, "name": "Notes", "height": 3.0, "format": {"italic": true}}),
    );
    assert_eq!(o.output["instances"], 1);
    assert_eq!(f.s.doc().get(ty).map(|e| e.uid), uid, "identity kept");
    let ElementBody::TextNoteType(t) = body(&f.s, ty) else {
        panic!("type");
    };
    assert!(t.format.italic);
    let cases = [
        (
            "set_text_note_type",
            json!({"text_note_type": ty, "size_basis": "model"}),
            "ferro.annotation.invalid_text_height",
        ),
        (
            "set_text_note_type",
            json!({"text_note_type": ty, "name": "3.5 mm"}),
            "ferro.model.duplicate_name",
        ),
        (
            "set_text_note_type",
            json!({"text_note_type": f.wall}),
            "ferro.model.wrong_type",
        ),
        (
            "create_text_note_type",
            json!({"name": "Tiny", "height": 0.1}),
            "ferro.annotation.invalid_text_height",
        ),
        (
            "create_text_note_type",
            json!({"name": " ", "height": 3}),
            "ferro.model.invalid_name",
        ),
        (
            "delete_elements",
            json!({ "elements": [ty] }),
            "ferro.model.type_in_use",
        ),
    ];
    for (tool, args, want) in cases {
        expect_code(&mut f.s, tool, args, want);
    }
}

#[test]
fn moving_rotating_and_mirroring_text() {
    let mut f = fixture();
    let n = id(&text_note(
        &mut f,
        json!({"leaders": [{"end": p(0.0, 0.0, 0.0), "elbow": p(500.0, 500.0, 0.0)}],
               "facing": plane(p(1.0, 0.0, 0.0), p(0.0, 1.0, 0.0))}),
    )
    .expect("note"));
    expect_ok(
        &mut f.s,
        "move_elements",
        json!({"elements": [n], "vector": p(100.0, 0.0, 0.0)}),
    );
    let ElementBody::TextNote(t) = body(&f.s, n) else {
        panic!("note");
    };
    assert!((t.origin.x - 1100.0).abs() < 1e-9);
    assert!((t.leaders[0].end.x - 100.0).abs() < 1e-9);
    expect_ok(
        &mut f.s,
        "rotate_elements",
        json!({"elements": [n], "center": p(0.0, 0.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
    );
    let ElementBody::TextNote(t) = body(&f.s, n) else {
        panic!("note");
    };
    let TextFacing::Plane { x_dir, .. } = t.facing else {
        panic!("plane");
    };
    assert!(
        (x_dir.y - 1.0).abs() < 1e-9,
        "the frame turns with the note"
    );
    expect_ok(
        &mut f.s,
        "mirror_elements",
        json!({"elements": [n], "axis": {"start": p(5000.0, 0.0, 0.0), "end": p(5000.0, 10.0, 0.0)}}),
    );
    let ElementBody::TextNote(t) = body(&f.s, n) else {
        panic!("note");
    };
    let TextFacing::Plane { x_dir, up } = t.facing else {
        panic!("plane");
    };
    assert!(x_dir.cross(up).z > 0.0, "readable after a mirror");
    run(
        &mut f.s,
        "set_pinned",
        json!({"elements": [n], "pinned": true}),
    );
    expect_code(
        &mut f.s,
        "move_elements",
        json!({"elements": [n], "vector": p(10.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_ok(
        &mut f.s,
        "set_text_note",
        json!({"text_note": n, "format": {"bold": true}}),
    );
}

#[test]
fn deleting_a_view_deletes_its_annotation() {
    let mut f = fixture();
    let n = id(&text_note(&mut f, json!({})).expect("note"));
    let m = id(&text_note(&mut f, json!({"scope": "model"})).expect("model note"));
    let t = id(&run(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.door, "scope": {"view": f.view}}),
    ));
    expect_ok(&mut f.s, "set_view", json!({"view": f.view, "hide": [m]}));
    let o = expect_ok(&mut f.s, "delete_view", json!({"view": f.view}));
    assert!(o.changed.deleted.contains(&n) && o.changed.deleted.contains(&t));
    assert!(f.s.doc().contains(m), "model text stays");
    f.s.undo().expect("undo");
    assert!(f.s.doc().contains(n) && f.s.doc().contains(t));
}

#[test]
fn annotation_round_trips_through_the_change_format() {
    use crate::model::change::{apply, diff};
    let mut f = fixture();
    let base = f.s.doc().clone();
    id(&text_note(&mut f, json!({})).expect("note"));
    run(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.door, "scope": {"view": f.view}}),
    );
    run(
        &mut f.s,
        "create_dimension",
        json!({"references": [{"kind": "element", "element": f.wall, "anchor": "face_exterior"},
                              {"kind": "element", "element": f.wall, "anchor": "face_interior"}]}),
    );
    let changes = diff(&base, f.s.doc()).expect("diff");
    let text = serde_json::to_string(&changes).expect("json");
    let view_uid =
        f.s.doc()
            .get(f.view)
            .map(|e| e.uid.to_string())
            .expect("view");
    assert!(text.contains(&view_uid), "references are uids");
    let replayed = apply(&base, &changes).expect("apply");
    let all = |d: &crate::model::Document| {
        serde_json::to_value(d.elements().collect::<Vec<_>>()).expect("json")
    };
    assert_eq!(all(&replayed), all(f.s.doc()));
}

// --------------------------------------------------------------- dimensions

fn dim_values(o: &Outcome) -> Vec<f64> {
    serde_json::from_value(o.output["values"].clone()).expect("values")
}

fn refs(a: (ElementId, &str), b: (ElementId, &str)) -> Value {
    json!([{"kind": "element", "element": a.0, "anchor": a.1},
           {"kind": "element", "element": b.0, "anchor": b.1}])
}

fn dim_body(s: &Session, d: ElementId) -> crate::model::Dimension {
    match body(s, d) {
        ElementBody::Dimension(d) => d,
        _ => panic!("dimension"),
    }
}

#[test]
fn dimension_basic_back_compatible_and_associative() {
    let mut f = fixture();
    let o = expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"start": p(0.0, -1000.0, 0.0), "end": p(4000.0, -1000.0, 0.0), "offset": 300}),
    );
    assert_eq!(dim_values(&o), [4000.0]);
    let e = f.s.doc().get(id(&o)).expect("dim");
    assert_eq!(e.category, Category::Dimensions);
    assert_eq!(e.level_id, Some(f.level), "model dimensions get a level");
    let w = f.wall;
    let faces = expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"references": refs((w, "face_exterior"), (w, "face_interior"))}),
    );
    assert!((dim_values(&faces)[0] - 300.0).abs() < 1e-9);
    let core = expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"references": refs((w, "core_exterior"), (w, "core_interior"))}),
    );
    assert!((dim_values(&core)[0] - 260.0).abs() < 1e-9);
    let len = id(&expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"references": refs((w, "location_start"), (w, "location_end")), "offset": -800}),
    ));
    let door_dim = id(&expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"references": refs((f.door, "edge_left"), (f.door, "edge_right"))}),
    ));
    let o = expect_ok(
        &mut f.s,
        "set_wall",
        json!({"wall": w, "start": p(0.0, 0.0, 0.0), "end": p(8000.0, 0.0, 0.0)}),
    );
    assert!(o.changed.modified.contains(&len), "regenerated");
    assert!((dim_body(&f.s, len).values()[0] - 8000.0).abs() < 1e-9);
    let d = dim_body(&f.s, door_dim);
    assert!((d.values()[0] - 900.0).abs() < 1e-9, "door width");
    let label = d.label(f.s.doc(), 0);
    assert!(label.contains("900"), "{label}");
}

#[test]
fn dimension_kinds_and_degenerate_inputs() {
    let mut f = fixture();
    let pt = |x: f64, y: f64| json!({"kind": "point", "at": p(x, y, 0.0)});
    let o = expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"kind": "linear", "direction": p(1.0, 0.0, 0.0),
               "references": [pt(0.0, 0.0), pt(3000.0, 4000.0)]}),
    );
    assert_eq!(dim_values(&o), [3000.0]);
    let a = 30f64.to_radians();
    let o = expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"kind": "angular", "references": [
            pt(0.0, 0.0), pt(1000.0, 0.0), pt(1000.0 * a.cos(), 1000.0 * a.sin())]}),
    );
    assert!((dim_values(&o)[0] - a).abs() < 1e-9);
    let bad = "ferro.annotation.invalid_dimension";
    let o0 = p(0.0, 0.0, 0.0);
    let cases = [
        json!({ "start": o0 }),
        json!({"start": o0, "end": p(0.005, 0.0, 0.0)}),
        json!({"start": o0, "end": p(0.01, 0.0, 0.0)}),
        json!({"start": o0, "end": p(10.0, 0.0, 0.0), "normal": p(0.0, 0.0, 0.0)}),
        json!({"start": o0, "end": p(10.0, 0.0, 0.0), "kind": "linear"}),
        json!({"start": o0, "end": p(10.0, 0.0, 0.0), "kind": "angular"}),
        json!({"references": [{"kind": "element", "element": f.wall, "anchor": "datum"}, pt(0.0, 0.0)]}),
    ];
    for args in cases {
        expect_code(&mut f.s, "create_dimension", args, bad);
    }
    expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"start": o0, "end": p(0.02, 0.0, 0.0)}),
    );
    expect_ok(
        &mut f.s,
        "create_dimension",
        json!({"start": o0, "end": p(5_000_000.0, 0.0, 0.0)}),
    );
    expect_code(
        &mut f.s,
        "create_dimension",
        json!({"start": o0, "end": p(10.0, 0.0, 0.0), "scope": {"view": f.wall}}),
        "ferro.model.not_a_view",
    );
    expect_code(
        &mut f.s,
        "create_dimension",
        json!({"references": [{"kind": "element", "element": 9999, "anchor": "datum"}, pt(0.0, 0.0)]}),
        "ferro.model.not_found",
    );
}

#[test]
fn deleting_or_losing_a_reference_keeps_the_dimension() {
    let mut f = fixture();
    let d = id(&run(
        &mut f.s,
        "create_dimension",
        json!({"references": refs((f.wall, "face_exterior"), (f.door, "center"))}),
    ));
    let lost = "ferro.annotation.dimension_reference_lost";
    let o = expect_ok(
        &mut f.s,
        "set_wall",
        json!({"wall": f.wall, "start": p(0.0, 0.0, 0.0), "mid": p(3000.0, 1000.0, 0.0),
               "end": p(6000.0, 0.0, 0.0)}),
    );
    assert!(
        o.warnings.iter().any(|w| w.code == lost),
        "{:?}",
        o.warnings
    );
    f.s.undo().expect("undo");
    let o = expect_ok(&mut f.s, "delete_elements", json!({"elements": [f.door]}));
    assert!(o.warnings.iter().any(|w| w.code == lost));
    let dim = dim_body(&f.s, d);
    assert!(matches!(
        dim.references[1],
        DimensionReference::Point { .. }
    ));
    assert!(matches!(
        dim.references[0],
        DimensionReference::Element { .. }
    ));
}

#[test]
fn set_dimension_and_types() {
    let mut f = fixture();
    let d = id(&run(
        &mut f.s,
        "create_dimension",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(1000.0, 0.0, 0.0)}),
    ));
    expect_ok(
        &mut f.s,
        "set_dimension",
        json!({"dimension": d, "text_override": "EQ", "suffix": " (typ.)", "format": {"bold": true}}),
    );
    assert_eq!(dim_body(&f.s, d).label(f.s.doc(), 0), "EQ");
    expect_ok(
        &mut f.s,
        "set_dimension",
        json!({"dimension": d, "text_override": null}),
    );
    assert!(dim_body(&f.s, d).label(f.s.doc(), 0).ends_with(" (typ.)"));
    expect_code(
        &mut f.s,
        "set_dimension",
        json!({"dimension": f.wall}),
        "ferro.model.wrong_type",
    );
    let ty = f.s.doc().get(d).and_then(|e| e.type_id).expect("type");
    let o = expect_ok(
        &mut f.s,
        "set_dimension_type",
        json!({"dimension_type": ty, "tick_mark": "dot", "witness_extension": 3}),
    );
    assert_eq!(o.output["instances"], 1);
    expect_code(
        &mut f.s,
        "set_dimension_type",
        json!({"dimension_type": ty, "witness_gap": -1}),
        "ferro.annotation.invalid_dimension",
    );
    expect_code(
        &mut f.s,
        "create_dimension_type",
        json!({"name": "Model 250 mm", "height": 250, "size_basis": "model"}),
        "ferro.model.duplicate_name",
    );
}

// --------------------------------------------------------------------- tags

#[test]
fn tags_show_the_mark_and_follow_their_element() {
    let mut f = fixture();
    let t = id(&expect_ok(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.door, "scope": {"view": f.view}}),
    ));
    let tag = f.s.doc().get(t).expect("tag").clone();
    assert_eq!(tag_label(f.s.doc(), &tag), "?", "no mark yet");
    run(
        &mut f.s,
        "set_parameter",
        json!({"element": f.door, "key": keys::MARK, "value": {"type": "text", "value": "D01"}}),
    );
    let tag = f.s.doc().get(t).expect("tag").clone();
    assert_eq!(tag_label(f.s.doc(), &tag), "D01");
    let ty = f.s.doc().get(tag.type_id.expect("type")).expect("type");
    assert_eq!(ty.name.as_deref(), Some("Doors Tag"));
    let o = expect_ok(&mut f.s, "delete_elements", json!({"elements": [f.door]}));
    assert!(o.changed.deleted.contains(&t), "tags go with their element");
}

#[test]
fn tag_failures_and_set() {
    let mut f = fixture();
    let nt = "ferro.annotation.not_taggable";
    expect_code(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.view, "scope": {"view": f.view}}),
        nt,
    );
    expect_code(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.level, "scope": "model"}),
        nt,
    );
    let wtt = id(&run(
        &mut f.s,
        "create_annotation_tag_type",
        json!({"name": "Wall tag", "tagged_category": "walls", "label": [{"key": "type_name", "prefix": "W-"}]}),
    ));
    expect_code(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.door, "scope": "model", "annotation_tag_type": wtt}),
        nt,
    );
    let wt = id(&run(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": f.wall, "scope": "model", "annotation_tag_type": wtt}),
    ));
    let e = f.s.doc().get(wt).expect("tag").clone();
    assert_eq!(tag_label(f.s.doc(), &e), "W-Ext 300");
    let n = id(&text_note(&mut f, json!({})).expect("note"));
    expect_code(
        &mut f.s,
        "create_annotation_tag",
        json!({"tagged": n, "scope": {"view": f.view}}),
        nt,
    );
    let head = match &e.body {
        ElementBody::AnnotationTag(t) => t.head,
        _ => panic!("tag"),
    };
    for (d, want) in [(0.005, "ferro.annotation.leader_too_short"), (0.02, "ok")] {
        let r = checked(
            &mut f.s,
            "set_annotation_tag",
            json!({"annotation_tag": wt, "leader": true, "end": p(head.x + d, head.y, head.z)}),
        );
        assert_eq!(code(r), want, "{d}");
    }
    expect_ok(
        &mut f.s,
        "set_annotation_tag",
        json!({"annotation_tag": wt, "end": null}),
    );
    expect_code(
        &mut f.s,
        "set_annotation_tag",
        json!({"annotation_tag": f.wall}),
        "ferro.model.wrong_type",
    );
    expect_code(
        &mut f.s,
        "create_annotation_tag_type",
        json!({"name": "Bad", "tagged_category": "views"}),
        nt,
    );
}

#[test]
fn tag_all_tags_each_untagged_element_once() {
    let mut f = fixture();
    run(
        &mut f.s,
        "create_opening",
        json!({"wall": f.wall, "kind": "window", "position": 4000}),
    );
    let o = expect_ok(
        &mut f.s,
        "create_annotation_tags",
        json!({"view": f.view, "categories": ["doors", "windows"]}),
    );
    let made: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).expect("ids");
    assert_eq!(made.len(), 2);
    let again = expect_ok(
        &mut f.s,
        "create_annotation_tags",
        json!({"view": f.view, "categories": ["doors", "windows"]}),
    );
    assert_eq!(again.output["elements"], json!([]), "already tagged");
    f.s.undo().expect("undo");
    f.s.undo().expect("undo");
    assert!(
        made.iter().all(|t| !f.s.doc().contains(*t)),
        "one undo step"
    );
    expect_code(
        &mut f.s,
        "create_annotation_tags",
        json!({"view": f.view, "categories": ["text_notes"]}),
        "ferro.annotation.not_taggable",
    );
    expect_code(
        &mut f.s,
        "create_annotation_tags",
        json!({"view": f.wall, "categories": ["doors"]}),
        "ferro.model.not_a_view",
    );
}

#[test]
fn annotation_ids_of_every_kind_never_panic() {
    let f = fixture();
    let mut ids: Vec<u64> = f.s.doc().elements().map(|e| e.id.0).collect();
    ids.push(9999);
    let calls = [
        ("set_text_note", "text_note"),
        ("set_text_note_type", "text_note_type"),
        ("set_dimension", "dimension"),
        ("set_dimension_type", "dimension_type"),
        ("set_annotation_tag", "annotation_tag"),
        ("set_annotation_tag_type", "annotation_tag_type"),
        ("create_annotation_tag", "tagged"),
    ];
    for (tool, field) in calls {
        for v in &ids {
            let mut g = fixture();
            let mut a = json!({ field: v });
            if tool == "create_annotation_tag" {
                a["scope"] = json!("model");
            }
            if let Err(fs) = checked(&mut g.s, tool, a) {
                assert!(fs[0].code.starts_with("ferro."), "{tool} {v}: {fs:?}");
            }
        }
    }
    assert_eq!(AnnotationScope::View(f.view).view(), Some(f.view));
}

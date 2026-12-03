//! View Control Bar fields of `View` (ADR 0021 §3) and worksets (ADR 0020
//! §2): commands, validation, undo, the change format and replay.

use super::*;
use crate::model::change::{apply, diff};
use crate::model::workset::{workset_of, WorksetRef};
use crate::model::{Category, DetailLevel, Document, ElementId, View, WorksharingDisplay};
use serde_json::{json, Value};

fn session() -> Session {
    Session::new(Document::new("T"), Box::new(SequentialIds::new(1)))
}

fn try_run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    s.execute(
        AnyCommand::from_tool(tool, &args).expect("args"),
        &ExecContext::user(),
    )
}

fn run(s: &mut Session, tool: &str, args: Value) -> Outcome {
    match try_run(s, tool, args) {
        Ok(o) => o,
        Err(f) => panic!("{tool} failed: {f:?}"),
    }
}

fn fails(s: &mut Session, tool: &str, args: Value, code: &str) {
    let before = s.doc().clone();
    let f = try_run(s, tool, args.clone()).expect_err("should fail");
    assert_eq!(f[0].code, code, "{tool} {args}: {f:?}");
    assert_eq!(s.doc(), &before, "rolled back");
}

fn id(o: &Outcome) -> ElementId {
    serde_json::from_value(o.output["element"].clone()).unwrap()
}

fn cube(s: &mut Session, x: f64) -> ElementId {
    id(&run(
        s,
        "create_box",
        json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ))
}

fn view(s: &Session, v: ElementId) -> View {
    s.doc().get(v).and_then(|e| e.as_view()).cloned().unwrap()
}

fn views(s: &mut Session) -> (ElementId, ElementId) {
    let l1 = id(&run(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let v3 = id(&run(
        s,
        "create_view",
        json!({"name": "3D", "view_type": "view_3d"}),
    ));
    let plan = id(&run(
        s,
        "create_view",
        json!({"name": "L1 plan", "view_type": "plan_view", "level": l1}),
    ));
    (v3, plan)
}

#[test]
fn view_fields_default_set_and_undo() {
    let mut s = session();
    let (v3, plan) = views(&mut s);
    let v = view(&s, v3);
    assert_eq!(v.scale, 100);
    assert_eq!(v.detail_level, DetailLevel::Medium);
    assert!(v.section_box_active);
    assert!(v.hidden_categories.is_empty());
    assert_eq!(v.worksharing_display, WorksharingDisplay::Off);

    let before = s.doc().clone();
    run(
        &mut s,
        "set_view",
        json!({"view": plan, "scale": 50, "detail_level": "fine",
               "crop_region": {"min": [0, 0], "max": [10000, 8000]},
               "crop_view": true, "show_crop_region": true,
               "hide_categories": ["walls", "furniture", "walls"]}),
    );
    let v = view(&s, plan);
    assert_eq!(v.scale, 50);
    assert_eq!(v.detail_level, DetailLevel::Fine);
    assert!(v.crop_view && v.show_crop_region);
    assert_eq!(
        v.hidden_categories,
        vec![Category::Walls, Category::Furniture]
    );
    assert!(v.hides_category(Category::Walls));
    run(
        &mut s,
        "set_view",
        json!({"view": plan, "unhide_categories": ["walls"]}),
    );
    assert_eq!(view(&s, plan).hidden_categories, vec![Category::Furniture]);
    s.undo();
    s.undo();
    assert_eq!(s.doc(), &before, "each set_view is one undo step");
}

#[test]
fn view_fields_are_refused_where_the_view_type_has_none() {
    let mut s = session();
    let (v3, plan) = views(&mut s);
    let crop = json!({"min": [0, 0], "max": [1000, 1000]});
    fails(
        &mut s,
        "set_view",
        json!({"view": v3, "crop_region": crop}),
        "ferro.model.invalid_view",
    );
    fails(
        &mut s,
        "set_view",
        json!({"view": plan, "section_box_active": false}),
        "ferro.model.invalid_view",
    );
    fails(
        &mut s,
        "set_view",
        json!({"view": plan, "crop_view": true}),
        "ferro.model.invalid_view",
    );
    for scale in [0, 100_001] {
        fails(
            &mut s,
            "set_view",
            json!({"view": v3, "scale": scale}),
            "ferro.model.invalid_view",
        );
    }
    run(&mut s, "set_view", json!({"view": v3, "scale": 100_000}));
    run(&mut s, "set_view", json!({"view": v3, "scale": 1}));
    for c in ["views", "phases", "materials", "design_options", "worksets"] {
        fails(
            &mut s,
            "set_view",
            json!({"view": v3, "hide_categories": [c]}),
            "ferro.model.not_hideable",
        );
    }
}

#[test]
fn crop_region_tolerance_edge() {
    let mut s = session();
    let (_, plan) = views(&mut s);
    let t = crate::math::tol::SHORT_CURVE_TOL;
    run(
        &mut s,
        "set_view",
        json!({"view": plan, "crop_region": {"min": [0, 0], "max": [t * 2.0, 1000]}}),
    );
    fails(
        &mut s,
        "set_view",
        json!({"view": plan, "crop_region": {"min": [0, 0], "max": [t * 0.5, 1000]}}),
        "ferro.model.invalid_view",
    );
    fails(
        &mut s,
        "set_view",
        json!({"view": plan, "crop_region": {"min": [5, 0], "max": [0, 1000]}}),
        "ferro.model.invalid_view",
    );
    run(
        &mut s,
        "set_view",
        json!({"view": plan, "crop_region": null}),
    );
    assert!(view(&s, plan).crop_region.is_none());
}

#[test]
fn section_box_toggle_keeps_the_box() {
    let mut s = session();
    let (v3, _) = views(&mut s);
    let b = json!({"min": {"x": 0, "y": 0, "z": 0}, "max": {"x": 5000, "y": 4000, "z": 3000}});
    run(&mut s, "set_view", json!({"view": v3, "section_box": b}));
    assert!(view(&s, v3).active_section_box().is_some());
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "section_box_active": false}),
    );
    let v = view(&s, v3);
    assert!(v.active_section_box().is_none());
    assert!(matches!(
        v.view_type,
        crate::model::ViewType::View3D {
            section_box: Some(_),
            ..
        }
    ));
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "section_box_active": true}),
    );
    assert!(view(&s, v3).active_section_box().is_some());
}

#[test]
fn old_view_json_reads_with_defaults_and_round_trips() {
    let old = json!({
        "view_type": {"type": "view_3d"},
        "camera": {"eye": {"x": 1, "y": 2, "z": 3}, "target": {"x": 0, "y": 0, "z": 0},
                   "up": {"x": 0, "y": 0, "z": 1}},
        "display_style": "shaded"
    });
    let v: View = serde_json::from_value(old).unwrap();
    assert_eq!(v.scale, 100);
    assert!(v.section_box_active);
    let j = serde_json::to_value(&v).unwrap();
    for k in [
        "scale",
        "detail_level",
        "crop_view",
        "section_box_active",
        "hidden_categories",
        "worksharing_display",
        "workset_visibility",
    ] {
        assert!(j.get(k).is_none(), "default {k} left out");
    }
    let mut v2 = v.clone();
    v2.scale = 20;
    v2.detail_level = DetailLevel::Coarse;
    v2.section_box_active = false;
    v2.hidden_categories = vec![Category::Walls];
    v2.worksharing_display = WorksharingDisplay::Worksets;
    let back: View = serde_json::from_value(serde_json::to_value(&v2).unwrap()).unwrap();
    assert_eq!(back, v2);
}

#[test]
fn first_workset_takes_the_model_and_later_elements() {
    let mut s = session();
    let (v3, _) = views(&mut s);
    let a = cube(&mut s, 0.0);
    assert!(!s.doc().is_workshared());
    assert_eq!(s.doc().get(a).unwrap().workset, None);
    let before = s.doc().clone();
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    assert_eq!(s.doc().default_workset(), Some(w1));
    assert_eq!(s.doc().get(a).unwrap().workset, Some(w1));
    let v = s.doc().get(v3).unwrap();
    assert_eq!(v.workset, None, "views take their view workset");
    assert_eq!(workset_of(v), WorksetRef::View(v3));
    assert_eq!(workset_of(s.doc().get(w1).unwrap()), WorksetRef::Standards);
    let b = cube(&mut s, 2000.0);
    assert_eq!(s.doc().get(b).unwrap().workset, Some(w1), "default");
    s.undo();
    s.undo();
    assert_eq!(s.doc(), &before);
}

#[test]
fn workset_names_and_default() {
    let mut s = session();
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    fails(
        &mut s,
        "create_workset",
        json!({"name": " workset1 "}),
        "ferro.model.workset_name_taken",
    );
    fails(
        &mut s,
        "create_workset",
        json!({"name": "  "}),
        "ferro.model.invalid_name",
    );
    let w2 = id(&run(
        &mut s,
        "create_workset",
        json!({"name": "Shared Levels and Grids", "visible_by_default": false}),
    ));
    assert_eq!(s.doc().default_workset(), Some(w1));
    fails(
        &mut s,
        "set_workset",
        json!({"workset": w1, "is_default": false}),
        "ferro.model.invalid_workset",
    );
    run(
        &mut s,
        "set_workset",
        json!({"workset": w2, "is_default": true}),
    );
    assert_eq!(s.doc().default_workset(), Some(w2));
    let defaults = s
        .doc()
        .worksets()
        .iter()
        .filter(|e| e.as_workset().is_some_and(|w| w.is_default))
        .count();
    assert_eq!(defaults, 1);
    run(
        &mut s,
        "set_workset",
        json!({"workset": w1, "name": "Core"}),
    );
    assert_eq!(s.doc().get(w1).unwrap().name.as_deref(), Some("Core"));
}

#[test]
fn set_element_workset_and_delete_with_move() {
    let mut s = session();
    let (v3, _) = views(&mut s);
    let a = cube(&mut s, 0.0);
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    let w2 = id(&run(&mut s, "create_workset", json!({"name": "Shell"})));
    run(
        &mut s,
        "set_element_workset",
        json!({"elements": [a], "workset": w2}),
    );
    assert_eq!(s.doc().get(a).unwrap().workset, Some(w2));
    fails(
        &mut s,
        "set_element_workset",
        json!({"elements": [v3], "workset": w2}),
        "ferro.model.workset_not_user",
    );
    fails(
        &mut s,
        "set_element_workset",
        json!({"elements": [a], "workset": v3}),
        "ferro.model.invalid_workset",
    );
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "workset_visibility": [{"workset": w2, "shown": false}]}),
    );
    fails(
        &mut s,
        "delete_workset",
        json!({"workset": w2}),
        "ferro.model.workset_in_use",
    );
    fails(
        &mut s,
        "delete_workset",
        json!({"workset": w1, "move_to": w2}),
        "ferro.model.workset_in_use",
    );
    run(
        &mut s,
        "delete_workset",
        json!({"workset": w2, "move_to": w1}),
    );
    assert_eq!(s.doc().get(a).unwrap().workset, Some(w1));
    assert!(
        view(&s, v3).workset_visibility.is_empty(),
        "the override goes with the workset"
    );
    fails(
        &mut s,
        "delete_workset",
        json!({"workset": w1}),
        "ferro.model.workset_in_use",
    );
    fails(
        &mut s,
        "delete_elements",
        json!({"elements": [w1]}),
        "ferro.model.invalid_workset",
    );
}

#[test]
fn workset_visibility_per_view() {
    let mut s = session();
    let (v3, plan) = views(&mut s);
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    let w2 = id(&run(
        &mut s,
        "create_workset",
        json!({"name": "Site", "visible_by_default": false}),
    ));
    let (a, p) = (view(&s, v3), view(&s, plan));
    assert!(s.doc().workset_shown_in(&a, w1));
    assert!(!s.doc().workset_shown_in(&a, w2));
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "workset_visibility": [
            {"workset": w2, "shown": true}, {"workset": w1, "shown": false}]}),
    );
    let a = view(&s, v3);
    assert!(s.doc().workset_shown_in(&a, w2));
    assert!(!s.doc().workset_shown_in(&a, w1));
    assert_eq!(a.workset_visibility[0].workset, w1, "sorted");
    assert!(
        !s.doc().workset_shown_in(&p, w2),
        "other views keep the default"
    );
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "worksharing_display": "worksets"}),
    );
    assert_eq!(
        view(&s, v3).worksharing_display,
        WorksharingDisplay::Worksets
    );
}

#[test]
fn active_workset_lands_in_one_step_and_replays() {
    let mut s = session();
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    let w2 = id(&run(&mut s, "create_workset", json!({"name": "Shell"})));
    let before = s.doc().clone();
    let cmd = AnyCommand::from_tool(
        "create_box",
        &json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    )
    .unwrap();
    let o = s.execute_in_workset(w2, cmd, &ExecContext::user()).unwrap();
    let b = id(&o);
    assert_eq!(s.doc().get(b).unwrap().workset, Some(w2));
    let last = s.journal().last().unwrap();
    assert_eq!(last.commands.len(), 2, "command + set_element_workset");
    assert_eq!(last.commands[1].name(), "set_element_workset");

    let mut replay = Session::new(before.clone(), Box::new(SequentialIds::new(99)));
    for c in &last.commands {
        replay.execute(c.clone(), &ExecContext::user()).unwrap();
    }
    assert_eq!(replay.doc().get(b).unwrap().workset, Some(w2));

    s.undo();
    assert_eq!(s.doc(), &before, "one undo step");
    let cmd = AnyCommand::from_tool("set_project_name", &json!({"name": "X"})).unwrap();
    s.execute_in_workset(w1, cmd, &ExecContext::user()).unwrap();
    assert_eq!(
        s.journal().last().unwrap().commands.len(),
        1,
        "nothing created"
    );
}

#[test]
fn worksets_travel_as_uids_in_the_change_format() {
    let mut s = session();
    let (v3, _) = views(&mut s);
    let a = cube(&mut s, 0.0);
    let base = s.doc().clone();
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "workset_visibility": [{"workset": w1, "shown": false}]}),
    );
    let changes = diff(&base, s.doc()).unwrap();
    let text = serde_json::to_string(&changes).unwrap();
    let uid = s.doc().get(w1).unwrap().uid.to_string();
    assert!(text.contains(&uid), "references written as uids");
    let back = apply(&base, &changes).unwrap();
    let w = back
        .find_uid(s.doc().get(w1).unwrap().uid)
        .map(|e| e.id)
        .unwrap();
    assert_eq!(back.get(a).unwrap().workset, Some(w));
    let vis = &back
        .get(v3)
        .and_then(|e| e.as_view())
        .unwrap()
        .workset_visibility;
    assert_eq!(vis.len(), 1);
    assert_eq!(vis[0].workset, w);
}

#[test]
fn the_first_workset_takes_the_datums_too() {
    use super::scenario_common_tests::check_worksets;
    let mut s = session();
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let g = id(&run(
        &mut s,
        "create_grid",
        json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 0, "y": 10_000, "z": 0}, "name": "1"}),
    ));
    let before = s.doc().clone();
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    for d in [l1, g] {
        assert_eq!(s.doc().get(d).unwrap().workset, Some(w1), "datum {d}");
    }
    check_worksets(s.doc()).unwrap();
    s.undo();
    assert_eq!(s.doc(), &before, "one undo step");
}

#[test]
fn set_element_workset_refuses_view_annotation_and_types() {
    let mut s = session();
    let (_, plan) = views(&mut s);
    let note = id(&run(
        &mut s,
        "create_text_note",
        json!({"content": "A", "origin": {"x": 0, "y": 0, "z": 0}, "scope": {"view": plan}}),
    ));
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 4000, "y": 0, "z": 0}, "height": 3000}),
    ));
    let wall_type = s.doc().get(wall).unwrap().type_id.expect("a wall type");
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    assert_eq!(s.doc().get(note).unwrap().workset, None, "view annotation");
    assert_eq!(s.doc().get(wall_type).unwrap().workset, None, "type");
    for e in [note, wall_type] {
        fails(
            &mut s,
            "set_element_workset",
            json!({"elements": [e], "workset": w1}),
            "ferro.model.workset_not_user",
        );
    }
}

#[test]
fn undo_after_delete_with_move_restores_both_worksets() {
    use super::scenario_common_tests::check_worksets;
    let mut s = session();
    let (v3, _) = views(&mut s);
    let a = cube(&mut s, 0.0);
    let b = cube(&mut s, 2000.0);
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    let w2 = id(&run(&mut s, "create_workset", json!({"name": "Shell"})));
    run(
        &mut s,
        "set_element_workset",
        json!({"elements": [a, b], "workset": w2}),
    );
    run(
        &mut s,
        "set_view",
        json!({"view": v3, "workset_visibility": [{"workset": w2, "shown": false}]}),
    );
    let before = s.doc().clone();
    run(
        &mut s,
        "delete_workset",
        json!({"workset": w2, "move_to": w1}),
    );
    assert!(s.doc().get(w2).is_none());
    for e in [a, b] {
        assert_eq!(s.doc().get(e).unwrap().workset, Some(w1));
    }
    check_worksets(s.doc()).unwrap();
    s.undo();
    assert_eq!(s.doc(), &before, "one undo step, byte-equal");
    for e in [a, b] {
        assert_eq!(s.doc().get(e).unwrap().workset, Some(w2));
    }
    assert!(
        !s.doc().workset_shown_in(&view(&s, v3), w2),
        "override back"
    );
    s.redo();
    assert_eq!(s.doc().get(a).unwrap().workset, Some(w1));
}

#[test]
fn copies_take_the_given_workset() {
    use super::scenario_common_tests::check_worksets;
    let mut s = session();
    let a = cube(&mut s, 0.0);
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    let w2 = id(&run(&mut s, "create_workset", json!({"name": "Shell"})));
    let before = s.doc().clone();
    let cmd = AnyCommand::from_tool(
        "copy_elements",
        &json!({"elements": [a], "vector": {"x": 2000, "y": 0, "z": 0}, "count": 2}),
    )
    .unwrap();
    let o = s.execute_in_workset(w2, cmd, &ExecContext::user()).unwrap();
    let copies: Vec<ElementId> = s
        .doc()
        .elements()
        .filter(|e| before.get(e.id).is_none())
        .map(|e| e.id)
        .collect();
    assert_eq!(copies.len(), 2, "{:?}", o.output);
    for c in &copies {
        assert_eq!(s.doc().get(*c).unwrap().workset, Some(w2), "copy {c}");
    }
    assert_eq!(
        s.doc().get(a).unwrap().workset,
        Some(w1),
        "the original stays"
    );
    check_worksets(s.doc()).unwrap();
    s.undo();
    assert_eq!(s.doc(), &before, "one undo step");
    // A plain copy keeps the original's workset.
    run(
        &mut s,
        "copy_elements",
        json!({"elements": [a], "vector": {"x": 0, "y": 2000, "z": 0}}),
    );
    let c = s
        .doc()
        .elements()
        .find(|e| before.get(e.id).is_none())
        .unwrap();
    assert_eq!(c.workset, Some(w1));
}

#[test]
fn the_workset_invariant_fails_on_an_unassigned_element() {
    use super::scenario_common_tests::check_worksets;
    let mut s = session();
    let a = cube(&mut s, 0.0);
    let w1 = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
    check_worksets(s.doc()).unwrap();
    let mut doc = s.doc().clone();
    let mut e = doc.get(a).cloned().unwrap();
    e.workset = None;
    doc.put(e.clone());
    assert!(check_worksets(&doc).unwrap_err().contains("no workset"));
    let mut v = doc.get(w1).cloned().unwrap();
    v.workset = Some(w1);
    e.workset = Some(w1);
    doc.put(e);
    doc.put(v);
    assert!(check_worksets(&doc).is_err(), "a workset cannot take one");
}

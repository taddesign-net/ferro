//! `Select`, `Edit::Enter`, `DoubleClick` and `Answer` give the host what
//! it does itself today (ADR 0038 §9, M7-26.10): a list select keeps its
//! ids while editing, a text note opens its in-place editor, entering
//! editing names the panel to show, and one edit base.

use crate::editing::EditState;
use crate::harness::{id, Harness};
use crate::interaction::{
    category_label, edit_label, Change, EditBase, EditEnd, EditInput, Input, InputKey, Panel,
    SelectFrom, SelectionOp, ANSWER_CONTINUE,
};
use ferro_core::model::ElementId;
use serde_json::json;

fn select(h: &mut Harness, ids: &[ElementId], from: SelectFrom) {
    let out = h.send(Input::Select {
        ids: ids.to_vec(),
        op: SelectionOp::Set,
        from,
    });
    assert!(out.refusal.is_none(), "{:?}", out.refusal);
}

fn text_note(h: &mut Harness, at: [f64; 3]) -> ElementId {
    id(&h.run(
        "create_text_note",
        json!({
            "content": "Hello", "scope": "model", "origin": at,
            "facing": {"kind": "plane", "x_dir": [1.0, 0.0, 0.0], "up": [0.0, 1.0, 0.0]},
        }),
    ))
}

fn wall(h: &mut Harness, y: f64, extra: serde_json::Value) -> ElementId {
    let mut args = json!({"start": [0, y, 0], "end": [4000, y, 0], "height": 3000});
    if let (Some(a), Some(b)) = (args.as_object_mut(), extra.as_object()) {
        a.extend(b.clone());
    }
    id(&h.run("create_wall", args))
}

#[test]
fn edit_a_list_select_keeps_its_ids_while_editing_a_view_pick_does_not() {
    let mut h = Harness::new();
    let a = h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    let b = h.box_at([5000.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    h.send(Input::Edit(EditInput::Enter(a)));
    assert_eq!(h.interaction.editing(), Some(EditState::Form(a)));
    // The Project Browser, search and MCP select by id, as before.
    select(&mut h, &[b], SelectFrom::ById);
    assert_eq!(h.selected(), vec![b]);
    assert_eq!(
        h.interaction.editing(),
        Some(EditState::Form(a)),
        "still editing"
    );
    // A box select in the view picks only what is edited.
    select(&mut h, &[a, b], SelectFrom::Viewport);
    assert_eq!(h.selected(), vec![a]);
    select(&mut h, &[b], SelectFrom::Viewport);
    assert!(h.selected().is_empty());
    // Either way ids that do not exist are dropped.
    select(&mut h, &[ElementId(999_999), b], SelectFrom::ById);
    assert_eq!(h.selected(), vec![b]);
    // Out of editing both select everything they name.
    h.key(InputKey::Esc);
    h.key(InputKey::Esc);
    assert_eq!(h.interaction.editing(), None);
    select(&mut h, &[a, b], SelectFrom::Viewport);
    assert_eq!(h.selected(), vec![a, b]);
}

#[test]
fn edit_a_text_note_opens_its_text_in_place_not_editing() {
    let mut h = Harness::new();
    let note = text_note(&mut h, [1000.0, 1000.0, 0.0]);
    let out = h.send(Input::Edit(EditInput::Enter(note)));
    assert_eq!(out.text_edit, Some(note));
    assert_eq!(h.interaction.editing(), None);
    assert_eq!(h.selected(), vec![note]);
    assert_eq!(
        out.message.as_deref(),
        Some("Editing text: Enter adds a line, Ctrl+Enter or a click outside commits, Esc cancels")
    );
    assert!(out.panel.is_none());
    // While something is edited a text note is ghosted: it does not open.
    let b = h.box_at([5000.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    h.send(Input::Edit(EditInput::Enter(b)));
    let out = h.send(Input::Edit(EditInput::Enter(note)));
    assert!(out.text_edit.is_none());
    assert_eq!(h.interaction.editing(), Some(EditState::Form(b)));
    assert!(out
        .message
        .is_some_and(|m| m.starts_with("Finish (FE) or cancel (Esc)")));
}

#[test]
fn edit_element_editing_shows_properties_and_names_the_element() {
    let mut h = Harness::new();
    let w = wall(&mut h, 0.0, json!({}));
    let out = h.send(Input::Edit(EditInput::Enter(w)));
    assert_eq!(h.interaction.editing(), Some(EditState::Element(w)));
    assert_eq!(out.panel, Some(Panel::Properties));
    assert_eq!(
        out.message,
        Some(format!(
            "Editing Walls {w}: grips and Properties act on it; FE or Enter finishes, Esc cancels"
        ))
    );
}

#[test]
fn edit_type_editing_shows_the_type_panel_and_a_form_shows_none() {
    let mut h = Harness::new();
    let t = id(&h.run(
        "create_wall_type",
        json!({"name": "Generic 200", "thickness": 200}),
    ));
    let w = wall(&mut h, 0.0, json!({ "wall_type": t }));
    // *Edit Type* (a wall itself edits as an element).
    let out = h.send(Input::Edit(EditInput::Enter(t)));
    assert_eq!(
        h.interaction.editing(),
        Some(EditState::Type {
            category: ferro_core::model::Category::Walls,
            type_id: t
        })
    );
    assert_eq!(out.panel, Some(Panel::Type));
    // Its instances stay pickable.
    select(&mut h, &[w], SelectFrom::Viewport);
    assert_eq!(h.selected(), vec![w]);
    h.key(InputKey::Enter);
    let b = h.box_at([0.0, 5000.0, 0.0], [1000.0, 1000.0, 1000.0]);
    let out = h.send(Input::Edit(EditInput::Enter(b)));
    assert_eq!(h.interaction.editing(), Some(EditState::Form(b)));
    assert!(out.panel.is_none());
}

#[test]
fn edit_continuing_a_family_edit_shows_properties() {
    let mut h = Harness::new();
    let w = wall(&mut h, 0.0, json!({}));
    let pkg =
        serde_json::to_value(ferro_core::model::family::basic_door().expect("door")).expect("json");
    let out = h.run("load_family", json!({ "family": pkg }));
    let types: Vec<ElementId> = serde_json::from_value(out["types"].clone()).expect("types");
    let door = id(&h.run(
        "place_family_instance",
        json!({"type": types[0], "point": [2000, 0, 0], "host": {"element": w}}),
    ));
    let out = h.send(Input::Edit(EditInput::Enter(door)));
    assert!(out.ask.is_some());
    assert!(out.panel.is_none(), "nothing shows before the answer");
    let out = h.send(Input::Answer {
        choice: ANSWER_CONTINUE.into(),
    });
    assert_eq!(h.interaction.editing(), Some(EditState::Element(door)));
    assert_eq!(out.panel, Some(Panel::Properties));
}

#[test]
fn edit_one_edit_base_counts_undo_and_redo_inside_the_edit() {
    let mut h = Harness::new();
    let a = h.box_at([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    // A step undone before the edit leaves one redo step.
    h.box_at([3000.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    h.undo().expect("undo");
    assert_eq!(h.interaction.edit_base(), None, "not editing");
    let depth = h.session.undo_depth();
    h.send(Input::Edit(EditInput::Enter(a)));
    assert_eq!(
        h.interaction.edit_base(),
        Some(EditBase {
            undo: depth,
            redo: 1
        })
    );
    assert_eq!(h.interaction.edit_steps(), 0);
    // The edit's first command clears the redo steps from before it.
    h.run(
        "move_elements",
        json!({"elements": [a], "vector": {"x": 0, "y": 500, "z": 0}}),
    );
    assert_eq!(
        h.interaction.edit_base(),
        Some(EditBase {
            undo: depth,
            redo: 0
        })
    );
    assert_eq!(h.interaction.edit_steps(), 1);
    h.key(InputKey::Enter);
    assert_eq!(h.interaction.edit_base(), None);
}

#[test]
fn edit_undoing_past_the_edited_element_reports_that_editing_left() {
    let mut h = Harness::new();
    let a = h.box_at([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    h.send(Input::Edit(EditInput::Enter(a)));
    // The host's undo takes back the box itself (an agent's undo): the
    // `Undone` output says editing ended, keeping no steps.
    let step = h.session.undo_name().expect("a step").to_string();
    h.session.undo().expect("undo");
    let depth = h.session.undo_depth();
    let out = h
        .interaction
        .input(h.session.doc(), Input::Undone { step, depth });
    assert!(out.changes.contains(&Change::EditingLeft(EditEnd {
        edit: EditState::Form(a),
        steps: 0,
        keep: true,
    })));
    assert_eq!(h.interaction.editing(), None);
    assert_eq!(h.interaction.edit_base(), None);
}

#[test]
fn edit_label_names_forms_and_elements_as_the_banner_does() {
    let mut h = Harness::new();
    let a = h.box_at([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    let doc = h.session.doc();
    assert_eq!(edit_label(doc, a, None), format!("Form {a}"));
    assert_eq!(edit_label(doc, a, Some(a)), format!("Forms {a}"));
    h.run("set_name", json!({"element": a, "name": "Box"}));
    let doc = h.session.doc();
    assert_eq!(edit_label(doc, a, None), "Form Box");
    assert_eq!(edit_label(doc, a, Some(a)), "Box");
    assert_eq!(edit_label(doc, ElementId(999_999), None), "");
}

#[test]
fn edit_category_labels_are_title_case_words() {
    use ferro_core::model::Category;
    assert_eq!(category_label(Category::Walls), "Walls");
    assert_eq!(category_label(Category::GenericModels), "Generic Models");
    assert_eq!(category_label(Category::FlexDuctCurves), "Flex Ducts");
    for c in Category::ALL {
        let l = category_label(c);
        assert!(l.chars().next().is_some_and(char::is_uppercase), "{l}");
        assert!(!l.contains('_'), "{l}");
    }
}

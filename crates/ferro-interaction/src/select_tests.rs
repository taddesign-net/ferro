//! Select through `Interaction::input` (ADR 0038 §9 step 1b): click and
//! Shift selection, box hits from the host, double-click into editing,
//! the Esc ladder, the selection history and the family question.

use crate::editing::EditState;
use crate::harness::{id, Harness};
use crate::interaction::{
    Change, EditInput, Input, InputKey, Modifiers, SelectFrom, SelectionOp, ANSWER_CANCEL,
    ANSWER_CONTINUE, ASK_EDIT_FAMILY_FREELY,
};
use crate::tools::family_edit::FamilyEditWarning;
use crate::tools::{SubPick, ToolKind};
use ferro_core::model::ElementId;
use ferro_core::Point3;
use serde_json::json;

/// A plan scale (mm per point) at which a snap reaches 0.5 mm.
const FINE: f64 = 0.05;

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
};
const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
};

/// Two 1 m boxes, A at `at` and B 3 m east of it; a point over the top
/// of each and one over the ground between them.
struct Two {
    h: Harness,
    a: ElementId,
    b: ElementId,
    over_a: Point3,
    over_b: Point3,
    ground: Point3,
}

fn two_at(at: [f64; 3]) -> Two {
    let mut h = Harness::new();
    let a = h.box_at(at, [1000.0, 1000.0, 1000.0]);
    let b = h.box_at([at[0] + 3000.0, at[1], at[2]], [1000.0, 1000.0, 1000.0]);
    let p = |dx: f64| Point3::new(at[0] + dx, at[1] + 500.0, at[2]);
    Two {
        h,
        a,
        b,
        over_a: p(500.0),
        over_b: p(3500.0),
        ground: p(2000.0),
    }
}

fn two() -> Two {
    two_at([0.0, 0.0, 0.0])
}

fn select(h: &mut Harness, ids: &[ElementId], op: SelectionOp) {
    let out = h.send(Input::Select {
        ids: ids.to_vec(),
        op,
        from: SelectFrom::Viewport,
    });
    assert!(out.refusal.is_none(), "{:?}", out.refusal);
}

#[test]
fn select_click_picks_one_element_and_a_click_on_nothing_clears() {
    let Two {
        mut h,
        a,
        b,
        over_a,
        over_b,
        ground,
    } = two();
    let out = h.click_at(over_a, NONE);
    assert!(out.changes.contains(&Change::Selection));
    assert!(out.undo_step.is_none(), "selecting is not an undo step");
    assert_eq!(h.selected(), vec![a]);
    h.click_at(over_b, NONE);
    assert_eq!(h.selected(), vec![b]);
    h.click_at(ground, NONE);
    assert_eq!(h.selected(), Vec::<ElementId>::new());
    assert_eq!(h.session.undo_depth(), 3, "only the setup steps");
}

#[test]
fn select_shift_click_toggles_and_shift_on_nothing_keeps_the_selection() {
    let Two {
        mut h,
        a,
        b,
        over_a,
        over_b,
        ground,
    } = two();
    h.click_at(over_a, NONE);
    h.click_at(over_b, SHIFT);
    assert_eq!(h.selected(), vec![a, b]);
    h.click_at(over_a, SHIFT);
    assert_eq!(h.selected(), vec![b]);
    h.click_at(ground, SHIFT);
    assert_eq!(h.selected(), vec![b]);
}

#[test]
fn select_box_hits_from_the_host_set_toggle_and_clear() {
    let Two { mut h, a, b, .. } = two();
    select(&mut h, &[a, b], SelectionOp::Set);
    assert_eq!(h.selected(), vec![a, b]);
    // Shift box: each hit toggles.
    let c = h.box_at([0.0, 3000.0, 0.0], [500.0, 500.0, 500.0]);
    select(&mut h, &[b, c], SelectionOp::Toggle);
    assert_eq!(h.selected(), vec![a, c]);
    // Ids that do not exist are dropped; an empty Set clears.
    select(&mut h, &[ElementId(999_999), a], SelectionOp::Set);
    assert_eq!(h.selected(), vec![a]);
    select(&mut h, &[], SelectionOp::Set);
    assert!(h.selected().is_empty());
    select(&mut h, &[a], SelectionOp::Set);
    select(&mut h, &[b], SelectionOp::Clear);
    assert!(h.selected().is_empty(), "Clear ignores its ids");
}

#[test]
fn select_double_click_enters_form_editing_and_clicks_pick_its_faces() {
    let Two {
        mut h,
        a,
        b,
        over_a,
        over_b,
        ..
    } = two();
    h.click_at(over_a, NONE);
    let out = h.double_click_at(over_a);
    assert!(out
        .changes
        .contains(&Change::EditingEntered(EditState::Form(a))));
    assert_eq!(h.interaction.editing(), Some(EditState::Form(a)));
    assert!(h.selected().is_empty(), "Form editing picks parts, not it");
    // A click on its top face picks the face.
    h.click_at(over_a, NONE);
    let picked = h.interaction.sub_selection().to_vec();
    assert!(
        picked.iter().any(|p| matches!(p, SubPick::Face(_))),
        "{picked:?}"
    );
    // A double-click on the face picks it with its edges (SketchUp).
    h.double_click_at(over_a);
    let with_edges = h.interaction.sub_selection().to_vec();
    assert_eq!(
        with_edges
            .iter()
            .filter(|p| matches!(p, SubPick::Edge(_)))
            .count(),
        4,
        "{with_edges:?}"
    );
    // B is ghosted: a click there clears the parts, a box or id select
    // cannot pick it, and a double-click does not edit it.
    h.click_at(over_b, NONE);
    assert!(h.interaction.sub_selection().is_empty());
    select(&mut h, &[b], SelectionOp::Set);
    assert!(h.selected().is_empty());
    let out = h.double_click_at(over_b);
    assert_eq!(h.interaction.editing(), Some(EditState::Form(a)));
    assert!(out.message.is_some_and(|m| m.contains("Finish (FE)")));
}

#[test]
fn select_esc_ladder_command_parts_editing_then_selection() {
    let Two {
        mut h,
        a,
        b,
        over_a,
        ..
    } = two();
    // A running command ends first; a drawing tool drops its selection.
    select(&mut h, &[b], SelectionOp::Set);
    h.send(Input::StartTool {
        tool: ToolKind::Line,
        method: None,
    });
    let out = h.key(InputKey::Esc);
    assert!(out.changes.contains(&Change::Tool));
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
    assert!(h.selected().is_empty());
    // In editing: the parts, then editing, then the selection.
    h.double_click_at(over_a);
    h.click_at(over_a, NONE);
    assert!(!h.interaction.sub_selection().is_empty());
    h.key(InputKey::Esc);
    assert!(h.interaction.sub_selection().is_empty());
    assert_eq!(h.interaction.editing(), Some(EditState::Form(a)));
    let out = h.key(InputKey::Esc);
    assert_eq!(h.interaction.editing(), None);
    assert!(out.changes.iter().any(|c| matches!(
        c,
        Change::EditingLeft(e) if e.edit == EditState::Form(a) && !e.keep && e.steps == 0
    )));
    select(&mut h, &[a, b], SelectionOp::Set);
    h.key(InputKey::Esc);
    assert!(h.selected().is_empty());
    // Esc with nothing left does nothing harmful.
    let out = h.key(InputKey::Esc);
    assert!(out.refusal.is_none());
}

#[test]
fn select_esc_cancel_undoes_the_edit_and_enter_keeps_it_as_one_step() {
    let Two {
        mut h, a, over_a, ..
    } = two();
    let depth = h.session.undo_depth();
    h.double_click_at(over_a);
    h.run("set_name", json!({"element": a, "name": "One"}));
    h.run("set_name", json!({"element": a, "name": "Two"}));
    assert_eq!(h.interaction.edit_steps(), 2);
    h.key(InputKey::Esc);
    assert_eq!(h.interaction.editing(), None);
    assert_eq!(h.session.undo_depth(), depth, "both steps undone");
    assert_eq!(h.session.doc().get(a).and_then(|e| e.name.clone()), None);
    // Finish (Enter) merges them into one step.
    h.double_click_at(over_a);
    h.run("set_name", json!({"element": a, "name": "One"}));
    h.run("set_name", json!({"element": a, "name": "Two"}));
    let out = h.key(InputKey::Enter);
    assert!(out.changes.iter().any(|c| matches!(
        c,
        Change::EditingLeft(e) if e.keep && e.steps == 2
    )));
    assert_eq!(h.session.undo_depth(), depth + 1);
    assert_eq!(h.session.undo_name(), Some("Edit"));
    // Finish and Cancel with nothing edited are refused.
    for e in [EditInput::Finish, EditInput::Cancel] {
        let out = h.send(Input::Edit(e));
        let f = out.refusal.expect("refused");
        assert_eq!(f.code, "ferro.interaction.bad_input");
    }
}

#[test]
fn select_undo_restores_the_selection_around_each_step_and_cancels_the_tool() {
    let Two {
        mut h,
        a,
        b,
        over_a,
        ..
    } = two();
    h.click_at(over_a, NONE);
    h.run(
        "move_elements",
        json!({"elements": [a], "vector": [0, 0, 100]}),
    );
    select(&mut h, &[b], SelectionOp::Set);
    h.run("delete_elements", json!({"elements": [b]}));
    select(&mut h, &[], SelectionOp::Clear);
    h.send(Input::StartTool {
        tool: ToolKind::Line,
        method: None,
    });
    h.click_at(Point3::new(0.0, 5000.0, 0.0), NONE);
    assert!(h.interaction.tool().is_active());
    // Undo the delete: B is back and selected; the Line drops its pick.
    let out = h.undo().expect("undo");
    assert!(out.changes.contains(&Change::Selection));
    assert!(!h.interaction.tool().is_active());
    assert_eq!(h.selected(), vec![b]);
    // Undo the move: A was selected before it.
    h.undo();
    assert_eq!(h.selected(), vec![a]);
    h.redo();
    assert_eq!(h.selected(), vec![a]);
    // Redo the delete: what was selected after it is gone, so nothing.
    h.redo();
    assert!(h.selected().is_empty());
    // A step name that does not match keeps what still exists.
    select(&mut h, &[a], SelectionOp::Set);
    h.send(Input::Undone {
        step: "not_this".into(),
        depth: 0,
    });
    assert_eq!(h.selected(), vec![a]);
}

#[test]
fn select_double_click_on_a_parametric_family_instance_asks_and_answer_decides() {
    let mut h = Harness::new();
    let wall = id(&h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [9000, 0, 0], "height": 3000}),
    ));
    let pkg =
        serde_json::to_value(ferro_core::model::family::basic_door().expect("door")).expect("json");
    let out = h.run("load_family", json!({ "family": pkg }));
    let types: Vec<ElementId> = serde_json::from_value(out["types"].clone()).expect("types");
    let door = id(&h.run(
        "place_family_instance",
        json!({"type": types[0], "point": [4500, 0, 0], "host": {"element": wall}}),
    ));
    let depth = h.session.undo_depth();
    let corner = Point3::new(4500.0, 0.0, 0.0);
    // Seen from the front: from above the wall's top hides the door.
    let front = Point3::new(4500.0, -6000.0, 1000.0);
    let on_door = Point3::new(4500.0, 0.0, 1000.0);
    let double_click_door = |h: &mut Harness| {
        h.hover_from(front, on_door, NONE);
        h.send(Input::DoubleClick {
            button: crate::interaction::Button::Primary,
            modifiers: NONE,
        })
    };
    let out = double_click_door(&mut h);
    let q = out.ask.expect("asks before editing the family freely");
    assert_eq!(q.code, ASK_EDIT_FAMILY_FREELY);
    assert_eq!(q.choices, vec![ANSWER_CONTINUE, ANSWER_CANCEL]);
    assert_eq!(
        out.message.as_deref(),
        Some("1 instance of Basic Door will change")
    );
    assert_eq!(h.interaction.editing(), None);
    // While asked, other inputs are refused; an unknown answer too.
    let out = h.click_at(corner, NONE);
    assert_eq!(
        out.refusal.map(|f| f.code).as_deref(),
        Some("ferro.interaction.bad_input")
    );
    let out = h.send(Input::Answer {
        choice: "maybe".into(),
    });
    assert!(out.refusal.is_some());
    assert!(h.interaction.asked().is_some());
    // Cancel: nothing changes.
    h.send(Input::Answer {
        choice: ANSWER_CANCEL.into(),
    });
    assert!(h.interaction.asked().is_none());
    assert_eq!(
        (h.interaction.editing(), h.session.undo_depth()),
        (None, depth)
    );
    // Continue (Enter): the family becomes Direct and the door is edited.
    double_click_door(&mut h);
    let out = h.key(InputKey::Enter);
    let step = out.undo_step.expect("converts");
    assert_eq!(step.label, "set_geometry_source");
    assert_eq!(h.interaction.editing(), Some(EditState::Element(door)));
    assert_eq!(h.selected(), vec![door]);
    assert_eq!(FamilyEditWarning::of(h.session.doc(), door), None);
    assert_eq!(h.interaction.edit_steps(), 1);
    // Esc out of the edit undoes the conversion too.
    h.key(InputKey::Esc);
    assert_eq!(h.session.undo_depth(), depth);
    assert!(FamilyEditWarning::of(h.session.doc(), door).is_some());
    // An answer with nothing asked is refused.
    let out = h.send(Input::Answer {
        choice: ANSWER_CONTINUE.into(),
    });
    assert!(out.refusal.is_some());
}

#[test]
fn select_editing_a_wall_and_a_type_and_the_ghosted_rest() {
    let mut h = Harness::new();
    let t = id(&h.run(
        "create_wall_type",
        json!({"name": "Generic 200", "thickness": 200}),
    ));
    let w1 = id(&h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [4000, 0, 0], "height": 3000, "wall_type": t}),
    ));
    let w2 = id(&h.run(
        "create_wall",
        json!({"start": [0, 3000, 0], "end": [4000, 3000, 0], "height": 3000}),
    ));
    // *Edit Type*: the type's instances stay pickable, the rest not.
    let out = h.send(Input::Edit(EditInput::Enter(t)));
    let EditState::Type { type_id, .. } = h.interaction.editing().expect("type editing") else {
        panic!("not Type editing: {:?}", h.interaction.editing());
    };
    assert_eq!(type_id, t);
    assert!(out
        .message
        .is_some_and(|m| m.starts_with("Editing type Generic 200")));
    select(&mut h, &[w1, w2], SelectionOp::Set);
    assert_eq!(h.selected(), vec![w1]);
    h.key(InputKey::Enter);
    assert_eq!(h.interaction.editing(), None);
    // A wall is edited as an element: it alone stays selected.
    let out = h.send(Input::Edit(EditInput::Enter(w2)));
    assert!(out
        .changes
        .contains(&Change::EditingEntered(EditState::Element(w2))));
    assert_eq!(h.selected(), vec![w2]);
    // Deleting the edited element ends editing.
    h.run("delete_elements", json!({"elements": [w2]}));
    assert_eq!(h.interaction.editing(), None);
    let out = h.send(Input::Edit(EditInput::Enter(w2)));
    assert!(out.refusal.is_some(), "a deleted element cannot be edited");
}

#[test]
fn select_degenerate_inputs_are_refused_not_panics() {
    let Two { mut h, a, .. } = two();
    for input in [
        Input::Click {
            button: crate::interaction::Button::Primary,
            modifiers: NONE,
        },
        Input::DoubleClick {
            button: crate::interaction::Button::Primary,
            modifiers: NONE,
        },
    ] {
        let out = h.send(input);
        assert_eq!(
            out.refusal.map(|f| f.code).as_deref(),
            Some("ferro.interaction.bad_input"),
            "no pointer yet"
        );
    }
    // Other buttons and Alt do not select.
    h.hover(Point3::new(500.0, 500.0, 0.0), NONE);
    for (button, modifiers) in [
        (crate::interaction::Button::Secondary, NONE),
        (
            crate::interaction::Button::Primary,
            Modifiers { alt: true, ..NONE },
        ),
    ] {
        h.send(Input::Click { button, modifiers });
    }
    assert!(h.selected().is_empty());
    let out = h.key(InputKey::Delete);
    assert!(out.refusal.is_some());
    // Undone past the bottom or with a stale depth keeps what exists.
    select(&mut h, &[a], SelectionOp::Set);
    h.send(Input::Undone {
        step: String::new(),
        depth: 99,
    });
    assert_eq!(h.selected(), vec![a]);
}

#[test]
fn select_5_km_out_and_rotated_0_30_45_degrees() {
    // Far from the origin, a click lands on the right box by a millimetre
    // (a plan view fine enough that the edge 1 mm away does not snap).
    let Two {
        mut h, a, over_a, ..
    } = two_at([5.0e6, -5.0e6, 0.0]);
    h.click_at(over_a, NONE);
    assert_eq!(h.selected(), vec![a]);
    let inside = Point3::new(5.0e6 + 999.0, -5.0e6 + 500.0, 0.0);
    let outside = Point3::new(5.0e6 + 1001.0, -5.0e6 + 500.0, 0.0);
    h.click_at_scale(inside, FINE);
    assert_eq!(h.selected(), vec![a]);
    h.click_at_scale(outside, FINE);
    assert!(h.selected().is_empty());
    // A box turned about its corner: a point 1 mm inside its far side
    // picks it, 1 mm outside does not.
    for deg in [0.0f64, 30.0, 45.0] {
        let mut h = Harness::new();
        let b = h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
        h.run(
            "rotate_elements",
            json!({"elements": [b], "center": [0, 0, 0], "angle": deg.to_radians()}),
        );
        let (s, c) = deg.to_radians().sin_cos();
        let at = |u: f64, v: f64| Point3::new(u * c - v * s, u * s + v * c, 0.0);
        h.click_at_scale(at(1999.0, 500.0), FINE);
        assert_eq!(h.selected(), vec![b], "{deg}° inside");
        h.click_at_scale(at(2001.0, 500.0), FINE);
        assert!(h.selected().is_empty(), "{deg}° outside");
    }
}

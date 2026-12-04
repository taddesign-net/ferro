//! Headless tests of undo and redo in the app (ADR 0010, 2026-11-25
//! amendment "Undo and redo"): the keys on macOS and elsewhere, text boxes,
//! step names, unfinished input, edit modes, camera, templates, Move-copy
//! amendments and the Quick Access lists. Ignored by default because they
//! start Ferro Link and set `FERRO_HOME`; run them with
//! `cargo test -p ferro-app undo_ux -- --ignored --test-threads=1`.

use super::type_edit::{self, EditState};
use crate::app::FerroApp;
use crate::tools::ToolKind;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use eframe::App as _;
use ferro_core::{AnyCommand, ElementId};
use serde_json::json;

/// Cmd on macOS as egui-winit reports it (`command` is Cmd there).
const MAC_CMD: Modifiers = Modifiers {
    alt: false,
    ctrl: false,
    shift: false,
    mac_cmd: true,
    command: true,
};

struct Harness {
    ctx: egui::Context,
    app: FerroApp,
    frame: eframe::Frame,
    time: f64,
    home: std::path::PathBuf,
}

impl Harness {
    fn new(tag: &str) -> Harness {
        let home = std::env::temp_dir().join(format!("ferro-undo-{tag}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        app.new_document();
        let mut h = Harness {
            ctx,
            app,
            frame: eframe::Frame::_new_kittest(),
            time: 0.0,
            home,
        };
        h.frames(3);
        h
    }

    fn step_with(&mut self, modifiers: Modifiers, mut events: Vec<Event>) {
        self.time += 0.05;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
    }

    fn step(&mut self, events: Vec<Event>) {
        self.step_with(Modifiers::NONE, events);
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step(vec![]);
        }
    }

    /// Press and release `key` with `modifiers` held.
    fn chord(&mut self, key: Key, modifiers: Modifiers) {
        let ev = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.step_with(modifiers, vec![ev(true), ev(false)]);
        self.frames(1);
    }

    fn click(&mut self, p: Pos2) {
        let b = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.step(vec![Event::PointerMoved(p)]);
        self.step(vec![b(true)]);
        self.step(vec![b(false)]);
    }

    fn run(&mut self, tool: &str, args: serde_json::Value) -> bool {
        let Ok(c) = AnyCommand::from_tool(tool, &args) else {
            return false;
        };
        self.app.run(c)
    }

    /// A 1 m box at `x`; returns it.
    fn make_box(&mut self, x: f64) -> ElementId {
        assert!(self.run(
            "create_box",
            json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
        ));
        *self
            .app
            .interaction
            .selection()
            .iter()
            .next()
            .expect("the new box")
    }

    fn boxes(&self) -> usize {
        self.app
            .doc()
            .elements()
            .filter(|e| e.as_form().is_some())
            .count()
    }

    fn last_message(&self) -> String {
        self.app
            .messages
            .last()
            .map(|m| m.text.clone())
            .unwrap_or_default()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// macOS: Cmd+Z undoes and Cmd+Shift+Z redoes; Ctrl+Z / Ctrl+Shift+Z work
/// there too (Revit habit). Elsewhere Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y.
/// Plain Z (Zoom extents / type-to-search) never undoes.
#[test]
#[ignore]
fn undo_ux_keys_on_mac_and_elsewhere() {
    let mut h = Harness::new("keys");
    h.ctx.set_os(egui::os::OperatingSystem::Mac);
    h.make_box(0.0);
    h.make_box(2000.0);
    assert_eq!(h.boxes(), 2);
    h.chord(Key::Z, MAC_CMD);
    assert_eq!(h.boxes(), 1, "Cmd+Z undoes on macOS");
    let mut cmd_shift = MAC_CMD;
    cmd_shift.shift = true;
    h.chord(Key::Z, cmd_shift);
    assert_eq!(h.boxes(), 2, "Cmd+Shift+Z redoes on macOS");
    h.chord(Key::Z, Modifiers::CTRL);
    assert_eq!(h.boxes(), 1, "Ctrl+Z undoes on macOS too");
    h.chord(Key::Z, Modifiers::CTRL | Modifiers::SHIFT);
    assert_eq!(h.boxes(), 2, "Ctrl+Shift+Z redoes on macOS too");
    // Windows / Linux: command is Ctrl.
    h.ctx.set_os(egui::os::OperatingSystem::Windows);
    let ctrl = Modifiers::COMMAND;
    h.chord(Key::Z, ctrl);
    h.chord(Key::Z, ctrl);
    assert_eq!(h.boxes(), 0);
    h.chord(Key::Y, ctrl);
    assert_eq!(h.boxes(), 1, "Ctrl+Y redoes");
    h.chord(Key::Z, ctrl | Modifiers::SHIFT);
    assert_eq!(h.boxes(), 2, "Ctrl+Shift+Z redoes");
    // Plain Z is not undo.
    h.chord(Key::Z, Modifiers::NONE);
    assert_eq!(h.boxes(), 2);
}

/// While a text box has the keyboard, Ctrl+Z belongs to it: the model is
/// not undone.
#[test]
#[ignore]
fn undo_ux_text_box_keeps_ctrl_z() {
    let mut h = Harness::new("text");
    h.make_box(0.0);
    // The command palette's search box takes the keyboard.
    h.app.palette = Some(String::new());
    h.frames(3);
    assert!(
        h.ctx.text_edit_focused(),
        "the palette box has the keyboard"
    );
    h.chord(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.boxes(), 1, "Ctrl+Z in a text box never undoes the model");
    h.app.palette = None;
    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id)
        }
    });
    h.frames(2);
    h.chord(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.boxes(), 0, "outside the text box Ctrl+Z undoes");
}

/// Steps are named for people: "Undo Move" in the tooltip and the status
/// bar, and the Quick Access lists show the same names.
#[test]
#[ignore]
fn undo_ux_step_names_are_readable() {
    let mut h = Harness::new("names");
    let b = h.make_box(0.0);
    assert!(h.run(
        "move_elements",
        json!({"elements": [b.0], "vector": {"x": 500, "y": 0, "z": 0}}),
    ));
    let undo = super::registry::get("undo").expect("undo entry");
    assert!(
        undo.tooltip(&h.app).starts_with("Undo Move"),
        "{}",
        undo.tooltip(&h.app)
    );
    assert_eq!(h.app.undo_list()[0], "Move");
    h.app.undo();
    assert_eq!(h.last_message(), "Undo Move");
    let redo = super::registry::get("redo").expect("redo entry");
    assert!(redo.tooltip(&h.app).starts_with("Redo Move"));
    assert_eq!(h.app.redo_list(), vec!["Move".to_string()]);
}

/// A column drawn after the Structural Column button reads "Structural
/// Column" in the undo list, not the Column tool's label; the Column
/// button's own columns still read "Column".
#[test]
#[ignore]
fn undo_ux_structural_column_step_is_named_for_its_function() {
    let mut h = Harness::new("structural-column");
    assert!(h.run("create_level", json!({"name": "L1", "elevation": 0})));
    let level = h.app.doc().levels().first().map(|e| e.id).expect("level");
    let column = |x: f64| {
        json!({"location": {"x": x, "y": 0, "z": 0}, "level": level, "height": 3000,
               "category": "structural_columns"})
    };
    let entry = super::registry::get("structural_column").expect("entry");
    super::registry::invoke(&mut h.app, entry);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Column);
    assert!(h.run("create_column", column(0.0)));
    assert_eq!(h.app.undo_list()[0], "Structural Column");
    h.app.undo();
    assert_eq!(h.last_message(), "Undo Structural Column");
    h.app.redo();
    assert_eq!(h.app.undo_list()[0], "Structural Column");
    h.app.set_tool(ToolKind::Column);
    let point = h.app.interaction.tool().method().map(|m| m.key);
    assert_ne!(point, Some("column.structural"));
    assert!(h.run("create_column", column(2000.0)));
    assert_eq!(h.app.undo_list()[0], "Column");
}

/// The Quick Access undo list undoes back to a chosen step in one go; the
/// redo list brings them back.
#[test]
#[ignore]
fn undo_ux_list_undoes_to_a_chosen_step() {
    let mut h = Harness::new("list");
    for i in 0..4 {
        h.make_box(i as f64 * 2000.0);
    }
    assert_eq!(h.app.undo_list().len(), 4);
    h.app.undo_steps(super::undo_list::steps_for_row(2));
    assert_eq!(h.boxes(), 1);
    assert_eq!(h.app.redo_list().len(), 3);
    assert!(h.last_message().starts_with("Undo 3 steps"));
    h.app.redo_steps(2);
    assert_eq!(h.boxes(), 3);
    // Both lists are drawn in the Quick Access.
    let qat: Vec<&str> = super::registry::QUICK_ACCESS
        .iter()
        .flatten()
        .copied()
        .collect();
    assert!(qat.contains(&"undo_list") && qat.contains(&"redo_list"));
    h.frames(2);
}

/// Undo first takes back what is not committed: a drawing tool's last
/// point goes, the model is not touched.
#[test]
#[ignore]
fn undo_ux_unfinished_input_goes_first() {
    let mut h = Harness::new("pending");
    h.make_box(-5000.0);
    let depth = h.app.session.undo_depth();
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::Floor);
    h.frames(1);
    let rect = h.app.viewport_rect.expect("viewport");
    let at = |dx: f32, dy: f32| rect.center() + Vec2::new(dx, dy);
    h.click(at(-100.0, -60.0));
    h.click(at(100.0, -60.0));
    assert_eq!(h.app.interaction.tool().picks().len(), 2);
    h.chord(Key::Z, Modifiers::COMMAND);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Floor,
        "the command keeps running"
    );
    assert_eq!(
        h.app.interaction.tool().picks().len(),
        1,
        "the last point went"
    );
    assert_eq!(h.app.session.undo_depth(), depth, "no model step undone");
    assert_eq!(h.boxes(), 1);
}

/// Editing: undo stops at the edit's start; Finish makes the edit one undo
/// step named for it; Cancel undoes exactly the edit's steps, even when a
/// tool committed several commands as one step.
#[test]
#[ignore]
fn undo_ux_edit_mode_is_one_step() {
    let mut h = Harness::new("edit");
    let other = h.make_box(-4000.0);
    let b = h.make_box(0.0);
    type_edit::on_double_click(&mut h.app, b);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(b)));
    // Nothing of the edit yet: undo does not reach the steps before it.
    h.app.undo();
    assert_eq!(h.boxes(), 2, "undo stops at the edit's start");
    let mv = |x: f64| {
        AnyCommand::from_tool(
            "move_elements",
            &json!({"elements": [b.0], "vector": {"x": x, "y": 0, "z": 0}}),
        )
        .expect("move")
    };
    assert!(h.app.run(mv(100.0)));
    assert!(h.app.run_all(vec![mv(100.0), mv(100.0)]));
    assert_eq!(h.app.edit_steps(), 2);
    type_edit::finish(&mut h.app);
    assert!(h.app.interaction.editing().is_none());
    let name = h.app.undo_list()[0].clone();
    assert!(name.starts_with("Edit Form"), "{name}");
    let x = |h: &Harness| {
        h.app
            .doc()
            .get(b)
            .and_then(|e| e.bounding_box())
            .map(|bb| bb.min.x)
            .unwrap_or(f64::NAN)
    };
    assert!((x(&h) - 300.0).abs() < 1e-6);
    h.app.undo();
    assert!(x(&h).abs() < 1e-6, "one undo takes back the whole edit");
    h.app.redo();

    // Cancel: a grouped commit counts once, the steps before stay.
    type_edit::on_double_click(&mut h.app, b);
    assert!(h.app.run_all(vec![mv(100.0), mv(100.0)]));
    type_edit::cancel(&mut h.app);
    assert!((x(&h) - 300.0).abs() < 1e-6, "only the edit was undone");
    assert!(h.app.doc().contains(other));
    assert_eq!(h.boxes(), 2);
}

/// Camera moves are never undo steps: switching views remembers the camera
/// in app state and only Save camera writes it.
#[test]
#[ignore]
fn undo_ux_camera_is_not_an_undo_step() {
    let mut h = Harness::new("camera");
    h.app.new_3d_view();
    let first = h.app.active_view().expect("a view");
    h.app.new_3d_view();
    let second = h.app.active_view().expect("a second view");
    assert_ne!(first, second);
    h.app.activate_view(first);
    h.frames(1);
    h.make_box(0.0);
    h.app.camera.orbit(0.7, 0.2);
    let moved = crate::app::views::camera_to_view(&h.app.camera);
    let depth = h.app.session.undo_depth();
    let name = h.app.session.undo_name().map(str::to_string);
    h.app.activate_view(second);
    h.frames(1);
    assert_eq!(h.app.session.undo_depth(), depth, "switching made no step");
    assert_eq!(h.app.session.undo_name().map(str::to_string), name);
    h.app.activate_view(first);
    h.frames(1);
    let back = crate::app::views::camera_to_view(&h.app.camera);
    assert!(
        crate::app::views::same_camera(&back, &moved),
        "the camera the user left is back"
    );
    // Ctrl+Z after looking around undoes the last model step.
    h.app.undo();
    assert_eq!(h.boxes(), 0);
    h.app.redo();
    // Save camera is an explicit, undoable step.
    h.app.save_view_camera();
    assert_eq!(h.app.session.undo_depth(), depth + 1);
}

/// A new project's template is its starting state: nothing to undo.
#[test]
#[ignore]
fn undo_ux_template_is_not_undoable() {
    let mut h = Harness::new("template");
    super::start::new_from_template(&mut h.app, super::start::ProjectTemplate::Architectural);
    h.frames(1);
    assert!(!h.app.doc().levels().is_empty());
    assert!(!h.app.can_undo_now(), "nothing to undo after a template");
    let levels = h.app.doc().levels().len();
    h.chord(Key::Z, Modifiers::COMMAND);
    assert_eq!(h.app.doc().levels().len(), levels);
}

/// "5x" after a Move-copy amends the copy only while it is still the last
/// step; after undo, or another step, it does not undo something else.
#[test]
#[ignore]
fn undo_ux_copy_amend_only_amends_the_copy() {
    let mut h = Harness::new("amend");
    let b = h.make_box(0.0);
    assert!(h.run(
        "copy_elements",
        json!({"elements": [b.0], "vector": {"x": 2000, "y": 0, "z": 0}}),
    ));
    assert_eq!(h.boxes(), 2);
    h.app.vcb = "3x".into();
    h.app.apply_vcb();
    assert_eq!(h.boxes(), 4, "copy amended to three copies");
    assert_eq!(h.app.session.undo_depth(), 2, "box + one amended copy step");
    // After an undo the copy is forgotten: "3x" does nothing to the model.
    h.app.undo();
    assert_eq!(h.boxes(), 1);
    h.app.vcb = "3x".into();
    h.app.apply_vcb();
    assert_eq!(h.boxes(), 1);
    assert_eq!(h.app.session.undo_depth(), 1);
}

/// A Move whose element was picked by the base-point click (nothing
/// selected) leaves it selected (Revit); undo brings back the empty
/// selection from before, redo the moved element.
#[test]
#[ignore]
fn undo_ux_moved_elements_stay_selected_and_follow_undo() {
    let mut h = Harness::new("movesel");
    let b = h.make_box(0.0);
    h.app.interaction.selection_mut().clear();
    h.frames(1);
    assert!(h.run(
        "move_elements",
        json!({"elements": [b.0], "vector": {"x": 2000, "y": 0, "z": 0}}),
    ));
    h.frames(1);
    assert!(h.app.interaction.selection().contains(&b) && h.app.interaction.selection().len() == 1);
    h.chord(Key::Z, Modifiers::COMMAND);
    assert!(
        h.app.interaction.selection().is_empty(),
        "undo restores the empty selection"
    );
    h.chord(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(
        h.app.interaction.selection().contains(&b),
        "redo selects the moved box"
    );
}

/// Pin and Unpin are undo steps named for their buttons, not "Set pinned".
#[test]
#[ignore]
fn undo_ux_pin_steps_are_named_pin_and_unpin() {
    let mut h = Harness::new("pin");
    let _ = h.make_box(0.0);
    h.app.pin_selection(true);
    assert_eq!(h.app.session.undo_name(), Some("Pin"));
    assert_eq!(h.last_message(), "Done: Pin");
    h.app.pin_selection(false);
    assert_eq!(h.app.session.undo_name(), Some("Unpin"));
    h.app.undo();
    assert_eq!(h.app.session.redo_name(), Some("Unpin"));
}

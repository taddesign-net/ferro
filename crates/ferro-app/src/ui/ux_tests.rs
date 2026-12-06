//! Headless tests of the command model (ADR 0010 amendment §6): Options
//! Bar, dimming, one-use commands and Esc, type-to-search, section box
//! grips and double-click editing. Ignored by default because they start
//! Ferro Link and set `FERRO_HOME`; run them with
//! `cargo test -p ferro-app ux_ -- --ignored --test-threads=1`.

use super::type_edit::EditState;
use crate::app::FerroApp;
use crate::tools::ToolKind;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
use eframe::App as _;
use ferro_core::{AnyCommand, ElementId, Point3};
use ferro_interaction::interaction::{SelectFrom, SelectionOp};
use ferro_interaction::Input;
use ferro_snap::Projector;
use serde_json::json;

/// A headless window: the app, its context and the clock.
struct Harness {
    ctx: egui::Context,
    app: FerroApp,
    frame: eframe::Frame,
    time: f64,
    home: std::path::PathBuf,
}

impl Harness {
    fn new(tag: &str) -> Harness {
        let home = std::env::temp_dir().join(format!("ferro-ux-{tag}-{}", std::process::id()));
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

    /// One frame with `events`, `dt` seconds after the last.
    fn step_dt(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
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
        self.step_dt(0.05, events);
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step(vec![]);
        }
    }

    fn key(&mut self, key: Key) {
        self.step(vec![key_event(key, true), key_event(key, false)]);
    }

    /// Type `text` one character per frame, `dt` seconds apart.
    fn type_text(&mut self, text: &str, dt: f64) {
        for c in text.chars() {
            self.step_dt(dt, vec![Event::Text(c.to_string())]);
        }
    }

    fn click(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)]);
        self.step(vec![button(p, true)]);
        self.step(vec![button(p, false)]);
    }

    fn double_click(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)]);
        self.step(vec![button(p, true)]);
        self.step(vec![button(p, false)]);
        self.step(vec![button(p, true)]);
        self.step(vec![button(p, false)]);
        self.frames(2);
    }

    fn run(&mut self, tool: &str, args: serde_json::Value) -> bool {
        let Ok(c) = AnyCommand::from_tool(tool, &args) else {
            return false;
        };
        self.app.run(c)
    }

    /// Screen position of model point `p` in the viewport.
    fn screen(&self, p: Point3) -> Pos2 {
        let rect = self.app.viewport_rect.unwrap_or(Rect::NOTHING);
        let q = self.app.frame_camera(rect).project(p).unwrap_or([0.0, 0.0]);
        Pos2::new(q[0], q[1])
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

/// The Options Bar is always there with a fixed height, so starting a
/// command never moves the viewport; while it runs, Ribbon, Quick Access,
/// Tool Strip and panels are dimmed; Esc ends it.
#[test]
#[ignore]
fn ux_options_bar_is_fixed_and_dims_the_rest() {
    let mut h = Harness::new("bar");
    let before = h.app.viewport_rect;
    let bar = h.app.options_bar_rect.expect("Options Bar shown when idle");
    let hgt = bar.height();
    assert!(
        (super::options_bar::HEIGHT - 2.0..=super::options_bar::HEIGHT + 0.5).contains(&hgt),
        "{bar:?}"
    );
    assert_eq!(h.app.dimmed, super::options_bar::Dimmed::default());
    h.app.set_tool(ToolKind::Wall);
    h.frames(2);
    assert_eq!(h.app.viewport_rect, before, "the viewport did not move");
    assert_eq!(h.app.options_bar_rect, Some(bar), "same bar, same height");
    let d = h.app.dimmed;
    assert!(
        d.ribbon && d.quick_access && d.tool_strip && d.panels,
        "{d:?}"
    );
    h.key(Key::Escape);
    h.frames(1);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);
    assert_eq!(h.app.dimmed, super::options_bar::Dimmed::default());
    assert_eq!(h.app.viewport_rect, before);
}

/// A command ends after one use unless Chain / Multiple is ticked; Esc
/// ends a command, a second Esc clears the selection.
#[test]
#[ignore]
fn ux_commands_end_after_one_use_and_esc() {
    let mut h = Harness::new("once");
    let rect = h.app.viewport_rect.expect("viewport");
    let draw_wall = |h: &mut Harness| {
        h.app.interaction.selection_mut().clear();
        h.app.set_tool(ToolKind::Wall);
        h.frames(1);
        let a = rect.center() + Vec2::new(-120.0, 40.0);
        let b = rect.center() + Vec2::new(120.0, 40.0);
        h.click(a);
        h.click(b);
        assert!(h.app.interaction.tool().is_active(), "two points picked");
        h.key(Key::Enter);
        h.frames(1);
    };
    draw_wall(&mut h);
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Select,
        "Wall ended after one use"
    );
    assert!(
        !h.app.interaction.selection().is_empty(),
        "the new wall is selected"
    );
    // With Chain ticked the command stays.
    h.app.tool_options.chain = true;
    draw_wall(&mut h);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Wall,
        "Chain keeps Wall"
    );
    h.app.tool_options.chain = false;
    // Esc ends the command and keeps the selection; Esc again clears it.
    h.key(Key::Escape);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);
    let picked: Vec<ElementId> = h.app.doc().elements().map(|e| e.id).take(1).collect();
    *h.app.interaction.selection_mut() = picked.into_iter().collect();
    h.app.set_tool(ToolKind::Move);
    h.frames(1);
    h.key(Key::Escape);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);
    assert!(
        !h.app.interaction.selection().is_empty(),
        "first Esc ends the command only"
    );
    h.key(Key::Escape);
    assert!(
        h.app.interaction.selection().is_empty(),
        "second Esc clears the selection"
    );
}

/// Type-to-search: "wa" lists Wall first, ↑ / ↓ / Enter run, "MI" lists
/// Mirror, a fast Revit code runs at once, digits go to the value box
/// during a command.
#[test]
#[ignore]
fn ux_type_to_search() {
    let mut h = Harness::new("search");
    let slow = crate::keymap::SEQUENCE_WINDOW_S + 0.2;
    h.type_text("wa", slow);
    assert!(h.app.search.is_open());
    assert_eq!(h.app.search.query, "wa");
    let r = h.app.search_results();
    assert_eq!(r[0].label, "Wall", "{r:?}");
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Select,
        "slow typing only lists"
    );
    // "w" lists more: ↓ / ↑ move the highlight, Backspace edits.
    h.key(Key::Backspace);
    assert_eq!(h.app.search.query, "w");
    assert!(h.app.search_results().len() > 2);
    h.key(Key::ArrowDown);
    assert_eq!(h.app.search.sel, 1);
    h.key(Key::ArrowDown);
    h.key(Key::ArrowUp);
    assert_eq!(h.app.search.sel, 1);
    h.key(Key::ArrowUp);
    h.key(Key::ArrowUp);
    assert_eq!(h.app.search.sel, 0, "stops at the top");
    h.type_text("a", slow);
    assert_eq!(h.app.search_results()[0].label, "Wall");
    h.key(Key::Enter);
    assert!(!h.app.search.is_open());
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Wall,
        "Enter ran Wall"
    );
    h.key(Key::Escape);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);

    // AutoCAD alias.
    h.type_text("MI", slow);
    assert_eq!(h.app.search_results()[0].label, "Mirror");
    h.key(Key::Backspace);
    assert_eq!(h.app.search.query, "M");
    h.key(Key::Escape);
    assert!(!h.app.search.is_open());
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);

    // A Revit code typed fast runs at once.
    h.type_text("wa", 0.1);
    assert!(!h.app.search.is_open());
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Wall);
    // "re" could be Rectangle: it waits.
    h.key(Key::Escape);
    h.type_text("re", 0.1);
    assert!(h.app.search.is_open());
    h.key(Key::Escape);

    // Space types a space: a two-word search keeps the box open (M7-24.21).
    h.type_text("rotated", slow);
    h.step(vec![key_event(Key::Space, true), Event::Text(" ".into())]);
    h.type_text("rectangle", slow);
    assert!(h.app.search.is_open(), "Space did not run the top match");
    assert_eq!(h.app.search.query, "rotated rectangle");
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);
    h.key(Key::Escape);

    // During a command, digits go to the value box, letters after a digit too.
    h.app.set_tool(ToolKind::Rectangle);
    h.frames(1);
    h.type_text("4m", 0.1);
    assert!(!h.app.search.is_open());
    assert_eq!(h.app.vcb, "4m");
    h.key(Key::Escape);
    assert!(h.app.vcb.is_empty());
}

/// View > Section Box makes a box with a 5 % margin; dragging its +X face
/// grip resizes it with one `set_view` step; Undo puts it back.
#[test]
#[ignore]
fn ux_section_box_grip_drag_and_undo() {
    let mut h = Harness::new("box");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 4000, "depth": 4000, "height": 3000}),
    ));
    h.app.interaction.selection_mut().clear();
    h.app.toggle_section_box();
    h.frames(2);
    assert_eq!(h.app.session.undo_name(), Some("set_view"));
    let b = h.app.shown_section_box().expect("a section box");
    assert!(
        (b.max.x - 4200.0).abs() < 1e-6 && (b.min.x + 200.0).abs() < 1e-6,
        "{b:?}"
    );
    assert!(h.app.scene.section_box.is_some(), "the view is cut by it");
    let steps = h.app.session.undo_name().map(str::to_string);

    // Drag the +X face grip outwards.
    let (c, n) = super::section_grip::box_face(&b, 1);
    let p0 = h.screen(c);
    let dir = (h.screen(c + n.as_vec() * 1000.0) - p0).normalized();
    let grab = p0 + dir * 12.0;
    h.step(vec![Event::PointerMoved(grab)]);
    h.step(vec![button(grab, true)]);
    for k in 1..=6 {
        h.step(vec![Event::PointerMoved(grab + dir * (8.0 * k as f32))]);
    }
    let live = h.app.section_box_preview().expect("the face drag started");
    assert!(live.max.x > b.max.x, "{live:?}");
    assert_eq!(h.app.session.undo_name().map(str::to_string), steps);
    h.step(vec![button(grab + dir * 48.0, false)]);
    h.frames(1);
    assert!(h.app.section_box_preview().is_none());
    let moved = h.app.shown_section_box().expect("still a box");
    assert!(moved.max.x > b.max.x + 1.0, "{moved:?}");
    assert!((moved.min.x - b.min.x).abs() < 1e-9, "the other face stays");
    h.app.undo();
    h.frames(1);
    assert_eq!(h.app.shown_section_box(), Some(b));
    // Section Box again turns it off (the box is kept, ADR 0021 §3).
    h.app.toggle_section_box();
    h.frames(1);
    assert!(h.app.shown_section_box().is_none());
    assert!(h.app.scene.section_box.is_none(), "the view is not cut");
    let st = h.app.section_state().expect("the box is kept");
    assert_eq!((st.section_box, st.box_active), (Some(b), false));
    // On again: the same box, not a new default one.
    h.app.toggle_section_box();
    h.frames(1);
    assert_eq!(h.app.shown_section_box(), Some(b));
    // Undo goes back to off, with the box still kept.
    h.app.undo();
    h.frames(1);
    assert!(h.app.shown_section_box().is_none());
    assert_eq!(h.app.section_state().and_then(|s| s.section_box), Some(b));
}

/// A real double-click on a wall and on a Form enters editing and ghosts
/// the rest, even with the wall's grips under the cursor after the first
/// click; Esc leaves.
#[test]
#[ignore]
fn ux_double_click_edits_any_element() {
    let mut h = Harness::new("dbl");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let wall = *h
        .app
        .interaction
        .selection()
        .iter()
        .find(|id| h.app.doc().get(**id).is_some_and(|e| e.as_wall().is_some()))
        .expect("the wall");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 3000, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let form = *h
        .app
        .interaction
        .selection()
        .iter()
        .find(|id| h.app.doc().get(**id).is_some_and(|e| e.as_form().is_some()))
        .expect("the box");
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);

    // The wall: a point on its face towards the camera, a third along.
    let wb = h
        .app
        .doc()
        .get(wall)
        .and_then(|e| e.bounding_box())
        .unwrap();
    let at = Point3::new(
        wb.min.x + (wb.max.x - wb.min.x) * 0.3,
        wb.min.y,
        (wb.min.z + wb.max.z) * 0.5,
    );
    let p = h.screen(at);
    h.double_click(p);
    assert!(
        h.app.interaction.editing().is_some(),
        "double-click on the wall enters editing"
    );
    assert!(matches!(
        h.app.interaction.editing(),
        Some(EditState::Type { .. }) | Some(EditState::Element(_))
    ));
    assert!(!h.app.scene.ghost.is_empty(), "the rest is ghosted");
    assert!(h.app.scene.ghost.contains_key(&form));
    assert!(!h.app.scene.ghost.contains_key(&wall));
    assert!(
        h.app.interaction.selection().contains(&wall),
        "grips and Properties on it"
    );
    // Only the edited element can be picked: a click on the Form does nothing.
    let fb = h
        .app
        .doc()
        .get(form)
        .and_then(|e| e.bounding_box())
        .unwrap();
    h.click(h.screen(fb.center()));
    assert!(!h.app.interaction.selection().contains(&form));
    h.key(Key::Escape);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none(), "Esc leaves");
    assert!(h.app.scene.ghost.is_empty());

    // The Form.
    h.app.interaction.selection_mut().clear();
    h.frames(1);
    let top = Point3::new(fb.center().x, fb.center().y, fb.max.z);
    h.double_click(h.screen(top));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(form)));
    assert!(h.app.scene.ghost.contains_key(&wall));
    // Finish (as the banner's button) leaves.
    super::type_edit::finish(&mut h.app);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none());
}

/// Two 2 m boxes 5 m apart; returns their ids.
fn two_boxes(h: &mut Harness) -> (ElementId, ElementId) {
    let mut ids = Vec::new();
    for x in [0, 5000] {
        assert!(h.run(
            "create_box",
            json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
        ));
        ids.push(h.app.session.doc().elements().map(|e| e.id).max().unwrap());
    }
    h.app.interaction.selection_mut().clear();
    h.frames(1);
    (ids[0], ids[1])
}

/// The View Control Bar has a fixed height: toggling its controls never
/// moves or resizes the viewport (ADR 0021 §1).
#[test]
#[ignore]
fn ux_view_control_bar_keeps_the_viewport_rect() {
    let mut h = Harness::new("vcb");
    let (a, _) = two_boxes(&mut h);
    let before = h.app.viewport_rect.expect("viewport drawn");
    assert!(before.height() > 400.0);
    h.app.interaction.selection_mut().insert(a);
    h.app.temporary_hide(true, false);
    h.app.toggle_reveal_hidden();
    h.app.set_view_scale(50);
    h.app.toggle_section_box();
    h.frames(2);
    assert_eq!(
        h.app.viewport_rect,
        Some(before),
        "the viewport did not move"
    );
    assert!(before.bottom() <= 900.0 - super::view_control_bar::HEIGHT);
}

/// Temporary hide / isolate is app state: hides add up, isolate replaces,
/// nothing goes into undo; Apply to view is one `set_view`.
#[test]
#[ignore]
fn ux_temporary_hide_isolate_and_apply() {
    let mut h = Harness::new("thi");
    let (a, b) = two_boxes(&mut h);
    let steps = h.app.session.undo_name().map(str::to_string);
    h.app.interaction.selection_mut().insert(a);
    h.app.temporary_hide(true, false);
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&b), "isolate hides the rest");
    assert!(!h.app.scene.hidden.contains(&a));
    assert_eq!(h.app.session.undo_name().map(str::to_string), steps);
    // New elements join the isolate.
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 9000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    let c = h.app.session.doc().elements().map(|e| e.id).max().unwrap();
    h.frames(2);
    assert!(
        !h.app.scene.hidden.contains(&c),
        "what was just drawn shows"
    );
    h.app.reset_temporary_hide();
    h.frames(1);
    assert!(h.app.scene.hidden.is_empty());
    // Hide element, then apply to the view.
    h.app.interaction.selection_mut().insert(b);
    h.app.temporary_hide(false, false);
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&b));
    assert!(
        !h.app.interaction.selection().contains(&b),
        "hidden leaves the selection"
    );
    h.app.apply_temporary_hide();
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("set_view"));
    assert!(!h.app.temporary_view().is_active());
    assert!(h.app.hidden.contains(&b), "now hidden in the view itself");
}

/// Reveal hidden elements draws view-hidden elements (magenta, pickable)
/// and ghosts the rest; Unhide element is one `set_view`.
#[test]
#[ignore]
fn ux_reveal_hidden_and_unhide() {
    let mut h = Harness::new("rh");
    let (a, b) = two_boxes(&mut h);
    h.app.hide_in_view(vec![b]);
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&b));
    h.app.toggle_reveal_hidden();
    h.frames(1);
    assert!(h.app.scene.revealed.contains(&b));
    assert!(!h.app.scene.hidden.contains(&b), "drawn and pickable");
    assert!(h.app.scene.ghost.contains_key(&a), "the rest is ghosted");
    h.app.interaction.selection_mut().insert(b);
    h.app.unhide_selected(false);
    h.frames(1);
    assert!(!h.app.hidden.contains(&b));
    h.app.toggle_reveal_hidden();
    h.frames(1);
    assert!(h.app.scene.revealed.is_empty() && h.app.scene.ghost.is_empty());
}

/// Section Box off keeps the extents; on again restores them (ADR 0021 §3).
#[test]
#[ignore]
fn ux_section_box_toggle_remembers_the_box() {
    let mut h = Harness::new("sbt");
    two_boxes(&mut h);
    h.app.toggle_section_box();
    h.frames(1);
    let b = h.app.shown_section_box().expect("a box");
    h.app.toggle_section_box();
    h.frames(1);
    assert!(h.app.shown_section_box().is_none());
    assert_eq!(h.app.parked_section_box(), Some(b));
    h.app.toggle_section_box();
    h.frames(1);
    assert_eq!(h.app.shown_section_box(), Some(b), "back where it was");
}

/// Enable worksharing is one undo step; new elements go to the active
/// workset; a workset hidden in the view hides its elements.
#[test]
#[ignore]
fn ux_worksets_active_workset_and_visibility() {
    let mut h = Harness::new("ws");
    let (a, _) = two_boxes(&mut h);
    h.app.enable_worksharing();
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("Enable worksharing"));
    let ws: Vec<ElementId> = h
        .app
        .session
        .doc()
        .worksets()
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(ws.len(), 2);
    assert_eq!(h.app.session.doc().get(a).unwrap().workset, Some(ws[0]));
    h.app.set_active_workset(ws[1]);
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 9000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    let c = h.app.session.doc().elements().map(|e| e.id).max().unwrap();
    assert_eq!(h.app.session.doc().get(c).unwrap().workset, Some(ws[1]));
    let shown = ferro_core::model::WorksetVisibility {
        workset: ws[1],
        shown: false,
    };
    assert!(h
        .app
        .edit_view(|v| v.settings.workset_visibility = Some(vec![shown])));
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&c));
    assert!(!h.app.scene.hidden.contains(&a));
}

/// Worksets window: a closed workset's elements leave every view and stay
/// hidden while revealing; the active workset cannot be closed; deleting
/// with a move is one step that keeps the elements on the other workset;
/// the V/G Worksets tab hides a workset in this view only.
#[test]
#[ignore]
fn ux_worksets_window_open_close_delete_and_vg_tab() {
    use crate::ui::visibility_graphics::{with_workset_setting, WorksetSetting};
    use ferro_core::ops::workset_commands::{CreateWorkset, DeleteWorkset};
    let mut h = Harness::new("ws_window");
    let (a, _) = two_boxes(&mut h);
    h.app.enable_worksharing();
    assert!(h.app.run_as(
        CreateWorkset {
            name: "Facade".into(),
            visible_by_default: true,
        }
        .into(),
        Some("New workset"),
    ));
    assert_eq!(h.app.session.undo_name(), Some("New workset"));
    let ws: Vec<ElementId> = h.app.doc().worksets().iter().map(|e| e.id).collect();
    let facade = *ws.last().expect("Facade");
    h.app.set_active_workset(facade);
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 9000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    let c = h.app.doc().elements().map(|e| e.id).max().expect("box");
    assert!(
        !h.app.set_workset_open(facade, false),
        "the active workset stays open"
    );
    h.app.set_active_workset(ws[0]);
    assert!(h.app.set_workset_open(facade, false));
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&c));
    assert!(!h.app.scene.hidden.contains(&a));
    h.app.toggle_reveal_hidden();
    h.frames(1);
    assert!(
        h.app.scene.hidden.contains(&c),
        "closed worksets are not revealed"
    );
    h.app.toggle_reveal_hidden();
    assert!(h.app.set_workset_open(facade, true));
    h.frames(1);
    assert!(!h.app.scene.hidden.contains(&c));
    let list = with_workset_setting(&[], facade, WorksetSetting::Hide);
    assert!(h
        .app
        .edit_view(|v| v.settings.workset_visibility = Some(list)));
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&c));
    let list = with_workset_setting(&[], facade, WorksetSetting::Global);
    assert!(h
        .app
        .edit_view(|v| v.settings.workset_visibility = Some(list)));
    assert!(h.app.run_as(
        DeleteWorkset {
            workset: facade,
            move_to: Some(ws[0]),
        }
        .into(),
        Some("Delete workset"),
    ));
    assert_eq!(h.app.session.undo_name(), Some("Delete workset"));
    assert_eq!(h.app.doc().get(c).and_then(|e| e.workset), Some(ws[0]));
    h.frames(1);
    assert!(!h.app.scene.hidden.contains(&c));
}

/// Worksets window swatches show the colour the scene gives each
/// workset's elements under display *Worksets*; closing a workset hands it
/// to the scene, opening takes it back.
#[test]
#[ignore]
fn ux_worksets_swatches_match_the_scene_and_closed_worksets_reach_it() {
    use crate::ui::worksets_window::{display_color, swatch_color};
    use ferro_core::model::WorksharingDisplay;
    use ferro_core::ops::workset_commands::CreateWorkset;
    let mut h = Harness::new("ws_swatch");
    let (a, _) = two_boxes(&mut h);
    h.app.enable_worksharing();
    assert!(h.app.run(
        CreateWorkset {
            name: "Facade".into(),
            visible_by_default: true,
        }
        .into()
    ));
    let ws: Vec<ElementId> = h.app.doc().worksets().iter().map(|e| e.id).collect();
    let facade = *ws.last().expect("Facade");
    h.app.set_active_workset(facade);
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 9000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    let c = h.app.doc().elements().map(|e| e.id).max().expect("box");
    h.app.set_worksharing_display(WorksharingDisplay::Worksets);
    h.frames(1);
    for (e, w) in [(a, ws[0]), (c, facade)] {
        let tint = *h.app.scene.tint.get(&e).expect("tinted");
        assert_eq!(swatch_color(h.app.doc(), w), Some(display_color(tint)));
    }
    assert_ne!(
        swatch_color(h.app.doc(), ws[0]),
        swatch_color(h.app.doc(), facade)
    );
    h.app.set_active_workset(ws[0]);
    assert!(h.app.set_workset_open(facade, false));
    assert!(h.app.scene.closed_worksets.contains(&facade));
    h.frames(1);
    assert!(h.app.scene.hidden.contains(&c));
    assert!(h.app.set_workset_open(facade, true));
    assert!(h.app.scene.closed_worksets.is_empty());
    h.frames(1);
    assert!(!h.app.scene.hidden.contains(&c));
}

/// The id of the first element of the selection matching `f`.
fn selected(h: &Harness, f: impl Fn(&ferro_core::Element) -> bool) -> ElementId {
    *h.app
        .interaction
        .selection()
        .iter()
        .find(|id| h.app.doc().get(**id).is_some_and(&f))
        .expect("a matching element in the selection")
}

/// Mirror (drawn axis): once the axis is set the mirrored result shows as
/// a ghost and the original stays where it is; nothing is committed until
/// Enter; Esc goes back to picking the axis (ADR 0017 amendment).
#[test]
#[ignore]
fn ux_mirror_shows_a_ghost_until_confirmed() {
    let mut h = Harness::new("mirror");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let bx = selected(&h, |e| e.as_form().is_some());
    *h.app.interaction.selection_mut() = std::iter::once(bx).collect();
    h.app.camera.zoom_extents(Some(ferro_core::BoundingBox3 {
        min: Point3::new(-2000.0, -3000.0, 0.0),
        max: Point3::new(9000.0, 5000.0, 2000.0),
    }));
    h.app.tool_options.mirror_draw = true;
    h.app.set_tool(ToolKind::Mirror);
    h.frames(2);
    let a = h.screen(Point3::new(5000.0, -2500.0, 0.0));
    let b = h.screen(Point3::new(5000.0, 4500.0, 0.0));
    h.click(a);
    let before = h.app.doc().clone();
    let undo = h.app.session.undo_name().map(str::to_string);
    h.click(b);
    h.frames(1);
    assert!(
        h.app.interaction.tool().awaiting_confirm(),
        "the axis is set, not committed"
    );
    assert!(
        ferro_scene::same_doc(&before, h.app.doc()),
        "document unchanged"
    );
    assert_eq!(h.app.session.undo_name().map(str::to_string), undo);
    assert_eq!(h.app.ghost.elements, [bx], "the mirrored box is a ghost");
    assert!(
        h.app
            .scene
            .scene
            .document()
            .is_some_and(|d| ferro_scene::same_doc(d, h.app.doc())),
        "the original is drawn where it is"
    );
    // Esc: back to picking the axis, the command still runs.
    h.key(Key::Escape);
    h.frames(1);
    assert!(!h.app.interaction.tool().awaiting_confirm());
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Mirror);
    h.click(a);
    h.click(b);
    h.frames(1);
    assert!(h.app.interaction.tool().awaiting_confirm());
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("mirror_elements"));
    let moved = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    assert!(moved.min.x > 7000.0, "{moved:?}");
    assert!(h.app.ghost.elements.is_empty());
}

/// Align: the face under the cursor is highlighted before and after it is
/// picked; the target's result shows as a ghost with the original in
/// place; a second click confirms.
#[test]
#[ignore]
fn ux_align_highlights_references_and_ghosts_the_result() {
    use crate::tools::RefMark;
    let mut h = Harness::new("align");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let tall = selected(&h, |e| e.as_form().is_some());
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 3000, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 1000}),
    ));
    let low = selected(&h, |e| e.as_form().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.app.set_tool(ToolKind::Align);
    h.frames(2);
    let ref_at = h.screen(Point3::new(1000.0, 1000.0, 2000.0));
    h.step(vec![Event::PointerMoved(ref_at)]);
    h.frames(1);
    assert!(
        matches!(h.app.ghost.marks[..], [(RefMark::Face(e, _), false)] if e == tall),
        "the hovered face is highlighted: {:?}",
        h.app.ghost.marks
    );
    h.click(ref_at);
    let target_at = h.screen(Point3::new(4000.0, 1000.0, 1000.0));
    h.step(vec![Event::PointerMoved(target_at)]);
    h.frames(1);
    let marks = h.app.ghost.marks.clone();
    assert!(
        matches!(marks.first(), Some((RefMark::Face(e, _), true)) if *e == tall),
        "the picked reference stays highlighted: {marks:?}"
    );
    assert!(
        matches!(marks.last(), Some((RefMark::Face(e, _), false)) if *e == low),
        "{marks:?}"
    );
    assert_eq!(h.app.ghost.elements, [low], "a live ghost of the result");
    let before = h.app.doc().clone();
    h.click(target_at);
    h.frames(1);
    assert!(h.app.interaction.tool().awaiting_confirm());
    assert!(ferro_scene::same_doc(&before, h.app.doc()), "not moved yet");
    assert_eq!(h.app.ghost.elements, [low]);
    h.click(target_at);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("align_elements"));
    let b = h.app.doc().get(low).and_then(|e| e.bounding_box()).unwrap();
    assert!((b.max.z - 2000.0).abs() < 1e-6, "{b:?}");
}

/// Editing a wall of a type: the wall is emphasised (stronger tint and
/// outline) above the type's other instances; Push/Pull works on it;
/// other elements' faces are not picked; *Edit freely* turns it into a
/// Form edited in place, where every drawing tool works.
#[test]
#[ignore]
fn ux_edited_element_is_emphasised_and_edits_freely() {
    use super::tool_strip::tool_drawable;
    use super::type_edit::{emphasized, free_target, highlighted};
    let mut h = Harness::new("emph");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let w1 = selected(&h, |e| e.as_wall().is_some());
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 4000, 0], "end": [6000, 4000, 0]}),
    ));
    let w2 = selected(&h, |e| e.as_wall().is_some() && e.id != w1);
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 1000, "y": 7000, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let other = selected(&h, |e| e.as_form().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w1).and_then(|e| e.bounding_box()).unwrap();
    let at = Point3::new(wb.min.x + 1800.0, wb.min.y, (wb.min.z + wb.max.z) * 0.5);
    // Edit Type: Type editing tints every instance of the type.
    h.double_click(h.screen(at));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(w1)));
    let Some(EditState::Type { category, type_id }) =
        super::type_edit::type_target(h.app.doc(), w1)
    else {
        panic!("a typed wall")
    };
    super::type_edit::enter_type(&mut h.app, category, type_id);
    h.frames(1);
    let tinted = highlighted(&h.app).expect("type editing tints instances");
    assert!(tinted.contains(&w2) && tinted.contains(&w1));
    super::type_edit::cancel(&mut h.app);
    h.frames(1);
    // Double-click: Element editing of the wall alone.
    h.double_click(h.screen(at));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(w1)));
    assert_eq!(emphasized(&h.app), std::iter::once(w1).collect());
    assert_eq!(h.app.scene.emphasis, std::iter::once(w1).collect());
    assert!(!h.app.scene.emphasis.contains(&w2));
    assert!(tool_drawable(&h.app, ToolKind::PushPull));
    // Drawing tools start too: their first click on the wall converts it.
    assert!(tool_drawable(&h.app, ToolKind::Rectangle));
    // Faces of elements outside the edit are not picked while editing.
    let ob = h
        .app
        .doc()
        .get(other)
        .and_then(|e| e.bounding_box())
        .unwrap();
    let top = Point3::new(ob.center().x, ob.center().y, ob.max.z);
    h.step(vec![Event::PointerMoved(h.screen(top))]);
    h.frames(1);
    let s = h.app.last_snap.expect("a snap on the box top");
    assert!(s.element.is_none() && s.face.is_none(), "{s:?}");
    // Edit freely.
    assert_eq!(free_target(&h.app), Some(w1));
    super::type_edit::edit_freely(&mut h.app, w1);
    h.frames(1);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(w1)));
    assert!(h.app.doc().get(w1).is_some_and(|e| e.as_form().is_some()));
    assert!(tool_drawable(&h.app, ToolKind::Rectangle));
    assert_eq!(h.app.scene.emphasis, std::iter::once(w1).collect());
    // Cancel undoes the freeze with the rest of the edit.
    super::type_edit::cancel(&mut h.app);
    h.frames(1);
    assert!(h.app.doc().get(w1).is_some_and(|e| e.as_wall().is_some()));
    assert!(h.app.scene.emphasis.is_empty());
}

/// Free 3D drawing (ADR 0012): Tab switches the method and the tool
/// reopens on it, the ✓ next to the last pick finishes a floor, a
/// double-click finishes a wall chain.
#[test]
#[ignore]
fn ux_free3d_tab_finish_button_and_double_click() {
    let mut h = Harness::new("free3d");
    let rect = h.app.viewport_rect.expect("viewport");
    let at = |dx: f32, dy: f32| rect.center() + Vec2::new(dx, dy);
    // Floor: point to point, then the ✓ button.
    h.app.set_tool(ToolKind::Floor);
    h.frames(1);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("floor.points")
    );
    for p in [at(-100.0, -60.0), at(100.0, -60.0), at(-100.0, 60.0)] {
        h.click(p);
    }
    assert!(h.app.interaction.tool().can_finish());
    let last = h
        .app
        .interaction
        .tool()
        .picks()
        .last()
        .map(|p| p.point)
        .expect("a pick");
    let tick = h.screen(last) + Vec2::new(-24.0, -24.0);
    h.click(tick);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_floor"));
    // Wall: Tab to the rectangle, two corners, and the tool remembers it.
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::Wall);
    h.frames(1);
    h.key(Key::Tab);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("wall.rectangle")
    );
    h.click(at(-150.0, 80.0));
    h.click(at(-20.0, 160.0));
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::Wall);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("wall.rectangle")
    );
    // Shift+Tab back to the chain; a double-click finishes it.
    h.step(vec![Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    }]);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("wall.chain")
    );
    h.click(at(40.0, 100.0));
    h.click(at(160.0, 100.0));
    h.double_click(at(160.0, 180.0));
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    assert!(!h.app.interaction.tool().is_active());
    // In Modify with nothing focused, Tab focuses no button: a following
    // Enter (a typed value) used to press the first one and open the
    // Start page.
    h.key(Key::Escape);
    h.key(Key::Escape);
    h.app.set_tool(ToolKind::Select);
    h.frames(1);
    h.key(Key::Tab);
    h.frames(1);
    assert_eq!(h.ctx.memory(|m| m.focused()), None);
    h.key(Key::Enter);
    h.frames(2);
    assert!(!h.app.show_start, "Tab, Enter left the model");
}

/// The Ribbon has no AI tab, only one AI button, which opens the AI
/// Console with the guided setup (ADR 0010, third AI amendment).
#[test]
#[ignore]
fn ux_one_ai_button_opens_the_setup() {
    use super::dock::DockPanel;
    use super::ribbon::{RibbonTab, QUICK_ROW, TAB_ROW};
    assert!(RibbonTab::FIXED.iter().all(|t| t.label() != "AI"));
    let mut h = Harness::new("ai-button");
    super::dock::close_panel(&mut h.app, DockPanel::AiConsole);
    h.frames(2);
    assert!(!h.app.dock.is_open(DockPanel::AiConsole));
    h.click(Pos2::new(1440.0 - 8.0 - 26.0, QUICK_ROW + TAB_ROW / 2.0));
    h.frames(3);
    assert!(h.app.dock.is_open(DockPanel::AiConsole));
    assert_eq!(h.app.console.setup, super::ai::setup::Step::Choose);
    let _ = std::fs::remove_dir_all(&h.home);
}

/// A zoom that moves the view origin (D-05) builds the scene on the
/// frame's new origin; idle, nothing is ghosted.
#[test]
#[ignore]
fn ux_zoom_across_an_origin_step_keeps_the_scene_on_the_frame_origin() {
    let mut h = Harness::new("zoomghost");
    two_boxes(&mut h);
    let rect = h.app.viewport_rect.expect("viewport");
    let cursor = rect.center() + Vec2::new(rect.width() * 0.3, rect.height() * 0.25);
    h.step(vec![Event::PointerMoved(cursor)]);
    let focus = h.app.last_snap.expect("snap under the cursor").point;
    // Shift the camera so the 10 m step lies between target and focus:
    // zooming in by 2 moves the target half way to the focus, across it.
    let d = focus - h.app.camera.target;
    let step = Point3::new(5000.0, 5000.0, h.app.camera.target.z);
    h.app.camera.target = step - d * 0.4;
    h.step(vec![Event::PointerMoved(cursor)]);
    let before = h.app.view_origin();
    assert_eq!(h.app.scene.origin, Some(before));
    h.step(vec![Event::Zoom(2.0)]);
    let after = h.app.view_origin();
    assert_ne!(before, after, "the zoom crossed an origin step");
    assert_eq!(
        h.app.scene.origin,
        Some(h.app.frame_camera(rect).origin),
        "scene built on this frame's origin"
    );
    // Idle: no transform ghost, no ghosted elements.
    assert!(h.app.ghost.elements.is_empty());
    assert!(h.app.scene.ghost.is_empty());
}

// ------------------------------------------------------------ drawing-tools: ghost, Finish, Esc, undo

impl Harness {
    /// One frame with `mods` held and a press of `key`.
    fn key_with(&mut self, mods: Modifiers, key: Key) {
        self.time += 0.05;
        let ev = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: mods,
        };
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(self.time),
            events: vec![Event::ModifiersChanged(mods), ev(true), ev(false)],
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
        self.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    }
}

/// One 2 m box selected, the view framed on it and its surroundings.
fn one_box(h: &mut Harness) -> ElementId {
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let bx = selected(h, |e| e.as_form().is_some());
    *h.app.interaction.selection_mut() = std::iter::once(bx).collect();
    h.app.camera.zoom_extents(Some(ferro_core::BoundingBox3 {
        min: Point3::new(-4000.0, -4000.0, 0.0),
        max: Point3::new(9000.0, 6000.0, 2000.0),
    }));
    h.frames(2);
    bx
}

/// Move, Rotate and Scale: the result is a ghost beside the unchanged
/// original until a click, Enter or FE confirms; Esc goes back one step
/// (ADR 0017 amendment 2).
#[test]
#[ignore]
fn ux_move_rotate_scale_show_a_ghost_until_confirmed() {
    let mut h = Harness::new("ghost3");
    let bx = one_box(&mut h);
    let ground = |x: f64, y: f64| Point3::new(x, y, 0.0);
    // Move: base, destination → ghost; Esc → back; again → FE confirms.
    h.app.set_tool(ToolKind::Move);
    h.frames(1);
    let before = h.app.doc().clone();
    h.click(h.screen(ground(1000.0, -3000.0)));
    h.click(h.screen(ground(5000.0, -3000.0)));
    h.frames(1);
    assert!(
        h.app.interaction.tool().awaiting_confirm(),
        "Move waits for confirmation"
    );
    assert!(ferro_scene::same_doc(&before, h.app.doc()), "unchanged");
    assert_eq!(h.app.ghost.elements, [bx], "the moved box is a ghost");
    h.key(Key::Escape);
    h.frames(1);
    assert!(!h.app.interaction.tool().awaiting_confirm());
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Move,
        "still moving"
    );
    assert!(ferro_scene::same_doc(&before, h.app.doc()));
    h.click(h.screen(ground(5000.0, -3000.0)));
    h.frames(1);
    assert!(h.app.interaction.tool().awaiting_confirm());
    h.type_text("fe", 0.1);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("move_elements"));
    let moved = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    assert!(moved.min.x > 3000.0, "{moved:?}");
    assert!(h.app.ghost.elements.is_empty());
    // Rotate about the selection's centre: reference, angle → ghost; Enter.
    *h.app.interaction.selection_mut() = std::iter::once(bx).collect();
    h.app.set_tool(ToolKind::Rotate);
    h.frames(1);
    let c = moved.center();
    let before = h.app.doc().clone();
    h.click(h.screen(ground(c.x + 3000.0, c.y)));
    h.click(h.screen(ground(c.x, c.y - 3000.0)));
    h.frames(1);
    assert!(h.app.interaction.tool().awaiting_confirm(), "Rotate waits");
    assert!(ferro_scene::same_doc(&before, h.app.doc()));
    assert_eq!(h.app.ghost.elements, [bx]);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("rotate_elements"));
    // Scale: pivot, reference, size → ghost; a click confirms.
    *h.app.interaction.selection_mut() = std::iter::once(bx).collect();
    h.app.set_tool(ToolKind::Scale);
    h.frames(1);
    let before = h.app.doc().clone();
    let b = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    h.click(h.screen(b.min));
    h.click(h.screen(ground(b.min.x + 1000.0, b.min.y)));
    h.click(h.screen(ground(b.min.x + 2000.0, b.min.y)));
    h.frames(1);
    assert!(h.app.interaction.tool().awaiting_confirm(), "Scale waits");
    assert!(ferro_scene::same_doc(&before, h.app.doc()));
    h.click(h.screen(ground(-3000.0, 5000.0)));
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("scale_elements"));
}

/// Esc always cancels and never commits; FE and Enter finish: edit mode,
/// a wall chain, a Form line and a text note (ADR 0012 §6 amendment 2,
/// ADR 0016 amendment).
#[test]
#[ignore]
fn ux_esc_cancels_while_fe_and_enter_finish() {
    let mut h = Harness::new("finish");
    let bx = one_box(&mut h);
    let rect = h.app.viewport_rect.expect("viewport");
    let at = |dx: f32, dy: f32| rect.center() + Vec2::new(dx, dy);
    let top = h.screen(Point3::new(1000.0, 1000.0, 2000.0));
    let grow = |h: &mut Harness| {
        assert!(h.run(
            "move_elements",
            json!({"elements": [bx], "vector": [0, 0, 100]}),
        ));
    };
    // Edit mode: Esc undoes what was done inside it.
    let start = h.app.doc().clone();
    h.app.interaction.selection_mut().clear();
    h.double_click(top);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(bx)));
    grow(&mut h);
    h.key(Key::Escape);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none(), "Esc leaves");
    assert!(ferro_scene::same_doc(&start, h.app.doc()), "and cancels");
    // Enter keeps the changes.
    h.double_click(top);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(bx)));
    grow(&mut h);
    let kept = h.app.doc().clone();
    h.key(Key::Enter);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none(), "Enter finishes");
    assert!(ferro_scene::same_doc(&kept, h.app.doc()));
    // FE keeps them too.
    let top = h.screen(
        h.app
            .doc()
            .get(bx)
            .and_then(|e| e.bounding_box())
            .map(|b| Point3::new(b.center().x, b.center().y, b.max.z))
            .unwrap(),
    );
    h.double_click(top);
    assert!(h.app.interaction.editing().is_some());
    grow(&mut h);
    let kept = h.app.doc().clone();
    h.type_text("fe", 0.1);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none(), "FE finishes");
    assert!(ferro_scene::same_doc(&kept, h.app.doc()));

    // A wall chain: Esc drops it, FE draws it.
    h.app.interaction.selection_mut().clear();
    let walls = |h: &Harness| {
        h.app
            .doc()
            .elements()
            .filter(|e| e.as_wall().is_some())
            .count()
    };
    h.app.set_tool(ToolKind::Wall);
    h.frames(1);
    h.click(at(-300.0, 150.0));
    h.click(at(-100.0, 150.0));
    h.key(Key::Escape);
    h.frames(1);
    assert_eq!(walls(&h), 0, "Esc never commits the chain");
    h.app.set_tool(ToolKind::Wall);
    h.frames(1);
    h.click(at(-300.0, 150.0));
    h.click(at(-100.0, 150.0));
    h.click(at(40.0, 260.0));
    h.type_text("fe", 0.1);
    h.frames(1);
    assert!(walls(&h) >= 2, "FE finishes the chain");
    assert!(!h.app.interaction.tool().is_active());

    // A text note: typed letters are text (FE included); Esc drops it,
    // Ctrl / Cmd + Enter places it (Enter is a new line, ADR 0016 §9).
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::TextNote);
    h.frames(1);
    h.click(at(200.0, -200.0));
    assert!(h.app.text_entry());
    h.type_text("Fe x", 0.1);
    assert_eq!(
        h.app.handles.note_draft(),
        Some("Fe x"),
        "typed text stays text"
    );
    h.key(Key::Escape);
    h.frames(1);
    assert_eq!(
        h.app.session.undo_name(),
        Some("create_walls"),
        "Esc cancels the text"
    );
    h.app.set_tool(ToolKind::TextNote);
    h.frames(1);
    h.click(at(200.0, -200.0));
    h.type_text("Hi", 0.1);
    h.key_with(Modifiers::COMMAND, Key::Enter);
    h.frames(1);
    assert_eq!(
        h.app.session.undo_name(),
        Some("create_text_note"),
        "Ctrl+Enter places it"
    );
}

/// The in-place text editor (ADR 0016 §9): Enter is a new line; Ctrl /
/// Cmd + Enter, ✓ and a click outside each place one note; the first Esc
/// drops the note with no journal entry, the second leaves the tool.
#[test]
#[ignore]
fn ux_text_note_in_place_editor() {
    let mut h = Harness::new("noteedit");
    h.frames(2);
    let at = |x: f64, y: f64| h.screen(Point3::new(x, y, 0.0));
    let (a, b, c) = (at(0.0, 0.0), at(2000.0, 0.0), at(0.0, 2000.0));
    let notes = |h: &Harness| {
        h.app
            .doc()
            .elements()
            .filter_map(|e| match &e.body {
                ferro_core::model::ElementBody::TextNote(n) => Some(n.content.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let start = |h: &mut Harness, p: Pos2| {
        h.app.set_tool(ToolKind::TextNote);
        h.frames(1);
        h.click(p);
        h.frames(2);
        assert!(
            h.app.interaction.tool().awaits_text(),
            "the click at {p:?} waits for text"
        );
    };
    // Enter: a new line; Ctrl+Enter: one create_text_note with both lines.
    start(&mut h, a);
    h.type_text("Kitchen", 0.05);
    h.key(Key::Enter);
    h.type_text("12 m2 fe", 0.05);
    assert_eq!(h.app.handles.note_draft(), Some("Kitchen\n12 m2 fe"));
    assert!(notes(&h).is_empty(), "Enter never commits");
    let depth = h.app.session.undo_depth();
    h.key_with(Modifiers::COMMAND, Key::Enter);
    h.frames(1);
    assert_eq!(notes(&h), ["Kitchen\n12 m2 fe"]);
    assert_eq!(h.app.session.undo_depth(), depth + 1, "one journal entry");
    // A click outside places it (and is no new pick).
    start(&mut h, b);
    h.type_text("Bath", 0.05);
    h.click(c);
    h.frames(2);
    assert_eq!(notes(&h).len(), 2);
    assert!(
        !h.app.interaction.tool().awaits_text(),
        "the click outside is no pick"
    );
    // Esc: the note is dropped, nothing in the journal; the tool stays.
    // (Not at `c` again: two clicks there read as a double-click.)
    let d = h.screen(Point3::new(-1500.0, -1500.0, 0.0));
    start(&mut h, d);
    h.type_text("draft", 0.05);
    let depth = h.app.session.undo_depth();
    h.key(Key::Escape);
    h.frames(1);
    assert_eq!(h.app.session.undo_depth(), depth);
    assert_eq!(notes(&h).len(), 2);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::TextNote,
        "the first Esc keeps the tool"
    );
    h.key(Key::Escape);
    h.frames(1);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Select,
        "the second Esc leaves it"
    );
}

/// Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y and Cmd+Z undo and redo one
/// transaction each; a several-command tool use inside edit mode is one
/// step, so Esc undoes exactly it.
#[test]
#[ignore]
fn ux_undo_redo_with_ctrl_or_cmd_per_transaction() {
    let mut h = Harness::new("undo");
    let bx = one_box(&mut h);
    let base = h.app.doc().clone();
    let mv = |h: &mut Harness, z: f64| {
        assert!(h.run(
            "move_elements",
            json!({"elements": [bx], "vector": [0, 0, z]}),
        ))
    };
    mv(&mut h, 100.0);
    let one = h.app.doc().clone();
    mv(&mut h, 100.0);
    let two = h.app.doc().clone();
    let ctrl = Modifiers::CTRL;
    let cmd = Modifiers {
        mac_cmd: true,
        command: true,
        ..Default::default()
    };
    h.key_with(ctrl, Key::Z);
    assert!(ferro_scene::same_doc(&one, h.app.doc()), "Ctrl+Z: one step");
    h.key_with(cmd, Key::Z);
    assert!(ferro_scene::same_doc(&base, h.app.doc()), "Cmd+Z too");
    h.key_with(ctrl | Modifiers::SHIFT, Key::Z);
    assert!(ferro_scene::same_doc(&one, h.app.doc()), "Ctrl+Shift+Z");
    h.key_with(ctrl, Key::Y);
    assert!(ferro_scene::same_doc(&two, h.app.doc()), "Ctrl+Y");
    // Two commands of one tool use while editing: one undo step.
    h.app.interaction.selection_mut().clear();
    let top = h.screen(
        h.app
            .doc()
            .get(bx)
            .and_then(|e| e.bounding_box())
            .map(|b| Point3::new(b.center().x, b.center().y, b.max.z))
            .unwrap(),
    );
    h.double_click(top);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(bx)));
    let cmds = ["create_box", "create_box"]
        .iter()
        .enumerate()
        .map(|(i, t)| {
            AnyCommand::from_tool(
                t,
                &json!({"origin": [5000 + 3000 * i, 0, 0], "width": 500, "depth": 500, "height": 500}),
            )
            .unwrap()
        })
        .collect();
    assert!(h.app.run_all(cmds));
    assert_eq!(h.app.edit_steps(), 1);
    h.key(Key::Escape);
    h.frames(1);
    assert!(h.app.interaction.editing().is_none());
    assert!(
        ferro_scene::same_doc(&two, h.app.doc()),
        "Esc undid the one step, nothing before it"
    );
}

/// Editing a wall: the first Push/Pull click on it converts it to Direct
/// (one undo step, banner note), and the push works on it like on a Form.
#[test]
#[ignore]
fn ux_editing_a_wall_converts_it_on_the_first_push() {
    let mut h = Harness::new("autofree");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let face = Point3::new(wb.min.x + 1800.0, wb.min.y, (wb.min.z + wb.max.z) * 0.5);
    h.double_click(h.screen(face));
    assert!(h.app.interaction.editing().is_some());
    assert!(super::tool_strip::tool_drawable(&h.app, ToolKind::Line));
    h.app.set_tool(ToolKind::PushPull);
    h.frames(1);
    h.click(h.screen(face));
    h.frames(1);
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Form(w)),
        "converted"
    );
    assert_eq!(h.app.interaction.converted_direct(), Some(w), "banner note");
    assert!(h.app.doc().get(w).is_some_and(|e| e.as_form().is_some()));
    assert_eq!(h.app.session.undo_name(), Some("set_geometry_source"));
    assert!(
        h.app.interaction.tool().is_active(),
        "the same click picked the face"
    );
    h.type_text("300", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    // Undo twice: the wall is parametric again.
    h.app.undo();
    h.app.undo();
    assert!(h.app.doc().get(w).is_some_and(|e| e.as_wall().is_some()));
}

/// The Pipe tool (ADR 0019 §12): clicks in plan at the middle elevation,
/// `o=3500` typed mid-run adds a riser, a double-click finishes one
/// `create_pipe` with its elbows; a click on an open pipe end's `+` starts
/// the next run there, Enter finishes it with an elbow at the old end.
#[test]
#[ignore]
fn ux_pipe_tool_riser_finish_and_connector() {
    use ferro_core::model::mep::{fitting::part_type_of, FittingPartType};
    let mut h = Harness::new("pipe");
    let rect = h.app.viewport_rect.expect("viewport");
    let at = |dx: f32, dy: f32| rect.center() + Vec2::new(dx, dy);
    let elbows = |app: &FerroApp| {
        app.doc()
            .elements()
            .filter(|e| part_type_of(app.doc(), e) == Some(FittingPartType::Elbow))
            .count()
    };
    h.app.set_tool(ToolKind::Pipe);
    h.frames(1);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("pipe.chain")
    );
    let journal = h.app.session.journal().len();
    h.click(at(-150.0, -40.0));
    h.click(at(0.0, -40.0));
    h.type_text("o=3500", 0.3);
    assert!(!h.app.search.is_open(), "a field is a value, not a search");
    assert_eq!(h.app.vcb, "o=3500");
    h.key(Key::Enter);
    assert_eq!(h.app.interaction.tool().picks().len(), 3, "the riser");
    h.click(at(0.0, 60.0));
    // Past egui's double-click time, so the next press is a new click.
    h.frames(10);
    h.double_click(at(120.0, 60.0));
    assert_eq!(h.app.session.undo_name(), Some("create_pipe"));
    assert_eq!(h.app.session.journal().len(), journal + 1, "one undo step");
    assert_eq!(elbows(&h.app), 3);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Pipe,
        "the tool stays (Revit)"
    );
    // The first pipe's open start: its + snaps and starts the next run.
    let start = ferro_snap::connector::ConnectorScene::from_document(h.app.doc(), &[])
        .connectors
        .first()
        .map(|c| c.point)
        .expect("an open end");
    h.click(h.screen(start));
    assert!(
        h.app.interaction.tool().picks()[0].connector.is_some(),
        "picked the + connector"
    );
    h.click(at(-150.0, 120.0));
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_pipe"));
    assert_eq!(elbows(&h.app), 4, "an elbow at the old open end");
}

/// A grouped commit that fails part-way (the third window of `*3` overlaps
/// the second) rolls back and leaves no selection of elements that are
/// gone: it used to keep the rolled-back window "selected".
#[test]
#[ignore]
fn ux_failed_group_keeps_no_stale_selection() {
    let mut h = Harness::new("group");
    let pts = json!([{"x": 0, "y": 0, "z": 0}, {"x": 6000, "y": 0, "z": 0}]);
    assert!(h.run("create_walls", json!({"points": pts})));
    let wall = *h
        .app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the new wall");
    let window = |x: f64| {
        AnyCommand::from_tool(
            "create_opening",
            &json!({"wall": wall.0, "kind": "window", "position": x}),
        )
        .expect("an opening")
    };
    assert!(!h.app.run_all(vec![window(2000.0), window(2000.0)]));
    assert!(
        h.app
            .interaction
            .selection()
            .iter()
            .all(|id| h.app.doc().get(*id).is_some()),
        "only elements that exist stay selected"
    );
    assert!(
        h.app.interaction.selection().contains(&wall),
        "the selection before"
    );
}

// ------------------------------------------------ drags (ADR 0030 §4)

impl Harness {
    /// Press the primary button at `p` and keep it held.
    fn press(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)]);
        self.step(vec![button(p, true)]);
    }

    /// Move the held pointer from `a` to `b` in `n` frames.
    fn drag_to(&mut self, a: Pos2, b: Pos2, n: usize) {
        for k in 1..=n {
            self.step(vec![Event::PointerMoved(a.lerp(b, k as f32 / n as f32))]);
        }
    }

    /// Release the primary button at `p`.
    fn release(&mut self, p: Pos2) {
        self.step(vec![button(p, false)]);
        self.frames(1);
    }

    fn top_z(&self, e: ElementId) -> f64 {
        self.app
            .doc()
            .get(e)
            .and_then(|x| x.bounding_box())
            .map_or(f64::NAN, |b| b.max.z)
    }
}

/// A 2 m box, nothing selected, Push/Pull running; the box top's centre.
fn push_pull_box(h: &mut Harness) -> (ElementId, Point3) {
    let bx = one_box(h);
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::PushPull);
    h.frames(2);
    (bx, Point3::new(1000.0, 1000.0, 2000.0))
}

#[test]
#[ignore]
fn ux_push_pull_by_drag() {
    let mut h = Harness::new("ppdrag");
    let (bx, top) = push_pull_box(&mut h);
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 500.0));
    h.press(a);
    h.drag_to(a, b, 8);
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    let z = h.top_z(bx);
    assert!((z - 2500.0).abs() < 25.0, "dragged about 500 mm: {z}");
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::PushPull,
        "the tool stays"
    );
    assert!(!h.app.interaction.tool().is_active() && !h.app.interaction.tool().held());
    // A 2-pixel drag stays a click: the push starts and waits.
    let top = Point3::new(1000.0, 1000.0, z);
    let a = h.screen(top);
    let steps = h.app.session.undo_name().map(str::to_string);
    h.press(a);
    h.drag_to(a, a + Vec2::new(0.0, -2.0), 2);
    h.release(a + Vec2::new(0.0, -2.0));
    assert!(
        h.app.interaction.tool().is_active(),
        "click mode: the face is picked"
    );
    assert_eq!(h.app.session.undo_name().map(str::to_string), steps);
}

/// Editing a wall: one press, drag and release on its face converts it to
/// Direct and pushes it (two undo steps); a 2-pixel press stays a click.
#[test]
#[ignore]
fn ux_editing_a_wall_converts_on_drag() {
    let mut h = Harness::new("wallppdrag");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let depth = |h: &Harness| {
        let b = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
        b.max.y - b.min.y
    };
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let thick = depth(&h);
    let face = Point3::new(wb.min.x + 1800.0, wb.min.y, (wb.min.z + wb.max.z) * 0.5);
    h.double_click(h.screen(face));
    assert!(h.app.interaction.editing().is_some());
    h.app.set_tool(ToolKind::PushPull);
    h.frames(1);

    let (a, b) = (h.screen(face), h.screen(face - ferro_core::Vec3::Y * 300.0));
    h.press(a);
    h.drag_to(a, b, 8);
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Form(w)),
        "converted"
    );
    assert!(h.app.doc().get(w).is_some_and(|e| e.as_form().is_some()));
    let grown = depth(&h) - thick;
    assert!(
        (grown - 300.0).abs() < 25.0,
        "thickened about 300 mm: {grown}"
    );
    assert!(!h.app.interaction.tool().is_active() && !h.app.interaction.tool().held());

    h.app.undo();
    assert_eq!(h.app.session.undo_name(), Some("set_geometry_source"));
    assert!(h.app.doc().get(w).is_some_and(|e| e.as_form().is_some()));
    assert!((depth(&h) - thick).abs() < 1e-3, "the push is undone");
    h.app.undo();
    assert!(h.app.doc().get(w).is_some_and(|e| e.as_wall().is_some()));

    // A 2-pixel press on the parametric wall is a click: it converts and
    // picks the face, and nothing is pushed.
    h.app.interaction.set_editing(None);
    h.app.set_tool(ToolKind::Select);
    h.frames(1);
    h.double_click(h.screen(face));
    assert!(h.app.interaction.editing().is_some());
    h.app.set_tool(ToolKind::PushPull);
    h.frames(1);
    let a = h.screen(face);
    h.press(a);
    h.drag_to(a, a + Vec2::new(0.0, -2.0), 2);
    h.release(a + Vec2::new(0.0, -2.0));
    assert!(
        h.app.interaction.tool().is_active(),
        "click mode: the face is picked"
    );
    assert_eq!(h.app.session.undo_name(), Some("set_geometry_source"));
    assert!((depth(&h) - thick).abs() < 1e-3, "nothing pushed");
}

/// A shape handle drag snaps (ADR 0030 §4): the box top's handle released
/// on another box's top corner moves the top to that height exactly, with
/// one `move_geometry` and the same faces.
#[test]
#[ignore]
fn ux_shape_handle_snaps_to_a_corner_of_another_element() {
    let mut h = Harness::new("handlesnap");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 5000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 3000}),
    ));
    let bx = one_box(&mut h);
    h.app.set_tool(ToolKind::Select);
    h.frames(2);
    let faces = h.face_count(bx);
    let (a, corner) = (
        h.screen(Point3::new(1000.0, 1000.0, 2000.0)),
        h.screen(Point3::new(5000.0, 0.0, 3000.0)),
    );
    h.press(a);
    h.drag_to(a, corner, 10);
    assert!(h.app.handles.dragging(), "the top handle is held");
    h.release(corner);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("move_geometry"));
    assert!(
        (h.top_z(bx) - 3000.0).abs() < 1e-6,
        "snapped: {}",
        h.top_z(bx)
    );
    assert_eq!(h.face_count(bx), faces);
}

impl Harness {
    /// One frame with `mods` held and no events.
    fn hold_mods(&mut self, mods: Modifiers) {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(self.time),
            events: vec![Event::ModifiersChanged(mods)],
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
    }

    /// A tap of Ctrl (press, release).
    fn tap_ctrl(&mut self) {
        self.hold_mods(Modifiers::CTRL);
        self.hold_mods(Modifiers::NONE);
    }

    /// The number of faces of `e`'s body.
    fn face_count(&self, e: ElementId) -> usize {
        self.app
            .doc()
            .get(e)
            .and_then(|x| x.geometry())
            .map_or(0, |b| b.face_ids().count())
    }
}

#[test]
#[ignore]
fn ux_ctrl_toggles_a_new_starting_face_for_push_pull() {
    let mut h = Harness::new("ppnewstart");
    let (bx, top) = push_pull_box(&mut h);
    let faces = h.face_count(bx);
    assert!(h
        .app
        .interaction
        .tool()
        .prompt()
        .contains("new starting face (off)"));
    h.tap_ctrl();
    assert!(
        h.app.interaction.tool().new_start,
        "a Ctrl press turns it on"
    );
    assert!(h
        .app
        .interaction
        .tool()
        .prompt()
        .contains("new starting face (on)"));
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 500.0));
    h.press(a);
    h.drag_to(a, b, 8);
    h.type_text("500", 0.05);
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    assert!((h.top_z(bx) - 2500.0).abs() < 1e-6, "{}", h.top_z(bx));
    assert_eq!(h.face_count(bx), faces + 4, "a ring of four new sides");
    assert!(
        h.app.interaction.tool().new_start,
        "stays on for the next push"
    );
    // Ctrl+Z / Cmd+Z undoes and redo keeps the toggle where it was.
    for mods in [Modifiers::CTRL, Modifiers::COMMAND] {
        h.key_with(mods, Key::Z);
        assert!(
            h.app.interaction.tool().new_start,
            "a shortcut is not a toggle ({mods:?})"
        );
        h.key_with(mods | Modifiers::SHIFT, Key::Z);
        assert!(h.app.interaction.tool().new_start);
    }
    assert!((h.top_z(bx) - 2500.0).abs() < 1e-6, "undone and redone");
    // Off again: a plain pull stretches the sides (no new faces).
    h.tap_ctrl();
    assert!(!h.app.interaction.tool().new_start);
    let top = Point3::new(1000.0, 1000.0, 2500.0);
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 300.0));
    h.press(a);
    h.drag_to(a, b, 6);
    h.type_text("300", 0.05);
    h.release(b);
    assert!((h.top_z(bx) - 2800.0).abs() < 1e-6, "{}", h.top_z(bx));
    assert_eq!(h.face_count(bx), faces + 4, "stretched, no new faces");
    // Holding Ctrl is one press, not a toggle per frame.
    h.hold_mods(Modifiers::CTRL);
    h.hold_mods(Modifiers::CTRL);
    h.hold_mods(Modifiers::NONE);
    assert!(h.app.interaction.tool().new_start);
}

#[test]
#[ignore]
fn ux_typed_value_while_held_commits_exactly_on_release() {
    let mut h = Harness::new("pptyped");
    let (bx, top) = push_pull_box(&mut h);
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 300.0));
    h.press(a);
    h.drag_to(a, b, 6);
    h.type_text("500", 0.05);
    assert_eq!(h.app.vcb, "500", "the value box, not type-to-search");
    // The ghost shows the typed value, not the cursor's (ADR 0030 §4).
    let sel = std::collections::HashSet::new();
    let ctx = crate::tools::ToolCtx {
        doc: h.app.doc(),
        snap: h.app.last_snap,
        ray: ferro_snap::Ray {
            origin: Point3::new(1000.0, 1000.0, 10_000.0),
            dir: -ferro_core::UnitVec3::Z,
        },
        selection: &sel,
        level: None,
        copy: false,
        near_first_px: None,
        material: None,
        editing: None,
        sub: &[],
        connector: None,
        frame: None,
    };
    match h.app.interaction.tool().typed_preview(&h.app.vcb, &ctx) {
        Some(ferro_core::AnyCommand::PushPullFace(c)) => {
            assert!(
                (c.distance.mm() - 500.0).abs() < 1e-9,
                "{}",
                c.distance.mm()
            )
        }
        other => panic!("{other:?}"),
    }
    assert!(
        h.app.interaction.tool().held(),
        "the preview leaves the drag held"
    );
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    assert!((h.top_z(bx) - 2500.0).abs() < 1e-6, "{}", h.top_z(bx));
    assert!(h.app.vcb.is_empty());
}

#[test]
#[ignore]
fn ux_document_unchanged_during_drag() {
    let mut h = Harness::new("ppghost");
    let (_, top) = push_pull_box(&mut h);
    let before = h.app.doc().clone();
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 600.0));
    h.press(a);
    h.drag_to(a, b, 8);
    assert!(h.app.interaction.tool().held() && h.app.interaction.tool().is_active());
    assert!(ferro_scene::same_doc(&before, h.app.doc()), "ghost only");
    let snapped = h.app.last_snap.map(|s| s.kind);
    h.release(b);
    assert!(
        !ferro_scene::same_doc(&before, h.app.doc()),
        "release commits; snap {snapped:?}, active {}, message {:?}",
        h.app.interaction.tool().is_active(),
        h.app.messages.last().map(|m| m.text.clone())
    );
}

#[test]
#[ignore]
fn ux_esc_while_held_commits_nothing() {
    let mut h = Harness::new("ppesc");
    let (_, top) = push_pull_box(&mut h);
    let before = h.app.doc().clone();
    let steps = h.app.session.undo_name().map(str::to_string);
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 600.0));
    h.press(a);
    h.drag_to(a, b, 6);
    h.type_text("400", 0.05);
    h.key(Key::Escape);
    h.release(b);
    assert!(ferro_scene::same_doc(&before, h.app.doc()));
    assert_eq!(h.app.session.undo_name().map(str::to_string), steps);
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::PushPull,
        "Esc cancels the push, not the tool"
    );
    assert!(!h.app.interaction.tool().is_active() && h.app.vcb.is_empty());
}

#[test]
#[ignore]
fn ux_drag_snaps_to_endpoint_of_another_element() {
    let mut h = Harness::new("ppsnap");
    let (bx, top) = push_pull_box(&mut h);
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 4000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 3000}),
    ));
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::PushPull);
    h.frames(2);
    let corner = Point3::new(4000.0, 0.0, 3000.0);
    let (a, b) = (h.screen(top), h.screen(corner));
    h.press(a);
    h.drag_to(a, b, 10);
    h.frames(2);
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    assert!(
        (h.top_z(bx) - 3000.0).abs() < 1e-6,
        "up to the corner: {}",
        h.top_z(bx)
    );
}

#[test]
#[ignore]
fn ux_push_pull_stays_active_and_double_click_repeats() {
    let mut h = Harness::new("pprepeat");
    let (bx, top) = push_pull_box(&mut h);
    h.click(h.screen(top));
    h.type_text("500", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::PushPull,
        "still Push/Pull"
    );
    // Past egui's double-click time, then a double-click on the -Y face.
    h.step_dt(1.0, vec![]);
    h.double_click(h.screen(Point3::new(1000.0, 0.0, 1000.0)));
    let b = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    assert!((b.min.y + 500.0).abs() < 1e-6, "repeated 500 mm: {b:?}");
    assert_eq!(h.app.interaction.tool().kind, ToolKind::PushPull);
}

#[test]
#[ignore]
fn ux_move_by_drag_commits_on_release() {
    let mut h = Harness::new("mvdrag");
    let bx = one_box(&mut h);
    h.app.set_tool(ToolKind::Move);
    h.frames(1);
    let before = h.app.doc().clone();
    let base = Point3::new(2000.0, 0.0, 0.0);
    let (a, b) = (h.screen(base), h.screen(Point3::new(5000.0, 0.0, 0.0)));
    h.press(a);
    h.drag_to(a, b, 10);
    h.frames(2);
    assert!(
        ferro_scene::same_doc(&before, h.app.doc()),
        "ghost only while held"
    );
    h.release(b);
    assert_eq!(h.app.session.undo_name(), Some("move_elements"));
    assert!(
        !h.app.interaction.tool().awaiting_confirm(),
        "the release commits"
    );
    let m = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    assert!((m.min.x - 3000.0).abs() < 1.0, "moved 3 m along X: {m:?}");
}

// ------------------------------------- sub-element editing (ADR 0030 §2)

impl Harness {
    /// A click at `p` with `mods` held.
    fn click_with(&mut self, mods: Modifiers, p: Pos2) {
        self.step(vec![Event::ModifiersChanged(mods), Event::PointerMoved(p)]);
        self.step(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: mods,
        }]);
        self.step(vec![Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: mods,
        }]);
        self.step(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        // Past egui's double-click time, so the next press is a new click.
        self.step_dt(1.0, vec![]);
    }

    fn hover(&mut self, p: Pos2) {
        self.step(vec![Event::PointerMoved(p)]);
        self.frames(1);
    }
}

/// The 2 m box of [`one_box`], in Form editing, nothing sub-selected.
fn editing_box(h: &mut Harness) -> ElementId {
    let bx = one_box(h);
    h.double_click(h.screen(Point3::new(1000.0, 1000.0, 2000.0)));
    assert_eq!(
        h.app.session.undo_name(),
        Some("create_box"),
        "a double-click on the selected Form's grip changes nothing"
    );
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(bx)));
    h.app.interaction.sub_selection_mut().clear();
    h.step_dt(1.0, vec![]);
    bx
}

#[test]
#[ignore]
fn ux_tab_cycles_face_edge_vertex() {
    use crate::tools::SubPick;
    let mut h = Harness::new("subtab");
    editing_box(&mut h);
    let p = h.screen(Point3::new(1300.0, 1350.0, 2000.0));
    h.hover(p);
    assert!(
        matches!(h.app.sub_under(h.app.last_snap), Some(SubPick::Face(_))),
        "{:?} {:?}",
        h.app.last_snap,
        h.app.sub_under(h.app.last_snap)
    );
    assert!(h.app.interaction.tool().prompt().starts_with("Face"));
    h.key(Key::Tab);
    assert!(matches!(
        h.app.sub_under(h.app.last_snap),
        Some(SubPick::Edge(_))
    ));
    assert!(
        h.app.interaction.tool().prompt().starts_with("Edge"),
        "{}",
        h.app.interaction.tool().prompt()
    );
    h.key(Key::Tab);
    assert!(h.app.interaction.tool().prompt().starts_with("Corner"));
    let Some(SubPick::Vertex(v)) = h.app.sub_under(h.app.last_snap) else {
        panic!("a corner")
    };
    h.click(p);
    assert_eq!(
        h.app.interaction.sub_selection(),
        [SubPick::Vertex(v)],
        "the click picks the Tab candidate"
    );
    h.key(Key::Tab);
    assert!(
        matches!(h.app.sub_under(h.app.last_snap), Some(SubPick::Face(_))),
        "and back"
    );
}

#[test]
#[ignore]
fn ux_ctrl_click_adds_sub_element() {
    let mut h = Harness::new("subctrl");
    editing_box(&mut h);
    let top = h.screen(Point3::new(1000.0, 1000.0, 2000.0));
    let front = h.screen(Point3::new(1000.0, 0.0, 1000.0));
    h.click_with(Modifiers::NONE, top);
    assert_eq!(h.app.interaction.sub_selection().len(), 1);
    h.click_with(Modifiers::CTRL, front);
    h.click_with(Modifiers::CTRL, front);
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        2,
        "Ctrl adds, once"
    );
    h.click_with(Modifiers::SHIFT, top);
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        1,
        "Shift toggles the top off"
    );
    h.click_with(Modifiers::CTRL | Modifiers::SHIFT, front);
    assert!(
        h.app.interaction.sub_selection().is_empty(),
        "Ctrl+Shift removes"
    );
    // Ctrl+A: every face and edge; a double-click: a face and its edges.
    h.key_with(Modifiers::COMMAND, Key::A);
    assert_eq!(h.app.interaction.sub_selection().len(), 18);
    h.click_with(Modifiers::NONE, top);
    h.double_click(top);
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        5,
        "the top and its four edges"
    );
}

#[test]
#[ignore]
fn ux_select_by_type_in_editing() {
    use crate::tools::SubPick;
    use crate::ui::registry::{invoke, ENTRIES};
    let run = |h: &mut Harness, id: &str| {
        let e = ENTRIES.iter().find(|e| e.id == id).expect("entry");
        invoke(&mut h.app, e);
        h.step_dt(1.0, vec![]);
    };
    let mut h = Harness::new("subkind");
    let corners = |h: &Harness| {
        h.app
            .interaction
            .sub_selection()
            .iter()
            .filter(|p| matches!(p, SubPick::Vertex(_)))
            .count()
    };
    // Outside editing the entries are disabled and change nothing.
    let e = ENTRIES
        .iter()
        .find(|e| e.id == "select_edges")
        .expect("entry");
    assert!(e.state(&h.app).enabled.is_err());
    editing_box(&mut h);
    assert!(e.state(&h.app).enabled.is_ok());
    run(&mut h, "select_edges");
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        12,
        "every edge of the box"
    );
    run(&mut h, "select_faces");
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        6,
        "the faces touching them: all six"
    );
    // The top picked: its four corners.
    let top = h.screen(Point3::new(1000.0, 1000.0, 2000.0));
    h.click(top);
    assert_eq!(h.app.interaction.sub_selection().len(), 1);
    run(&mut h, "select_corners");
    assert_eq!(
        (h.app.interaction.sub_selection().len(), corners(&h)),
        (4, 4)
    );
    // Its double-click pick (face + edges): Faces keeps only the face.
    h.double_click(top);
    run(&mut h, "select_faces");
    assert!(matches!(
        h.app.interaction.sub_selection()[..],
        [SubPick::Face(_)]
    ));
}

#[test]
#[ignore]
fn ux_arrow_locks_xyz() {
    use ferro_snap::{Axis, SnapKind};
    let mut h = Harness::new("subarrow");
    let bx = editing_box(&mut h);
    let top = Point3::new(1000.0, 1000.0, 2000.0);
    h.click(h.screen(top));
    h.app.set_tool(ToolKind::Move);
    h.step_dt(1.0, vec![]);
    h.click(h.screen(top));
    assert!(h.app.interaction.tool().is_active(), "base picked");
    let base = h.app.interaction.tool().anchor().expect("the base");
    for (k, a) in [
        (Key::ArrowRight, Axis::X),
        (Key::ArrowLeft, Axis::Y),
        (Key::ArrowUp, Axis::Z),
    ] {
        h.key(k);
        h.hover(h.screen(Point3::new(1600.0, 400.0, 2300.0)));
        assert_eq!(h.app.interaction.locks().axis, Some(a));
        let s = h.app.last_snap.expect("a snap");
        assert_eq!(s.kind, SnapKind::OnAxis(a));
        let d = s.point - base;
        let off: f64 = [d.x, d.y, d.z]
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != a as usize)
            .map(|(_, v)| v.abs())
            .sum();
        assert!(off < 1e-6, "{a:?}: {d:?}");
    }
    h.hover(h.screen(top + ferro_core::Vec3::Z * 2500.0));
    h.type_text("500", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(
        h.app.session.undo_name(),
        Some("move_geometry"),
        "{:?} active {} vcb {:?}",
        h.app.messages.last().map(|m| m.text.clone()),
        h.app.interaction.tool().is_active(),
        h.app.vcb
    );
    let b = h.app.doc().get(bx).and_then(|e| e.bounding_box()).unwrap();
    assert!((b.max.z - 2500.0).abs() < 1e-6, "{b:?}");
}

#[test]
#[ignore]
fn ux_move_edge_along_its_own_axis() {
    use crate::tools::SubPick;
    let mut h = Harness::new("subedge");
    editing_box(&mut h);
    let mid = Point3::new(1000.0, 0.0, 2000.0);
    h.hover(h.screen(mid));
    assert!(matches!(
        h.app.sub_under(h.app.last_snap),
        Some(SubPick::Edge(_))
    ));
    h.click(h.screen(mid));
    h.app.set_tool(ToolKind::Move);
    h.step_dt(1.0, vec![]);
    h.click(h.screen(mid));
    let base = h.app.interaction.tool().anchor().expect("the base");
    h.key(Key::ArrowDown);
    h.hover(h.screen(Point3::new(1700.0, -400.0, 2300.0)));
    let s = h.app.last_snap.expect("a snap");
    assert_eq!(s.kind, ferro_snap::SnapKind::Parallel, "locked to the edge");
    let d = s.point - base;
    assert!(
        d.y.abs() < 1e-6 && d.z.abs() < 1e-6 && d.x > 100.0,
        "along the edge: {d:?}"
    );
    let tctx = crate::tools::ToolCtx {
        doc: h.app.doc(),
        snap: h.app.last_snap,
        ray: ferro_snap::Ray {
            origin: Point3::new(0.0, 0.0, 10_000.0),
            dir: -ferro_core::UnitVec3::Z,
        },
        selection: h.app.interaction.selection(),
        level: None,
        copy: false,
        near_first_px: None,
        material: None,
        editing: h.app.editing_form(),
        sub: h.app.interaction.sub_selection(),
        connector: None,
        frame: None,
    };
    let Some(AnyCommand::MoveGeometry(m)) = h.app.interaction.tool().preview(&tctx) else {
        panic!("a move_geometry ghost")
    };
    assert!(
        m.vector.y.abs() < 1e-6 && m.vector.z.abs() < 1e-6,
        "{:?}",
        m.vector
    );
}

#[test]
#[ignore]
fn ux_double_click_wall_enters_element_editing() {
    use crate::tools::SubPick;
    let mut h = Harness::new("subwall");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let face = Point3::new(wb.min.x + 1800.0, wb.min.y, (wb.min.z + wb.max.z) * 0.5);
    h.double_click(h.screen(face));
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Element(w)),
        "not Type editing"
    );
    h.step_dt(1.0, vec![]);
    h.click(h.screen(face));
    assert!(
        matches!(h.app.interaction.sub_selection(), [SubPick::Face(_)]),
        "{:?}",
        h.app.interaction.sub_selection()
    );
    // Move the face 100 mm out: the first Move click converts the wall.
    h.app.set_tool(ToolKind::Move);
    h.step_dt(1.0, vec![]);
    h.click(h.screen(face));
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Form(w)),
        "converted by the Move"
    );
    assert!(h.app.interaction.tool().is_active());
    h.key(Key::ArrowLeft);
    h.hover(h.screen(face - ferro_core::Vec3::Y * 800.0));
    h.type_text("100", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("move_geometry"));
    let after = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    assert!((after.min.y - (wb.min.y - 100.0)).abs() < 1e-6, "{after:?}");
}

#[test]
#[ignore]
fn ux_edit_type_button_enters_type_editing() {
    let mut h = Harness::new("edittype");
    super::drawn::enable(&h.ctx);
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let face = Point3::new(wb.min.x + 1800.0, wb.min.y, (wb.min.z + wb.max.z) * 0.5);
    h.double_click(h.screen(face));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(w)));
    h.frames(2);
    let r = super::drawn::rect_of(&h.ctx, "edit:type").expect("Edit Type on the banner");
    h.step_dt(1.0, vec![]);
    h.click(r.center());
    h.frames(1);
    assert!(
        matches!(h.app.interaction.editing(), Some(EditState::Type { .. })),
        "{:?}",
        h.app.interaction.editing()
    );
}

/// Element editing of a wall: Tab to a top corner, click picks the corner,
/// the first Move click converts the wall and stretches that corner.
#[test]
#[ignore]
fn ux_wall_corner_by_tab_then_move() {
    use crate::tools::SubPick;
    let mut h = Harness::new("subwallcorner");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [5000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let face = Point3::new(2500.0, wb.min.y, wb.max.z * 0.5);
    h.double_click(h.screen(face));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(w)));
    h.step_dt(1.0, vec![]);
    let near = h.screen(Point3::new(4850.0, wb.min.y, wb.max.z - 150.0));
    h.hover(near);
    let c0 = h.app.sub_under(h.app.last_snap);
    h.key(Key::Tab);
    h.key(Key::Tab);
    let c2 = h.app.sub_under(h.app.last_snap);
    assert!(
        matches!(c2, Some(SubPick::Vertex(_))),
        "{c0:?} → {c2:?}, snap {:?}",
        h.app.last_snap
    );
    h.click(near);
    assert_eq!(
        h.app.interaction.sub_selection(),
        [c2.unwrap()],
        "the click picks the corner"
    );
    h.app.set_tool(ToolKind::Move);
    h.step_dt(1.0, vec![]);
    h.click(near);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(w)));
    assert_eq!(
        h.app.interaction.sub_selection().len(),
        1,
        "kept through the conversion"
    );
    let tctx_sub = h.app.interaction.sub_selection().to_vec();
    assert!(matches!(tctx_sub[0], SubPick::Vertex(_)));
}

/// Element editing of a wall, Move with nothing sub-selected: the wall
/// moves as a wall (no conversion), one `move_elements` step.
#[test]
#[ignore]
fn ux_element_editing_move_without_sub_selection_keeps_the_wall() {
    let mut h = Harness::new("subwallmove");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [5000, 0, 0]}),
    ));
    let w = selected(&h, |e| e.as_wall().is_some());
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let wb = h.app.doc().get(w).and_then(|e| e.bounding_box()).unwrap();
    let face = Point3::new(2500.0, wb.min.y, wb.max.z * 0.5);
    h.double_click(h.screen(face));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(w)));
    assert!(h.app.interaction.sub_selection().is_empty());
    h.app.set_tool(ToolKind::Move);
    h.step_dt(1.0, vec![]);
    h.click(h.screen(face));
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Element(w)),
        "not converted"
    );
    h.key(Key::ArrowRight);
    h.hover(h.screen(face + ferro_core::Vec3::X * 2000.0));
    h.type_text("1000", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert!(
        h.app.doc().get(w).is_some_and(|e| e.as_wall().is_some()),
        "still a wall"
    );
    assert_eq!(h.app.session.undo_name(), Some("move_elements"));
}

/// Freehand follows the cursor (no axis steps) and closes into a face.
#[test]
#[ignore]
fn ux_freehand_follows_the_cursor_and_closes_a_face() {
    let mut h = Harness::new("freehand");
    h.app.set_tool(ToolKind::Freehand);
    h.frames(2);
    let rect = h.app.viewport_rect.expect("viewport");
    let c = rect.center() + Vec2::new(0.0, 150.0);
    h.click(c + Vec2::new(80.0, 0.0));
    for a in (20..260).step_by(20) {
        let t = (a as f32).to_radians();
        h.step(vec![Event::PointerMoved(
            c + Vec2::new(80.0 * t.cos(), 45.0 * t.sin()),
        )]);
        h.frames(2);
    }
    h.step_dt(1.0, vec![]);
    h.click(c + Vec2::new(15.0, -44.0));
    assert_eq!(
        h.app.session.undo_name(),
        Some("Freehand"),
        "{:?}",
        h.app.messages.last().map(|m| m.text.clone())
    );
    assert_eq!(
        h.app.interaction.tool().kind,
        ToolKind::Freehand,
        "stays active"
    );
}

impl Harness {
    /// One frame with `mods` held and `events`.
    fn step_mods(&mut self, mods: Modifiers, events: Vec<Event>) {
        self.time += 0.05;
        let mut all = vec![Event::ModifiersChanged(mods)];
        all.extend(events);
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
            time: Some(self.time),
            events: all,
            ..Default::default()
        };
        let (app, frame) = (&mut self.app, &mut self.frame);
        let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
        out.textures_delta.clear();
    }

    /// A click at `p` with `mods` held.
    fn click_mods(&mut self, mods: Modifiers, p: Pos2) {
        self.step_mods(mods, vec![Event::PointerMoved(p)]);
        self.step_mods(mods, vec![button(p, true)]);
        self.step_mods(mods, vec![button(p, false)]);
    }
}

/// ADR 0012 §3 rule 2: Shift held on a face freezes its plane. The
/// Rectangle is then drawn off the face, in the air on that plane (a new
/// shape, not an imprint); Shift released, the plane is forgotten.
#[test]
#[ignore]
fn ux_shift_on_a_face_freezes_its_plane_for_rectangle() {
    let mut h = Harness::new("shiftface");
    let bx = one_box(&mut h);
    h.app.interaction.selection_mut().clear();
    h.app.set_tool(ToolKind::Rectangle);
    h.frames(2);
    let face = h.screen(Point3::new(1000.0, 0.0, 1000.0));
    h.step_mods(Modifiers::SHIFT, vec![Event::PointerMoved(face)]);
    h.step_mods(Modifiers::SHIFT, vec![]);
    let frozen = h
        .app
        .interaction
        .tool()
        .shift_face()
        .copied()
        .expect("the front face plane");
    assert!(frozen.n.as_vec().dot(-ferro_core::Vec3::Y) > 0.999);
    let (a, b) = (
        h.screen(Point3::new(3500.0, 0.0, 500.0)),
        h.screen(Point3::new(4500.0, 0.0, 1500.0)),
    );
    h.click_mods(Modifiers::SHIFT, a);
    h.click_mods(Modifiers::SHIFT, b);
    h.step_mods(Modifiers::NONE, vec![]);
    assert!(
        h.app.interaction.tool().shift_face().is_none(),
        "released with Shift"
    );
    assert_eq!(h.app.session.undo_name(), Some("Rectangle"));
    let rect = h
        .app
        .doc()
        .elements()
        .find(|e| e.id != bx && e.as_form().is_some())
        .and_then(|e| e.bounding_box())
        .expect("a new shape");
    assert!(
        rect.min.y.abs() < 1.0 && rect.max.y.abs() < 1.0,
        "on the face plane: {rect:?}"
    );
    assert!((rect.max.x - rect.min.x - 1000.0).abs() < 50.0, "{rect:?}");
    assert!((rect.max.z - rect.min.z - 1000.0).abs() < 50.0, "{rect:?}");
}

/// ADR 0012 §5: a value typed right after a commit amends it as one step
/// (Push/Pull distance, Rectangle size); once another step follows, or
/// after an undo, a typed value no longer amends.
#[test]
#[ignore]
fn ux_value_typed_after_a_commit_amends_it() {
    let mut h = Harness::new("amend");
    let (bx, top) = push_pull_box(&mut h);
    let (a, b) = (h.screen(top), h.screen(top + ferro_core::Vec3::Z * 300.0));
    h.click(a);
    h.click(b);
    assert_eq!(h.app.session.undo_name(), Some("push_pull_face"));
    let depth = h.app.session.undo_depth();
    assert!(!h.app.interaction.tool().is_active());
    h.type_text("500", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert!(
        (h.top_z(bx) - 2500.0).abs() < 1e-6,
        "amended: {}",
        h.top_z(bx)
    );
    assert_eq!(h.app.session.undo_depth(), depth, "one step");
    // Again: the amend amends.
    h.type_text("800", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert!((h.top_z(bx) - 2800.0).abs() < 1e-6, "{}", h.top_z(bx));
    assert_eq!(h.app.session.undo_depth(), depth);
    h.app.undo();
    assert!((h.top_z(bx) - 2000.0).abs() < 1e-6, "one undo removes it");
    // After an undo there is nothing to amend.
    h.type_text("400", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert!((h.top_z(bx) - 2000.0).abs() < 1e-6);

    // Rectangle: two clicks on the ground, then 3000,2000.
    h.app.set_tool(ToolKind::Rectangle);
    h.frames(1);
    let g = |x: f64, y: f64| h.screen(Point3::new(x, y, 0.0));
    let (p, q) = (g(4000.0, -3000.0), g(5000.0, -2000.0));
    h.click(p);
    h.click(q);
    let depth = h.app.session.undo_depth();
    let shape = |h: &Harness| {
        h.app
            .doc()
            .elements()
            .filter(|e| e.id != bx && e.as_form().is_some())
            .filter_map(|e| e.bounding_box())
            .last()
            .expect("the rectangle")
    };
    h.type_text("3000,2000", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    let r = shape(&h);
    assert_eq!(h.app.session.undo_depth(), depth, "one step");
    let (w, d) = (r.max.x - r.min.x, r.max.y - r.min.y);
    assert!(
        (w - 3000.0).abs() < 1e-6 && (d - 2000.0).abs() < 1e-6,
        "{w} x {d}"
    );
    // Another step in between: no amend.
    assert!(h.run("set_project_name", json!({"name": "Amend"})));
    let depth = h.app.session.undo_depth();
    h.type_text("1000,1000", 0.1);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_depth(), depth);
    let r2 = shape(&h);
    assert!((r2.max.x - r2.min.x - 3000.0).abs() < 1e-6, "unchanged");
}

#[test]
#[ignore]
fn ux_outer_shell_unites_two_forms_by_clicks() {
    let mut h = Harness::new("outer-shell");
    let mut forms = Vec::new();
    for x in [0, 1500] {
        assert!(h.run(
            "create_box",
            json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 1000}),
        ));
        forms.push(
            *h.app
                .interaction
                .selection()
                .iter()
                .next()
                .expect("the box"),
        );
    }
    h.app.interaction.selection_mut().clear();
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    let n = h.app.doc().elements().count();
    let depth = h.app.session.undo_depth();

    h.app.set_tool(ToolKind::OuterShell);
    h.frames(1);
    h.click(h.screen(Point3::new(300.0, 1000.0, 1000.0)));
    assert!(h.app.interaction.tool().is_active(), "the target is picked");
    h.click(h.screen(Point3::new(3200.0, 1000.0, 1000.0)));
    h.frames(1);
    let doc = h.app.doc();
    assert_eq!(doc.elements().count(), n - 1, "the other Form is deleted");
    assert!(doc.get(forms[1]).is_none());
    let g = doc
        .get(forms[0])
        .and_then(|e| e.geometry())
        .expect("the shell");
    let v = g.volume();
    assert!((v - 3500.0 * 2000.0 * 1000.0).abs() < 1.0, "{v}");
    assert_eq!(h.app.session.undo_depth(), depth + 1, "one undo step");
    assert_eq!(h.app.session.undo_name(), Some("outer_shell"));
}

#[test]
#[ignore]
fn ux_trim_keeps_the_cutter_and_split_makes_three_forms() {
    let boxes = |h: &mut Harness| -> Vec<ElementId> {
        let mut forms = Vec::new();
        for x in [0, 1500] {
            assert!(h.run(
                "create_box",
                json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 1000}),
            ));
            forms.push(
                *h.app
                    .interaction
                    .selection()
                    .iter()
                    .next()
                    .expect("the box"),
            );
        }
        h.app.interaction.selection_mut().clear();
        let bounds = crate::scene::doc_bounds(h.app.doc());
        h.app.camera.zoom_extents(bounds);
        h.frames(2);
        forms
    };
    let vol = |h: &Harness, e: ElementId| {
        h.app
            .doc()
            .get(e)
            .and_then(|x| x.geometry())
            .map_or(0.0, |g| g.volume())
    };
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    let (left, right) = (
        Point3::new(300.0, 1000.0, 1000.0),
        Point3::new(3200.0, 1000.0, 1000.0),
    );

    // Trim: the left box loses the overlap; the right box (the cutter) stays whole.
    let mut h = Harness::new("trim");
    let f = boxes(&mut h);
    let n = h.app.doc().elements().count();
    h.app.set_tool(ToolKind::Trim);
    h.frames(1);
    h.click(h.screen(left));
    h.click(h.screen(right));
    h.frames(1);
    assert_eq!(h.app.doc().elements().count(), n, "the cutter is kept");
    assert!(
        near(vol(&h, f[0]), 1500.0 * 2000.0 * 1000.0),
        "{}",
        vol(&h, f[0])
    );
    assert!(near(vol(&h, f[1]), 2000.0 * 2000.0 * 1000.0));
    assert_eq!(
        h.app.session.undo_name(),
        Some("Trim"),
        "the step is named for the tool"
    );
    drop(h);

    // Split: both boxes lose the overlap and a new Form holds it.
    let mut h = Harness::new("split");
    let f = boxes(&mut h);
    let n = h.app.doc().elements().count();
    let depth = h.app.session.undo_depth();
    h.app.set_tool(ToolKind::Split);
    h.frames(1);
    h.click(h.screen(left));
    h.click(h.screen(right));
    h.frames(1);
    assert_eq!(
        h.app.doc().elements().count(),
        n + 1,
        "the overlap is a new Form"
    );
    assert!(near(vol(&h, f[0]), 1500.0 * 2000.0 * 1000.0));
    assert!(near(vol(&h, f[1]), 1500.0 * 2000.0 * 1000.0));
    let overlap = h
        .app
        .doc()
        .elements()
        .filter(|e| e.as_form().is_some() && !f.contains(&e.id))
        .map(|e| e.id)
        .next()
        .expect("the overlap");
    assert!(near(vol(&h, overlap), 500.0 * 2000.0 * 1000.0));
    assert_eq!(h.app.session.undo_depth(), depth + 1, "one step");
}

#[test]
#[ignore]
fn ux_one_esc_after_a_commit_ends_the_tool_and_its_button_restarts_it() {
    use super::registry::{invoke, ENTRIES};
    let mut h = Harness::new("esc-ends-tool");
    let entry = |id: &str| ENTRIES.iter().find(|e| e.id == id).expect("entry");
    let r = h.app.viewport_rect.expect("viewport");
    for (i, (id, kind)) in [
        ("rectangle", ToolKind::Rectangle),
        ("circle", ToolKind::Circle),
    ]
    .into_iter()
    .enumerate()
    {
        let dx = -300.0 + 300.0 * i as f32;
        let (a, b) = (
            r.center() + Vec2::new(dx, 100.0),
            r.center() + Vec2::new(dx + 40.0, 130.0),
        );
        invoke(&mut h.app, entry(id));
        assert_eq!(
            h.app.interaction.tool().kind,
            kind,
            "{id}: the button starts it"
        );
        let n = h.app.doc().elements().count();
        h.click(a);
        h.step(vec![Event::PointerMoved(b)]);
        h.click(b);
        h.frames(2);
        assert_eq!(h.app.doc().elements().count(), n + 1, "{id}: committed");
        assert_eq!(h.app.interaction.tool().kind, kind, "{id}: stays active");

        // A click on its own button while it runs restarts it, never ends it.
        h.click(a);
        assert!(
            h.app.interaction.tool().is_active(),
            "{id}: first pick down"
        );
        invoke(&mut h.app, entry(id));
        assert_eq!(h.app.interaction.tool().kind, kind, "{id}: not toggled off");
        assert!(
            !h.app.interaction.tool().is_active(),
            "{id}: back at the first pick"
        );

        // One Esc returns to Select with nothing selected, so the button
        // starts the tool again at once.
        h.key(Key::Escape);
        assert_eq!(
            h.app.interaction.tool().kind,
            ToolKind::Select,
            "{id}: one Esc ends it"
        );
        assert!(h.app.interaction.selection().is_empty(), "{id}");
        assert!(entry(id).state(&h.app).enabled.is_ok(), "{id}: enabled");
        invoke(&mut h.app, entry(id));
        assert_eq!(
            h.app.interaction.tool().kind,
            kind,
            "{id}: starts after one Esc"
        );
        h.key(Key::Escape);
    }
}

/// Two Basic Door instances in a wall; returns (family, a, b).
fn two_doors(h: &mut Harness) -> (ElementId, ElementId, ElementId) {
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [8000, 0, 0], "height": 3000}),
    ));
    let wall = *h
        .app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the wall");
    let pkg =
        serde_json::to_value(ferro_core::model::family::basic_door().expect("door")).expect("json");
    assert!(h.run("load_family", json!({ "family": pkg })));
    let doc = h.app.doc();
    let ty = doc
        .elements()
        .find(|e| matches!(e.body, ferro_core::model::ElementBody::FamilyType(_)))
        .map(|e| e.id)
        .expect("a door type");
    for x in [2000, 5000] {
        assert!(h.run(
            "place_family_instance",
            json!({"type": ty, "point": [x, 0, 0], "host": {"element": wall}}),
        ));
    }
    let doc = h.app.doc();
    let ids: Vec<ElementId> = doc
        .elements()
        .filter(|e| e.as_family_instance().is_some())
        .map(|e| e.id)
        .collect();
    assert_eq!(ids.len(), 2);
    let family = ferro_core::model::family_type::family_of(doc, doc.get(ids[0]).expect("a"))
        .expect("its family");
    h.app.interaction.selection_mut().clear();
    h.frames(2);
    (family, ids[0], ids[1])
}

fn direct(h: &Harness, family: ElementId) -> bool {
    h.app
        .doc()
        .get(family)
        .and_then(|f| f.as_family())
        .is_some_and(|f| f.family.is_direct())
}

#[test]
#[ignore]
fn ux_family_edit_warns_once_then_edits() {
    use super::type_edit::{finish, on_double_click};
    let mut h = Harness::new("family-edit");
    let (family, a, b) = two_doors(&mut h);

    // A parametric family warns first, with the count; nothing changes yet.
    let depth = h.app.session.undo_depth();
    on_double_click(&mut h.app, a);
    let w = h.app.family_warning().cloned().expect("the warning");
    assert_eq!((w.instance, w.family, w.count), (a, family, 2));
    assert_eq!(w.count_text(), "2 instances of Basic Door will change");
    assert_eq!(h.app.interaction.editing(), None);
    assert_eq!(h.app.session.undo_depth(), depth);
    // While it is up, another double-click does not replace it.
    on_double_click(&mut h.app, b);
    assert_eq!(h.app.family_warning().map(|w| w.instance), Some(a));

    // Continue: the family is Direct and the instance is edited; Esc
    // cancels the edit and the conversion with it.
    h.app.answer_family_warning(true);
    h.frames(1);
    assert!(h.app.family_warning().is_none() && direct(&h, family));
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(a)));
    assert_eq!(h.app.edit_steps(), 1, "the conversion is part of the edit");
    h.key(Key::Escape);
    assert_eq!(h.app.interaction.editing(), None);
    assert!(!direct(&h, family), "Esc undid the conversion");

    // Warned again (nothing was converted), Enter continues, Finish keeps it.
    on_double_click(&mut h.app, a);
    assert!(h.app.family_warning().is_some());
    h.key(Key::Enter);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(a)));
    finish(&mut h.app);
    assert!(h.app.interaction.editing().is_none() && direct(&h, family));

    // Once per family: a Direct family's other instance edits without asking.
    on_double_click(&mut h.app, b);
    assert!(h.app.family_warning().is_none());
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(b)));
    assert!(h.app.sub_editing() == Some(b), "faces and edges pick");
}

/// The banner's *Edit freely* on a family instance warns like a double-click
/// and, once the family is Direct, edits it as an element (never Form).
#[test]
#[ignore]
fn ux_edit_freely_on_a_family_instance_edits_the_element() {
    use super::type_edit::{edit_freely, finish};
    let mut h = Harness::new("family-edit-freely");
    let (family, a, b) = two_doors(&mut h);
    edit_freely(&mut h.app, a);
    assert!(
        h.app.family_warning().is_some(),
        "a parametric family warns"
    );
    assert_eq!(h.app.interaction.editing(), None);
    h.app.answer_family_warning(true);
    finish(&mut h.app);
    assert!(direct(&h, family));
    edit_freely(&mut h.app, b);
    assert!(h.app.family_warning().is_none());
    assert_eq!(h.app.interaction.editing(), Some(EditState::Element(b)));
}

#[test]
#[ignore]
fn ux_cancel_on_warning_changes_nothing() {
    use super::type_edit::on_double_click;
    let mut h = Harness::new("family-cancel");
    let (family, a, _) = two_doors(&mut h);
    *h.app.interaction.selection_mut() = std::iter::once(a).collect();
    let before = h.app.doc().clone();
    let depth = h.app.session.undo_depth();

    on_double_click(&mut h.app, a);
    assert!(h.app.family_warning().is_some());
    // Esc cancels the warning only: the selection stays.
    h.key(Key::Escape);
    assert!(h.app.family_warning().is_none());
    assert_eq!(h.app.interaction.editing(), None);
    assert!(
        h.app.interaction.selection().contains(&a),
        "one Esc, not two"
    );
    assert_eq!(h.app.doc(), &before);
    assert_eq!(h.app.session.undo_depth(), depth);
    assert!(!direct(&h, family));

    // The Cancel button does the same.
    on_double_click(&mut h.app, a);
    h.app.answer_family_warning(false);
    assert!(h.app.family_warning().is_none() && h.app.interaction.editing().is_none());
    assert_eq!(h.app.doc(), &before);
}

#[test]
#[ignore]
fn ux_rotate_and_scale_a_picked_face_in_editing() {
    use crate::tools::SubPick;
    let mut h = Harness::new("sub-rotate");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let e = *h
        .app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the box");
    let bounds = crate::scene::doc_bounds(h.app.doc());
    h.app.camera.zoom_extents(bounds);
    h.frames(2);
    super::type_edit::on_double_click(&mut h.app, e);
    let body = h
        .app
        .doc()
        .get(e)
        .and_then(|x| x.geometry())
        .expect("box")
        .clone();
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top");
    let volume = |h: &Harness| {
        h.app
            .doc()
            .get(e)
            .and_then(|x| x.geometry())
            .expect("box")
            .volume()
    };
    let pick_top = |h: &mut Harness| {
        *h.app.interaction.sub_selection_mut() = vec![SubPick::Face(top)];
    };
    let centre = Point3::new(1000.0, 1000.0, 2000.0);
    let edge = Point3::new(1900.0, 1000.0, 2000.0);

    // Rotate the top 30° about its centre: a ghost first, then the typed
    // value commits one rotate_geometry step and the sides fold.
    pick_top(&mut h);
    h.app.set_tool(ToolKind::Rotate);
    h.frames(1);
    h.click(h.screen(centre));
    h.click(h.screen(edge));
    h.step(vec![Event::PointerMoved(
        h.screen(Point3::new(1500.0, 1700.0, 2000.0)),
    )]);
    h.frames(1);
    assert!(
        matches!(
            h.app.preview_memo.as_ref().map(|m| &m.1),
            Some(ferro_core::AnyCommand::RotateGeometry(_))
        ),
        "the ghost previews rotate_geometry"
    );
    let depth = h.app.session.undo_depth();
    h.type_text("30", 0.05);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_depth(), depth + 1, "one step");
    assert_eq!(h.app.session.undo_name(), Some("rotate_geometry"));
    assert!(
        (volume(&h) - 8.0e9).abs() > 1.0,
        "the twisted top changed the solid"
    );
    assert_eq!(
        h.app.interaction.editing(),
        Some(EditState::Form(e)),
        "still editing"
    );

    // A fold that would cross itself fails, says why, and changes nothing.
    h.app.session.undo();
    h.app.refresh_view();
    let before = h.app.doc().clone();
    // A top corner turned 180° about the top's centre lands on the opposite
    // corner: the folded sides would cross.
    let corner = body
        .vertices()
        .find(|(_, p)| p.z > 1999.0 && p.x < 1.0 && p.y < 1.0)
        .map(|(v, _)| v)
        .expect("a top corner");
    *h.app.interaction.sub_selection_mut() = vec![SubPick::Vertex(corner)];
    h.app.set_tool(ToolKind::Rotate);
    h.click(h.screen(centre));
    h.click(h.screen(edge));
    h.type_text("180", 0.05);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.doc(), &before, "nothing changed");
    assert!(
        h.app
            .status
            .as_ref()
            .is_some_and(|s| s.error && s.text.contains("cross itself")),
        "the failure is shown: {:?}",
        h.app.status.as_ref().map(|s| &s.text)
    );

    // Scale the top by 0.5 about its centre: a frustum.
    h.key(Key::Escape);
    pick_top(&mut h);
    h.app.set_tool(ToolKind::Scale);
    h.click(h.screen(centre));
    h.click(h.screen(edge));
    h.type_text("0.5", 0.05);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("scale_geometry"));
    let frustum = 2000.0 * (4.0e6 + 1.0e6 + 2.0e6) / 3.0;
    assert!((volume(&h) - frustum).abs() < 1.0, "{}", volume(&h));
}

/// Parallel Pipes `*3` then a typed `300` gives three copies in one step;
/// Connect Into from a run's open end into a riser's top gives one
/// `create_pipe` with `start` and `end` (ADR 0019 §12 methods 4 and 6).
#[test]
#[ignore]
fn ux_parallel_pipes_and_connect_into() {
    use ferro_core::model::{Category, ElementBody};
    let mut h = Harness::new("mepm");
    let pipes = |app: &FerroApp| {
        app.doc()
            .elements()
            .filter(|e| {
                e.category == Category::PipeCurves && matches!(e.body, ElementBody::MepCurve(_))
            })
            .count()
    };
    assert!(h.run(
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [4000.0, 0.0, 2700.0], [4000.0, 3000.0, 2700.0]],
            "size": {"diameter": 100.0}}),
    ));
    assert!(h.run(
        "create_pipe",
        json!({"points": [[-2000.0, -2000.0, 0.0], [-2000.0, -2000.0, 1000.0]], "size": {"diameter": 100.0}}),
    ));
    h.app.interaction.selection_mut().clear();
    h.app.camera.zoom_extents(Some(ferro_core::BoundingBox3 {
        min: Point3::new(-3000.0, -3000.0, 0.0),
        max: Point3::new(5000.0, 4000.0, 2700.0),
    }));
    h.frames(2);
    assert_eq!(pipes(&h.app), 3);

    h.app.set_tool(ToolKind::Pipe);
    h.frames(1);
    for _ in 0..6 {
        h.key(Key::Tab);
    }
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("pipe.parallel"),
        "Tab order"
    );
    h.type_text("*3", 0.0);
    h.key(Key::Enter);
    let journal = h.app.session.journal().len();
    h.click(h.screen(Point3::new(1500.0, 0.0, 2750.0)));
    assert_eq!(
        h.app.interaction.tool().picks().len(),
        1,
        "the run is picked"
    );
    h.hover(h.screen(Point3::new(1500.0, 1500.0, 2700.0)));
    h.type_text("300", 0.0);
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(pipes(&h.app), 3 + 3 * 2, "three L copies");
    assert_eq!(h.app.session.journal().len(), journal + 1, "one undo step");

    h.app.set_tool(ToolKind::Pipe);
    h.frames(1);
    // The tool keeps its last method; Tab cycles on to Connect into.
    for _ in 0..7 {
        if h.app.interaction.tool().method().map(|m| m.key) == Some("pipe.to_connector") {
            break;
        }
        h.key(Key::Tab);
    }
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("pipe.to_connector")
    );
    let journal = h.app.session.journal().len();
    h.click(h.screen(Point3::new(0.0, 0.0, 2700.0)));
    assert!(
        h.app.interaction.tool().picks()[0].connector.is_some(),
        "the run's open start"
    );
    h.click(h.screen(Point3::new(-2000.0, -2000.0, 1000.0)));
    h.frames(1);
    assert_eq!(
        h.app.session.undo_name(),
        Some("create_pipe"),
        "{}",
        h.app.status.as_ref().map_or("", |s| s.text.as_str())
    );
    assert_eq!(h.app.session.journal().len(), journal + 1);
    let j = h
        .app
        .session
        .journal()
        .last()
        .map(|e| serde_json::to_value(e).unwrap_or_default());
    let text = j.map(|v| v.to_string()).unwrap_or_default();
    assert!(
        text.contains("\"start\"") && text.contains("\"end\""),
        "{text}"
    );
}

/// A selected pipe shows end grips and a `+` on its open end (ADR 0019
/// §12.4): dragging the open start moves it (`set_pipe`, the elbow stays);
/// clicking the `+` starts Pipe on From connector there.
#[test]
#[ignore]
fn ux_pipe_end_grip_and_plus_glyph() {
    let mut h = Harness::new("mepgrip");
    assert!(h.run(
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [4000.0, 0.0, 2700.0], [4000.0, 3000.0, 2700.0]],
            "size": {"diameter": 100.0}}),
    ));
    let first = h
        .app
        .doc()
        .elements()
        .find(|e| {
            crate::tools::mep::curve_ends(h.app.doc(), e.id)
                .is_some_and(|(a, _)| a.distance_to(Point3::new(0.0, 0.0, 2700.0)) < 1.0)
        })
        .map(|e| e.id)
        .expect("the first pipe");
    *h.app.interaction.selection_mut() = std::iter::once(first).collect();
    h.app.camera.zoom_extents(Some(ferro_core::BoundingBox3 {
        min: Point3::new(-3000.0, -2000.0, 0.0),
        max: Point3::new(5000.0, 4000.0, 2700.0),
    }));
    h.frames(3);
    let (a, b) = (
        h.screen(Point3::new(0.0, 0.0, 2700.0)),
        h.screen(Point3::new(-1000.0, 0.0, 2700.0)),
    );
    h.press(a);
    h.drag_to(a, b, 10);
    h.release(b);
    h.frames(2);
    assert_eq!(h.app.session.undo_name(), Some("set_pipe"));
    let (start, _) = crate::tools::mep::curve_ends(h.app.doc(), first).expect("ends");
    assert!(
        start.distance_to(Point3::new(-1000.0, 0.0, 2700.0)) < 50.0,
        "{start:?}"
    );
    assert!(
        (start.z - 2700.0).abs() <= ferro_core::math::tol::VERTEX_TOL,
        "the height is kept"
    );
    // The + sits 24 points beyond the open start; a click draws on from it.
    h.frames(2);
    let (s0, s1) = (h.screen(start), h.screen(Point3::new(4000.0, 0.0, 2700.0)));
    h.click(s0 + (s0 - s1).normalized() * 24.0);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Pipe);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some("pipe.from_connector")
    );
    assert_eq!(h.app.interaction.tool().picks().len(), 1);
    assert_eq!(h.app.interaction.tool().picks()[0].connector, Some(0));
    h.click(h.screen(Point3::new(-1000.0, -1500.0, 2700.0)));
    h.key(Key::Enter);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_pipe"));
    // From connector: the new pipe joins the first pipe's open start.
    assert!(
        !ferro_core::model::mep::resolve::connected_to(h.app.doc(), first, 0).is_empty(),
        "the first pipe's start connects to the new run"
    );
    assert!(crate::tools::mep::open_ends(h.app.doc(), first).is_empty());
}

/// A riser's top grip drags along the riser: a drag up the screen makes it
/// longer and it stays plumb (ADR 0019 §12.4).
#[test]
#[ignore]
fn ux_riser_end_grip_moves_along_the_riser() {
    let mut h = Harness::new("risergrip");
    assert!(h.run(
        "create_pipe",
        json!({"points": [[0.0, 0.0, 0.0], [0.0, 0.0, 2000.0]], "size": {"diameter": 100.0}}),
    ));
    let riser = *h
        .app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the riser");
    h.app.camera.zoom_extents(Some(ferro_core::BoundingBox3 {
        min: Point3::new(-2000.0, -2000.0, 0.0),
        max: Point3::new(2000.0, 2000.0, 4000.0),
    }));
    h.frames(3);
    let (a, b) = (
        h.screen(Point3::new(0.0, 0.0, 2000.0)),
        h.screen(Point3::new(0.0, 0.0, 3000.0)),
    );
    h.press(a);
    h.drag_to(a, b, 10);
    h.release(b);
    h.frames(2);
    assert_eq!(h.app.session.undo_name(), Some("set_pipe"));
    let (foot, top) = crate::tools::mep::curve_ends(h.app.doc(), riser).expect("ends");
    let tol = ferro_core::math::tol::VERTEX_TOL;
    assert!(
        (top.x - foot.x).abs() <= tol && (top.y - foot.y).abs() <= tol,
        "plumb: {top:?}"
    );
    assert!((top.z - 3000.0).abs() < 50.0, "longer: {top:?}");
}

/// Library panel click (ADR 0013 §12): the first click loads the family
/// (one step) and arms the Component tool with its type, placing nothing
/// yet; a later click reuses the project's family without loading again,
/// and a type chip arms that type.
#[test]
#[ignore]
fn ux_library_click_loads_then_places() {
    use crate::tools::ToolKind;
    let mut h = Harness::new("libplace");
    let id = "standard/doors/basic_door";
    let instances = |h: &Harness| {
        h.app
            .doc()
            .elements()
            .filter(|e| e.as_family_instance().is_some())
            .count()
    };
    let families = |h: &Harness| {
        h.app
            .doc()
            .elements()
            .filter(|e| e.as_family().is_some())
            .count()
    };
    h.app.place_from_library(id, None);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("load_family"));
    assert_eq!(h.app.interaction.tool().kind, ToolKind::FamilyPlace);
    let t = h
        .app
        .interaction
        .tool()
        .opts
        .family_type
        .expect("armed with a type");
    assert!(h
        .app
        .doc()
        .get(t)
        .is_some_and(|e| e.as_family_type().is_some()));
    assert_eq!(instances(&h), 0, "arming places nothing");
    h.app.set_tool(ToolKind::Select);
    let before = families(&h);
    h.app.place_from_library(id, None);
    h.frames(1);
    assert_eq!(families(&h), before, "the project's family is reused");
    assert_eq!(
        h.app.session.undo_name(),
        Some("load_family"),
        "no new step"
    );
    assert_eq!(h.app.interaction.tool().kind, ToolKind::FamilyPlace);
    assert_eq!(h.app.interaction.tool().opts.family_type, Some(t));
}

/// Library *Update available* (ADR 0013 §12): a user-library Basic Door
/// with a higher `version` overrides the bundled one; with the bundled
/// version in the project the row shows the badge, arming the Component
/// tool never reloads,
/// and only the badge's reload brings the library version in.
#[test]
#[ignore]
fn ux_library_update_available_reloads_only_on_click() {
    let mut h = Harness::new("libupdate");
    let mut v: serde_json::Value =
        serde_json::from_str(ferro_core::model::family::BASIC_DOOR_FFA).expect("door ffa");
    let bundled = v["family"]["version"].as_u64().expect("version");
    v["family"]["version"] = json!(bundled + 1);
    let dir = h.home.join("families/standard/doors");
    std::fs::create_dir_all(&dir).expect("user library");
    std::fs::write(
        dir.join("basic_door.ffa"),
        serde_json::to_string_pretty(&v).expect("json"),
    )
    .expect("write");
    // Its own folders, not `FERRO_HOME`: parallel tests rewrite that variable.
    h.app.library.roots = Some(
        ferro_io::library_sources()
            .into_iter()
            .filter(|r| r.source != ferro_io::LibrarySource::User)
            .chain([ferro_io::LibraryRoot {
                path: h.home.join("families"),
                source: ferro_io::LibrarySource::User,
            }])
            .collect(),
    );
    h.app.library.refresh();
    let door = |h: &mut Harness| {
        let doc = h.app.session.doc().clone();
        h.app
            .library
            .rows(&doc)
            .into_iter()
            .find(|f| f.name == "Basic Door")
            .expect("door row")
    };
    let row = door(&mut h);
    assert_eq!(
        row.source,
        ferro_io::LibrarySource::User,
        "user overrides bundled"
    );
    assert_eq!(u64::from(row.version), bundled + 1);
    assert!(row.project_version.is_none() && !row.update_available);
    let pkg =
        serde_json::to_value(ferro_core::model::family::basic_door().expect("door")).expect("json");
    assert!(h.run("load_family", json!({ "family": pkg })));
    let row = door(&mut h);
    assert_eq!(row.project_version.map(u64::from), Some(bundled));
    assert!(row.update_available, "the badge shows");
    super::drawn::enable(&h.ctx);
    super::dock::open_panel(&mut h.app, super::dock::DockPanel::Library);
    h.app.library.query = "door".into();
    h.frames(3);
    let badge = format!("library_update:{}", row.id);
    assert!(
        super::drawn::rect_of(&h.ctx, &badge).is_some(),
        "badge drawn"
    );
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000})
    ));
    h.app.place_from_library(&row.id, None);
    h.frames(1);
    assert_eq!(
        h.app.session.undo_name(),
        Some("create_wall"),
        "arming adds no step"
    );
    assert!(door(&mut h).update_available, "placing never reloads");
    h.app.set_tool(crate::tools::ToolKind::Select);
    assert!(h.app.load_library_family(&row.id));
    let row = door(&mut h);
    assert_eq!(row.project_version.map(u64::from), Some(bundled + 1));
    assert!(!row.update_available);
    h.frames(2);
    assert!(
        super::drawn::rect_of(&h.ctx, &badge).is_none(),
        "badge gone"
    );
}

/// A tool starts through `Interaction` (`Input::StartTool`) on the method
/// it remembers; a remembered method the tool no longer has falls back to
/// its default instead of refusing the tool; Esc ends it again.
#[test]
#[ignore]
fn ux_interaction_start_tool_falls_back_on_a_stale_method() {
    let mut h = Harness::new("stale-method");
    let wall = ToolKind::Wall;
    let default = crate::tools::ToolState::new(wall).method().map(|m| m.key);
    let other = wall
        .methods()
        .iter()
        .map(|m| m.key)
        .find(|k| Some(*k) != default)
        .expect("a second wall method");
    h.app
        .settings
        .tool_methods
        .insert(wall.label().to_string(), other.to_string());
    h.app.set_tool(wall);
    assert_eq!(h.app.interaction.tool().kind, wall);
    assert_eq!(
        h.app.interaction.tool().method().map(|m| m.key),
        Some(other)
    );
    h.app
        .settings
        .tool_methods
        .insert(wall.label().to_string(), "wall.no_such_method".to_string());
    h.app.set_tool(wall);
    assert_eq!(h.app.interaction.tool().kind, wall);
    assert_eq!(h.app.interaction.tool().method().map(|m| m.key), default);
    h.frames(1);
    h.key(Key::Escape);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Select);
}

/// Editing whose element is gone ends through `Interaction` without
/// merging or undoing any undo step (only Finish and Cancel do).
#[test]
#[ignore]
fn ux_interaction_edit_of_a_gone_element_keeps_the_steps() {
    let mut h = Harness::new("edit-gone");
    for x in [0, 6000] {
        assert!(h.run(
            "create_box",
            json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
        ));
    }
    let names = h.app.session.undo_names().len();
    h.app
        .interaction
        .set_editing(Some(EditState::Form(ElementId(999_999))));
    h.app.set_tool(ToolKind::Line);
    assert_eq!(h.app.interaction.editing(), None);
    assert_eq!(h.app.session.undo_names().len(), names);
    assert_eq!(h.app.interaction.tool().kind, ToolKind::Line);
}

#[test]
#[ignore]
fn ux_interaction_a_list_select_keeps_its_ids_while_editing() {
    let mut h = Harness::new("list-select");
    let (a, b) = two_boxes(&mut h);
    super::type_edit::on_double_click(&mut h.app, a);
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(a)));
    // The Project Browser, search, the System Browser and agents pick by id.
    h.app.select_by_id(vec![b]);
    assert_eq!(
        h.app
            .interaction
            .selection()
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![b]
    );
    assert_eq!(h.app.interaction.editing(), Some(EditState::Form(a)));
    // A pick in the view while editing takes only what is edited.
    h.app.interact(Input::Select {
        ids: vec![a, b],
        op: SelectionOp::Set,
        from: SelectFrom::Viewport,
    });
    assert_eq!(
        h.app
            .interaction
            .selection()
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        vec![a]
    );
}

#[test]
#[ignore]
fn ux_interaction_an_edit_after_undo_keeps_the_older_redo_out_of_it() {
    let mut h = Harness::new("edit-redo-base");
    let (a, _) = two_boxes(&mut h);
    // No frame runs between the undo and the double-click: the edit base
    // still sees the redo step the undo made.
    h.app.undo();
    assert_eq!(h.app.session.redo_depth(), 1);
    let depth = h.app.session.undo_depth();
    super::type_edit::on_double_click(&mut h.app, a);
    assert_eq!(
        h.app.interaction.edit_base(),
        Some(ferro_interaction::interaction::EditBase {
            undo: depth,
            redo: 1
        })
    );
    assert!(h.app.redo_list().is_empty(), "redo is from before the edit");
    assert_eq!(h.app.edit_steps(), 0);
    assert!(h.run(
        "move_elements",
        json!({"elements": [a], "vector": {"x": 0, "y": 500, "z": 0}})
    ));
    assert_eq!(h.app.edit_steps(), 1);
    super::type_edit::finish(&mut h.app);
    assert_eq!(
        h.app.session.undo_depth(),
        depth + 1,
        "one step for the edit"
    );
}

#[test]
fn ux_escape_closes_the_view_cube_options_with_nothing_changed() {
    let mut h = Harness::new("cube_options_esc");
    super::drawn::enable(&h.ctx);
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000})
    ));
    h.frames(2);
    let selected = h.app.interaction.selection().clone();
    assert!(!selected.is_empty(), "the new wall is selected");
    let depth = h.app.session.undo_depth();
    super::view_cube::open_options(&h.ctx);
    h.frames(3);
    assert!(super::view_cube::options_open(&h.ctx));
    assert!(
        super::drawn::rect_of(&h.ctx, "view_cube:options").is_some(),
        "the window has a drawn id"
    );
    h.key(Key::Escape);
    h.frames(2);
    assert!(!super::view_cube::options_open(&h.ctx), "Esc closes it");
    assert!(super::drawn::rect_of(&h.ctx, "view_cube:options").is_none());
    assert_eq!(
        *h.app.interaction.selection(),
        selected,
        "the same Esc keeps the selection"
    );
    assert_eq!(h.app.session.undo_depth(), depth, "nothing changed");
    // With the window closed, Esc reaches the ladder again.
    h.key(Key::Escape);
    assert!(h.app.interaction.selection().is_empty());
}

#[test]
fn ux_orient_to_a_plane_says_what_it_turned_to() {
    use ferro_snap::{SnapKind, SnapResult};
    let mut h = Harness::new("orient_plane_msg");
    assert!(h.run(
        "create_wall",
        json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000})
    ));
    let wall = *h
        .app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the new wall");
    let pick = |element, normal| SnapResult {
        point: Point3::new(3000.0, 0.0, 1500.0),
        kind: SnapKind::OnFace,
        element,
        face: None,
        normal: Some(normal),
        edge_dir: None,
    };
    let last = |h: &Harness| h.app.messages.last().map(|m| m.text.clone());
    let ctx = h.ctx.clone();
    super::view_cube::start_orient_to_plane(&mut h.app, &ctx);
    let face = pick(Some(wall), ferro_core::UnitVec3::Y);
    assert!(super::view_cube::orient_pick(
        &mut h.app,
        &ctx,
        Some(face),
        None
    ));
    let label = crate::ui::element_label(h.app.doc().get(wall).expect("wall"));
    assert_eq!(last(&h), Some(format!("Oriented to a face of {label}")));
    assert!(!super::view_cube::orient_pending(&ctx), "the pick is over");
    // The ground under the cursor, with no element.
    super::view_cube::start_orient_to_plane(&mut h.app, &ctx);
    let ground = pick(None, ferro_core::UnitVec3::Z);
    assert!(super::view_cube::orient_pick(
        &mut h.app,
        &ctx,
        Some(ground),
        None
    ));
    assert_eq!(last(&h).as_deref(), Some("Oriented to the ground"));
    // A level drawn there wins over the face under it.
    assert!(h.run("create_level", json!({"name": "Ground", "elevation": 0})));
    let level = h
        .app
        .doc()
        .elements()
        .find(|e| matches!(e.body, ferro_core::model::ElementBody::Level(_)))
        .map(|e| (e.id, e.label()))
        .expect("a level");
    super::view_cube::start_orient_to_plane(&mut h.app, &ctx);
    assert!(super::view_cube::orient_pick(
        &mut h.app,
        &ctx,
        Some(face),
        Some(level.0)
    ));
    assert_eq!(last(&h), Some(format!("Oriented to level {}", level.1)));
    // Nothing under the cursor: the pick keeps waiting, no "Oriented".
    super::view_cube::start_orient_to_plane(&mut h.app, &ctx);
    assert!(!super::view_cube::orient_pick(&mut h.app, &ctx, None, None));
    assert!(last(&h).is_some_and(|m| !m.starts_with("Oriented")));
    assert!(super::view_cube::orient_pending(&ctx));
}

/// Upgrade / Downgrade fitting (Revit `+` / `−`, M7-14.19): on a selected
/// elbow only Upgrade is enabled and makes it a tee with the same id; the
/// tee's open run end then enables Downgrade, which makes it an elbow again.
#[test]
#[ignore]
fn ux_upgrade_then_downgrade_a_fitting() {
    use super::registry::AppCommand as C;
    let mut h = Harness::new("fitchange");
    assert!(h.run(
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [4000.0, 0.0, 2700.0], [4000.0, 3000.0, 2700.0]],
            "size": {"diameter": 100.0}}),
    ));
    let fitting = h
        .app
        .doc()
        .elements()
        .find(|e| {
            e.as_family_instance().is_some()
                && ferro_core::model::mep::fitting::is_fitting_category(e.category)
        })
        .map(|e| e.id)
        .expect("the elbow");
    assert!(
        C::UpgradeFitting.available(&h.app).is_err(),
        "nothing selected"
    );
    *h.app.interaction.selection_mut() = std::iter::once(fitting).collect();
    assert!(C::UpgradeFitting.available(&h.app).is_ok());
    assert!(C::DowngradeFitting.available(&h.app).is_err(), "an elbow");
    h.app.run_app_command(C::UpgradeFitting);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("upgrade_fitting"));
    assert!(h.app.doc().get(fitting).is_some(), "the same id");
    assert!(C::UpgradeFitting.available(&h.app).is_err(), "a tee");
    assert!(C::DowngradeFitting.available(&h.app).is_ok());
    h.app.run_app_command(C::DowngradeFitting);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("downgrade_fitting"));
    assert!(
        C::UpgradeFitting.available(&h.app).is_ok(),
        "an elbow again"
    );
}

impl Harness {
    /// Click drawn widget `id` (it must be on screen).
    fn click_drawn(&mut self, id: &str) {
        let r = super::drawn::rect_of(&self.ctx, id).unwrap_or_else(|| panic!("{id} on screen"));
        self.click(r.center());
        self.frames(2);
    }

    /// Replace the text of drawn text field `id` with `text`.
    fn set_field(&mut self, id: &str, text: &str) {
        self.click_drawn(id);
        self.key_with(Modifiers::COMMAND, Key::A);
        self.type_text(text, 0.02);
        self.frames(1);
    }

    /// The latest status message.
    fn said(&self) -> String {
        self.app
            .messages
            .last()
            .map(|m| m.text.clone())
            .unwrap_or_default()
    }

    /// Answer one Ferro Link call from agent "Claude Code".
    fn agent(&mut self, tool: &str, args: serde_json::Value) -> ferro_tools::link::LinkResponse {
        self.app.agent_call(ferro_tools::link::LinkRequest {
            token: String::new(),
            tool: tool.into(),
            args,
            agent: Some(ferro_tools::link::AgentInfo {
                name: "Claude Code".into(),
                version: "1".into(),
            }),
            prompt: None,
        })
    }
}

/// Save as Central and Create Local through their dialogs, an edit, the
/// Synchronize with Central dialog, Synchronize Now in a second copy and
/// Reload Latest in the first (ADR 0020 §4).
#[test]
#[ignore]
fn ux_worksharing_central_local_sync_reload() {
    use crate::ui::registry::CollaborateAction as C;
    let mut h = Harness::new("ws_collab");
    super::drawn::enable(&h.ctx);
    one_box(&mut h);
    let dir = h.home.join("project");
    std::fs::create_dir_all(&dir).expect("dir");
    h.app.path = Some(dir.join("house.fro"));
    h.app.save();
    assert!(h.app.collaborate_available(C::ReloadLatest).is_err());

    h.app.collaborate(C::SaveAsCentral);
    h.frames(2);
    h.set_field("ws:user", "An");
    h.click_drawn("ws:ok");
    let an = dir.join("house_An.fro");
    let said = h.said();
    let w = h
        .app
        .worksharing
        .as_ref()
        .unwrap_or_else(|| panic!("a local copy: {said}"));
    assert_eq!(w.local().user, "An", "{}", h.said());
    assert_eq!(w.path(), an.as_path());
    assert_eq!(h.app.path.as_deref(), Some(an.as_path()));
    assert!(dir
        .join("house.ferro-central")
        .join("central.json")
        .exists());
    assert!(
        h.app.doc().is_workshared(),
        "Save as Central enables worksharing"
    );
    assert!(h.app.collaborate_available(C::SaveAsCentral).is_err());
    assert!(!h.app.collaborate_dialog_open(), "the dialog closes");

    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 5000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    let n = h.app.doc().elements().count();
    h.app.collaborate(C::SynchronizeDialog);
    h.frames(2);
    h.set_field("sync:comment", "first boxes");
    h.click_drawn("sync:ok");
    assert!(
        h.said()
            .starts_with("Synchronized with central: wrote change set"),
        "{}",
        h.said()
    );
    assert!(
        !h.app.session.can_undo(),
        "a sync clears undo (ADR 0020 §4.4)"
    );
    assert!(!h.app.dirty());

    h.app.collaborate(C::CreateLocal);
    h.frames(2);
    h.set_field("ws:user", "Binh");
    h.click_drawn("ws:ok");
    let binh = dir.join("house_Binh.fro");
    assert_eq!(h.app.path.as_deref(), Some(binh.as_path()), "{}", h.said());
    assert_eq!(h.app.doc().elements().count(), n, "the central's state");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 9000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    ));
    h.app.collaborate(C::SynchronizeNow);
    assert!(h.said().starts_with("Synchronized"), "{}", h.said());

    h.app.open_path(an.clone());
    assert_eq!(
        h.app.worksharing.as_ref().map(|w| w.local().user.as_str()),
        Some("An")
    );
    assert_eq!(h.app.doc().elements().count(), n);
    h.app.collaborate(C::ReloadLatest);
    assert_eq!(
        h.said(),
        "Reloaded latest: 1 change set(s) from the central"
    );
    assert_eq!(h.app.doc().elements().count(), n + 1);
    h.app.collaborate(C::RelinquishAllMine);
    assert!(h.said().starts_with("Relinquished"), "{}", h.said());
    h.app.collaborate(C::CompactCentral);
    assert!(
        h.said().starts_with("Compacted the central"),
        "{}",
        h.said()
    );

    h.app.save_as();
    assert!(h.said().contains("saved in place"), "{}", h.said());
    h.app.new_document();
    assert!(h.app.worksharing.is_none());
    assert!(h.app.collaborate_available(C::SynchronizeNow).is_err());
}

/// An agent proposal in a local copy is checked for ownership once, at
/// accept (ADR 0020 §3.7): an edit of an element another user owns is
/// recorded, then refused at accept and undone whole; a new element is
/// accepted as one undo step.
#[test]
#[ignore]
fn ux_worksharing_agent_proposal_is_checked_at_accept() {
    use crate::ui::registry::CollaborateAction as C;
    let mut h = Harness::new("ws_proposal");
    let bx = one_box(&mut h);
    let uid = h.app.doc().get(bx).map(|e| e.uid).expect("box");
    let dir = h.home.join("p");
    std::fs::create_dir_all(&dir).expect("dir");
    let ctx = h.app.ctx();
    let central = dir.join("p.ferro-central");
    let an = dir.join("p_An.fro");
    let binh = dir.join("p_Binh.fro");
    h.app.enable_worksharing();
    let r = h.app.run_worksharing(
        "create_central",
        &json!({"central": central, "path": an, "user": "An"}),
        &ctx,
    );
    assert!(r.is_ok(), "{r:?}");
    h.app.collaborate(C::SynchronizeNow);
    let r = h.app.run_worksharing(
        "create_local",
        &json!({"central": central, "path": binh, "user": "Binh"}),
        &ctx,
    );
    assert!(r.is_ok(), "{r:?}");
    let b_box = h
        .app
        .doc()
        .find_uid(uid)
        .map(|e| e.id)
        .expect("box in Binh's copy");
    assert!(h.run(
        "move_elements",
        json!({"elements": [b_box], "vector": {"x": 100, "y": 0, "z": 0}})
    ));
    h.app.save();

    h.app.open_path(an.clone());
    let a_box = h
        .app
        .doc()
        .find_uid(uid)
        .map(|e| e.id)
        .expect("box in An's copy");
    let before = h.app.doc().clone();
    let depth = h.app.session.undo_depth();
    let r = h.agent(
        "move_elements",
        json!({"elements": [a_box], "vector": {"x": 0, "y": 500, "z": 0}}),
    );
    assert!(r.ok, "recorded, not checked, while proposed: {}", r.body);
    assert!(h.app.proposal.is_some());
    let r = h.agent("synchronize_central", json!({}));
    assert!(!r.ok, "no sync while a proposal is open");
    h.app.accept_proposal();
    assert!(h.app.proposal.is_none());
    assert!(
        h.said().contains("Binh"),
        "refused naming the owner: {}",
        h.said()
    );
    assert!(
        before.same_element(h.app.doc(), a_box),
        "the box did not move"
    );
    assert_eq!(h.app.session.undo_depth(), depth, "no undo step");

    let r = h.agent(
        "create_box",
        json!({"origin": {"x": 0, "y": 6000, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
    );
    assert!(r.ok, "{}", r.body);
    h.app.accept_proposal();
    assert!(h.said().starts_with("Accepted 1 change(s)"), "{}", h.said());
    assert_eq!(h.app.session.undo_depth(), depth + 1);
}

/// Save as Central's *Archived history kept* choice reaches `create_central`
/// as `retain_compactions` (ADR 0020 §13): a typed count, `null` for *Keep
/// all*; a count that is not a whole number keeps the dialog open.
#[test]
#[ignore]
fn ux_worksharing_save_as_central_passes_the_kept_compactions() {
    use crate::ui::registry::CollaborateAction as C;
    let retain_of = |central: &std::path::Path| -> serde_json::Value {
        let text = std::fs::read_to_string(central.join("central.json")).unwrap_or_default();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        v["retain_compactions"].clone()
    };
    let mut h = Harness::new("ws_retain");
    super::drawn::enable(&h.ctx);
    let dir = h.home.join("r");
    std::fs::create_dir_all(&dir).expect("dir");
    for (name, keep_all, typed, want) in [
        ("three", false, "3", json!(3)),
        ("all", true, "10", serde_json::Value::Null),
    ] {
        h.app.new_document();
        one_box(&mut h);
        h.app.path = Some(dir.join(format!("{name}.fro")));
        h.app.save();
        h.app.collaborate(C::SaveAsCentral);
        h.frames(2);
        h.set_field("ws:user", "An");
        h.set_field("ws:retain", "x");
        h.click_drawn("ws:ok");
        assert!(h.app.collaborate_dialog_open(), "not a count: OK is off");
        assert!(h.app.worksharing.is_none());
        h.set_field("ws:retain", typed);
        if keep_all {
            h.click_drawn("ws:keep_all");
        }
        h.click_drawn("ws:ok");
        assert!(h.app.worksharing.is_some(), "{}", h.said());
        let central = dir.join(format!("{name}.ferro-central"));
        assert_eq!(retain_of(&central), want, "{name}");
        let kept = if keep_all {
            "keeps all compactions"
        } else {
            "keeps 3 compactions"
        };
        assert!(h.said().contains(kept), "{}", h.said());
    }
}

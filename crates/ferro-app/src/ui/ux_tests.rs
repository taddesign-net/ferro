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
    assert_eq!(h.app.tool.kind, ToolKind::Select);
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
        h.app.selection.clear();
        h.app.set_tool(ToolKind::Wall);
        h.frames(1);
        let a = rect.center() + Vec2::new(-120.0, 40.0);
        let b = rect.center() + Vec2::new(120.0, 40.0);
        h.click(a);
        h.click(b);
        assert!(h.app.tool.is_active(), "two points picked");
        h.key(Key::Enter);
        h.frames(1);
    };
    draw_wall(&mut h);
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    assert_eq!(
        h.app.tool.kind,
        ToolKind::Select,
        "Wall ended after one use"
    );
    assert!(!h.app.selection.is_empty(), "the new wall is selected");
    // With Chain ticked the command stays.
    h.app.tool_options.chain = true;
    draw_wall(&mut h);
    assert_eq!(h.app.tool.kind, ToolKind::Wall, "Chain keeps Wall");
    h.app.tool_options.chain = false;
    // Esc ends the command and keeps the selection; Esc again clears it.
    h.key(Key::Escape);
    assert_eq!(h.app.tool.kind, ToolKind::Select);
    let picked: Vec<ElementId> = h.app.doc().elements().map(|e| e.id).take(1).collect();
    h.app.selection = picked.into_iter().collect();
    h.app.set_tool(ToolKind::Move);
    h.frames(1);
    h.key(Key::Escape);
    assert_eq!(h.app.tool.kind, ToolKind::Select);
    assert!(
        !h.app.selection.is_empty(),
        "first Esc ends the command only"
    );
    h.key(Key::Escape);
    assert!(
        h.app.selection.is_empty(),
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
    assert_eq!(h.app.tool.kind, ToolKind::Select, "slow typing only lists");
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
    assert_eq!(h.app.tool.kind, ToolKind::Wall, "Enter ran Wall");
    h.key(Key::Escape);
    assert_eq!(h.app.tool.kind, ToolKind::Select);

    // AutoCAD alias.
    h.type_text("MI", slow);
    assert_eq!(h.app.search_results()[0].label, "Mirror");
    h.key(Key::Backspace);
    assert_eq!(h.app.search.query, "M");
    h.key(Key::Escape);
    assert!(!h.app.search.is_open());
    assert_eq!(h.app.tool.kind, ToolKind::Select);

    // A Revit code typed fast runs at once.
    h.type_text("wa", 0.1);
    assert!(!h.app.search.is_open());
    assert_eq!(h.app.tool.kind, ToolKind::Wall);
    // "re" could be Rectangle: it waits.
    h.key(Key::Escape);
    h.type_text("re", 0.1);
    assert!(h.app.search.is_open());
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
    h.app.selection.clear();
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
    // Section Box again removes it.
    h.app.toggle_section_box();
    h.frames(1);
    assert!(h.app.shown_section_box().is_none());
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
        .selection
        .iter()
        .find(|id| h.app.doc().get(**id).is_some_and(|e| e.as_wall().is_some()))
        .expect("the wall");
    assert!(h.run(
        "create_box",
        json!({"origin": {"x": 0, "y": 3000, "z": 0}, "width": 2000, "depth": 2000, "height": 2000}),
    ));
    let form = *h
        .app
        .selection
        .iter()
        .find(|id| h.app.doc().get(**id).is_some_and(|e| e.as_form().is_some()))
        .expect("the box");
    h.app.selection.clear();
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
        h.app.editing.is_some(),
        "double-click on the wall enters editing"
    );
    assert!(matches!(
        h.app.editing,
        Some(EditState::Type { .. }) | Some(EditState::Element(_))
    ));
    assert!(!h.app.scene.ghost.is_empty(), "the rest is ghosted");
    assert!(h.app.scene.ghost.contains_key(&form));
    assert!(!h.app.scene.ghost.contains_key(&wall));
    assert!(
        h.app.selection.contains(&wall),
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
    assert!(!h.app.selection.contains(&form));
    h.key(Key::Escape);
    h.frames(1);
    assert!(h.app.editing.is_none(), "Esc leaves");
    assert!(h.app.scene.ghost.is_empty());

    // The Form.
    h.app.selection.clear();
    h.frames(1);
    let top = Point3::new(fb.center().x, fb.center().y, fb.max.z);
    h.double_click(h.screen(top));
    assert_eq!(h.app.editing, Some(EditState::Form(form)));
    assert!(h.app.scene.ghost.contains_key(&wall));
    // Finish (as the banner's button) leaves.
    super::type_edit::finish(&mut h.app);
    h.frames(1);
    assert!(h.app.editing.is_none());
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
    assert_eq!(h.app.tool.method().map(|m| m.key), Some("floor.points"));
    for p in [at(-100.0, -60.0), at(100.0, -60.0), at(-100.0, 60.0)] {
        h.click(p);
    }
    assert!(h.app.tool.can_finish());
    let last = h.app.tool.picks().last().map(|p| p.point).expect("a pick");
    let tick = h.screen(last) + Vec2::new(24.0, -24.0);
    h.click(tick);
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_floor"));
    // Wall: Tab to the rectangle, two corners, and the tool remembers it.
    h.app.selection.clear();
    h.app.set_tool(ToolKind::Wall);
    h.frames(1);
    h.key(Key::Tab);
    assert_eq!(h.app.tool.method().map(|m| m.key), Some("wall.rectangle"));
    h.click(at(-150.0, 80.0));
    h.click(at(-20.0, 160.0));
    h.frames(1);
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    h.app.selection.clear();
    h.app.set_tool(ToolKind::Wall);
    assert_eq!(h.app.tool.method().map(|m| m.key), Some("wall.rectangle"));
    // Shift+Tab back to the chain; a double-click finishes it.
    h.step(vec![Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::SHIFT,
    }]);
    assert_eq!(h.app.tool.method().map(|m| m.key), Some("wall.chain"));
    h.click(at(40.0, 100.0));
    h.click(at(160.0, 100.0));
    h.double_click(at(160.0, 180.0));
    assert_eq!(h.app.session.undo_name(), Some("create_walls"));
    assert!(!h.app.tool.is_active());
}

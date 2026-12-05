//! Wall through `Interaction::input` (ADR 0038 §9 step 4): every drawing
//! method driven by pointer, clicks, typed text, Tab and the Options Bar
//! values, with real snapping, as the app drives it.

use crate::harness::{id, Harness};
use crate::interaction::{Button, Change, Input, InputKey, Modifiers, Output};
use crate::tools::{ToolKind, ToolOptions};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::{Category, ElementId};
use ferro_core::Point3;
use serde_json::{json, Value};

fn start(h: &mut Harness, method: &str) {
    let out = h.send(Input::StartTool {
        tool: ToolKind::Wall,
        method: Some(method.into()),
    });
    assert!(out.refusal.is_none(), "{:?}", out.refusal);
}

fn at(h: &mut Harness, x: f64, y: f64, z: f64) -> Output {
    h.click_at(Point3::new(x, y, z), Modifiers::default())
}

/// Hover over `p` seen from the front (looking along +y) and click: a
/// vertical pick lands in the plane facing the view.
fn front(h: &mut Harness, p: Point3) -> Output {
    let eye = Point3::new(p.x, p.y - 20_000.0, p.z);
    h.hover_from(eye, p, Modifiers::default());
    h.send(Input::Click {
        button: Button::Primary,
        modifiers: Modifiers::default(),
    })
}

fn text(h: &mut Harness, t: &str) -> Output {
    h.send(Input::Text { text: t.into() })
}

fn options(h: &mut Harness, f: impl FnOnce(&mut ToolOptions)) {
    let mut o = h.interaction.tool().opts.clone();
    f(&mut o);
    h.send(Input::SetOptions(Box::new(o)));
}

/// The undo step's commands as JSON; panics with the message when none.
fn step(out: &Output) -> Vec<Value> {
    match &out.undo_step {
        Some(s) => s
            .commands
            .iter()
            .map(|c| serde_json::to_value(c).expect("json"))
            .collect(),
        None => panic!("no undo step: {:?} {:?}", out.message, out.refusal),
    }
}

fn one(out: &Output) -> Value {
    let mut v = step(out);
    assert_eq!(v.len(), 1, "{v:?}");
    v.remove(0)
}

fn walls(h: &Harness) -> usize {
    h.session
        .doc()
        .elements()
        .filter(|e| e.category == Category::Walls && !e.is_definition())
        .count()
}

fn picks(h: &Harness) -> usize {
    h.interaction.tool().picks().len()
}

fn mm(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}

fn eid(v: &Value) -> Option<ElementId> {
    serde_json::from_value(v.clone()).ok()
}

fn p3(v: &Value) -> Point3 {
    serde_json::from_value(v.clone()).expect("a point")
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn method(h: &Harness) -> Option<&'static str> {
    h.interaction.tool().method().map(|m| m.key)
}

fn level_2(h: &mut Harness) -> ElementId {
    id(&h.run(
        "create_level",
        json!({"name": "Level 2", "elevation": 3000}),
    ))
}

#[test]
fn wall_chain_clicks_close_on_the_first_point_and_the_tool_ends() {
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    for (x, y) in [(0.0, 0.0), (0.0, 4000.0), (5000.0, 4000.0)] {
        assert!(at(&mut h, x, y, 0.0).undo_step.is_none());
    }
    assert_eq!(picks(&h), 3);
    let out = at(&mut h, 0.0, 0.0, 0.0);
    let v = one(&out);
    assert_eq!(v["command"], "create_walls");
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
    assert_eq!(eid(&v["level"]), Some(h.level));
    assert_eq!(walls(&h), 3);
    // Chain off (the default): the command ends after one use (Revit).
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
    assert!(h.failure.is_none());
}

#[test]
fn wall_chain_enter_finishes_open_backspace_drops_esc_cancels() {
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    at(&mut h, 0.0, 0.0, 0.0);
    at(&mut h, 3000.0, 0.0, 0.0);
    at(&mut h, 3000.0, 2000.0, 0.0);
    h.key(InputKey::Backspace);
    assert_eq!(picks(&h), 2, "Backspace drops the last pick");
    let v = one(&h.key(InputKey::Enter));
    assert_eq!(v["closed"], false);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(2));
    assert_eq!(walls(&h), 1);
    // Esc drops the picks, then ends the command; nothing is made.
    start(&mut h, "wall.chain");
    at(&mut h, 0.0, 5000.0, 0.0);
    at(&mut h, 3000.0, 5000.0, 0.0);
    let out = h.key(InputKey::Esc);
    assert!(out.undo_step.is_none() && out.changes.contains(&Change::Tool));
    assert_eq!(picks(&h), 0);
    h.key(InputKey::Esc);
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
    assert_eq!(walls(&h), 1);
}

#[test]
fn wall_chain_option_keeps_the_tool_running() {
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    options(&mut h, |o| {
        o.chain = true;
        o.wall_height = Some(2700.0);
    });
    at(&mut h, 0.0, 0.0, 0.0);
    at(&mut h, 4000.0, 0.0, 0.0);
    at(&mut h, 4000.0, 3000.0, 0.0);
    let v = one(&h.key(InputKey::Enter));
    assert!(near(mm(&v["height"]), 2700.0), "{v}");
    assert_eq!(walls(&h), 2);
    assert_eq!(h.interaction.tool().kind, ToolKind::Wall);
    assert_eq!(method(&h), Some("wall.chain"));
    assert_eq!(picks(&h), 0, "ready for the next chain");
    at(&mut h, 0.0, 6000.0, 0.0);
    at(&mut h, 4000.0, 6000.0, 0.0);
    one(&h.key(InputKey::Enter));
    assert_eq!(walls(&h), 3);
    // The options stay for the next command.
    h.key(InputKey::Esc);
    h.key(InputKey::Esc);
    start(&mut h, "wall.two_points");
    assert_eq!(h.interaction.tool().opts.wall_height, Some(2700.0));
}

#[test]
fn wall_chain_segments_at_0_30_and_45_degrees() {
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    let (a30, a45) = (30f64.to_radians(), 45f64.to_radians());
    let p1 = Point3::new(4000.0, 0.0, 0.0);
    let p2 = Point3::new(p1.x + 3000.0 * a30.cos(), 3000.0 * a30.sin(), 0.0);
    let p3_ = Point3::new(p2.x + 2000.0 * a45.cos(), p2.y + 2000.0 * a45.sin(), 0.0);
    at(&mut h, 0.0, 0.0, 0.0);
    for p in [p1, p2, p3_] {
        at(&mut h, p.x, p.y, p.z);
    }
    let v = one(&h.key(InputKey::Enter));
    let pts: Vec<Point3> = v["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(p3)
        .collect();
    assert_eq!(pts.len(), 4);
    for (got, want) in pts[1..].iter().zip([p1, p2, p3_]) {
        assert!(got.distance_to(want) < VERTEX_TOL, "{got:?} vs {want:?}");
    }
}

#[test]
fn wall_chain_typed_length_angle_and_bad_text() {
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    at(&mut h, 0.0, 0.0, 0.0);
    // The cursor sets the direction; the typed length the distance.
    h.hover(Point3::new(500.0, 0.0, 0.0), Modifiers::default());
    assert!(text(&mut h, "3000").refusal.is_none());
    let p = h.interaction.tool().picks()[1].point;
    assert!(p.distance_to(Point3::new(3000.0, 0.0, 0.0)) < 1e-6, "{p:?}");
    text(&mut h, "1000<30");
    let a = 30f64.to_radians();
    let p = h.interaction.tool().picks()[2].point;
    let want = Point3::new(3000.0 + 1000.0 * a.cos(), 1000.0 * a.sin(), 0.0);
    assert!(p.distance_to(want) < 1e-6, "{p:?}");
    // Text that does not parse is refused with the stable code.
    let out = text(&mut h, "abc");
    let f = out.refusal.expect("refused");
    assert_eq!(f.code, "ferro.interaction.bad_input");
    assert_eq!(picks(&h), 3, "nothing changes");
    // An empty value finishes, as Enter does.
    let v = one(&text(&mut h, ""));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
}

#[test]
fn wall_rectangle_two_corners_typed_size_and_a_thin_one_refused() {
    let mut h = Harness::new();
    start(&mut h, "wall.rectangle");
    at(&mut h, 0.0, 0.0, 0.0);
    let v = one(&at(&mut h, 4000.0, 3000.0, 0.0));
    assert_eq!(v["command"], "create_walls");
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4));
    assert_eq!(walls(&h), 4);
    // Degenerate: zero width is refused, the second corner dropped.
    start(&mut h, "wall.rectangle");
    at(&mut h, 0.0, 6000.0, 0.0);
    let out = at(&mut h, 4000.0, 6000.0, 0.0);
    assert!(out.undo_step.is_none());
    assert!(out.message.is_some_and(|m| m.contains("thin")));
    assert_eq!(picks(&h), 1);
    h.hover(Point3::new(100.0, 6100.0, 0.0), Modifiers::default());
    let v = one(&text(&mut h, "5000,2000"));
    let xs: Vec<f64> = v["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|p| p3(p).x)
        .collect();
    assert!(xs.iter().any(|x| near(*x, 5000.0)), "{xs:?}");
    assert_eq!(walls(&h), 8);
}

#[test]
fn wall_two_points_at_5_km_and_typed_points_before_any_pointer() {
    let mut h = Harness::new();
    start(&mut h, "wall.two_points");
    h.click_at_scale(Point3::new(5.0e6, 0.0, 0.0), 0.05);
    let v = one(&h.click_at_scale(Point3::new(5.0e6 + 4000.0, 0.0, 0.0), 0.05));
    assert_eq!(v["command"], "create_wall");
    let (s, e) = (p3(&v["start"]), p3(&v["end"]));
    assert!(
        s.distance_to(Point3::new(5.0e6, 0.0, 0.0)) < VERTEX_TOL,
        "{s:?}"
    );
    assert!(
        e.distance_to(Point3::new(5.0e6 + 4000.0, 0.0, 0.0)) < VERTEX_TOL,
        "{e:?}"
    );
    // Headless (MCP): typed points need no pointer.
    let mut h = Harness::new();
    start(&mut h, "wall.two_points");
    assert!(
        text(&mut h, "3000").refusal.is_some(),
        "a length needs a pick"
    );
    assert!(text(&mut h, "[1000,2000,0]").refusal.is_none());
    let v = one(&text(&mut h, "<4000,0,0>"));
    assert!(near(p3(&v["end"]).x, 5000.0) && near(p3(&v["end"]).y, 2000.0));
    assert_eq!(walls(&h), 1);
}

#[test]
fn wall_two_points_take_the_level_under_a_picked_top() {
    let mut h = Harness::new();
    let l2 = level_2(&mut h);
    h.box_at([0.0, 0.0, 0.0], [6000.0, 4000.0, 3200.0]);
    start(&mut h, "wall.two_points");
    at(&mut h, 1000.0, 1000.0, 3200.0);
    let v = one(&at(&mut h, 3000.0, 1000.0, 3200.0));
    assert!(near(p3(&v["start"]).z, 3200.0), "{v}");
    assert_eq!(eid(&v["level"]), Some(l2));
    assert!(near(mm(&v["base_offset"]), 200.0), "{v}");
}

#[test]
fn wall_three_points_length_then_height() {
    let mut h = Harness::new();
    let l2 = level_2(&mut h);
    start(&mut h, "wall.length_height");
    at(&mut h, 0.0, 0.0, 0.0);
    at(&mut h, 4000.0, 0.0, 0.0);
    let v = one(&front(&mut h, Point3::new(4000.0, 0.0, 3000.0)));
    assert_eq!(v["command"], "create_wall");
    assert_eq!(eid(&v["top_level"]), Some(l2), "{v}");
    assert!(near(mm(&v["top_offset"]), 0.0));
    // Typed length,height in one go.
    start(&mut h, "wall.length_height");
    at(&mut h, 0.0, 6000.0, 0.0);
    h.hover(Point3::new(100.0, 6000.0, 0.0), Modifiers::default());
    let v = one(&text(&mut h, "5000,3000"));
    assert!(near(p3(&v["end"]).x, 5000.0), "{v}");
    assert_eq!(eid(&v["top_level"]), Some(l2));
}

#[test]
fn wall_three_points_height_then_length() {
    let mut h = Harness::new();
    let l2 = level_2(&mut h);
    start(&mut h, "wall.height_length");
    at(&mut h, 0.0, 0.0, 0.0);
    front(&mut h, Point3::new(0.0, 0.0, 3500.0));
    let v = one(&front(&mut h, Point3::new(6000.0, 0.0, 3500.0)));
    assert_eq!(eid(&v["top_level"]), Some(l2), "{v}");
    assert!(near(mm(&v["top_offset"]), 500.0), "{v}");
    assert!(near(p3(&v["end"]).x, 6000.0), "{v}");
}

#[test]
fn wall_two_diagonal_points_and_a_flat_one_refused() {
    let mut h = Harness::new();
    let l2 = level_2(&mut h);
    start(&mut h, "wall.diagonal");
    at(&mut h, 0.0, 0.0, 0.0);
    let v = one(&front(&mut h, Point3::new(4000.0, 0.0, 3000.0)));
    assert_eq!(eid(&v["level"]), Some(h.level), "{v}");
    assert_eq!(eid(&v["top_level"]), Some(l2), "{v}");
    // Degenerate: both corners at one height.
    start(&mut h, "wall.diagonal");
    at(&mut h, 0.0, 5000.0, 0.0);
    let out = at(&mut h, 4000.0, 5000.0, 0.0);
    assert!(out.undo_step.is_none());
    assert!(out.message.is_some_and(|m| m.contains("height")));
    assert_eq!(walls(&h), 1);
}

#[test]
fn wall_vertical_sketch_is_listed_and_refused() {
    let mut h = Harness::new();
    start(&mut h, "wall.vertical_sketch");
    front(&mut h, Point3::new(0.0, 0.0, 0.0));
    front(&mut h, Point3::new(4000.0, 0.0, 0.0));
    front(&mut h, Point3::new(4000.0, 0.0, 3000.0));
    let out = h.key(InputKey::Enter);
    assert!(out.undo_step.is_none());
    assert!(
        out.message.is_some_and(|m| m.contains("wall profile")),
        "{:?}",
        h.interaction.tool().prompt()
    );
    assert_eq!(walls(&h), 0);
}

#[test]
fn wall_pick_lines_and_faces_on_a_box() {
    let mut h = Harness::new();
    h.box_at([0.0, 0.0, 0.0], [4000.0, 3000.0, 2500.0]);
    start(&mut h, "wall.pick_lines");
    // Two top edges, seen from above, a quarter along (not the midpoint).
    at(&mut h, 1000.0, 0.0, 2500.0);
    at(&mut h, 4000.0, 750.0, 2500.0);
    assert_eq!(picks(&h), 2);
    let v = step(&h.key(InputKey::Enter));
    assert_eq!(v.len(), 2, "{v:?}");
    assert!(v.iter().all(|c| c["command"] == "create_wall"));
    assert!(
        v.iter().all(|c| near(mm(&c["base_offset"]), 2500.0)),
        "{v:?}"
    );
    assert_eq!(walls(&h), 2);
    // Pick faces: the front face, 4000 long and 2500 high.
    start(&mut h, "wall.pick_faces");
    front(&mut h, Point3::new(1000.0, 0.0, 1000.0));
    let v = one(&h.key(InputKey::Enter));
    assert!(near(mm(&v["height"]), 2500.0), "{v}");
    let (sx, ex) = (p3(&v["start"]).x, p3(&v["end"]).x);
    assert!(near((ex - sx).abs(), 4000.0), "{v}");
    assert_eq!(walls(&h), 3);
}

#[test]
fn wall_tab_cycles_every_method_and_shift_tab_goes_back() {
    let mut h = Harness::new();
    h.send(Input::StartTool {
        tool: ToolKind::Wall,
        method: None,
    });
    let keys: Vec<&str> = ToolKind::Wall.methods().iter().map(|m| m.key).collect();
    assert_eq!(keys.len(), 9);
    assert_eq!(method(&h), Some(keys[0]));
    for k in keys.iter().cycle().skip(1).take(keys.len()) {
        let out = h.key(InputKey::Tab);
        assert!(out.changes.contains(&Change::Tool));
        assert_eq!(method(&h), Some(*k));
    }
    h.send(Input::Key {
        key: InputKey::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
    assert_eq!(method(&h), Some(keys[keys.len() - 1]));
    // An unknown method is refused with its stable code.
    let out = h.send(Input::StartTool {
        tool: ToolKind::Wall,
        method: Some("wall.spiral".into()),
    });
    assert_eq!(
        out.refusal.map(|f| f.code),
        Some("ferro.interaction.unknown_method".to_string())
    );
}

#[test]
fn wall_a_failing_undo_step_rolls_back_and_the_tool_stays() {
    let mut h = Harness::new();
    start(&mut h, "wall.two_points");
    // A level is not a wall type: the command fails in the session.
    let level = h.level;
    options(&mut h, |o| o.wall_type = Some(level));
    let before = h.session.undo_depth();
    at(&mut h, 0.0, 0.0, 0.0);
    let out = at(&mut h, 4000.0, 0.0, 0.0);
    assert!(out.undo_step.is_some());
    assert!(h.failure.is_some(), "the host reports the failure");
    assert_eq!(h.session.undo_depth(), before, "rolled back");
    assert_eq!(walls(&h), 0);
    assert_eq!(h.interaction.tool().kind, ToolKind::Wall, "the tool stays");
    // With a valid type the next try goes through and ends the tool.
    options(&mut h, |o| o.wall_type = None);
    at(&mut h, 0.0, 0.0, 0.0);
    one(&at(&mut h, 4000.0, 0.0, 0.0));
    assert!(h.failure.is_none());
    assert_eq!(walls(&h), 1);
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
}

#[test]
fn wall_inputs_keep_stable_serde_tags() {
    let text = Input::Text {
        text: "3000".into(),
    };
    let v = serde_json::to_value(&text).expect("json");
    assert_eq!(v, json!({"text": {"text": "3000"}}));
    assert_eq!(serde_json::from_value::<Input>(v).ok(), Some(text));
    let start: Input =
        serde_json::from_value(json!({"start_tool": {"tool": "wall", "method": "wall.chain"}}))
            .expect("start_tool");
    assert!(matches!(
        start,
        Input::StartTool {
            tool: ToolKind::Wall,
            ..
        }
    ));
    // Options are in process only until the MCP step names their form.
    let o = Input::SetOptions(Box::default());
    assert!(serde_json::to_value(&o).is_err());
}

#[test]
fn wall_script_steps_typed_points_then_enter_as_draw_wall_methods_types_them() {
    // qa/ui/draw_wall_methods.json steps 008–017, then 019–029.
    let mut h = Harness::new();
    start(&mut h, "wall.chain");
    for p in ["[0,0,0]", "[6000,0,0]", "[6000,4000,0]", "[0,4000,0]"] {
        assert!(text(&mut h, p).refusal.is_none(), "{p}");
    }
    let v = one(&h.key(InputKey::Enter));
    assert_eq!(v["closed"], false);
    // The script's element counts: Level 1, the default wall type, 3 walls.
    let count = |h: &Harness| h.session.doc().elements().count();
    assert_eq!((walls(&h), count(&h)), (3, 5));
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
    h.send(Input::StartTool {
        tool: ToolKind::Wall,
        method: None,
    });
    h.key(InputKey::Tab);
    assert_eq!(method(&h), Some("wall.rectangle"));
    text(&mut h, "[8000,0,0]");
    text(&mut h, "[11000,3000,0]");
    assert_eq!(count(&h), 9);
    assert_eq!(h.interaction.tool().kind, ToolKind::Select);
}

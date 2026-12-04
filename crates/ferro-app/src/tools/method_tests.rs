//! State-machine tests of the drawing methods (ADR 0012 §12): a headless
//! `ToolCtx` on a document with Level 1 at 0 and Level 2 at 3000 mm, a
//! script of clicks, typed text, Tab, Backspace, Esc and finish gestures,
//! and the committed command checked as serde JSON.

use super::method::PickRule;
use super::*;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;
use serde_json::{json, Value};

struct H {
    s: Session,
    l1: ElementId,
    l2: ElementId,
    sel: HashSet<ElementId>,
}

fn run(s: &mut Session, name: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(name, &args).expect("args");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).expect("element id")
}

fn h() -> H {
    let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "Level 1", "elevation": 0}),
    ));
    let l2 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "Level 2", "elevation": 3000}),
    ));
    H {
        s,
        l1,
        l2,
        sel: HashSet::new(),
    }
}

fn snap_at(p: Point3, kind: SnapKind) -> SnapResult {
    SnapResult {
        point: p,
        kind,
        element: None,
        face: None,
        normal: None,
        edge_dir: None,
    }
}

impl H {
    fn ctx(&self, snap: Option<SnapResult>) -> ToolCtx<'_> {
        let at = snap.map(|s| s.point).unwrap_or(Point3::ORIGIN);
        ToolCtx {
            doc: self.s.doc(),
            snap,
            ray: Ray {
                origin: Point3::new(at.x, at.y, at.z + 50_000.0),
                dir: -UnitVec3::Z,
            },
            selection: &self.sel,
            level: Some((self.l1, 0.0)),
            copy: false,
            near_first_px: None,
            material: None,
            editing: None,
            sub: &[],
            connector: None,
            frame: None,
        }
    }
    /// A click on a snapped point (used as it is).
    fn pt(&self, t: &mut ToolState, x: f64, y: f64, z: f64) -> ToolEvent {
        t.click(
            &self.ctx(Some(snap_at(Point3::new(x, y, z), SnapKind::Endpoint))),
            false,
        )
    }
    /// A click on empty ground under the cursor at (x, y).
    fn ground(&self, t: &mut ToolState, x: f64, y: f64) -> ToolEvent {
        t.click(
            &self.ctx(Some(snap_at(Point3::new(x, y, 0.0), SnapKind::Ground))),
            false,
        )
    }
    fn typed(&self, t: &mut ToolState, text: &str) -> Result<ToolEvent, String> {
        t.typed(text, &self.ctx(None))
    }
    fn typed_at(
        &self,
        t: &mut ToolState,
        text: &str,
        x: f64,
        y: f64,
        z: f64,
    ) -> Result<ToolEvent, String> {
        t.typed(
            text,
            &self.ctx(Some(snap_at(Point3::new(x, y, z), SnapKind::Endpoint))),
        )
    }
    fn finish(&self, t: &mut ToolState) -> ToolEvent {
        t.finish(&self.ctx(None))
    }
    fn exec(&mut self, c: AnyCommand) -> Value {
        self.s
            .execute(c, &ExecContext::user())
            .expect("commits")
            .output
    }
    fn box_at(&mut self, origin: [f64; 3], size: [f64; 3]) -> ElementId {
        id(&run(
            &mut self.s,
            "create_box",
            json!({"origin": origin, "width": size[0], "depth": size[1], "height": size[2]}),
        ))
    }
}

fn tool(kind: ToolKind, key: &str) -> ToolState {
    let mut t = ToolState::new(kind);
    let i = kind
        .methods()
        .iter()
        .position(|m| m.key == key)
        .expect("method key");
    t.set_method(i);
    t
}

fn one(ev: ToolEvent) -> Value {
    match ev {
        ToolEvent::Commit(c) => serde_json::to_value(&c).expect("json"),
        ToolEvent::Message(m) => panic!("refused: {m}"),
        ToolEvent::CommitAll(v) => panic!("{} commands", v.len()),
        _ => panic!("nothing committed"),
    }
}

fn all(ev: ToolEvent) -> Vec<Value> {
    match ev {
        ToolEvent::CommitAll(v) => v
            .iter()
            .map(|c| serde_json::to_value(c).expect("json"))
            .collect(),
        ToolEvent::Commit(c) => vec![serde_json::to_value(&c).expect("json")],
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    }
}

fn refused(ev: ToolEvent) -> String {
    match ev {
        ToolEvent::Message(m) => m,
        ToolEvent::None => String::new(),
        _ => panic!("expected a refusal"),
    }
}

fn eid(v: &Value) -> Option<ElementId> {
    serde_json::from_value(v.clone()).ok()
}

/// Coordinate `i` of a point or vector written `[x, y, z]` or `{x, y, z}`.
fn xyz(v: &Value, i: usize) -> f64 {
    let c = v.get(i).or_else(|| v.get(["x", "y", "z"][i]));
    c.and_then(Value::as_f64).expect("a coordinate")
}

fn mm(v: &Value) -> f64 {
    v.as_f64().expect("a number")
}

fn p3(v: &Value) -> Point3 {
    serde_json::from_value(v.clone()).expect("a point")
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

// ------------------------------------------------------------ the table

#[test]
fn method_keys_are_unique_stable_and_prefixed_by_their_tool() {
    let mut keys = Vec::new();
    for k in ToolKind::ALL {
        for m in k.methods() {
            let prefix = m.key.split('.').next().unwrap_or("");
            assert!(m.key.contains('.') && !m.label.is_empty(), "{}", m.key);
            assert!(!m.prompts.is_empty() && !m.plane.is_empty(), "{}", m.key);
            keys.push((prefix.to_string(), m.key));
        }
    }
    let n = keys.len();
    let mut only: Vec<&str> = keys.iter().map(|k| k.1).collect();
    only.sort();
    only.dedup();
    assert_eq!(only.len(), n, "duplicate method key");
    assert_eq!(ToolKind::Wall.methods().len(), 9);
    assert_eq!(ToolKind::Floor.methods().len(), 6);
    assert_eq!(ToolKind::Floor.methods()[0].key, "floor.points");
    assert_eq!(ToolKind::Wall.methods()[0].key, "wall.chain");
    for k in [
        ToolKind::Level,
        ToolKind::Column,
        ToolKind::Beam,
        ToolKind::Grid,
        ToolKind::ReferencePlane,
        ToolKind::Roof,
        ToolKind::Ceiling,
        ToolKind::Stair,
        ToolKind::Railing,
        ToolKind::Room,
        ToolKind::TextNote,
        ToolKind::Dimension,
    ] {
        assert!(k.has_methods() && k.is_bim(), "{k:?}");
    }
    assert!(!ToolKind::Line.has_methods() && ToolKind::Line.is_chain());
}

// ------------------------------------------------------------ shared keys

#[test]
fn tab_keeps_the_longest_prefix_and_the_typed_fields() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.length_height");
    h.typed(&mut t, "h=2500").expect("field");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    assert_eq!(t.picks().len(), 2);
    assert_eq!(t.cycle_method(false), Some("wall.height_length"));
    assert_eq!(t.picks().len(), 2, "Fixed(3) keeps two picks");
    assert_eq!(t.cycle_method(false), Some("wall.diagonal"));
    assert_eq!(t.picks().len(), 1, "Fixed(2) keeps the first pick only");
    assert_eq!(t.cycle_method(false), Some("wall.vertical_sketch"));
    assert_eq!(t.picks().len(), 1, "a chain keeps every pick");
    assert_eq!(t.cycle_method(false), Some("wall.chain"));
    assert_eq!(t.cycle_method(false), Some("wall.rectangle"));
    assert_eq!(t.cycle_method(false), Some("wall.pick_lines"));
    assert!(t.picks().is_empty(), "element picks drop points");
    assert_eq!(t.cycle_method(true), Some("wall.rectangle"));
    assert_eq!(t.run.fields.length("h"), Some(2500.0), "fields survive Tab");
    assert!(t.prompt().contains("Tab: next method"));
}

#[test]
fn backspace_leaves_planar_mode_and_esc_clears_the_picks() {
    let h = h();
    let mut t = tool(ToolKind::Floor, "floor.points");
    let t30 = 30f64.to_radians();
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    assert!(t.planar().is_none());
    h.pt(&mut t, 4000.0, 3000.0 * t30.cos(), 3000.0 * t30.sin());
    assert!(
        t.planar().is_some(),
        "three points off a line fix the plane"
    );
    assert!(t.prompt().contains("Planar"));
    t.backspace();
    assert!(t.planar().is_none());
    h.typed(&mut t, "o=10").expect("field");
    t.cancel();
    assert!(t.picks().is_empty() && !t.is_active());
    assert_eq!(t.method().map(|m| m.key), Some("floor.points"));
    assert_eq!(t.run.fields.length("o"), Some(10.0));
}

#[test]
fn a_double_click_on_the_same_point_is_dropped() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 3000.0, 0.0);
    h.ground(&mut t, 3000.0 + VERTEX_TOL * 0.5, 0.0);
    assert_eq!(t.picks().len(), 2);
    let c = one(t.double_click(&h.ctx(None)));
    assert_eq!(c["command"], "create_walls");
    assert_eq!(c["points"].as_array().map(Vec::len), Some(2));
    assert_eq!(c["closed"], false);
}

#[test]
fn typed_points_at_any_step() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.two_points");
    assert!(
        h.typed(&mut t, "3000").is_err(),
        "a length needs a first pick"
    );
    assert!(h.typed(&mut t, "<1,2,3>").is_err(), "relative needs a pick");
    assert!(matches!(
        h.typed(&mut t, "[1000,2000,3000]"),
        Ok(ToolEvent::None)
    ));
    assert_eq!(t.picks()[0].point, Point3::new(1000.0, 2000.0, 3000.0));
    let c = one(h.typed(&mut t, "<4000,0,0>").expect("relative"));
    assert_eq!(c["command"], "create_wall");
    assert_eq!(eid(&c["level"]), Some(h.l2));
    assert!(near(mm(&c["base_offset"]), 0.0));
    assert!(near(mm(&c["end"]["x"]), 5000.0));
    // A length along the cursor direction, and an angle in the plane.
    let mut t = tool(ToolKind::Wall, "wall.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.typed_at(&mut t, "2000", 10.0, 0.0, 0.0).expect("length");
    assert!(
        t.picks()[1]
            .point
            .distance_to(Point3::new(2000.0, 0.0, 0.0))
            < 1e-9
    );
    h.typed(&mut t, "1000<30").expect("angle");
    let p = t.picks()[2].point;
    let a = 30f64.to_radians();
    assert!(
        p.distance_to(Point3::new(
            2000.0 + 1000.0 * a.cos(),
            1000.0 * a.sin(),
            0.0
        )) < 1e-6
    );
    assert!(h.typed(&mut t, "<1,2>").is_err());
    assert!(h.typed(&mut t, "/3").is_err());
    let c = one(h.typed(&mut t, "").expect("empty Enter finishes"));
    assert_eq!(c["points"].as_array().map(Vec::len), Some(3));
}

// ------------------------------------------------------------ walls

#[test]
fn wall_chain_closes_on_the_first_point_and_keeps_options() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.chain");
    t.opts.wall_height = Some(2700.0);
    for (x, y) in [(0.0, 0.0), (0.0, 4000.0), (5000.0, 4000.0)] {
        h.ground(&mut t, x, y);
    }
    assert!(t.can_finish());
    let mut c = h.ctx(Some(snap_at(
        Point3::new(0.0, 0.0, 0.0),
        SnapKind::Endpoint,
    )));
    c.near_first_px = Some(3.0);
    let v = one(t.click(&c, false));
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
    assert!(near(mm(&v["height"]), 2700.0));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(!t.is_active(), "back to idle in the same method");
    assert_eq!(t.method().map(|m| m.key), Some("wall.chain"));
}

#[test]
fn wall_chain_ignores_a_blue_axis_inference_and_follows_the_ray() {
    // In a perspective Top view every cursor on the line through the view
    // centre infers the Blue axis from the last pick; the chain must keep
    // the ray's point on the horizontal, not collapse onto the last pick.
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 6000.0, 0.0);
    let axis = |snap_z: f64, ray_x: f64, ray_y: f64| {
        let mut c = h.ctx(Some(snap_at(
            Point3::new(6000.0, 0.0, snap_z),
            SnapKind::OnAxis(ferro_snap::Axis::Z),
        )));
        c.ray = Ray {
            origin: Point3::new(ray_x, ray_y, 50_000.0),
            dir: -UnitVec3::Z,
        };
        c
    };
    let c = axis(-1_000_000.0, 6000.0, 4000.0);
    let p = t.cursor_pick(&c).expect("a cursor pick").point;
    assert!(
        near(p.x, 6000.0) && near(p.y, 4000.0) && near(p.z, 0.0),
        "{p:?}"
    );
    t.click(&c, false);
    let v = one(h.finish(&mut t));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3), "{v}");
    assert!(near(mm(&v["points"][2]["y"]), 4000.0), "{v}");
    // Degenerate: the ray straight down the axis still gives no wall.
    let mut t = tool(ToolKind::Wall, "wall.chain");
    h.ground(&mut t, 0.0, 0.0);
    let c = axis(-1_000_000.0, 0.0, 0.0);
    assert!(matches!(
        t.click(&c, false),
        ToolEvent::None | ToolEvent::Message(_)
    ));
    assert_eq!(t.picks().len(), 1, "a zero-length pick is dropped");
}

#[test]
fn wall_base_level_at_the_tolerance_edge() {
    let h = h();
    for (z, level, off) in [
        (3000.0 - VERTEX_TOL * 0.5, h.l2, 0.0),
        (3000.0 - VERTEX_TOL * 2.0, h.l1, 3000.0 - VERTEX_TOL * 2.0),
        (3200.0, h.l2, 200.0),
        (-400.0, h.l1, -400.0),
    ] {
        let mut t = tool(ToolKind::Wall, "wall.two_points");
        h.pt(&mut t, 0.0, 0.0, z);
        let v = one(h.pt(&mut t, 4000.0, 0.0, z));
        assert_eq!(eid(&v["level"]), Some(level), "z = {z}");
        assert!(near(mm(&v["base_offset"]), off), "z = {z}: {v}");
    }
}

#[test]
fn wall_rectangle_two_corners_or_typed_size() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.rectangle");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.ground(&mut t, 4000.0, 3000.0));
    assert_eq!(v["command"], "create_walls");
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4));
    // Degenerate: a zero-width rectangle is refused and not committed.
    let mut t = tool(ToolKind::Wall, "wall.rectangle");
    h.ground(&mut t, 0.0, 0.0);
    assert!(refused(h.ground(&mut t, 4000.0, 0.0)).contains("thin"));
    assert_eq!(t.picks().len(), 1, "the refused pick is dropped");
    let v = one(h
        .typed_at(&mut t, "5000,2000", 10.0, 10.0, 0.0)
        .expect("pair"));
    let pts = v["points"].as_array().cloned().unwrap_or_default();
    let xs: Vec<f64> = pts.iter().map(|p| mm(&p["x"])).collect();
    assert!(xs.iter().any(|x| near(*x, 5000.0)));
}

#[test]
fn wall_two_points_refuses_a_sloped_base() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.two_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 4000.0, 0.0, 500.0)).contains("one height"));
    h.pt(&mut t, 0.0, 0.0, VERTEX_TOL * 0.5);
    assert_eq!(
        t.picks().len(),
        1,
        "within the tolerance: dropped as a repeat"
    );
    let v = one(h.pt(&mut t, 4000.0, 0.0, VERTEX_TOL * 0.5));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(near(mm(&v["base_offset"]), 0.0));
}

#[test]
fn wall_three_points_length_then_height_snaps_the_top_to_a_level() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.length_height");
    let a = 30f64.to_radians();
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0 * a.cos(), 4000.0 * a.sin());
    let v = one(h.pt(&mut t, 4000.0 * a.cos(), 4000.0 * a.sin(), 3000.0));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    assert!(near(mm(&v["top_offset"]), 0.0));
    assert!(v["height"].is_null());
    let mut t = tool(ToolKind::Wall, "wall.length_height");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    let v = one(h.pt(&mut t, 4000.0, 0.0, 2400.0));
    assert!(near(mm(&v["height"]), 2400.0) && v["top_level"].is_null());
    // Zero height is refused.
    let mut t = tool(ToolKind::Wall, "wall.length_height");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    assert!(refused(h.pt(&mut t, 4000.0, 500.0, VERTEX_TOL * 0.5)).contains("height"));
    // Typed length,height in one go.
    let mut t = tool(ToolKind::Wall, "wall.length_height");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h
        .typed_at(&mut t, "5000,3000", 100.0, 0.0, 0.0)
        .expect("pair"));
    assert!(near(mm(&v["end"]["x"]), 5000.0));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
}

#[test]
fn wall_three_points_height_then_length() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.height_length");
    h.ground(&mut t, 0.0, 0.0);
    h.pt(&mut t, 0.0, 0.0, 3500.0);
    let v = one(h.pt(&mut t, 6000.0, 0.0, 3500.0));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    assert!(near(mm(&v["top_offset"]), 500.0));
    assert!(near(mm(&v["end"]["x"]), 6000.0));
}

#[test]
fn wall_two_diagonal_points() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.diagonal");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    let v = one(h.pt(&mut t, 4000.0, 0.0, 0.0));
    assert_eq!(eid(&v["level"]), Some(h.l1), "the lower corner is the base");
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    let mut t = tool(ToolKind::Wall, "wall.diagonal");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 4000.0, 0.0, 0.0)).contains("height"));
    let mut t = tool(ToolKind::Wall, "wall.diagonal");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 0.0, 0.0, 3000.0)).contains("short"));
    // 5 km from the origin.
    let mut t = tool(ToolKind::Wall, "wall.diagonal");
    h.pt(&mut t, 5.0e6, 0.0, 0.0);
    let v = one(h.pt(&mut t, 5.0e6 + 4000.0, 0.0, 2000.0));
    assert!(near(mm(&v["start"]["x"]), 5.0e6) && near(mm(&v["height"]), 2000.0));
}

#[test]
fn wall_vertical_sketch_is_listed_and_refused() {
    let h = h();
    let mut t = tool(ToolKind::Wall, "wall.vertical_sketch");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 3000.0);
    assert!(t
        .refusal(&h.ctx(None))
        .is_some_and(|r| r.contains("wall profile")));
    assert!(refused(h.finish(&mut t)).contains("wall profile"));
}

#[test]
fn wall_pick_lines_and_faces_on_a_box() {
    let mut h = h();
    let bx = h.box_at([0.0, 0.0, 0.0], [4000.0, 3000.0, 2500.0]);
    let mut t = tool(ToolKind::Wall, "wall.pick_lines");
    let mut edge = snap_at(Point3::new(2000.0, 0.0, 0.0), SnapKind::OnEdge);
    edge.element = Some(bx);
    t.click(&h.ctx(Some(edge)), false);
    let mut edge2 = snap_at(Point3::new(4000.0, 1500.0, 0.0), SnapKind::OnEdge);
    edge2.element = Some(bx);
    t.click(&h.ctx(Some(edge2)), false);
    t.click(&h.ctx(Some(edge2)), false);
    assert_eq!(t.picks().len(), 1, "a second click drops the edge");
    t.click(&h.ctx(Some(edge2)), false);
    let v = all(h.finish(&mut t));
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|c| c["command"] == "create_wall"));
    let mut vertical = snap_at(Point3::new(0.0, 0.0, 1000.0), SnapKind::OnEdge);
    vertical.element = Some(bx);
    let mut t = tool(ToolKind::Wall, "wall.pick_lines");
    t.click(&h.ctx(Some(vertical)), false);
    assert!(refused(h.finish(&mut t)).contains("horizontal"));
    // Pick faces: the -y side face, 4000 long and 2500 high.
    let body =
        h.s.doc()
            .get(bx)
            .and_then(|e| e.geometry())
            .cloned()
            .expect("body");
    let side = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().y < -0.9))
        .expect("side face");
    let mut fs = snap_at(Point3::new(2000.0, 0.0, 1000.0), SnapKind::OnFace);
    fs.element = Some(bx);
    fs.face = Some(side);
    fs.normal = Some(-UnitVec3::Y);
    let mut t = tool(ToolKind::Wall, "wall.pick_faces");
    t.click(&h.ctx(Some(fs)), false);
    let v = one(h.finish(&mut t));
    assert!(near(mm(&v["height"]), 2500.0));
    let (sx, ex) = (mm(&v["start"]["x"]), mm(&v["end"]["x"]));
    assert!(near((ex - sx).abs(), 4000.0));
    assert!(sx > ex, "the face's outside is on the left of the wall");
}

// ------------------------------------------------------------ floors

#[test]
fn floor_points_on_a_box_top_take_its_height_and_level() {
    let h = h();
    let mut t = tool(ToolKind::Floor, "floor.points");
    for (x, y) in [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 3000.0)] {
        h.pt(&mut t, x, y, 3000.0);
    }
    assert!(t.can_finish());
    let v = one(h.finish(&mut t));
    assert_eq!(v["command"], "create_floor");
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert!(near(mm(&v["offset"]), 0.0));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4), "auto-closed");
    assert!(v.get("slope").is_none_or(Value::is_null));
}

#[test]
fn floor_points_tilted_with_a_horizontal_edge_gets_a_slope() {
    let h = h();
    let a = 30f64.to_radians();
    let mut t = tool(ToolKind::Floor, "floor.points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 2000.0 * a.cos(), 2000.0 * a.sin());
    h.pt(&mut t, 0.0, 2000.0 * a.cos(), 2000.0 * a.sin());
    let v = one(h.finish(&mut t));
    assert!(v["slope"].is_object(), "{v}");
    assert!(
        (mm(&v["slope"]["angle"]) - a).abs() < 1e-6,
        "30° slope: {v}"
    );
    // No horizontal edge: refused with the slope code, nothing committed.
    let mut t = tool(ToolKind::Floor, "floor.points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 400.0);
    h.pt(&mut t, 0.0, 3000.0, 700.0);
    assert!(refused(h.finish(&mut t)).contains("ferro.floor.slope_edge"));
    assert_eq!(t.picks().len(), 3);
    // Collinear points have no area.
    let mut t = tool(ToolKind::Floor, "floor.points");
    for x in [0.0, 1000.0, 2000.0] {
        h.pt(&mut t, x, 0.0, 0.0);
    }
    assert!(refused(h.finish(&mut t)).contains("area"));
}

#[test]
fn floor_sketch_and_rectangle_on_the_level() {
    let h = h();
    let mut t = tool(ToolKind::Floor, "floor.sketch");
    t.opts.floor_offset = 100.0;
    h.pt(&mut t, 0.0, 0.0, 2500.0);
    h.pt(&mut t, 4000.0, 0.0, 2500.0);
    h.pt(&mut t, 4000.0, 3000.0, 2500.0);
    let v = one(h.typed(&mut t, "").expect("finish"));
    assert_eq!(
        eid(&v["level"]),
        Some(h.l1),
        "Revit sketch stays on the level"
    );
    assert!(near(mm(&v["offset"]), 100.0));
    // No active level ("Ground", z = 0): the level at z = 0, never none.
    let mut t = tool(ToolKind::Floor, "floor.sketch");
    let mut c = h.ctx(None);
    c.level = None;
    for (x, y) in [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)] {
        c.snap = Some(snap_at(Point3::new(x, y, 0.0), SnapKind::Endpoint));
        t.click(&c, false);
    }
    c.snap = None;
    let v = one(t.typed("", &c).expect("finish"));
    assert_eq!(eid(&v["level"]), Some(h.l1), "{v}");
    assert!(near(mm(&v["offset"]), 0.0), "{v}");
    let mut t = tool(ToolKind::Floor, "floor.rectangle");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    let v = one(h.pt(&mut t, 5000.0, 4000.0, 3000.0));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4));
}

#[test]
fn floor_pick_walls_takes_the_inner_faces() {
    let mut h = h();
    let walls = AnyCommand::from_tool(
        "create_walls",
        &json!({"points": [[0,0,0],[0,4000,0],[5000,4000,0],[5000,0,0]], "closed": true}),
    )
    .expect("args");
    h.exec(walls);
    let mut t = tool(ToolKind::Floor, "floor.pick_walls");
    let v = one(h.ground(&mut t, 2500.0, 2000.0));
    let pts = v["points"].as_array().cloned().unwrap_or_default();
    assert_eq!(pts.len(), 4, "{v}");
    let xs: Vec<f64> = pts.iter().map(|p| mm(&p["x"])).collect();
    let min = xs.iter().copied().fold(f64::INFINITY, f64::min);
    assert!(
        min > 0.0 && min < 500.0,
        "inside the walls' inner face: {xs:?}"
    );
    let mut t = tool(ToolKind::Floor, "floor.pick_walls");
    assert!(refused(h.ground(&mut t, 20_000.0, 0.0)).contains("not inside"));
}

#[test]
fn floor_pick_face_and_edges_on_a_box_top() {
    let mut h = h();
    let bx = h.box_at([0.0, 0.0, 0.0], [4000.0, 3000.0, 3000.0]);
    let body =
        h.s.doc()
            .get(bx)
            .and_then(|e| e.geometry())
            .cloned()
            .expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top face");
    let mut fs = snap_at(Point3::new(2000.0, 1500.0, 3000.0), SnapKind::OnFace);
    fs.element = Some(bx);
    fs.face = Some(top);
    fs.normal = Some(UnitVec3::Z);
    let mut t = tool(ToolKind::Floor, "floor.pick_face");
    t.click(&h.ctx(Some(fs)), false);
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    let mut t = tool(ToolKind::Floor, "floor.pick_edges");
    for p in [
        Point3::new(2000.0, 0.0, 3000.0),
        Point3::new(4000.0, 1500.0, 3000.0),
        Point3::new(2000.0, 3000.0, 3000.0),
    ] {
        let mut e = snap_at(p, SnapKind::OnEdge);
        e.element = Some(bx);
        t.click(&h.ctx(Some(e)), false);
    }
    assert!(refused(h.finish(&mut t)).contains("loop"));
    // Picked edges are no path: no lines between the clicked points.
    assert!(t.rubber_band(&h.ctx(None)).is_empty());
    let mut e = snap_at(Point3::new(0.0, 1500.0, 3000.0), SnapKind::OnEdge);
    e.element = Some(bx);
    t.click(&h.ctx(Some(e)), false);
    let v = one(h.finish(&mut t));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4));
    assert_eq!(eid(&v["level"]), Some(h.l2));
}

// ------------------------------------------------------------ levels

#[test]
fn level_by_click_typed_offset_array_and_face() {
    let mut h = h();
    let mut t = tool(ToolKind::Level, "level.point");
    let v = one(h.pt(&mut t, 0.0, 0.0, 6500.0));
    assert_eq!(v["command"], "create_level");
    assert!(near(mm(&v["elevation"]), 6500.0));
    assert_eq!(v["name"], "Level 3");
    let mut t = tool(ToolKind::Level, "level.point");
    assert!(refused(h.pt(&mut t, 0.0, 0.0, 3000.0 + VERTEX_TOL * 0.5)).contains("already"));
    let v = all(h.typed(&mut t, "+3000 *4").expect("array"));
    assert_eq!(v.len(), 4);
    let zs: Vec<f64> = v.iter().map(|c| mm(&c["elevation"])).collect();
    assert_eq!(zs, [6000.0, 9000.0, 12000.0, 15000.0]);
    assert!(h.typed(&mut t, "0").is_err());
    let bx = h.box_at([0.0, 0.0, 0.0], [1000.0, 1000.0, 4500.0]);
    let body =
        h.s.doc()
            .get(bx)
            .and_then(|e| e.geometry())
            .cloned()
            .expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top face");
    let mut fs = snap_at(Point3::new(500.0, 500.0, 4500.0), SnapKind::OnFace);
    fs.element = Some(bx);
    fs.face = Some(top);
    fs.normal = Some(UnitVec3::Z);
    let mut t = tool(ToolKind::Level, "level.pick_face");
    t.click(&h.ctx(Some(fs)), false);
    let v = one(h.finish(&mut t));
    assert!(near(mm(&v["elevation"]), 4500.0));
}

// ------------------------------------------------------------ structure

#[test]
fn column_point_spans_to_the_next_level_and_slanted_takes_two_points() {
    let h = h();
    let mut t = tool(ToolKind::Column, "column.point");
    let v = one(h.ground(&mut t, 1000.0, 1000.0));
    assert_eq!(v["command"], "create_column");
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    let mut t = tool(ToolKind::Column, "column.point");
    h.typed(&mut t, "h=2000").expect("field");
    let v = one(h.ground(&mut t, 0.0, 0.0));
    assert!(near(mm(&v["height"]), 2000.0));
    let mut t = tool(ToolKind::Column, "column.slanted");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    let v = one(h.pt(&mut t, 1000.0, 0.0, 3000.0));
    assert_eq!(v["category"], "structural_columns");
    assert!(near(mm(&v["slant_top"]["x"]), 1000.0));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    let mut t = tool(ToolKind::Column, "column.slanted");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    assert!(refused(h.pt(&mut t, 1000.0, 0.0, 0.0)).contains("above"));
}

#[test]
fn columns_at_grid_intersections_inside_a_window() {
    let mut h = h();
    for (a, b) in [
        ([0, 0, 0], [0, 10000, 0]),
        ([6000, 0, 0], [6000, 10000, 0]),
        ([-1000, 2000, 0], [8000, 2000, 0]),
    ] {
        let c = AnyCommand::from_tool("create_grid", &json!({"start": a, "end": b})).expect("args");
        h.exec(c);
    }
    let mut t = tool(ToolKind::Column, "column.at_grids");
    h.ground(&mut t, -500.0, -500.0);
    let v = all(h.ground(&mut t, 7000.0, 3000.0));
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|c| c["command"] == "create_column"));
    let mut t = tool(ToolKind::Column, "column.at_grids");
    h.ground(&mut t, 100.0, 100.0);
    assert!(refused(h.ground(&mut t, 900.0, 900.0)).contains("No grid"));
}

#[test]
fn beams_on_the_level_in_3d_and_chained() {
    let h = h();
    let mut t = tool(ToolKind::Beam, "beam.points_3d");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    let v = one(h.pt(&mut t, 6000.0, 0.0, 3500.0));
    assert_eq!(v["command"], "create_beam");
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert!(near(mm(&v["start"]["z"]), 0.0) && near(mm(&v["end"]["z"]), 500.0));
    let mut t = tool(ToolKind::Beam, "beam.points_3d");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 0.0, 0.0, 3000.0)).contains("vertical"));
    let mut t = tool(ToolKind::Beam, "beam.level");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.ground(&mut t, 5000.0, 0.0));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    let mut t = tool(ToolKind::Beam, "beam.chain");
    for x in [0.0, 4000.0, 8000.0] {
        h.pt(&mut t, x, 0.0, 3000.0);
    }
    assert_eq!(all(h.finish(&mut t)).len(), 2);
}

// ------------------------------------------------------------ datums

#[test]
fn grids_and_reference_planes() {
    let h = h();
    let mut t = tool(ToolKind::Grid, "grid.line");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.ground(&mut t, 0.0, 9000.0));
    assert_eq!(v["command"], "create_grid");
    let mut t = tool(ToolKind::Grid, "grid.line");
    h.ground(&mut t, 0.0, 0.0);
    assert!(refused(h.ground(&mut t, 0.1, 0.0)).contains("short"));
    let mut t = tool(ToolKind::Grid, "grid.multi");
    for (x, y) in [(0.0, 0.0), (5000.0, 0.0), (8000.0, 3000.0)] {
        h.ground(&mut t, x, y);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
    let mut t = tool(ToolKind::ReferencePlane, "reference_plane.two_points");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.ground(&mut t, 0.0, 4000.0));
    assert_eq!(v["command"], "create_reference_plane");
    assert!(mm(&v["normal"]["x"]).abs() > 0.0 && near(mm(&v["normal"]["z"]), 0.0));
    let mut t = tool(ToolKind::ReferencePlane, "reference_plane.three_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 1000.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 2000.0, 0.0, 0.0)).contains("one line"));
    let v = one(h.pt(&mut t, 0.0, 0.0, 1000.0));
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
}

// ------------------------------------------------------------ envelope

#[test]
fn roof_and_ceiling_from_walls_or_sketch() {
    let mut h = h();
    let walls = AnyCommand::from_tool(
        "create_walls",
        &json!({"points": [[0,0,0],[0,4000,0],[5000,4000,0],[5000,0,0]], "closed": true, "height": 3000}),
    )
    .expect("args");
    h.exec(walls);
    let mut t = tool(ToolKind::Roof, "roof.pick_walls");
    h.typed(&mut t, "o=600 s=30°").expect("fields");
    let v = one(h.ground(&mut t, 2500.0, 2000.0));
    assert_eq!(v["command"], "create_roof");
    assert!(near(mm(&v["overhang"]), 600.0));
    assert!((mm(&v["slope"]) - 30f64.to_radians()).abs() < 1e-9);
    assert_eq!(eid(&v["level"]), Some(h.l2), "on the wall tops");
    let mut t = tool(ToolKind::Ceiling, "ceiling.room");
    h.typed(&mut t, "h=2400").expect("field");
    let v = one(h.ground(&mut t, 2500.0, 2000.0));
    assert_eq!(v["command"], "create_ceiling");
    assert!(near(mm(&v["offset"]), 2400.0));
    let mut t = tool(ToolKind::Ceiling, "ceiling.sketch");
    for (x, y) in [(0.0, 0.0), (3000.0, 0.0), (3000.0, 3000.0)] {
        h.pt(&mut t, x, y, 2600.0);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(near(mm(&v["offset"]), 2600.0));
    let mut t = tool(ToolKind::Roof, "roof.sketch");
    for (x, y) in [(0.0, 0.0), (3000.0, 0.0), (3000.0, 3000.0)] {
        h.pt(&mut t, x, y, 3000.0);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l2));
}

// ------------------------------------------------------------ circulation

#[test]
fn stairs_railings_and_rooms() {
    let h = h();
    let mut t = tool(ToolKind::Stair, "stair.run_3d");
    h.typed(&mut t, "n=18").expect("field");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    let v = one(h.pt(&mut t, 0.0, 5000.0, 3000.0));
    assert_eq!(v["command"], "create_stair");
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    assert_eq!(v["riser_count"], 18);
    let mut t = tool(ToolKind::Stair, "stair.run");
    h.ground(&mut t, 0.0, 0.0);
    assert!(refused(h.ground(&mut t, 0.0, 0.2)).contains("short"));
    let v = one(h.ground(&mut t, 0.0, 4000.0));
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    let mut t = tool(ToolKind::Railing, "railing.points_3d");
    h.pt(&mut t, 0.0, 0.0, 3100.0);
    h.pt(&mut t, 4000.0, 0.0, 3100.0);
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert!(near(mm(&v["points"][0]["z"]), 100.0));
    let mut t = tool(ToolKind::Railing, "railing.path");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 0.0, 3000.0);
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    let mut t = tool(ToolKind::Room, "room.click");
    let v = one(h.ground(&mut t, 1000.0, 1000.0));
    assert_eq!(v["command"], "create_room");
    let mut t = tool(ToolKind::Room, "room.point_3d");
    let v = one(h.pt(&mut t, 1000.0, 1000.0, 3000.0));
    assert_eq!(eid(&v["level"]), Some(h.l2));
}

// ------------------------------------------------------------ annotation

#[test]
fn text_notes_take_the_typed_text_and_dimensions_two_references() {
    let h = h();
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    assert!(matches!(h.ground(&mut t, 100.0, 200.0), ToolEvent::None));
    assert!(t.is_active(), "waits for the text");
    let v = one(h.typed(&mut t, "Kitchen 12 m²").expect("text"));
    assert_eq!(v["command"], "create_text_note");
    assert_eq!(v["content"], "Kitchen 12 m²");
    let mut t = tool(ToolKind::Dimension, "dimension.two_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 0.0, 0.0, 0.1)).contains("same place"));
    let v = one(h.pt(&mut t, 4000.0, 0.0, 0.0));
    assert_eq!(v["command"], "create_dimension");
    let mut t = tool(ToolKind::Dimension, "dimension.three_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    let v = one(h.pt(&mut t, 2000.0, 800.0, 0.0));
    assert!(near(mm(&v["offset"]), 800.0));
    // The third click on the right of a → b puts the line there: the
    // offset was unsigned and always drew it on the left.
    let mut t = tool(ToolKind::Dimension, "dimension.three_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    let v = one(h.pt(&mut t, 2000.0, -800.0, 0.0));
    assert!(near(mm(&v["offset"]), -800.0), "{v}");
    // Tolerance edge: a third click on the measured line, offset 0.
    let mut t = tool(ToolKind::Dimension, "dimension.three_points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    let v = one(h.pt(&mut t, 6000.0, 0.0, 0.0));
    assert!(near(mm(&v["offset"]), 0.0), "{v}");
}

#[test]
fn text_note_methods_click_box_leader_face() {
    let mut h = h();
    let v3 = id(&run(
        &mut h.s,
        "create_view",
        json!({"name": "3D", "view_type": "view_3d"}),
    ));
    let plan = id(&run(
        &mut h.s,
        "create_view",
        json!({"name": "L1 plan", "view_type": "plan_view", "level": h.l1}),
    ));
    // 1. Click: model text facing the screen without a saved view, view
    // text in a 3D view, lying in the view plane in a plan.
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    h.ground(&mut t, 100.0, 200.0);
    assert!(t.awaits_text());
    assert!(t
        .text_anchor()
        .is_some_and(|p| p.distance_to(Point3::new(100.0, 200.0, 0.0)) < 1e-6));
    let v = one(h.typed(&mut t, "Kitchen\nLevel 1").expect("text"));
    assert_eq!(v["content"], "Kitchen\nLevel 1");
    assert_eq!(v["scope"], "model");
    assert_eq!(v["facing"]["kind"], "camera");
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    t.view = Some(v3);
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.typed(&mut t, "A").expect("text"));
    assert_eq!(v["scope"]["view"], json!(v3));
    assert_eq!(v["facing"]["kind"], "camera");
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    t.view = Some(plan);
    h.ground(&mut t, 0.0, 0.0);
    let c = match h.typed(&mut t, "Bedroom").expect("text") {
        ToolEvent::Commit(c) => c,
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(v["scope"]["view"], json!(plan));
    assert_eq!(v["facing"]["kind"], "plane");
    let up = &v["facing"]["up"];
    assert!(xyz(up, 1) > 0.99, "plan text reads up the sheet: {v}");
    h.exec(c);
    // 2. Box: the text wraps at the box width; a box with no width refused.
    let mut t = tool(ToolKind::TextNote, "text_note.box");
    t.view = Some(plan);
    h.ground(&mut t, 1000.0, 0.0);
    assert!(!t.awaits_text());
    h.ground(&mut t, 4000.0, 1500.0);
    assert!(t.awaits_text());
    let v = one(h.typed(&mut t, "a long line that wraps").expect("text"));
    assert!(near(mm(&v["width"]), 3000.0), "{v}");
    assert!(
        near(xyz(&v["origin"], 0), 1000.0) && near(xyz(&v["origin"], 1), 1500.0),
        "top left: {v}"
    );
    let mut t = tool(ToolKind::TextNote, "text_note.box");
    t.view = Some(plan);
    h.ground(&mut t, 1000.0, 0.0);
    assert!(refused(h.ground(&mut t, 1000.0, 1500.0)).contains("no width"));
    // 3. Leader: the end first, then the text point.
    let mut t = tool(ToolKind::TextNote, "text_note.leader");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 1500.0, 900.0);
    let c = match h.typed(&mut t, "Door").expect("text") {
        ToolEvent::Commit(c) => c,
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(v["leaders"].as_array().map(Vec::len), Some(1));
    assert!(near(xyz(&v["origin"], 0), 1500.0));
    h.exec(c);
    let mut t = tool(ToolKind::TextNote, "text_note.leader");
    h.ground(&mut t, 0.0, 0.0);
    // A text point on the leader end is dropped as a double pick.
    h.ground(&mut t, 0.0, 0.0);
    assert!(!t.awaits_text());
    // 4. On a face: model text lying on the face, h= its height.
    let b = h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 3000.0]);
    let mut t = tool(ToolKind::TextNote, "text_note.face");
    assert!(h.typed(&mut t, "h=400").is_ok());
    let mut s = snap_at(Point3::new(1000.0, 0.0, 1500.0), SnapKind::OnFace);
    s.element = Some(b);
    s.normal = Some(Vec3::new(0.0, -1.0, 0.0).normalize().expect("unit"));
    t.click(&h.ctx(Some(s)), false);
    assert!(t.awaits_text());
    let c = match h.typed(&mut t, "NORTH").expect("text") {
        ToolEvent::Commit(c) => c,
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(v["scope"], "model");
    assert_eq!(v["facing"]["kind"], "plane");
    assert!(near(mm(&v["height"]), 400.0), "{v}");
    assert!(
        near(xyz(&v["facing"]["up"], 2), 1.0),
        "upright on a wall face: {v}"
    );
    h.exec(c);
    let mut t = tool(ToolKind::TextNote, "text_note.face");
    assert!(refused(h.ground(&mut t, 0.0, 0.0)).contains("face"));
    // While the text is typed the prompt names only the editor's keys.
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    h.ground(&mut t, 0.0, 0.0);
    assert!(
        !t.prompt().contains("Backspace") && t.prompt().contains("Esc cancels"),
        "{}",
        t.prompt()
    );
    // Esc drops the note: picks and text gone, the tool stays.
    let mut t = tool(ToolKind::TextNote, "text_note.click");
    h.ground(&mut t, 0.0, 0.0);
    t.cancel_note();
    assert!(!t.awaits_text() && t.kind == ToolKind::TextNote);
    // Tab keeps the method cycle in order 1 → 4.
    let keys: Vec<_> = ToolKind::TextNote.methods().iter().map(|m| m.key).collect();
    assert_eq!(
        keys,
        [
            "text_note.click",
            "text_note.box",
            "text_note.leader",
            "text_note.face"
        ]
    );
}

#[test]
fn every_method_commit_runs_on_the_document() {
    // The commands the methods build are valid for the core: a wall chain,
    // a sloped floor and a level array all execute.
    let mut h = h();
    let mut t = tool(ToolKind::Wall, "wall.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    let ToolEvent::Commit(c) = h.finish(&mut t) else {
        panic!("a wall chain");
    };
    h.exec(c);
    let a = 30f64.to_radians();
    let mut t = tool(ToolKind::Floor, "floor.points");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 0.0, 0.0);
    h.pt(&mut t, 4000.0, 2000.0 * a.cos(), 2000.0 * a.sin());
    let ToolEvent::Commit(c) = h.finish(&mut t) else {
        panic!("a floor");
    };
    h.exec(c);
    let mut t = tool(ToolKind::Level, "level.point");
    let ToolEvent::CommitAll(v) = h.typed(&mut t, "3000 *2").expect("levels") else {
        panic!("levels");
    };
    for c in v {
        h.exec(c);
    }
    assert_eq!(h.s.doc().levels().len(), 4);
    assert!(matches!(
        ToolKind::Floor.methods()[2].picks,
        PickRule::Fixed(1)
    ));
}

#[test]
fn dimension_between_two_walls_references() {
    let mut h = h();
    let wall = |h: &mut H, y: f64| {
        let c = AnyCommand::from_tool(
            "create_wall",
            &json!({"start": [0, y, 0], "end": [6000, y, 0], "height": 3000}),
        )
        .expect("args");
        id(&h.exec(c))
    };
    let (a, b, c) = (
        wall(&mut h, 0.0),
        wall(&mut h, 4000.0),
        wall(&mut h, 7000.0),
    );
    let on = |h: &H, t: &mut ToolState, w: ElementId, x: f64, y: f64| {
        let mut s = snap_at(Point3::new(x, y, 1000.0), SnapKind::OnFace);
        s.element = Some(w);
        t.click(&h.ctx(Some(s)), false)
    };
    // Two wall faces, then a click off them: one linear dimension across
    // the walls, face to face (200 mm walls on their location lines).
    let mut t = tool(ToolKind::Dimension, "dimension.references");
    on(&h, &mut t, a, 3000.0, 100.0);
    on(&h, &mut t, b, 2000.0, 3900.0);
    h.ground(&mut t, 1000.0, 2000.0);
    let cmd = match h.finish(&mut t) {
        ToolEvent::Commit(c) => c,
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&cmd).expect("json");
    assert_eq!(v["kind"], "linear");
    let refs = v["references"].as_array().expect("references");
    assert_eq!(refs.len(), 2);
    // The faces nearer the clicks: those facing each other (3800 apart).
    assert_ne!(refs[0]["anchor"], refs[1]["anchor"], "{v}");
    let out = h.exec(cmd);
    let dim = id(&out);
    assert!(near(mm(&out["values"][0]), 3800.0), "{out}");
    // Associative: moving a wall changes the value.
    run(
        &mut h.s,
        "move_elements",
        json!({"elements": [b], "vector": [0, 500, 0]}),
    );
    let d = h.s.doc().get(dim).expect("dimension");
    let values = match &d.body {
        ferro_core::model::ElementBody::Dimension(d) => d.values(),
        _ => panic!("not a dimension"),
    };
    assert!(near(values[0], 4300.0), "{values:?}");
    // A chain of three walls: two segments.
    let mut t = tool(ToolKind::Dimension, "dimension.references");
    on(&h, &mut t, a, 3000.0, -100.0);
    on(&h, &mut t, b, 3000.0, 4400.0);
    on(&h, &mut t, c, 3000.0, 6900.0);
    h.ground(&mut t, 7000.0, 3000.0);
    let out = h.exec(match h.finish(&mut t) {
        ToolEvent::Commit(c) => c,
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    });
    assert_eq!(out["values"].as_array().map(Vec::len), Some(2), "{out}");
    // The clicked face decides the side, wherever the snap lands: a click
    // on the near (-Y) face of wall b snapped at its far edge.
    let mut t = tool(ToolKind::Dimension, "dimension.references");
    on(&h, &mut t, a, 3000.0, -100.0);
    let mut s = snap_at(Point3::new(3000.0, 4600.0, 3000.0), SnapKind::OnFace);
    s.element = Some(b);
    s.normal = Some(-UnitVec3::Y);
    t.click(&h.ctx(Some(s)), false);
    let v = match h.finish(&mut t) {
        ToolEvent::Commit(c) => serde_json::to_value(&c).expect("json"),
        _ => panic!("nothing committed"),
    };
    assert_eq!(
        v["references"][0]["anchor"], v["references"][1]["anchor"],
        "both -Y faces: {v}"
    );
    // The same face twice is refused.
    let mut t = tool(ToolKind::Dimension, "dimension.references");
    on(&h, &mut t, a, 1000.0, 100.0);
    on(&h, &mut t, a, 5000.0, 100.0);
    assert!(refused(h.finish(&mut t)).contains("picked already"));
    // Tab order: references first.
    assert_eq!(ToolKind::Dimension.methods()[0].key, "dimension.references");
}

#[test]
fn tag_on_a_door() {
    let (mut h, wall) = wall_h();
    let door = id(&h.exec(
        AnyCommand::from_tool(
            "create_opening",
            &json!({"wall": wall, "kind": "door", "position": 3000}),
        )
        .expect("args"),
    ));
    let on_door = |h: &H, t: &mut ToolState| {
        let mut s = snap_at(Point3::new(3000.0, -100.0, 1000.0), SnapKind::OnFace);
        s.element = Some(door);
        t.click(&h.ctx(Some(s)), false)
    };
    // Click the door: one tag on it, no leader, head at the click.
    let mut t = tool(ToolKind::AnnotationTag, "annotation_tag.click");
    let c = match on_door(&h, &mut t) {
        ToolEvent::Commit(c) => c,
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(v["command"], "create_annotation_tag");
    assert_eq!(v["tagged"], json!(door));
    assert_eq!(v["leader"], false);
    h.exec(c);
    // With a leader: the end on the door, then the head.
    let mut t = tool(ToolKind::AnnotationTag, "annotation_tag.leader");
    on_door(&h, &mut t);
    let c = match h.ground(&mut t, 3000.0, -1500.0) {
        ToolEvent::Commit(c) => c,
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    };
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(v["leader"], true);
    assert!(
        near(xyz(&v["end"], 0), 3000.0) && near(xyz(&v["head"], 1), -1500.0),
        "{v}"
    );
    h.exec(c);
    let tags =
        h.s.doc()
            .elements()
            .filter(|e| matches!(e.body, ferro_core::model::ElementBody::AnnotationTag(_)))
            .count();
    assert_eq!(tags, 2);
    // A click on empty ground is refused, in both methods.
    let mut t = tool(ToolKind::AnnotationTag, "annotation_tag.click");
    assert!(refused(h.ground(&mut t, 500.0, -2000.0)).contains("element to tag"));
    // With a leader it is refused at the head click (a method refuses at
    // its last pick).
    let mut t = tool(ToolKind::AnnotationTag, "annotation_tag.leader");
    h.ground(&mut t, 500.0, -2000.0);
    assert!(refused(h.ground(&mut t, 900.0, -2500.0)).contains("element to tag"));
}

// ------------------------------------------------------------ openings

/// A 6 m wall along +x on Level 1, and a snap on its face at (x, z).
fn wall_h() -> (H, ElementId) {
    let mut h = h();
    let w = AnyCommand::from_tool(
        "create_wall",
        &json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000}),
    )
    .expect("args");
    let out = h.exec(w);
    let id = id(&out);
    (h, id)
}

fn on_wall(h: &H, t: &mut ToolState, wall: ElementId, x: f64, z: f64) -> ToolEvent {
    let mut s = snap_at(Point3::new(x, -100.0, z), SnapKind::OnFace);
    s.element = Some(wall);
    s.normal = Some(-UnitVec3::Y);
    t.click(&h.ctx(Some(s)), false)
}

#[test]
fn doors_by_click_two_points_and_centre() {
    let (h, wall) = wall_h();
    let mut t = tool(ToolKind::Door, "door.click");
    let v = one(on_wall(&h, &mut t, wall, 1500.0, 1000.0));
    assert_eq!(v["command"], "create_opening");
    assert_eq!(v["kind"], "door");
    assert!(near(mm(&v["position"]), 1500.0));
    let mut t = tool(ToolKind::Door, "door.two_points");
    on_wall(&h, &mut t, wall, 1000.0, 0.0);
    let v = one(on_wall(&h, &mut t, wall, 2000.0, 2100.0));
    assert!(near(mm(&v["width"]), 1000.0) && near(mm(&v["height"]), 2100.0));
    assert!(near(mm(&v["position"]), 1500.0));
    let mut t = tool(ToolKind::Door, "door.two_points");
    on_wall(&h, &mut t, wall, 1000.0, 0.0);
    assert!(refused(on_wall(&h, &mut t, wall, 1000.2, 2100.0)).contains("width"));
    let mut t = tool(ToolKind::Door, "door.centred");
    on_wall(&h, &mut t, wall, 3000.0, 500.0);
    let v = one(on_wall(&h, &mut t, wall, 3450.0, 500.0));
    assert!(near(mm(&v["width"]), 900.0) && near(mm(&v["position"]), 3000.0));
    // Off a wall: refused, nothing committed.
    let mut t = tool(ToolKind::Door, "door.click");
    assert!(refused(h.ground(&mut t, 100.0, 5000.0)).contains("wall"));
}

#[test]
fn windows_by_two_points_set_the_sill_and_star_n_makes_an_array() {
    let (h, wall) = wall_h();
    let mut t = tool(ToolKind::Window, "window.two_points");
    on_wall(&h, &mut t, wall, 1000.0, 900.0);
    let v = one(on_wall(&h, &mut t, wall, 2200.0, 2100.0));
    assert!(near(mm(&v["sill"]), 900.0) && near(mm(&v["height"]), 1200.0));
    let mut t = tool(ToolKind::Window, "window.click");
    h.typed(&mut t, "*3 s=1800").expect("array");
    let v = all(on_wall(&h, &mut t, wall, 1000.0, 1200.0));
    assert_eq!(v.len(), 3, "*3 makes 3 windows in one use");
    let xs: Vec<f64> = v.iter().map(|c| mm(&c["position"])).collect();
    assert_eq!(xs, [1000.0, 2800.0, 4600.0]);
    // Typed but not entered: the click takes the fields along.
    let mut t = tool(ToolKind::Window, "window.click");
    assert!(t.take_typed_fields("*2 s=1500", &h.ctx(None)));
    let v = all(on_wall(&h, &mut t, wall, 1000.0, 1200.0));
    let xs: Vec<f64> = v.iter().map(|c| mm(&c["position"])).collect();
    assert_eq!(xs, [1000.0, 2500.0]);
    // A point or a length is not a field: left in the box for Enter.
    let mut t = tool(ToolKind::Window, "window.click");
    assert!(!t.take_typed_fields("[0,0,0]", &h.ctx(None)));
    assert!(!t.take_typed_fields("1200", &h.ctx(None)));
    assert!(!t.take_typed_fields("  ", &h.ctx(None)));
    assert!(!t.take_typed_fields("*", &h.ctx(None)));
}

// ------------------------------------------------------------ M7-20.1

#[test]
fn structural_columns_by_point_and_at_grids() {
    let mut h = h();
    let mut t = tool(ToolKind::Column, "column.structural");
    let v = one(h.ground(&mut t, 1000.0, 1000.0));
    assert_eq!(v["command"], "create_column");
    assert_eq!(v["category"], "structural_columns");
    assert_eq!(eid(&v["top_level"]), Some(h.l2));
    h.exec(serde_json::from_value::<AnyCommand>(v.clone()).expect("command"));
    // The architectural point method keeps the default category.
    let mut t = tool(ToolKind::Column, "column.point");
    assert!(one(h.ground(&mut t, 0.0, 0.0))["category"].is_null());
    // A base on Level 2 (3D inference): top above, no next level → no top.
    let mut t = tool(ToolKind::Column, "column.structural");
    h.typed(&mut t, "h=2500").expect("field");
    let v = one(h.pt(&mut t, 0.0, 0.0, 3000.0));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert!(near(mm(&v["height"]), 2500.0));
    for (a, b) in [
        ([0, 0, 0], [0, 9000, 0]),
        ([6000, 0, 0], [6000, 9000, 0]),
        ([-1000, 2000, 0], [8000, 2000, 0]),
        ([-1000, 7000, 0], [8000, 7000, 0]),
    ] {
        let c = AnyCommand::from_tool("create_grid", &json!({"start": a, "end": b})).expect("args");
        h.exec(c);
    }
    let mut t = tool(ToolKind::Column, "column.structural_at_grids");
    h.ground(&mut t, -500.0, -500.0);
    let v = all(h.ground(&mut t, 7000.0, 8000.0));
    assert_eq!(
        v.len(),
        4,
        "a window over two crossing grid pairs: 4 columns"
    );
    assert!(v.iter().all(|c| c["category"] == "structural_columns"));
    let mut t = tool(ToolKind::Column, "column.structural_at_grids");
    h.ground(&mut t, 100.0, 100.0);
    assert!(refused(h.ground(&mut t, 900.0, 900.0)).contains("No grid"));
}

/// The gable picks at `angle` (radians) in plan: eaves 6 m apart, a 2 m
/// rise, swept 4 m to the right of the eave direction.
fn gable(h: &H, t: &mut ToolState, o: [f64; 2], angle: f64, z: f64) -> ToolEvent {
    let (c, s) = (angle.cos(), angle.sin());
    let at = |u: f64, w: f64| (o[0] + u * c + w * s, o[1] + u * s - w * c);
    let (ax, ay) = at(0.0, 0.0);
    let (bx, by) = at(6000.0, 0.0);
    let (rx, ry) = at(3000.0, 0.0);
    let (dx, dy) = at(3000.0, 4000.0);
    h.pt(t, ax, ay, z);
    h.pt(t, bx, by, z);
    h.pt(t, rx, ry, z + 2000.0);
    h.pt(t, dx, dy, z + 2000.0)
}

#[test]
fn roof_by_extrusion_gable_at_0_30_45_degrees_and_far_away() {
    let mut h = h();
    for (deg, o) in [
        (0.0, [0.0, 0.0]),
        (30.0, [0.0, 20_000.0]),
        (45.0, [20_000.0, 0.0]),
        (0.0, [5.0e6, 5.0e6]),
    ] {
        let mut t = tool(ToolKind::Roof, "roof.extrusion");
        let v = one(gable(&h, &mut t, o, f64::to_radians(deg), 3000.0));
        assert_eq!(v["command"], "create_roof", "{deg}°");
        assert_eq!(eid(&v["level"]), Some(h.l2));
        assert!(near(mm(&v["base_offset"]), 0.0));
        let p = v["profile"].as_array().expect("profile");
        assert_eq!(p.len(), 3);
        assert!((mm(&p[1]["z"]) - 2000.0).abs() < 1e-6);
        let depth = mm(&v["extrusion_end"]) - mm(&v["extrusion_start"]);
        assert!((depth - 4000.0).abs() < 1e-3, "{deg}° depth {depth}");
        h.exec(serde_json::from_value::<AnyCommand>(v.clone()).expect("command"));
    }
    // The other side of the profile sweeps the other way.
    let mut t = tool(ToolKind::Roof, "roof.extrusion");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 6000.0, 0.0, 0.0);
    h.pt(&mut t, 3000.0, 0.0, 2000.0);
    let v = one(h.pt(&mut t, 3000.0, 3000.0, 2000.0));
    assert!(near(mm(&v["extrusion_start"]), -3000.0) && near(mm(&v["extrusion_end"]), 0.0));
    // d= types the depth.
    let mut t = tool(ToolKind::Roof, "roof.extrusion");
    h.typed(&mut t, "d=5000").expect("field");
    let v = one(gable(&h, &mut t, [0.0, 0.0], 0.0, 0.0));
    assert!(near(mm(&v["extrusion_end"]), 5000.0));
}

#[test]
fn roof_by_extrusion_refuses_a_flat_ridge_no_depth_and_a_bent_profile() {
    let h = h();
    let mut t = tool(ToolKind::Roof, "roof.extrusion");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 6000.0, 0.0, 0.0);
    // A ridge at the eaves' height: the preview says why, the depth click
    // is refused and nothing is committed.
    let ridge = snap_at(Point3::new(3000.0, 0.0, 0.0), SnapKind::Endpoint);
    let why = t.method_preview(&h.ctx(Some(ridge))).expect_err("refused");
    assert!(why.contains("above"), "{why}");
    h.pt(&mut t, 3000.0, 0.0, 0.0);
    assert!(refused(h.pt(&mut t, 3000.0, 4000.0, 0.0)).contains("above"));
    let mut t = tool(ToolKind::Roof, "roof.extrusion");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 6000.0, 0.0, 0.0);
    h.pt(&mut t, 3000.0, 0.0, 2000.0);
    // Tolerance edge: the depth pick on the profile's plane.
    assert!(refused(h.pt(&mut t, 1000.0, 0.0005, 2000.0)).contains("depth"));
    // A profile sketch that leaves its vertical plane.
    let mut t = tool(ToolKind::Roof, "roof.extrusion_profile");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    h.pt(&mut t, 3000.0, 0.0, 5000.0);
    h.pt(&mut t, 6000.0, 500.0, 3000.0);
    assert!(refused(h.finish(&mut t)).contains("vertical plane"));
}

#[test]
fn roof_by_extrusion_profile_sketch_defaults_its_depth_to_its_width() {
    let mut h = h();
    let mut t = tool(ToolKind::Roof, "roof.extrusion_profile");
    for (x, z) in [
        (0.0, 3000.0),
        (2000.0, 4000.0),
        (4000.0, 4000.0),
        (6000.0, 3000.0),
    ] {
        h.pt(&mut t, x, 1000.0, z);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(v["profile"].as_array().map(Vec::len), Some(4));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    assert!(near(mm(&v["extrusion_end"]), 6000.0));
    h.exec(serde_json::from_value::<AnyCommand>(v.clone()).expect("command"));
}

#[test]
fn room_separators_by_chain_rectangle_and_3d() {
    let mut h = h();
    let mut t = tool(ToolKind::Room, "room.separator");
    for (x, y) in [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)] {
        h.ground(&mut t, x, y);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(v["command"], "create_room_separation_lines");
    assert_eq!(v["closed"], false);
    assert_eq!(eid(&v["level"]), Some(h.l1));
    h.exec(serde_json::from_value::<AnyCommand>(v.clone()).expect("command"));
    // Clicking the first point closes the loop.
    let mut t = tool(ToolKind::Room, "room.separator");
    for (x, y) in [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0), (0.0, 0.0)] {
        h.ground(&mut t, x, y);
    }
    let v = one(h.finish(&mut t));
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(3));
    let mut t = tool(ToolKind::Room, "room.separator_rectangle");
    h.ground(&mut t, 0.0, 0.0);
    let v = one(h.ground(&mut t, 5000.0, 4000.0));
    assert_eq!(v["closed"], true);
    assert_eq!(v["points"].as_array().map(Vec::len), Some(4));
    let out = h.exec(serde_json::from_value::<AnyCommand>(v.clone()).expect("command"));
    assert_eq!(out["elements"].as_array().map(Vec::len), Some(4));
    let mut t = tool(ToolKind::Room, "room.separator_rectangle");
    h.ground(&mut t, 0.0, 0.0);
    assert!(refused(h.ground(&mut t, 5000.0, 0.1)).contains("thin"));
    let mut t = tool(ToolKind::Room, "room.separator_3d");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    h.pt(&mut t, 4000.0, 0.0, 3000.0);
    let v = one(h.finish(&mut t));
    assert_eq!(eid(&v["level"]), Some(h.l2));
    let mut t = tool(ToolKind::Room, "room.separator_3d");
    h.pt(&mut t, 0.0, 0.0, 3000.0);
    h.pt(&mut t, 4000.0, 0.0, 3500.0);
    assert!(refused(h.finish(&mut t)).contains("one height"));
}

#[test]
fn ribbon_entries_start_their_method() {
    for (id, kind, key) in [
        ("structural_column", ToolKind::Column, "column.structural"),
        ("roof_extrusion", ToolKind::Roof, "roof.extrusion"),
        ("room_separation", ToolKind::Room, "room.separator"),
        (
            "foundation_isolated",
            ToolKind::Foundation,
            "foundation.isolated",
        ),
        ("foundation_wall", ToolKind::Foundation, "foundation.wall"),
        (
            "foundation_slab",
            ToolKind::Foundation,
            "foundation.slab_sketch",
        ),
    ] {
        assert_eq!(entry_method(id), Some((kind, key)));
        assert!(kind.methods().iter().any(|m| m.key == key), "{key}");
    }
    assert_eq!(entry_method("place_basic_door"), None);
}

// ------------------------------------------------------------ foundations

#[test]
fn isolated_foundations_by_point_and_at_grids() {
    let mut h = h();
    let mut t = tool(ToolKind::Foundation, "foundation.isolated");
    let v = one(h.ground(&mut t, 1000.0, 2000.0));
    assert_eq!(v["command"], "create_foundation");
    assert_eq!(v["kind"], "isolated");
    assert!(near(mm(&v["location"]["x"]), 1000.0) && near(mm(&v["location"]["y"]), 2000.0));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(near(mm(&v["offset"]), 0.0));
    // Under a column base on Level 2: the footing's top is there.
    let v = one(h.pt(&mut t, 0.0, 0.0, 3000.0));
    assert_eq!(eid(&v["level"]), Some(h.l2), "{v}");
    assert!(near(mm(&v["offset"]), 0.0));
    let v = one(h.pt(&mut t, 0.0, 0.0, -1200.0));
    assert!(
        near(mm(&v["offset"]), -1200.0),
        "below the lowest level: {v}"
    );
    for (a, b) in [
        ([0, 0, 0], [0, 9000, 0]),
        ([6000, 0, 0], [6000, 9000, 0]),
        ([-1000, 2000, 0], [8000, 2000, 0]),
        ([-1000, 7000, 0], [8000, 7000, 0]),
    ] {
        let c = AnyCommand::from_tool("create_grid", &json!({"start": a, "end": b})).expect("args");
        h.exec(c);
    }
    let mut t = tool(ToolKind::Foundation, "foundation.isolated_at_grids");
    h.ground(&mut t, -500.0, -500.0);
    let v = all(h.ground(&mut t, 7000.0, 8000.0));
    assert_eq!(v.len(), 4, "one footing per grid intersection");
    assert!(v.iter().all(|c| c["kind"] == "isolated"));
    for c in v {
        h.exec(serde_json::from_value::<AnyCommand>(c).expect("command"));
    }
    let mut t = tool(ToolKind::Foundation, "foundation.isolated_at_grids");
    h.ground(&mut t, 100.0, 100.0);
    assert!(refused(h.ground(&mut t, 900.0, 900.0)).contains("No grid"));
}

#[test]
fn wall_foundations_by_picking_walls() {
    let mut h = h();
    let walls = AnyCommand::from_tool(
        "create_walls",
        &json!({"points": [[0,0,0],[0,4000,0],[5000,4000,0],[5000,0,0]], "closed": true}),
    )
    .expect("args");
    h.exec(walls);
    let ids: Vec<ElementId> =
        h.s.doc()
            .elements()
            .filter(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .collect();
    assert_eq!(ids.len(), 4);
    let on = |w: ElementId| {
        let mut s = snap_at(Point3::new(0.0, 0.0, 1000.0), SnapKind::OnFace);
        s.element = Some(w);
        s.face = Some(ferro_core::topo::FaceId(1));
        s.normal = Some(UnitVec3::X);
        s
    };
    let mut t = tool(ToolKind::Foundation, "foundation.wall");
    for w in &ids {
        t.click(&h.ctx(Some(on(*w))), false);
    }
    let v = all(h.finish(&mut t));
    assert_eq!(v.len(), 4, "4 walls, 4 wall foundations");
    let hosts: Vec<Option<ElementId>> = v.iter().map(|c| eid(&c["wall"])).collect();
    assert!(ids.iter().all(|w| hosts.contains(&Some(*w))));
    for c in v {
        h.exec(serde_json::from_value::<AnyCommand>(c).expect("command"));
    }
    // Picked again: they already have one.
    let mut t = tool(ToolKind::Foundation, "foundation.wall");
    t.click(&h.ctx(Some(on(ids[0]))), false);
    assert!(refused(h.finish(&mut t)).contains("already"));
    // A box is not a wall.
    let bx = h.box_at([9000.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]);
    let mut t = tool(ToolKind::Foundation, "foundation.wall");
    t.click(&h.ctx(Some(on(bx))), false);
    assert!(refused(h.finish(&mut t)).contains("walls only"));
}

#[test]
fn foundation_slabs_by_sketch_and_pick_walls() {
    let mut h = h();
    let mut t = tool(ToolKind::Foundation, "foundation.slab_sketch");
    h.pt(&mut t, 0.0, 0.0, 0.0);
    h.pt(&mut t, 6000.0, 0.0, 0.0);
    h.pt(&mut t, 6000.0, 4000.0, 0.0);
    h.pt(&mut t, 0.0, 4000.0, 0.0);
    let v = one(h.finish(&mut t));
    assert_eq!(v["kind"], "slab");
    assert_eq!(v["outline"].as_array().map(Vec::len), Some(4), "{v}");
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(near(mm(&v["offset"]), 0.0));
    h.exec(serde_json::from_value::<AnyCommand>(v).expect("command"));
    // Three points on one line have no area.
    let mut t = tool(ToolKind::Foundation, "foundation.slab_sketch");
    for x in [0.0, 1000.0, 2000.0] {
        h.pt(&mut t, x, 0.0, 0.0);
    }
    assert!(refused(h.finish(&mut t)).contains("no area"));
    let walls = AnyCommand::from_tool(
        "create_walls",
        &json!({"points": [[10000,0,0],[10000,4000,0],[15000,4000,0],[15000,0,0]], "closed": true}),
    )
    .expect("args");
    h.exec(walls);
    let mut t = tool(ToolKind::Foundation, "foundation.slab_pick_walls");
    let v = one(h.ground(&mut t, 12500.0, 2000.0));
    assert_eq!(v["kind"], "slab");
    let xs: Vec<f64> = v["outline"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|p| mm(&p["x"]))
        .collect();
    assert_eq!(xs.len(), 4, "{v}");
    assert!(
        xs.iter().all(|x| *x > 10000.0 && *x < 15000.0),
        "inside the walls: {xs:?}"
    );
    h.exec(serde_json::from_value::<AnyCommand>(v).expect("command"));
    let mut t = tool(ToolKind::Foundation, "foundation.slab_pick_walls");
    assert!(refused(h.ground(&mut t, 30_000.0, 0.0)).contains("not inside"));
}

/// Loads `pkg` and returns its first type.
fn load(h: &mut H, pkg: ferro_core::model::family::FamilyPackage) -> ElementId {
    let out = run(&mut h.s, "load_family", json!({ "family": pkg }));
    serde_json::from_value(out["types"][0].clone()).expect("a type")
}

#[test]
fn component_on_a_wall_places_the_armed_type_until_esc() {
    let (mut h, wall) = wall_h();
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    assert!(refused(on_wall(&h, &mut t, wall, 1500.0, 1000.0)).contains("Load a family"));
    let door = load(
        &mut h,
        ferro_core::model::family::basic_door().expect("door"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    let v = one(on_wall(&h, &mut t, wall, 1500.0, 1000.0));
    assert_eq!(v["command"], "place_family_instance");
    assert_eq!(eid(&v["type"]), Some(door));
    assert_eq!(eid(&v["host"]["element"]), Some(wall));
    let c = AnyCommand::from_tool("place_family_instance", &v).expect("round trip");
    h.exec(c);
    assert_eq!(
        h.s.doc()
            .elements()
            .filter(|e| e.as_family_instance().is_some())
            .count(),
        1
    );
    assert!(ToolKind::FamilyPlace.repeats(&ToolOptions::default()));
    // A wall family off a wall: refused.
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    assert!(refused(h.ground(&mut t, 100.0, 5000.0)).contains("wall"));
}

#[test]
fn component_typed_width_picks_or_creates_the_type_of_that_width() {
    let (mut h, wall) = wall_h();
    let door = load(
        &mut h,
        ferro_core::model::family::basic_door().expect("door"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    assert!(matches!(h.typed(&mut t, "1200"), Ok(ToolEvent::None)));
    let v = all(on_wall(&h, &mut t, wall, 1500.0, 0.0));
    assert_eq!(v.len(), 2, "create the type, then place it, in one step");
    assert_eq!(v[0]["command"], "create_family_type");
    assert_eq!(v[0]["name"], "1200 × 2100");
    assert!(near(mm(&v[0]["values"]["Width"]), 1200.0));
    assert_eq!(v[1]["type_name"], "1200 × 2100");
    for c in &v {
        let name = c["command"].as_str().expect("name").to_string();
        h.exec(AnyCommand::from_tool(&name, c).expect("round trip"));
    }
    let new = ferro_core::model::family_type::types_of(h.s.doc(), {
        let e = h.s.doc().get(door).expect("type");
        e.as_family_type().expect("family type").family
    })
    .iter()
    .find(|e| e.name.as_deref() == Some("1200 × 2100"))
    .map(|e| e.id)
    .expect("the 1200 type");
    // Still armed with 1200: the next click finds the type it made.
    let v = one(on_wall(&h, &mut t, wall, 4000.0, 0.0));
    assert_eq!(eid(&v["type"]), Some(new));
    // Typing the armed width again picks the original type.
    h.typed(&mut t, "w=900").expect("width");
    let v = one(on_wall(&h, &mut t, wall, 4000.0, 0.0));
    assert_eq!(eid(&v["type"]), Some(door));
    // Within VERTEX_TOL of 900 is still that type; past it is a new one.
    h.typed(&mut t, &format!("{}", 900.0 + VERTEX_TOL * 0.5))
        .expect("width");
    assert_eq!(
        eid(&one(on_wall(&h, &mut t, wall, 4000.0, 0.0))["type"]),
        Some(door)
    );
    h.typed(&mut t, &format!("{}", 900.0 + VERTEX_TOL * 4.0))
        .expect("width");
    assert_eq!(all(on_wall(&h, &mut t, wall, 4000.0, 0.0)).len(), 2);
}

#[test]
fn component_on_a_level_takes_the_level_space_rotation_and_typed_angle() {
    let mut h = h();
    let mut pkg = ferro_core::model::family::basic_door().expect("door");
    pkg.family.host = ferro_core::model::family::FamilyHost::Level;
    let ty = load(&mut h, pkg);
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    t.opts.family_type = Some(ty);
    let v = one(h.pt(&mut t, 1000.0, 2000.0, 3000.0));
    assert_eq!(
        eid(&v["level"]),
        Some(h.l2),
        "level from the point's height"
    );
    assert!(v.get("rotation").is_none() && v.get("host").is_none());
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    super::family_place::rotate_quarter(&mut t);
    let v = one(h.ground(&mut t, 0.0, 0.0));
    assert_eq!(eid(&v["level"]), Some(h.l1));
    let r = |v: &Value| v["rotation"].as_f64().unwrap_or(0.0);
    let deg = |d: f64| d.to_radians();
    assert!(
        near(r(&v), deg(90.0)),
        "Space turns 90° (radians in the command)"
    );
    AnyCommand::from_tool("place_family_instance", &v).expect("args");
    for _ in 0..3 {
        super::family_place::rotate_quarter(&mut t);
    }
    assert!(
        one(h.ground(&mut t, 0.0, 0.0)).get("rotation").is_none(),
        "4 × 90° = 0"
    );
    h.typed(&mut t, "<45").expect("angle");
    assert!(near(r(&one(h.ground(&mut t, 0.0, 0.0))), deg(45.0)));
    h.typed(&mut t, "r=30").expect("angle");
    assert!(near(r(&one(h.ground(&mut t, 0.0, 0.0))), deg(30.0)));
}

#[test]
fn component_along_a_wall_puts_its_back_on_the_face() {
    let (mut h, wall) = wall_h();
    let mut pkg = ferro_core::model::family::basic_door().expect("door");
    pkg.family.host = ferro_core::model::family::FamilyHost::Level;
    load(&mut h, pkg);
    let mut t = tool(ToolKind::FamilyPlace, "family_place.along_wall");
    // The face looks to -Y: local Y (facing) turns to -Y, a half turn.
    let v = one(on_wall(&h, &mut t, wall, 2000.0, 500.0));
    assert!(near(mm(&v["rotation"]), std::f64::consts::PI), "{v}");
    assert_eq!(eid(&v["level"]), Some(h.l1));
    assert!(near(p3(&v["point"]).x, 2000.0) && near(p3(&v["point"]).y, -100.0));
    let mut t = tool(ToolKind::FamilyPlace, "family_place.along_wall");
    assert!(refused(h.ground(&mut t, 0.0, 3000.0)).contains("wall face"));
}

#[test]
fn component_array_places_n_evenly_in_one_step() {
    let (mut h, wall) = wall_h();
    load(
        &mut h,
        ferro_core::model::family::basic_door().expect("door"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.array");
    h.typed(&mut t, "*3").expect("count");
    on_wall(&h, &mut t, wall, 1000.0, 0.0);
    let v = all(on_wall(&h, &mut t, wall, 5000.0, 0.0));
    let xs: Vec<f64> = v.iter().map(|c| p3(&c["point"]).x).collect();
    assert_eq!(xs, [1000.0, 3000.0, 5000.0]);
    assert!(v.iter().all(|c| eid(&c["host"]["element"]) == Some(wall)));
    for c in &v {
        h.exec(AnyCommand::from_tool("place_family_instance", c).expect("args"));
    }
    // Default 2; with a typed width the new type comes first.
    let mut t = tool(ToolKind::FamilyPlace, "family_place.array");
    t.opts.family_width = Some(1200.0);
    on_wall(&h, &mut t, wall, 1000.0, 0.0);
    let v = all(on_wall(&h, &mut t, wall, 5000.0, 0.0));
    assert_eq!(v.len(), 3);
    assert_eq!(v[0]["command"], "create_family_type");
}

#[test]
fn component_two_points_picks_or_creates_the_type_of_that_size() {
    let (mut h, wall) = wall_h();
    let door = load(
        &mut h,
        ferro_core::model::family::basic_door().expect("door"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.two_points");
    on_wall(&h, &mut t, wall, 1000.0, 0.0);
    let v = all(on_wall(&h, &mut t, wall, 1900.0, 2100.0));
    assert_eq!(v.len(), 1, "900 × 2100 exists: {v:?}");
    assert_eq!(eid(&v[0]["type"]), Some(door));
    assert!(near(p3(&v[0]["point"]).x, 1450.0));
    let mut t = tool(ToolKind::FamilyPlace, "family_place.two_points");
    on_wall(&h, &mut t, wall, 2200.0, 0.0);
    let v = all(on_wall(&h, &mut t, wall, 1000.0, 2200.0));
    assert_eq!(v[0]["name"], "1200 × 2200");
    assert!(near(mm(&v[0]["values"]["Height"]), 2200.0));
    for c in &v {
        let name = c["command"].as_str().expect("name").to_string();
        h.exec(AnyCommand::from_tool(&name, c).expect("round trip"));
    }
    // A window: the lower corner sets the offset above the wall's base.
    let win = load(
        &mut h,
        ferro_core::model::family::basic_window().expect("window"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.two_points");
    t.opts.family_type = Some(win);
    on_wall(&h, &mut t, wall, 3000.0, 900.0);
    let v = all(on_wall(&h, &mut t, wall, 4200.0, 2100.0));
    let place = v.last().expect("place");
    assert!(near(mm(&place["offset"]), 900.0), "{place}");
    let mut t = tool(ToolKind::FamilyPlace, "family_place.two_points");
    on_wall(&h, &mut t, wall, 3000.0, 0.0);
    assert!(refused(on_wall(&h, &mut t, wall, 3000.0, 2100.0)).contains("no width"));
}

#[test]
fn component_on_a_face_or_floor_host_turns_about_its_normal() {
    let mut h = h();
    let bx = h.box_at([0.0, 0.0, 0.0], [4000.0, 3000.0, 3000.0]);
    let body =
        h.s.doc()
            .get(bx)
            .and_then(|e| e.geometry())
            .cloned()
            .expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top face");
    let mut face = ferro_core::model::family::basic_door().expect("door");
    face.family.host = ferro_core::model::family::FamilyHost::Face;
    let face_ty = load(&mut h, face);
    let mut fs = snap_at(Point3::new(2000.0, 1500.0, 3000.0), SnapKind::OnFace);
    fs.element = Some(bx);
    fs.face = Some(top);
    fs.normal = Some(UnitVec3::Z);
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    t.opts.family_type = Some(face_ty);
    super::family_place::rotate_quarter(&mut t);
    let v = one(t.click(&h.ctx(Some(fs)), false));
    assert_eq!(eid(&v["host"]["element"]), Some(bx));
    assert_eq!(v["host"]["face"], serde_json::to_value(top).expect("face"));
    assert!(near(mm(&v["rotation"]), std::f64::consts::FRAC_PI_2), "{v}");
    assert!(refused(h.ground(&mut t, 0.0, 0.0)).contains("face"));
    // A floor family: the floor under the cursor hosts it.
    let floor = id(&run(
        &mut h.s,
        "create_floor",
        json!({"points": [[0, 5000], [4000, 5000], [4000, 9000], [0, 9000]]}),
    ));
    let mut fl = ferro_core::model::family::basic_door().expect("door");
    fl.family.host = ferro_core::model::family::FamilyHost::Floor;
    fl.family.name = "Floor Door".into();
    fl.family.uid = ferro_core::model::Uid(0xF100_D00E);
    let floor_ty = load(&mut h, fl);
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    t.opts.family_type = Some(floor_ty);
    let mut s = snap_at(Point3::new(2000.0, 7000.0, 0.0), SnapKind::OnFace);
    s.element = Some(floor);
    let v = one(t.click(&h.ctx(Some(s)), false));
    assert_eq!(eid(&v["host"]["element"]), Some(floor));
    assert!(v.get("rotation").is_none());
    let mut s = snap_at(Point3::new(2000.0, 1500.0, 3000.0), SnapKind::OnFace);
    s.element = Some(bx);
    assert!(refused(t.click(&h.ctx(Some(s)), false)).contains("floor"));
}

/// ADR 0012 §8 end to end: a real floor on Level 2, its top face hit by
/// the snap engine, and a level family clicked there while Level 1 is
/// active takes Level 2.
#[test]
fn component_on_a_level_2_floor_top_takes_level_2_not_the_active_level() {
    use ferro_snap::{snap, Projector, SnapScene, SnapSettings};
    struct Top;
    impl Projector for Top {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
        }
    }
    let mut h = h();
    let floor = id(&run(
        &mut h.s,
        "create_floor",
        json!({"points": [[0, 0], [4000, 0], [4000, 4000], [0, 4000]], "level": h.l2}),
    ));
    let mut pkg = ferro_core::model::family::basic_door().expect("door");
    pkg.family.host = ferro_core::model::family::FamilyHost::Level;
    let ty = load(&mut h, pkg);
    let scene = SnapScene::from_document(h.s.doc(), &[]);
    let at = Point3::new(2000.0, 1500.0, 0.0);
    let ray = Ray {
        origin: Point3::new(at.x, at.y, 100_000.0),
        dir: -UnitVec3::Z,
    };
    let cursor = Top.project(at).expect("projects");
    let s = snap(&scene, &ray, cursor, &Top, None, &SnapSettings::default()).expect("a snap");
    assert_eq!(s.kind, SnapKind::OnFace, "{s:?}");
    assert_eq!(s.element, Some(floor), "the floor's top face");
    assert!((s.point.z - 3000.0).abs() <= VERTEX_TOL, "{s:?}");
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    t.opts.family_type = Some(ty);
    let ctx = h.ctx(Some(s));
    assert_eq!(ctx.level.map(|l| l.0), Some(h.l1), "Level 1 is active");
    let v = one(t.click(&ctx, false));
    assert_eq!(eid(&v["level"]), Some(h.l2), "{v}");
    assert!(v.get("host").is_none(), "{v}");
    AnyCommand::from_tool("place_family_instance", &v).expect("args");
}

#[test]
fn component_space_and_angles_say_why_a_wall_family_does_not_turn() {
    let (mut h, wall) = wall_h();
    load(
        &mut h,
        ferro_core::model::family::basic_door().expect("door"),
    );
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    assert!(refused(h.typed(&mut t, "<45").expect("typed")).contains("follows its wall"));
    t.opts.family_rotation = 1.0;
    let v = one(on_wall(&h, &mut t, wall, 1500.0, 0.0));
    assert!(v.get("rotation").is_none(), "the wall decides: {v}");
}

// ---------------------------------------------------------- work planes

fn work_planes(h: &H) -> Vec<ElementId> {
    h.s.doc()
        .elements()
        .filter(|e| matches!(e.body, ferro_core::model::ElementBody::WorkPlane(_)))
        .map(|e| e.id)
        .collect()
}

/// A 4000 × 3000 floor on Level 1 rising 30° from its edge along X, and
/// its top face (normal tilted 30° off Z).
fn sloped_floor(h: &mut H) -> (ElementId, ferro_core::topo::FaceId, UnitVec3) {
    let f = id(&h.exec(
        ferro_core::ops::bim_commands::CreateFloor {
            points: vec![
                Point2::new(0.0, 0.0),
                Point2::new(4000.0, 0.0),
                Point2::new(4000.0, 3000.0),
                Point2::new(0.0, 3000.0),
            ],
            holes: Vec::new(),
            level: Some(h.l1),
            offset: Length::ZERO,
            floor_type: None,
            name: None,
            slope: Some(ferro_core::model::Slope {
                edge: 0,
                angle: Angle::from_deg(30.0),
            }),
        }
        .into(),
    ));
    let body =
        h.s.doc()
            .get(f)
            .and_then(|e| e.geometry())
            .expect("body")
            .clone();
    let top = body
        .face_ids()
        .find(|&k| body.face_normal(k).is_ok_and(|n| n.as_vec().z > 0.5))
        .expect("top face");
    let n = body.face_normal(top).expect("normal");
    (f, top, n)
}

fn click_face(
    h: &H,
    t: &mut ToolState,
    e: ElementId,
    face: ferro_core::topo::FaceId,
    n: UnitVec3,
    p: Point3,
) -> ToolEvent {
    let mut s = snap_at(p, SnapKind::OnFace);
    s.element = Some(e);
    s.face = Some(face);
    s.normal = Some(n);
    t.click(&h.ctx(Some(s)), false)
}

fn sketch_floor(h: &H, view: Option<ElementId>) -> Value {
    let mut t = tool(ToolKind::Floor, "floor.sketch");
    t.view = view;
    for (x, y) in [
        (500.0, 500.0),
        (3500.0, 500.0),
        (3500.0, 2500.0),
        (500.0, 2500.0),
    ] {
        h.ground(&mut t, x, y);
    }
    one(h.typed(&mut t, "").expect("finish"))
}

fn new_view(h: &mut H, name: &str) -> ElementId {
    id(&h.exec(
        AnyCommand::from_tool(
            "create_view",
            &json!({"view_type": "view_3d", "name": name}),
        )
        .expect("args"),
    ))
}

#[test]
fn work_plane_on_a_30_degree_face_carries_the_floor_sketch() {
    let mut h = h();
    let (f, top, n) = sloped_floor(&mut h);
    let on_top = Point3::new(2000.0, 1500.0, 1500.0 * 30f64.to_radians().tan());
    // Inferred planes (a sketch on the level) never create a work plane.
    let flat = sketch_floor(&h, None);
    assert!(
        flat["slope"].is_null() && near(mm(&flat["offset"]), 0.0),
        "{flat}"
    );
    assert!(work_planes(&h).is_empty());
    // The unsaved default view: nothing commits here, the app creates the
    // view with the picked host (work_plane_ux_tests).
    let mut t = tool(ToolKind::WorkPlane, "work_plane.face");
    assert!(matches!(
        click_face(&h, &mut t, f, top, n, on_top),
        ToolEvent::None
    ));
    assert!(t.work_plane_set);
    assert_eq!(
        t.work_plane_pending,
        Some(
            ferro_core::ops::work_plane_commands::WorkPlaneHostArgs::Face {
                element: f,
                face: top
            }
        )
    );
    assert!(work_planes(&h).is_empty());
    // A saved view: create_work_plane with the view.
    let view = new_view(&mut h, "3D");
    let mut t = tool(ToolKind::WorkPlane, "work_plane.face");
    t.view = Some(view);
    let v = one(click_face(&h, &mut t, f, top, n, on_top));
    assert_eq!(v["command"], "create_work_plane");
    assert_eq!(eid(&v["view"]), Some(view), "{v}");
    assert!(t.work_plane_set && t.work_plane_pending.is_none());
    h.exec(serde_json::from_value(v).expect("command"));
    let wps = work_planes(&h);
    assert_eq!(wps.len(), 1);
    let (_, plane) = work_plane::active(h.s.doc(), Some(view)).expect("active");
    // floor.sketch draws on it: a 30° floor whose top lies in the face plane.
    let v = sketch_floor(&h, Some(view));
    assert!(near(mm(&v["slope"]["angle"]).to_degrees(), 30.0), "{v}");
    let floor = id(&h.exec(serde_json::from_value(v).expect("command")));
    let body =
        h.s.doc()
            .get(floor)
            .and_then(|e| e.geometry())
            .expect("body");
    let on = body
        .vertices()
        .filter(|(_, p)| plane.signed_distance_to(*p).abs() <= 1e-6)
        .count();
    assert_eq!(on, 4, "the sketch's 4 corners lie in the face plane");
    // The same face again in that view is refused; nothing new.
    let mut t = tool(ToolKind::WorkPlane, "work_plane.face");
    t.view = Some(view);
    assert!(refused(click_face(&h, &mut t, f, top, n, on_top)).contains("already"));
    // Another view reuses the work plane: set_view.
    let view2 = new_view(&mut h, "3D 2");
    let mut t = tool(ToolKind::WorkPlane, "work_plane.face");
    t.view = Some(view2);
    let v = one(click_face(&h, &mut t, f, top, n, on_top));
    assert_eq!(v["command"], "set_view");
    assert_eq!(eid(&v["work_plane"]), Some(wps[0]));
    h.exec(serde_json::from_value(v).expect("command"));
    assert_eq!(work_planes(&h), wps);
    let v = sketch_floor(&h, Some(view2));
    assert!(near(mm(&v["slope"]["angle"]).to_degrees(), 30.0), "{v}");
    // Clear (`set_view` work_plane null) returns the view to its level.
    h.exec(
        AnyCommand::from_tool("set_view", &json!({"view": view2, "work_plane": null}))
            .expect("args"),
    );
    let v = sketch_floor(&h, Some(view2));
    assert!(v["slope"].is_null() && near(mm(&v["offset"]), 0.0), "{v}");
}

#[test]
fn work_plane_three_points_level_and_reference_plane() {
    let mut h = h();
    let view = new_view(&mut h, "3D");
    let keys: Vec<&str> = ToolKind::WorkPlane
        .methods()
        .iter()
        .map(|m| m.key)
        .collect();
    assert_eq!(
        keys,
        [
            "work_plane.level",
            "work_plane.reference_plane",
            "work_plane.face",
            "work_plane.points"
        ]
    );
    // Tab reaches 3 points after Face.
    let mut t = tool(ToolKind::WorkPlane, "work_plane.face");
    t.view = Some(view);
    assert_eq!(t.cycle_method(false), Some("work_plane.points"));
    // Three points on a 45° slope: a Free work plane in that plane.
    let (a, b, c) = (
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1000.0, 0.0, 0.0),
        Point3::new(0.0, 1000.0, 1000.0),
    );
    h.pt(&mut t, a.x, a.y, a.z);
    h.pt(&mut t, b.x, b.y, b.z);
    let v = one(h.pt(&mut t, c.x, c.y, c.z));
    assert_eq!(v["command"], "create_work_plane");
    assert!(v["host"]["points"].is_array(), "{v}");
    h.exec(serde_json::from_value(v).expect("command"));
    let wp = work_planes(&h)[0];
    let ferro_core::model::ElementBody::WorkPlane(w) = &h.s.doc().get(wp).expect("wp").body else {
        panic!("not a work plane");
    };
    assert!(matches!(
        w.host,
        ferro_core::model::work_plane::WorkPlaneHost::Free(_)
    ));
    let n = w.plane.normal().as_vec();
    assert!(
        near(n.z.abs(), 45f64.to_radians().cos()) && near(n.x, 0.0),
        "{n:?}"
    );
    for p in [a, b, c] {
        assert!(w.plane.signed_distance_to(p).abs() <= 1e-6);
    }
    // Three collinear picks are refused in the preview; nothing is created.
    let mut t = tool(ToolKind::WorkPlane, "work_plane.points");
    t.view = Some(view);
    h.pt(&mut t, 0.0, 5000.0, 0.0);
    h.pt(&mut t, 1000.0, 5000.0, 0.0);
    assert!(refused(h.pt(&mut t, 2000.0, 5000.0, 0.0)).contains("ferro.work_plane.degenerate"));
    assert!(!t.work_plane_set);
    assert_eq!(work_planes(&h).len(), 1);
    // Level: the level at or below the click.
    let mut t = tool(ToolKind::WorkPlane, "work_plane.level");
    t.view = Some(view);
    let v = one(h.pt(&mut t, 100.0, 100.0, 3200.0));
    assert_eq!(eid(&v["host"]["level"]), Some(h.l2), "{v}");
    // Reference plane: a click on one; elsewhere is refused.
    let rp = id(&h.exec(
        AnyCommand::from_tool(
            "create_reference_plane",
            &json!({"origin": {"x": 0, "y": -2000, "z": 0}, "normal": {"x": 0, "y": 1, "z": 0}}),
        )
        .expect("args"),
    ));
    let mut t = tool(ToolKind::WorkPlane, "work_plane.reference_plane");
    t.view = Some(view);
    assert!(refused(h.ground(&mut t, 50.0, 50.0)).contains("reference plane"));
    let mut s = snap_at(Point3::new(1000.0, -2000.0, 0.0), SnapKind::OnEdge);
    s.element = Some(rp);
    let v = one(t.click(&h.ctx(Some(s)), false));
    assert_eq!(eid(&v["host"]["reference_plane"]), Some(rp), "{v}");
}

#[test]
fn dimension_offset_is_measured_from_the_clicked_witness_points() {
    let mut h = h();
    let mut ids = vec![];
    for y in [0.0, 4000.0] {
        let c = AnyCommand::from_tool(
            "create_wall",
            &json!({"start": [0, y, 0], "end": [6000, y, 0], "height": 3000}),
        )
        .expect("args");
        ids.push(id(&h.exec(c)));
    }
    let mut t = tool(ToolKind::Dimension, "dimension.references");
    for (w, x, y) in [(ids[0], 3000.0, 100.0), (ids[1], 2000.0, 3900.0)] {
        let mut s = snap_at(Point3::new(x, y, 1000.0), SnapKind::OnFace);
        s.element = Some(w);
        t.click(&h.ctx(Some(s)), false);
    }
    // The line 1 m past the walls' end, 4 m from the first click.
    h.ground(&mut t, 7000.0, 2000.0);
    let ToolEvent::Commit(cmd) = h.finish(&mut t) else {
        panic!("nothing committed")
    };
    let out = h.exec(cmd);
    let dim = id(&out);
    let d = |h: &H| {
        h.s.doc()
            .get(dim)
            .and_then(|e| match &e.body {
                ferro_core::model::ElementBody::Dimension(d) => Some(d.clone()),
                _ => None,
            })
            .expect("dimension")
    };
    let first = d(&h);
    assert!(near(first.offset.mm().abs(), 4000.0), "{:?}", first.offset);
    let p = first.points();
    assert!(near(p[0].x, 3000.0) && near(p[1].x, 2000.0), "{p:?}");
    let seg = first.segments()[0];
    assert!(near(seg[0].x, 7000.0) && near(seg[1].x, 7000.0), "{seg:?}");
    // Moving the second wall keeps the witness points along the walls.
    h.exec(
        AnyCommand::from_tool(
            "move_elements",
            &json!({"elements": [ids[1]], "vector": [0, 500, 0]}),
        )
        .expect("args"),
    );
    let moved = d(&h);
    assert!(near(moved.values()[0], 4300.0), "{:?}", moved.values());
    assert!(near(moved.points()[1].x, 2000.0));
    // Past the wall's end the witness point stays on the wall.
    h.exec(
        AnyCommand::from_tool(
            "set_wall",
            &json!({"wall": ids[1], "start": [0, 4500, 0], "end": [1500, 4500, 0]}),
        )
        .expect("args"),
    );
    assert!(near(d(&h).points()[1].x, 1500.0), "{:?}", d(&h).points());
}

/// An inline valve: the packaged pipe union as a pipe accessory hosted
/// by `host` with its two connectors 300 mm apart along local x.
fn valve(h: &mut H, host: &str) -> ElementId {
    let mut v: Value = serde_json::from_str(include_str!(
        "../../../../library/standard/mep/pipe/union.ffa"
    ))
    .expect("union");
    let wp = host == "work_plane";
    v["family"]["host"] = json!(host);
    v["family"]["category"] = json!("pipe_accessories");
    v["family"]["name"] = json!(if wp { "Valve WP" } else { "Valve" });
    v["family"]["uid"] = json!(if wp {
        "01934d2c-0000-7000-8000-0000000a1b2d"
    } else {
        "01934d2c-0000-7000-8000-0000000a1b2c"
    });
    if let Some(m) = v["family"]["mep"].as_object_mut() {
        m.remove("part_type");
    }
    v["family"]["mep"]["connectors"][0]["origin"] = json!([-150.0, 0.0, 0.0]);
    v["family"]["mep"]["connectors"][1]["origin"] = json!([150.0, 0.0, 0.0]);
    let pkg: ferro_core::model::family::FamilyPackage = serde_json::from_value(v).expect("package");
    load(h, pkg)
}

#[test]
fn component_snap_into_a_level_pipe_splits_it_at_any_height() {
    let mut h = h();
    let ty = valve(&mut h, "level");
    for (deg, far, z) in [
        (0.0_f64, 0.0, 0.0),
        (30.0, 0.0, 3000.0),
        (45.0, 5.0e6, 3000.0),
    ] {
        let (sin, cos) = deg.to_radians().sin_cos();
        let y0 = 10_000.0 * deg;
        let at = |u: f64| Point3::new(far + u * cos, y0 + u * sin, z);
        let out = run(
            &mut h.s,
            "create_pipe",
            json!({"level": h.l1, "points": [at(0.0), at(4000.0)], "size": {"diameter": 50}}),
        );
        let pipe: ElementId = serde_json::from_value(out["curves"][0].clone()).expect("pipe");
        let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
        t.opts.family_type = Some(ty);
        // Clicked 40 mm off the axis: the valve still sits on it.
        let mut s = snap_at(
            at(2000.0) + Vec3::new(-40.0 * sin, 40.0 * cos, 0.0),
            SnapKind::OnEdge,
        );
        s.element = Some(pipe);
        let v = one(t.click(&h.ctx(Some(s)), false));
        assert_eq!(v["connect"][0]["target"]["element"], json!(pipe), "{v}");
        assert_eq!(v["connect"][1]["connector"], 1);
        assert!(
            p3(&v["point"]).distance_to(at(2000.0)) < 1e-6,
            "{deg}°: {v}"
        );
        let r = v["rotation"].as_f64().unwrap_or(0.0);
        assert!(near(r, deg.to_radians()), "{deg}°: {r}");
        let before = h.s.doc().elements().count();
        h.exec(AnyCommand::from_tool("place_family_instance", &v).expect("args"));
        // The valve plus the far half of the pipe, in one undo step.
        assert_eq!(h.s.doc().elements().count(), before + 2, "{deg}°: split");
        h.s.undo().expect("undo");
        assert_eq!(h.s.doc().elements().count(), before);
        h.s.redo().expect("redo");
    }
    // A sloped run needs a work-plane family: refused with a message.
    let out = run(
        &mut h.s,
        "create_pipe",
        json!({"level": h.l1, "points": [[0, -9000, 0], [4000, -9000, 400]], "size": {"diameter": 50}}),
    );
    let sloped: ElementId = serde_json::from_value(out["curves"][0].clone()).expect("pipe");
    let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
    t.opts.family_type = Some(ty);
    let mut s = snap_at(Point3::new(2000.0, -9000.0, 200.0), SnapKind::OnEdge);
    s.element = Some(sloped);
    assert!(refused(t.click(&h.ctx(Some(s)), false)).contains("work-plane based"));
}

#[test]
fn component_snap_into_a_sloped_pipe_tilts_a_work_plane_accessory_on_its_axis() {
    let mut h = h();
    let ty = valve(&mut h, "work_plane");
    for (k, (deg, far)) in [(0.0_f64, 0.0), (30.0, 5.0e6), (45.0, -5.0e6)]
        .into_iter()
        .enumerate()
    {
        let (sin, cos) = deg.to_radians().sin_cos();
        let y0 = far + 20_000.0 * k as f64;
        // A 4 m DN 50 pipe falling 2 %, along `deg` in plan.
        let at = |u: f64| Point3::new(far + u * cos, y0 + u * sin, 3000.0 - 0.02 * u);
        let out = run(
            &mut h.s,
            "create_pipe",
            json!({"level": h.l1, "points": [at(0.0), at(4000.0)], "size": {"diameter": 50}}),
        );
        let pipe: ElementId = serde_json::from_value(out["curves"][0].clone()).expect("pipe");
        let axis = (at(1.0) - at(0.0)).normalize().expect("axis").as_vec();
        let mut t = tool(ToolKind::FamilyPlace, "family_place.single");
        t.opts.family_type = Some(ty);
        // Clicked 40 mm off the axis in plan: the valve still sits on it.
        let mut s = snap_at(
            at(2000.0) + Vec3::new(-40.0 * sin, 40.0 * cos, 0.0),
            SnapKind::OnEdge,
        );
        s.element = Some(pipe);
        let v = one(t.click(&h.ctx(Some(s)), false));
        assert!(v.get("host").is_none(), "{deg}°: hostless {v}");
        let up = p3(&v["up"]).to_vec();
        assert!(up.dot(axis).abs() < 1e-9 && up.z > 0.9, "{deg}°: up {up:?}");
        assert!(
            p3(&v["point"]).distance_to(at(2000.0)) < 1e-6,
            "{deg}° at {far}: on the axis {v}"
        );
        let before = h.s.doc().elements().count();
        let depth = h.s.undo_depth();
        h.exec(AnyCommand::from_tool("place_family_instance", &v).expect("args"));
        assert_eq!(h.s.doc().elements().count(), before + 2, "{deg}°: split");
        assert_eq!(h.s.undo_depth(), depth + 1, "{deg}°: one undo step");
        let placed =
            h.s.doc()
                .elements()
                .filter(|e| e.as_family_instance().is_some())
                .last()
                .expect("valve");
        let cs = ferro_core::model::mep::connectors_of(h.s.doc(), placed);
        for (c, q) in cs.iter().zip([-150.0, 150.0]) {
            assert!(
                c.origin.distance_to(at(2000.0) + axis * q) < 1e-6,
                "{deg}° at {far}: connector on the axis"
            );
        }
        for c in 0..2 {
            let to = ferro_core::model::mep::resolve::connected_to(h.s.doc(), placed.id, c);
            assert_eq!(to.len(), 1, "{deg}°: connector {c} joined to a half");
        }
        h.s.undo().expect("undo");
        assert_eq!(h.s.doc().elements().count(), before);
        h.s.redo().expect("redo");
    }
}

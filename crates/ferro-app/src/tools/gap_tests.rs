//! The SketchUp tool gaps (M7-24.10): each tool driven by clicks and typed
//! values, and its command run on a real session.

use super::*;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;

fn session() -> Session {
    Session::new(Document::new("Gaps"), Box::new(SequentialIds::new(1)))
}

fn run(s: &mut Session, tool: &str, args: serde_json::Value) -> serde_json::Value {
    let cmd = AnyCommand::from_tool(tool, &args).expect("command");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

fn boxed(s: &mut Session, x: f64) -> ElementId {
    let o = run(
        s,
        "create_box",
        serde_json::json!({"origin": [x, 0, 0], "width": 1000, "depth": 1000, "height": 1000}),
    );
    serde_json::from_value(o["element"].clone()).expect("id")
}

fn ground_snap(p: Point3) -> SnapResult {
    SnapResult {
        point: p,
        kind: SnapKind::Ground,
        element: None,
        face: None,
        normal: None,
        edge_dir: None,
    }
}

fn ctx<'a>(doc: &'a Document, sel: &'a HashSet<ElementId>, s: SnapResult) -> ToolCtx<'a> {
    ToolCtx {
        doc,
        snap: Some(s),
        ray: Ray {
            origin: Point3::new(s.point.x, s.point.y, s.point.z + 10_000.0),
            dir: -UnitVec3::Z,
        },
        selection: sel,
        level: None,
        copy: false,
        near_first_px: None,
        material: None,
        editing: None,
        sub: &[],
        connector: None,
        frame: None,
    }
}

fn p(x: f64, y: f64) -> Point3 {
    Point3::new(x, y, 0.0)
}

fn commit(ev: ToolEvent) -> AnyCommand {
    match ev {
        ToolEvent::Commit(c) => c,
        ToolEvent::Message(m) => panic!("message: {m}"),
        _ => panic!("no commit"),
    }
}

fn execute(s: &mut Session, c: AnyCommand) {
    s.execute(c, &ExecContext::user()).expect("command runs");
}

#[test]
fn tab_cycles_rectangle_and_polygon_variants_and_keeps_them() {
    let mut t = ToolState::new(ToolKind::Rectangle);
    assert!(ToolKind::Rectangle.tab_cycles() && ToolKind::Polygon.tab_cycles());
    assert!(!ToolKind::Circle.tab_cycles() && !ToolKind::Freehand.tab_cycles());
    assert_eq!(t.cycle_method(false), Some("rectangle.rotated"));
    assert!(t
        .prompt()
        .starts_with("Rotated, 3 points (2/2, Tab: next method)"));
    assert_eq!(t.cycle_method(false), Some("rectangle.corners"));
    assert_eq!(t.cycle_method(true), Some("rectangle.rotated"));
    let mut poly = ToolState::new(ToolKind::Polygon);
    assert!(poly.set_method_key("polygon.circumscribed"));
    assert!(!poly.set_method_key("rectangle.rotated"));
    assert_eq!(poly.variant().map(|v| v.key), Some("polygon.circumscribed"));
    assert_eq!(
        poly.fresh().variant().map(|v| v.key),
        Some("polygon.circumscribed")
    );
    assert_eq!(ToolState::new(ToolKind::Line).cycle_method(false), None);
}

#[test]
fn rotated_rectangle_by_three_clicks_draws_a_turned_face() {
    let mut s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Rectangle);
    t.cycle_method(false);
    let doc = s.doc().clone();
    for q in [p(0.0, 0.0), p(3000.0, 3000.0)] {
        assert!(matches!(
            t.click(&ctx(&doc, &none, ground_snap(q)), false),
            ToolEvent::None
        ));
    }
    let c = ctx(&doc, &none, ground_snap(p(2000.0, 4000.0)));
    assert!(t.preview(&c).is_some(), "ghost before the third click");
    let cmd = commit(t.click(&c, false));
    let AnyCommand::CreatePolygon(cp) = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(cp.points.len(), 4);
    let e1 = cp.points[1] - cp.points[0];
    assert!((e1.length() - 3000.0 * 2f64.sqrt()).abs() < 1e-6 || e1.x.abs() > 1.0);
    assert!(!t.is_active());
    execute(&mut s, cmd);
}

#[test]
fn rotated_rectangle_typed_length_and_depth() {
    let s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Rectangle);
    t.set_method_key("rectangle.rotated");
    let doc = s.doc().clone();
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    let toward = ctx(&doc, &none, ground_snap(p(1000.0, 1000.0)));
    assert!(matches!(t.typed("2000", &toward), Ok(ToolEvent::None)));
    let side = ctx(&doc, &none, ground_snap(p(0.0, 2000.0)));
    let cmd = commit(t.typed("500", &side).expect("typed"));
    let AnyCommand::CreatePolygon(cp) = cmd else {
        panic!("not a polygon")
    };
    let e1 = (cp.points[1] - cp.points[0]).length();
    let e2 = (cp.points[2] - cp.points[1]).length();
    let (mut a, mut b) = (e1, e2);
    if a < b {
        std::mem::swap(&mut a, &mut b);
    }
    assert!(
        (a - 2000.0).abs() < 1e-6 && (b - 500.0).abs() < 1e-6,
        "{e1} × {e2}"
    );
}

#[test]
fn regular_polygon_takes_typed_sides_and_radius() {
    let mut s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Polygon);
    t.set_method_key("polygon.inscribed");
    let doc = s.doc().clone();
    let c0 = ctx(&doc, &none, ground_snap(p(0.0, 0.0)));
    assert!(matches!(t.typed("8s", &c0), Ok(ToolEvent::Message(_))));
    t.click(&c0, false);
    let c1 = ctx(&doc, &none, ground_snap(p(0.0, 800.0)));
    let cmd = commit(t.typed("1000", &c1).expect("radius"));
    let AnyCommand::CreatePolygon(cp) = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(cp.points.len(), 8);
    assert!(cp
        .points
        .iter()
        .all(|q| (q.distance_to(p(0.0, 0.0)) - 1000.0).abs() < 1e-6));
    assert!(
        cp.points[0].distance_to(p(0.0, 1000.0)) < 1e-6,
        "first corner toward the cursor"
    );
    execute(&mut s, cmd);
    // The sides stay for the next polygon.
    t.click(&c0, false);
    let cmd = commit(t.click(&c1, false));
    let AnyCommand::CreatePolygon(cp) = cmd else {
        panic!("not a polygon")
    };
    assert_eq!(cp.points.len(), 8);
}

#[test]
fn points_polygon_refuses_ns() {
    let s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Polygon);
    let doc = s.doc().clone();
    assert!(t
        .typed("6s", &ctx(&doc, &none, ground_snap(p(0.0, 0.0))))
        .is_err());
}

#[test]
fn circle_takes_typed_segments() {
    let mut s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Circle);
    let doc = s.doc().clone();
    let c0 = ctx(&doc, &none, ground_snap(p(0.0, 0.0)));
    assert!(matches!(t.typed("12s", &c0), Ok(ToolEvent::Message(_))));
    assert!(
        t.typed("2s", &c0).is_err(),
        "2s is a length error, not a count"
    );
    t.click(&c0, false);
    let cmd = commit(t.typed("500", &c0).expect("radius"));
    let AnyCommand::CreateCircle(cc) = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(cc.segments, Some(12));
    execute(&mut s, cmd);
}

#[test]
fn freehand_in_space_closes_into_a_face() {
    let mut s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Freehand);
    let doc = s.doc().clone();
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    for i in 1..=40 {
        let a = i as f64 / 40.0 * std::f64::consts::PI * 1.5;
        t.track(&ctx(
            &doc,
            &none,
            ground_snap(p(1000.0 * a.cos() - 1000.0, 1000.0 * a.sin())),
        ));
    }
    assert!(
        t.is_active()
            && t.rubber_band(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))))
                .len()
                > 3
    );
    let cmd = commit(t.click(&ctx(&doc, &none, ground_snap(p(-1000.0, -1000.0))), false));
    let AnyCommand::CreatePolygon(cp) = &cmd else {
        panic!("{cmd:?}")
    };
    assert!(cp.points.len() >= 6, "{}", cp.points.len());
    execute(&mut s, cmd);
    assert!(!t.is_active());
}

#[test]
fn freehand_too_short_is_refused() {
    let s = session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Freehand);
    let doc = s.doc().clone();
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    let ev = t.click(&ctx(&doc, &none, ground_snap(p(5.0, 0.0))), false);
    assert!(matches!(ev, ToolEvent::Message(_)));
    assert!(!t.is_active());
}

#[test]
fn freehand_edge_to_edge_on_a_form_face_splits_it() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let body = doc.get(bx).and_then(|e| e.geometry()).expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top face");
    let faces_before = body.face_ids().count();
    let on_top = |x: f64, y: f64| SnapResult {
        point: Point3::new(x, y, 1000.0),
        kind: SnapKind::OnFace,
        element: Some(bx),
        face: Some(top),
        normal: Some(UnitVec3::Z),
        edge_dir: None,
    };
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Freehand);
    t.click(&ctx(&doc, &none, on_top(0.0, 500.0)), false);
    for i in 1..20 {
        let x = i as f64 * 50.0;
        t.track(&ctx(
            &doc,
            &none,
            on_top(x, 500.0 + 150.0 * (x / 160.0).sin()),
        ));
    }
    let cmd = commit(t.click(&ctx(&doc, &none, on_top(1000.0, 500.0)), false));
    let AnyCommand::ImprintFace(im) = &cmd else {
        panic!("{cmd:?}")
    };
    assert!(!im.closed, "ends on the face's edges: an open split");
    execute(&mut s, cmd);
    let after = s.doc().get(bx).and_then(|e| e.geometry()).expect("body");
    assert_eq!(after.face_ids().count(), faces_before + 1);
}

#[test]
fn paint_shift_replaces_a_material_everywhere_and_ctrl_samples_it() {
    let mut s = session();
    let boxes = [
        boxed(&mut s, 0.0),
        boxed(&mut s, 2000.0),
        boxed(&mut s, 4000.0),
    ];
    let mat = |s: &mut Session, name: &str| -> ElementId {
        let o = run(
            s,
            "create_material",
            serde_json::json!({"name": name, "color": "#a05030"}),
        );
        serde_json::from_value(o["element"].clone()).expect("id")
    };
    let (brick, wood) = (mat(&mut s, "Brick"), mat(&mut s, "Wood"));
    for b in &boxes[..2] {
        execute(
            &mut s,
            SetParameter {
                element: *b,
                key: keys::MATERIAL.into(),
                value: ParamValue::ElementRef(brick),
            }
            .into(),
        );
    }
    let doc = s.doc().clone();
    let none = HashSet::new();
    let on = |e: ElementId| SnapResult {
        point: p(0.0, 0.0),
        kind: SnapKind::OnFace,
        element: Some(e),
        face: None,
        normal: None,
        edge_dir: None,
    };
    let mut t = ToolState::new(ToolKind::Paint);
    let mut c = ctx(&doc, &none, on(boxes[0]));
    c.material = Some(wood);
    let ToolEvent::CommitAll(cmds) = t.click(&c, true) else {
        panic!("Shift click paints all")
    };
    assert_eq!(cmds.len(), 2, "both brick boxes, not the third");
    let mut c = ctx(&doc, &none, on(boxes[1]));
    c.copy = true;
    assert!(matches!(t.click(&c, false), ToolEvent::SetMaterial(m) if m == brick));
    let mut c = ctx(&doc, &none, on(boxes[2]));
    c.copy = true;
    assert!(
        matches!(t.click(&c, false), ToolEvent::Message(_)),
        "nothing to sample"
    );
    for c in cmds {
        execute(&mut s, c);
    }
    let doc = s.doc();
    assert!(boxes[..2]
        .iter()
        .all(|b| shapes::material_of(doc, *b) == Some(wood)));
}

#[test]
fn tape_rescales_the_selected_forms_by_a_typed_length() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let sel: HashSet<ElementId> = [bx].into_iter().collect();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Tape);
    t.click(&ctx(&doc, &sel, ground_snap(p(0.0, 0.0))), false);
    // From a point the second click places a guide point.
    assert!(matches!(
        t.click(&ctx(&doc, &sel, ground_snap(p(1000.0, 0.0))), false),
        ToolEvent::Commit(AnyCommand::CreateReferencePoint(_))
    ));
    assert!(
        t.typed("2000", &ctx(&doc, &none, ground_snap(p(0.0, 0.0))))
            .is_err(),
        "no Form"
    );
    let cmd = commit(
        t.typed("2000", &ctx(&doc, &sel, ground_snap(p(0.0, 0.0))))
            .expect("typed"),
    );
    let AnyCommand::ScaleElements(sc) = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(sc.factor, Some(2.0));
    execute(&mut s, cmd);
    let body = s.doc().get(bx).and_then(|e| e.geometry()).expect("body");
    assert!(body
        .vertices()
        .any(|(_, q)| q.distance_to(Point3::new(2000.0, 2000.0, 2000.0)) < 1e-6));
}

#[test]
fn flip_along_mirrors_about_the_selection_centre() {
    let mut s = session();
    let bx = boxed(&mut s, 1000.0);
    let doc = s.doc().clone();
    assert!(flip_along(&doc, &[], 0, None).is_err());
    assert!(flip_along(&doc, &[bx], 3, None).is_err());
    let cmd = flip_along(&doc, &[bx], 0, None).expect("flip");
    let AnyCommand::MirrorElements(m) = &cmd else {
        panic!("{cmd:?}")
    };
    let plane = m.plane.expect("plane");
    assert!(plane.point.distance_to(Point3::new(1500.0, 500.0, 500.0)) < 1e-6);
    assert_eq!(plane.normal, Vec3::X);
    assert!(!m.copy);
    execute(&mut s, cmd);
    let body = s.doc().get(bx).and_then(|e| e.geometry()).expect("body");
    let xs: Vec<f64> = body.vertices().map(|(_, q)| q.x).collect();
    assert!(
        xs.iter()
            .all(|x| (1000.0 - 1e-6..=2000.0 + 1e-6).contains(x)),
        "stays in place"
    );
}

#[test]
fn tape_from_an_edge_places_a_parallel_guide_and_ctrl_only_measures() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let none = HashSet::new();
    let edge = SnapResult {
        point: Point3::new(500.0, 0.0, 1000.0),
        kind: SnapKind::OnEdge,
        element: Some(bx),
        face: None,
        normal: None,
        edge_dir: Some(UnitVec3::X),
    };
    let mut t = ToolState::new(ToolKind::Tape);
    t.click(&ctx(&doc, &none, edge), false);
    let cmd = commit(
        t.typed(
            "750",
            &ctx(&doc, &none, ground_snap(Point3::new(800.0, 400.0, 1000.0))),
        )
        .expect("typed"),
    );
    let AnyCommand::CreateReferenceLine(l) = &cmd else {
        panic!("{cmd:?}")
    };
    assert_eq!(l.direction, Some(Vec3::X));
    assert!(
        l.origin
            .unwrap()
            .distance_to(Point3::new(500.0, 750.0, 1000.0))
            < 1e-6,
        "{l:?}"
    );
    execute(&mut s, cmd);
    // Ctrl at the second click measures only.
    t.click(&ctx(&doc, &none, edge), false);
    let mut c = ctx(&doc, &none, ground_snap(p(500.0, 900.0)));
    c.copy = true;
    assert!(matches!(t.click(&c, false), ToolEvent::Message(_)));
}

#[test]
fn protractor_places_an_angle_guide_by_click_or_typed_angle() {
    let mut s = session();
    let doc = s.doc().clone();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Protractor);
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    t.click(&ctx(&doc, &none, ground_snap(p(1000.0, 0.0))), false);
    let c = ctx(&doc, &none, ground_snap(p(707.0, 714.0)));
    assert!(t.measurement(&c).starts_with("45"), "{}", t.measurement(&c));
    let cmd = commit(t.click(&c, false));
    let AnyCommand::CreateReferenceLine(l) = &cmd else {
        panic!("{cmd:?}")
    };
    let d = l.direction.unwrap();
    assert!((d.x - d.y).abs() < 1e-9 && d.x > 0.0, "45°: {d:?}");
    execute(&mut s, cmd);
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    t.click(&ctx(&doc, &none, ground_snap(p(0.0, 1000.0))), false);
    let cmd = commit(
        t.typed("90", &ctx(&doc, &none, ground_snap(p(5.0, 5.0))))
            .expect("angle"),
    );
    let AnyCommand::CreateReferenceLine(l) = cmd else {
        panic!("a line")
    };
    let d = l.direction.unwrap();
    assert!(
        (d.x + 1.0).abs() < 1e-9,
        "90° counter-clockwise from +Y is -X: {d:?}"
    );
    assert!(!t.is_active());
}

/// The top face of box `bx` (1 m, at the origin) and a snap on it at `(x, y)`.
fn on_top_of(doc: &Document, bx: ElementId) -> (FaceId, impl Fn(f64, f64, SnapKind) -> SnapResult) {
    let body = doc.get(bx).and_then(|e| e.geometry()).expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top face");
    let snap = move |x: f64, y: f64, kind: SnapKind| SnapResult {
        point: Point3::new(x, y, 1000.0),
        kind,
        element: Some(bx),
        face: Some(top),
        normal: Some(UnitVec3::Z),
        edge_dir: None,
    };
    (top, snap)
}

#[test]
fn arc_edge_to_edge_on_a_face_is_one_curve_edge() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let faces = doc.get(bx).and_then(|e| e.geometry()).unwrap().face_count();
    let (_, on) = on_top_of(&doc, bx);
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Arc);
    t.click(&ctx(&doc, &none, on(0.0, 300.0, SnapKind::OnFace)), false);
    t.click(
        &ctx(&doc, &none, on(1000.0, 300.0, SnapKind::OnFace)),
        false,
    );
    let cmd = commit(t.click(&ctx(&doc, &none, on(500.0, 600.0, SnapKind::OnFace)), false));
    let AnyCommand::ImprintFace(im) = &cmd else {
        panic!("{cmd:?}")
    };
    assert!(
        im.points.is_empty() && im.curves.is_some(),
        "a curve, not a polyline"
    );
    execute(&mut s, cmd);
    let body = s.doc().get(bx).and_then(|e| e.geometry()).unwrap();
    assert_eq!(body.face_count(), faces + 1, "the face is split");
    assert_eq!(body.curve_edges().count(), 1, "one curve edge");
    // Picking any facet picks the whole arc.
    let (_, ce) = body.curve_edges().next().unwrap();
    let facet = ce.edges[ce.edges.len() / 2];
    let picked = sub::expand(s.doc(), bx, &[SubPick::Edge(facet)]);
    assert_eq!(picked.len(), ce.edges.len());
    assert_eq!(sub::name_in(s.doc(), bx, SubPick::Edge(facet)), "Arc");
    // Hovering a vertex between two facets of the arc picks the arc.
    let a = body
        .edges()
        .find(|(e, _, _)| *e == facet)
        .map(|(_, a, _)| a)
        .unwrap();
    let hover = SnapResult {
        point: a,
        kind: SnapKind::Endpoint,
        element: Some(bx),
        face: None,
        normal: None,
        edge_dir: None,
    };
    let c = sub::candidates(s.doc(), bx, &hover);
    assert!(
        matches!(c.first(), Some(SubPick::Edge(e)) if ce.edges.contains(e)),
        "{c:?}"
    );
}

#[test]
fn arc_variants_cycle_and_pie_and_three_point_draw() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let (_, on) = on_top_of(&doc, bx);
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Arc);
    assert_eq!(t.cycle_method(false), Some("arc.three_point"));
    assert_eq!(t.cycle_method(false), Some("arc.pie"));
    // Pie inside the top: centre, start, end → a closed imprint (inner face).
    t.click(&ctx(&doc, &none, on(500.0, 500.0, SnapKind::OnFace)), false);
    t.click(&ctx(&doc, &none, on(800.0, 500.0, SnapKind::OnFace)), false);
    let cmd = commit(t.click(&ctx(&doc, &none, on(500.0, 900.0, SnapKind::OnFace)), false));
    let AnyCommand::ImprintFace(im) = &cmd else {
        panic!("{cmd:?}")
    };
    assert!(im.closed && im.curves.as_ref().is_some_and(|c| c.curves().len() == 3));
    execute(&mut s, cmd);
    assert_eq!(
        s.doc()
            .get(bx)
            .and_then(|e| e.geometry())
            .unwrap()
            .curve_edges()
            .count(),
        1
    );
    // 3-Point on the ground: arc and chord make a face.
    let doc = s.doc().clone();
    let mut t = ToolState::new(ToolKind::Arc);
    t.set_method_key("arc.three_point");
    t.click(&ctx(&doc, &none, ground_snap(p(3000.0, 0.0))), false);
    t.click(&ctx(&doc, &none, ground_snap(p(3500.0, 400.0))), false);
    let cmd = commit(t.click(&ctx(&doc, &none, ground_snap(p(4000.0, 0.0))), false));
    assert!(matches!(cmd, AnyCommand::CreatePolygon(_)), "{cmd:?}");
    execute(&mut s, cmd);
}

fn with_frame<'a>(c: ToolCtx<'a>, f: Option<ferro_core::geom::Plane>) -> ToolCtx<'a> {
    ToolCtx { frame: f, ..c }
}

fn axes_event(ev: ToolEvent) -> ferro_core::geom::Plane {
    match ev {
        ToolEvent::Axes(f) => f,
        ToolEvent::Message(m) => panic!("message: {m}"),
        _ => panic!("no axes"),
    }
}

#[test]
fn ux_axes_rotated_then_rectangle_aligns() {
    let mut s = session();
    let none = HashSet::new();
    let doc = s.doc().clone();
    let (c30, s30) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let o = p(1000.0, 500.0);
    // Axes: origin, a point on red at 30°, a point toward green.
    let mut axes = ToolState::new(ToolKind::Axes);
    assert!(axes.prompt().contains("Click the origin"));
    for q in [o, o + Vec3::new(c30, s30, 0.0) * 2000.0] {
        assert!(matches!(
            axes.click(&ctx(&doc, &none, ground_snap(q)), false),
            ToolEvent::None
        ));
    }
    assert_eq!(axes.anchor(), Some(o + Vec3::new(c30, s30, 0.0) * 2000.0));
    let green = o + Vec3::new(-s30, c30, 0.0) * 1500.0 + Vec3::new(c30, s30, 0.0) * 300.0;
    let f = axes_event(axes.click(&ctx(&doc, &none, ground_snap(green)), false));
    assert!(f
        .x_axis()
        .as_vec()
        .is_almost_equal(Vec3::new(c30, s30, 0.0)));
    assert!(
        f.normal().as_vec().is_almost_equal(Vec3::Z),
        "green squared to red"
    );
    assert!(!axes.is_active(), "ready for another frame");
    // Rectangle in the turned frame: its sides run along red and green.
    let mut r = ToolState::new(ToolKind::Rectangle);
    let at = |q: Point3| with_frame(ctx(&doc, &none, ground_snap(q)), Some(f));
    r.click(&at(o), false);
    let corner = o + f.x_axis().as_vec() * 3000.0 + f.y_axis().as_vec() * 2000.0;
    let cmd = commit(r.click(&at(corner), false));
    let AnyCommand::CreatePolygon(cp) = &cmd else {
        panic!("{cmd:?}")
    };
    let sides: Vec<Vec3> = (0..4)
        .map(|i| cp.points[(i + 1) % 4] - cp.points[i])
        .collect();
    for e in &sides {
        let along = e.cross(f.x_axis().as_vec()).length() < 1e-6;
        let across = e.cross(f.y_axis().as_vec()).length() < 1e-6;
        assert!(along || across, "side {e:?} not on the frame");
    }
    let mut lens: Vec<f64> = sides.iter().map(|e| e.length()).collect();
    lens.sort_by(f64::total_cmp);
    assert!(
        (lens[0] - 2000.0).abs() < 1e-6 && (lens[3] - 3000.0).abs() < 1e-6,
        "{lens:?}"
    );
    execute(&mut s, cmd);
    // Typed width,depth follows the frame too.
    r.click(&at(o), false);
    let cmd = commit(r.typed("4000,1000", &at(corner)).expect("typed"));
    let AnyCommand::CreatePolygon(cp) = &cmd else {
        panic!("{cmd:?}")
    };
    let e = cp.points[1] - cp.points[0];
    assert!(
        e.cross(f.x_axis().as_vec()).length() < 1e-6
            || e.cross(f.y_axis().as_vec()).length() < 1e-6
    );
    // Model axes again (Reset Axes): the plain rectangle command.
    let mut r = ToolState::new(ToolKind::Rectangle);
    r.click(&ctx(&doc, &none, ground_snap(o)), false);
    let cmd = commit(r.click(
        &ctx(&doc, &none, ground_snap(o + Vec3::new(3000.0, 2000.0, 0.0))),
        false,
    ));
    assert!(matches!(cmd, AnyCommand::CreateRectangle(_)), "{cmd:?}");
}

#[test]
fn axes_align_to_face_and_refusals() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let none = HashSet::new();
    let (top, on) = on_top_of(&doc, bx);
    let mut axes = ToolState::new(ToolKind::Axes);
    assert!(axes.set_method_key("axes.face"));
    assert!(axes.prompt().contains("Click a face"));
    // Off a face: a message, no frame.
    assert!(matches!(
        axes.click(&ctx(&doc, &none, ground_snap(p(-3000.0, 0.0))), false),
        ToolEvent::Message(_)
    ));
    // On the top's edge along Y: red along that edge, blue up.
    let mut e = on(0.0, 500.0, SnapKind::OnEdge);
    e.edge_dir = Some(UnitVec3::Y);
    let f = axes_event(axes.click(&ctx(&doc, &none, e), false));
    assert!(f.x_axis().as_vec().is_almost_equal(Vec3::Y));
    assert!(f.normal().as_vec().is_almost_equal(Vec3::Z));
    assert!((f.origin().z - 1000.0).abs() < 1e-6);
    let _ = top;
    // Three picks with green on the red line: refused.
    let mut axes = ToolState::new(ToolKind::Axes);
    axes.click(&ctx(&doc, &none, ground_snap(p(0.0, 0.0))), false);
    axes.click(&ctx(&doc, &none, ground_snap(p(1000.0, 0.0))), false);
    assert!(matches!(
        axes.click(&ctx(&doc, &none, ground_snap(p(3000.0, 0.0))), false),
        ToolEvent::Message(_)
    ));
}

#[test]
fn flip_along_follows_the_axis_frame() {
    let mut s = session();
    let bx = boxed(&mut s, 0.0);
    let doc = s.doc().clone();
    let a = 30f64.to_radians();
    let f = ferro_core::geom::Plane::from_frame(
        Point3::ORIGIN,
        Vec3::new(a.cos(), a.sin(), 0.0),
        Vec3::new(-a.sin(), a.cos(), 0.0),
    )
    .unwrap();
    let cmd = flip_along(&doc, &[bx], 0, Some(&f)).expect("flip");
    let AnyCommand::MirrorElements(m) = &cmd else {
        panic!("{cmd:?}")
    };
    assert!(m
        .plane
        .expect("plane")
        .normal
        .is_almost_equal(f.x_axis().as_vec()));
    execute(&mut s, cmd);
}

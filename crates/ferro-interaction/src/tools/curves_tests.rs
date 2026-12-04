//! State-machine tests of the curve tools (ADR 0014 §8, M7-7.11.10 /
//! .11): clicks, typed values, Tab and finish gestures on a headless
//! `ToolCtx`, the committed command run on the document, and degenerate
//! and tolerance-edge picks.

use super::super::{ToolCtx, ToolEvent, ToolKind, ToolState};
use super::*;
use ferro_core::geom::Curve;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::{Document, Session, UnitVec3};
use ferro_snap::{Ray, SnapKind, SnapResult};
use serde_json::{json, Value};
use std::collections::HashSet;

struct H {
    s: Session,
    sel: HashSet<ElementId>,
}

fn h() -> H {
    H {
        s: Session::new(Document::new("T"), Box::new(SequentialIds::new(1))),
        sel: HashSet::new(),
    }
}

fn pt(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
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
    fn snap(p: Point3, kind: SnapKind, element: Option<ElementId>) -> SnapResult {
        SnapResult {
            point: p,
            kind,
            element,
            face: None,
            normal: None,
            edge_dir: None,
        }
    }
    /// A click on a free 3D point (an endpoint snap, used as it is).
    fn at(&self, t: &mut ToolState, x: f64, y: f64, z: f64) -> ToolEvent {
        t.click(
            &self.ctx(Some(Self::snap(
                Point3::new(x, y, z),
                SnapKind::Endpoint,
                None,
            ))),
            false,
        )
    }
    /// A click on model curve `e` at (x, y, 0).
    fn on(&self, t: &mut ToolState, e: ElementId, x: f64, y: f64) -> ToolEvent {
        t.click(&self.on_ctx(e, x, y), false)
    }
    fn on_ctx(&self, e: ElementId, x: f64, y: f64) -> ToolCtx<'_> {
        self.ctx(Some(Self::snap(
            Point3::new(x, y, 0.0),
            SnapKind::OnEdge,
            Some(e),
        )))
    }
    fn exec(&mut self, ev: ToolEvent) -> Value {
        let ToolEvent::Commit(c) = ev else {
            panic!("expected one command, got {}", describe(&ev));
        };
        self.s
            .execute(c, &ExecContext::user())
            .expect("commits")
            .output
    }
    fn line(&mut self, a: [f64; 2], b: [f64; 2]) -> ElementId {
        let cmd = AnyCommand::from_tool(
            "create_model_curve",
            &json!({"curves": [{"start": pt(a[0], a[1], 0.0), "end": pt(b[0], b[1], 0.0)}]}),
        )
        .expect("args");
        let out = self
            .s
            .execute(cmd, &ExecContext::user())
            .expect("line")
            .output;
        serde_json::from_value(out["element"].clone()).expect("id")
    }
    fn chain(&self, e: ElementId) -> ModelCurve {
        match &self.s.doc().get(e).expect("exists").body {
            ElementBody::ModelCurve(m) => m.clone(),
            _ => panic!("not a model curve"),
        }
    }
    fn curves(&self) -> Vec<(ElementId, ModelCurve)> {
        self.s
            .doc()
            .elements()
            .filter_map(|e| match &e.body {
                ElementBody::ModelCurve(m) => Some((e.id, m.clone())),
                _ => None,
            })
            .collect()
    }
}

fn describe(ev: &ToolEvent) -> String {
    match ev {
        ToolEvent::None => "None".into(),
        ToolEvent::Message(m) => format!("Message({m})"),
        ToolEvent::Commit(c) => format!("Commit({})", c.name()),
        ToolEvent::CommitAll(v) => format!("CommitAll({})", v.len()),
        ToolEvent::Select(_) => "Select".into(),
        ToolEvent::Section(_) => "Section".into(),
        ToolEvent::SetMaterial(_) => "SetMaterial".into(),
        ToolEvent::Axes(_) => "Axes".into(),
        ToolEvent::Amend(c) => format!("Amend({})", c.name()),
    }
}

fn args(ev: &ToolEvent) -> (String, Value) {
    let ToolEvent::Commit(c) = ev else {
        panic!("expected a commit, got {}", describe(ev));
    };
    (c.name().to_string(), serde_json::to_value(c).expect("json"))
}

fn tool(kind: ToolKind) -> ToolState {
    ToolState::new(kind)
}

// ------------------------------------------------------------ drawing

#[test]
fn four_points_in_3d_and_a_double_click_make_one_model_curve() {
    let mut h = h();
    let mut t = tool(ToolKind::ModelCurve);
    assert_eq!(t.method().map(|m| m.key), Some("model_curve.line"));
    for (x, y, z) in [
        (0.0, 0.0, 0.0),
        (2000.0, 0.0, 500.0),
        (2000.0, 3000.0, 1500.0),
        (0.0, 3000.0, 0.0),
    ] {
        assert!(matches!(h.at(&mut t, x, y, z), ToolEvent::None));
    }
    let ev = t.double_click(&h.ctx(None));
    let (name, a) = args(&ev);
    assert_eq!(name, "create_model_curve");
    assert_eq!(a["curves"].as_array().map(Vec::len), Some(3));
    h.exec(ev);
    let all = h.curves();
    assert_eq!(all.len(), 1);
    assert!(all[0]
        .1
        .end()
        .is_almost_equal(Point3::new(0.0, 3000.0, 0.0)));
    assert!(!t.is_active(), "the chain is done");
}

#[test]
fn typed_degree_gives_a_degree_five_curve_through_the_points() {
    let mut h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(6);
    assert_eq!(t.method().map(|m| m.key), Some("model_curve.interpolated"));
    for i in 0..7 {
        let x = i as f64 * 1000.0;
        h.at(&mut t, x, (x * 0.002).sin() * 800.0, i as f64 * 100.0);
    }
    assert!(matches!(t.typed("d=5", &h.ctx(None)), Ok(ToolEvent::None)));
    let ev = t.finish(&h.ctx(None));
    let (_, a) = args(&ev);
    assert_eq!(a["degree"], json!(5));
    assert_eq!(a["through_points"].as_array().map(Vec::len), Some(7));
    h.exec(ev);
    let (_, m) = &h.curves()[0];
    let [Curve::Nurbs(n)] = m.curves() else {
        panic!("one NURBS curve");
    };
    assert_eq!(n.degree(), 5);
    // It passes through every picked point.
    for i in 0..7 {
        let x = i as f64 * 1000.0;
        let p = Point3::new(x, (x * 0.002).sin() * 800.0, i as f64 * 100.0);
        let c = Curve::Nurbs(n.clone());
        assert!(c.point_at(c.closest_param(p)).distance_to(p) < 1e-6);
    }
}

#[test]
fn degree_follows_the_options_bar_and_is_capped_by_the_points() {
    let h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(7);
    t.opts.curve.degree = 5;
    for i in 0..3 {
        h.at(&mut t, i as f64 * 1000.0, 0.0, (i % 2) as f64 * 1000.0);
    }
    let (_, a) = args(&t.finish(&h.ctx(None)));
    assert!(a["control_points"].is_array());
    assert_eq!(a["degree"], json!(2), "3 points carry degree 2 at most");
}

#[test]
fn tab_keeps_the_picked_points() {
    let h = h();
    let mut t = tool(ToolKind::ModelCurve);
    h.at(&mut t, 0.0, 0.0, 0.0);
    h.at(&mut t, 1000.0, 0.0, 0.0);
    h.at(&mut t, 1000.0, 1000.0, 0.0);
    // Shift+Tab from the line goes to the control point curve: a chain
    // keeps every pick.
    assert_eq!(t.cycle_method(true), Some("model_curve.control_points"));
    assert_eq!(t.picks().len(), 3);
    // Tab to the line, then to the 3-point arc: it keeps 2 of 3.
    t.cycle_method(false);
    assert_eq!(t.cycle_method(false), Some("model_curve.arc_three_points"));
    assert_eq!(t.picks().len(), 2);
}

#[test]
fn arc_by_three_points_passes_through_them() {
    let mut h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(1);
    h.at(&mut t, 0.0, 0.0, 0.0);
    h.at(&mut t, 2000.0, 0.0, 0.0);
    let ev = h.at(&mut t, 1000.0, 1000.0, 0.0);
    h.exec(ev);
    let (_, m) = &h.curves()[0];
    let [Curve::Arc(a)] = m.curves() else {
        panic!("one arc");
    };
    assert!((a.radius() - 1000.0).abs() < 1e-9);
    assert!(a.start().is_almost_equal(Point3::ORIGIN));
}

#[test]
fn collinear_arc_points_are_refused_and_the_pick_dropped() {
    let h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(1);
    h.at(&mut t, 0.0, 0.0, 0.0);
    h.at(&mut t, 2000.0, 0.0, 0.0);
    let ev = h.at(&mut t, 1000.0, 0.0, 0.0);
    assert!(matches!(ev, ToolEvent::Message(_)), "{}", describe(&ev));
    assert_eq!(t.picks().len(), 2);
    // A point within VERTEX_TOL of the last pick is no pick.
    h.at(&mut t, 2000.005, 0.0, 0.0);
    assert_eq!(t.picks().len(), 2);
}

#[test]
fn arc_by_centre_and_ends_runs_counter_clockwise() {
    let mut h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(2);
    h.at(&mut t, 0.0, 0.0, 0.0);
    h.at(&mut t, 1000.0, 0.0, 0.0);
    // The end click only gives the direction: the radius is the start's.
    let ev = h.at(&mut t, 0.0, 2000.0, 0.0);
    h.exec(ev);
    let (_, m) = &h.curves()[0];
    let [Curve::Arc(a)] = m.curves() else {
        panic!("one arc");
    };
    assert!(a.end().is_almost_equal(Point3::new(0.0, 1000.0, 0.0)));
    assert!((a.sweep().rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    // Clockwise placement of the end gives the long way round (270°).
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(2);
    h.at(&mut t, 5000.0, 0.0, 0.0);
    h.at(&mut t, 6000.0, 0.0, 0.0);
    let ev = h.at(&mut t, 5000.0, -1000.0, 0.0);
    let out = h.exec(ev);
    let id: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    let m = h.chain(id);
    assert!((m.length() - 1000.0 * 1.5 * std::f64::consts::PI).abs() < 1e-6);
}

#[test]
fn tangent_arc_continues_a_model_line() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [1000.0, 0.0]);
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(3);
    t.click(
        &h.ctx(Some(H::snap(
            Point3::new(1000.0, 0.0, 0.0),
            SnapKind::Endpoint,
            Some(l),
        ))),
        false,
    );
    let ev = h.at(&mut t, 2000.0, 1000.0, 0.0);
    let out = h.exec(ev);
    let id: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    let m = h.chain(id);
    let c = &m.curves()[0];
    let t0 = c.tangent_at(0.0).expect("tangent").as_vec();
    assert!((t0.x - 1.0).abs() < 1e-9, "leaves along the line: {t0:?}");
    assert!(c.end().is_almost_equal(Point3::new(2000.0, 1000.0, 0.0)));
    // Straight ahead it is a line.
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(3);
    t.click(
        &h.ctx(Some(H::snap(
            Point3::new(1000.0, 0.0, 0.0),
            SnapKind::Endpoint,
            Some(l),
        ))),
        false,
    );
    let (_, a) = args(&h.at(&mut t, 3000.0, 0.0, 0.0));
    assert!(a["curves"][0]["mid"].is_null());
}

#[test]
fn tangent_arc_needs_a_model_line_end() {
    let h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(3);
    h.at(&mut t, 0.0, 0.0, 0.0);
    let ev = h.at(&mut t, 1000.0, 1000.0, 0.0);
    assert!(matches!(ev, ToolEvent::Message(_)), "{}", describe(&ev));
}

#[test]
fn circles_by_centre_and_by_three_points_are_closed() {
    let mut h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(4);
    h.at(&mut t, 0.0, 0.0, 0.0);
    let ev = h.at(&mut t, 1000.0, 0.0, 0.0);
    let out = h.exec(ev);
    let id: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    let m = h.chain(id);
    assert!(m.is_closed());
    assert!((m.length() - std::f64::consts::TAU * 1000.0).abs() < 1e-6);
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(5);
    h.at(&mut t, 5000.0, 0.0, 0.0);
    h.at(&mut t, 7000.0, 0.0, 0.0);
    let ev = h.at(&mut t, 6000.0, 1000.0, 0.0);
    let out = h.exec(ev);
    let id: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    let m = h.chain(id);
    assert!(m.is_closed());
    assert!((m.length() - std::f64::consts::TAU * 1000.0).abs() < 1e-6);
}

#[test]
fn a_circle_under_one_millimetre_is_refused() {
    let h = h();
    let mut t = tool(ToolKind::ModelCurve);
    t.set_method(4);
    h.at(&mut t, 0.0, 0.0, 0.0);
    let ev = h.at(&mut t, 0.5, 0.0, 0.0);
    assert!(matches!(ev, ToolEvent::Message(_)), "{}", describe(&ev));
}

// ------------------------------------------------------------ editing

#[test]
fn trim_removes_the_picked_part_in_one_command() {
    let mut h = h();
    let cutter = h.line([1000.0, -1000.0], [1000.0, 1000.0]);
    let l = h.line([0.0, 0.0], [3000.0, 0.0]);
    let mut t = tool(ToolKind::CurveTrim);
    assert!(matches!(
        h.on(&mut t, cutter, 1000.0, 500.0),
        ToolEvent::None
    ));
    // The hovered piece previews the trim.
    assert!(t.preview(&h.on_ctx(l, 2000.0, 0.0)).is_some());
    let ev = h.on(&mut t, l, 2000.0, 0.0);
    assert_eq!(args(&ev).0, "trim_curves");
    h.exec(ev);
    let m = h.chain(l);
    assert!(
        m.end().is_almost_equal(Point3::new(1000.0, 0.0, 0.0)),
        "{:?}",
        m.end()
    );
    assert!(h.s.can_undo());
}

#[test]
fn trim_refuses_a_curve_cutting_itself_and_non_curves() {
    let h0 = h();
    let mut h = h0;
    let l = h.line([0.0, 0.0], [3000.0, 0.0]);
    let mut t = tool(ToolKind::CurveTrim);
    h.on(&mut t, l, 500.0, 0.0);
    let ev = h.on(&mut t, l, 2000.0, 0.0);
    assert!(matches!(ev, ToolEvent::Message(_)));
    // A pick on nothing is refused in the preview.
    let mut t = tool(ToolKind::CurveSplit);
    let ev = h.at(&mut t, 100.0, 100.0, 0.0);
    assert!(matches!(ev, ToolEvent::Message(ref m) if m.contains("model line")));
}

#[test]
fn split_at_the_picked_point() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [3000.0, 0.0]);
    let mut t = tool(ToolKind::CurveSplit);
    let ev = h.on(&mut t, l, 1200.0, 0.0);
    h.exec(ev);
    let all = h.curves();
    assert_eq!(all.len(), 2);
    assert!(h
        .chain(l)
        .end()
        .is_almost_equal(Point3::new(1200.0, 0.0, 0.0)));
}

#[test]
fn extend_to_a_boundary_and_by_a_typed_length() {
    let mut h = h();
    let b = h.line([3000.0, -1000.0], [3000.0, 1000.0]);
    let l = h.line([0.0, 0.0], [1000.0, 0.0]);
    let mut t = tool(ToolKind::CurveExtend);
    h.on(&mut t, b, 3000.0, 0.0);
    let ev = h.on(&mut t, l, 900.0, 0.0);
    let (_, a) = args(&ev);
    assert_eq!(a["curve_end"], json!("end"));
    h.exec(ev);
    assert!(h
        .chain(l)
        .end()
        .is_almost_equal(Point3::new(3000.0, 0.0, 0.0)));
    // By length (Tab): typed 500 with the cursor near the start.
    let mut t = tool(ToolKind::CurveExtend);
    t.cycle_method(false);
    let ev = t.typed("500", &h.on_ctx(l, 100.0, 0.0)).expect("typed");
    let (_, a) = args(&ev);
    assert_eq!(a["curve_end"], json!("start"));
    assert_eq!(t.opts.curve.extend_length, 500.0);
    h.exec(ev);
    assert!(h
        .chain(l)
        .start()
        .is_almost_equal(Point3::new(-500.0, 0.0, 0.0)));
}

#[test]
fn fillet_two_crossing_lines_with_a_typed_radius_in_one_step() {
    let mut h = h();
    let a = h.line([-1000.0, 0.0], [3000.0, 0.0]);
    let b = h.line([0.0, -1000.0], [0.0, 3000.0]);
    let mut t = tool(ToolKind::CurveFillet);
    h.on(&mut t, a, 2000.0, 0.0);
    // The cursor on the second line previews with the current radius.
    assert!(t.preview(&h.on_ctx(b, 0.0, 2000.0)).is_some());
    let ev = t.typed("500", &h.on_ctx(b, 0.0, 2000.0)).expect("typed");
    let (name, args_) = args(&ev);
    assert_eq!(name, "fillet_curves");
    assert_eq!(args_["radius"], json!(500.0));
    let before = h.s.journal().len();
    h.exec(ev);
    assert_eq!(h.s.journal().len(), before + 1, "one undo step");
    let arc = h
        .curves()
        .into_iter()
        .find_map(|(_, m)| match m.curves() {
            [Curve::Arc(a)] => Some(*a),
            _ => None,
        })
        .expect("a fillet arc");
    assert!((arc.radius() - 500.0).abs() < 1e-6);
    assert_eq!(
        t.opts.curve.fillet_radius, 500.0,
        "the radius stays for the next use"
    );
}

#[test]
fn chamfer_blend_rebuild_and_divide_commit_their_commands() {
    let mut h = h();
    let a = h.line([0.0, 0.0], [2000.0, 0.0]);
    let b = h.line([2000.0, 0.0], [2000.0, 2000.0]);
    let mut t = tool(ToolKind::CurveChamfer);
    t.opts.curve.chamfer = [300.0, 400.0];
    h.on(&mut t, a, 1500.0, 0.0);
    let ev = h.on(&mut t, b, 2000.0, 1500.0);
    let (_, x) = args(&ev);
    assert_eq!(x["distance"], json!(300.0));
    assert_eq!(x["second_distance"], json!(400.0));
    h.exec(ev);

    let c = h.line([5000.0, 0.0], [6000.0, 0.0]);
    let d = h.line([7000.0, 1000.0], [8000.0, 1000.0]);
    let mut t = tool(ToolKind::CurveBlend);
    t.opts.curve.blend_g2 = false;
    h.on(&mut t, c, 5900.0, 0.0);
    let ev = h.on(&mut t, d, 7100.0, 1000.0);
    let (_, x) = args(&ev);
    assert_eq!(x["first"]["end"], json!("end"));
    assert_eq!(x["second"]["end"], json!("start"));
    assert_eq!(x["continuity"], json!("g1"));
    h.exec(ev);

    let mut t = tool(ToolKind::CurveRebuild);
    t.opts.curve.rebuild_points = 6;
    let ev = h.on(&mut t, c, 5500.0, 0.0);
    assert_eq!(args(&ev).1["point_count"], json!(6));
    h.exec(ev);

    let mut t = tool(ToolKind::CurveDivide);
    let ev = t.typed("3", &h.on_ctx(d, 7500.0, 1000.0)).expect("typed");
    assert_eq!(args(&ev).1["count"], json!(3));
    let n = h.curves().len();
    h.exec(ev);
    assert_eq!(h.curves().len(), n + 2);
}

#[test]
fn merge_picks_touching_lines_then_finishes() {
    let mut h = h();
    let a = h.line([0.0, 0.0], [1000.0, 0.0]);
    let b = h.line([1000.0, 0.0], [1000.0, 1000.0]);
    let mut t = tool(ToolKind::CurveMerge);
    h.on(&mut t, a, 500.0, 0.0);
    assert!(t.can_finish());
    // One curve is not enough.
    assert!(matches!(t.finish(&h.ctx(None)), ToolEvent::Message(_)));
    h.on(&mut t, b, 1000.0, 500.0);
    let ev = t.finish(&h.ctx(None));
    assert_eq!(args(&ev).0, "merge_curves");
    h.exec(ev);
    assert_eq!(h.curves().len(), 1);
}

#[test]
fn offset_follows_the_cursor_side_and_a_typed_distance() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [2000.0, 0.0]);
    let mut t = tool(ToolKind::CurveOffset);
    h.on(&mut t, l, 1000.0, 0.0);
    let ev = h.at(&mut t, 1000.0, 300.0, 0.0);
    let (_, x) = args(&ev);
    assert_eq!(x["distance"], json!(300.0));
    h.exec(ev);
    let mut t = tool(ToolKind::CurveOffset);
    h.on(&mut t, l, 1000.0, 0.0);
    let ev = t
        .typed(
            "500",
            &h.ctx(Some(H::snap(
                Point3::new(1200.0, -40.0, 0.0),
                SnapKind::Ground,
                None,
            ))),
        )
        .expect("typed");
    let (_, x) = args(&ev);
    assert_eq!(x["distance"], json!(-500.0), "right of the line");
    h.exec(ev);
    let ys: Vec<f64> = h.curves().iter().map(|(_, m)| m.start().y).collect();
    assert!(ys.iter().any(|y| (y - 300.0).abs() < 1e-6));
    assert!(ys.iter().any(|y| (y + 500.0).abs() < 1e-6));
}

#[test]
fn offset_at_the_tolerance_edge_and_of_a_tilted_line() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [2000.0, 0.0]);
    let mut t = tool(ToolKind::CurveOffset);
    h.on(&mut t, l, 1000.0, 0.0);
    // Under 1 mm from the curve: refused, the pick stays.
    let ev = h.at(&mut t, 1000.0, 0.5, 0.0);
    assert!(matches!(ev, ToolEvent::Message(_)), "{}", describe(&ev));
    assert_eq!(t.picks().len(), 1);
    // A 30° line far from the origin: the offset is the distance to it.
    let x0 = 5.0e6;
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let m = ModelCurve::from_curves(vec![Curve::Line(
        ferro_core::geom::Line::from_points(
            Point3::new(x0, 0.0, 0.0),
            Point3::new(x0 + 2000.0 * c, 2000.0 * s, 0.0),
        )
        .expect("line"),
    )])
    .expect("chain");
    let side = Point3::new(x0 + 1000.0 * c - 250.0 * s, 1000.0 * s + 250.0 * c, 0.0);
    let (d, plane) = offset_side(&m, side).expect("side");
    assert!((d - 250.0).abs() < 1e-6, "{d}");
    assert!((plane.normal.z - 1.0).abs() < 1e-12);
}

#[test]
fn every_curve_tool_cancels_with_esc_and_has_a_prompt() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [1000.0, 0.0]);
    for k in [
        ToolKind::ModelCurve,
        ToolKind::CurveTrim,
        ToolKind::CurveSplit,
        ToolKind::CurveExtend,
        ToolKind::CurveMerge,
        ToolKind::CurveFillet,
        ToolKind::CurveChamfer,
        ToolKind::CurveBlend,
        ToolKind::CurveOffset,
        ToolKind::CurveRebuild,
        ToolKind::CurveDivide,
    ] {
        let mut t = tool(k);
        assert!(k.is_curve());
        assert!(!t.prompt().is_empty());
        if matches!(
            k,
            ToolKind::CurveTrim
                | ToolKind::CurveExtend
                | ToolKind::CurveFillet
                | ToolKind::CurveChamfer
                | ToolKind::CurveBlend
                | ToolKind::CurveOffset
                | ToolKind::CurveMerge
                | ToolKind::ModelCurve
        ) {
            h.on(&mut t, l, 300.0, 0.0);
            assert!(t.is_active(), "{k:?}");
            t.cancel();
            assert!(!t.is_active(), "{k:?}");
        }
    }
}

#[test]
fn the_idle_selection_highlights_the_hovered_model_line() {
    let mut h = h();
    let l = h.line([0.0, 0.0], [1000.0, 0.0]);
    let t = tool(ToolKind::Select);
    let marks = t.marks(&h.on_ctx(l, 500.0, 0.0));
    assert_eq!(marks.len(), 1, "one segment, hovered");
    assert!(!marks[0].1);
    // Not over a curve, or already selected: nothing.
    assert!(t.marks(&h.ctx(None)).is_empty());
    h.sel.insert(l);
    assert!(t.marks(&h.on_ctx(l, 500.0, 0.0)).is_empty());
    // A curve tool marks its picked curve (true) and the hovered one.
    let m = h.line([0.0, 500.0], [1000.0, 500.0]);
    let mut t = tool(ToolKind::CurveTrim);
    h.on(&mut t, l, 300.0, 0.0);
    let marks = t.marks(&h.on_ctx(m, 300.0, 500.0));
    assert!(marks.iter().any(|(_, picked)| *picked));
    assert!(marks.iter().any(|(_, picked)| !*picked));
}

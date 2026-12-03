//! State-machine tests of the MEP routing tools (ADR 0019 §12, amendment
//! 2): a headless `ToolCtx` on a document with Level 1 at 0, scripted
//! clicks, connector and curve-body picks, typed fields, finish and cancel;
//! the committed command is run so fittings, connections and slopes are
//! checked on the result. Preview = execute: the preview's command is the
//! committed one.

use super::method::Pick;
use super::*;
use ferro_core::math::tol::{SHORT_CURVE_TOL, VERTEX_TOL};
use ferro_core::model::mep::{self, FittingPartType, MepSize};
use ferro_core::model::{Category, ElementBody};
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;
use ferro_snap::connector::{ConnectorScene, OpenConnector};
use serde_json::{json, Value};

struct H {
    s: Session,
    l1: ElementId,
    sel: HashSet<ElementId>,
}

fn run(s: &mut Session, name: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(name, &args).expect("args");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

fn h() -> H {
    let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let o = run(
        &mut s,
        "create_level",
        json!({"name": "Level 1", "elevation": 0}),
    );
    let l1 = serde_json::from_value(o["element"].clone()).expect("level id");
    H {
        s,
        l1,
        sel: HashSet::new(),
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

fn ids(v: &Value) -> Vec<ElementId> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

impl H {
    fn ctx(&self, snap: Option<SnapResult>, connector: Option<OpenConnector>) -> ToolCtx<'_> {
        let at = connector
            .map(|c| c.point)
            .or(snap.map(|s| s.point))
            .unwrap_or(Point3::ORIGIN);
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
            connector,
            frame: None,
        }
    }
    /// A click on empty ground at (x, y): the method's plane decides z.
    fn ground(&self, t: &mut ToolState, x: f64, y: f64) -> ToolEvent {
        t.click(
            &self.ctx(
                Some(snap(Point3::new(x, y, 0.0), SnapKind::Ground, None)),
                None,
            ),
            false,
        )
    }
    /// A click on a snapped point (used as it is).
    fn pt(&self, t: &mut ToolState, p: Point3) -> ToolEvent {
        t.click(
            &self.ctx(Some(snap(p, SnapKind::Endpoint, None)), None),
            false,
        )
    }
    /// A click on the surface of element `e` at `p`.
    fn on(&self, t: &mut ToolState, e: ElementId, p: Point3) -> ToolEvent {
        t.click(
            &self.ctx(Some(snap(p, SnapKind::OnFace, Some(e))), None),
            false,
        )
    }
    /// A click on the open connector `c` (as ferro-snap reports it).
    fn conn(&self, t: &mut ToolState, c: OpenConnector) -> ToolEvent {
        t.click(&self.ctx(None, Some(c)), false)
    }
    fn typed(&self, t: &mut ToolState, text: &str) -> Result<ToolEvent, String> {
        t.typed(text, &self.ctx(None, None))
    }
    fn finish(&self, t: &mut ToolState) -> ToolEvent {
        t.finish(&self.ctx(None, None))
    }
    fn exec(&mut self, ev: ToolEvent) -> Value {
        match ev {
            ToolEvent::Commit(c) => {
                self.s
                    .execute(c, &ExecContext::user())
                    .expect("commits")
                    .output
            }
            ToolEvent::Message(m) => panic!("refused: {m}"),
            _ => panic!("nothing committed"),
        }
    }
    fn exec_all(&mut self, ev: ToolEvent) {
        let ToolEvent::CommitAll(cs) = ev else {
            panic!("no CommitAll")
        };
        for c in cs {
            self.s.execute(c, &ExecContext::user()).expect("commits");
        }
    }
    fn open(&self, element: ElementId, index: u32) -> OpenConnector {
        *ConnectorScene::from_document(self.s.doc(), &[])
            .connectors
            .iter()
            .find(|c| c.element == element && c.index == index)
            .expect("open connector")
    }
    fn fittings(&self) -> Vec<(ElementId, FittingPartType)> {
        self.s
            .doc()
            .elements()
            .filter_map(|e| Some((e.id, mep::fitting::part_type_of(self.s.doc(), e)?)))
            .collect()
    }
    /// The curves (not the types) of a category.
    fn curves(&self, cat: Category) -> usize {
        self.s
            .doc()
            .elements()
            .filter(|e| e.category == cat && matches!(e.body, ElementBody::MepCurve(_)))
            .count()
    }
    fn curve(&self, id: ElementId) -> mep::MepCurve {
        match &self.s.doc().get(id).expect("curve").body {
            ElementBody::MepCurve(c) => c.clone(),
            _ => panic!("{id} is not a curve"),
        }
    }
    /// A straight DN `d` pipe between two points (the fixture of the tests).
    fn pipe(&mut self, a: Point3, b: Point3, d: f64) -> ElementId {
        let o = run(
            &mut self.s,
            "create_pipe",
            json!({"points": [a, b], "size": {"diameter": d}, "level": self.l1}),
        );
        ids(&o["curves"])[0]
    }
}

fn cmd_json(ev: &ToolEvent) -> Value {
    match ev {
        ToolEvent::Commit(c) => serde_json::to_value(c).expect("json"),
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    }
}

/// The committed commands, as JSON.
fn all_json(ev: &ToolEvent) -> Vec<Value> {
    match ev {
        ToolEvent::CommitAll(c) => c
            .iter()
            .map(|c| serde_json::to_value(c).expect("json"))
            .collect(),
        ToolEvent::Commit(c) => vec![serde_json::to_value(c).expect("json")],
        ToolEvent::Message(m) => panic!("refused: {m}"),
        _ => panic!("nothing committed"),
    }
}

fn points(v: &Value) -> Vec<Point3> {
    serde_json::from_value(v["points"].clone()).expect("points")
}

fn near(a: Point3, b: Point3) -> bool {
    a.distance_to(b) <= VERTEX_TOL
}

#[test]
fn every_mep_tool_has_methods_options_and_stays_after_a_run() {
    for k in [
        ToolKind::Pipe,
        ToolKind::Duct,
        ToolKind::CableTray,
        ToolKind::Conduit,
        ToolKind::FlexPipe,
        ToolKind::FlexDuct,
    ] {
        let t = MepTool::of(k).expect("mep tool");
        assert!(k.has_methods(), "{k:?}");
        assert!(k.is_chain(), "{k:?} finishes like a chain");
        assert!(k.options().contains(&ToolOption::MepSize));
        assert!(k.repeats(&ToolOptions::default()), "{k:?} stays (Revit)");
        assert_eq!(MepTool::ALL[t.index()], t);
        let prefix = k.methods()[0].key.split('.').next().unwrap_or("");
        assert_eq!(prefix, k.label().to_lowercase().replace(' ', "_"));
    }
    assert_eq!(
        ToolKind::Pipe
            .methods()
            .iter()
            .map(|m| m.key)
            .collect::<Vec<_>>(),
        [
            "pipe.chain",
            "pipe.points_3d",
            "pipe.riser",
            "pipe.from_connector",
            "pipe.to_connector",
            "pipe.pick_lines",
            "pipe.parallel"
        ]
    );
}

#[test]
fn pipe_in_plan_at_offset_is_one_create_pipe_with_an_elbow() {
    let mut h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    for (x, y) in [(0.0, 0.0), (4000.0, 0.0), (4000.0, 3000.0)] {
        assert!(matches!(h.ground(&mut t, x, y), ToolEvent::None));
    }
    // The preview is the command a finish commits (preview = execute).
    // The cursor rests on the last pick, so the preview adds no point.
    let rest = snap(
        Point3::new(4000.0, 3000.0, 2700.0),
        SnapKind::Endpoint,
        None,
    );
    let preview = t.preview(&h.ctx(Some(rest), None)).expect("preview");
    let ev = h.finish(&mut t);
    assert_eq!(serde_json::to_value(&preview).expect("json"), cmd_json(&ev));
    let v = cmd_json(&ev);
    assert_eq!(v["command"], "create_pipe");
    assert!(points(&v)
        .iter()
        .all(|p| (p.z - 2700.0).abs() <= VERTEX_TOL));
    let out = h.exec(ev);
    assert_eq!(ids(&out["curves"]).len(), 2);
    let f = h.fittings();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].1, FittingPartType::Elbow);
    assert!(
        t.picks().is_empty(),
        "the run is done; the tool waits for the next"
    );
}

#[test]
fn typing_o_mid_run_adds_a_riser() {
    let mut h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    assert!(matches!(h.typed(&mut t, "o=3500"), Ok(ToolEvent::None)));
    assert_eq!(t.picks().len(), 3);
    assert!(near(t.picks()[2].point, Point3::new(4000.0, 0.0, 3500.0)));
    assert_eq!(t.opts.mep[MepTool::Pipe.index()].offset, 3500.0);
    // The next pick is on the work plane at the riser's top.
    h.ground(&mut t, 4000.0, 3000.0);
    assert!(near(
        t.picks()[3].point,
        Point3::new(4000.0, 3000.0, 3500.0)
    ));
    // A vertical axis inferred from the riser's top would project onto
    // the top itself on the level work plane: the cursor ray decides.
    let axis = snap(
        Point3::new(4000.0, 0.0, 1000.0),
        SnapKind::OnAxis(ferro_snap::Axis::Z),
        None,
    );
    let mut c = h.ctx(Some(axis), None);
    c.ray = Ray {
        origin: Point3::new(4000.0, 6000.0, 53_500.0),
        dir: -UnitVec3::Z,
    };
    let p = t.cursor_pick(&c).expect("a pick");
    assert!(
        near(p.point, Point3::new(4000.0, 6000.0, 3500.0)),
        "{:?}",
        p.point
    );
    let ev = h.typed(&mut t, "").expect("finish");
    let out = h.exec(ev);
    assert_eq!(ids(&out["curves"]).len(), 3);
    assert_eq!(
        h.fittings()
            .iter()
            .filter(|f| f.1 == FittingPartType::Elbow)
            .count(),
        2
    );
}

#[test]
fn a_cursor_behind_a_typed_length_keeps_the_run_previewed() {
    // UI run qa/ui/mep_tee_riser.json (05-riser-preview): after `o=` and a
    // typed length past the cursor, the rubber band turned back, the
    // preview was refused and the run showed as bare lines. The refusal
    // stays (a click there is refused) but the picks so far are previewed.
    let h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 4000.0, 0.0);
    h.ground(&mut t, 4000.0, 3000.0);
    let back = snap(
        Point3::new(4000.0, 1000.0, 2700.0),
        SnapKind::Endpoint,
        None,
    );
    let c = h.ctx(Some(back), None);
    assert!(t.refusal(&c).is_some());
    let preview = t.preview(&c).expect("the picks so far");
    let v = serde_json::to_value(&preview).expect("json");
    assert_eq!(points(&v).len(), 3);
    // Nothing picked yet: no preview, as before.
    assert!(tool(ToolKind::Pipe, "pipe.chain").preview(&c).is_none());
}

#[test]
fn a_run_from_an_open_pipe_end_connects_with_an_elbow_and_inherits_size() {
    let mut h = h();
    let a = h.pipe(
        Point3::new(0.0, 0.0, 2700.0),
        Point3::new(3000.0, 0.0, 2700.0),
        80.0,
    );
    let end = h.open(a, 1);
    let mut t = tool(ToolKind::Pipe, "pipe.from_connector");
    // From connector refuses a start that is not a connector.
    h.ground(&mut t, 100.0, 100.0);
    assert!(t.refusal(&h.ctx(None, None)).is_some());
    t.cancel();
    h.conn(&mut t, end);
    assert_eq!(t.picks()[0].connector, Some(1));
    h.pt(&mut t, Point3::new(3000.0, 2000.0, 2700.0));
    let ev = h.finish(&mut t);
    let v = cmd_json(&ev);
    assert_eq!(v["start"]["element"], json!(a));
    assert_eq!(v["start"]["connector"], 1);
    assert_eq!(v["size"]["diameter"], 80.0);
    let out = h.exec(ev);
    let c = ids(&out["curves"]);
    assert_eq!(c.len(), 1);
    assert_eq!(h.curve(c[0]).size, MepSize::Round { diameter: 80.0 });
    let f = h.fittings();
    assert_eq!(f.len(), 1, "an elbow at the old open end");
    assert_eq!(f[0].1, FittingPartType::Elbow);
}

#[test]
fn a_family_connector_is_left_along_its_axis() {
    let mut h = h();
    // An L run, then its second leg deleted: the elbow keeps an open
    // connector facing +y at (3000, 0, 2700).
    let o = run(
        &mut h.s,
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [3000.0, 0.0, 2700.0], [3000.0, 2000.0, 2700.0]],
            "size": {"diameter": 50.0}, "level": h.l1}),
    );
    let curves = ids(&o["curves"]);
    run(
        &mut h.s,
        "delete_elements",
        json!({"elements": [curves[1]]}),
    );
    let (elbow, _) = h.fittings()[0];
    let c = ConnectorScene::from_document(h.s.doc(), &[])
        .connectors
        .into_iter()
        .find(|c| c.element == elbow)
        .expect("the elbow's open connector");
    let mut t = tool(ToolKind::Pipe, "pipe.points_3d");
    h.conn(&mut t, c);
    // A pick off the axis: the run goes out along the connector, then turns.
    let target = Point3::new(5000.0, 2500.0, 2700.0);
    h.pt(&mut t, target);
    let ev = h.finish(&mut t);
    let pts = points(&cmd_json(&ev));
    assert_eq!(pts.len(), 3, "{pts:?}");
    assert!(near(pts[0], c.point));
    let out_dir = (pts[1] - pts[0]).normalize().expect("dir").as_vec();
    assert!(out_dir.dot(c.direction.as_vec()) > 1.0 - 1e-9);
    assert!(near(pts[2], target));
    let out = h.exec(ev);
    assert_eq!(ids(&out["curves"]).len(), 2);
    assert!(h.s.doc().relationships().any(|r| r.connectors.is_some()
        && r.elements.contains(&elbow)
        && r.elements.contains(&ids(&out["curves"])[0])));
}

#[test]
fn ending_on_a_pipe_body_splits_it_with_a_tee() {
    let mut h = h();
    let main = h.pipe(
        Point3::new(0.0, 0.0, 2700.0),
        Point3::new(6000.0, 0.0, 2700.0),
        50.0,
    );
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut t, 3000.0, 3000.0);
    // Hovering the pipe's surface picks its centre line.
    h.on(&mut t, main, Point3::new(3000.0, 30.0, 2730.0));
    assert!(near(t.picks()[1].point, Point3::new(3000.0, 0.0, 2700.0)));
    let ev = h.finish(&mut t);
    let v = cmd_json(&ev);
    assert_eq!(v["end"]["element"], json!(main));
    assert!(v["end"].get("connector").is_none());
    h.exec(ev);
    assert_eq!(h.curves(Category::PipeCurves), 3, "the main is split");
    assert_eq!(
        h.fittings().iter().map(|f| f.1).collect::<Vec<_>>(),
        [FittingPartType::Tee]
    );
}

#[test]
fn a_branch_a_little_off_square_still_gets_its_tee() {
    // UI run qa/ui/mep_tee_riser.json: the end snapped to the main's
    // midpoint, 1.4° off square, and the tee was refused ("cannot turn its
    // connector 3 onto the curve"). The last leg now meets the main square.
    let mut h = h();
    let main = h.pipe(
        Point3::new(0.0, 0.0, 2700.0),
        Point3::new(6000.0, 0.0, 2700.0),
        50.0,
    );
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut t, 2830.0, 7000.0);
    h.on(&mut t, main, Point3::new(3000.0, 0.0, 2700.0));
    let ev = h.finish(&mut t);
    let pts = points(&cmd_json(&ev));
    assert!(near(pts[pts.len() - 1], Point3::new(2830.0, 0.0, 2700.0)));
    h.exec(ev);
    assert_eq!(h.curves(Category::PipeCurves), 3, "the main is split");
    assert_eq!(
        h.fittings().iter().map(|f| f.1).collect::<Vec<_>>(),
        [FittingPartType::Tee]
    );
}

#[test]
fn square_onto_basic_degenerate_and_tolerance_edges() {
    use super::mep::square_onto;
    let (a, b) = (Point3::new(0.0, 0.0, 0.0), Point3::new(6000.0, 0.0, 0.0));
    // Basic: the foot of the perpendicular.
    let q = square_onto(a, b, Point3::new(2500.0, 4000.0, 300.0)).expect("foot");
    assert!(near(q, Point3::new(2500.0, 0.0, 0.0)));
    // Degenerate: on the line, beyond an end, a zero-length main.
    assert!(square_onto(a, b, Point3::new(3000.0, 0.0, 0.0)).is_none());
    assert!(square_onto(a, b, Point3::new(-10.0, 500.0, 0.0)).is_none());
    assert!(square_onto(a, a, Point3::new(0.0, 500.0, 0.0)).is_none());
    // Tolerance edges: room for the tee from SHORT_CURVE_TOL inwards;
    // a point within VERTEX_TOL of the line is on it.
    let s = SHORT_CURVE_TOL;
    assert!(square_onto(a, b, Point3::new(s * 1.01, 500.0, 0.0)).is_some());
    assert!(square_onto(a, b, Point3::new(s * 0.99, 500.0, 0.0)).is_none());
    assert!(square_onto(a, b, Point3::new(3000.0, VERTEX_TOL * 0.5, 0.0)).is_none());
}

#[test]
fn in_plan_a_body_at_another_height_is_reached_by_a_drop() {
    let mut h = h();
    let main = h.pipe(
        Point3::new(0.0, 0.0, 2000.0),
        Point3::new(6000.0, 0.0, 2000.0),
        50.0,
    );
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut t, 3000.0, 3000.0);
    h.on(&mut t, main, Point3::new(3000.0, 0.0, 2030.0));
    let pts = points(&cmd_json(&h.finish(&mut t)));
    assert_eq!(pts.len(), 3);
    assert!(near(pts[1], Point3::new(3000.0, 0.0, 2700.0)));
    assert!(near(pts[2], Point3::new(3000.0, 0.0, 2000.0)));
}

#[test]
fn slope_down_and_typed_slopes() {
    let mut h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    assert!(matches!(h.typed(&mut t, "s=1%"), Ok(ToolEvent::None)));
    let o = &t.opts.mep[MepTool::Pipe.index()];
    assert_eq!(o.slope, SlopeMode::Down);
    assert!((o.slope_angle - 0.01f64.atan()).abs() < 1e-12);
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 10_000.0, 0.0);
    let out = h.exec(h.finish(&mut t));
    let c = h.curve(ids(&out["curves"])[0]);
    let ferro_core::geom::Curve::Line(l) = c.curve else {
        panic!("a line")
    };
    assert!(
        (l.end().z - (2700.0 - 100.0)).abs() <= VERTEX_TOL,
        "{:?}",
        l.end()
    );
    // 1:50 up, then off.
    h.typed(&mut t, "s=-1:50").expect("slope");
    assert_eq!(t.opts.mep[0].slope, SlopeMode::Up);
    assert!((t.opts.mep[0].slope_angle - 0.02f64.atan()).abs() < 1e-12);
    h.typed(&mut t, "s=0").expect("off");
    assert_eq!(t.opts.mep[0].slope, SlopeMode::Off);
    assert!(h.typed(&mut t, "s=steep").is_err());
    // Trays and conduits do not slope.
    let mut c = tool(ToolKind::CableTray, "cable_tray.chain");
    assert!(h.typed(&mut c, "s=1%").is_err());
}

#[test]
fn typed_sizes_types_and_pairs() {
    let mut h = h();
    let mut t = tool(ToolKind::Duct, "duct.chain");
    h.typed(&mut t, "600,300").expect("pair");
    assert_eq!(
        t.opts.mep[MepTool::Duct.index()].size,
        Some(MepSize::Rectangular {
            width: 600.0,
            height: 300.0
        })
    );
    h.typed(&mut t, "h=250").expect("h");
    assert_eq!(
        t.opts.mep[MepTool::Duct.index()].size,
        Some(MepSize::Rectangular {
            width: 600.0,
            height: 250.0
        })
    );
    h.typed(&mut t, "d=315").expect("d");
    assert_eq!(
        t.opts.mep[MepTool::Duct.index()].size,
        Some(MepSize::Round { diameter: 315.0 })
    );
    assert!(h.typed(&mut t, "w=400").is_err(), "round now: w= refused");
    assert!(h.typed(&mut t, "d=-5").is_err());
    // t= picks a type by name (the default one, created by a first run).
    let mut p = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut p, 0.0, 0.0);
    h.ground(&mut p, 1000.0, 0.0);
    h.exec(h.finish(&mut p));
    h.typed(&mut p, "t=standard").expect("type by name");
    assert!(p.opts.mep[0].curve_type.is_some());
    assert!(h.typed(&mut p, "t=nothing").is_err());
    // A field and a length together: the field, then the point.
    h.ground(&mut p, 0.0, 5000.0);
    let before = p.picks().len();
    h.typed(&mut p, "d=65").expect("d");
    assert_eq!(p.picks().len(), before, "a field alone adds no pick");
}

#[test]
fn riser_by_typed_elevation() {
    let mut h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.riser");
    h.ground(&mut t, 1000.0, 1000.0);
    let ev = h.typed(&mut t, "o=6000").expect("riser");
    let pts = points(&cmd_json(&ev));
    assert_eq!(
        pts,
        [
            Point3::new(1000.0, 1000.0, 2700.0),
            Point3::new(1000.0, 1000.0, 6000.0)
        ]
    );
    h.exec(ev);
    assert_eq!(h.curves(Category::PipeCurves), 1);
    // A top at the foot's height is refused and the pick taken back.
    let mut r = tool(ToolKind::Pipe, "pipe.riser");
    h.ground(&mut r, 0.0, 0.0);
    let ev = h.pt(&mut r, Point3::new(500.0, 0.0, 2700.0));
    assert!(matches!(ev, ToolEvent::Message(_)));
    assert_eq!(r.picks().len(), 1);
}

#[test]
fn degenerate_runs_zero_length_collinear_and_turning_back() {
    let h = h();
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    // Zero length: a second click on the first point is dropped.
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 0.0, 0.0);
    assert_eq!(t.picks().len(), 1);
    assert!(!t.can_finish());
    assert!(matches!(h.finish(&mut t), ToolEvent::None));
    // Collinear picks make one straight pipe.
    h.ground(&mut t, 2000.0, 0.0);
    h.ground(&mut t, 5000.0, 0.0);
    let pts = points(&cmd_json(&h.finish(&mut t)));
    assert_eq!(pts.len(), 2);
    // Turning back on itself is refused.
    h.ground(&mut t, 0.0, 0.0);
    h.ground(&mut t, 3000.0, 0.0);
    h.ground(&mut t, 1000.0, 0.0);
    assert!(matches!(h.finish(&mut t), ToolEvent::Message(_)));
    // Esc (cancel) drops the run and keeps the options.
    t.opts.mep[0].offset = 3100.0;
    t.cancel();
    assert!(t.picks().is_empty());
    assert_eq!(t.opts.mep[0].offset, 3100.0);
}

#[test]
fn tolerance_edges_of_picks_and_bodies() {
    let mut h = h();
    let main = h.pipe(
        Point3::new(0.0, 0.0, 2700.0),
        Point3::new(6000.0, 0.0, 2700.0),
        50.0,
    );
    let mut t = tool(ToolKind::Pipe, "pipe.points_3d");
    // A second pick within VERTEX_TOL is the same point.
    h.pt(&mut t, Point3::new(0.0, 3000.0, 2700.0));
    h.pt(&mut t, Point3::new(VERTEX_TOL * 0.5, 3000.0, 2700.0));
    assert_eq!(t.picks().len(), 1);
    // A segment just over VERTEX_TOL but under SHORT_CURVE_TOL is refused.
    h.pt(&mut t, Point3::new(SHORT_CURVE_TOL * 0.5, 3000.0, 2700.0));
    assert!(matches!(h.finish(&mut t), ToolEvent::Message(_)));
    t.cancel();
    // A body pick near an end (within SHORT_CURVE_TOL) is not a branch.
    h.pt(&mut t, Point3::new(0.0, 3000.0, 2700.0));
    h.on(
        &mut t,
        main,
        Point3::new(SHORT_CURVE_TOL * 0.5, 0.0, 2700.0),
    );
    let v = cmd_json(&h.finish(&mut t));
    assert!(v.get("end").is_none_or(Value::is_null), "{v}");
    // One VERTEX_TOL along the axis is still in front of the connector;
    // an off-axis point just past VERTEX_TOL makes a turn.
    use super::mep::approach;
    let o = Point3::new(0.0, 0.0, 0.0);
    assert!(approach(
        o,
        Vec3::X,
        Point3::new(1000.0, VERTEX_TOL * 0.5, 0.0),
        150.0
    )
    .is_none());
    let q = approach(
        o,
        Vec3::X,
        Point3::new(1000.0, VERTEX_TOL * 2.0, 0.0),
        150.0,
    );
    assert_eq!(q, Some(Point3::new(1000.0, 0.0, 0.0)));
    // Behind the connector: out by the stub first.
    let q = approach(o, Vec3::X, Point3::new(-500.0, 800.0, 0.0), 150.0);
    assert_eq!(q, Some(Point3::new(150.0, 0.0, 0.0)));
}

#[test]
fn five_km_from_the_origin() {
    let mut h = h();
    let x0 = 5_000_000.0;
    let mut t = tool(ToolKind::Pipe, "pipe.chain");
    for (x, y) in [(x0, 0.0), (x0 + 4000.0, 0.0), (x0 + 4000.0, 3000.0)] {
        h.ground(&mut t, x, y);
    }
    let out = h.exec(h.finish(&mut t));
    assert_eq!(ids(&out["curves"]).len(), 2);
    assert_eq!(h.fittings().len(), 1);
    // And a tee onto a pipe 5 km out.
    let main = ids(&out["curves"])[0];
    let mut b = tool(ToolKind::Pipe, "pipe.chain");
    h.ground(&mut b, x0 + 2000.0, -2000.0);
    h.on(&mut b, main, Point3::new(x0 + 2000.0, -30.0, 2700.0));
    h.exec(h.finish(&mut b));
    assert!(h.fittings().iter().any(|f| f.1 == FittingPartType::Tee));
}

#[test]
fn cable_tray_conduit_and_duct_runs() {
    let mut h = h();
    for (kind, key, cat) in [
        (ToolKind::Duct, "duct.chain", Category::DuctCurves),
        (
            ToolKind::CableTray,
            "cable_tray.chain",
            Category::CableTrays,
        ),
        (ToolKind::Conduit, "conduit.points_3d", Category::Conduits),
    ] {
        let mut t = tool(kind, key);
        let y = h.curves(cat) as f64 * 5000.0 + 10_000.0 * (kind as usize as f64);
        h.ground(&mut t, 0.0, y);
        h.ground(&mut t, 4000.0, y);
        h.ground(&mut t, 4000.0, y + 3000.0);
        let ev = h.typed(&mut t, "").expect("finish");
        h.exec(ev);
        assert_eq!(h.curves(cat), 2, "{kind:?}");
    }
    assert_eq!(h.fittings().len(), 3, "an elbow in each run");
}

#[test]
fn flex_duct_from_a_duct_end_is_tangent_to_it() {
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_duct",
        json!({"points": [[0.0, 0.0, 3000.0], [3000.0, 0.0, 3000.0]], "size": {"diameter": 200.0}, "level": h.l1}),
    );
    let duct = ids(&o["curves"])[0];
    let end = h.open(duct, 1);
    let mut t = tool(ToolKind::FlexDuct, "flex_duct.points");
    h.conn(&mut t, end);
    h.pt(&mut t, Point3::new(4000.0, 1000.0, 3000.0));
    h.pt(&mut t, Point3::new(5000.0, 1000.0, 3000.0));
    let ev = h.finish(&mut t);
    let v = cmd_json(&ev);
    assert_eq!(v["command"], "create_flex_duct");
    assert_eq!(v["start"]["element"], json!(duct));
    let t0: Vec3 = serde_json::from_value(v["start_tangent"].clone()).expect("tangent");
    assert!((t0.normalize().expect("dir").as_vec() - Vec3::X).length() < 1e-9);
    h.exec(ev);
    assert_eq!(h.curves(Category::FlexDuctCurves), 1);
    assert!(h
        .s
        .doc()
        .relationships()
        .any(|r| r.connectors.is_some() && r.elements.contains(&duct)));
}

#[test]
fn connector_picks_ignore_other_domains_and_typed_points_are_plain() {
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_conduit",
        json!({"points": [[0.0, 0.0, 2700.0], [3000.0, 0.0, 2700.0]], "level": h.l1}),
    );
    let conduit = ids(&o["curves"])[0];
    let c = h.open(conduit, 1);
    let mut t = tool(ToolKind::Pipe, "pipe.points_3d");
    h.conn(&mut t, c);
    assert_eq!(
        t.picks()[0].connector,
        None,
        "a conduit end is not a pipe connector"
    );
    t.cancel();
    assert_eq!(Pick::at(Point3::ORIGIN).connector, None);
}

#[test]
fn connect_into_routes_across_then_down_onto_the_target() {
    let mut h = h();
    let a = h.pipe(
        Point3::new(0.0, 0.0, 2700.0),
        Point3::new(3000.0, 0.0, 2700.0),
        80.0,
    );
    let riser = h.pipe(
        Point3::new(6000.0, 3000.0, 0.0),
        Point3::new(6000.0, 3000.0, 1000.0),
        80.0,
    );
    let (from, into) = (h.open(a, 1), h.open(riser, 1));
    let mut t = tool(ToolKind::Pipe, "pipe.to_connector");
    // Empty space is no start, and no target either.
    h.ground(&mut t, 100.0, 100.0);
    assert!(t.refusal(&h.ctx(None, None)).is_some());
    t.cancel();
    h.conn(&mut t, from);
    let preview = t.preview(&h.ctx(None, Some(into))).expect("preview");
    let refused = t.preview(&h.ctx(
        Some(snap(
            Point3::new(5000.0, 5000.0, 0.0),
            SnapKind::Ground,
            None,
        )),
        None,
    ));
    assert!(
        refused.is_none()
            || t.refusal(&h.ctx(
                Some(snap(
                    Point3::new(5000.0, 5000.0, 0.0),
                    SnapKind::Ground,
                    None
                )),
                None
            ))
            .is_some()
    );
    let ev = h.conn(&mut t, into);
    let v = cmd_json(&ev);
    assert_eq!(
        serde_json::to_value(&preview).expect("json"),
        v,
        "preview = execute"
    );
    assert_eq!(v["command"], "create_pipe");
    assert_eq!(v["start"]["element"], json!(a));
    assert_eq!(v["end"]["element"], json!(riser));
    let pts = points(&v);
    assert_eq!(pts.len(), 3, "{pts:?}");
    assert!(
        near(pts[1], Point3::new(6000.0, 3000.0, 2700.0)),
        "across first"
    );
    assert!(
        near(pts[2], Point3::new(6000.0, 3000.0, 1000.0)),
        "then down"
    );
    let out = h.exec(ev);
    assert_eq!(ids(&out["curves"]).len(), 2);
    assert!(
        h.s.doc()
            .relationships()
            .filter(|r| r.connectors.is_some())
            .count()
            >= 4,
        "both ends connect, through fittings"
    );
}

#[test]
fn connect_into_a_pipe_body_tees_square_and_leaves_a_family_connector_on_its_axis() {
    let mut h = h();
    let main = h.pipe(
        Point3::new(0.0, 9000.0, 1000.0),
        Point3::new(6000.0, 9000.0, 1000.0),
        50.0,
    );
    // An elbow with an open connector facing +y at (3000, 5000, 2700).
    let o = run(
        &mut h.s,
        "create_pipe",
        json!({"points": [[0.0, 5000.0, 2700.0], [3000.0, 5000.0, 2700.0], [3000.0, 7000.0, 2700.0]],
            "size": {"diameter": 50.0}, "level": h.l1}),
    );
    run(
        &mut h.s,
        "delete_elements",
        json!({"elements": [ids(&o["curves"])[1]]}),
    );
    let (elbow, _) = h.fittings()[0];
    let c = ConnectorScene::from_document(h.s.doc(), &[])
        .connectors
        .into_iter()
        .find(|c| c.element == elbow)
        .expect("open elbow connector");
    let mut t = tool(ToolKind::Pipe, "pipe.to_connector");
    h.conn(&mut t, c);
    let ev = h.on(&mut t, main, Point3::new(2000.0, 9025.0, 1025.0));
    let v = cmd_json(&ev);
    assert_eq!(v["end"]["element"], json!(main));
    let pts = points(&v);
    let out_dir = (pts[1] - pts[0]).normalize().expect("dir").as_vec();
    assert!(
        out_dir.dot(c.direction.as_vec()) > 1.0 - 1e-9,
        "out along the axis: {pts:?}"
    );
    let n = pts.len();
    let last_leg = (pts[n - 1] - pts[n - 2]).normalize().expect("dir").as_vec();
    assert!(
        last_leg.dot(Vec3::X).abs() < 1e-9,
        "the tee branch is square to the main: {pts:?}"
    );
    assert!(
        near(pts[1], Point3::new(3000.0, 9000.0, 2700.0)),
        "out as far as the target: {pts:?}"
    );
    h.exec(ev);
    assert_eq!(
        h.curves(Category::PipeCurves),
        1 + 2 + 3,
        "the main is split"
    );
    assert!(h.fittings().iter().any(|f| f.1 == FittingPartType::Tee));
}

#[test]
fn pick_lines_makes_one_run_per_chain_of_straight_edges() {
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 4000, "depth": 3000, "height": 2700}),
    );
    let bx: ElementId = serde_json::from_value(o["element"].clone()).expect("box");
    let mut t = tool(ToolKind::Pipe, "pipe.pick_lines");
    let edge = |p: Point3| snap(p, SnapKind::OnEdge, Some(bx));
    // Two top edges meeting at (4000, 0) in either order, and a bottom edge apart.
    for p in [
        Point3::new(4000.0, 1500.0, 2700.0),
        Point3::new(2000.0, 0.0, 2700.0),
        Point3::new(2000.0, 3000.0, 0.0),
    ] {
        t.click(&h.ctx(Some(edge(p)), None), false);
    }
    let ev = h.finish(&mut t);
    let cmds = all_json(&ev);
    assert_eq!(cmds.len(), 2);
    let p0 = points(&cmds[0]);
    assert_eq!(p0.len(), 3, "the two top edges are one run: {p0:?}");
    assert!(p0.iter().all(|p| (p.z - 2700.0).abs() <= VERTEX_TOL));
    assert!(near(p0[1], Point3::new(4000.0, 0.0, 2700.0)));
    assert_eq!(points(&cmds[1]).len(), 2);
    h.exec_all(ev);
    assert_eq!(h.curves(Category::PipeCurves), 3);
    assert_eq!(h.fittings().len(), 1, "an elbow at the corner");
    // Empty space is not a line.
    let mut t = tool(ToolKind::Pipe, "pipe.pick_lines");
    t.click(
        &h.ctx(
            Some(snap(
                Point3::new(9000.0, 9000.0, 0.0),
                SnapKind::Ground,
                None,
            )),
            None,
        ),
        false,
    );
    assert!(t.picks().is_empty(), "only edges are picked");
}

#[test]
fn parallel_runs_copy_an_l_run_at_the_spacing_with_mitred_corners() {
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [4000.0, 0.0, 2700.0], [4000.0, 3000.0, 2700.0]],
            "size": {"diameter": 50.0}, "level": h.l1}),
    );
    let first = ids(&o["curves"])[0];
    let mut t = tool(ToolKind::Pipe, "pipe.parallel");
    h.typed(&mut t, "*3").expect("count");
    h.on(&mut t, first, Point3::new(1000.0, 25.0, 2725.0));
    // The inside of the L (+y of the first leg), 300 mm across it, typed
    // with the cursor off square.
    let cursor = snap(Point3::new(1600.0, 800.0, 2700.0), SnapKind::Ground, None);
    let ev = t.typed("300", &h.ctx(Some(cursor), None)).expect("spacing");
    let cmds = all_json(&ev);
    assert_eq!(cmds.len(), 3);
    for (k, cmd) in cmds.iter().enumerate() {
        let d = 300.0 * (k + 1) as f64;
        let p = points(cmd);
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(near(p[0], Point3::new(0.0, d, 2700.0)), "{p:?}");
        assert!(
            near(p[1], Point3::new(4000.0 - d, d, 2700.0)),
            "mitred: {p:?}"
        );
        assert!(near(p[2], Point3::new(4000.0 - d, 3000.0, 2700.0)), "{p:?}");
        assert_eq!(cmd["size"]["diameter"], 50.0);
        assert!(cmd.get("start").is_none_or(|s| s.is_null()));
    }
    h.exec_all(ev);
    assert_eq!(h.curves(Category::PipeCurves), 2 * 4);
    // A pick on nothing is refused; *101 is too many.
    let mut t = tool(ToolKind::Pipe, "pipe.parallel");
    h.ground(&mut t, 100.0, 100.0);
    assert!(t.refusal(&h.ctx(None, None)).is_some());
}

#[test]
fn chains_corners_and_offsets_degenerate_tolerance_and_5_km() {
    use super::mep::{chains, corner_of, offset_run};
    let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
    // A gap within VERTEX_TOL joins; just beyond it starts a new chain.
    let joined = chains(vec![
        (p(0.0, 0.0), p(1000.0, 0.0)),
        (p(1000.0, VERTEX_TOL * 0.5), p(1000.0, 800.0)),
    ]);
    assert_eq!(joined.len(), 1);
    let apart = chains(vec![
        (p(0.0, 0.0), p(1000.0, 0.0)),
        (p(1000.0, VERTEX_TOL * 2.0), p(1000.0, 800.0)),
    ]);
    assert_eq!(apart.len(), 2);
    // Picked backwards and before the first: one chain in order.
    let c = chains(vec![
        (p(1000.0, 0.0), p(2000.0, 0.0)),
        (p(0.0, 0.0), p(1000.0, 0.0)),
        (p(2000.0, 500.0), p(2000.0, 0.0)),
    ]);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].len(), 4, "{:?}", c[0]);
    assert!(chains(Vec::new()).is_empty());
    // Parallel centre lines have no corner; crossing ones meet.
    assert!(corner_of(p(0.0, 0.0), p(1.0, 0.0), p(0.0, 5.0), p(1.0, 5.0)).is_none());
    let k = corner_of(
        p(0.0, 0.0),
        p(1000.0, 0.0),
        p(500.0, -300.0),
        p(500.0, 900.0),
    )
    .expect("corner");
    assert!(near(k, p(500.0, 0.0)));
    // 5 km out: an L with a riser in it keeps its mitre and moves the riser
    // with the leg beside it.
    let o = Vec3::new(5_000_000.0, -5_000_000.0, 0.0);
    let pts = [
        Point3::new(0.0, 0.0, 2700.0) + o,
        Point3::new(4000.0, 0.0, 2700.0) + o,
        Point3::new(4000.0, 0.0, 4000.0) + o,
        Point3::new(4000.0, 3000.0, 4000.0) + o,
    ];
    let n = |a: Point3, b: Point3| {
        let v = Vec3::Z.cross(b - a);
        let v = Vec3::new(v.x, v.y, 0.0);
        (v.length() > VERTEX_TOL).then(|| v * (1.0 / v.length()))
    };
    let normals: Vec<Option<Vec3>> = pts.windows(2).map(|w| n(w[0], w[1])).collect();
    assert!(normals[1].is_none(), "the riser has no horizontal side");
    let moved = offset_run(&pts, Vec3::Y, &normals, 300.0);
    assert!(near(moved[0], Point3::new(0.0, 300.0, 2700.0) + o));
    // The riser's foot and top both take the mitre of the legs beside it:
    // it stays plumb.
    assert!(
        near(moved[1], Point3::new(3700.0, 300.0, 2700.0) + o),
        "{moved:?}"
    );
    assert!(
        near(moved[2], Point3::new(3700.0, 300.0, 4000.0) + o),
        "{moved:?}"
    );
    assert!(
        near(moved[3], Point3::new(3700.0, 3000.0, 4000.0) + o),
        "{moved:?}"
    );
    // A riser at either end of a run moves with the leg next to it, not
    // along the cursor side.
    let ends = [
        Point3::new(0.0, 0.0, 0.0) + o,
        Point3::new(0.0, 0.0, 2700.0) + o,
        Point3::new(4000.0, 0.0, 2700.0) + o,
        Point3::new(4000.0, 0.0, 5000.0) + o,
    ];
    let normals: Vec<Option<Vec3>> = ends.windows(2).map(|w| n(w[0], w[1])).collect();
    let diagonal = Vec3::new(1.0, 1.0, 0.0) * 0.5f64.sqrt();
    let moved = offset_run(&ends, diagonal, &normals, 300.0);
    for (k, q) in moved.iter().enumerate() {
        assert!(near(*q, ends[k] + Vec3::Y * 300.0), "{k}: {moved:?}");
    }
    // A run that is only a riser goes along the picked side.
    let up = [
        Point3::new(0.0, 0.0, 0.0) + o,
        Point3::new(0.0, 0.0, 3000.0) + o,
    ];
    let moved = offset_run(&up, Vec3::X, &[None], 250.0);
    assert!(near(moved[1], Point3::new(250.0, 0.0, 3000.0) + o));
}

#[test]
fn parallel_refuses_no_spacing_and_too_many_and_keeps_a_duct_size() {
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_duct",
        json!({"points": [[0.0, 0.0, 3000.0], [5000.0, 0.0, 3000.0]],
            "size": {"width": 400.0, "height": 250.0}, "level": h.l1}),
    );
    let duct = ids(&o["curves"])[0];
    let mut t = tool(ToolKind::Duct, "duct.parallel");
    h.on(&mut t, duct, Point3::new(2500.0, 200.0, 3000.0));
    // The cursor straight above the pick: no horizontal spacing.
    let above = snap(Point3::new(2500.0, 0.0, 3500.0), SnapKind::Ground, None);
    assert!(!matches!(
        t.click(&h.ctx(Some(above), None), false),
        ToolEvent::Commit(_) | ToolEvent::CommitAll(_)
    ));
    let side = snap(Point3::new(2500.0, -800.0, 3000.0), SnapKind::Ground, None);
    let ev = t.click(&h.ctx(Some(side), None), false);
    let cmds = all_json(&ev);
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds[0]["command"], "create_duct");
    assert_eq!(cmds[0]["size"]["width"], 400.0);
    let p = points(&cmds[0]);
    assert!(near(p[0], Point3::new(0.0, -800.0, 3000.0)), "{p:?}");
    // An oblique cursor: the spacing is the distance across the duct.
    let mut t = tool(ToolKind::Duct, "duct.parallel");
    h.on(&mut t, duct, Point3::new(2500.0, 200.0, 3000.0));
    let oblique = snap(Point3::new(3100.0, -800.0, 3000.0), SnapKind::Ground, None);
    let p = points(&all_json(&t.click(&h.ctx(Some(oblique), None), false))[0]);
    assert!(
        near(p[0], Point3::new(0.0, -800.0, 3000.0)),
        "across, not 1000: {p:?}"
    );
    let mut t = tool(ToolKind::Duct, "duct.parallel");
    h.typed(&mut t, "*101").expect("count");
    h.on(&mut t, duct, Point3::new(2500.0, 200.0, 3000.0));
    assert!(t.refusal(&h.ctx(Some(side), None)).is_some(), "at most 100");
}

#[test]
fn end_grips_move_one_end_and_plus_glyphs_draw_on_from_open_ends() {
    use super::mep::{curve_ends, end_moved, from_open_end, open_ends};
    let mut h = h();
    let o = run(
        &mut h.s,
        "create_pipe",
        json!({"points": [[0.0, 0.0, 2700.0], [4000.0, 0.0, 2700.0], [4000.0, 3000.0, 2700.0]],
            "size": {"diameter": 50.0}, "level": h.l1}),
    );
    let c = ids(&o["curves"]);
    let (first, second) = (c[0], c[1]);
    // Each curve has one open end: the run's ends.
    let open: Vec<u32> = open_ends(h.s.doc(), first).iter().map(|e| e.0).collect();
    assert_eq!(open, [0], "the elbow uses the first pipe's end");
    assert_eq!(open_ends(h.s.doc(), second).len(), 1);
    // Dragging the open start (to another height: kept) is one set_pipe.
    let cmd = end_moved(h.s.doc(), first, true, Point3::new(-1000.0, 0.0, 0.0)).expect("moved");
    let v = serde_json::to_value(&cmd).expect("json");
    assert_eq!(v["command"], "set_pipe");
    assert!(near(
        serde_json::from_value(v["start"].clone()).expect("start"),
        Point3::new(-1000.0, 0.0, 2700.0)
    ));
    h.exec(ToolEvent::Commit(cmd));
    let (a, _) = curve_ends(h.s.doc(), first).expect("ends");
    assert!(near(a, Point3::new(-1000.0, 0.0, 2700.0)));
    assert_eq!(h.fittings().len(), 1, "the elbow stays");
    // Nothing moved, or too short: no command.
    assert!(end_moved(h.s.doc(), first, true, a).is_none());
    let (_, b) = curve_ends(h.s.doc(), first).expect("ends");
    assert!(end_moved(
        h.s.doc(),
        first,
        true,
        b + Vec3::X * (SHORT_CURVE_TOL * -0.5)
    )
    .is_none());
    // Not an MEP curve: nothing.
    assert!(curve_ends(h.s.doc(), h.l1).is_none());
    assert!(open_ends(h.s.doc(), h.l1).is_empty());
    // The + of the open end: the Pipe tool on From connector, end picked.
    let (kind, key, pick) =
        from_open_end(h.s.doc(), second, open_ends(h.s.doc(), second)[0].0).expect("plus");
    assert_eq!(kind, ToolKind::Pipe);
    assert_eq!(key, "pipe.from_connector");
    let mut t = ToolState::new(kind);
    assert!(t.set_method_key(&key));
    t.seed_pick(pick);
    h.pt(&mut t, Point3::new(6000.0, 3000.0, 2700.0));
    let v = cmd_json(&h.finish(&mut t));
    assert_eq!(v["start"]["element"], json!(second));
    // A riser's end moves along its axis: its length changes, it stays
    // plumb; through its foot it is refused.
    let riser = h.pipe(
        Point3::new(8000.0, 0.0, 0.0),
        Point3::new(8000.0, 0.0, 3000.0),
        80.0,
    );
    assert!(super::mep::riser_axis(h.s.doc(), riser, false).is_some());
    assert!(super::mep::riser_axis(h.s.doc(), first, true).is_none());
    let cmd =
        end_moved(h.s.doc(), riser, false, Point3::new(8500.0, 300.0, 4000.0)).expect("longer");
    h.exec(ToolEvent::Commit(cmd));
    let (a, b) = curve_ends(h.s.doc(), riser).expect("ends");
    assert!(
        near(a, Point3::new(8000.0, 0.0, 0.0)) && near(b, Point3::new(8000.0, 0.0, 4000.0)),
        "{a:?} {b:?}"
    );
    assert!(end_moved(h.s.doc(), riser, false, Point3::new(8000.0, 0.0, -500.0)).is_none());
    // A sloped pipe keeps its slope: 1 % down over 4 m, dragged to 6 m.
    let sloped = h.pipe(
        Point3::new(0.0, 5000.0, 3000.0),
        Point3::new(4000.0, 5000.0, 2960.0),
        80.0,
    );
    let cmd = end_moved(h.s.doc(), sloped, false, Point3::new(6000.0, 5000.0, 0.0)).expect("moved");
    h.exec(ToolEvent::Commit(cmd));
    let (_, b) = curve_ends(h.s.doc(), sloped).expect("ends");
    assert!(near(b, Point3::new(6000.0, 5000.0, 2940.0)), "{b:?}");
    // 5 km out: an end drag keeps its height and length exactly.
    let far = Vec3::new(5_000_000.0, -5_000_000.0, 0.0);
    let p = h.pipe(
        Point3::new(0.0, 0.0, 2700.0) + far,
        Point3::new(3000.0, 0.0, 2700.0) + far,
        80.0,
    );
    let cmd = end_moved(h.s.doc(), p, false, Point3::new(3500.0, 0.0, 0.0) + far).expect("moved");
    h.exec(ToolEvent::Commit(cmd));
    let (_, b) = curve_ends(h.s.doc(), p).expect("ends");
    assert!(near(b, Point3::new(3500.0, 0.0, 2700.0) + far), "{b:?}");
}

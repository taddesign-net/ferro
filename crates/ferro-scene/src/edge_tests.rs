//! Soft and hidden edges per style and for picking (ADR 0030 amendment 4 §4).

use super::*;
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::topo::{Body, EdgeId};
use ferro_core::{Document, Session};
use serde_json::{json, Value};

const VIEWS: [EdgeView; 4] = [
    EdgeView::Shaded,
    EdgeView::HiddenLine,
    EdgeView::Wireframe,
    EdgeView::Editing,
];

fn session() -> Session {
    Session::new(Document::new("t"), Box::new(SequentialIds::new(1)))
}

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).expect("command");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

/// A 2 × 1 × 3 m box at `origin` turned `deg` about Z, with one edge soft
/// and another hidden: the box, its soft edge and its hidden edge.
fn box_with_sets(origin: [f64; 3], deg: f64) -> (Session, ElementId, EdgeId, EdgeId) {
    let mut s = session();
    let out = run(
        &mut s,
        "create_box",
        json!({"origin": {"x": origin[0], "y": origin[1], "z": origin[2]},
               "width": 2000, "depth": 1000, "height": 3000}),
    );
    let e: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    if deg.abs() > 0.0 {
        run(
            &mut s,
            "rotate_elements",
            json!({"elements": [e], "center": {"x": origin[0], "y": origin[1], "z": 0},
                   "angle": deg.to_radians()}),
        );
    }
    let ids: Vec<EdgeId> = body(&s, e).edges().map(|(id, _, _)| id).collect();
    let (soft, hidden) = (ids[0], ids[1]);
    run(
        &mut s,
        "soften_edges",
        json!({"element": e, "edges": [soft]}),
    );
    run(
        &mut s,
        "hide_edges",
        json!({"element": e, "edges": [hidden]}),
    );
    (s, e, soft, hidden)
}

fn body(s: &Session, e: ElementId) -> Body {
    s.doc()
        .get(e)
        .and_then(|x| x.geometry())
        .expect("a body")
        .clone()
}

/// (solid, dashed) line counts drawn in `view`.
fn counts(b: &Body, view: EdgeView) -> (usize, usize) {
    let d = drawn_edges(b, view);
    let dashed = d.iter().filter(|(_, _, dashed)| *dashed).count();
    (d.len() - dashed, dashed)
}

#[test]
fn each_style_draws_its_sets() {
    let (s, e, soft, hidden) = box_with_sets([0.0, 0.0, 0.0], 0.0);
    let b = body(&s, e);
    assert_eq!(edge_kind(&b, soft), EdgeKind::Soft);
    assert_eq!(edge_kind(&b, hidden), EdgeKind::Hidden);
    // 12 box edges: 10 hard, 1 soft, 1 hidden.
    assert_eq!(counts(&b, EdgeView::Shaded), (10, 0));
    assert_eq!(counts(&b, EdgeView::HiddenLine), (10, 0));
    assert_eq!(counts(&b, EdgeView::Wireframe), (10, 1));
    assert_eq!(counts(&b, EdgeView::Editing), (10, 2));
    assert_eq!(visible_edges(&b).len(), 10);
    // The rule itself, per kind and view.
    for v in VIEWS {
        assert_eq!(EdgeKind::Hard.drawn(v), Some(false), "{v:?}");
    }
    assert_eq!(EdgeKind::Soft.drawn(EdgeView::Shaded), None);
    assert_eq!(EdgeKind::Soft.drawn(EdgeView::HiddenLine), None);
    assert_eq!(EdgeKind::Soft.drawn(EdgeView::Wireframe), Some(true));
    assert_eq!(EdgeKind::Soft.drawn(EdgeView::Editing), Some(true));
    assert_eq!(EdgeKind::Hidden.drawn(EdgeView::Wireframe), None);
    assert_eq!(EdgeKind::Hidden.drawn(EdgeView::Editing), Some(true));
}

#[test]
fn a_hidden_edge_is_a_pick_target_only_in_editing() {
    let (s, e, soft, hidden) = box_with_sets([0.0, 0.0, 0.0], 0.0);
    let b = body(&s, e);
    let outside = pick_edges(&b, false);
    let inside = pick_edges(&b, true);
    assert_eq!((outside.len(), inside.len()), (11, 12));
    assert!(!outside.contains(&hidden) && inside.contains(&hidden));
    assert!(outside.contains(&soft) && inside.contains(&soft));
    assert!(EdgeKind::Hard.pickable(false) && EdgeKind::Soft.pickable(false));
    assert!(!EdgeKind::Hidden.pickable(false) && EdgeKind::Hidden.pickable(true));
}

#[test]
fn the_sets_follow_the_body_turned_0_30_45_degrees_and_5_km_out() {
    for origin in [[0.0, 0.0, 0.0], [5.0e6, -5.0e6, 0.0]] {
        for deg in [0.0, 30.0, 45.0] {
            let (s, e, soft, hidden) = box_with_sets(origin, deg);
            let b = body(&s, e);
            let at = |id: EdgeId| {
                b.edges()
                    .find(|(x, _, _)| *x == id)
                    .map(|(_, p, q)| (p, q))
                    .expect("edge")
            };
            let pick = drawn_edges(&b, EdgeView::Editing);
            for (id, what) in [(soft, "soft"), (hidden, "hidden")] {
                let (p, q) = at(id);
                assert!(
                    pick.iter().any(|(a, c, dashed)| *dashed
                        && a.distance_to(p) < ferro_core::math::tol::VERTEX_TOL
                        && c.distance_to(q) < ferro_core::math::tol::VERTEX_TOL),
                    "{origin:?} {deg}°: the {what} edge is drawn dashed where it is"
                );
            }
            assert_eq!(counts(&b, EdgeView::Shaded), (10, 0), "{origin:?} {deg}°");
        }
    }
}

#[test]
fn the_scene_keeps_the_sets_and_never_shares_a_mesh_across_them() {
    let (mut s, e, _, _) = box_with_sets([0.0, 0.0, 0.0], 0.0);
    let plain = {
        let out = run(
            &mut s,
            "create_box",
            json!({"origin": {"x": 10000, "y": 0, "z": 0},
                   "width": 2000, "depth": 1000, "height": 3000}),
        );
        serde_json::from_value::<ElementId>(out["element"].clone()).expect("id")
    };
    let sc = DisplayScene::from_document(s.doc());
    let (_, m) = sc.local_mesh(e).expect("mesh");
    assert_eq!(
        (m.edges.len(), m.soft_edges.len(), m.hidden_edges.len()),
        (10, 1, 1)
    );
    let (_, p) = sc.local_mesh(plain).expect("mesh");
    assert_eq!(
        (p.edges.len(), p.soft_edges.len(), p.hidden_edges.len()),
        (12, 0, 0)
    );
    assert_eq!(sc.shared_meshes().count(), 2, "same shape, other sets");
}

#[test]
fn an_empty_body_draws_and_picks_nothing() {
    let empty = Body::default();
    for v in VIEWS {
        assert!(drawn_edges(&empty, v).is_empty());
    }
    assert!(pick_edges(&empty, true).is_empty());
    assert!(body_edges(&empty).is_empty());
}

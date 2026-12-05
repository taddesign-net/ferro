//! Soft and hidden edges as snap targets (ADR 0030 amendment 4 §4): a
//! hidden edge snaps only while its Form is edited; a soft edge always.

use ferro_core::model::ElementId;
use ferro_core::ops::commands::RotateElements;
use ferro_core::ops::edge_commands::{HideEdges, SoftenEdges};
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::topo::EdgeId;
use ferro_core::{Angle, Document, Point3, Session, UnitVec3};
use ferro_snap::*;

/// Plan view, 1 px = 10 mm, screen y down = model -y.
struct Top;
impl Projector for Top {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
    }
}

const SIZE: [f64; 3] = [4000.0, 2000.0, 1500.0];

/// A box Form at `at` turned `deg` about z, its front top edge hidden and
/// its back top edge soft: (document, Form, hidden edge, soft edge).
fn form(deg: f64, at: Point3) -> (Document, ElementId, [Point3; 2], [Point3; 2]) {
    let mut s = Session::new(Document::new("edges"), Box::new(SequentialIds::new(1)));
    let ctx = ExecContext::user();
    let args = serde_json::json!({"origin": {"x": at.x, "y": at.y, "z": at.z},
        "width": SIZE[0], "depth": SIZE[1], "height": SIZE[2]});
    let out = s
        .execute(
            AnyCommand::from_tool("create_box", &args).expect("args"),
            &ctx,
        )
        .expect("box")
        .output;
    let e: ElementId = serde_json::from_value(out["element"].clone()).expect("id");
    let turn = RotateElements {
        elements: vec![e],
        center: at,
        angle: Angle::from_deg(deg),
    };
    s.execute(turn.into(), &ctx).expect("turned");
    // The top edges along x, told apart by their local y (0 front, depth back).
    let (c, sn) = (deg.to_radians().cos(), deg.to_radians().sin());
    let local_y = |p: Point3| -(p.x - at.x) * sn + (p.y - at.y) * c;
    let top = at.z + SIZE[2];
    let pick = |s: &Session, y: f64| -> (EdgeId, [Point3; 2]) {
        let body = s.doc().get(e).and_then(|x| x.geometry()).expect("body");
        body.edges()
            .find(|(_, a, b)| {
                (a.z - top).abs() < 1e-6
                    && (b.z - top).abs() < 1e-6
                    && (local_y(*a) - y).abs() < 1e-3
                    && (local_y(*b) - y).abs() < 1e-3
            })
            .map(|(id, a, b)| (id, [a, b]))
            .expect("a top edge")
    };
    let (front, front_pts) = pick(&s, 0.0);
    let (back, back_pts) = pick(&s, SIZE[1]);
    let hide = HideEdges {
        element: e,
        edges: vec![front],
        hidden: true,
    };
    let soften = SoftenEdges {
        element: e,
        edges: vec![back],
        soft: true,
    };
    s.execute(hide.into(), &ctx).expect("hidden");
    s.execute(soften.into(), &ctx).expect("soft");
    (s.doc().clone(), e, front_pts, back_pts)
}

/// The snap looking straight down at the point `t` along `edge`.
fn snap_along(sc: &SnapScene, edge: [Point3; 2], t: f64) -> SnapResult {
    let p = edge[0] + (edge[1] - edge[0]) * t;
    let ray = Ray {
        origin: Point3::new(p.x, p.y, p.z + 100_000.0),
        dir: -UnitVec3::Z,
    };
    let c = Top.project(p).expect("projects");
    snap(sc, &ray, c, &Top, None, &SnapSettings::default()).expect("a snap")
}

fn on_edge(r: &SnapResult) -> bool {
    matches!(r.kind, SnapKind::OnEdge | SnapKind::Midpoint)
}

#[test]
fn a_hidden_edge_snaps_only_while_its_form_is_edited() {
    let at = Point3::new(0.0, 0.0, 0.0);
    let (doc, e, hidden, _) = form(0.0, at);
    let free = SnapScene::from_document(&doc, &[]);
    for t in [0.25, 0.5] {
        let r = snap_along(&free, hidden, t);
        assert!(!on_edge(&r), "t = {t}: {:?}", r.kind);
    }
    let edited = SnapScene::from_document_editing(&doc, &[], Some(e));
    assert_eq!(edited.editing, Some(e));
    assert_eq!(snap_along(&edited, hidden, 0.25).kind, SnapKind::OnEdge);
    assert_eq!(snap_along(&edited, hidden, 0.5).kind, SnapKind::Midpoint);
    // Another element edited: still not a target.
    let other = SnapScene::from_document_editing(&doc, &[], Some(ElementId(999)));
    assert!(!on_edge(&snap_along(&other, hidden, 0.25)));
}

#[test]
fn a_soft_edge_always_snaps() {
    let (doc, e, _, soft) = form(0.0, Point3::new(0.0, 0.0, 0.0));
    for sc in [
        SnapScene::from_document(&doc, &[]),
        SnapScene::from_document_editing(&doc, &[], Some(e)),
    ] {
        assert_eq!(snap_along(&sc, soft, 0.25).kind, SnapKind::OnEdge);
        assert_eq!(snap_along(&sc, soft, 0.5).kind, SnapKind::Midpoint);
    }
}

#[test]
fn the_rule_holds_turned_0_30_45_degrees_and_5_km_out() {
    for at in [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(5.0e6, -5.0e6, 3000.0),
    ] {
        for deg in [0.0, 30.0, 45.0] {
            let (doc, e, hidden, soft) = form(deg, at);
            let free = SnapScene::from_document(&doc, &[]);
            let edited = SnapScene::from_document_editing(&doc, &[], Some(e));
            let what = format!("{deg}° at {at:?}");
            assert!(!on_edge(&snap_along(&free, hidden, 0.25)), "{what}");
            assert!(on_edge(&snap_along(&edited, hidden, 0.25)), "{what}");
            assert!(on_edge(&snap_along(&free, soft, 0.25)), "{what}");
            // The point still lands on the edge, within the tolerance.
            let r = snap_along(&edited, hidden, 0.25);
            let want = hidden[0] + (hidden[1] - hidden[0]) * 0.25;
            assert!(r.point.distance_to(want) < 1e-3, "{what}: {:?}", r.point);
        }
    }
}

#[test]
fn a_hidden_edge_leaves_its_vertices_and_faces_as_targets() {
    let (doc, _, hidden, _) = form(0.0, Point3::new(0.0, 0.0, 0.0));
    let free = SnapScene::from_document(&doc, &[]);
    // The corner stays (other edges meet there); the top face stays under it.
    assert_eq!(snap_along(&free, hidden, 0.0).kind, SnapKind::Endpoint);
    let mid = snap_along(&free, hidden, 0.5);
    assert_eq!(mid.kind, SnapKind::OnFace, "{mid:?}");
}

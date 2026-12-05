//! The pointer and the snap in `Interaction` (ADR 0038 §3, §5), through
//! the harness: real snaps from a `Projection`, the locks, the editing
//! filter, the connector snap, the preview and the serde form of `Input`.

use crate::harness::{Harness, MM_PER_POINT, RECT};
use crate::interaction::{Button, EditInput, Input, InputKey, Modifiers, SelectFrom, SelectionOp};
use crate::pointer::{Pointer, SnapInputs};
use crate::projection::Projection;
use crate::tools::ToolKind;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::ElementId;
use ferro_core::{Point3, Vec3};
use ferro_snap::{Axis, SnapKind};
use serde_json::json;

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
};

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
};

fn start(h: &mut Harness, tool: ToolKind) {
    h.send(Input::StartTool { tool, method: None });
}

fn snap_kind(h: &Harness) -> Option<SnapKind> {
    h.interaction.hover()?.snap.map(|s| s.kind)
}

fn snap_point(h: &Harness) -> Point3 {
    h.interaction
        .hover()
        .and_then(|x| x.snap)
        .expect("a snap")
        .point
}

#[test]
fn pointer_at_puts_the_cursor_on_the_point_and_the_ray_through_it() {
    let far = Point3::new(5.0e6, -5.0e6, 1200.0);
    for target in [Point3::new(1500.0, 800.0, 300.0), far] {
        for deg in [0.0f64, 30.0, 45.0] {
            let (s, c) = deg.to_radians().sin_cos();
            let eye = target + Vec3::new(-8000.0 * c, -8000.0 * s, 5000.0);
            let view = Projection::looking(eye, target, Vec3::Z, 0.8, false, RECT).expect("view");
            let p = target + Vec3::new(400.0, -250.0, 100.0);
            let pointer = Pointer::at(p, view).expect("in front");
            let ray = pointer.ray().expect("a ray");
            let miss = (p - ray.origin).cross(ray.dir.as_vec()).length();
            assert!(miss < VERTEX_TOL, "{deg}°: {miss} mm off the ray");
            assert_eq!(pointer.modifiers, NONE);
        }
    }
}

#[test]
fn a_point_behind_the_eye_or_a_degenerate_view_gives_no_pointer() {
    let view = Projection::looking(
        Point3::new(0.0, -5000.0, 1000.0),
        Point3::new(0.0, 0.0, 1000.0),
        Vec3::Z,
        0.8,
        false,
        RECT,
    )
    .expect("view");
    assert!(Pointer::at(Point3::new(0.0, -9000.0, 1000.0), view).is_none());
    let flat = Projection {
        origin: Point3::ORIGIN,
        view_proj: [0.0; 16],
        rect: RECT,
    };
    let mut h = Harness::new();
    let out = h.send(Input::Pointer(Pointer {
        cursor: [600.0, 400.0],
        projection: flat,
        modifiers: NONE,
    }));
    assert_eq!(
        out.refusal.map(|f| f.code).as_deref(),
        Some("ferro.interaction.bad_input")
    );
    assert!(h.interaction.hover().is_none());
    let out = h.send(Input::Click {
        button: Button::Primary,
        modifiers: NONE,
    });
    assert!(out.refusal.is_some(), "no click without a ray");
}

#[test]
fn a_corner_snaps_as_an_endpoint_5_km_out_and_turned_0_30_45_degrees() {
    for origin in [[0.0, 0.0, 0.0], [5.0e6, -5.0e6, 0.0]] {
        for deg in [0.0f64, 30.0, 45.0] {
            let mut h = Harness::new();
            let b = h.box_at(origin, [2000.0, 1000.0, 1000.0]);
            h.run(
                "rotate_elements",
                json!({"elements": [b], "center": origin, "angle": deg.to_radians()}),
            );
            let (s, c) = deg.to_radians().sin_cos();
            let corner = Point3::new(
                origin[0] + 2000.0 * c - 1000.0 * s,
                origin[1] + 2000.0 * s + 1000.0 * c,
                1000.0,
            );
            // A few points off the corner on screen still snap to it.
            h.hover(corner + Vec3::new(6.0, -4.0, 0.0), NONE);
            let hover = h.interaction.hover().expect("hover");
            let snap = hover.snap.expect("a snap");
            assert_eq!(snap.kind, SnapKind::Endpoint, "{origin:?} {deg}°");
            assert_eq!(snap.element, Some(b));
            assert!(
                snap.point.distance_to(corner) < VERTEX_TOL,
                "{origin:?} {deg}°"
            );
        }
    }
}

#[test]
fn the_ground_is_the_active_level_and_hidden_elements_never_snap() {
    let mut h = Harness::new();
    let b = h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    let over_b = Point3::new(1000.0, 500.0, 0.0);
    h.hover(over_b, NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnFace));
    h.interaction.set_snap_inputs(SnapInputs {
        level: Some((h.level, 3000.0)),
        frame: None,
        hidden: vec![b],
    });
    h.hover(over_b, NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::Ground));
    assert!((snap_point(&h).z - 3000.0).abs() < VERTEX_TOL);
    // The cache follows the inputs and the document.
    h.interaction.set_snap_inputs(SnapInputs::default());
    h.hover(over_b, NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnFace));
    h.run("delete_elements", json!({ "elements": [b] }));
    h.hover(over_b, NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::Ground));
}

#[test]
fn arrow_keys_lock_an_axis_and_a_click_or_esc_releases_it() {
    let mut h = Harness::new();
    start(&mut h, ToolKind::Line);
    h.click_at(Point3::ORIGIN, NONE);
    h.key(InputKey::ArrowRight);
    assert_eq!(h.interaction.locks().axis, Some(Axis::X));
    h.hover(Point3::new(1000.0, 300.0, 0.0), NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::X)));
    assert!(snap_point(&h).distance_to(Point3::new(1000.0, 0.0, 0.0)) < VERTEX_TOL);
    // Again releases; ← and ↑ lock green and blue.
    h.key(InputKey::ArrowRight);
    assert_eq!(h.interaction.locks().axis, None);
    h.key(InputKey::ArrowLeft);
    assert_eq!(h.interaction.locks().axis, Some(Axis::Y));
    h.key(InputKey::ArrowUp);
    assert_eq!(h.interaction.locks().axis, Some(Axis::Z));
    // The lock applies at once to where the pointer is.
    assert_eq!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::Z)));
    h.click_at(Point3::new(1000.0, 300.0, 0.0), NONE);
    assert!(!h.interaction.locks().any(), "a click releases the lock");
    h.key(InputKey::ArrowRight);
    h.key(InputKey::Esc);
    assert_eq!(h.interaction.locks().axis, None, "Esc releases it");
}

#[test]
fn arrow_down_locks_parallel_then_perpendicular_to_the_hovered_edge() {
    let mut h = Harness::new();
    h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    start(&mut h, ToolKind::Line);
    // Hovering the box's top front edge makes red the reference.
    h.hover(Point3::new(500.0, 0.0, 1000.0), NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnEdge));
    let a = Point3::new(5000.0, 5000.0, 0.0);
    h.click_at(a, NONE);
    h.key(InputKey::ArrowDown);
    assert_eq!(h.interaction.locks().edge, Some(SnapKind::Parallel));
    h.hover(Point3::new(6000.0, 5400.0, 0.0), NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::Parallel));
    assert!(snap_point(&h).distance_to(Point3::new(6000.0, 5000.0, 0.0)) < VERTEX_TOL);
    h.key(InputKey::ArrowDown);
    assert_eq!(h.interaction.locks().edge, Some(SnapKind::Perpendicular));
    assert_eq!(snap_kind(&h), Some(SnapKind::Perpendicular));
    assert!(snap_point(&h).distance_to(Point3::new(5000.0, 5400.0, 0.0)) < VERTEX_TOL);
    h.key(InputKey::ArrowDown);
    assert!(!h.interaction.locks().any());
}

#[test]
fn shift_keeps_the_inferred_axis_until_it_is_let_go() {
    let mut h = Harness::new();
    start(&mut h, ToolKind::Line);
    h.click_at(Point3::ORIGIN, NONE);
    h.hover(Point3::new(1000.0, 3.0, 0.0), SHIFT);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::X)));
    assert!(h.interaction.locks().shift.is_some());
    h.hover(Point3::new(1500.0, 400.0, 0.0), SHIFT);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::X)));
    assert!(snap_point(&h).distance_to(Point3::new(1500.0, 0.0, 0.0)) < VERTEX_TOL);
    h.hover(Point3::new(1500.0, 400.0, 0.0), NONE);
    assert!(h.interaction.locks().shift.is_none());
    assert_ne!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::X)));
}

#[test]
fn while_editing_other_elements_snap_but_are_not_picked() {
    let mut h = Harness::new();
    let a = h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    let b = h.box_at([5000.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    h.send(Input::Edit(EditInput::Enter(a)));
    h.hover(Point3::new(6000.0, 500.0, 0.0), NONE);
    let hover = h.interaction.hover().expect("hover");
    assert_eq!(hover.under, Some(b));
    let snap = hover.snap.expect("its face still snaps");
    assert_eq!((snap.element, snap.face), (None, None));
    assert!((snap.point.z - 1000.0).abs() < VERTEX_TOL);
    h.hover(Point3::new(1000.0, 500.0, 0.0), NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnFace));
    assert_eq!(h.interaction.hover().and_then(|x| x.snap?.element), Some(a));
}

#[test]
fn a_press_snaps_without_the_anchor() {
    let mut h = Harness::new();
    start(&mut h, ToolKind::Line);
    h.click_at(Point3::ORIGIN, NONE);
    let p = Point3::new(1000.0, 3.0, 0.0);
    h.hover(p, NONE);
    assert_eq!(snap_kind(&h), Some(SnapKind::OnAxis(Axis::X)));
    let view = Projection::plan(p, MM_PER_POINT, RECT).expect("plan");
    let pointer = Pointer::at(p, view).expect("pointer");
    let doc = h.session.doc().clone();
    let press = h.interaction.press_snap(&doc, &pointer).expect("a snap");
    assert_eq!(press.kind, SnapKind::Ground);
}

#[test]
fn an_open_connector_snaps_for_the_mep_tool_of_its_domain() {
    let mut h = Harness::new();
    let level = h.level;
    h.run(
        "create_duct",
        json!({"points": [[0.0, 0.0, 3000.0], [3000.0, 0.0, 3000.0]], "size": {"diameter": 200.0}, "level": level}),
    );
    let near_end = Point3::new(3010.0, 5.0, 3000.0);
    start(&mut h, ToolKind::Duct);
    h.hover(near_end, NONE);
    let c = h
        .interaction
        .hover()
        .and_then(|x| x.connector)
        .expect("the duct's end");
    assert!(c.point.distance_to(Point3::new(3000.0, 0.0, 3000.0)) < VERTEX_TOL);
    // A lock turns it off; a tool of another domain never sees it.
    h.key(InputKey::ArrowRight);
    assert!(h.interaction.hover().and_then(|x| x.connector).is_none());
    start(&mut h, ToolKind::Pipe);
    h.hover(near_end, NONE);
    assert!(h.interaction.hover().and_then(|x| x.connector).is_none());
}

#[test]
fn the_output_carries_the_running_tools_preview() {
    let mut h = Harness::new();
    let out = h.hover(Point3::new(500.0, 500.0, 0.0), NONE);
    assert!(out.preview.is_none(), "Select has no ghost");
    start(&mut h, ToolKind::Rectangle);
    h.click_at(Point3::ORIGIN, NONE);
    let out = h.hover(Point3::new(3000.0, 2000.0, 0.0), NONE);
    assert!(out.preview.is_some(), "the rectangle's ghost");
    let out = h.key(InputKey::Esc);
    assert!(out.preview.is_none(), "Esc drops it");
}

#[test]
fn inputs_have_a_stable_snake_case_serde_form() {
    let cases = [
        (
            json!({"start_tool": {"tool": "push_pull"}}),
            Input::StartTool {
                tool: ToolKind::PushPull,
                method: None,
            },
        ),
        (
            json!({"start_tool": {"tool": "wall", "method": "wall.chain"}}),
            Input::StartTool {
                tool: ToolKind::Wall,
                method: Some("wall.chain".into()),
            },
        ),
        (
            json!({"click": {}}),
            Input::Click {
                button: Button::Primary,
                modifiers: NONE,
            },
        ),
        (
            json!({"double_click": {"modifiers": {"shift": true}}}),
            Input::DoubleClick {
                button: Button::Primary,
                modifiers: SHIFT,
            },
        ),
        (
            json!({"key": {"key": "arrow_down"}}),
            Input::Key {
                key: InputKey::ArrowDown,
                modifiers: NONE,
            },
        ),
        (
            json!({"select": {"ids": [3, 4], "op": "toggle"}}),
            Input::Select {
                ids: vec![ElementId(3), ElementId(4)],
                op: SelectionOp::Toggle,
                from: SelectFrom::ById,
            },
        ),
        (
            json!({"edit": {"enter": 7}}),
            Input::Edit(EditInput::Enter(ElementId(7))),
        ),
        (json!({"edit": "finish"}), Input::Edit(EditInput::Finish)),
        (
            json!({"answer": {"choice": "continue"}}),
            Input::Answer {
                choice: "continue".into(),
            },
        ),
        (
            json!({"undone": {"step": "create_wall", "depth": 2}}),
            Input::Undone {
                step: "create_wall".into(),
                depth: 2,
            },
        ),
    ];
    for (v, input) in cases {
        let got: Input = serde_json::from_value(v.clone()).expect("parses");
        assert_eq!(got, input, "{v}");
        let back: Input = serde_json::from_value(serde_json::to_value(&input).expect("json"))
            .expect("round trip");
        assert_eq!(back, input);
    }
    // A pointer 5 km out keeps its exact view through JSON.
    let view = Projection::plan(Point3::new(5.0e6, -5.0e6, 0.0), 2.0, RECT).expect("plan");
    let p = Point3::new(5.0e6 + 0.5, -5.0e6 + 0.25, 0.0);
    let input = Input::Pointer(Pointer::at(p, view).expect("pointer"));
    let text = serde_json::to_string(&input).expect("json");
    let back: Input = serde_json::from_str(&text).expect("parses");
    assert_eq!(back, input);
    // An unknown tag is refused, not guessed.
    assert!(serde_json::from_value::<Input>(json!({"tap": {}})).is_err());
}

#[test]
fn a_harness_click_commits_where_the_snap_put_it() {
    let mut h = Harness::new();
    h.box_at([0.0, 0.0, 0.0], [2000.0, 1000.0, 1000.0]);
    start(&mut h, ToolKind::Line);
    // Near the box's top corner: the line starts on the corner itself.
    h.click_at(Point3::new(2004.0, 997.0, 0.0), NONE);
    let anchor = h.interaction.tool().anchor().expect("a first pick");
    assert!(anchor.distance_to(Point3::new(2000.0, 1000.0, 1000.0)) < VERTEX_TOL);
}

#[test]
fn a_hidden_edge_snaps_only_while_its_form_is_edited() {
    for o in [Point3::ORIGIN, Point3::new(5.0e6, -5.0e6, 0.0)] {
        let mut h = Harness::new();
        let b = h.box_at([o.x, o.y, o.z], [2000.0, 1000.0, 1000.0]);
        let body = h.session.doc().get(b).and_then(|e| e.geometry()).cloned();
        let body = body.expect("a box body");
        let front_top =
            |p: Point3| (p.y - o.y).abs() < VERTEX_TOL && (p.z - 1000.0).abs() < VERTEX_TOL;
        let edge = body
            .edges()
            .find(|(_, a, c)| front_top(*a) && front_top(*c))
            .map(|(e, _, _)| e)
            .expect("the top front edge");
        h.run("hide_edges", json!({"element": b, "edges": [edge]}));
        start(&mut h, ToolKind::Line);
        let p = o + Vec3::new(500.0, 0.0, 1000.0);
        let eye = p + Vec3::new(-2000.0, -6000.0, 4000.0);
        let on_hidden = |h: &Harness| {
            h.interaction
                .hover()
                .and_then(|x| x.snap)
                .is_some_and(|s| s.kind == SnapKind::OnEdge && front_top(s.point))
        };
        h.hover_from(eye, p, NONE);
        assert!(!on_hidden(&h), "not editing");
        h.send(Input::Edit(EditInput::Enter(b)));
        start(&mut h, ToolKind::Line);
        h.hover_from(eye, p, NONE);
        assert!(on_hidden(&h), "editing its Form");
        h.send(Input::Edit(EditInput::Finish));
        start(&mut h, ToolKind::Line);
        h.hover_from(eye, p, NONE);
        assert!(!on_hidden(&h), "editing left");
    }
}

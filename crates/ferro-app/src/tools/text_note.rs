//! Text tool methods (ADR 0016 §9): click, box, leader, on a face.

use super::method::{DrawingMethod, MethodInput, PickRule, PlaneRule};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::view::ViewType;
use ferro_core::{AnyCommand, Point3, Vec3};
use serde_json::{json, Value};

type Built = Result<Option<Vec<AnyCommand>>, String>;

macro_rules! method {
    ($key:literal, $label:literal, $n:expr, [$($prompt:literal),+], $build:path) => {
        DrawingMethod {
            key: $key,
            label: $label,
            picks: PickRule::Fixed($n),
            plane: &[PlaneRule::Inferred],
            prompts: &[$($prompt),+],
            build: $build,
        }
    };
}

/// Text note methods, Tab order (ADR 0016 §9).
pub static TEXT_NOTE: [DrawingMethod; 4] = [
    method!("text_note.click", "Click and type", 1,
        ["Click where the text goes.", "Type the text: Enter is a new line; Ctrl+Enter, ✓ or a click outside places it; Esc cancels."],
        click),
    method!("text_note.box", "Box: wrapped text", 2,
        ["Click one corner of the text box.", "Click the opposite corner: the text wraps at the box width.", "Type the text: Enter is a new line; Ctrl+Enter, ✓ or a click outside places it; Esc cancels."],
        boxed),
    method!("text_note.leader", "With a leader", 2,
        ["Click the point the leader points at.", "Click where the text goes.", "Type the text: Enter is a new line; Ctrl+Enter, ✓ or a click outside places it; Esc cancels."],
        leader),
    method!("text_note.face", "On a face", 1,
        ["Click a face: the text lies on it (type h= first for its height).", "Type the text: Enter is a new line; Ctrl+Enter, ✓ or a click outside places it; Esc cancels."],
        on_face),
];

/// The note's text, once typed.
fn content<'a>(i: &'a MethodInput) -> Option<&'a str> {
    i.fields.text.as_deref().filter(|t| !t.trim().is_empty())
}

/// Scope and facing of a note placed in the active view: view text facing
/// the screen in a 3D view, lying in the view plane in plan and section
/// views; model text facing the screen without a saved view.
pub(super) fn scope_facing(i: &MethodInput) -> (Value, Value) {
    let Some(view) = i.view.and_then(|v| i.doc.get(v).map(|e| (v, e))) else {
        return (json!("model"), json!({"kind": "camera"}));
    };
    let (id, el) = view;
    let facing = el
        .as_view()
        .filter(|v| !matches!(v.view_type, ViewType::View3D { .. }))
        .and_then(|v| {
            let c = &v.camera;
            let look = (c.target - c.eye).normalize()?;
            let right = look.as_vec().cross(c.up.as_vec());
            let up = right.cross(look.as_vec());
            (right.length() > VERTEX_TOL)
                .then(|| json!({"kind": "plane", "x_dir": right, "up": up}))
        })
        .unwrap_or(json!({"kind": "camera"}));
    (json!({ "view": id }), facing)
}

fn note(i: &MethodInput, mut args: Value) -> Built {
    let Some(text) = content(i) else {
        return Ok(None);
    };
    args["content"] = json!(text);
    if i.fields.format != Default::default() {
        args["format"] = json!(i.fields.format);
    }
    AnyCommand::from_tool("create_text_note", &args).map(|c| Some(vec![c]))
}

fn click(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let (scope, facing) = scope_facing(i);
    note(i, json!({"scope": scope, "facing": facing, "origin": p}))
}

/// The box's top-left corner and width (mm): along the view plane's axes
/// when the text lies in it, else the higher corner and the plan width.
fn box_frame(facing: &Value, a: Point3, b: Point3) -> (Point3, f64) {
    let axis = |k: &str| -> Option<Vec3> { serde_json::from_value(facing[k].clone()).ok() };
    if let (Some(x), Some(up)) = (axis("x_dir"), axis("up")) {
        let (x, up) = (x.normalize(), up.normalize());
        if let (Some(x), Some(up)) = (x, up) {
            let d = b - a;
            let (dx, dy) = (d.dot(x.as_vec()), d.dot(up.as_vec()));
            let origin = a + x.as_vec() * dx.min(0.0) + up.as_vec() * dy.max(0.0);
            return (origin, dx.abs());
        }
    }
    let d = b - a;
    let origin = if b.z > a.z { b } else { a };
    (origin, Vec3::new(d.x, d.y, 0.0).length())
}

fn boxed(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let (scope, facing) = scope_facing(i);
    let (origin, width) = box_frame(&facing, a, b);
    if width <= VERTEX_TOL {
        return Err("The box has no width.".into());
    }
    note(
        i,
        json!({"scope": scope, "facing": facing, "origin": origin, "width": width}),
    )
}

fn leader(i: &MethodInput) -> Built {
    let [end, at] = i.points()[..] else {
        return Ok(None);
    };
    if end.distance_to(at) <= VERTEX_TOL {
        return Err("The text is on the leader's end.".into());
    }
    let (scope, facing) = scope_facing(i);
    note(
        i,
        json!({"scope": scope, "facing": facing, "origin": at, "leaders": [{"end": end}]}),
    )
}

fn on_face(i: &MethodInput) -> Built {
    let [p] = i.picks[..] else {
        return Ok(None);
    };
    let Some(n) = p.normal else {
        return Err("Click a face: the text lies on it.".into());
    };
    let n = n.as_vec();
    // Baseline level on the face; on a horizontal face along +X.
    let x = Vec3::new(0.0, 0.0, 1.0)
        .cross(n)
        .normalize()
        .map(|u| u.as_vec())
        .unwrap_or(Vec3::new(1.0, 0.0, 0.0));
    let up = n.cross(x);
    let mut args = json!({
        "scope": "model",
        "facing": {"kind": "plane", "x_dir": x, "up": up},
        "origin": p.point,
    });
    if let Some(h) = i.fields.length("h") {
        args["height"] = json!(h);
    }
    note(i, args)
}

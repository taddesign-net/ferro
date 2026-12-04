//! Tag tool (Revit Tag by Category, ADR 0016 §6): one tag on a clicked
//! element, without or with a leader.

use super::method::{DrawingMethod, MethodInput, PickRule, PlaneRule};
use super::text_note::scope_facing;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::{AnyCommand, ElementId};
use serde_json::json;

type Built = Result<Option<Vec<AnyCommand>>, String>;

/// Tag methods, Tab order: leader off, leader on (Revit's Leader box).
pub static ANNOTATION_TAG: [DrawingMethod; 2] = [
    DrawingMethod {
        key: "annotation_tag.click",
        label: "Click an element",
        picks: PickRule::Fixed(1),
        plane: &[PlaneRule::Inferred],
        prompts: &["Click an element: its tag goes where you click."],
        build: click,
    },
    DrawingMethod {
        key: "annotation_tag.leader",
        label: "With a leader",
        picks: PickRule::Fixed(2),
        plane: &[PlaneRule::Inferred],
        prompts: &[
            "Click an element: the leader points there.",
            "Click where the tag goes.",
        ],
        build: leader,
    },
];

/// The element under the first pick, when there is one to tag.
fn tagged(i: &MethodInput) -> Result<ElementId, String> {
    i.picks
        .first()
        .and_then(|p| p.element)
        .filter(|id| i.doc.get(*id).is_some())
        .ok_or_else(|| "Click an element to tag.".to_string())
}

fn click(i: &MethodInput) -> Built {
    let [p] = i.picks[..] else {
        return Ok(None);
    };
    let id = tagged(i)?;
    let (scope, facing) = scope_facing(i);
    let args = json!({"tagged": id, "scope": scope, "facing": facing, "head": p.point});
    AnyCommand::from_tool("create_annotation_tag", &args).map(|c| Some(vec![c]))
}

fn leader(i: &MethodInput) -> Built {
    let id = tagged(i)?;
    let [end, head] = i.picks[..] else {
        return Ok(None);
    };
    if end.point.distance_to(head.point) <= VERTEX_TOL {
        return Err("The tag is on the leader's end.".into());
    }
    let (scope, facing) = scope_facing(i);
    let args = json!({
        "tagged": id, "scope": scope, "facing": facing,
        "head": head.point, "leader": true, "end": end.point,
    });
    AnyCommand::from_tool("create_annotation_tag", &args).map(|c| Some(vec![c]))
}

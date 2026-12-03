//! Commands of the solid and join tools (two picks).

use super::ToolKind;
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::form_commands::*;
use ferro_core::AnyCommand;

/// The command of a join tool (M5-5.2) on two picks: Join Geometry makes a
/// `join [first, second]` row (the first pick wins, as in Revit); Unjoin
/// deletes the pair's row; Switch Join Order reverses it in place. `Err`
/// is the status-line text when the picks have no join to undo or switch.
pub fn join_command(
    kind: ToolKind,
    first: ElementId,
    second: ElementId,
    doc: &Document,
) -> Result<AnyCommand, String> {
    use ferro_core::model::{join, RelationshipKind};
    use ferro_core::ops::relationship_commands::{
        CreateRelationship, DeleteRelationship, SetRelationship,
    };
    if kind == ToolKind::JoinGeometry {
        return Ok(CreateRelationship {
            kind: RelationshipKind::Join,
            elements: vec![first, second],
            phase: None,
        }
        .into());
    }
    let row = join::join_between(doc, first, second)
        .ok_or_else(|| "These two elements are not joined.".to_string())?;
    let relationship = row.uid.to_string();
    Ok(match kind {
        ToolKind::UnjoinGeometry => DeleteRelationship { relationship }.into(),
        _ => SetRelationship {
            relationship,
            elements: None,
            reverse: true,
        }
        .into(),
    })
}

/// The command of a solid tool: `target` picked first, then `other`.
pub fn solid_command(kind: ToolKind, target: ElementId, other: ElementId) -> AnyCommand {
    use ferro_core::model::RelationshipKind;
    use ferro_core::ops::relationship_commands::CreateRelationship;
    match kind {
        ToolKind::Unite => UniteForms {
            target,
            other,
            keep_other: false,
        }
        .into(),
        ToolKind::Intersect => IntersectForms {
            target,
            other,
            keep_other: false,
        }
        .into(),
        ToolKind::Trim => SubtractForms {
            target,
            cutter: other,
            keep_cutter: true,
        }
        .into(),
        ToolKind::Split => ferro_core::ops::solid_commands::SplitForms { target, other }.into(),
        ToolKind::IntersectFaces => {
            ferro_core::ops::solid_commands::IntersectFaces { target, other }.into()
        }
        ToolKind::CutGeometry => CreateRelationship {
            kind: RelationshipKind::Cut,
            elements: vec![other, target],
            phase: None,
        }
        .into(),
        _ => SubtractForms {
            target,
            cutter: other,
            keep_cutter: false,
        }
        .into(),
    }
}

/// The Outer Shell tool's command: `target` alone, or united with `other`
/// (deleted).
pub fn outer_shell_command(target: ElementId, other: Option<ElementId>) -> AnyCommand {
    ferro_core::ops::solid_commands::OuterShell {
        target,
        other,
        keep_other: false,
    }
    .into()
}

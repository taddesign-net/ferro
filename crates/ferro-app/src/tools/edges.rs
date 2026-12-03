//! The edge pick of Chamfer Edges: click edges of one Form, then type the
//! distance.

use super::{sub, RefMark, SubPick, ToolCtx};
use ferro_core::math::Length;
use ferro_core::model::ElementId;
use ferro_core::ops::solid_commands::ChamferEdges;
use ferro_core::topo::EdgeId;
use ferro_core::AnyCommand;

/// Add `picks` of `element` to the pick, or drop them when all are already
/// picked; another Form starts a new pick. An empty pick becomes `None`.
pub fn toggle(pick: &mut Option<(ElementId, Vec<EdgeId>)>, element: ElementId, picks: &[EdgeId]) {
    if picks.is_empty() {
        return;
    }
    let (e, edges) = pick.get_or_insert_with(|| (element, Vec::new()));
    if *e != element {
        *e = element;
        edges.clear();
    }
    if picks.iter().all(|p| edges.contains(p)) {
        edges.retain(|x| !picks.contains(x));
    } else {
        for p in picks {
            if !edges.contains(p) {
                edges.push(*p);
            }
        }
    }
    if edges.is_empty() {
        *pick = None;
    }
}

/// The picked edges under a click on `element`: a whole curve for one of
/// its facets.
pub fn expanded(ctx: &ToolCtx, element: ElementId, picks: &[SubPick]) -> Vec<EdgeId> {
    sub::expand(ctx.doc, element, picks)
        .into_iter()
        .filter_map(|p| match p {
            SubPick::Edge(x) => Some(x),
            _ => None,
        })
        .collect()
}

/// The `chamfer_edges` command for the pick, `distance` in mm.
pub fn chamfer(element: ElementId, edges: Vec<EdgeId>, distance: f64) -> AnyCommand {
    ChamferEdges {
        element,
        edges,
        distance: Length::from_mm(distance),
    }
    .into()
}

/// Picked edges (`true`) and the edge under the cursor (`false`).
pub fn marks(ctx: &ToolCtx, pick: Option<&(ElementId, Vec<EdgeId>)>) -> Vec<(RefMark, bool)> {
    let mut v = Vec::new();
    if let Some((e, edges)) = pick {
        for x in edges {
            v.extend(sub::mark(ctx.doc, *e, SubPick::Edge(*x)).map(|m| (m, true)));
        }
    }
    if let Some(s) = ctx.snap {
        if let Some(e) = s.element {
            if let Some(p @ SubPick::Edge(_)) = super::pick_sub(ctx.doc, e, &s) {
                for m in sub::marks(ctx.doc, e, p) {
                    v.push((m, false));
                }
            }
        }
    }
    v
}

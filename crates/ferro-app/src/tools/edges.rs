//! The part picks of Chamfer Edges and Fillet Edges (edges), Thicken
//! Faces (faces) and Follow Me (a face, then path edges or a model curve).

use super::{sub, RefMark, SubPick, ToolCtx, ToolKind};
use ferro_core::geom::Surface;
use ferro_core::math::Length;
use ferro_core::model::{ElementBody, ElementId};
use ferro_core::ops::solid_commands::{
    ChamferEdges, FilletEdges, FollowMe, FollowPath, ThickenFaces,
};
use ferro_core::topo::{EdgeId, FaceId};
use ferro_core::AnyCommand;

/// Add `picks` of `element` to a part pick (another Form restarts it), or drop them if all are picked.
pub fn toggle<T: Copy + PartialEq>(
    pick: &mut Option<(ElementId, Vec<T>)>,
    element: ElementId,
    picks: &[T],
) {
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

/// The edges a click on `element` picks: a whole curve for one of its facets.
pub fn expanded(ctx: &ToolCtx, element: ElementId, picks: &[SubPick]) -> Vec<EdgeId> {
    sub::expand(ctx.doc, element, picks)
        .into_iter()
        .filter_map(|p| match p {
            SubPick::Edge(x) => Some(x),
            _ => None,
        })
        .collect()
}

/// The `fillet_edges` (Fillet Edges) or `chamfer_edges` command for the pick, `value` in mm.
pub fn command(kind: ToolKind, element: ElementId, edges: Vec<EdgeId>, value: f64) -> AnyCommand {
    let v = Length::from_mm(value);
    if kind == ToolKind::FilletEdges {
        FilletEdges {
            element,
            edges,
            radius: v,
        }
        .into()
    } else {
        ChamferEdges {
            element,
            edges,
            distance: v,
            second_distance: None,
        }
        .into()
    }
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

/// The `thicken_faces` command for the face pick, `distance` in mm (+ outward).
pub fn thicken(element: ElementId, faces: Vec<FaceId>, distance: f64) -> AnyCommand {
    ThickenFaces {
        element,
        faces,
        distance: Length::from_mm(distance),
    }
    .into()
}

/// Picked faces (`true`) and the face under the cursor (`false`).
pub fn face_marks(ctx: &ToolCtx, pick: Option<&(ElementId, Vec<FaceId>)>) -> Vec<(RefMark, bool)> {
    let mut v: Vec<(RefMark, bool)> = pick
        .into_iter()
        .flat_map(|(e, faces)| faces.iter().map(move |f| (RefMark::Face(*e, *f), true)))
        .collect();
    if let Some((e, f)) = ctx.snap.and_then(|s| Some((s.element?, s.face?))) {
        if !v.iter().any(|(m, _)| *m == RefMark::Face(e, f)) {
            v.push((RefMark::Face(e, f), false));
        }
    }
    v
}

/// Whether face `f` of Form `element` is flat (a Follow Me profile).
pub fn is_flat(ctx: &ToolCtx, element: ElementId, f: FaceId) -> bool {
    ctx.doc
        .get(element)
        .and_then(|x| x.geometry())
        .and_then(|b| b.face(f).ok())
        .is_some_and(|face| matches!(face.surface, Surface::Plane(_)))
}

/// Whether `element` is a model curve (a Follow Me path).
pub fn is_model_curve(ctx: &ToolCtx, element: ElementId) -> bool {
    ctx.doc
        .get(element)
        .is_some_and(|x| matches!(x.body, ElementBody::ModelCurve(_)))
}

/// The `follow_me` command sweeping `face` of `element` along `path`.
pub fn follow_me(element: ElementId, face: FaceId, path: FollowPath) -> AnyCommand {
    FollowMe {
        element,
        face,
        path,
    }
    .into()
}

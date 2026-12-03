//! Set Work Plane (ADR 0037 §5): pick a level, a reference plane, a planar
//! face or three points; a matching work plane is reused, else created.
//! Rule 3 of ADR 0012 reads the result through [`active`].

use super::method::{DrawingMethod, MethodInput, PickRule, PlaneRule};
use ferro_core::geom::Plane;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::work_plane::WorkPlaneHost;
use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::ops::work_plane_commands::WorkPlaneHostArgs;
use ferro_core::AnyCommand;
use ferro_snap::level_infer;
use serde_json::json;

type Built = Result<Option<Vec<AnyCommand>>, String>;

macro_rules! method {
    ($key:literal, $label:literal, $n:expr, [$($prompt:literal),+], $build:expr) => {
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

/// Set Work Plane methods, Tab order (ADR 0037 §5).
pub static WORK_PLANE: [DrawingMethod; 4] =
    [
        method!("work_plane.level", "Level", 1,
        ["Click at a level's height: the level at or below the click becomes the work plane."],
        |i| set(i, level(i)?)),
        method!(
            "work_plane.reference_plane",
            "Reference plane",
            1,
            ["Click a reference plane."],
            |i| set(i, reference_plane(i)?)
        ),
        method!(
            "work_plane.face",
            "Face",
            1,
            ["Click a planar face."],
            |i| set(i, face(i)?)
        ),
        method!(
            "work_plane.points",
            "3 points",
            3,
            [
                "Click the first point (the plane's origin).",
                "Click the second point (its x direction).",
                "Click a third point off that line."
            ],
            |i| set(i, points(i)?)
        ),
    ];

/// The host the picks of method `key` give, once they are complete.
pub(super) fn host(key: &str, i: &MethodInput) -> Option<WorkPlaneHostArgs> {
    match key {
        "work_plane.level" => level(i).ok(),
        "work_plane.reference_plane" => reference_plane(i).ok(),
        "work_plane.face" => face(i).ok(),
        "work_plane.points" => points(i).ok(),
        _ => None,
    }
}

fn level(i: &MethodInput) -> Result<WorkPlaneHostArgs, String> {
    let [p] = i.picks[..] else {
        return Err(String::new());
    };
    level_infer::base(&i.levels(), p.point.z)
        .map(|b| b.level)
        .or(i.level.map(|l| l.0))
        .map(WorkPlaneHostArgs::Level)
        .ok_or_else(|| "The model has no level.".into())
}

fn reference_plane(i: &MethodInput) -> Result<WorkPlaneHostArgs, String> {
    i.picks
        .first()
        .and_then(|p| p.element)
        .filter(|id| {
            i.doc
                .get(*id)
                .is_some_and(|e| matches!(e.body, ElementBody::ReferencePlane(_)))
        })
        .map(WorkPlaneHostArgs::ReferencePlane)
        .ok_or_else(|| "Click a reference plane.".into())
}

fn face(i: &MethodInput) -> Result<WorkPlaneHostArgs, String> {
    match i.picks.first() {
        Some(p) if p.normal.is_some() => match (p.element, p.face) {
            (Some(element), Some(face)) => Ok(WorkPlaneHostArgs::Face { element, face }),
            _ => Err("Click a face of an element.".into()),
        },
        _ => Err("Click a planar face.".into()),
    }
}

fn points(i: &MethodInput) -> Result<WorkPlaneHostArgs, String> {
    let [a, b, c] = i.points()[..] else {
        return Err(String::new());
    };
    Plane::from_three_points(a, b, c)
        .map(|_| WorkPlaneHostArgs::Points([a, b, c]))
        .map_err(|_| "The three points are on one line (ferro.work_plane.degenerate).".into())
}

/// The command that makes `host` the active view's work plane: `set_view`
/// to a matching work plane, else `create_work_plane`. Without a saved
/// view a match needs no command (the tool keeps the host).
fn set(i: &MethodInput, host: WorkPlaneHostArgs) -> Built {
    let view = i
        .view
        .and_then(|v| Some((v, i.doc.get(v)?.as_view()?.work_plane)));
    let found = matching(i.doc, &host);
    let args = match (view, found) {
        (Some((_, current)), Some(id)) if current == Some(id) => {
            return Err("That is this view's work plane already.".into())
        }
        (Some((v, _)), Some(id)) => ("set_view", json!({"view": v, "work_plane": id})),
        (Some((v, _)), None) => ("create_work_plane", json!({"host": host, "view": v})),
        (None, Some(_)) => return Ok(Some(Vec::new())),
        (None, None) => ("create_work_plane", json!({"host": host})),
    };
    AnyCommand::from_tool(args.0, &args.1).map(|c| Some(vec![c]))
}

/// The first work plane without an offset that `host` would make: the
/// same level, reference plane or face; for three points a free plane
/// through them.
pub(super) fn matching(doc: &Document, host: &WorkPlaneHostArgs) -> Option<ElementId> {
    let through = match host {
        WorkPlaneHostArgs::Points([a, b, c]) => Plane::from_three_points(*a, *b, *c).ok(),
        _ => None,
    };
    doc.elements().find_map(|e| {
        let ElementBody::WorkPlane(w) = &e.body else {
            return None;
        };
        if w.offset.mm().abs() > VERTEX_TOL {
            return None;
        }
        let same = match (host, &w.host) {
            (WorkPlaneHostArgs::Level(a), WorkPlaneHost::Level(b)) => a == b,
            (WorkPlaneHostArgs::ReferencePlane(a), WorkPlaneHost::ReferencePlane(b)) => a == b,
            (WorkPlaneHostArgs::Face { element, face }, WorkPlaneHost::Face(r)) => {
                r.element == *element && r.face == *face
            }
            (WorkPlaneHostArgs::Points(_), WorkPlaneHost::Free(_)) => {
                through.is_some_and(|p| same_plane(&p, &w.plane))
            }
            _ => false,
        };
        same.then_some(e.id)
    })
}

/// Two planes are the same within tolerance: parallel normals (either
/// way) and one's origin on the other.
fn same_plane(a: &Plane, b: &Plane) -> bool {
    a.normal().as_vec().dot(b.normal().as_vec()).abs() >= 1.0 - 1e-9
        && a.signed_distance_to(b.origin()).abs() <= VERTEX_TOL
}

/// The work plane rule 3 draws on: the saved view's `work_plane`, else
/// (the unsaved default view) the work plane matching `unsaved`.
pub fn active(
    doc: &Document,
    view: Option<ElementId>,
    unsaved: Option<&WorkPlaneHostArgs>,
) -> Option<(ElementId, Plane)> {
    let id = match view.and_then(|v| doc.get(v)?.as_view()) {
        Some(v) => v.work_plane?,
        None => matching(doc, unsaved?)?,
    };
    match &doc.get(id)?.body {
        ElementBody::WorkPlane(w) => Some((id, w.plane)),
        _ => None,
    }
}

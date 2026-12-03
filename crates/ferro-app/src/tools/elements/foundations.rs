//! Foundation drawing methods (ADR 0015 §5): isolated footings by a click
//! or at grid intersections, wall foundations by picking walls, foundation
//! slabs by a sketch or by clicking inside walls; each builds
//! `create_foundation`.

use super::*;
use ferro_core::model::FoundationKind;
use ferro_core::ops::foundation_commands::CreateFoundation;

/// Foundation methods in Tab order.
pub static FOUNDATION: [DrawingMethod; 5] = [
    method!(
        "foundation.isolated",
        "Isolated: point",
        PickRule::Fixed(1),
        [I],
        ["Click the footing's centre: its top is at the point (under a column base, say)."],
        isolated_point
    ),
    method!(
        "foundation.isolated_at_grids",
        "Isolated: at grids",
        PickRule::Fixed(2),
        [W],
        [
            "Click a corner of a window over the grids.",
            "Click the opposite corner: a footing at each grid intersection inside."
        ],
        isolated_at_grids
    ),
    method!(
        "foundation.wall",
        "Wall: pick walls",
        PickRule::Elements(PickTarget::Faces),
        [I],
        ["Click walls (click again to drop one), then finish: a foundation under each."],
        wall_pick
    ),
    method!(
        "foundation.slab_sketch",
        "Slab: sketch",
        REGION,
        [W],
        [
            "Click the first corner on the active level.",
            "Click the next corner; finish closes the outline."
        ],
        slab_sketch
    ),
    method!(
        "foundation.slab_pick_walls",
        "Slab: pick walls",
        PickRule::Fixed(1),
        [W],
        ["Click inside an area bounded by walls."],
        slab_pick_walls
    ),
];

fn create(kind: FoundationKind) -> CreateFoundation {
    CreateFoundation {
        kind: Some(kind),
        foundation_type: None,
        location: None,
        rotation: Angle::default(),
        wall: None,
        outline: Vec::new(),
        holes: Vec::new(),
        level: None,
        offset: Length::default(),
        name: None,
    }
}

/// An isolated footing whose top is at `p` (level and offset by §8).
fn isolated_at(i: &MethodInput, p: Point3) -> AnyCommand {
    let (level, offset) = base_of(i, p.z);
    CreateFoundation {
        location: Some(Point3::new(p.x, p.y, 0.0)),
        level,
        offset: Length::from_mm(offset),
        ..create(FoundationKind::Isolated)
    }
    .into()
}

fn isolated_point(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    one(isolated_at(i, p))
}

fn isolated_at_grids(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    let cmds: Vec<AnyCommand> = grid_intersections(i.doc)
        .into_iter()
        .filter(|p| p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1)
        .map(|p| isolated_at(i, Point3::new(p.x, p.y, a.z)))
        .collect();
    if cmds.is_empty() {
        return Err("No grid intersections inside the window.".into());
    }
    Ok(Some(cmds))
}

/// Whether wall `w` already has a foundation.
fn has_foundation(doc: &Document, w: ElementId) -> bool {
    doc.elements()
        .any(|e| e.host_id == Some(w) && matches!(e.body, ElementBody::Foundation(_)))
}

fn wall_pick(i: &MethodInput) -> Built {
    let mut walls: Vec<ElementId> = Vec::new();
    for p in i.picks {
        let w = p
            .element
            .filter(|e| i.doc.get(*e).is_some_and(|x| x.as_wall().is_some()))
            .ok_or("Pick walls only.")?;
        if !walls.contains(&w) {
            walls.push(w);
        }
    }
    if walls.is_empty() {
        return Ok(None);
    }
    let fresh: Vec<AnyCommand> = walls
        .into_iter()
        .filter(|w| !has_foundation(i.doc, *w))
        .map(|w| {
            CreateFoundation {
                wall: Some(w),
                ..create(FoundationKind::Wall)
            }
            .into()
        })
        .collect();
    if fresh.is_empty() {
        return Err("These walls already have a foundation.".into());
    }
    Ok(Some(fresh))
}

/// A foundation slab with `outer` and `holes` (plan) whose top is at `z`.
fn slab(i: &MethodInput, outer: Vec<Point2>, holes: Vec<Vec<Point2>>, z: f64) -> Built {
    check_outline(&outer)?;
    let (level, base) = work_level(i);
    let at = |p: &Point2| Point3::new(p.x, p.y, 0.0);
    one(CreateFoundation {
        outline: outer.iter().map(at).collect(),
        holes: holes.iter().map(|h| h.iter().map(at).collect()).collect(),
        level,
        offset: Length::from_mm(z - base),
        ..create(FoundationKind::Slab)
    })
}

fn slab_sketch(i: &MethodInput) -> Built {
    let pts = open_loop(i.points());
    if pts.len() < 3 {
        return Ok(None);
    }
    let z = i.level.map(|l| l.1).unwrap_or(0.0);
    slab(i, pts.iter().map(|p| plan(*p)).collect(), Vec::new(), z)
}

fn slab_pick_walls(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let ((outer, holes), _) = walls_area(i.doc, p, true)?;
    slab(i, outer, holes, p.z)
}

//! The drawing methods of the BIM element tools (ADR 0012 §9-§11), in Tab
//! order, and the `build` functions that turn 3D picks into each
//! element's existing `create_*` command, with level inference (§8).

use super::method::{levels, DrawingMethod, MethodInput, Pick, PickRule, PickTarget, PlaneRule};
use super::{offset_polyline, ToolCtx, ToolEvent, ToolKind, ToolState};
use ferro_core::algo::bounded_area;
use ferro_core::geom::{Curve, Line, Plane};
use ferro_core::math::tol::{SHORT_CURVE_TOL, VERTEX_TOL};
use ferro_core::model::bim::OpeningKind;
use ferro_core::model::{generate, Category, Document, ElementBody, ElementId, Slope};
use ferro_core::ops::bim_commands::{CreateFloor, CreateOpening, CreateWall, CreateWalls};
use ferro_core::ops::ceiling_commands::{CreateCeiling, DEFAULT_CEILING_OFFSET};
use ferro_core::ops::commands::CreateLevel;
use ferro_core::ops::datum_commands::{CreateGrid, CreateReferencePlane};
use ferro_core::ops::railing_commands::CreateRailing;
use ferro_core::ops::roof_commands::CreateRoof;
use ferro_core::ops::room_commands::{CreateRoom, CreateRoomSeparationLines};
use ferro_core::ops::stair_commands::{CreateStair, RunInput};
use ferro_core::ops::structure_commands::{CreateBeam, CreateColumn};
use ferro_core::{Angle, AnyCommand, Length, Point2, Point3, Vec3};
use ferro_snap::level_infer::{self, LevelRef, Top};
use ferro_snap::vcb::VcbValue;
use serde_json::json;

use PlaneRule::{Horizontal as H, Inferred as I, Vertical as V, WorkPlane as W};

type Built = Result<Option<Vec<AnyCommand>>, String>;

fn one(c: impl Into<AnyCommand>) -> Built {
    Ok(Some(vec![c.into()]))
}

macro_rules! method {
    ($key:literal, $label:literal, $picks:expr, [$($plane:expr),+], [$($prompt:literal),+], $build:path) => {
        DrawingMethod {
            key: $key,
            label: $label,
            picks: $picks,
            plane: &[$($plane),+],
            prompts: &[$($prompt),+],
            build: $build,
        }
    };
}

const CHAIN: PickRule = PickRule::Chain {
    min: 2,
    region: false,
};
const REGION: PickRule = PickRule::Chain {
    min: 3,
    region: true,
};

/// Wall methods (ADR 0012 §9).
pub static WALL: [DrawingMethod; 9] = [
    method!("wall.chain", "Line / chain", CHAIN, [H],
        ["Click the start (Ground = the active level).", "Click the next corner, type a length, or finish (✓, double-click, Enter). Click the first point to close."],
        wall_chain),
    method!("wall.rectangle", "Rectangle", PickRule::Fixed(2), [H],
        ["Click the first corner.", "Click the opposite corner or type width,depth."],
        wall_rectangle),
    method!("wall.pick_lines", "Pick lines", PickRule::Elements(PickTarget::Edges), [I],
        ["Click horizontal edges (click again to drop one), then finish."],
        wall_pick_lines),
    method!("wall.pick_faces", "Pick faces", PickRule::Elements(PickTarget::Faces), [I],
        ["Click vertical faces (click again to drop one), then finish."],
        wall_pick_faces),
    method!("wall.two_points", "2 points", PickRule::Fixed(2), [I],
        ["Click the start in 3D.", "Click the end at the same height (h= sets the height)."],
        wall_two_points),
    method!("wall.length_height", "3 points: length, then height", PickRule::Fixed(3), [H, H, V],
        ["Click the base start.", "Click the base end (or type length,height).", "Click the height (a level snaps the top to it)."],
        wall_length_height),
    method!("wall.height_length", "3 points: height, then length", PickRule::Fixed(3), [H, V, H],
        ["Click the base start.", "Click the height above it.", "Click the end of the wall."],
        wall_height_length),
    method!("wall.diagonal", "2 diagonal points", PickRule::Fixed(2), [H, V],
        ["Click a bottom corner.", "Click the opposite top corner."],
        wall_diagonal),
    method!("wall.vertical_sketch", "Vertical free sketch", REGION, [V],
        ["Sketch the wall outline on a vertical plane."],
        wall_vertical_sketch),
];

/// Floor methods (ADR 0012 §10).
pub static FLOOR: [DrawingMethod; 6] = [
    method!("floor.points", "Point to point 3D", REGION, [H],
        ["Click the first corner (it sets the height).", "Click the next corner; finish (✓, double-click, Enter) closes the outline. Three points off a line fix the plane."],
        floor_points),
    method!("floor.sketch", "Sketch", REGION, [W],
        ["Click the first corner on the active level.", "Click the next corner; finish closes the outline."],
        floor_sketch),
    method!("floor.pick_walls", "Pick walls", PickRule::Fixed(1), [W],
        ["Click inside an area bounded by walls."],
        floor_pick_walls),
    method!("floor.rectangle", "Rectangle", PickRule::Fixed(2), [H],
        ["Click the first corner.", "Click the opposite corner or type width,depth."],
        floor_rectangle),
    method!("floor.pick_face", "Pick face", PickRule::Elements(PickTarget::Faces), [I],
        ["Click horizontal faces, then finish."],
        floor_pick_face),
    method!("floor.pick_edges", "Pick edges", PickRule::Elements(PickTarget::Edges), [I],
        ["Click edges that close a loop, then finish."],
        floor_pick_edges),
];

/// Level methods.
pub static LEVEL: [DrawingMethod; 2] = [
    method!("level.point", "Click a height", PickRule::Fixed(1), [I],
        ["Click a point: the level is at its height. Or type 3000 *4 for 4 levels 3000 apart above the top level."],
        level_point),
    method!("level.pick_face", "Pick face", PickRule::Elements(PickTarget::Faces), [I],
        ["Click horizontal faces, then finish: one level at each height."],
        level_pick_face),
];

/// Column methods.
pub static COLUMN: [DrawingMethod; 5] =
    [
        method!("column.point", "Point", PickRule::Fixed(1), [I],
        ["Click the base: base level from its height, top at the next level (h= for a height)."],
        column_point),
        method!(
            "column.at_grids",
            "At grids",
            PickRule::Fixed(2),
            [W],
            [
                "Click a corner of a window over the grids.",
                "Click the opposite corner: a column at each grid intersection inside."
            ],
            column_at_grids
        ),
        method!(
            "column.slanted",
            "Slanted (2 points 3D)",
            PickRule::Fixed(2),
            [I, I],
            ["Click the base in 3D.", "Click the top in 3D."],
            column_slanted
        ),
        method!(
            "column.structural",
            "Structural: point",
            PickRule::Fixed(1),
            [I],
            ["Click the base of the structural column: top at the next level (h= for a height)."],
            column_structural
        ),
        method!(
            "column.structural_at_grids",
            "Structural: at grids",
            PickRule::Fixed(2),
            [W],
            [
                "Click a corner of a window over the grids.",
                "Click the opposite corner: a structural column at each grid intersection inside."
            ],
            column_structural_at_grids
        ),
    ];

/// Beam methods.
pub static BEAM: [DrawingMethod; 3] = [
    method!(
        "beam.level",
        "On the level",
        PickRule::Fixed(2),
        [W],
        ["Click the start on the active level.", "Click the end."],
        beam_level
    ),
    method!(
        "beam.points_3d",
        "2 points 3D",
        PickRule::Fixed(2),
        [I],
        [
            "Click the start in 3D.",
            "Click the end in 3D (sloped beams allowed)."
        ],
        beam_3d
    ),
    method!(
        "beam.chain",
        "Chain 3D",
        CHAIN,
        [I],
        [
            "Click the start in 3D.",
            "Click the next point; finish ends the chain."
        ],
        beam_chain
    ),
];

/// Grid methods.
pub static GRID: [DrawingMethod; 2] = [
    method!(
        "grid.line",
        "Line",
        PickRule::Fixed(2),
        [W],
        ["Click the start of the grid line.", "Click its end."],
        grid_line
    ),
    method!(
        "grid.multi",
        "Multi-segment",
        CHAIN,
        [W],
        [
            "Click the start.",
            "Click the next point; finish ends the grid."
        ],
        grid_multi
    ),
];

/// Reference plane methods.
pub static REFERENCE_PLANE: [DrawingMethod; 2] = [
    method!(
        "reference_plane.two_points",
        "2 points (vertical)",
        PickRule::Fixed(2),
        [W],
        [
            "Click the start of the plane's line.",
            "Click its end: a vertical plane through them."
        ],
        reference_plane_two
    ),
    method!(
        "reference_plane.three_points",
        "3 points 3D",
        PickRule::Fixed(3),
        [I],
        [
            "Click the first point.",
            "Click the second point (the plane's x direction).",
            "Click a third point off their line."
        ],
        reference_plane_three
    ),
];

/// Roof methods.
pub static ROOF: [DrawingMethod; 4] = [
    method!(
        "roof.pick_walls",
        "Footprint: pick walls",
        PickRule::Fixed(1),
        [W],
        ["Click inside the walls (o= overhang, s= slope)."],
        roof_pick_walls
    ),
    method!(
        "roof.sketch",
        "Footprint: sketch 3D",
        REGION,
        [H],
        [
            "Click the first corner (its height is the roof base).",
            "Click the next corner; finish closes the footprint."
        ],
        roof_sketch
    ),
    method!(
        "roof.extrusion",
        "Extrusion: gable",
        PickRule::Fixed(4),
        [I, H, V, H],
        [
            "Click one eave of the gable (its height is the roof base).",
            "Click the other eave.",
            "Click the ridge, in the vertical plane through the eaves.",
            "Click the depth: the profile is swept to there (d= types it)."
        ],
        roof_extrusion_gable
    ),
    method!(
        "roof.extrusion_profile",
        "Extrusion: sketch profile",
        CHAIN,
        [I, V],
        [
            "Click the start of the profile (the lowest point is the roof base).",
            "Click the next point in the vertical plane; finish sweeps it (d= depth, default its width)."
        ],
        roof_extrusion_profile
    ),
];

/// Ceiling methods.
pub static CEILING: [DrawingMethod; 2] = [
    method!(
        "ceiling.room",
        "Automatic (click in a room)",
        PickRule::Fixed(1),
        [W],
        ["Click inside a room bounded by walls (h= height, default 2700)."],
        ceiling_room
    ),
    method!(
        "ceiling.sketch",
        "Sketch 3D",
        REGION,
        [H],
        [
            "Click the first corner (on the level: h= sets the height).",
            "Click the next corner; finish closes the outline."
        ],
        ceiling_sketch
    ),
];

/// Stair methods.
pub static STAIR: [DrawingMethod; 2] = [
    method!(
        "stair.run_3d",
        "Run: bottom, then top (3D)",
        PickRule::Fixed(2),
        [I, I],
        [
            "Click the bottom of the run.",
            "Click the top: the rise comes from the height difference (n= risers)."
        ],
        stair_run_3d
    ),
    method!(
        "stair.run",
        "Run on the level",
        PickRule::Fixed(2),
        [W],
        [
            "Click the start of the run on the active level.",
            "Click its end: the stair climbs to the next level."
        ],
        stair_run_level
    ),
];

/// Railing methods.
pub static RAILING: [DrawingMethod; 2] = [
    method!(
        "railing.path",
        "Sketch path",
        CHAIN,
        [W],
        [
            "Click the start of the path on the active level.",
            "Click the next point; finish ends the path."
        ],
        railing_path
    ),
    method!(
        "railing.points_3d",
        "Path in 3D",
        CHAIN,
        [I],
        [
            "Click the start in 3D.",
            "Click the next point; finish ends the path."
        ],
        railing_3d
    ),
];

/// Room methods.
pub static ROOM: [DrawingMethod; 5] = [
    method!(
        "room.click",
        "Click inside",
        PickRule::Fixed(1),
        [W],
        ["Click inside an enclosed area on the active level."],
        room_click
    ),
    method!(
        "room.point_3d",
        "Click in 3D",
        PickRule::Fixed(1),
        [I],
        ["Click a point: the room's level comes from its height."],
        room_3d
    ),
    method!(
        "room.separator",
        "Separation lines",
        CHAIN,
        [W],
        [
            "Click the start of the room separation line on the active level.",
            "Click the next point; finish ends it. Click the first point to close."
        ],
        room_separator
    ),
    method!(
        "room.separator_rectangle",
        "Separation lines: rectangle",
        PickRule::Fixed(2),
        [W],
        [
            "Click a corner of the rectangle on the active level.",
            "Click the opposite corner."
        ],
        room_separator_rectangle
    ),
    method!(
        "room.separator_3d",
        "Separation lines in 3D",
        CHAIN,
        [I],
        [
            "Click the start in 3D: the level comes from its height.",
            "Click the next point at the same height; finish ends it."
        ],
        room_separator_3d
    ),
];

/// Text note methods.
pub static TEXT_NOTE: [DrawingMethod; 1] = [method!(
    "text_note.click",
    "Click and type",
    PickRule::Fixed(1),
    [I],
    [
        "Click where the text goes.",
        "Type the text and press Enter."
    ],
    text_note_click
)];

/// Door methods.
pub static DOOR: [DrawingMethod; 3] = [
    method!(
        "door.click",
        "Click on a wall",
        PickRule::Fixed(1),
        [I],
        ["Click on a straight wall: a door centred there (w=, h= set the size)."],
        door_click
    ),
    method!(
        "door.two_points",
        "2 points on the wall face",
        PickRule::Fixed(2),
        [I],
        [
            "Click a bottom corner on the wall face.",
            "Click the opposite top corner: width × height."
        ],
        door_two_points
    ),
    method!(
        "door.centred",
        "Centre, then width",
        PickRule::Fixed(2),
        [I],
        [
            "Click the centre on the wall.",
            "Click one side: the width is twice the distance."
        ],
        door_centred
    ),
];

/// Window methods; `*n` places n windows `s=` apart.
pub static WINDOW: [DrawingMethod; 3] = [
    method!(
        "window.click",
        "Click on a wall",
        PickRule::Fixed(1),
        [I],
        ["Click on a straight wall: a window centred there (*3 s=2400 for three)."],
        window_click
    ),
    method!(
        "window.two_points",
        "2 points on the wall face",
        PickRule::Fixed(2),
        [I],
        [
            "Click a bottom corner on the wall face (it sets the sill).",
            "Click the opposite top corner: width × height."
        ],
        window_two_points
    ),
    method!(
        "window.centred",
        "Centre, then width",
        PickRule::Fixed(2),
        [I],
        [
            "Click the centre on the wall.",
            "Click one side: the width is twice the distance."
        ],
        window_centred
    ),
];

/// Dimension methods.
pub static DIMENSION: [DrawingMethod; 2] = [
    method!(
        "dimension.three_points",
        "2 references, then place",
        PickRule::Fixed(3),
        [I],
        [
            "Click the first reference point.",
            "Click the second reference point.",
            "Click where the dimension line goes."
        ],
        dimension_three
    ),
    method!(
        "dimension.two_points",
        "2 references",
        PickRule::Fixed(2),
        [I],
        [
            "Click the first reference point.",
            "Click the second reference point."
        ],
        dimension_two
    ),
];

mod foundations;
pub use foundations::FOUNDATION;

/// The methods of `kind` in Tab order (empty for tools without methods).
pub fn methods_of(kind: ToolKind) -> &'static [DrawingMethod] {
    match kind {
        ToolKind::Wall => &WALL,
        ToolKind::Floor => &FLOOR,
        ToolKind::Level => &LEVEL,
        ToolKind::Column => &COLUMN,
        ToolKind::Foundation => &FOUNDATION,
        ToolKind::Beam => &BEAM,
        ToolKind::Grid => &GRID,
        ToolKind::ReferencePlane => &REFERENCE_PLANE,
        ToolKind::WorkPlane => &super::work_plane::WORK_PLANE,
        ToolKind::Roof => &ROOF,
        ToolKind::Ceiling => &CEILING,
        ToolKind::Stair => &STAIR,
        ToolKind::Railing => &RAILING,
        ToolKind::Room => &ROOM,
        ToolKind::TextNote => &TEXT_NOTE,
        ToolKind::Dimension => &DIMENSION,
        ToolKind::Door => &DOOR,
        ToolKind::Window => &WINDOW,
        ToolKind::FamilyPlace => &super::family_place::FAMILY_PLACE,
        k => super::curves::methods_of(k).unwrap_or_else(|| super::mep::methods_of(k)),
    }
}

// ------------------------------------------------------------ helpers

/// Base level and offset of the lowest z (§8), falling back to the active
/// level when the document has no levels.
fn base_of(i: &MethodInput, z: f64) -> (Option<ElementId>, f64) {
    match level_infer::base(&i.levels(), z) {
        Some(b) => (Some(b.level), b.offset),
        None => (
            i.level.map(|l| l.0),
            z - i.level.map(|l| l.1).unwrap_or(0.0),
        ),
    }
}

/// The level a `WorkPlane` method draws on and that level's elevation, mm:
/// the active level, or with none active ("Ground", z = 0) the level that
/// §8 infers at z = 0, so the element is never left without a level while
/// the document has one.
fn work_level(i: &MethodInput) -> (Option<ElementId>, f64) {
    match i.level {
        Some((id, z)) => (Some(id), z),
        None => {
            let (level, offset) = base_of(i, 0.0);
            (level, -offset)
        }
    }
}

/// Top fields (height, top level, top offset) from a base at `z0` up to
/// `z_top` (§8).
fn top_of(i: &MethodInput, z0: f64, z_top: f64) -> (Option<Length>, Option<ElementId>, Length) {
    let lv = i.levels();
    let Some(base) = level_infer::base(&lv, z0) else {
        return (Some(Length::from_mm(z_top - z0)), None, Length::ZERO);
    };
    match level_infer::top(&lv, &base, z_top) {
        Top::Level { level, offset } => (None, Some(level), Length::from_mm(offset)),
        Top::Height(h) => (Some(Length::from_mm(h)), None, Length::ZERO),
    }
}

/// The z all points share (within `VERTEX_TOL`), if they do.
fn flat_z(pts: &[Point3]) -> Option<f64> {
    let z = pts.first()?.z;
    pts.iter()
        .all(|p| (p.z - z).abs() <= VERTEX_TOL)
        .then_some(z)
}

fn plan(p: Point3) -> Point2 {
    Point2::new(p.x, p.y)
}

fn plan_len(a: Point3, b: Point3) -> f64 {
    plan(a).distance_to(plan(b))
}

/// The outline without a closing point equal to the first.
fn open_loop(mut pts: Vec<Point3>) -> Vec<Point3> {
    if pts.len() > 3 && pts[0].distance_to(pts[pts.len() - 1]) <= VERTEX_TOL {
        pts.pop();
    }
    pts
}

fn signed_area(pts: &[Point2]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|k| {
            let (a, b) = (pts[k], pts[(k + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        * 0.5
}

/// Refuses an outline with fewer than 3 points or no area.
fn check_outline(pts: &[Point2]) -> Result<(), String> {
    if pts.len() < 3 || signed_area(pts).abs() < SHORT_CURVE_TOL * SHORT_CURVE_TOL {
        return Err("The outline has no area: its points lie on one line.".into());
    }
    Ok(())
}

fn wall_height(i: &MethodInput) -> Option<Length> {
    i.fields
        .length("h")
        .or(i.opts.wall_height)
        .map(Length::from_mm)
}

fn rect_corners(a: Point3, b: Point3) -> Result<Vec<Point3>, String> {
    if (b.x - a.x).abs() < SHORT_CURVE_TOL || (b.y - a.y).abs() < SHORT_CURVE_TOL {
        return Err("The rectangle is too thin: move the second corner away.".into());
    }
    let mut pts = vec![
        a,
        Point3::new(b.x, a.y, a.z),
        Point3::new(b.x, b.y, a.z),
        Point3::new(a.x, b.y, a.z),
    ];
    let p2: Vec<Point2> = pts.iter().map(|p| plan(*p)).collect();
    if signed_area(&p2) > 0.0 {
        pts.reverse();
    }
    Ok(pts)
}

/// The edge of an element's geometry through the pick (within 0.5 mm).
pub(super) fn edge_of(doc: &Document, p: &Pick) -> Option<(Point3, Point3)> {
    let body = doc.get(p.element?)?.geometry()?;
    body.edges()
        .find(|(_, a, b)| {
            let ab = *b - *a;
            let t = ((p.point - *a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (*a + ab * t).distance_to(p.point) <= 0.5
        })
        .map(|(_, a, b)| (a, b))
}

/// The picked face: its outer loop, holes and normal.
type FaceLoops = (Vec<Point3>, Vec<Vec<Point3>>, Vec3);

fn face_of(doc: &Document, p: &Pick) -> Option<FaceLoops> {
    let body = doc.get(p.element?)?.geometry()?;
    let f = p.face?;
    let face = body.face(f).ok()?;
    let n = body.face_normal(f).ok()?.as_vec();
    let outer = body.loop_points(face.outer);
    let holes = face.holes.iter().map(|l| body.loop_points(*l)).collect();
    Some((outer, holes, n))
}

/// Wall face lines (both faces, or the location line) cut at `z`, as
/// curves in the horizontal plane at `z`, with the wall tops.
fn wall_lines(doc: &Document, z: f64, faces: bool) -> (Vec<Curve>, f64) {
    let mut curves = Vec::new();
    let mut top = f64::NEG_INFINITY;
    for e in doc.elements() {
        let Some(w) = e.as_wall() else { continue };
        let Ok(lay) = generate::wall_layout(doc, e, w) else {
            continue;
        };
        if lay.z0 > z + 1.0 || lay.z1 <= z + 1.0 {
            continue;
        }
        let Some((s, d, n)) = lay.frame() else {
            continue;
        };
        let len = lay.curve.length();
        let offs: &[f64] = if faces { &[lay.ext, lay.int] } else { &[0.0] };
        for off in offs {
            let a = s + n * *off;
            let b = a + d * len;
            if let Ok(l) = Line::from_points(Point3::new(a.x, a.y, z), Point3::new(b.x, b.y, z)) {
                curves.push(Curve::Line(l));
            }
        }
        top = top.max(lay.z1);
    }
    (curves, top)
}

/// An outline and its holes in plan, mm.
type Outline = (Vec<Point2>, Vec<Vec<Point2>>);

/// The area bounded by walls around `p` (their faces or location lines):
/// outline and holes in plan, and the walls' highest top.
pub fn walls_area(doc: &Document, p: Point3, faces: bool) -> Result<(Outline, f64), String> {
    let (curves, top) = wall_lines(doc, p.z, faces);
    if curves.is_empty() {
        return Err("No walls at this level.".into());
    }
    let plane = Plane::horizontal(p.z);
    let area = bounded_area(&curves, &plane, p)
        .map_err(|e| format!("Cannot trace the walls here ({e:?})."))?
        .ok_or("This point is not inside an area bounded by walls.")?;
    let to2 = |pts: Vec<Point3>| pts.into_iter().map(plan).collect::<Vec<_>>();
    Ok((
        (
            to2(area.outer.polygon()),
            area.holes.into_iter().map(|h| to2(h.polygon())).collect(),
        ),
        top,
    ))
}

/// The next free names "Level n" for `count` new levels.
fn level_names(doc: &Document, count: usize) -> Vec<String> {
    let taken: Vec<String> = doc
        .levels()
        .iter()
        .map(|e| e.name.clone().unwrap_or_default())
        .collect();
    let mut out = Vec::new();
    let mut k = taken.len() + 1;
    while out.len() < count {
        let name = format!("Level {k}");
        if !taken.contains(&name) {
            out.push(name);
        }
        k += 1;
    }
    out
}

fn new_levels(doc: &Document, elevations: &[f64]) -> Built {
    let lv = levels(doc);
    if let Some(z) = elevations
        .iter()
        .find(|z| lv.iter().any(|l| (l.elevation - **z).abs() <= VERTEX_TOL))
    {
        return Err(format!("A level is already at {z:.0} mm."));
    }
    Ok(Some(
        level_names(doc, elevations.len())
            .into_iter()
            .zip(elevations)
            .map(|(name, z)| {
                CreateLevel {
                    name,
                    elevation: Length::from_mm(*z),
                    is_building_storey: true,
                }
                .into()
            })
            .collect(),
    ))
}

// ------------------------------------------------------------ walls

fn walls_cmd(i: &MethodInput, mut pts: Vec<Point3>, closed: bool) -> AnyCommand {
    let o = i.opts;
    let z0 = pts[0].z;
    let (level, base_offset) = base_of(i, z0);
    for p in &mut pts {
        p.z = z0;
    }
    let off = i.fields.length("o").unwrap_or(o.wall_offset);
    if off.abs() > VERTEX_TOL {
        let p2: Vec<Point2> = pts.iter().map(|p| plan(*p)).collect();
        if let Some(moved) = offset_polyline(&p2, closed, off).filter(|m| m.len() == pts.len()) {
            pts = moved.iter().map(|q| Point3::new(q.x, q.y, z0)).collect();
        }
    }
    CreateWalls {
        points: pts,
        closed,
        level,
        wall_type: o.wall_type,
        height: wall_height(i),
        top_level: None,
        top_offset: Length::ZERO,
        base_offset: Length::from_mm(base_offset),
        location_line: o.location_line,
        name: None,
    }
    .into()
}

fn wall_cmd(i: &MethodInput, a: Point3, b: Point3, z0: f64, z_top: Option<f64>) -> Built {
    if plan_len(a, b) < SHORT_CURVE_TOL {
        return Err("The wall is too short.".into());
    }
    let (level, base_offset) = base_of(i, z0);
    let (height, top_level, top_offset) = match z_top {
        Some(zt) if zt - z0 <= VERTEX_TOL => return Err("The wall has no height.".into()),
        Some(zt) => top_of(i, z0, zt),
        None => (wall_height(i), None, Length::ZERO),
    };
    one(CreateWall {
        start: Point3::new(a.x, a.y, z0),
        end: Point3::new(b.x, b.y, z0),
        level,
        wall_type: i.opts.wall_type,
        height,
        top_level,
        top_offset,
        base_offset: Length::from_mm(base_offset),
        location_line: i.opts.location_line,
        name: None,
    })
}

fn same_base(a: Point3, b: Point3) -> Result<(), String> {
    if (a.z - b.z).abs() > VERTEX_TOL {
        return Err("Both base points must be at one height (sloped wall bases need a model change, ADR 0012 §9).".into());
    }
    Ok(())
}

fn wall_chain(i: &MethodInput) -> Built {
    let mut pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    let closed = pts.len() >= 4 && plan_len(pts[0], pts[pts.len() - 1]) <= VERTEX_TOL;
    if closed {
        pts.pop();
    }
    Ok(Some(vec![walls_cmd(i, pts, closed)]))
}

fn wall_rectangle(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    Ok(Some(vec![walls_cmd(i, rect_corners(a, b)?, true)]))
}

fn wall_pick_lines(i: &MethodInput) -> Built {
    let mut out = Vec::new();
    for p in i.picks {
        let (a, b) = edge_of(i.doc, p).ok_or("Pick an edge.")?;
        same_base(a, b).map_err(|_| "Pick horizontal edges only.".to_string())?;
        if let Some(c) = wall_cmd(i, a, b, a.z, None)? {
            out.extend(c);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

fn wall_pick_faces(i: &MethodInput) -> Built {
    let mut out = Vec::new();
    for p in i.picks {
        let (outer, _, n) = face_of(i.doc, p).ok_or("Pick a face.")?;
        if n.z.abs() > 1e-6 {
            return Err("Pick vertical faces only.".into());
        }
        let z0 = outer.iter().map(|q| q.z).fold(f64::INFINITY, f64::min);
        let z1 = outer.iter().map(|q| q.z).fold(f64::NEG_INFINITY, f64::max);
        let d = Vec3::new(-n.y, n.x, 0.0) * -1.0;
        let along = |q: &Point3| (*q - Point3::ORIGIN).dot(d);
        let bottom: Vec<Point3> = outer
            .iter()
            .copied()
            .filter(|q| (q.z - z0).abs() <= VERTEX_TOL)
            .collect();
        let (Some(a), Some(b)) = (
            bottom.iter().min_by(|x, y| along(x).total_cmp(&along(y))),
            bottom.iter().max_by(|x, y| along(x).total_cmp(&along(y))),
        ) else {
            return Err("The face has no bottom edge.".into());
        };
        if let Some(c) = wall_cmd(i, *a, *b, z0, Some(z1))? {
            out.extend(c);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

fn wall_two_points(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    same_base(a, b)?;
    wall_cmd(i, a, b, a.z, None)
}

fn wall_length_height(i: &MethodInput) -> Built {
    match i.points()[..] {
        [a, b] => {
            same_base(a, b)?;
            wall_cmd(i, a, b, a.z, None)
        }
        [a, b, c] => {
            same_base(a, b)?;
            wall_cmd(i, a, b, a.z, Some(c.z))
        }
        _ => Ok(None),
    }
}

fn wall_height_length(i: &MethodInput) -> Built {
    let [a, h, b] = i.points()[..] else {
        return Ok(None);
    };
    wall_cmd(i, a, b, a.z, Some(h.z))
}

fn wall_diagonal(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    if (b.z - a.z).abs() <= VERTEX_TOL {
        return Err("Move the second corner up or down: the two corners give the height.".into());
    }
    let (z0, z1) = (a.z.min(b.z), a.z.max(b.z));
    wall_cmd(i, a, b, z0, Some(z1))
}

fn wall_vertical_sketch(_: &MethodInput) -> Built {
    Err("Vertical free sketch needs the wall profile (ADR 0015 §5, wave C). Use 2 diagonal points or 3 points for now.".into())
}

// ------------------------------------------------------------ floors

fn floor_cmd(
    i: &MethodInput,
    pts: Vec<Point2>,
    holes: Vec<Vec<Point2>>,
    z: f64,
    slope: Option<Slope>,
) -> Built {
    check_outline(&pts)?;
    let (level, offset) = base_of(i, z);
    one(CreateFloor {
        points: pts,
        holes,
        level,
        offset: Length::from_mm(offset + i.opts.floor_offset),
        floor_type: i.opts.floor_type,
        name: None,
        slope,
    })
}

fn floor_points(i: &MethodInput) -> Built {
    let pts = open_loop(i.points());
    if pts.len() < 3 {
        return Ok(None);
    }
    let p2: Vec<Point2> = pts.iter().map(|p| plan(*p)).collect();
    if let Some(z) = flat_z(&pts) {
        return floor_cmd(i, p2, Vec::new(), z, None);
    }
    match Slope::through(&pts, "ferro.floor.slope_edge") {
        Ok(Some((slope, z))) => floor_cmd(i, p2, Vec::new(), z, Some(slope)),
        Ok(None) => floor_cmd(i, p2, Vec::new(), pts[0].z, None),
        Err((code, msg)) => Err(format!("{msg} ({code})")),
    }
}

fn floor_sketch(i: &MethodInput) -> Built {
    let pts = open_loop(i.points());
    if pts.len() < 3 {
        return Ok(None);
    }
    let p2: Vec<Point2> = pts.iter().map(|p| plan(*p)).collect();
    check_outline(&p2)?;
    // The work plane is the active level, or Ground (z = 0) with none.
    let (level, z) = work_level(i);
    let (base_z, slope) = sketch_slope(&pts)?;
    one(CreateFloor {
        points: p2,
        holes: Vec::new(),
        level,
        offset: Length::from_mm(base_z - z + i.opts.floor_offset),
        floor_type: i.opts.floor_type,
        name: None,
        slope,
    })
}

/// The height and slope of a sketch drawn on a work plane: flat at the
/// picks' height, or on a sloped plane the slope from its first level
/// edge (the edge stays at the returned height, mm).
fn sketch_slope(pts: &[Point3]) -> Result<(f64, Option<Slope>), String> {
    let Some(plane) = ferro_snap::draw_plane::planar_plane(pts) else {
        return Ok((pts[0].z, None));
    };
    let nz = plane.normal().as_vec().z.abs();
    if nz > 1.0 - 1e-9 {
        return Ok((pts[0].z, None));
    }
    if nz < ferro_core::model::slab::MAX_SLOPE.cos() {
        return Err("A floor can't lie on a vertical work plane.".into());
    }
    let n = pts.len();
    let edge = (0..n)
        .find(|&k| (pts[k].z - pts[(k + 1) % n].z).abs() <= VERTEX_TOL)
        .ok_or("On a sloped work plane, draw one edge level (along the slope).")?;
    let z0 = pts[edge].z;
    let mid = pts.iter().map(|p| p.z).sum::<f64>() / n as f64;
    let angle = nz.acos() * if mid >= z0 { 1.0 } else { -1.0 };
    Ok((
        z0,
        Some(Slope {
            edge,
            angle: Angle::from_rad(angle),
        }),
    ))
}

fn floor_pick_walls(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let ((outer, holes), _) = walls_area(i.doc, p, true)?;
    floor_cmd(i, outer, holes, p.z, None)
}

fn floor_rectangle(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let pts = rect_corners(a, b)?;
    floor_cmd(
        i,
        pts.iter().map(|p| plan(*p)).collect(),
        Vec::new(),
        a.z,
        None,
    )
}

fn floor_pick_face(i: &MethodInput) -> Built {
    let mut out = Vec::new();
    for p in i.picks {
        let (outer, holes, n) = face_of(i.doc, p).ok_or("Pick a face.")?;
        if n.z.abs() < 1.0 - 1e-6 {
            return Err("Pick horizontal faces only.".into());
        }
        let to2 = |v: &Vec<Point3>| v.iter().map(|q| plan(*q)).collect::<Vec<_>>();
        if let Some(c) = floor_cmd(
            i,
            to2(&outer),
            holes.iter().map(to2).collect(),
            outer[0].z,
            None,
        )? {
            out.extend(c);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// Orders edges into one closed loop (ends within 0.5 mm), if they make one.
fn edge_loop(mut edges: Vec<(Point3, Point3)>) -> Option<Vec<Point3>> {
    let near = |a: Point3, b: Point3| a.distance_to(b) <= 0.5;
    let (a, b) = edges.pop()?;
    let mut pts = vec![a, b];
    while !edges.is_empty() {
        let last = pts[pts.len() - 1];
        let k = edges
            .iter()
            .position(|(p, q)| near(*p, last) || near(*q, last))?;
        let (p, q) = edges.swap_remove(k);
        pts.push(if near(p, last) { q } else { p });
    }
    (pts.len() >= 4 && near(pts[0], pts[pts.len() - 1])).then(|| {
        pts.pop();
        pts
    })
}

fn floor_pick_edges(i: &MethodInput) -> Built {
    let edges: Vec<(Point3, Point3)> = i
        .picks
        .iter()
        .map(|p| edge_of(i.doc, p).ok_or("Pick an edge."))
        .collect::<Result<_, _>>()?;
    let pts = edge_loop(edges).ok_or("The edges do not close a loop yet.")?;
    let z = flat_z(&pts).ok_or("The loop is not horizontal.")?;
    floor_cmd(
        i,
        pts.iter().map(|p| plan(*p)).collect(),
        Vec::new(),
        z,
        None,
    )
}

// ------------------------------------------------------------ levels

fn level_point(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let n = i.fields.array.unwrap_or(1).max(1) as usize;
    let step = i.fields.length("s").unwrap_or(0.0);
    if n > 1 && step.abs() <= VERTEX_TOL {
        return Err("Type the spacing too, e.g. s=3000 *4.".into());
    }
    let zs: Vec<f64> = (0..n).map(|k| p.z + step * k as f64).collect();
    new_levels(i.doc, &zs)
}

fn level_pick_face(i: &MethodInput) -> Built {
    let mut zs: Vec<f64> = Vec::new();
    for p in i.picks {
        let (outer, _, n) = face_of(i.doc, p).ok_or("Pick a face.")?;
        if n.z.abs() < 1.0 - 1e-6 {
            return Err("Pick horizontal faces only.".into());
        }
        let z = outer[0].z;
        if !zs.iter().any(|q| (q - z).abs() <= VERTEX_TOL) {
            zs.push(z);
        }
    }
    if zs.is_empty() {
        return Ok(None);
    }
    zs.sort_by(f64::total_cmp);
    new_levels(i.doc, &zs)
}

/// The Level tool's typed values: `3000 *4` adds 4 levels 3000 apart above
/// the top level. `None` lets the shared grammar handle the text.
pub(super) fn level_typed(
    t: &mut ToolState,
    ctx: &ToolCtx,
    values: &[VcbValue],
) -> Result<Option<ToolEvent>, String> {
    if !t.picks().is_empty() {
        return Ok(None);
    }
    let (step, n) = match values {
        [VcbValue::Length(l)] => (*l, 1),
        [VcbValue::Length(l), VcbValue::Array(n)] | [VcbValue::Array(n), VcbValue::Length(l)] => {
            (*l, *n)
        }
        _ => return Ok(None),
    };
    if step.abs() <= VERTEX_TOL {
        return Err("Type a height difference, e.g. 3000.".into());
    }
    let top = levels(ctx.doc)
        .iter()
        .map(|l| l.elevation)
        .fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))))
        .unwrap_or(0.0);
    let zs: Vec<f64> = (1..=n).map(|k| top + step * k as f64).collect();
    let mut cmds = new_levels(ctx.doc, &zs)?.unwrap_or_default();
    Ok(Some(match cmds.len() {
        0 => ToolEvent::None,
        1 => ToolEvent::Commit(cmds.remove(0)),
        _ => ToolEvent::CommitAll(cmds),
    }))
}

// ------------------------------------------------------------ structure

fn column_at(
    i: &MethodInput,
    p: Point3,
    slant_top: Option<Point3>,
    structural: bool,
) -> Result<AnyCommand, String> {
    let (level, base_offset) = base_of(i, p.z);
    let lv: Vec<LevelRef> = i.levels();
    let (height, top_level, top_offset, category) = match slant_top {
        Some(t) => {
            if t.z - p.z <= VERTEX_TOL {
                return Err("The top must be above the base.".into());
            }
            let (h, tl, to) = top_of(i, p.z, t.z);
            (h, tl, to, Some(Category::StructuralColumns))
        }
        None => match i.fields.length("h") {
            Some(h) => (Some(Length::from_mm(h)), None, Length::ZERO, None),
            None => match level.and_then(|l| level_infer::next_up(&lv, l)) {
                Some(next) => (None, Some(next.id), Length::ZERO, None),
                None => (None, None, Length::ZERO, None),
            },
        },
    };
    let slant = slant_top.filter(|t| plan_len(p, *t) > VERTEX_TOL);
    let category = category.or(structural.then_some(Category::StructuralColumns));
    Ok(CreateColumn {
        location: Point3::new(p.x, p.y, 0.0),
        level,
        category,
        column_type: None,
        rotation: Angle::from_rad(0.0),
        base_offset: Length::from_mm(base_offset),
        height,
        top_level,
        top_offset,
        slant_top: slant.map(|t| Point3::new(t.x, t.y, 0.0)),
        name: None,
    }
    .into())
}

fn column_point(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    Ok(Some(vec![column_at(i, p, None, false)?]))
}

fn column_structural(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    Ok(Some(vec![column_at(i, p, None, true)?]))
}

/// Plan intersections of every pair of straight grid segments.
fn grid_intersections(doc: &Document) -> Vec<Point2> {
    let segs: Vec<(Point2, Point2)> = doc
        .elements()
        .filter_map(|e| match &e.body {
            ElementBody::Grid(g) => Some(g.curves.clone()),
            _ => None,
        })
        .flatten()
        .filter_map(|c| match c {
            Curve::Line(l) => Some((plan(l.start()), plan(l.end()))),
            _ => None,
        })
        .collect();
    let mut out: Vec<Point2> = Vec::new();
    for (k, (a, b)) in segs.iter().enumerate() {
        for (c, d) in &segs[k + 1..] {
            let (r, s) = (*b - *a, *d - *c);
            let den = r.perp_dot(s);
            if den.abs() <= 1e-9 * r.length() * s.length() {
                continue;
            }
            let t = (*c - *a).perp_dot(s) / den;
            let u = (*c - *a).perp_dot(r) / den;
            if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
                let p = *a + r * t;
                if !out.iter().any(|q| q.distance_to(p) <= VERTEX_TOL) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn column_at_grids(i: &MethodInput) -> Built {
    columns_in_window(i, false)
}

fn column_structural_at_grids(i: &MethodInput) -> Built {
    columns_in_window(i, true)
}

fn columns_in_window(i: &MethodInput, structural: bool) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    let pts: Vec<Point2> = grid_intersections(i.doc)
        .into_iter()
        .filter(|p| p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1)
        .collect();
    if pts.is_empty() {
        return Err("No grid intersections inside the window.".into());
    }
    pts.iter()
        .map(|p| column_at(i, Point3::new(p.x, p.y, a.z), None, structural))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn column_slanted(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    Ok(Some(vec![column_at(i, a, Some(b), true)?]))
}

fn beam_cmd(
    level: Option<ElementId>,
    z_level: f64,
    a: Point3,
    b: Point3,
) -> Result<AnyCommand, String> {
    if a.distance_to(b) < SHORT_CURVE_TOL {
        return Err("The beam is too short.".into());
    }
    if plan_len(a, b) < SHORT_CURVE_TOL {
        return Err("A beam cannot be vertical: use a slanted column.".into());
    }
    let rel = |p: Point3| Point3::new(p.x, p.y, p.z - z_level);
    Ok(CreateBeam {
        start: rel(a),
        end: rel(b),
        mid: None,
        level,
        beam_type: None,
        usage: Default::default(),
        z_justification: Default::default(),
        y_justification: Default::default(),
        rotation: Angle::from_rad(0.0),
        name: None,
    }
    .into())
}

/// Base level of the lowest of `pts` and its elevation.
fn level_and_z(i: &MethodInput, pts: &[Point3]) -> (Option<ElementId>, f64) {
    let z = pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let (level, off) = base_of(i, z);
    (level, z - off)
}

fn beam_level(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let (level, z) = work_level(i);
    Ok(Some(vec![beam_cmd(level, z, a, b)?]))
}

fn beam_3d(i: &MethodInput) -> Built {
    let pts = i.points();
    let [a, b] = pts[..] else {
        return Ok(None);
    };
    let (level, z) = level_and_z(i, &pts);
    Ok(Some(vec![beam_cmd(level, z, a, b)?]))
}

fn beam_chain(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    let (level, z) = level_and_z(i, &pts);
    pts.windows(2)
        .map(|w| beam_cmd(level, z, w[0], w[1]))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

// ------------------------------------------------------------ datums

fn grid_line(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    if plan_len(a, b) < SHORT_CURVE_TOL {
        return Err("The grid line is too short.".into());
    }
    one(CreateGrid {
        start: Some(a),
        end: Some(b),
        mid: None,
        points: None,
        name: None,
        extent: None,
    })
}

fn grid_multi(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    if pts
        .windows(2)
        .any(|w| plan_len(w[0], w[1]) < SHORT_CURVE_TOL)
    {
        return Err("A grid segment is too short.".into());
    }
    one(CreateGrid {
        start: None,
        end: None,
        mid: None,
        points: Some(pts),
        name: None,
        extent: None,
    })
}

fn reference_plane_two(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let d = Vec3::new(b.x - a.x, b.y - a.y, 0.0);
    if d.length() < SHORT_CURVE_TOL {
        return Err("The plane's line is too short.".into());
    }
    one(CreateReferencePlane {
        origin: Some(a + (b - a) * 0.5),
        normal: Some(Vec3::new(-d.y, d.x, 0.0)),
        x_dir: Some(d),
        points: None,
        half_size: None,
        name: None,
    })
}

fn reference_plane_three(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 3 {
        return Ok(None);
    }
    let n = (pts[1] - pts[0]).cross(pts[2] - pts[0]);
    if n.length() <= VERTEX_TOL * (pts[1] - pts[0]).length().max(1.0) {
        return Err("The three points lie on one line.".into());
    }
    one(CreateReferencePlane {
        origin: None,
        normal: None,
        x_dir: None,
        points: Some(pts),
        half_size: None,
        name: None,
    })
}

// ------------------------------------------------------------ envelope

fn roof_cmd(i: &MethodInput, pts: Vec<Point2>, z: f64) -> Built {
    check_outline(&pts)?;
    let (level, base_offset) = base_of(i, z);
    one(CreateRoof {
        points: Some(pts),
        edges: None,
        slope: i.fields.angle("s").map(Angle::from_rad),
        overhang: Length::from_mm(i.fields.length("o").unwrap_or(0.0)),
        cut_off: None,
        profile: None,
        extrusion_start: Length::ZERO,
        extrusion_end: Length::ZERO,
        level,
        base_offset: Length::from_mm(base_offset),
        roof_type: None,
        name: None,
    })
}

fn roof_pick_walls(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let ((outer, _), top) = walls_area(i.doc, p, false)?;
    roof_cmd(i, outer, if top.is_finite() { top } else { p.z })
}

fn roof_sketch(i: &MethodInput) -> Built {
    let pts = open_loop(i.points());
    if pts.len() < 3 {
        return Ok(None);
    }
    let z = flat_z(&pts).ok_or("Keep the footprint at one height.")?;
    roof_cmd(i, pts.iter().map(|p| plan(*p)).collect(), z)
}

/// A roof by extrusion from `profile` (3D points in one vertical plane),
/// swept along its right-hand normal to the plan distance of `depth_at`
/// (or `d=`, or the profile's width).
fn roof_extrusion_cmd(i: &MethodInput, profile: &[Point3], depth_at: Option<Point3>) -> Built {
    let (Some(first), Some(last)) = (profile.first(), profile.last()) else {
        return Ok(None);
    };
    let along = plan(*last) - plan(*first);
    let width = along.length();
    if width < SHORT_CURVE_TOL {
        return Err("The profile has no width: move its end away from its start.".into());
    }
    let dir = along * (1.0 / width);
    let off_plane = profile
        .iter()
        .any(|p| (plan(*p) - plan(*first)).perp_dot(dir).abs() > VERTEX_TOL);
    if off_plane {
        return Err("Keep the profile in one vertical plane.".into());
    }
    let normal = ferro_core::Vec2::new(dir.y, -dir.x);
    let depth = match (i.fields.length("d"), depth_at) {
        (Some(d), _) => d,
        (None, Some(q)) => (plan(q) - plan(*first)).dot(normal),
        (None, None) => width,
    };
    if depth.abs() < SHORT_CURVE_TOL {
        return Err(
            "Move the cursor off the profile to give the roof a depth (or type d=).".into(),
        );
    }
    let z0 = profile.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let (level, base_offset) = base_of(i, z0);
    one(CreateRoof {
        points: None,
        edges: None,
        slope: None,
        overhang: Length::ZERO,
        cut_off: None,
        profile: Some(
            profile
                .iter()
                .map(|p| Point3::new(p.x, p.y, p.z - z0))
                .collect(),
        ),
        extrusion_start: Length::from_mm(depth.min(0.0)),
        extrusion_end: Length::from_mm(depth.max(0.0)),
        level,
        base_offset: Length::from_mm(base_offset),
        roof_type: None,
        name: None,
    })
}

fn roof_extrusion_gable(i: &MethodInput) -> Built {
    let pts = i.points();
    let (a, b, ridge) = match pts[..] {
        [a, b, r] | [a, b, r, _] => (a, b, r),
        _ => return Ok(None),
    };
    if ridge.z - a.z.max(b.z) <= VERTEX_TOL {
        return Err("The ridge must be above the eaves.".into());
    }
    let depth_at = pts.get(3).copied();
    if depth_at.is_none() && i.fields.length("d").is_none() {
        return Ok(None);
    }
    roof_extrusion_cmd(i, &[a, ridge, b], depth_at)
}

fn roof_extrusion_profile(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    roof_extrusion_cmd(i, &pts, None)
}

fn ceiling_cmd(i: &MethodInput, pts: Vec<Point2>, holes: Vec<Vec<Point2>>, z: f64) -> Built {
    check_outline(&pts)?;
    let (level, mut offset) = base_of(i, z);
    if offset == 0.0 {
        offset = i.fields.length("h").unwrap_or(DEFAULT_CEILING_OFFSET);
    }
    one(CreateCeiling {
        points: pts,
        holes,
        level,
        offset: Length::from_mm(offset),
        slope: None,
        ceiling_type: None,
        name: None,
    })
}

fn ceiling_room(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let ((outer, holes), _) = walls_area(i.doc, p, true)?;
    ceiling_cmd(i, outer, holes, p.z)
}

fn ceiling_sketch(i: &MethodInput) -> Built {
    let pts = open_loop(i.points());
    if pts.len() < 3 {
        return Ok(None);
    }
    let z = flat_z(&pts).ok_or("Keep the outline at one height.")?;
    ceiling_cmd(i, pts.iter().map(|p| plan(*p)).collect(), Vec::new(), z)
}

// ------------------------------------------------------------ circulation

fn stair_cmd(i: &MethodInput, a: Point3, b: Point3, rise: Option<f64>) -> Built {
    if plan_len(a, b) < SHORT_CURVE_TOL {
        return Err("The run is too short in plan.".into());
    }
    let z0 = a.z.min(b.z);
    let (level, base_offset) = base_of(i, z0);
    let (height, top_level, top_offset) = match rise {
        Some(r) => top_of(i, z0, z0 + r),
        None => {
            let next = level.and_then(|l| level_infer::next_up(&i.levels(), l));
            (None, next.map(|n| n.id), Length::ZERO)
        }
    };
    let (lo, hi) = if a.z <= b.z { (a, b) } else { (b, a) };
    one(CreateStair {
        runs: vec![RunInput {
            start: Point3::new(lo.x, lo.y, 0.0),
            end: Point3::new(hi.x, hi.y, 0.0),
            mid: None,
            width: i.fields.length("w").map(Length::from_mm),
            location_line: None,
        }],
        landings: Vec::new(),
        level,
        base_offset: Length::from_mm(base_offset),
        height,
        top_level,
        top_offset,
        riser_count: i.fields.count("n"),
        stair_type: None,
        name: None,
    })
}

fn stair_run_3d(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let rise = (b.z - a.z).abs();
    stair_cmd(i, a, b, (rise > VERTEX_TOL).then_some(rise))
}

fn stair_run_level(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    stair_cmd(i, a, b, None)
}

fn railing_cmd(pts: Vec<Point3>, level: Option<ElementId>, z: f64) -> Built {
    if pts.len() < 2 {
        return Ok(None);
    }
    if pts
        .windows(2)
        .any(|w| w[0].distance_to(w[1]) < SHORT_CURVE_TOL)
    {
        return Err("A railing segment is too short.".into());
    }
    let closed = pts.len() >= 4 && pts[0].distance_to(pts[pts.len() - 1]) <= VERTEX_TOL;
    let mut rel: Vec<Point3> = pts.iter().map(|p| Point3::new(p.x, p.y, p.z - z)).collect();
    if closed {
        rel.pop();
    }
    one(CreateRailing {
        points: rel,
        closed,
        host: None,
        side: Default::default(),
        offset: None,
        level,
        railing_type: None,
        name: None,
    })
}

fn railing_path(i: &MethodInput) -> Built {
    let (level, z) = work_level(i);
    railing_cmd(i.points(), level, z)
}

fn railing_3d(i: &MethodInput) -> Built {
    let pts = i.points();
    let (level, z) = level_and_z(i, &pts);
    railing_cmd(pts, level, z)
}

fn room_click(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let (level, z) = work_level(i);
    let plane_z = i.level.map(|l| l.1).unwrap_or(0.0);
    one(CreateRoom {
        point: p,
        level,
        base_offset: Length::from_mm(plane_z - z),
        height: None,
        top_level: None,
        top_offset: Length::ZERO,
        name: None,
        number: None,
    })
}

fn room_3d(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let (level, base_offset) = base_of(i, p.z);
    one(CreateRoom {
        point: p,
        level,
        base_offset: Length::from_mm(base_offset),
        height: None,
        top_level: None,
        top_offset: Length::ZERO,
        name: None,
        number: None,
    })
}

fn separator_cmd(pts: Vec<Point3>, level: Option<ElementId>) -> Built {
    if pts
        .windows(2)
        .any(|w| plan_len(w[0], w[1]) < SHORT_CURVE_TOL)
    {
        return Err("A separation line is too short.".into());
    }
    let closed = pts.len() >= 4 && plan_len(pts[0], pts[pts.len() - 1]) <= VERTEX_TOL;
    let mut pts = pts;
    if closed {
        pts.pop();
    }
    one(CreateRoomSeparationLines {
        points: pts,
        closed,
        level,
    })
}

fn room_separator(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    separator_cmd(pts, work_level(i).0)
}

fn room_separator_rectangle(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    let mut pts = rect_corners(a, b)?;
    pts.push(pts[0]);
    separator_cmd(pts, work_level(i).0)
}

fn room_separator_3d(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    let z = flat_z(&pts).ok_or("Keep the separation lines at one height.")?;
    separator_cmd(pts, base_of(i, z).0)
}

// ------------------------------------------------------------ annotation

fn text_note_click(i: &MethodInput) -> Built {
    let [p] = i.points()[..] else {
        return Ok(None);
    };
    let Some(text) = i.fields.text.as_deref().filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    let args = json!({"content": text, "scope": "model", "origin": [p.x, p.y, p.z]});
    AnyCommand::from_tool("create_text_note", &args).map(|c| Some(vec![c]))
}

fn dimension_cmd(a: Point3, b: Point3, offset: f64) -> Built {
    if a.distance_to(b) < SHORT_CURVE_TOL {
        return Err("The two references are at the same place.".into());
    }
    let args = json!({"start": [a.x, a.y, a.z], "end": [b.x, b.y, b.z], "offset": offset});
    AnyCommand::from_tool("create_dimension", &args).map(|c| Some(vec![c]))
}

fn dimension_two(i: &MethodInput) -> Built {
    let [a, b] = i.points()[..] else {
        return Ok(None);
    };
    dimension_cmd(a, b, 0.0)
}

fn dimension_three(i: &MethodInput) -> Built {
    match i.points()[..] {
        [a, b] => dimension_cmd(a, b, 0.0),
        [a, b, c] => {
            let d = (b - a)
                .normalize()
                .ok_or("The two references are at the same place.")?;
            let ac = c - a;
            let across = ac - d.as_vec() * ac.dot(d.as_vec());
            // The offset is signed: positive on the left of a → b seen from
            // above (+Z × d, the dimension's side), so the line lands on
            // the side of the third click.
            let side = Vec3::new(0.0, 0.0, 1.0).cross(d.as_vec());
            let sign = if across.dot(side) < 0.0 { -1.0 } else { 1.0 };
            dimension_cmd(a, b, sign * across.length())
        }
        _ => Ok(None),
    }
}

// ------------------------------------------------------------ openings

/// The straight wall under a pick: its id, plan start and direction, and
/// its base z.
fn host_wall(
    doc: &Document,
    p: &Pick,
) -> Result<(ElementId, Point2, ferro_core::Vec2, f64), String> {
    let e = p
        .element
        .and_then(|id| doc.get(id))
        .ok_or("Click on a wall.")?;
    let w = e.as_wall().ok_or("Click on a wall.")?;
    let lay =
        generate::wall_layout(doc, e, w).map_err(|_| "This wall has no layout.".to_string())?;
    let (o, d, _) = lay
        .frame()
        .ok_or("Doors and windows need a straight wall.")?;
    Ok((e.id, o, d, lay.z0))
}

/// One opening (or `*n` of them, `s=` apart) centred at `u` along the wall.
fn openings(
    i: &MethodInput,
    kind: OpeningKind,
    wall: ElementId,
    u: f64,
    width: Option<f64>,
    height: Option<f64>,
    sill: Option<f64>,
) -> Built {
    if width.is_some_and(|w| w < SHORT_CURVE_TOL) || height.is_some_and(|h| h < SHORT_CURVE_TOL) {
        return Err("The opening has no width or no height.".into());
    }
    let width = width.or(i.fields.length("w"));
    let height = height.or(i.fields.length("h"));
    let n = i.fields.array.unwrap_or(1).max(1);
    let default_w = if kind == OpeningKind::Door {
        900.0
    } else {
        1200.0
    };
    let step = i
        .fields
        .length("s")
        .unwrap_or(2.0 * width.unwrap_or(default_w));
    Ok(Some(
        (0..n)
            .map(|k| {
                CreateOpening {
                    wall,
                    kind,
                    position: Length::from_mm((u + step * k as f64).round()),
                    width: width.map(Length::from_mm),
                    height: height.map(Length::from_mm),
                    sill: sill.map(Length::from_mm),
                    name: None,
                }
                .into()
            })
            .collect(),
    ))
}

fn opening_click(i: &MethodInput, kind: OpeningKind) -> Built {
    let [p] = i.picks else {
        return Ok(None);
    };
    let (wall, o, d, _) = host_wall(i.doc, p)?;
    let u = (plan(p.point) - o).dot(d);
    openings(i, kind, wall, u, None, None, None)
}

fn opening_two_points(i: &MethodInput, kind: OpeningKind) -> Built {
    let [p, q] = i.picks else {
        return Ok(None);
    };
    let (wall, o, d, z0) = host_wall(i.doc, p)?;
    let (u0, u1) = ((plan(p.point) - o).dot(d), (plan(q.point) - o).dot(d));
    let (lo, hi) = (p.point.z.min(q.point.z), p.point.z.max(q.point.z));
    let (height, sill) = if kind == OpeningKind::Door {
        (hi - z0, None)
    } else {
        (hi - lo, Some(lo - z0))
    };
    openings(
        i,
        kind,
        wall,
        (u0 + u1) * 0.5,
        Some((u1 - u0).abs()),
        Some(height),
        sill,
    )
}

fn opening_centred(i: &MethodInput, kind: OpeningKind) -> Built {
    let [p, q] = i.picks else {
        return Ok(None);
    };
    let (wall, o, d, _) = host_wall(i.doc, p)?;
    let u = (plan(p.point) - o).dot(d);
    let w = 2.0 * ((plan(q.point) - o).dot(d) - u).abs();
    openings(i, kind, wall, u, Some(w), None, None)
}

fn door_click(i: &MethodInput) -> Built {
    opening_click(i, OpeningKind::Door)
}
fn door_two_points(i: &MethodInput) -> Built {
    opening_two_points(i, OpeningKind::Door)
}
fn door_centred(i: &MethodInput) -> Built {
    opening_centred(i, OpeningKind::Door)
}
fn window_click(i: &MethodInput) -> Built {
    opening_click(i, OpeningKind::Window)
}
fn window_two_points(i: &MethodInput) -> Built {
    opening_two_points(i, OpeningKind::Window)
}
fn window_centred(i: &MethodInput) -> Built {
    opening_centred(i, OpeningKind::Window)
}

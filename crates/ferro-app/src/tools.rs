//! Drawing tools (D-72): app-side state machines. Each tool previews by
//! evaluating a command on a copy of the document, and commits exactly one
//! named command, so a human and an AI agent produce identical history.
//!
//! Drawing tools work on a **draw plane** picked by the first click: the face
//! of a Form under the cursor (any orientation; the shape is imprinted on it,
//! like SketchUp's sticky geometry), otherwise the active level.

use ferro_core::model::bim::OpeningKind;
use ferro_core::model::generate;
use ferro_core::model::{keys, Document, ElementId, ParamValue};
use ferro_core::ops::bim_commands::*;
use ferro_core::ops::commands::*;
use ferro_core::ops::form_commands::*;
use ferro_core::ops::mirror_align_commands::*;
use ferro_core::topo::{EdgeId, FaceId, VertexId};
use ferro_core::{Angle, AnyCommand, Length, Point2, Point3, UnitVec3, Vec3};
use ferro_snap::{Ray, SnapKind, SnapResult};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    PushPull,
    Offset,
    Move,
    Rotate,
    Scale,
    /// Mirror (ADR 0017): pick an axis edge, or two axis points.
    Mirror,
    /// Align (ADR 0017): pick a reference edge / face, then a target.
    Align,
    Eraser,
    Paint,
    Tape,
    Section,
    Wall,
    Floor,
    Door,
    Window,
    /// Solid tools (two picks: target, then the other Form): booleans
    /// through the kernel (ADR 0007) and the non-destructive cut (M5-5.3).
    Subtract,
    Unite,
    Intersect,
    /// Cut (keep cutter): a `cut` relationship row; the cutter stays.
    CutGeometry,
    /// Join Geometry (M5-5.2): a `join` row; the first pick wins.
    JoinGeometry,
    /// Unjoin Geometry: delete the `join` row of the two picks.
    UnjoinGeometry,
    /// Switch Join Order: reverse the `join` row of the two picks.
    SwitchJoinOrder,
}

impl ToolKind {
    /// Every tool (tests check icons, shortcuts and labels against it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [ToolKind; 28] = [
        ToolKind::Select,
        ToolKind::Line,
        ToolKind::Rectangle,
        ToolKind::Circle,
        ToolKind::Arc,
        ToolKind::Polygon,
        ToolKind::PushPull,
        ToolKind::Offset,
        ToolKind::Move,
        ToolKind::Rotate,
        ToolKind::Scale,
        ToolKind::Mirror,
        ToolKind::Align,
        ToolKind::Eraser,
        ToolKind::Paint,
        ToolKind::Tape,
        ToolKind::Section,
        ToolKind::Wall,
        ToolKind::Floor,
        ToolKind::Door,
        ToolKind::Window,
        ToolKind::Subtract,
        ToolKind::Unite,
        ToolKind::Intersect,
        ToolKind::CutGeometry,
        ToolKind::JoinGeometry,
        ToolKind::UnjoinGeometry,
        ToolKind::SwitchJoinOrder,
    ];
    /// Tools that draw a chain of clicked points.
    pub fn is_chain(self) -> bool {
        matches!(
            self,
            ToolKind::Line | ToolKind::Polygon | ToolKind::Wall | ToolKind::Floor
        )
    }
    /// The solid tools: pick a target, then the other element.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_solid(self) -> bool {
        matches!(
            self,
            ToolKind::Subtract
                | ToolKind::Unite
                | ToolKind::Intersect
                | ToolKind::CutGeometry
                | ToolKind::JoinGeometry
                | ToolKind::UnjoinGeometry
                | ToolKind::SwitchJoinOrder
        )
    }
    pub fn is_bim(self) -> bool {
        matches!(
            self,
            ToolKind::Wall | ToolKind::Floor | ToolKind::Door | ToolKind::Window
        )
    }
    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Select => "Modify",
            ToolKind::Line => "Line",
            ToolKind::Rectangle => "Rectangle",
            ToolKind::Circle => "Circle",
            ToolKind::Arc => "Arc",
            ToolKind::Tape => "Tape Measure",
            ToolKind::Section => "Section Plane",
            ToolKind::Polygon => "Polygon",
            ToolKind::PushPull => "Push/Pull",
            ToolKind::Offset => "Offset",
            ToolKind::Move => "Move",
            ToolKind::Rotate => "Rotate",
            ToolKind::Scale => "Scale",
            ToolKind::Mirror => "Mirror",
            ToolKind::Align => "Align",
            ToolKind::Eraser => "Eraser",
            ToolKind::Paint => "Paint",
            ToolKind::Wall => "Wall",
            ToolKind::Floor => "Floor",
            ToolKind::Door => "Door",
            ToolKind::Window => "Window",
            ToolKind::Subtract => "Subtract",
            ToolKind::Unite => "Unite",
            ToolKind::Intersect => "Intersect",
            ToolKind::CutGeometry => "Cut (keep cutter)",
            ToolKind::JoinGeometry => "Join Geometry",
            ToolKind::UnjoinGeometry => "Unjoin Geometry",
            ToolKind::SwitchJoinOrder => "Switch Join Order",
        }
    }
}

/// One control a command shows in the Options Bar (Revit Options Bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOption {
    /// Wall type for new walls (`wall_type`).
    WallType,
    /// Unconnected height of new walls, mm.
    Height,
    /// Wall location line.
    LocationLine,
    /// Chain: the command stays for another chain after one is finished.
    Chain,
    /// Lateral offset of new walls from the clicked path, mm.
    WallOffset,
    /// Floor type for new floors (`floor_type`).
    FloorType,
    /// Offset of new floors from the level, mm.
    LevelOffset,
    /// Move makes a copy (`copy_elements`).
    Copy,
    /// Move only along X, Y or Z (the vector's largest component).
    Constrain,
    /// Multiple: the command stays for another use after one is finished.
    Multiple,
    /// Rotate by a typed angle (Enter in the field rotates).
    Angle,
    /// Rotate about the selection's centre (the centre click is skipped).
    Centre,
    /// Offset by a fixed distance (one click on a face commits).
    Distance,
    /// Mirror: pick an edge as the axis, or draw the axis with two points.
    MirrorAxis,
}

impl ToolOption {
    /// Label shown in the Options Bar.
    pub fn label(self) -> &'static str {
        match self {
            ToolOption::WallType => "Type",
            ToolOption::Height => "Height",
            ToolOption::LocationLine => "Location line",
            ToolOption::Chain => "Chain",
            ToolOption::WallOffset => "Offset",
            ToolOption::FloorType => "Type",
            ToolOption::LevelOffset => "Offset from level",
            ToolOption::Copy => "Copy",
            ToolOption::Constrain => "Constrain",
            ToolOption::Multiple => "Multiple",
            ToolOption::Angle => "Angle",
            ToolOption::Centre => "Centre at selection",
            ToolOption::Distance => "Distance",
            ToolOption::MirrorAxis => "Axis",
        }
    }
}

/// The values of the Options Bar, kept between commands (app state, never
/// saved). Lengths in mm, angles in radians; `None` = the command's default.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOptions {
    pub wall_type: Option<ElementId>,
    pub wall_height: Option<f64>,
    pub location_line: ferro_core::model::bim::LocationLine,
    pub chain: bool,
    pub wall_offset: f64,
    pub floor_type: Option<ElementId>,
    pub floor_offset: f64,
    pub copy: bool,
    pub constrain: bool,
    pub multiple: bool,
    pub angle: Option<f64>,
    pub centre: bool,
    pub distance: Option<f64>,
    /// Mirror draws its axis with two points (`false`: picks an edge).
    pub mirror_draw: bool,
}

impl Default for ToolOptions {
    fn default() -> Self {
        ToolOptions {
            wall_type: None,
            wall_height: None,
            location_line: Default::default(),
            chain: false,
            wall_offset: 0.0,
            floor_type: None,
            floor_offset: 0.0,
            copy: false,
            constrain: false,
            multiple: false,
            angle: None,
            centre: true,
            distance: None,
            mirror_draw: false,
        }
    }
}

impl ToolKind {
    /// What the Options Bar shows for this command (empty for the idle
    /// selection). New tools declare their options here.
    pub fn options(self) -> &'static [ToolOption] {
        use ToolOption::*;
        match self {
            ToolKind::Select => &[],
            ToolKind::Wall => &[WallType, Height, LocationLine, WallOffset, Chain],
            ToolKind::Floor => &[FloorType, LevelOffset],
            ToolKind::Line => &[Chain],
            ToolKind::Move => &[Copy, Constrain, Multiple],
            ToolKind::Rotate => &[Angle, Centre, Multiple],
            ToolKind::Offset => &[Distance, Multiple],
            ToolKind::Mirror => &[Copy, MirrorAxis],
            ToolKind::Align => &[Multiple],
            ToolKind::Scale
            | ToolKind::PushPull
            | ToolKind::Door
            | ToolKind::Window
            | ToolKind::Eraser
            | ToolKind::Paint
            | ToolKind::Tape => &[Multiple],
            _ => &[],
        }
    }

    /// Whether the command stays after one finished use (its Chain or
    /// Multiple option is ticked). The idle selection always stays.
    pub fn repeats(self, o: &ToolOptions) -> bool {
        let opts = self.options();
        self == ToolKind::Select
            || (opts.contains(&ToolOption::Chain) && o.chain)
            || (opts.contains(&ToolOption::Multiple) && o.multiple)
    }
}

/// `points` (plan, mm) moved sideways by `d` mm, to the left of the drawing
/// direction for `d > 0` (the exterior of walls drawn clockwise). Corners
/// are mitred; points closer than `VERTEX_TOL` are merged first. `None`
/// when fewer than two distinct points remain.
pub fn offset_polyline(points: &[Point2], closed: bool, d: f64) -> Option<Vec<Point2>> {
    use ferro_core::math::tol::VERTEX_TOL;
    let mut pts: Vec<Point2> = Vec::with_capacity(points.len());
    for p in points {
        if pts
            .last()
            .is_none_or(|q: &Point2| q.distance_to(*p) > VERTEX_TOL)
        {
            pts.push(*p);
        }
    }
    if closed && pts.len() > 2 && pts[0].distance_to(pts[pts.len() - 1]) <= VERTEX_TOL {
        pts.pop();
    }
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len();
    let seg_count = if closed { n } else { n - 1 };
    // Left normal of every segment, scaled by d.
    let shift: Vec<(f64, f64)> = (0..seg_count)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = (dx * dx + dy * dy).sqrt();
            (-dy / len * d, dx / len * d)
        })
        .collect();
    let dir = |i: usize| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        (b.x - a.x, b.y - a.y)
    };
    let out = (0..n)
        .map(|i| {
            let p = pts[i];
            let prev = if i > 0 {
                Some(i - 1)
            } else if closed {
                Some(seg_count - 1)
            } else {
                None
            };
            let next = (i < seg_count).then_some(i);
            match (prev, next) {
                (Some(a), Some(b)) => {
                    // Intersect the two shifted lines; parallel → plain shift.
                    let (sa, sb) = (shift[a], shift[b]);
                    let (da, db) = (dir(a), dir(b));
                    let den = da.0 * db.1 - da.1 * db.0;
                    let la = (da.0 * da.0 + da.1 * da.1).sqrt();
                    let lb = (db.0 * db.0 + db.1 * db.1).sqrt();
                    if den.abs() <= 1e-9 * la * lb {
                        return Point2::new(p.x + sb.0, p.y + sb.1);
                    }
                    let pa = (p.x + sa.0, p.y + sa.1);
                    let pb = (p.x + sb.0, p.y + sb.1);
                    let t = ((pb.0 - pa.0) * db.1 - (pb.1 - pa.1) * db.0) / den;
                    Point2::new(pa.0 + da.0 * t, pa.1 + da.1 * t)
                }
                (Some(a), None) => Point2::new(p.x + shift[a].0, p.y + shift[a].1),
                (None, Some(b)) => Point2::new(p.x + shift[b].0, p.y + shift[b].1),
                (None, None) => p,
            }
        })
        .collect();
    Some(out)
}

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

/// What the tool sees each frame.
pub struct ToolCtx<'a> {
    pub doc: &'a Document,
    pub snap: Option<SnapResult>,
    pub ray: Ray,
    pub selection: &'a HashSet<ElementId>,
    /// Active level (id, elevation mm).
    pub level: Option<(ElementId, f64)>,
    /// Ctrl / Alt held: copy while moving.
    pub copy: bool,
    /// Cursor distance to the chain's first point (px), if any.
    pub near_first_px: Option<f32>,
    /// Material the Paint tool applies.
    pub material: Option<ElementId>,
    /// The Form being edited (double-clicked), and its picked parts.
    pub editing: Option<ElementId>,
    pub sub: &'a [SubPick],
}

/// Part of a Form picked while editing it (SketchUp group editing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubPick {
    Face(FaceId),
    Edge(EdgeId),
    Vertex(VertexId),
}

/// The vertex, edge or face of `element` under the snap.
pub fn pick_sub(doc: &Document, element: ElementId, s: &SnapResult) -> Option<SubPick> {
    if s.element != Some(element) {
        return None;
    }
    let body = doc.get(element)?.geometry()?;
    match s.kind {
        SnapKind::Endpoint => body
            .vertices()
            .find(|(_, p)| p.distance_to(s.point) <= 0.5)
            .map(|(v, _)| SubPick::Vertex(v)),
        SnapKind::OnEdge | SnapKind::Midpoint => body
            .edges()
            .find(|(_, a, b)| {
                let ab = *b - *a;
                let t = ((s.point - *a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (*a + ab * t).distance_to(s.point) <= 0.5
            })
            .map(|(e, _, _)| SubPick::Edge(e)),
        _ => s.face.map(SubPick::Face),
    }
}

pub enum SelectOp {
    Set(Vec<ElementId>),
    Toggle(ElementId),
    Clear,
}

pub enum ToolEvent {
    None,
    /// Show a message (measurements).
    Message(String),
    /// Cut the view with a section plane: geometry on the side `normal`
    /// points to is not drawn (view state, not a document change).
    Section(SectionPlane),
    Commit(AnyCommand),
    Select(SelectOp),
}

/// A section plane: a point on it and the normal of the side cut away
/// (the same type views store, M5-22).
pub use ferro_core::model::SectionPlane;

/// Parameter along the line `start + t·dir` of the point closest to `ray`.
/// `None` when the ray runs along the line.
fn line_param(start: Point3, dir: UnitVec3, ray: &Ray) -> Option<f64> {
    let u = dir.as_vec();
    let r = ray.dir.as_vec();
    let w = ray.origin - start;
    let (ur, rr, uw, rw) = (u.dot(r), r.dot(r), u.dot(w), r.dot(w));
    let den = rr - ur * ur;
    if den.abs() < 1e-9 {
        return None;
    }
    Some((rr * uw - ur * rw) / den)
}

/// A plane to draw on, with an in-plane frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawPlane {
    pub origin: Point3,
    pub u: Vec3,
    pub v: Vec3,
    pub n: UnitVec3,
    /// The Form face this plane belongs to (shapes are imprinted on it).
    pub face: Option<(ElementId, FaceId)>,
    /// Horizontal at the active level (shapes are placed on that level).
    pub level: Option<ElementId>,
}

impl DrawPlane {
    fn horizontal(z: f64, level: Option<ElementId>) -> Self {
        DrawPlane {
            origin: Point3::new(0.0, 0.0, z),
            u: Vec3::X,
            v: Vec3::Y,
            n: UnitVec3::Z,
            face: None,
            level,
        }
    }

    fn on_face(p: Point3, n: UnitVec3, face: Option<(ElementId, FaceId)>) -> Self {
        // u: world X projected into the plane (world Y for faces facing X).
        let a = if n.as_vec().x.abs() > 0.9 {
            Vec3::Y
        } else {
            Vec3::X
        };
        let nv = n.as_vec();
        let u = (a - nv * a.dot(nv))
            .normalize()
            .map(|x| x.as_vec())
            .unwrap_or(Vec3::X);
        let v = nv.cross(u);
        DrawPlane {
            origin: p,
            u,
            v,
            n,
            face,
            level: None,
        }
    }

    pub fn is_horizontal(&self) -> bool {
        self.n.as_vec().z.abs() > 1.0 - 1e-9
    }

    fn local(&self, p: Point3) -> (f64, f64) {
        let d = p - self.origin;
        (d.dot(self.u), d.dot(self.v))
    }

    fn at(&self, a: f64, b: f64) -> Point3 {
        self.origin + self.u * a + self.v * b
    }

    fn project(&self, p: Point3) -> Point3 {
        let d = p - self.origin;
        p - self.n.as_vec() * d.dot(self.n.as_vec())
    }
}

#[derive(Debug, Clone)]
struct PushPullDrag {
    element: ElementId,
    face: FaceId,
    start: Point3,
    normal: UnitVec3,
}

#[derive(Debug, Clone)]
struct OffsetPick {
    element: ElementId,
    face: FaceId,
    boundary: Vec<Point3>,
    plane: DrawPlane,
}

#[derive(Debug, Clone)]
pub struct ToolState {
    pub kind: ToolKind,
    plane: Option<DrawPlane>,
    rect_first: Option<Point3>,
    circle_center: Option<Point3>,
    poly: Vec<Point3>,
    drag: Option<PushPullDrag>,
    offset: Option<OffsetPick>,
    move_base: Option<Point3>,
    move_elems: Vec<ElementId>,
    pivot: Option<Point3>,
    reference: Option<Point3>,
    /// Last push / pull distance (double-click repeats it, as in SketchUp).
    pub last_push: Option<f64>,
    /// Move started by Paste: always copies.
    paste: bool,
    /// The chain started on an edge or corner of this Form: its plane is
    /// decided by the second point.
    pending_face_of: Option<ElementId>,
    /// Move of parts of a Form (stretch) instead of whole elements.
    geom: Option<(ElementId, Vec<SubPick>)>,
    /// Arc: start and end points (the third click sets the bulge).
    arc: Vec<Point3>,
    /// Tape measure start.
    tape: Option<Point3>,
    /// Section Plane: the clicked face (point and outward normal).
    section: Option<SectionPlane>,
    /// Solid tools: the target picked first.
    solid_target: Option<ElementId>,
    /// Align: the picked reference.
    align_ref: Option<AlignReference>,
    /// Align: what to highlight for the picked reference.
    align_mark: Option<RefMark>,
    /// Align: the picked target (element, reference, highlight), waiting
    /// for the confirming click or Enter.
    align_target: Option<(ElementId, AlignReference, RefMark)>,
    /// Align: offset from the reference typed in the VCB (mm).
    align_offset: f64,
    /// Mirror: the axis picked (start, end, copy), waiting for the
    /// confirming click or Enter.
    mirror_set: Option<(Point3, Point3, bool)>,
    /// The Options Bar values this command uses.
    pub opts: ToolOptions,
}

/// `v` kept along its largest component only (Options Bar *Constrain*).
pub fn constrained(v: Vec3) -> Vec3 {
    let (ax, ay, az) = (v.x.abs(), v.y.abs(), v.z.abs());
    if ax >= ay && ax >= az {
        Vec3::new(v.x, 0.0, 0.0)
    } else if ay >= az {
        Vec3::new(0.0, v.y, 0.0)
    } else {
        Vec3::new(0.0, 0.0, v.z)
    }
}

fn is_point_snap(k: SnapKind) -> bool {
    matches!(
        k,
        SnapKind::Endpoint
            | SnapKind::Midpoint
            | SnapKind::Origin
            | SnapKind::OnEdge
            | SnapKind::OnAxis(_)
            | SnapKind::Parallel
            | SnapKind::Perpendicular
    )
}

/// Point on `plane` under the cursor: a point snap projected onto the plane,
/// else where the cursor ray meets it.
fn on_plane(ctx: &ToolCtx, plane: &DrawPlane) -> Option<Point3> {
    if let Some(s) = ctx.snap.filter(|s| is_point_snap(s.kind)) {
        return Some(plane.project(s.point));
    }
    let n = plane.n.as_vec();
    let d = ctx.ray.dir.as_vec();
    let den = d.dot(n);
    if den.abs() > 1e-9 {
        let t = (plane.origin - ctx.ray.origin).dot(n) / den;
        if t > 0.0 {
            return Some(ctx.ray.at(t));
        }
    }
    ctx.snap.map(|s| plane.project(s.point))
}

/// The face of Form `element` whose plane holds every point of `pts`, with
/// the segment's midpoint inside it (how SketchUp decides which face a line
/// started on an edge belongs to).
fn face_containing(
    doc: &Document,
    element: ElementId,
    pts: &[Point3],
) -> Option<(FaceId, UnitVec3)> {
    let body = doc.get(element)?.geometry()?;
    let mid = Point3::centroid(pts)?;
    body.face_ids().find_map(|f| {
        let n = body.face_normal(f).ok()?;
        let fp = body.face_points(f).ok()?;
        let plane = ferro_core::geom::Plane::from_origin_normal(fp[0], n);
        if pts.iter().any(|p| plane.signed_distance_to(*p).abs() > 0.5) {
            return None;
        }
        let poly: Vec<Point2> = fp.iter().map(|q| plane.to_local(*q)).collect();
        ferro_core::geom::predicates::point_in_polygon(plane.to_local(mid), &poly).then_some((f, n))
    })
}

/// `true` if `p` lies on an edge of face `f` of `element` (within 1 mm).
fn on_face_boundary(doc: &Document, element: ElementId, f: FaceId, p: Point3) -> bool {
    let Some(body) = doc.get(element).and_then(|e| e.geometry()) else {
        return false;
    };
    let Ok(face) = body.face(f) else { return false };
    std::iter::once(face.outer)
        .chain(face.holes.iter().copied())
        .any(|l| {
            let pts = body.loop_points(l);
            (0..pts.len()).any(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (a + ab * t).distance_to(p) <= 1.0
            })
        })
}

/// Length of `a`-`b` in plan (mm).
fn plan_len(a: Point3, b: Point3) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

/// The edge of the snapped element under the snap point (within 0.5 mm).
fn edge_at(doc: &Document, s: &SnapResult) -> Option<(Point3, Point3)> {
    let body = doc.get(s.element?)?.geometry()?;
    body.edges()
        .find(|(_, a, b)| {
            let ab = *b - *a;
            let t = ((s.point - *a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (*a + ab * t).distance_to(s.point) <= 0.5
        })
        .map(|(_, a, b)| (a, b))
}

/// A face, edge or point reference of Align or Mirror, to highlight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RefMark {
    /// A face of an element (tinted with the accent).
    Face(ElementId, FaceId),
    /// An edge or axis between two points (mm), drawn as a thick line.
    Edge(Point3, Point3),
    /// A corner (targets only), drawn as a dot.
    Point(Point3),
}

/// An align reference from a snap and what to highlight: a face gives its
/// normal, an edge its direction (at least 1 mm long), a corner a bare
/// point (targets only).
fn align_pick_at(
    doc: &Document,
    s: &SnapResult,
    target: bool,
) -> Option<(AlignReference, RefMark)> {
    let element = s.element?;
    match s.kind {
        SnapKind::OnFace => Some((
            AlignReference {
                point: s.point,
                normal: Some(s.normal?.as_vec()),
                direction: None,
            },
            s.face
                .map(|f| RefMark::Face(element, f))
                .unwrap_or(RefMark::Point(s.point)),
        )),
        SnapKind::OnEdge | SnapKind::Midpoint => {
            let (a, b) = edge_at(doc, s)?;
            if a.distance_to(b) < 1.0 {
                return None;
            }
            Some((
                AlignReference {
                    point: s.point,
                    normal: None,
                    direction: Some(b - a),
                },
                RefMark::Edge(a, b),
            ))
        }
        SnapKind::Endpoint if target => Some((
            AlignReference {
                point: s.point,
                normal: None,
                direction: None,
            },
            RefMark::Point(s.point),
        )),
        _ => None,
    }
}

/// `v` without its component along the unit vector `u`.
fn perp(v: Vec3, u: Vec3) -> Vec3 {
    v - u * v.dot(u)
}

/// Unit normal of the Align plane through edge `rp` + t·`d` (mm) for `target`; `None` if `d` is zero.
//
// Revit Align: the perpendicular from the target to the edge's line, so
// there is no fixed vector. In a plan or elevation (`view` along an axis)
// it stays in that work plane; in other 3D views a horizontal edge moves
// the target horizontally when it can, else along the perpendicular. A
// target edge only moves across itself; a target face perpendicular to the
// edge slides along its own normal.
pub fn align_edge_normal(
    rp: Point3,
    d: Vec3,
    target: &AlignReference,
    view: Option<Vec3>,
) -> Option<Vec3> {
    use ferro_core::math::tol::{ANGLE_TOL, VERTEX_TOL};
    let du = d.normalize()?.as_vec();
    if let Some(n) = target
        .normal
        .and_then(|n| n.normalize())
        .map(|n| n.as_vec())
    {
        if n.dot(du).abs() <= ANGLE_TOL {
            return Some(n);
        }
    }
    let mut w = perp(rp - target.point, du);
    // A target edge slides along itself: only the part across it moves.
    if let Some(t) = target.direction.and_then(|t| t.normalize()) {
        w = perp(w, t.as_vec());
    }
    let axis_view = view
        .and_then(|v| v.normalize())
        .map(|v| v.as_vec())
        .filter(|v| v.x.abs().max(v.y.abs()).max(v.z.abs()) >= 0.999);
    if let Some(v) = axis_view {
        w = perp(perp(w, v), du);
    } else if du.z.abs() <= ANGLE_TOL {
        let h = Vec3::new(w.x, w.y, 0.0);
        if h.length() > VERTEX_TOL {
            w = h;
        }
    }
    if w.length() > VERTEX_TOL {
        return w.normalize().map(|u| u.as_vec());
    }
    // Already on the line: any plane through it gives no motion.
    Vec3::Z
        .cross(du)
        .normalize()
        .or_else(|| du.cross(Vec3::X).normalize())
        .map(|u| u.as_vec())
}

fn is_form(doc: &Document, e: ElementId) -> bool {
    doc.get(e).is_some_and(|x| x.as_form().is_some())
}

/// Points of the arc from `a` to `b` (in `plane`), about every 7.5°. As in
/// SketchUp, `m` sets the bulge: the arc's apex is as far from the chord as
/// `m` is, on the same side. `None` when there is no bulge.
fn arc_points(plane: &DrawPlane, a: Point3, b: Point3, m: Point3) -> Option<Vec<Point3>> {
    let (ax, ay) = plane.local(a);
    let (bx, by) = plane.local(b);
    let (px, py) = plane.local(m);
    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    if len < 1e-6 {
        return None;
    }
    // Unit normal of the chord and the signed bulge.
    let (nx, ny) = (-(by - ay) / len, (bx - ax) / len);
    let h = (px - ax) * nx + (py - ay) * ny;
    let (mx, my) = ((ax + bx) / 2.0 + h * nx, (ay + by) / 2.0 + h * ny);
    let d = 2.0 * (ax * (by - my) + bx * (my - ay) + mx * (ay - by));
    if d.abs() < 1e-6 {
        return None;
    }
    let sq = |x: f64, y: f64| x * x + y * y;
    let cx = (sq(ax, ay) * (by - my) + sq(bx, by) * (my - ay) + sq(mx, my) * (ay - by)) / d;
    let cy = (sq(ax, ay) * (mx - bx) + sq(bx, by) * (ax - mx) + sq(mx, my) * (bx - ax)) / d;
    let r = ((ax - cx).powi(2) + (ay - cy).powi(2)).sqrt();
    let ang = |x: f64, y: f64| (y - cy).atan2(x - cx);
    let (t0, t1, tm) = (ang(ax, ay), ang(bx, by), ang(mx, my));
    let tau = std::f64::consts::TAU;
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(tau);
    // Sweep from a to b passing through m.
    let sweep = if ccw(t0, tm) <= ccw(t0, t1) {
        ccw(t0, t1)
    } else {
        -(tau - ccw(t0, t1))
    };
    // Even, so the apex is one of the points.
    let n = ((sweep.abs() / 15f64.to_radians()).ceil() as usize).max(1) * 2;
    Some(
        (0..=n)
            .map(|i| {
                let t = t0 + sweep * i as f64 / n as f64;
                plane.at(cx + r * t.cos(), cy + r * t.sin())
            })
            .collect(),
    )
}

/// Closest distance from `p` to the polygon boundary (2D in `plane`).
fn distance_to_boundary(plane: &DrawPlane, p: Point3, boundary: &[Point3]) -> f64 {
    let (px, py) = plane.local(p);
    let q = Point2::new(px, py);
    let n = boundary.len();
    (0..n)
        .map(|i| {
            let (ax, ay) = plane.local(boundary[i]);
            let (bx, by) = plane.local(boundary[(i + 1) % n]);
            let (a, b) = (Point2::new(ax, ay), Point2::new(bx, by));
            let ab = b - a;
            let t = ((q - a).dot(ab) / ab.dot(ab).max(1e-12)).clamp(0.0, 1.0);
            (a + ab * t).distance_to(q)
        })
        .fold(f64::INFINITY, f64::min)
}

impl ToolState {
    pub fn new(kind: ToolKind) -> Self {
        ToolState {
            kind,
            plane: None,
            rect_first: None,
            circle_center: None,
            poly: Vec::new(),
            drag: None,
            offset: None,
            move_base: None,
            move_elems: Vec::new(),
            pivot: None,
            reference: None,
            last_push: None,
            paste: false,
            pending_face_of: None,
            geom: None,
            arc: Vec::new(),
            tape: None,
            section: None,
            solid_target: None,
            align_ref: None,
            align_mark: None,
            align_target: None,
            align_offset: 0.0,
            mirror_set: None,
            opts: ToolOptions::default(),
        }
    }

    pub fn is_active(&self) -> bool {
        self.rect_first.is_some()
            || self.circle_center.is_some()
            || !self.arc.is_empty()
            || self.tape.is_some()
            || self.section.is_some()
            || !self.poly.is_empty()
            || self.drag.is_some()
            || self.offset.is_some()
            || self.move_base.is_some()
            || self.pivot.is_some()
            || self.solid_target.is_some()
            || self.align_ref.is_some()
            || (self.kind == ToolKind::Mirror && !self.move_elems.is_empty())
            || self.mirror_set.is_some()
    }

    /// A Mirror or Align result waits as a ghost for a click or Enter (ADR 0017 amendment).
    pub fn awaiting_confirm(&self) -> bool {
        self.mirror_set.is_some() || self.align_target.is_some()
    }

    /// Esc on a waiting result: drop it, back one pick; `false` if none waited.
    pub fn cancel_pending(&mut self) -> bool {
        if self.mirror_set.take().is_some() {
            self.pivot = None;
            return true;
        }
        self.align_target.take().is_some()
    }

    /// The preview is drawn as a ghost beside the unchanged original (transform tools).
    pub fn ghosts_preview(&self) -> bool {
        matches!(
            self.kind,
            ToolKind::Move
                | ToolKind::Rotate
                | ToolKind::Scale
                | ToolKind::Mirror
                | ToolKind::Align
        )
    }

    /// Align / Mirror references to highlight: picked (`true`) and hovered (`false`).
    pub fn marks(&self, ctx: &ToolCtx) -> Vec<(RefMark, bool)> {
        let mut v = Vec::new();
        match self.kind {
            ToolKind::Align => {
                if let Some(m) = self.align_mark {
                    v.push((m, true));
                }
                if let Some((_, _, m)) = self.align_target {
                    v.push((m, true));
                } else if let Some(m) = ctx
                    .snap
                    .and_then(|s| align_pick_at(ctx.doc, &s, self.align_ref.is_some()))
                    .map(|(_, m)| m)
                {
                    v.push((m, false));
                }
            }
            ToolKind::Mirror => {
                if let Some((a, b, _)) = self.mirror_set {
                    v.push((RefMark::Edge(a, b), true));
                } else if self.pivot.is_none() && !self.opts.mirror_draw {
                    if let Some(s) = ctx.snap.filter(|s| s.kind == SnapKind::OnEdge) {
                        if let Some((a, b)) =
                            edge_at(ctx.doc, &s).filter(|(a, b)| plan_len(*a, *b) >= 1.0)
                        {
                            v.push((RefMark::Edge(a, b), false));
                        }
                    }
                }
            }
            _ => {}
        }
        v
    }

    /// Align's motion (target point → where it lands, mm), drawn as an arrow.
    pub fn align_arrow(&self, ctx: &ToolCtx) -> Option<(Point3, Point3)> {
        if self.kind != ToolKind::Align {
            return None;
        }
        let Some(AnyCommand::AlignElements(a)) = self.preview(ctx) else {
            return None;
        };
        let v = a.vector().ok()?;
        let p = a.target_reference.point;
        (v.length() > ferro_core::math::tol::VERTEX_TOL).then_some((p, p + v))
    }

    /// Drop the picks in progress (keeps the last push distance and the options).
    pub fn cancel(&mut self) {
        let last = self.last_push;
        let opts = self.opts.clone();
        *self = ToolState::new(self.kind);
        self.last_push = last;
        self.opts = opts;
    }

    /// Rotate about `centre` (the selection's centre, Options Bar *Centre
    /// at selection*): the centre click is skipped.
    pub fn preset_pivot(&mut self, elements: Vec<ElementId>, centre: Point3) {
        if !elements.is_empty() {
            self.move_elems = elements;
            self.pivot = Some(centre);
        }
    }

    pub fn backspace(&mut self) {
        if self.kind.is_chain() {
            self.poly.pop();
            if self.poly.is_empty() {
                self.plane = None;
            }
        }
    }

    /// Anchor for axis inference.
    pub fn anchor(&self) -> Option<Point3> {
        match self.kind {
            k if k.is_chain() => self.poly.last().copied(),
            ToolKind::Move => self.move_base,
            ToolKind::Rotate | ToolKind::Scale => self.reference.or(self.pivot),
            ToolKind::Mirror => self.pivot,
            _ => None,
        }
    }

    pub fn polygon_first(&self) -> Option<Point3> {
        self.poly.first().copied()
    }

    /// Elements being moved (excluded from snapping).
    pub fn moving(&self) -> &[ElementId] {
        if self.move_base.is_some() {
            &self.move_elems
        } else {
            &[]
        }
    }

    /// Start a Move-copy of `elements` from `base` (paste).
    pub fn start_paste(&mut self, elements: Vec<ElementId>, base: Point3) {
        let opts = self.opts.clone();
        *self = ToolState::new(ToolKind::Move);
        self.opts = opts;
        self.move_elems = elements;
        self.move_base = Some(base);
        self.paste = true;
    }

    /// Face to highlight under the cursor.
    pub fn hover_face(&self, ctx: &ToolCtx) -> Option<(ElementId, FaceId)> {
        if let Some(d) = &self.drag {
            return Some((d.element, d.face));
        }
        if let Some(o) = &self.offset {
            return Some((o.element, o.face));
        }
        let s = ctx.snap?;
        let (e, f) = (s.element?, s.face?);
        match self.kind {
            ToolKind::PushPull => {
                ctx.doc.get(e)?.geometry()?;
                Some((e, f))
            }
            ToolKind::Offset => is_form(ctx.doc, e).then_some((e, f)),
            ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Arc
            | ToolKind::Polygon
                if !self.is_active() && s.kind == SnapKind::OnFace =>
            {
                is_form(ctx.doc, e).then_some((e, f))
            }
            _ => None,
        }
    }

    /// The draw plane the first click would pick.
    fn pick_plane(&self, ctx: &ToolCtx, s: &SnapResult) -> DrawPlane {
        let level = ctx.level;
        if let (Some(e), Some(f), Some(n)) = (s.element, s.face, s.normal) {
            if is_form(ctx.doc, e) && !self.kind.is_bim() {
                return DrawPlane::on_face(s.point, n, Some((e, f)));
            }
            if n.as_vec().z.abs() > 0.999 && !self.kind.is_bim() {
                return DrawPlane::horizontal(s.point.z, None);
            }
        }
        match s.kind {
            SnapKind::Ground => {
                DrawPlane::horizontal(level.map(|l| l.1).unwrap_or(s.point.z), level.map(|l| l.0))
            }
            _ if self.kind.is_bim() => {
                DrawPlane::horizontal(level.map(|l| l.1).unwrap_or(0.0), level.map(|l| l.0))
            }
            _ => {
                let lvl = level.filter(|l| (l.1 - s.point.z).abs() < 1e-6);
                DrawPlane::horizontal(s.point.z, lvl.map(|l| l.0))
            }
        }
    }

    fn rect_points(&self, plane: &DrawPlane, first: Point3, p: Point3) -> Option<[Point3; 4]> {
        let (a0, b0) = plane.local(first);
        let (a1, b1) = plane.local(p);
        if (a1 - a0).abs() < 1.0 || (b1 - b0).abs() < 1.0 {
            return None;
        }
        let mut pts = [
            plane.at(a0, b0),
            plane.at(a1, b0),
            plane.at(a1, b1),
            plane.at(a0, b1),
        ];
        if (a1 - a0) * (b1 - b0) < 0.0 {
            pts.reverse();
        }
        Some(pts)
    }

    /// The command that draws closed `pts` on `plane`.
    fn shape_cmd(&self, plane: &DrawPlane, pts: Vec<Point3>) -> AnyCommand {
        match plane.face {
            Some((element, face)) => ImprintFace {
                element,
                face,
                points: pts,
                closed: true,
            }
            .into(),
            None => CreatePolygon {
                points: pts,
                level: plane.level,
                name: None,
                relative_to_level: false,
            }
            .into(),
        }
    }

    fn pp_distance(&self, ctx: &ToolCtx) -> Option<f64> {
        let d = self.drag.as_ref()?;
        // Closest point on the normal line through `start` to the cursor ray.
        line_param(d.start, d.normal, &ctx.ray)
    }

    /// Section being placed: the clicked face's plane moved to the cursor
    /// along its normal (the outside of the face is cut away).
    pub fn section_preview(&self, ctx: &ToolCtx) -> Option<SectionPlane> {
        let s = self.section?;
        let t = line_param(s.point, s.normal, &ctx.ray)?;
        Some(SectionPlane {
            point: s.point + s.normal.as_vec() * t,
            normal: s.normal,
        })
    }

    fn move_target(&self, ctx: &ToolCtx) -> Option<Point3> {
        ctx.snap.map(|s| s.point)
    }

    fn move_cmd(&self, ctx: &ToolCtx, v: Vec3) -> AnyCommand {
        let v = if self.opts.constrain {
            constrained(v)
        } else {
            v
        };
        if let Some((element, parts)) = &self.geom {
            let mut cmd = MoveGeometry {
                element: *element,
                vertices: vec![],
                edges: vec![],
                faces: vec![],
                vector: v,
            };
            for p in parts {
                match p {
                    SubPick::Vertex(x) => cmd.vertices.push(*x),
                    SubPick::Edge(x) => cmd.edges.push(*x),
                    SubPick::Face(x) => cmd.faces.push(*x),
                }
            }
            return cmd.into();
        }
        if ctx.copy || self.paste || self.opts.copy {
            CopyElements {
                elements: self.move_elems.clone(),
                vector: v,
                count: 1,
            }
            .into()
        } else {
            MoveElements {
                elements: self.move_elems.clone(),
                vector: v,
            }
            .into()
        }
    }

    /// Horizontal angle from the pivot to the reference and to the cursor.
    fn rotate_angle(&self, ctx: &ToolCtx) -> Option<f64> {
        let (c, r) = (self.pivot?, self.reference?);
        let p = ctx.snap.map(|s| s.point)?;
        let a0 = (r.y - c.y).atan2(r.x - c.x);
        let a1 = (p.y - c.y).atan2(p.x - c.x);
        let mut a = a1 - a0;
        while a > std::f64::consts::PI {
            a -= std::f64::consts::TAU;
        }
        while a < -std::f64::consts::PI {
            a += std::f64::consts::TAU;
        }
        // Snap to 15° steps within 1.5° (SketchUp protractor feel).
        let step = 15f64.to_radians();
        let snapped = (a / step).round() * step;
        Some(if (a - snapped).abs() < 1.5f64.to_radians() {
            snapped
        } else {
            a
        })
    }

    fn scale_factor(&self, ctx: &ToolCtx) -> Option<f64> {
        let (c, r) = (self.pivot?, self.reference?);
        let p = ctx.snap.map(|s| s.point)?;
        let d0 = (r - c).length();
        (d0 > 1e-6).then(|| ((p - c).length() / d0).max(0.01))
    }

    fn targets(&self, ctx: &ToolCtx, s: &SnapResult, forms_only: bool) -> Vec<ElementId> {
        let mut v: Vec<ElementId> = if ctx.selection.is_empty() {
            s.element.into_iter().collect()
        } else {
            ctx.selection.iter().copied().collect()
        };
        v.sort();
        v.retain(|e| {
            ctx.doc
                .get(*e)
                .is_some_and(|x| x.geometry().is_some() && (!forms_only || x.as_form().is_some()))
        });
        v
    }

    /// Command to preview this frame, if any.
    pub fn preview(&self, ctx: &ToolCtx) -> Option<AnyCommand> {
        match self.kind {
            ToolKind::Rectangle => {
                let (first, plane) = (self.rect_first?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let pts = self.rect_points(&plane, first, p)?;
                Some(if plane.face.is_none() && plane.is_horizontal() {
                    self.rect_cmd(&plane, first, p)
                } else {
                    self.shape_cmd(&plane, pts.to_vec())
                })
            }
            ToolKind::Circle => {
                let (c, plane) = (self.circle_center?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let r = p.distance_to(c);
                (r >= 1.0).then(|| self.circle_cmd(&plane, c, r))
            }
            ToolKind::Arc => {
                let plane = self.arc_plane(ctx)?;
                let m = on_plane(ctx, &plane)?;
                self.arc_cmd(&plane, m)
            }
            ToolKind::Polygon | ToolKind::Line => None,
            ToolKind::Wall => {
                let last = *self.poly.last()?;
                let p = on_plane(ctx, &self.plane?)?;
                let mut pts = self.poly.clone();
                if p.distance_to(last) >= 1.0 {
                    pts.push(p);
                }
                (pts.len() >= 2).then(|| self.walls_cmd(ctx, pts, false))
            }
            ToolKind::Floor => {
                let p = on_plane(ctx, &self.plane?)?;
                let mut pts = self.poly.clone();
                pts.push(p);
                (pts.len() >= 3).then(|| self.floor_cmd(ctx, &pts))
            }
            ToolKind::Door | ToolKind::Window => self.opening_cmd(ctx),
            ToolKind::PushPull => {
                let d = self.drag.as_ref()?;
                let dist = self.pp_distance(ctx)?;
                (dist.abs() >= 1.0).then(|| {
                    PushPullFace {
                        element: d.element,
                        face: d.face,
                        distance: Length::from_mm(dist),
                    }
                    .into()
                })
            }
            ToolKind::Offset => {
                let o = self.offset.as_ref()?;
                let p = on_plane(ctx, &o.plane)?;
                let d = distance_to_boundary(&o.plane, p, &o.boundary);
                (d >= 1.0).then(|| {
                    OffsetFace {
                        element: o.element,
                        face: o.face,
                        distance: Length::from_mm(d.round()),
                    }
                    .into()
                })
            }
            ToolKind::Move => {
                let base = self.move_base?;
                let t = self.move_target(ctx)?;
                let v = t - base;
                (v.length() >= 1.0).then(|| self.move_cmd(ctx, v))
            }
            ToolKind::Rotate => {
                let a = self.rotate_angle(ctx)?;
                (a.abs() > 1e-4).then(|| {
                    RotateElements {
                        elements: self.move_elems.clone(),
                        center: self.pivot.expect("pivot"),
                        angle: Angle::from_rad(a),
                    }
                    .into()
                })
            }
            ToolKind::Mirror => {
                if let Some((a, b, copy)) = self.mirror_set {
                    let mut c = self.mirror_cmd(ctx, a, b);
                    if let AnyCommand::MirrorElements(m) = &mut c {
                        m.copy = copy || ctx.copy;
                    }
                    return Some(c);
                }
                let (a, b) = self.mirror_axis(ctx)?;
                Some(self.mirror_cmd(ctx, a, b))
            }
            ToolKind::Align => {
                if self.align_target.is_some() {
                    return self.align_pending_cmd(ctx);
                }
                let s = ctx.snap?;
                self.align_cmd(ctx, &s)
            }
            ToolKind::Scale => {
                let f = self.scale_factor(ctx)?;
                ((f - 1.0).abs() > 1e-4).then(|| {
                    ScaleElements {
                        elements: self.move_elems.clone(),
                        center: self.pivot.expect("pivot"),
                        factor: Some(f),
                        factors: None,
                    }
                    .into()
                })
            }
            _ => None,
        }
    }

    fn rect_cmd(&self, plane: &DrawPlane, first: Point3, p: Point3) -> AnyCommand {
        let (w, d) = (p.x - first.x, p.y - first.y);
        let level_z = plane.level.map(|_| plane.origin.z).unwrap_or(0.0);
        let origin = if plane.level.is_some() {
            Point3::new(first.x, first.y, first.z - level_z)
        } else {
            first
        };
        CreateRectangle {
            origin,
            width: Length::from_mm(w),
            depth: Length::from_mm(d),
            level: plane.level,
            name: None,
        }
        .into()
    }

    /// The arc's plane. An arc started on a Form edge lies on the face that
    /// holds its ends and the bulge point (decided while setting the bulge).
    fn arc_plane(&self, ctx: &ToolCtx) -> Option<DrawPlane> {
        match (self.pending_face_of, self.arc.as_slice(), ctx.snap) {
            (Some(e), [a, b], Some(s)) => {
                Some(match face_containing(ctx.doc, e, &[*a, *b, s.point]) {
                    Some((f, n)) => DrawPlane::on_face(*a, n, Some((e, f))),
                    None => self.plane?,
                })
            }
            _ => self.plane,
        }
    }

    /// The arc through the bulge point `m`: on a face it splits it (its ends
    /// should be on the face's edges); elsewhere arc + chord make a face.
    fn arc_cmd(&self, plane: &DrawPlane, m: Point3) -> Option<AnyCommand> {
        let [a, b] = <[Point3; 2]>::try_from(self.arc.as_slice()).ok()?;
        let pts = arc_points(plane, a, b, m)?;
        Some(match plane.face {
            Some((element, face)) => ImprintFace {
                element,
                face,
                points: pts,
                closed: false,
            }
            .into(),
            None => self.shape_cmd(plane, pts),
        })
    }

    fn circle_cmd(&self, plane: &DrawPlane, c: Point3, r: f64) -> AnyCommand {
        let (element, face) = match plane.face {
            Some((e, f)) => (Some(e), Some(f)),
            None => (None, None),
        };
        CreateCircle {
            center: c,
            radius: Length::from_mm(r.round().max(1.0)),
            normal: Some(plane.n.as_vec()),
            segments: None,
            element,
            face,
            level: plane.level,
            name: None,
        }
        .into()
    }

    /// Live measurement shown in the value box.
    pub fn measurement(&self, ctx: &ToolCtx) -> String {
        let units = &ctx.doc.project().settings.units;
        let m = |x: f64| crate::units::length(units, x);
        match self.kind {
            ToolKind::Rectangle => (|| {
                let (f, plane) = (self.rect_first?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let (a0, b0) = plane.local(f);
                let (a1, b1) = plane.local(p);
                Some(crate::units::lengths(
                    units,
                    &[(a1 - a0).abs(), (b1 - b0).abs()],
                ))
            })()
            .unwrap_or_default(),
            ToolKind::Tape => (|| {
                let a = self.tape?;
                Some(m(ctx.snap?.point.distance_to(a)))
            })()
            .unwrap_or_default(),
            ToolKind::Section => (|| {
                let s = self.section?;
                Some(m(-line_param(s.point, s.normal, &ctx.ray)?))
            })()
            .unwrap_or_default(),
            ToolKind::Circle => (|| {
                let p = on_plane(ctx, &self.plane?)?;
                Some(m(p.distance_to(self.circle_center?)))
            })()
            .unwrap_or_default(),
            k if k.is_chain() => (|| {
                let l = *self.poly.last()?;
                let p = on_plane(ctx, &self.plane?)?;
                Some(m(p.distance_to(l)))
            })()
            .unwrap_or_default(),
            ToolKind::PushPull => self.pp_distance(ctx).map(m).unwrap_or_default(),
            ToolKind::Offset => (|| {
                let o = self.offset.as_ref()?;
                let p = on_plane(ctx, &o.plane)?;
                Some(m(distance_to_boundary(&o.plane, p, &o.boundary)))
            })()
            .unwrap_or_default(),
            ToolKind::Move => self
                .move_base
                .and_then(|b| self.move_target(ctx).map(|t| m(t.distance_to(b))))
                .unwrap_or_default(),
            ToolKind::Rotate => self
                .rotate_angle(ctx)
                .map(|a| crate::units::angle(units, a))
                .unwrap_or_default(),
            ToolKind::Scale => self
                .scale_factor(ctx)
                .map(|f| format!("{f:.3}"))
                .unwrap_or_default(),
            ToolKind::Mirror => self
                .mirror_axis(ctx)
                .map(|(a, b)| crate::units::angle(units, (b.y - a.y).atan2(b.x - a.x)))
                .unwrap_or_default(),
            ToolKind::Align if self.align_ref.is_some() => m(self.align_offset),
            _ => String::new(),
        }
    }

    pub fn value_label(&self) -> &'static str {
        match self.kind {
            ToolKind::Rectangle => "Dimensions",
            ToolKind::Circle => "Radius",
            ToolKind::Tape => "Length",
            ToolKind::Section => "Depth",
            k if k.is_chain() => "Length",
            ToolKind::PushPull | ToolKind::Move | ToolKind::Offset => "Distance",
            ToolKind::Rotate => "Angle",
            ToolKind::Scale => "Scale",
            ToolKind::Mirror => "Angle",
            ToolKind::Align => "Offset",
            _ => "Value",
        }
    }

    pub fn hint(&self) -> &'static str {
        match self.kind {
            ToolKind::Select => "Click to select · drag right for a window, left for a crossing · Shift adds / removes · double-click edits · type to find a command",
            ToolKind::Line if self.poly.is_empty() => "Click the start point. Start on a face to split it.",
            ToolKind::Line => "Click the next point or type a length. Ending on the face's edge splits it; click the first point to close.",
            ToolKind::Rectangle if self.rect_first.is_none() => "Click the first corner (on a face to draw on it).",
            ToolKind::Rectangle => "Click the opposite corner, or type width,depth (e.g. 4000,3000 or 4m,3m) and press Enter.",
            ToolKind::Circle if self.circle_center.is_none() => "Click the centre (on a face to draw on it).",
            ToolKind::Circle => "Click to set the radius, or type it and press Enter.",
            ToolKind::Polygon if self.poly.is_empty() => "Click the first point.",
            ToolKind::Polygon => "Click the next point. Click the first point or press Enter to close. Backspace removes the last point.",
            ToolKind::PushPull if self.drag.is_none() => "Click a face to push or pull it. Double-click repeats the last distance.",
            ToolKind::PushPull => "Move to set the distance, click to finish, or type a distance and press Enter.",
            ToolKind::Offset if self.offset.is_none() => "Click a face to offset its outline.",
            ToolKind::Offset => "Move inwards to set the distance, click, or type it and press Enter.",
            ToolKind::Move if self.move_base.is_none() => "Click a base point (on the element to move, or with elements selected). Hold Ctrl to copy.",
            ToolKind::Move => "Click the destination, or type a distance. After a copy, type 5x or /5 for an array.",
            ToolKind::Rotate if self.pivot.is_none() => "Click the centre of rotation (selected elements, or the one under the cursor).",
            ToolKind::Rotate if self.reference.is_none() => "Click a reference direction.",
            ToolKind::Rotate => "Click to set the angle (snaps every 15°), or type degrees and press Enter.",
            ToolKind::Scale if self.pivot.is_none() => "Click the fixed point to scale about (selected Forms, or the one under the cursor).",
            ToolKind::Scale if self.reference.is_none() => "Click a reference point.",
            ToolKind::Scale => "Move to scale, click, or type a factor (e.g. 2 or 0.5) and press Enter.",
            ToolKind::Mirror if self.mirror_set.is_some() => "Check the mirrored ghost: click or press Enter to confirm, Esc to pick the axis again.",
            ToolKind::Mirror if self.move_elems.is_empty() => "Select elements first, or click the element to mirror. Hold Ctrl to keep the original (copy).",
            ToolKind::Mirror if self.pivot.is_none() && self.opts.mirror_draw => "Click the first point of the axis (Ctrl copies).",
            ToolKind::Mirror if self.pivot.is_none() => "Click an edge to mirror about it, or click the first point of the axis (Ctrl copies).",
            ToolKind::Mirror => "Click the second point of the axis, or type its angle (e.g. 45) and press Enter. Ctrl copies.",
            ToolKind::Align if self.align_ref.is_none() => "Click the reference: an edge or a face that stays.",
            ToolKind::Align if self.align_target.is_some() => "Check the aligned ghost: click or press Enter to confirm, Esc to pick the target again. Type an offset to change the gap.",
            ToolKind::Align if self.opts.multiple => "Click the edge or face of each element to align; the reference stays. Type an offset and press Enter first to keep a gap.",
            ToolKind::Align => "Click the edge or face of the element to align (Ctrl keeps the reference). Type an offset and press Enter first to keep a gap.",
            ToolKind::Eraser => "Click an element to delete it.",
            ToolKind::Arc if self.arc.is_empty() => "Click the start of the arc (on a face's edge to round a corner).",
            ToolKind::Arc if self.arc.len() == 1 => "Click the end of the arc.",
            ToolKind::Arc => "Move to set the bulge and click.",
            ToolKind::Section if self.section.is_none() => "Click a face: the section plane starts on it and cuts away what is in front.",
            ToolKind::Section => "Move into the model and click, or type the depth behind the face.",
            ToolKind::Tape if self.tape.is_none() => "Click the first point to measure from.",
            ToolKind::Tape => "Click the second point: the distance shows in the status bar.",
            ToolKind::Paint => "Click an element to paint it with the current material (pick one in the Materials panel).",
            ToolKind::Wall if self.poly.is_empty() => "Click the start of the wall. Draw clockwise so the exterior faces out (as in Revit).",
            ToolKind::Wall => "Click the next corner or type a length. Click the first point to close the loop, or press Enter to finish an open chain.",
            ToolKind::Floor if self.poly.is_empty() => "Click the first corner of the floor outline.",
            ToolKind::Floor => "Click the next corner. Click the first point or press Enter to finish.",
            ToolKind::Door => "Hover a wall and click to place a 900 × 2100 door.",
            ToolKind::Window => "Hover a wall and click to place a 1200 × 1200 window (sill 900).",
            ToolKind::Subtract if self.solid_target.is_none() => "Click the Form to cut (the target).",
            ToolKind::Subtract => "Click the Form to cut away: it is subtracted and deleted.",
            ToolKind::Unite if self.solid_target.is_none() => "Click the Form to keep (the target).",
            ToolKind::Unite => "Click the Form to add: it is united with the target and deleted.",
            ToolKind::Intersect if self.solid_target.is_none() => "Click the Form to keep (the target).",
            ToolKind::Intersect => "Click the other Form: the target keeps what both share; the other is deleted.",
            ToolKind::CutGeometry if self.solid_target.is_none() => "Click the element to cut (a wall, floor or Form).",
            ToolKind::CutGeometry => "Click the cutter: it stays (a Form becomes a hidden void) and the cut follows it when it moves.",
            ToolKind::JoinGeometry if self.solid_target.is_none() => "Click the element that wins where they overlap (a wall, floor or Form).",
            ToolKind::JoinGeometry => "Click the element to join: it loses the overlap, the first keeps its shape.",
            ToolKind::UnjoinGeometry if self.solid_target.is_none() => "Click the first of two joined elements.",
            ToolKind::UnjoinGeometry => "Click the other element: their join is removed.",
            ToolKind::SwitchJoinOrder if self.solid_target.is_none() => "Click the first of two joined elements.",
            ToolKind::SwitchJoinOrder => "Click the other element: the other one now wins the overlap.",
        }
    }

    /// The prompt shown at the top of the viewport: what to do next, then
    /// the keys that apply now.
    pub fn prompt(&self) -> String {
        if self.kind == ToolKind::Select {
            return self.hint().to_string();
        }
        let mut keys = Vec::new();
        if self.kind.is_chain() && self.poly.len() >= 2 {
            keys.push("Enter: finish");
        }
        if self.kind.is_chain() && !self.poly.is_empty() {
            keys.push("Backspace: undo point");
        }
        keys.push("Esc: cancel");
        format!("{}  ·  {}", self.hint(), keys.join("  ·  "))
    }

    /// Double-click (Push/Pull repeats the last distance on the face).
    pub fn double_click(&mut self, ctx: &ToolCtx) -> ToolEvent {
        if self.kind != ToolKind::PushPull {
            return ToolEvent::None;
        }
        let (Some(d), Some(s)) = (self.last_push, ctx.snap) else {
            return ToolEvent::None;
        };
        self.drag = None;
        match (s.element, s.face) {
            (Some(element), Some(face)) => ToolEvent::Commit(
                PushPullFace {
                    element,
                    face,
                    distance: Length::from_mm(d),
                }
                .into(),
            ),
            _ => ToolEvent::None,
        }
    }

    pub fn click(&mut self, ctx: &ToolCtx, shift: bool) -> ToolEvent {
        if self.awaiting_confirm() {
            return self.confirm(ctx);
        }
        let Some(s) = ctx.snap else {
            return ToolEvent::None;
        };
        match self.kind {
            ToolKind::Select => match s.element {
                Some(e) if shift => ToolEvent::Select(SelectOp::Toggle(e)),
                Some(e) => ToolEvent::Select(SelectOp::Set(vec![e])),
                None if shift => ToolEvent::None,
                None => ToolEvent::Select(SelectOp::Clear),
            },
            ToolKind::Eraser => match s.element {
                Some(e) => ToolEvent::Commit(DeleteElements { elements: vec![e] }.into()),
                None => ToolEvent::None,
            },
            k @ (ToolKind::Subtract
            | ToolKind::Unite
            | ToolKind::Intersect
            | ToolKind::CutGeometry) => {
                let Some(e) = s.element else {
                    return ToolEvent::None;
                };
                let Some(target) = self.solid_target.filter(|t| *t != e) else {
                    self.solid_target = Some(e);
                    return ToolEvent::None;
                };
                self.solid_target = None;
                ToolEvent::Commit(solid_command(k, target, e))
            }
            k @ (ToolKind::JoinGeometry | ToolKind::UnjoinGeometry | ToolKind::SwitchJoinOrder) => {
                let Some(e) = s.element else {
                    return ToolEvent::None;
                };
                let Some(first) = self.solid_target.filter(|t| *t != e) else {
                    self.solid_target = Some(e);
                    return ToolEvent::None;
                };
                self.solid_target = None;
                match join_command(k, first, e, ctx.doc) {
                    Ok(c) => ToolEvent::Commit(c),
                    Err(m) => ToolEvent::Message(m),
                }
            }
            ToolKind::Paint => match (s.element, ctx.material) {
                (Some(e), Some(m)) => ToolEvent::Commit(
                    SetParameter {
                        element: e,
                        key: keys::MATERIAL.into(),
                        value: ParamValue::ElementRef(m),
                    }
                    .into(),
                ),
                _ => ToolEvent::None,
            },
            ToolKind::Section => match self.section {
                None => {
                    if let (SnapKind::OnFace, Some(normal)) = (s.kind, s.normal) {
                        self.section = Some(SectionPlane {
                            point: s.point,
                            normal,
                        });
                    }
                    ToolEvent::None
                }
                Some(_) => match self.section_preview(ctx) {
                    Some(p) => {
                        self.section = None;
                        ToolEvent::Section(p)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Tape => match self.tape {
                None => {
                    self.tape = Some(s.point);
                    ToolEvent::None
                }
                Some(a) => {
                    self.tape = None;
                    let d = s.point - a;
                    let u = &ctx.doc.project().settings.units;
                    let l = |v: f64| crate::units::length(u, v);
                    ToolEvent::Message(format!(
                        "Distance {}  (Δx {}, Δy {}, Δz {})",
                        l(d.length()),
                        l(d.x),
                        l(d.y),
                        l(d.z)
                    ))
                }
            },
            ToolKind::Arc => match self.arc.len() {
                0 => {
                    let plane = self.pick_plane(ctx, &s);
                    let on_edge = matches!(
                        s.kind,
                        SnapKind::Endpoint | SnapKind::Midpoint | SnapKind::OnEdge
                    ) && s.element.is_some_and(|e| is_form(ctx.doc, e));
                    if on_edge {
                        // Which face? Decided with the bulge point.
                        self.pending_face_of = s.element;
                        self.arc.push(s.point);
                    } else {
                        self.arc.push(plane.project(s.point));
                    }
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                1 => {
                    let p = if self.pending_face_of.is_some() {
                        Some(s.point)
                    } else {
                        self.plane.and_then(|pl| on_plane(ctx, &pl))
                    };
                    if let Some(p) = p {
                        if p.distance_to(self.arc[0]) >= 1.0 {
                            self.arc.push(p);
                        }
                    }
                    ToolEvent::None
                }
                _ => match self.preview(ctx) {
                    Some(c) => {
                        self.arc.clear();
                        self.plane = None;
                        self.pending_face_of = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Rectangle => match self.rect_first {
                None => {
                    let plane = self.pick_plane(ctx, &s);
                    self.rect_first = Some(plane.project(s.point));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.rect_first = None;
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Circle => match self.circle_center {
                None => {
                    let plane = self.pick_plane(ctx, &s);
                    self.circle_center = Some(plane.project(s.point));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.circle_center = None;
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Polygon | ToolKind::Line | ToolKind::Wall | ToolKind::Floor => {
                if self.poly.len() >= 3 && ctx.near_first_px.is_some_and(|d| d <= 10.0) {
                    return self.close_chain(ctx, true);
                }
                let edge_snap = matches!(
                    s.kind,
                    SnapKind::Endpoint | SnapKind::Midpoint | SnapKind::OnEdge
                );
                if self.poly.is_empty() {
                    let start_on_edge = matches!(self.kind, ToolKind::Line | ToolKind::Polygon)
                        && edge_snap
                        && s.element.is_some_and(|e| is_form(ctx.doc, e));
                    if start_on_edge {
                        // Which face? Decided by the next point.
                        self.pending_face_of = s.element;
                        self.poly.push(s.point);
                        self.plane = Some(self.pick_plane(ctx, &s));
                        return ToolEvent::None;
                    }
                    self.plane = Some(self.pick_plane(ctx, &s));
                }
                if let Some(e) = self.pending_face_of.take() {
                    let second = s.point;
                    let pts = [self.poly[0], second];
                    self.plane = Some(match face_containing(ctx.doc, e, &pts) {
                        Some((f, n)) => DrawPlane::on_face(self.poly[0], n, Some((e, f))),
                        None => DrawPlane::horizontal(self.poly[0].z, None),
                    });
                }
                let plane = self.plane.expect("set");
                if let Some(p) = on_plane(ctx, &plane) {
                    if self.poly.last().is_none_or(|l| l.distance_to(p) >= 1.0) {
                        self.poly.push(p);
                    }
                }
                // A line on a face that ends on the face's boundary splits it
                // (checked geometrically: axis inferences may win the snap).
                if self.kind == ToolKind::Line && self.poly.len() >= 2 {
                    if let (Some((e, f)), Some(last)) = (plane.face, self.poly.last()) {
                        if on_face_boundary(ctx.doc, e, f, *last) {
                            return self.close_chain(ctx, false);
                        }
                    }
                }
                ToolEvent::None
            }
            ToolKind::Door | ToolKind::Window => match self.opening_cmd(ctx) {
                Some(c) => ToolEvent::Commit(c),
                None => ToolEvent::None,
            },
            ToolKind::PushPull => match &self.drag {
                None => {
                    if let Some((element, face)) = self.hover_face(ctx) {
                        let normal = ctx
                            .doc
                            .get(element)
                            .and_then(|e| e.geometry())
                            .and_then(|g| g.face_normal(face).ok());
                        if let Some(normal) = normal {
                            self.drag = Some(PushPullDrag {
                                element,
                                face,
                                start: s.point,
                                normal,
                            });
                        }
                    }
                    ToolEvent::None
                }
                Some(_) => {
                    let dist = self.pp_distance(ctx);
                    match self.preview(ctx) {
                        Some(c) => {
                            self.drag = None;
                            self.last_push = dist;
                            ToolEvent::Commit(c)
                        }
                        None => ToolEvent::None,
                    }
                }
            },
            ToolKind::Offset => match &self.offset {
                None => {
                    if let Some((element, face)) = self.hover_face(ctx) {
                        let g = ctx.doc.get(element).and_then(|e| e.geometry());
                        if let (Some(g), Some(n)) = (g, s.normal) {
                            if let Ok(f) = g.face(face) {
                                let boundary = g.loop_points(f.outer);
                                let plane = DrawPlane::on_face(s.point, n, Some((element, face)));
                                self.offset = Some(OffsetPick {
                                    element,
                                    face,
                                    boundary,
                                    plane,
                                });
                            }
                        }
                    }
                    match (self.opts.distance, self.offset.take()) {
                        (Some(d), Some(o)) if d.abs() >= 1.0 => ToolEvent::Commit(
                            OffsetFace {
                                element: o.element,
                                face: o.face,
                                distance: Length::from_mm(d),
                            }
                            .into(),
                        ),
                        (_, o) => {
                            self.offset = o;
                            ToolEvent::None
                        }
                    }
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.offset = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Move => match self.move_base {
                None if ctx.editing.is_some() => {
                    let Some(e) = ctx.editing else {
                        return ToolEvent::None;
                    };
                    let parts: Vec<SubPick> = if ctx.sub.is_empty() {
                        pick_sub(ctx.doc, e, &s).into_iter().collect()
                    } else {
                        ctx.sub.to_vec()
                    };
                    if parts.is_empty() {
                        return ToolEvent::None;
                    }
                    self.geom = Some((e, parts));
                    self.move_base = Some(s.point);
                    ToolEvent::None
                }
                None => {
                    let elems = self.targets(ctx, &s, false);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    self.move_base = Some(s.point);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.move_base = None;
                        self.paste = false;
                        self.geom = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Mirror => {
                if self.move_elems.is_empty() {
                    let elems = self.targets(ctx, &s, false);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    if ctx.selection.is_empty() {
                        return ToolEvent::None;
                    }
                }
                if self.pivot.is_none() {
                    if s.kind == SnapKind::OnEdge && !self.opts.mirror_draw {
                        let edge = edge_at(ctx.doc, &s).filter(|(a, b)| plan_len(*a, *b) >= 1.0);
                        if let Some((a, b)) = edge {
                            return self.commit_mirror(ctx, a, b);
                        }
                    }
                    self.pivot = Some(s.point);
                    return ToolEvent::None;
                }
                match self.mirror_axis(ctx) {
                    Some((a, b)) => self.commit_mirror(ctx, a, b),
                    None => ToolEvent::None,
                }
            }
            ToolKind::Align => match (self.align_ref, self.align_target) {
                (None, _) => match align_pick_at(ctx.doc, &s, false) {
                    Some((r, m)) => {
                        self.align_ref = Some(r);
                        self.align_mark = Some(m);
                        ToolEvent::None
                    }
                    None => ToolEvent::Message("Pick a face or an edge as the reference.".into()),
                },
                (Some(_), None) => {
                    let Some(element) = s.element else {
                        return ToolEvent::None;
                    };
                    match align_pick_at(ctx.doc, &s, true) {
                        Some((r, m)) => {
                            self.align_target = Some((element, r, m));
                            ToolEvent::None
                        }
                        None => ToolEvent::None,
                    }
                }
                (Some(_), Some(_)) => ToolEvent::None,
            },
            ToolKind::Rotate | ToolKind::Scale => match (self.pivot, self.reference) {
                (None, _) => {
                    let elems = self.targets(ctx, &s, self.kind == ToolKind::Scale);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    self.pivot = Some(s.point);
                    ToolEvent::None
                }
                (Some(p), None) => {
                    if s.point.distance_to(p) >= 1.0 {
                        self.reference = Some(s.point);
                    }
                    ToolEvent::None
                }
                (Some(_), Some(_)) => match self.preview(ctx) {
                    Some(c) => {
                        self.pivot = None;
                        self.reference = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
        }
    }

    /// Mirror axis under the cursor: the first point to the cursor, or the
    /// hovered edge before the first point. `None` when shorter than 1 mm in
    /// plan or no elements are picked.
    fn mirror_axis(&self, ctx: &ToolCtx) -> Option<(Point3, Point3)> {
        if self.mirror_elems(ctx).is_empty() {
            return None;
        }
        let s = ctx.snap?;
        let (a, b) = match self.pivot {
            Some(a) => (a, s.point),
            None if s.kind == SnapKind::OnEdge && !self.opts.mirror_draw => edge_at(ctx.doc, &s)?,
            None => return None,
        };
        (plan_len(a, b) >= 1.0).then_some((a, b))
    }

    /// Elements to mirror: those picked, else the selection.
    fn mirror_elems(&self, ctx: &ToolCtx) -> Vec<ElementId> {
        if !self.move_elems.is_empty() {
            return self.move_elems.clone();
        }
        let mut v: Vec<ElementId> = ctx.selection.iter().copied().collect();
        v.sort();
        v.retain(|e| ctx.doc.get(*e).is_some_and(|x| x.geometry().is_some()));
        v
    }

    fn mirror_cmd(&self, ctx: &ToolCtx, start: Point3, end: Point3) -> AnyCommand {
        MirrorElements {
            elements: self.mirror_elems(ctx),
            plane: None,
            axis: Some(MirrorAxis { start, end }),
            copy: ctx.copy || self.opts.copy,
        }
        .into()
    }

    /// The axis is set: the mirrored ghost shows and waits for the
    /// confirming click or Enter.
    fn commit_mirror(&mut self, ctx: &ToolCtx, a: Point3, b: Point3) -> ToolEvent {
        if self.move_elems.is_empty() {
            self.move_elems = self.mirror_elems(ctx);
        }
        self.mirror_set = Some((a, b, ctx.copy || self.opts.copy));
        ToolEvent::None
    }

    /// Commit the waiting Mirror / Align result; Align's Multiple or Ctrl keeps the reference.
    pub fn confirm(&mut self, ctx: &ToolCtx) -> ToolEvent {
        if let Some((a, b, copy)) = self.mirror_set.take() {
            let mut c = self.mirror_cmd(ctx, a, b);
            if let AnyCommand::MirrorElements(m) = &mut c {
                m.copy = copy || ctx.copy;
            }
            self.pivot = None;
            self.move_elems.clear();
            return ToolEvent::Commit(c);
        }
        let Some(c) = self.align_pending_cmd(ctx) else {
            return ToolEvent::None;
        };
        self.align_target = None;
        if !ctx.copy && !self.opts.multiple {
            self.align_ref = None;
            self.align_mark = None;
            self.align_offset = 0.0;
        }
        ToolEvent::Commit(c)
    }

    /// The Align command for the target waiting for confirmation.
    fn align_pending_cmd(&self, ctx: &ToolCtx) -> Option<AnyCommand> {
        let (element, target, _) = self.align_target?;
        self.align_command(ctx, element, target)
    }

    /// Align the element under `s` (its picked edge, face or corner) to
    /// the picked reference.
    fn align_cmd(&self, ctx: &ToolCtx, s: &SnapResult) -> Option<AnyCommand> {
        let element = s.element?;
        let (target, _) = align_pick_at(ctx.doc, s, true)?;
        self.align_command(ctx, element, target)
    }

    /// `align_elements` moving `element` so `target` lies on the picked
    /// reference. An edge reference becomes the plane through the edge
    /// perpendicular to the way from the target to it
    /// ([`align_edge_normal`]).
    fn align_command(
        &self,
        ctx: &ToolCtx,
        element: ElementId,
        target: AlignReference,
    ) -> Option<AnyCommand> {
        let mut reference = self.align_ref?;
        if let Some(d) = reference.direction {
            let n = align_edge_normal(reference.point, d, &target, Some(ctx.ray.dir.as_vec()))?;
            reference = AlignReference {
                point: reference.point,
                normal: Some(n),
                direction: None,
            };
        }
        Some(
            AlignElements {
                elements: vec![element],
                reference,
                target_reference: target,
                offset: Length::from_mm(self.align_offset),
                lock: false,
            }
            .into(),
        )
    }

    fn walls_cmd(&self, ctx: &ToolCtx, points: Vec<Point3>, closed: bool) -> AnyCommand {
        let o = &self.opts;
        let points = if o.wall_offset.abs() > ferro_core::math::tol::VERTEX_TOL {
            let plan: Vec<Point2> = points.iter().map(|p| Point2::new(p.x, p.y)).collect();
            match offset_polyline(&plan, closed, o.wall_offset) {
                Some(moved) if moved.len() == points.len() => moved
                    .iter()
                    .zip(&points)
                    .map(|(q, p)| Point3::new(q.x, q.y, p.z))
                    .collect(),
                _ => points,
            }
        } else {
            points
        };
        CreateWalls {
            points,
            closed,
            level: ctx.level.map(|l| l.0),
            wall_type: o.wall_type,
            height: o.wall_height.map(Length::from_mm),
            top_level: None,
            top_offset: Length::ZERO,
            base_offset: Length::ZERO,
            location_line: o.location_line,
            name: None,
        }
        .into()
    }

    fn floor_cmd(&self, ctx: &ToolCtx, pts: &[Point3]) -> AnyCommand {
        CreateFloor {
            points: pts.iter().map(|p| Point2::new(p.x, p.y)).collect(),
            holes: Vec::new(),
            level: ctx.level.map(|l| l.0),
            offset: Length::from_mm(self.opts.floor_offset),
            floor_type: self.opts.floor_type,
            name: None,
            slope: None,
        }
        .into()
    }

    /// Door / window under the cursor: the hovered wall and the position of
    /// the cursor along it.
    fn opening_cmd(&self, ctx: &ToolCtx) -> Option<AnyCommand> {
        let s = ctx.snap?;
        let e = ctx.doc.get(s.element?)?;
        let w = e.as_wall()?;
        let lay = generate::wall_layout(ctx.doc, e, w).ok()?;
        let (o, d, _) = lay.frame()?;
        let (host, u) = (e.id, (Point2::new(s.point.x, s.point.y) - o).dot(d));
        let kind = if self.kind == ToolKind::Door {
            OpeningKind::Door
        } else {
            OpeningKind::Window
        };
        Some(
            CreateOpening {
                wall: host,
                kind,
                position: Length::from_mm(u.round()),
                width: None,
                height: None,
                sill: None,
                name: None,
            }
            .into(),
        )
    }

    fn close_chain(&mut self, ctx: &ToolCtx, closed: bool) -> ToolEvent {
        let plane = self.plane;
        let ev = match self.kind {
            ToolKind::Wall => {
                if self.poly.len() < 2 || (closed && self.poly.len() < 3) {
                    return ToolEvent::None;
                }
                let pts = std::mem::take(&mut self.poly);
                ToolEvent::Commit(self.walls_cmd(ctx, pts, closed))
            }
            ToolKind::Floor => {
                if self.poly.len() < 3 {
                    return ToolEvent::None;
                }
                let pts = std::mem::take(&mut self.poly);
                ToolEvent::Commit(self.floor_cmd(ctx, &pts))
            }
            _ => {
                let Some(plane) = plane else {
                    return ToolEvent::None;
                };
                match plane.face {
                    // On a face: an open chain splits it; a closed one too.
                    Some((element, face)) if self.poly.len() >= 2 => {
                        let pts = std::mem::take(&mut self.poly);
                        ToolEvent::Commit(
                            ImprintFace {
                                element,
                                face,
                                points: pts,
                                closed,
                            }
                            .into(),
                        )
                    }
                    _ if self.poly.len() >= 3 => {
                        let pts = std::mem::take(&mut self.poly);
                        ToolEvent::Commit(self.shape_cmd(&plane, pts))
                    }
                    _ => return ToolEvent::None,
                }
            }
        };
        self.plane = None;
        ev
    }

    /// Enter pressed with typed text (value control box).
    pub fn typed(&mut self, text: &str, ctx: &ToolCtx) -> Result<ToolEvent, String> {
        if text.trim().is_empty() && self.awaiting_confirm() {
            return Ok(self.confirm(ctx));
        }
        if text.trim().is_empty() {
            return Ok(if self.kind.is_chain() {
                self.close_chain(ctx, false)
            } else {
                ToolEvent::None
            });
        }
        match self.kind {
            ToolKind::Rotate => {
                let rad = crate::units::parse_angle(&ctx.doc.project().settings.units, text)
                    .ok_or("type an angle, e.g. 90 or 90°")?;
                let c = self.pivot.ok_or("click the centre first")?;
                self.pivot = None;
                self.reference = None;
                return Ok(ToolEvent::Commit(
                    RotateElements {
                        elements: self.move_elems.clone(),
                        center: c,
                        angle: Angle::from_rad(rad),
                    }
                    .into(),
                ));
            }
            ToolKind::Mirror => {
                let rad = crate::units::parse_angle(&ctx.doc.project().settings.units, text)
                    .ok_or("type the axis angle, e.g. 45 or 45°")?;
                let a = self
                    .pivot
                    .ok_or("click the first point of the axis first")?;
                let b = a + Vec3::new(rad.cos(), rad.sin(), 0.0) * 1000.0;
                return Ok(self.commit_mirror(ctx, a, b));
            }
            ToolKind::Align => {
                if self.align_ref.is_none() {
                    return Err("click the reference first".into());
                }
                let vals = crate::units::parse_lengths(&ctx.doc.project().settings.units, text)?;
                self.align_offset = vals[0];
                return Ok(ToolEvent::None);
            }
            ToolKind::Scale => {
                let f: f64 = text
                    .trim()
                    .parse()
                    .map_err(|_| "type a factor such as 2 or 0.5")?;
                let c = self.pivot.ok_or("click the fixed point first")?;
                self.pivot = None;
                self.reference = None;
                return Ok(ToolEvent::Commit(
                    ScaleElements {
                        elements: self.move_elems.clone(),
                        center: c,
                        factor: Some(f),
                        factors: None,
                    }
                    .into(),
                ));
            }
            _ => {}
        }
        let vals = crate::units::parse_lengths(&ctx.doc.project().settings.units, text)?;
        match self.kind {
            ToolKind::Rectangle => {
                let first = self.rect_first.ok_or("click the first corner first")?;
                let plane = self.plane.ok_or("click the first corner first")?;
                let (w, d) = match vals.as_slice() {
                    [w, d] => (*w, *d),
                    [s] => (*s, *s),
                    _ => return Err("type width,depth".into()),
                };
                let p = on_plane(ctx, &plane).unwrap_or(first + plane.u + plane.v);
                let (a0, b0) = plane.local(first);
                let (a1, b1) = plane.local(p);
                let sa = if a1 < a0 { -1.0 } else { 1.0 };
                let sb = if b1 < b0 { -1.0 } else { 1.0 };
                let corner = plane.at(a0 + w * sa, b0 + d * sb);
                let cmd = if plane.face.is_none() && plane.is_horizontal() {
                    self.rect_cmd(&plane, first, corner)
                } else {
                    let pts = self
                        .rect_points(&plane, first, corner)
                        .ok_or("size too small")?;
                    self.shape_cmd(&plane, pts.to_vec())
                };
                self.rect_first = None;
                self.plane = None;
                Ok(ToolEvent::Commit(cmd))
            }
            ToolKind::Circle => {
                let c = self.circle_center.ok_or("click the centre first")?;
                let plane = self.plane.ok_or("click the centre first")?;
                self.circle_center = None;
                self.plane = None;
                Ok(ToolEvent::Commit(self.circle_cmd(&plane, c, vals[0])))
            }
            ToolKind::Polygon | ToolKind::Line | ToolKind::Wall | ToolKind::Floor => {
                let last = *self.poly.last().ok_or("click the first point first")?;
                let plane = self.plane.ok_or("click the first point first")?;
                let p = on_plane(ctx, &plane).ok_or("move the cursor to set a direction")?;
                let dir = (p - last)
                    .normalize()
                    .ok_or("move the cursor to set a direction")?;
                self.poly.push(last + dir * vals[0]);
                Ok(ToolEvent::None)
            }
            ToolKind::Section => {
                let s = self.section.take().ok_or("click a face first")?;
                Ok(ToolEvent::Section(SectionPlane {
                    point: s.point - s.normal.as_vec() * vals[0],
                    normal: s.normal,
                }))
            }
            ToolKind::PushPull => {
                let d = self.drag.take().ok_or("click a face first")?;
                self.last_push = Some(vals[0]);
                Ok(ToolEvent::Commit(
                    PushPullFace {
                        element: d.element,
                        face: d.face,
                        distance: Length::from_mm(vals[0]),
                    }
                    .into(),
                ))
            }
            ToolKind::Offset => {
                let o = self.offset.take().ok_or("click a face first")?;
                Ok(ToolEvent::Commit(
                    OffsetFace {
                        element: o.element,
                        face: o.face,
                        distance: Length::from_mm(vals[0]),
                    }
                    .into(),
                ))
            }
            ToolKind::Move => {
                let base = self.move_base.ok_or("click a base point first")?;
                let t = self
                    .move_target(ctx)
                    .ok_or("move the cursor to set a direction")?;
                let dir = (t - base)
                    .normalize()
                    .ok_or("move the cursor to set a direction")?;
                let cmd = self.move_cmd(ctx, dir * vals[0]);
                self.move_base = None;
                self.geom = None;
                Ok(ToolEvent::Commit(cmd))
            }
            _ => Ok(ToolEvent::None),
        }
    }

    /// Lines to draw: the chain being drawn, the rubber band to the cursor,
    /// move / rotate / scale guides.
    pub fn rubber_band(&self, ctx: &ToolCtx) -> Vec<(Point3, Point3)> {
        let mut segs = Vec::new();
        for w in self.poly.windows(2) {
            segs.push((w[0], w[1]));
        }
        if let (Some(l), true, Some(plane)) = (self.poly.last(), self.kind.is_chain(), self.plane) {
            let p = if self.pending_face_of.is_some() {
                ctx.snap.map(|s| s.point)
            } else {
                on_plane(ctx, &plane)
            };
            if let Some(p) = p {
                segs.push((*l, p));
            }
        }
        if let (ToolKind::Move, Some(b)) = (self.kind, self.move_base) {
            if let Some(t) = self.move_target(ctx) {
                segs.push((b, t));
            }
        }
        if let Some(c) = self.pivot {
            if let Some(r) = self.reference {
                segs.push((c, r));
            }
            if let Some(p) = ctx.snap.map(|s| s.point) {
                segs.push((c, p));
            }
        }
        if let Some(a) = self.tape {
            if let Some(p) = ctx.snap.map(|s| s.point) {
                segs.push((a, p));
            }
        }
        if let (1, Some(plane)) = (self.arc.len(), self.plane) {
            let p = if self.pending_face_of.is_some() {
                ctx.snap.map(|s| s.point)
            } else {
                on_plane(ctx, &plane)
            };
            if let Some(p) = p {
                segs.push((self.arc[0], p));
            }
        }
        if let (Some(c), Some(plane)) = (self.circle_center, self.plane) {
            if let Some(p) = on_plane(ctx, &plane) {
                segs.push((c, p));
            }
        }
        segs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_pass_through_the_bulge_point() {
        let pl = DrawPlane::horizontal(0.0, None);
        let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
        let near = |a: Point3, b: Point3| a.distance_to(b) < 1e-6;
        // Half circle above the chord, and below it.
        for m in [p(0.0, 1000.0), p(0.0, -1000.0)] {
            let pts = arc_points(&pl, p(-1000.0, 0.0), p(1000.0, 0.0), m).unwrap();
            assert!(near(pts[0], p(-1000.0, 0.0)) && near(*pts.last().unwrap(), p(1000.0, 0.0)));
            assert!(pts.iter().any(|q| near(*q, m)));
            assert!(pts
                .iter()
                .all(|q| (q.distance_to(p(0.0, 0.0)) - 1000.0).abs() < 1e-6));
        }
        // Major arc: the apex is 3000 from the chord wherever along it `m` is.
        let pts = arc_points(&pl, p(-1000.0, 0.0), p(1000.0, 0.0), p(700.0, 3000.0)).unwrap();
        assert!(pts.iter().any(|q| near(*q, p(0.0, 3000.0))));
        // Wider than the chord (radius 1667), never below it.
        assert!(pts.iter().any(|q| q.x > 1600.0) && pts.iter().all(|q| q.y > -1e-6));
        // Shallow bulge still gives a few segments; a straight line gives none.
        assert!(arc_points(&pl, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.01))
            .is_some_and(|v| v.len() >= 3));
        assert!(arc_points(&pl, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.0)).is_none());
        assert!(arc_points(&pl, p(0.0, 0.0), p(0.0, 0.0), p(500.0, 50.0)).is_none());
    }

    #[test]
    fn solid_tools_pick_the_target_then_the_other() {
        use ferro_core::model::RelationshipKind;
        match solid_command(ToolKind::CutGeometry, ElementId(1), ElementId(2)) {
            AnyCommand::CreateRelationship(c) => {
                assert_eq!(c.kind, RelationshipKind::Cut);
                assert_eq!(c.elements, [ElementId(2), ElementId(1)], "[cutter, cut]");
                assert_eq!(c.phase, None);
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            solid_command(ToolKind::Subtract, ElementId(1), ElementId(2)),
            AnyCommand::SubtractForms(SubtractForms {
                target: ElementId(1),
                cutter: ElementId(2),
                keep_cutter: false
            })
        ));
        assert!(matches!(
            solid_command(ToolKind::Unite, ElementId(1), ElementId(2)),
            AnyCommand::UniteForms(UniteForms {
                target: ElementId(1),
                other: ElementId(2),
                keep_other: false
            })
        ));
        assert!(matches!(
            solid_command(ToolKind::Intersect, ElementId(1), ElementId(2)),
            AnyCommand::IntersectForms(IntersectForms {
                target: ElementId(1),
                other: ElementId(2),
                ..
            })
        ));
        assert!(ToolKind::ALL.iter().filter(|k| k.is_solid()).count() == 7);
        let t = ToolState::new(ToolKind::Unite);
        assert!(!t.is_active());
        assert!(t.hint().contains("keep"));
    }

    #[test]
    fn join_tools_create_unjoin_and_switch_the_pair_row() {
        use ferro_core::model::RelationshipKind;
        use ferro_core::ops::{ExecContext, SequentialIds};
        let mut s =
            ferro_core::Session::new(Document::new("Joins"), Box::new(SequentialIds::new(1)));
        let mut boxed = |x: f64| {
            let args = serde_json::json!({"origin": [x, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
            let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
            let o = s.execute(cmd, &ExecContext::user()).unwrap();
            serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap()
        };
        let (a, b) = (boxed(0.0), boxed(500.0));
        // Nothing joined yet: unjoin / switch explain instead of failing.
        assert!(join_command(ToolKind::UnjoinGeometry, a, b, s.doc()).is_err());
        let join = join_command(ToolKind::JoinGeometry, a, b, s.doc()).unwrap();
        match &join {
            AnyCommand::CreateRelationship(c) => {
                assert_eq!(c.kind, RelationshipKind::Join);
                assert_eq!(c.elements, [a, b], "the first pick wins");
            }
            other => panic!("{other:?}"),
        }
        s.execute(join, &ExecContext::user()).unwrap();
        // Picked in either order, the pair's row is found.
        assert!(matches!(
            join_command(ToolKind::SwitchJoinOrder, b, a, s.doc()).unwrap(),
            AnyCommand::SetRelationship(r) if r.reverse
        ));
        assert!(matches!(
            join_command(ToolKind::UnjoinGeometry, a, b, s.doc()).unwrap(),
            AnyCommand::DeleteRelationship(_)
        ));
        let t = ToolState::new(ToolKind::JoinGeometry);
        assert!(t.hint().contains("wins"));
    }

    /// A context with a snap at `point` of `kind` on `element`.
    fn ctx_at<'a>(
        doc: &'a Document,
        sel: &'a HashSet<ElementId>,
        snap: SnapResult,
        copy: bool,
    ) -> ToolCtx<'a> {
        ToolCtx {
            doc,
            snap: Some(snap),
            ray: Ray {
                origin: Point3::new(0.0, 0.0, 10_000.0),
                dir: -UnitVec3::Z,
            },
            selection: sel,
            level: None,
            copy,
            near_first_px: None,
            material: None,
            editing: None,
            sub: &[],
        }
    }

    fn snap(point: Point3, kind: SnapKind, element: Option<ElementId>) -> SnapResult {
        SnapResult {
            point,
            kind,
            element,
            face: None,
            normal: None,
            edge_dir: None,
        }
    }

    fn box_session() -> (ferro_core::Session, ElementId) {
        use ferro_core::ops::{ExecContext, SequentialIds};
        let mut s = ferro_core::Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let args =
            serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
        let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
        let o = s.execute(cmd, &ExecContext::user()).unwrap();
        let id = serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap();
        (s, id)
    }

    #[test]
    fn mirror_picks_the_element_then_two_axis_points_and_ctrl_copies() {
        let (s, bx) = box_session();
        let none = HashSet::new();
        let mut t = ToolState::new(ToolKind::Mirror);
        let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
        // Nothing selected: the first click picks the element under it.
        let ev = t.click(
            &ctx_at(
                s.doc(),
                &none,
                snap(p(500.0, 500.0), SnapKind::OnFace, Some(bx)),
                false,
            ),
            false,
        );
        assert!(matches!(ev, ToolEvent::None) && t.is_active());
        t.click(
            &ctx_at(
                s.doc(),
                &none,
                snap(p(2000.0, 0.0), SnapKind::Ground, None),
                false,
            ),
            false,
        );
        let c = ctx_at(
            s.doc(),
            &none,
            snap(p(2000.0, 1000.0), SnapKind::Ground, None),
            true,
        );
        assert!(t.measurement(&c).contains("90"));
        assert!(matches!(t.click(&c, false), ToolEvent::None));
        assert!(
            t.awaiting_confirm(),
            "the ghost waits for a confirming click"
        );
        let away = ctx_at(
            s.doc(),
            &none,
            snap(p(9000.0, 9000.0), SnapKind::Ground, None),
            false,
        );
        match t.click(&away, false) {
            ToolEvent::Commit(AnyCommand::MirrorElements(m)) => {
                assert_eq!(m.elements, [bx]);
                assert!(m.copy, "Ctrl copies");
                let a = m.axis.expect("axis");
                assert!(a.start.distance_to(p(2000.0, 0.0)) < 1e-9);
                assert!(a.end.distance_to(p(2000.0, 1000.0)) < 1e-9);
            }
            _ => panic!("expected a mirror"),
        }
        assert!(!t.is_active());
    }

    #[test]
    fn mirror_about_a_picked_edge_with_a_selection() {
        let (s, bx) = box_session();
        let sel: HashSet<ElementId> = [bx].into_iter().collect();
        let mut t = ToolState::new(ToolKind::Mirror);
        // On the box's top edge x = 1000: one click mirrors about it.
        let e = snap(
            Point3::new(1000.0, 400.0, 1000.0),
            SnapKind::OnEdge,
            Some(bx),
        );
        let c = ctx_at(s.doc(), &sel, e, false);
        assert!(matches!(t.preview(&c), Some(AnyCommand::MirrorElements(_))));
        assert_eq!(t.marks(&c).len(), 1, "the hovered edge is highlighted");
        assert!(matches!(t.click(&c, false), ToolEvent::None));
        // Esc drops the axis and keeps the command; the edge picks again.
        assert!(t.cancel_pending());
        assert!(!t.awaiting_confirm() && t.is_active());
        assert!(matches!(t.click(&c, false), ToolEvent::None));
        assert!(matches!(t.marks(&c)[..], [(RefMark::Edge(..), true)]));
        match t.typed("", &c) {
            Ok(ToolEvent::Commit(AnyCommand::MirrorElements(m))) => {
                let a = m.axis.expect("axis");
                assert!((a.start.x - 1000.0).abs() < 1e-9 && (a.end.x - 1000.0).abs() < 1e-9);
                assert!(!m.copy);
            }
            _ => panic!("Enter confirms the mirror"),
        }
        // A vertical edge has no axis in plan: it starts a drawn axis instead.
        let v = snap(
            Point3::new(1000.0, 1000.0, 500.0),
            SnapKind::OnEdge,
            Some(bx),
        );
        assert!(matches!(
            t.click(&ctx_at(s.doc(), &sel, v, false), false),
            ToolEvent::None
        ));
        assert!(t.pivot.is_some());
    }

    #[test]
    fn mirror_options_copy_and_draw_axis() {
        let (s, bx) = box_session();
        let sel: HashSet<ElementId> = [bx].into_iter().collect();
        let mut t = ToolState::new(ToolKind::Mirror);
        t.opts.copy = true;
        t.opts.mirror_draw = true;
        // Draw axis: an edge is not picked, it gives the first point.
        let e = snap(
            Point3::new(1000.0, 400.0, 1000.0),
            SnapKind::OnEdge,
            Some(bx),
        );
        let c = ctx_at(s.doc(), &sel, e, false);
        assert!(t.preview(&c).is_none());
        assert!(matches!(t.click(&c, false), ToolEvent::None));
        assert!(t.pivot.is_some());
        let end = snap(Point3::new(1000.0, 2000.0, 1000.0), SnapKind::Ground, None);
        t.click(&ctx_at(s.doc(), &sel, end, false), false);
        match t.click(&ctx_at(s.doc(), &sel, end, false), false) {
            ToolEvent::Commit(AnyCommand::MirrorElements(m)) => {
                assert!(m.copy, "the Copy option copies without Ctrl");
            }
            _ => panic!("expected a mirror"),
        }
        assert_eq!(
            ToolKind::Mirror.options(),
            &[ToolOption::Copy, ToolOption::MirrorAxis]
        );
    }

    #[test]
    fn align_multiple_keeps_the_reference() {
        let (s, bx) = box_session();
        let none = HashSet::new();
        let mut t = ToolState::new(ToolKind::Align);
        t.opts.multiple = true;
        let mut face = snap(
            Point3::new(1000.0, 500.0, 500.0),
            SnapKind::OnFace,
            Some(bx),
        );
        face.normal = Some(UnitVec3::X);
        t.click(&ctx_at(s.doc(), &none, face, false), false);
        let edge = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
        t.click(&ctx_at(s.doc(), &none, edge, false), false);
        assert!(matches!(
            t.click(&ctx_at(s.doc(), &none, edge, false), false),
            ToolEvent::Commit(AnyCommand::AlignElements(_))
        ));
        assert!(t.is_active(), "Multiple keeps the reference");
        assert!(ToolKind::Align.repeats(&t.opts));
    }

    #[test]
    fn align_picks_a_reference_face_then_a_target_edge() {
        let (s, bx) = box_session();
        let none = HashSet::new();
        let mut t = ToolState::new(ToolKind::Align);
        // A bare corner is no reference.
        let corner = snap(Point3::new(0.0, 0.0, 0.0), SnapKind::Endpoint, Some(bx));
        assert!(matches!(
            t.click(&ctx_at(s.doc(), &none, corner, false), false),
            ToolEvent::Message(_)
        ));
        let mut face = snap(
            Point3::new(1000.0, 500.0, 500.0),
            SnapKind::OnFace,
            Some(bx),
        );
        face.normal = Some(UnitVec3::X);
        t.click(&ctx_at(s.doc(), &none, face, false), false);
        assert!(t.is_active());
        assert!(t.typed("50", &ctx_at(s.doc(), &none, face, false)).is_ok());
        let edge = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
        let ec = ctx_at(s.doc(), &none, edge, false);
        let marks = t.marks(&ec);
        assert!(marks[0].1, "the picked reference stays highlighted");
        assert!(
            matches!(marks.last(), Some((RefMark::Edge(..), false))),
            "the hovered target edge is highlighted: {marks:?}"
        );
        assert!(matches!(t.click(&ec, false), ToolEvent::None));
        assert!(
            t.awaiting_confirm(),
            "the ghost waits; nothing is committed yet"
        );
        let (from, to) = t.align_arrow(&ec).expect("an arrow of the motion");
        assert!((to.x - from.x - 1050.0).abs() < 1e-9);
        match t.click(&ec, false) {
            ToolEvent::Commit(AnyCommand::AlignElements(a)) => {
                assert_eq!(a.elements, [bx]);
                assert!(!a.lock);
                assert!((a.offset.mm() - 50.0).abs() < 1e-9);
                assert!(a.target_reference.direction.is_some());
                let v = a.vector().expect("parallel");
                assert!((v.x - 1050.0).abs() < 1e-9);
            }
            _ => panic!("expected an align"),
        }
        assert!(!t.is_active(), "without Ctrl the reference is dropped");
    }

    #[test]
    fn value_box_parsing() {
        use crate::units::parse_lengths;
        let u = ferro_core::model::project_settings::ProjectUnits::default();
        assert_eq!(parse_lengths(&u, "4000,3000"), Ok(vec![4000.0, 3000.0]));
        assert_eq!(parse_lengths(&u, "4m; 3m"), Ok(vec![4000.0, 3000.0]));
        assert!(parse_lengths(&u, "abc").is_err());
        assert!(parse_lengths(&u, "  ").is_err());
    }

    #[test]
    fn face_planes_have_a_right_handed_frame() {
        for n in [Vec3::Z, Vec3::X, -Vec3::Y, Vec3::new(1.0, 1.0, 1.0)] {
            let n = n.normalize().unwrap();
            let p = DrawPlane::on_face(Point3::new(1.0, 2.0, 3.0), n, None);
            assert!(p.u.dot(n.as_vec()).abs() < 1e-12);
            assert!((p.u.cross(p.v) - n.as_vec()).length() < 1e-12);
            let q = p.at(10.0, 20.0);
            let (a, b) = p.local(q);
            assert!((a - 10.0).abs() < 1e-9 && (b - 20.0).abs() < 1e-9);
        }
    }

    #[test]
    fn offset_distance_is_to_the_nearest_edge() {
        let plane = DrawPlane::horizontal(0.0, None);
        let sq = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 1000.0, 0.0),
        ];
        assert!(
            (distance_to_boundary(&plane, Point3::new(100.0, 500.0, 0.0), &sq) - 100.0).abs()
                < 1e-9
        );
    }

    #[test]
    fn offset_polyline_mitres_corners_to_the_left() {
        // Open L drawn up then right: left is -x on the first leg, +y on the second.
        let pts = [
            Point2::new(0.0, 0.0),
            Point2::new(0.0, 1000.0),
            Point2::new(1000.0, 1000.0),
        ];
        let o = offset_polyline(&pts, false, 100.0).unwrap();
        assert!(o[0].is_almost_equal(Point2::new(-100.0, 0.0)), "{o:?}");
        assert!(o[1].is_almost_equal(Point2::new(-100.0, 1100.0)), "{o:?}");
        assert!(o[2].is_almost_equal(Point2::new(1000.0, 1100.0)), "{o:?}");
        // A clockwise square grows outwards.
        let sq = [
            Point2::new(0.0, 0.0),
            Point2::new(0.0, 1000.0),
            Point2::new(1000.0, 1000.0),
            Point2::new(1000.0, 0.0),
        ];
        let o = offset_polyline(&sq, true, 50.0).unwrap();
        assert!(o[0].is_almost_equal(Point2::new(-50.0, -50.0)), "{o:?}");
        assert!(o[2].is_almost_equal(Point2::new(1050.0, 1050.0)), "{o:?}");
        // Negative goes the other way.
        let o = offset_polyline(&sq, true, -50.0).unwrap();
        assert!(o[0].is_almost_equal(Point2::new(50.0, 50.0)), "{o:?}");
    }

    #[test]
    fn offset_polyline_degenerate_and_tolerance_edge() {
        use ferro_core::math::tol::VERTEX_TOL;
        assert!(offset_polyline(&[], false, 10.0).is_none());
        assert!(offset_polyline(&[Point2::new(1.0, 1.0)], false, 10.0).is_none());
        // Two points within the tolerance are one point.
        let near = [Point2::new(0.0, 0.0), Point2::new(VERTEX_TOL * 0.5, 0.0)];
        assert!(offset_polyline(&near, false, 10.0).is_none());
        // Just beyond it they make a segment.
        let apart = [Point2::new(0.0, 0.0), Point2::new(VERTEX_TOL * 2.0, 0.0)];
        let o = offset_polyline(&apart, false, 10.0).unwrap();
        assert!((o[0].y - 10.0).abs() < 1e-9 && (o[1].y - 10.0).abs() < 1e-9);
        // Collinear middle point and a duplicate: plain shift, no blow-up.
        let line = [
            Point2::new(0.0, 0.0),
            Point2::new(500.0, 0.0),
            Point2::new(500.0, 0.0),
            Point2::new(1000.0, 0.0),
        ];
        let o = offset_polyline(&line, false, 20.0).unwrap();
        assert_eq!(o.len(), 3);
        assert!(o.iter().all(|p| (p.y - 20.0).abs() < 1e-9), "{o:?}");
        // Zero distance returns the points.
        let o = offset_polyline(&line, false, 0.0).unwrap();
        assert!(o[2].is_almost_equal(Point2::new(1000.0, 0.0)));
    }

    #[test]
    fn constrain_keeps_the_largest_component() {
        let v = constrained(Vec3::new(30.0, -400.0, 10.0));
        assert_eq!((v.x, v.y, v.z), (0.0, -400.0, 0.0));
        let v = constrained(Vec3::new(5.0, 5.0, 1.0));
        assert_eq!((v.x, v.y, v.z), (5.0, 0.0, 0.0));
        let v = constrained(Vec3::ZERO);
        assert_eq!(v.length(), 0.0);
    }

    #[test]
    fn commands_end_after_one_use_unless_chain_or_multiple() {
        let mut o = ToolOptions::default();
        assert!(ToolKind::Select.repeats(&o));
        assert!(!ToolKind::Wall.repeats(&o));
        assert!(!ToolKind::Move.repeats(&o));
        assert!(!ToolKind::Rectangle.repeats(&o));
        o.chain = true;
        assert!(ToolKind::Wall.repeats(&o) && ToolKind::Line.repeats(&o));
        assert!(!ToolKind::Move.repeats(&o), "Chain is not Multiple");
        o.multiple = true;
        assert!(ToolKind::Move.repeats(&o) && ToolKind::Door.repeats(&o));
        assert!(!ToolKind::Rectangle.repeats(&o), "no option, no repeat");
        for k in ToolKind::ALL {
            if k != ToolKind::Select {
                assert!(ToolState::new(k).prompt().contains("Esc: cancel"));
            }
        }
    }

    /// A target point with an optional face normal.
    fn tr(point: Point3, normal: Option<Vec3>) -> AlignReference {
        AlignReference {
            point,
            normal,
            direction: None,
        }
    }

    #[test]
    fn align_edge_direction_is_the_perpendicular_from_the_target() {
        let close = |v: Vec3, x: f64, y: f64, z: f64| {
            (v.x - x).abs() < 1e-9 && (v.y - y).abs() < 1e-9 && (v.z - z).abs() < 1e-9
        };
        let plan = Some(-Vec3::Z);
        // Plan: an edge along y at x = 0; a target at x = 500, higher up,
        // moves only in plan (Revit: the work plane), towards the edge.
        let n = align_edge_normal(
            Point3::new(0.0, 0.0, 0.0),
            Vec3::Y * 3.0,
            &tr(Point3::new(500.0, 200.0, 2700.0), None),
            plan,
        )
        .unwrap();
        assert!(close(n, -1.0, 0.0, 0.0), "{n:?}");
        // A diagonal edge at 30°: the normal is perpendicular to it.
        let d = Vec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0);
        let n = align_edge_normal(
            Point3::ORIGIN,
            d,
            &tr(Point3::new(0.0, 1000.0, 0.0), None),
            plan,
        )
        .unwrap();
        assert!(n.dot(d).abs() < 1e-12 && (n.length() - 1.0).abs() < 1e-12);
        // 3D: a horizontal edge straight above the target aligns heights.
        let n = align_edge_normal(
            Point3::new(0.0, 0.0, 3000.0),
            Vec3::X,
            &tr(Point3::new(500.0, 0.0, 1000.0), None),
            Some(Vec3::new(-1.0, -1.0, -1.0)),
        )
        .unwrap();
        assert!(close(n, 0.0, 0.0, 1.0), "{n:?}");
        // A vertical reference edge (refused before): horizontal motion.
        let n = align_edge_normal(
            Point3::new(1000.0, 0.0, 0.0),
            Vec3::Z,
            &tr(Point3::new(0.0, 0.0, 500.0), None),
            Some(Vec3::new(-1.0, -1.0, -1.0)),
        )
        .unwrap();
        assert!(close(n, 1.0, 0.0, 0.0), "{n:?}");
        // A target face perpendicular to the edge slides along its normal.
        let n = align_edge_normal(
            Point3::ORIGIN,
            Vec3::Y,
            &tr(Point3::new(400.0, 300.0, 0.0), Some(Vec3::X * 2.0)),
            None,
        )
        .unwrap();
        assert!(close(n, 1.0, 0.0, 0.0));
    }

    #[test]
    fn align_edge_direction_degenerate_and_tolerance_edge() {
        use ferro_core::math::tol::VERTEX_TOL;
        // Zero direction: no plane.
        assert!(
            align_edge_normal(Point3::ORIGIN, Vec3::ZERO, &tr(Point3::ORIGIN, None), None)
                .is_none()
        );
        // Target on the line: a plane through it all the same (no motion).
        let n = align_edge_normal(
            Point3::ORIGIN,
            Vec3::X,
            &tr(Point3::new(700.0, 0.0, 0.0), None),
            None,
        )
        .unwrap();
        assert!(n.dot(Vec3::X).abs() < 1e-12);
        let v =
            align_edge_normal(Point3::ORIGIN, Vec3::Z, &tr(Point3::ORIGIN, None), None).unwrap();
        assert!(v.dot(Vec3::Z).abs() < 1e-12, "vertical edge, target on it");
        // Within VERTEX_TOL of the line counts as on it; twice off does not.
        let near = align_edge_normal(
            Point3::ORIGIN,
            Vec3::X,
            &tr(Point3::new(0.0, VERTEX_TOL * 0.5, 0.0), None),
            Some(-Vec3::Z),
        )
        .unwrap();
        let off = align_edge_normal(
            Point3::ORIGIN,
            Vec3::X,
            &tr(Point3::new(0.0, VERTEX_TOL * 2.0, 0.0), None),
            Some(-Vec3::Z),
        )
        .unwrap();
        assert!(near.dot(Vec3::X).abs() < 1e-12);
        assert!((off.y + 1.0).abs() < 1e-12, "{off:?}");
        // A target face not perpendicular to the edge is not used.
        let n = align_edge_normal(
            Point3::ORIGIN,
            Vec3::Y,
            &tr(Point3::new(400.0, 0.0, 0.0), Some(Vec3::Y)),
            Some(-Vec3::Z),
        )
        .unwrap();
        assert!((n.x + 1.0).abs() < 1e-12);
    }

    #[test]
    fn align_to_an_edge_moves_the_target_edge_onto_it_in_plan() {
        let (s, bx) = box_session();
        let none = HashSet::new();
        let mut t = ToolState::new(ToolKind::Align);
        // Reference: the vertical edge at (1000, 1000) of the box itself.
        let r = snap(
            Point3::new(1000.0, 1000.0, 500.0),
            SnapKind::OnEdge,
            Some(bx),
        );
        let mut c = ctx_at(s.doc(), &none, r, false);
        t.click(&c, false);
        // Target: the box's top edge along y at x = 0 (plan view ray).
        let e = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
        c.snap = Some(e);
        let Some(AnyCommand::AlignElements(a)) = t.preview(&c) else {
            panic!("a ghost of the align");
        };
        let v = a.vector().expect("parallel");
        assert!((v.x - 1000.0).abs() < 1e-9 && v.y.abs() < 1e-9 && v.z.abs() < 1e-9);
    }
}

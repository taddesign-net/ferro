//! The MEP routing tools (ADR 0019 §12, amendment 2): Pipe, Duct, Cable
//! Tray, Conduit, Flex Pipe and Flex Duct. They run on the drawing-method
//! engine (`method.rs`): the picks become one `create_<noun>` command whose
//! preview, run on a copy of the document, shows the run with its fittings
//! (preview = execute). This module supplies the methods, the Options Bar
//! values, the connector and curve-body picks, the typed fields (`d=`,
//! `w=`, `h=`, `o=`, `s=`, `t=`) and the routing rules that turn picks into
//! run points: an approach along a family connector's axis, a drop onto a
//! curve body in plan, collinear picks merged.

use super::method::{DrawingMethod, MethodInput, Pick, PickRule, PlaneRule};
use super::{ToolCtx, ToolEvent, ToolKind, ToolState};
use ferro_core::geom::Curve;
use ferro_core::math::tol::{ANGLE_TOL, SHORT_CURVE_TOL, VERTEX_TOL};
use ferro_core::model::mep::{
    connectors_of, Connector, ConnectorDomain, ConnectorShape, HorizontalJustification, MepSize,
    VerticalJustification, WidthHeight,
};
use ferro_core::model::{Category, Document, ElementBody, ElementId};
use ferro_core::ops::mep_commands::{
    ConnectorRef, CreateCableTray, CreateConduit, CreateDuct, CreateFlexArgs, CreateFlexDuct,
    CreateFlexPipe, CreatePipe, CreateRunArgs, SlopeDirection,
};
use ferro_core::{Angle, AnyCommand, Point3, Vec3};
use ferro_snap::SnapKind;

use PlaneRule::{Inferred as I, Vertical as V, WorkPlane as W};

type Built = Result<Option<Vec<AnyCommand>>, String>;

/// One of the six MEP routing tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MepTool {
    Pipe,
    Duct,
    CableTray,
    Conduit,
    FlexPipe,
    FlexDuct,
}

impl MepTool {
    /// Every MEP tool, in [`MepTool::index`] order.
    pub const ALL: [MepTool; 6] = [
        MepTool::Pipe,
        MepTool::Duct,
        MepTool::CableTray,
        MepTool::Conduit,
        MepTool::FlexPipe,
        MepTool::FlexDuct,
    ];

    /// The MEP tool a tool kind is, if it is one.
    pub fn of(kind: ToolKind) -> Option<MepTool> {
        Some(match kind {
            ToolKind::Pipe => MepTool::Pipe,
            ToolKind::Duct => MepTool::Duct,
            ToolKind::CableTray => MepTool::CableTray,
            ToolKind::Conduit => MepTool::Conduit,
            ToolKind::FlexPipe => MepTool::FlexPipe,
            ToolKind::FlexDuct => MepTool::FlexDuct,
            _ => return None,
        })
    }

    /// Position in [`MepTool::ALL`] and in `ToolOptions::mep`.
    pub fn index(self) -> usize {
        self as usize
    }

    /// The category of the curves this tool draws.
    pub fn category(self) -> Category {
        match self {
            MepTool::Pipe => Category::PipeCurves,
            MepTool::Duct => Category::DuctCurves,
            MepTool::CableTray => Category::CableTrays,
            MepTool::Conduit => Category::Conduits,
            MepTool::FlexPipe => Category::FlexPipeCurves,
            MepTool::FlexDuct => Category::FlexDuctCurves,
        }
    }

    /// The connector domain the tool connects to.
    pub fn domain(self) -> ConnectorDomain {
        ferro_core::model::mep::curve::domain_of(self.category())
    }

    /// Flex tools draw one interpolated curve instead of a run.
    pub fn is_flex(self) -> bool {
        matches!(self, MepTool::FlexPipe | MepTool::FlexDuct)
    }

    /// Pipes, ducts and flex carry a system type; trays and conduits do not.
    pub fn has_system(self) -> bool {
        !matches!(self, MepTool::CableTray | MepTool::Conduit)
    }

    /// Rigid pipes and ducts may slope (ADR 0019 §8 `ferro.mep.slope`).
    pub fn has_slope(self) -> bool {
        matches!(self, MepTool::Pipe | MepTool::Duct)
    }

    /// Default middle elevation above the level, mm.
    fn default_offset(self) -> f64 {
        match self {
            MepTool::Duct | MepTool::CableTray | MepTool::FlexDuct => 3000.0,
            _ => 2700.0,
        }
    }
}

/// Slope of a run in the Options Bar (Revit *Slope off / up / down*).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlopeMode {
    #[default]
    Off,
    Up,
    Down,
}

/// The Options Bar values of one MEP tool (app state, never saved).
/// Lengths mm, angles radians.
#[derive(Debug, Clone, PartialEq)]
pub struct MepOptions {
    /// Curve type; `None` = the category's default type.
    pub curve_type: Option<ElementId>,
    /// System type (pipes, ducts, flex); `None` = undefined.
    pub system_type: Option<ElementId>,
    /// Section size; `None` = the type's default size.
    pub size: Option<MepSize>,
    /// Middle elevation: offset of the run's centre line from the level, mm.
    pub offset: f64,
    pub slope: SlopeMode,
    /// Slope angle to the horizontal, radians (shown as a percentage).
    pub slope_angle: f64,
    pub horizontal: HorizontalJustification,
    pub vertical: VerticalJustification,
    /// A run started on a connector takes its size.
    pub inherit_size: bool,
    /// A run started on a connector or a curve stays at its elevation.
    pub inherit_elevation: bool,
}

impl MepOptions {
    /// The defaults of one tool.
    pub fn for_tool(t: MepTool) -> MepOptions {
        MepOptions {
            curve_type: None,
            system_type: None,
            size: None,
            offset: t.default_offset(),
            slope: SlopeMode::Off,
            slope_angle: 0.01f64.atan(),
            horizontal: HorizontalJustification::Center,
            vertical: VerticalJustification::Middle,
            inherit_size: true,
            inherit_elevation: true,
        }
    }
}

/// The Options Bar values of every MEP tool, by [`MepTool::index`].
pub fn default_options() -> [MepOptions; 6] {
    MepTool::ALL.map(MepOptions::for_tool)
}

// ------------------------------------------------------------- methods

const CHAIN: PickRule = PickRule::Chain {
    min: 2,
    region: false,
};

/// How a rigid run method turns picks into points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Plan at the middle elevation; picks at another height drop in plan.
    Plan,
    /// Free 3D: every pick keeps its height.
    Free,
    /// As `Free`, but the first pick must be an open connector.
    FromConnector,
    /// A vertical run: the second pick only sets the top.
    Riser,
}

macro_rules! rigid_methods {
    ($name:ident, $tool:expr, $n:literal) => {
        #[doc = concat!("The ", $n, " tool's methods in Tab order (ADR 0019 §12 and amendment 2).")]
        pub static $name: [DrawingMethod; 4] = [
            DrawingMethod {
                key: concat!($n, ".chain"),
                label: "Plan at offset (Revit)",
                picks: CHAIN,
                plane: &[W],
                prompts: &[
                    "Click the start (a + connector or a curve inherits it; o= sets the middle elevation).",
                    "Click the next point; o= adds a riser here; finish (FE, Enter, double-click). Esc cancels.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_run($tool, Way::Plan, i)
                    }
                    b
                },
            },
            DrawingMethod {
                key: concat!($n, ".points_3d"),
                label: "Point to point 3D",
                picks: CHAIN,
                plane: &[I],
                prompts: &[
                    "Click the start in 3D (empty space: the middle elevation).",
                    "Click the next point in 3D (Shift locks the direction, ↑ a riser); finish with FE or Enter.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_run($tool, Way::Free, i)
                    }
                    b
                },
            },
            DrawingMethod {
                key: concat!($n, ".riser"),
                label: "Vertical riser",
                picks: PickRule::Fixed(2),
                plane: &[W, V],
                prompts: &[
                    "Click the foot of the riser (or a + connector).",
                    "Click the top, type o= for its elevation, or type a length.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_run($tool, Way::Riser, i)
                    }
                    b
                },
            },
            DrawingMethod {
                key: concat!($n, ".from_connector"),
                label: "From connector",
                picks: CHAIN,
                plane: &[I],
                prompts: &[
                    "Click an open + connector: size, elevation and system are inherited.",
                    "Click the next point in 3D; finish with FE or Enter.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_run($tool, Way::FromConnector, i)
                    }
                    b
                },
            },
        ];
    };
}

rigid_methods!(PIPE, MepTool::Pipe, "pipe");
rigid_methods!(DUCT, MepTool::Duct, "duct");
rigid_methods!(CABLE_TRAY, MepTool::CableTray, "cable_tray");
rigid_methods!(CONDUIT, MepTool::Conduit, "conduit");

macro_rules! flex_methods {
    ($name:ident, $tool:expr, $n:literal) => {
        #[doc = concat!("The ", $n, " tool's method (ADR 0019 §12.2).")]
        pub static $name: [DrawingMethod; 1] = [DrawingMethod {
            key: concat!($n, ".points"),
            label: "Spline through points",
            picks: CHAIN,
            plane: &[I],
            prompts: &[
                "Click the start (a + connector sets the end direction).",
                "Click the next point of the spline; finish with FE or Enter.",
            ],
            build: {
                fn b(i: &MethodInput) -> Built {
                    build_flex($tool, i)
                }
                b
            },
        }];
    };
}

flex_methods!(FLEX_PIPE, MepTool::FlexPipe, "flex_pipe");
flex_methods!(FLEX_DUCT, MepTool::FlexDuct, "flex_duct");

/// The methods of an MEP tool kind; empty for other tools.
pub fn methods_of(kind: ToolKind) -> &'static [DrawingMethod] {
    match MepTool::of(kind) {
        Some(MepTool::Pipe) => &PIPE,
        Some(MepTool::Duct) => &DUCT,
        Some(MepTool::CableTray) => &CABLE_TRAY,
        Some(MepTool::Conduit) => &CONDUIT,
        Some(MepTool::FlexPipe) => &FLEX_PIPE,
        Some(MepTool::FlexDuct) => &FLEX_DUCT,
        None => &[],
    }
}

// ------------------------------------------------------------- picks

/// What a run end is joined to.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    /// An open connector; `family` when it is not a curve end (the run
    /// must arrive along its axis).
    Connector {
        element: ElementId,
        connector: Connector,
        family: bool,
    },
    /// The body of a rigid curve of the same domain (it is split; tee).
    Body(ElementId),
}

impl Target {
    fn reference(&self) -> ConnectorRef {
        match self {
            Target::Connector {
                element, connector, ..
            } => ConnectorRef {
                element: *element,
                connector: Some(connector.index),
            },
            Target::Body(e) => ConnectorRef {
                element: *e,
                connector: None,
            },
        }
    }
}

/// The centre line of a rigid MEP curve of `domain`, if `e` is one.
fn centre_line(doc: &Document, e: ElementId, domain: ConnectorDomain) -> Option<(Point3, Point3)> {
    let el = doc.get(e)?;
    let ElementBody::MepCurve(c) = &el.body else {
        return None;
    };
    if ferro_core::model::mep::curve::domain_of(el.category) != domain {
        return None;
    }
    match &c.curve {
        Curve::Line(l) => Some((l.start(), l.end())),
        _ => None,
    }
}

/// What `p` joins, for the tool `t`: an open connector picked with a `+`,
/// or a point on a same-domain curve's centre line away from its ends.
fn target_of(t: MepTool, doc: &Document, p: &Pick) -> Option<Target> {
    let e = p.element?;
    if let Some(index) = p.connector {
        let el = doc.get(e)?;
        let c = connectors_of(doc, el)
            .into_iter()
            .find(|c| c.index == index && c.domain == t.domain())?;
        return Some(Target::Connector {
            element: e,
            family: !matches!(el.body, ElementBody::MepCurve(_)),
            connector: c,
        });
    }
    let (a, b) = centre_line(doc, e, t.domain())?;
    let ab = b - a;
    let s = (p.point - a).dot(ab) / ab.length_squared().max(1e-12);
    let foot = a + ab * s.clamp(0.0, 1.0);
    let on_body = foot.distance_to(p.point) <= VERTEX_TOL
        && foot.distance_to(a) >= SHORT_CURVE_TOL
        && foot.distance_to(b) >= SHORT_CURVE_TOL;
    on_body.then_some(Target::Body(e))
}

/// The pick an MEP tool makes under the cursor before the method's plane
/// rule: an open connector of the tool's domain (`ctx.connector`, snapped
/// by `ferro-snap` in screen pixels), else the point of a same-domain
/// curve's centre line nearest the cursor ray when a curve is hovered.
/// `None` for other tools or when neither is under the cursor.
pub(super) fn cursor_pick(state: &ToolState, ctx: &ToolCtx) -> Option<Pick> {
    let t = MepTool::of(state.kind)?;
    if let Some(c) = ctx.connector.filter(|c| c.domain == t.domain()) {
        return Some(Pick {
            point: c.point,
            kind: SnapKind::Endpoint,
            element: Some(c.element),
            face: None,
            normal: None,
            connector: Some(c.index),
        });
    }
    let s = ctx.snap?;
    let e = s.element?;
    let (a, b) = centre_line(ctx.doc, e, t.domain())?;
    let foot = closest_to_ray(ctx, a, b)?;
    Some(Pick {
        point: foot,
        kind: SnapKind::OnEdge,
        element: Some(e),
        face: None,
        normal: None,
        connector: None,
    })
}

/// The point of segment `a`–`b` nearest the cursor ray.
fn closest_to_ray(ctx: &ToolCtx, a: Point3, b: Point3) -> Option<Point3> {
    let u = b - a;
    let d = ctx.ray.dir.as_vec();
    let w = ctx.ray.origin - a;
    let (uu, ud, dd, uw, dw) = (u.dot(u), u.dot(d), d.dot(d), u.dot(w), d.dot(w));
    let den = uu * dd - ud * ud;
    let s = if den.abs() < 1e-12 {
        // The ray runs along the curve: its nearest end.
        if (ctx.ray.origin - a).length() < (ctx.ray.origin - b).length() {
            0.0
        } else {
            1.0
        }
    } else {
        ((dd * uw - ud * dw) / den).clamp(0.0, 1.0)
    };
    Some(a + u * s)
}

/// The z of the work plane: the last pick's when the run keeps the
/// elevation it inherited, else the level plus the middle elevation.
pub(super) fn work_z(state: &ToolState, level_z: f64) -> Option<f64> {
    let t = MepTool::of(state.kind)?;
    let o = &state.opts.mep[t.index()];
    let picked = state.picks().last().map(|p| p.point.z);
    Some(match picked {
        Some(z) if o.inherit_elevation => z,
        _ => level_z + o.offset,
    })
}

// ------------------------------------------------------------- routing

/// Shortest leg out of a family connector before a turn, mm.
fn stub_length(size: &MepSize) -> f64 {
    (size.nominal() * 1.5).max(150.0)
}

/// Where a run leaving a connector at `origin` along `dir` turns towards
/// `other`: on the axis, as far out as `other` (at least `stub`). `None`
/// when `other` already lies on the axis in front of the connector.
pub(super) fn approach(origin: Point3, dir: Vec3, other: Point3, stub: f64) -> Option<Point3> {
    let v = other - origin;
    let along = v.dot(dir);
    let off = (v - dir * along).length();
    if off <= VERTEX_TOL && along >= SHORT_CURVE_TOL {
        return None;
    }
    Some(origin + dir * along.max(stub))
}

/// The foot of the perpendicular from `p` onto the centre line `a`–`b`,
/// where a branch from `p` meets it square (a tee only turns 90°). `None`
/// when `p` lies on the line, or the foot is off the body or within
/// `SHORT_CURVE_TOL` of an end (no room for a tee there).
pub(super) fn square_onto(a: Point3, b: Point3, p: Point3) -> Option<Point3> {
    let ab = b - a;
    let len = ab.length();
    if len < SHORT_CURVE_TOL {
        return None;
    }
    let u = ab * (1.0 / len);
    let s = (p - a).dot(u);
    let foot = a + u * s;
    let room = s >= SHORT_CURVE_TOL && s <= len - SHORT_CURVE_TOL;
    (room && foot.distance_to(p) > VERTEX_TOL).then_some(foot)
}

/// Drop consecutive points within `VERTEX_TOL` and merge collinear runs
/// (a straight line through three picks is one curve). Fails when the run
/// turns back on itself.
fn clean(pts: Vec<Point3>) -> Result<Vec<Point3>, String> {
    let mut out: Vec<Point3> = Vec::with_capacity(pts.len());
    for p in pts {
        if out.last().is_some_and(|l| l.distance_to(p) <= VERTEX_TOL) {
            continue;
        }
        if let [.., a, b] = out.as_slice() {
            if let (Some(u), Some(v)) = ((*b - *a).normalize(), (p - *b).normalize()) {
                let (u, v) = (u.as_vec(), v.as_vec());
                if u.cross(v).length() <= ANGLE_TOL {
                    if u.dot(v) > 0.0 {
                        out.pop();
                    } else {
                        return Err(
                            "The run turns back on itself; pick a point to the side.".into()
                        );
                    }
                }
            }
        }
        out.push(p);
    }
    Ok(out)
}

/// The size a connector gives (`None` for shape `none`).
fn size_of(shape: &ConnectorShape) -> Option<MepSize> {
    match *shape {
        ConnectorShape::Round { diameter } => Some(MepSize::Round { diameter }),
        ConnectorShape::Rectangular { width, height } => {
            Some(MepSize::Rectangular { width, height })
        }
        ConnectorShape::Oval { width, height } => Some(MepSize::Oval {
            oval: WidthHeight { width, height },
        }),
        ConnectorShape::None => None,
    }
}

/// The size of the run: the start connector's when inherited, else the
/// Options Bar's (or typed), else the type default (`None`).
fn run_size(o: &MepOptions, start: Option<&Target>) -> Option<MepSize> {
    if o.inherit_size {
        if let Some(Target::Connector { connector, .. }) = start {
            if let Some(s) = size_of(&connector.shape) {
                return Some(s);
            }
        }
    }
    o.size
}

/// The size used for routing stubs before the type is known.
fn routing_size(t: MepTool, size: Option<MepSize>) -> MepSize {
    size.unwrap_or_else(|| {
        let shape = match t {
            MepTool::Duct => ferro_core::model::mep::MepShape::Rectangular,
            MepTool::CableTray => ferro_core::model::mep::MepShape::Ladder,
            _ => ferro_core::model::mep::MepShape::Round,
        };
        ferro_core::ops::mep_commands::default_size(t.category(), shape)
    })
}

/// The command of a rigid run for the picks so far.
fn build_run(t: MepTool, way: Way, i: &MethodInput) -> Built {
    if t.is_flex() {
        return Err("flex tools draw splines".into());
    }
    let picks = i.picks;
    let o = &i.opts.mep[t.index()];
    let first = picks.first().and_then(|p| target_of(t, i.doc, p));
    if way == Way::FromConnector && !matches!(first, Some(Target::Connector { .. })) {
        return Err("Start on an open + connector.".into());
    }
    if picks.len() < 2 {
        return Ok(None);
    }
    let mut pts: Vec<Point3> = picks.iter().map(|p| p.point).collect();
    let mut last = picks.last().and_then(|p| target_of(t, i.doc, p));
    if way == Way::Riser {
        let top = Point3::new(pts[0].x, pts[0].y, pts[1].z);
        if (top.z - pts[0].z).abs() < SHORT_CURVE_TOL {
            return Err("Move up or down, or type o= for the top of the riser.".into());
        }
        if top.distance_to(pts[1]) > VERTEX_TOL {
            last = None;
        }
        pts[1] = top;
    }
    let size = run_size(o, first.as_ref());
    let stub = stub_length(&routing_size(t, size));
    // A family connector is entered and left along its axis.
    if let Some(Target::Connector {
        connector,
        family: true,
        ..
    }) = &first
    {
        if let Some(q) = approach(connector.origin, connector.direction.as_vec(), pts[1], stub) {
            pts.insert(1, q);
        }
    }
    if let Some(Target::Connector {
        connector,
        family: true,
        ..
    }) = &last
    {
        let prev = pts[pts.len() - 2];
        if let Some(q) = approach(connector.origin, connector.direction.as_vec(), prev, stub) {
            let n = pts.len();
            pts.insert(n - 1, q);
        }
    }
    // In plan, a curve body at another height is reached by a drop.
    if way == Way::Plan && matches!(last, Some(Target::Body(_))) {
        let n = pts.len();
        let (prev, end) = (pts[n - 2], pts[n - 1]);
        if (prev.z - end.z).abs() > VERTEX_TOL {
            pts.insert(n - 1, Point3::new(end.x, end.y, prev.z));
        }
    }
    // A tee takes its branch square to the main: a leg that starts or ends
    // on a curve body meets it at the foot of the perpendicular.
    if let Some(Target::Body(e)) = &first {
        if let Some((a, b)) = centre_line(i.doc, *e, t.domain()) {
            if let Some(q) = square_onto(a, b, pts[1]) {
                pts[0] = q;
            }
        }
    }
    if let Some(Target::Body(e)) = &last {
        if let Some((a, b)) = centre_line(i.doc, *e, t.domain()) {
            let n = pts.len();
            if let Some(q) = square_onto(a, b, pts[n - 2]) {
                pts[n - 1] = q;
            }
        }
    }
    let pts = clean(pts)?;
    if pts.len() < 2 {
        return Ok(None);
    }
    if pts
        .windows(2)
        .any(|w| w[0].distance_to(w[1]) < SHORT_CURVE_TOL)
    {
        return Err("Too short: a segment is shorter than the fittings allow.".into());
    }
    let slope = match (t.has_slope(), o.slope) {
        (true, SlopeMode::Up) => Some((o.slope_angle, SlopeDirection::Up)),
        (true, SlopeMode::Down) => Some((o.slope_angle, SlopeDirection::Down)),
        _ => None,
    };
    let args = CreateRunArgs {
        curve_type: o.curve_type,
        level: i.level.map(|l| l.0),
        points: pts,
        size,
        system_type: o.system_type.filter(|_| t.has_system()),
        slope: slope.map(|s| Angle::from_rad(s.0)),
        slope_direction: slope.map(|s| s.1).unwrap_or_default(),
        horizontal_justification: o.horizontal,
        vertical_justification: o.vertical,
        start: first.as_ref().map(Target::reference),
        end: last.as_ref().map(Target::reference),
        roll: None,
        name: None,
    };
    let cmd: AnyCommand = match t {
        MepTool::Pipe => CreatePipe(Box::new(args)).into(),
        MepTool::Duct => CreateDuct(Box::new(args)).into(),
        MepTool::CableTray => CreateCableTray(Box::new(args)).into(),
        MepTool::Conduit | MepTool::FlexPipe | MepTool::FlexDuct => {
            CreateConduit(Box::new(args)).into()
        }
    };
    Ok(Some(vec![cmd]))
}

/// The command of a flex curve: a spline through the picks, tangent to
/// the connectors it starts or ends on.
fn build_flex(t: MepTool, i: &MethodInput) -> Built {
    let picks = i.picks;
    if picks.len() < 2 {
        return Ok(None);
    }
    let o = &i.opts.mep[t.index()];
    let first = target_of(t, i.doc, &picks[0]);
    let last = target_of(t, i.doc, &picks[picks.len() - 1]);
    let mut pts: Vec<Point3> = Vec::with_capacity(picks.len());
    for p in picks {
        if pts
            .last()
            .is_none_or(|l| l.distance_to(p.point) > VERTEX_TOL)
        {
            pts.push(p.point);
        }
    }
    if pts.len() < 2 {
        return Ok(None);
    }
    let dir_of = |x: &Option<Target>| match x {
        Some(Target::Connector { connector, .. }) => Some(connector.direction.as_vec()),
        _ => None,
    };
    let n = pts.len();
    let chord0 = pts[1] - pts[0];
    let chord1 = pts[n - 1] - pts[n - 2];
    let (t0, t1) = match (dir_of(&first), dir_of(&last).map(|d| -d)) {
        (None, None) => (None, None),
        (a, b) => (Some(a.unwrap_or(chord0)), Some(b.unwrap_or(chord1))),
    };
    let args = CreateFlexArgs {
        curve_type: o.curve_type,
        level: i.level.map(|l| l.0),
        points: pts,
        start_tangent: t0,
        end_tangent: t1,
        size: run_size(o, first.as_ref()),
        system_type: o.system_type,
        start: first.as_ref().map(Target::reference),
        end: last.as_ref().map(Target::reference),
        name: None,
    };
    let cmd: AnyCommand = match t {
        MepTool::FlexDuct => CreateFlexDuct(Box::new(args)).into(),
        _ => CreateFlexPipe(Box::new(args)).into(),
    };
    Ok(Some(vec![cmd]))
}

// ------------------------------------------------------------- typed

/// What [`pretyped`] left of the value box text.
pub(super) enum Typed {
    /// Text for the method engine (all of it when no MEP field was typed).
    Rest(String),
    /// Every token was an MEP field; this is the result.
    Done(ToolEvent),
}

/// A slope typed as `1%`, `1:100`, `0.5°` (or a bare number: percent),
/// radians; negative means up.
fn parse_slope(
    units: &ferro_core::model::project_settings::ProjectUnits,
    text: &str,
) -> Option<f64> {
    let t = text.trim();
    if let Some(p) = t.strip_suffix('%') {
        return p.trim().parse::<f64>().ok().map(|v| (v / 100.0).atan());
    }
    if let Some((a, b)) = t.split_once(':') {
        let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
        return (b.abs() > 0.0).then(|| (a / b).atan());
    }
    if let Ok(v) = t.parse::<f64>() {
        return Some((v / 100.0).atan());
    }
    crate::units::parse_angle(units, t)
}

/// The curve type of category `cat` named `name` (case-insensitive).
fn type_named(doc: &Document, cat: Category, name: &str) -> Option<ElementId> {
    let name = name.trim().to_lowercase();
    doc.elements()
        .filter(|e| e.category == cat && matches!(e.body, ElementBody::MepCurveType(_)))
        .find(|e| e.name.as_deref().map(str::to_lowercase).as_deref() == Some(name.as_str()))
        .map(|e| e.id)
}

/// Read the MEP fields of the value box into the Options Bar values:
/// `d=` diameter, `w=` / `h=` (or a pair `w,h` on rectangular tools) size,
/// `o=` middle elevation (mid-run: a riser at the last pick), `s=` slope
/// (`0` turns it off), `t=` type by name. Returns the text left for the
/// method engine, or the event when nothing is left; fails with the
/// message the cursor shows.
pub(super) fn pretyped(state: &mut ToolState, text: &str, ctx: &ToolCtx) -> Result<Typed, String> {
    let Some(t) = MepTool::of(state.kind) else {
        return Ok(Typed::Rest(text.to_string()));
    };
    let units = ctx.doc.project().settings.units.clone();
    let length = |v: &str| crate::units::parse_length(&units, v);
    let mut rest: Vec<&str> = Vec::new();
    let mut ev = ToolEvent::None;
    let mut consumed = false;
    let rect = |o: &MepOptions| match o.size {
        Some(MepSize::Rectangular { width, height }) => Some((width, height)),
        Some(_) => None,
        None => match routing_size(t, None) {
            MepSize::Rectangular { width, height } => Some((width, height)),
            _ => None,
        },
    };
    for tok in text.split_whitespace() {
        let Some((k, v)) = tok.split_once('=') else {
            // A bare pair `w,h` sizes a rectangular run.
            if let Some((a, b)) = tok.split_once(',') {
                let o = &state.opts.mep[t.index()];
                if rect(o).is_some() {
                    let (w, h) = (
                        length(a).ok_or("cannot read the width")?,
                        length(b).ok_or("cannot read the height")?,
                    );
                    state.opts.mep[t.index()].size = Some(MepSize::Rectangular {
                        width: w,
                        height: h,
                    });
                    consumed = true;
                    continue;
                }
            }
            rest.push(tok);
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let o = &mut state.opts.mep[t.index()];
        match key.as_str() {
            "d" => {
                let d = length(v)
                    .filter(|d| *d > 0.0)
                    .ok_or("d= takes a diameter")?;
                o.size = Some(MepSize::Round { diameter: d });
            }
            "w" | "h" => {
                let x = length(v)
                    .filter(|x| *x > 0.0)
                    .ok_or("w= / h= take a length")?;
                let (w, h) = rect(o).ok_or("this type is round: use d=")?;
                o.size = Some(if key == "w" {
                    MepSize::Rectangular {
                        width: x,
                        height: h,
                    }
                } else {
                    MepSize::Rectangular {
                        width: w,
                        height: x,
                    }
                });
            }
            "s" => {
                if !t.has_slope() {
                    return Err("only pipes and ducts slope".into());
                }
                let a = parse_slope(&units, v).ok_or("type a slope: 1%, 1:100 or 0.5°")?;
                if a.abs() <= ANGLE_TOL {
                    o.slope = SlopeMode::Off;
                } else {
                    o.slope_angle = a.abs();
                    o.slope = if a < 0.0 || o.slope == SlopeMode::Up {
                        SlopeMode::Up
                    } else {
                        SlopeMode::Down
                    };
                }
            }
            "t" => {
                let id = type_named(ctx.doc, t.category(), v)
                    .ok_or_else(|| format!("no {} type named {v:?}", t.category()))?;
                o.curve_type = Some(id);
            }
            "o" => {
                let z = length(v).ok_or("o= takes the middle elevation")?;
                o.offset = z;
                let level_z = ctx.level.map(|l| l.1).unwrap_or(0.0);
                if let Some(last) = state.picks().last().map(|p| p.point) {
                    let up = Point3::new(last.x, last.y, level_z + z);
                    if (up.z - last.z).abs() > VERTEX_TOL {
                        ev = state.add_pick(ctx, Pick::at(up));
                        if matches!(ev, ToolEvent::Message(_)) {
                            return Ok(Typed::Done(ev));
                        }
                    }
                }
            }
            _ => {
                rest.push(tok);
                continue;
            }
        }
        consumed = true;
    }
    if !consumed {
        return Ok(Typed::Rest(text.to_string()));
    }
    if rest.is_empty() || !matches!(ev, ToolEvent::None) {
        return Ok(Typed::Done(ev));
    }
    Ok(Typed::Rest(rest.join(" ")))
}

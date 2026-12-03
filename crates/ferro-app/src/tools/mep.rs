//! The MEP routing tools (ADR 0019 §12, amendment 2): Pipe, Duct, Cable
//! Tray, Conduit, Flex Pipe and Flex Duct. They run on the drawing-method
//! engine (`method.rs`): the picks become one `create_<noun>` command whose
//! preview, run on a copy of the document, shows the run with its fittings
//! (preview = execute). This module supplies the methods, the Options Bar
//! values, the connector and curve-body picks, the typed fields (`d=`,
//! `w=`, `h=`, `o=`, `s=`, `t=`) and the routing rules that turn picks into
//! run points: an approach along a family connector's axis, a drop onto a
//! curve body in plan, collinear picks merged.

use super::method::{DrawingMethod, MethodInput, Pick, PickRule, PickTarget, PlaneRule};
use super::{ToolCtx, ToolEvent, ToolKind, ToolState};
use ferro_core::geom::Curve;
use ferro_core::math::tol::{ANGLE_TOL, SHORT_CURVE_TOL, VERTEX_TOL};
use ferro_core::model::mep::resolve::{self, NodeEnd};
use ferro_core::model::mep::{
    connectors_of, Connector, ConnectorDomain, ConnectorShape, HorizontalJustification, MepSize,
    VerticalJustification, WidthHeight,
};
use ferro_core::model::{Category, Document, ElementBody, ElementId};
use ferro_core::ops::mep_commands::{
    ConnectorRef, CreateCableTray, CreateConduit, CreateDuct, CreateFlexArgs, CreateFlexDuct,
    CreateFlexPipe, CreatePipe, CreateRunArgs, SlopeDirection,
};
use ferro_core::{Angle, AnyCommand, Point3, UnitVec3, Vec3};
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

    /// The tool kind of this MEP tool.
    pub fn kind(self) -> ToolKind {
        match self {
            MepTool::Pipe => ToolKind::Pipe,
            MepTool::Duct => ToolKind::Duct,
            MepTool::CableTray => ToolKind::CableTray,
            MepTool::Conduit => ToolKind::Conduit,
            MepTool::FlexPipe => ToolKind::FlexPipe,
            MepTool::FlexDuct => ToolKind::FlexDuct,
        }
    }

    /// The MEP tool that draws curves of `category`, if any.
    pub fn of_category(category: Category) -> Option<MepTool> {
        MepTool::ALL.into_iter().find(|t| t.category() == category)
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
        pub static $name: [DrawingMethod; 7] = [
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
            DrawingMethod {
                key: concat!($n, ".to_connector"),
                label: "Connect into",
                picks: PickRule::Fixed(2),
                plane: &[I],
                prompts: &[
                    "Click the start: an open + connector or a curve.",
                    "Click the open + connector or curve to connect into: across, then up or down.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_connect_into($tool, i)
                    }
                    b
                },
            },
            DrawingMethod {
                key: concat!($n, ".pick_lines"),
                label: "Pick lines",
                picks: PickRule::Elements(PickTarget::Edges),
                plane: &[I],
                prompts: &[
                    "Click straight edges or model lines (click again to drop one), then finish: one run per chain.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_pick_lines($tool, i)
                    }
                    b
                },
            },
            DrawingMethod {
                key: concat!($n, ".parallel"),
                label: "Parallel runs",
                picks: PickRule::Fixed(2),
                plane: &[I],
                prompts: &[
                    "Click the run to copy (type *n for n copies).",
                    "Click the side at the spacing, or type the spacing.",
                ],
                build: {
                    fn b(i: &MethodInput) -> Built {
                        build_parallel($tool, i)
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
    Ok(Some(vec![run_command(t, args)]))
}

/// The `create_<noun>` of a rigid tool.
fn run_command(t: MepTool, args: CreateRunArgs) -> AnyCommand {
    match t {
        MepTool::Pipe => CreatePipe(Box::new(args)).into(),
        MepTool::Duct => CreateDuct(Box::new(args)).into(),
        MepTool::CableTray => CreateCableTray(Box::new(args)).into(),
        MepTool::Conduit | MepTool::FlexPipe | MepTool::FlexDuct => {
            CreateConduit(Box::new(args)).into()
        }
    }
}

/// Where a run joining `target` at `at` leaves or enters it towards
/// `other`: a family connector is met on its axis (as far out as `other`,
/// a stub at least), any other target at its point.
fn axis_point(target: &Target, at: Point3, other: Point3, stub: f64) -> Point3 {
    match target {
        Target::Connector {
            connector,
            family: true,
            ..
        } => approach(connector.origin, connector.direction.as_vec(), other, stub).unwrap_or(at),
        _ => at,
    }
}

/// Method 4 (Connect into): from a connector or curve into another, across
/// at the start's height, then up or down onto the target.
fn build_connect_into(t: MepTool, i: &MethodInput) -> Built {
    let Some(a) = i.picks.first() else {
        return Ok(None);
    };
    let start = target_of(t, i.doc, a).ok_or("Start on an open + connector or a curve.")?;
    let [a, b] = i.picks else {
        return Ok(None);
    };
    let end = target_of(t, i.doc, b)
        .ok_or("Point at an open + connector or a curve: the run connects into it.")?;
    if start.reference() == end.reference() {
        return Err("Connect into another connector or curve.".into());
    }
    let size = run_size(&i.opts.mep[t.index()], Some(&start));
    let stub = stub_length(&routing_size(t, size));
    let to = axis_point(&end, b.point, a.point, stub);
    let from = axis_point(&start, a.point, to, stub);
    let corner = Point3::new(to.x, to.y, from.z);
    let mut route = vec![*a];
    for q in [from, corner, to] {
        if route.iter().all(|r| r.point.distance_to(q) > VERTEX_TOL)
            && b.point.distance_to(q) > VERTEX_TOL
        {
            route.push(Pick::at(q));
        }
    }
    route.push(*b);
    build_run(
        t,
        Way::Free,
        &MethodInput {
            picks: &route,
            ..*i
        },
    )
}

/// The straight segment a pick hit: a line of a model curve, or an edge of
/// an element's geometry. `None` on arcs and empty space.
fn line_of(doc: &Document, p: &Pick) -> Option<(Point3, Point3)> {
    let el = doc.get(p.element?)?;
    if let ElementBody::ModelCurve(m) = &el.body {
        let near = |c: &&Curve| {
            let (a, b) = (c.start(), c.end());
            let ab = b - a;
            let s = ((p.point - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (a + ab * s).distance_to(p.point)
        };
        return match m
            .curves()
            .iter()
            .min_by(|x, y| near(x).total_cmp(&near(y)))?
        {
            Curve::Line(l) => Some((l.start(), l.end())),
            _ => None,
        };
    }
    super::elements::edge_of(doc, p)
}

/// Segments joined end to end into open chains, first segment first.
pub(super) fn chains(mut segs: Vec<(Point3, Point3)>) -> Vec<Vec<Point3>> {
    let mut out = Vec::new();
    while !segs.is_empty() {
        let (a, b) = segs.remove(0);
        let mut chain = vec![a, b];
        while let Some(k) = segs.iter().position(|(p, q)| {
            let ends = [chain[0], chain[chain.len() - 1]];
            ends.iter()
                .any(|e| e.distance_to(*p) <= VERTEX_TOL || e.distance_to(*q) <= VERTEX_TOL)
        }) {
            let (p, q) = segs.remove(k);
            let last = chain[chain.len() - 1];
            if last.distance_to(p) <= VERTEX_TOL {
                chain.push(q);
            } else if last.distance_to(q) <= VERTEX_TOL {
                chain.push(p);
            } else if chain[0].distance_to(p) <= VERTEX_TOL {
                chain.insert(0, q);
            } else {
                chain.insert(0, p);
            }
        }
        out.push(chain);
    }
    out
}

/// Method 5 (Pick lines): one run along each chain of picked straight
/// edges and model lines, at their height.
fn build_pick_lines(t: MepTool, i: &MethodInput) -> Built {
    let mut segs = Vec::new();
    for p in i.picks {
        segs.push(
            line_of(i.doc, p)
                .ok_or("Pick straight edges or model lines; draw along an arc with Flex.")?,
        );
    }
    let mut out = Vec::new();
    for chain in chains(segs) {
        let picks: Vec<Pick> = chain.into_iter().map(Pick::at).collect();
        if let Some(c) = build_run(
            t,
            Way::Free,
            &MethodInput {
                picks: &picks,
                ..*i
            },
        )? {
            out.extend(c);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// The straight curves of the run through curve `e`: `e` and the curves
/// joined to it end to end, directly or through an elbow or coupling, in
/// order, with the index of `e`.
fn run_through(
    doc: &Document,
    e: ElementId,
    domain: ConnectorDomain,
) -> (Vec<(Point3, Point3)>, usize) {
    let Some(line) = centre_line(doc, e, domain) else {
        return (Vec::new(), 0);
    };
    let mut segs = std::collections::VecDeque::from([line]);
    let mut seen = vec![e];
    let mut at = 0;
    for forward in [true, false] {
        let mut end = NodeEnd {
            curve: e,
            end: u32::from(forward),
        };
        loop {
            let (ends, _) = resolve::node_of(doc, end);
            let [_, next] = ends[..] else { break };
            if seen.contains(&next.curve) {
                break;
            }
            let Some((a, b)) = centre_line(doc, next.curve, domain) else {
                break;
            };
            seen.push(next.curve);
            // Entered at `next.end`: the segment runs from that end on.
            let seg = if next.end == 0 { (a, b) } else { (b, a) };
            if forward {
                segs.push_back(seg);
            } else {
                segs.push_front((seg.1, seg.0));
                at += 1;
            }
            end = NodeEnd {
                curve: next.curve,
                end: 1 - next.end,
            };
        }
    }
    (segs.into(), at)
}

/// Where the centre lines `p`–`q` and `r`–`s` meet (the corner a fitting
/// sits on); `None` when they are parallel.
pub(super) fn corner_of(p: Point3, q: Point3, r: Point3, s: Point3) -> Option<Point3> {
    let (u, v, w) = (q - p, s - r, p - r);
    let (a, b, c, d, e) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let den = a * c - b * b;
    if den.abs() <= 1e-12 * a * c {
        return None;
    }
    let sc = (b * e - c * d) / den;
    let tc = (a * e - b * d) / den;
    let (x, y) = (p + u * sc, r + v * tc);
    Some(x + (y - x) * 0.5)
}

/// The run's corner points: its ends and where consecutive centre lines
/// meet (straight joins dropped).
fn run_points(segs: &[(Point3, Point3)]) -> Vec<Point3> {
    let mut pts = vec![segs[0].0];
    for w in segs.windows(2) {
        if let Some(c) = corner_of(w[0].0, w[0].1, w[1].0, w[1].1) {
            pts.push(c);
        }
    }
    pts.push(segs[segs.len() - 1].1);
    pts
}

/// `pts` moved `d` mm to the side of its horizontal legs: each point by
/// the plan mitre of the nearest horizontal legs before and after it, so a
/// riser (no horizontal side) stays plumb with the legs beside it; a run of
/// risers only goes along `side`. `normals[j]` is the unit side of leg
/// `j` (`pts[j]`–`pts[j + 1]`), `None` for a riser; `side` is horizontal
/// and unit.
pub(super) fn offset_run(
    pts: &[Point3],
    side: Vec3,
    normals: &[Option<Vec3>],
    d: f64,
) -> Vec<Point3> {
    pts.iter()
        .enumerate()
        .map(|(k, p)| {
            let before = normals[..k.min(normals.len())]
                .iter()
                .rev()
                .find_map(|n| *n);
            let after = normals.get(k..).and_then(|r| r.iter().find_map(|n| *n));
            let m = match (before, after) {
                (Some(n1), Some(n2)) if n1.dot(n2) > -0.9 => (n1 + n2) * (1.0 / (1.0 + n1.dot(n2))),
                (Some(n), _) | (None, Some(n)) => n,
                (None, None) => side,
            };
            *p + m * d
        })
        .collect()
}

/// Method 6 (Parallel runs): copies of the picked run at the spacing of
/// the second pick (or the typed length) on its side, `*n` times.
fn build_parallel(t: MepTool, i: &MethodInput) -> Built {
    let Some(first) = i.picks.first() else {
        return Ok(None);
    };
    let e = first
        .element
        .filter(|e| centre_line(i.doc, *e, t.domain()).is_some())
        .ok_or("Click a straight run of this kind to copy.")?;
    let [_, to] = i.picks else {
        return Ok(None);
    };
    let count = i.fields.array.unwrap_or(1).max(1);
    if count > 100 {
        return Err("At most 100 parallel runs at once.".into());
    }
    let horizontal = |a: Point3, b: Point3| {
        let n = Vec3::Z.cross(b - a);
        let n = Vec3::new(n.x, n.y, 0.0);
        (n.length() > VERTEX_TOL).then(|| n * (1.0 / n.length()))
    };
    let (segs, at) = run_through(i.doc, e, t.domain());
    let picked = segs.get(at).and_then(|(a, b)| horizontal(*a, *b));
    let off = to.point - first.point;
    let off = Vec3::new(off.x, off.y, 0.0);
    // The spacing is measured across the picked leg (a riser: in plan).
    let spacing = picked.map_or(off.length(), |n| off.dot(n).abs());
    if spacing < SHORT_CURVE_TOL {
        return Err("Move the cursor to the side, or type the spacing.".into());
    }
    let side = off * (1.0 / off.length());
    let pts = run_points(&segs);
    let mut normals: Vec<Option<Vec3>> = pts.windows(2).map(|w| horizontal(w[0], w[1])).collect();
    // The side of the picked leg decides the side of every leg.
    if picked.is_some_and(|n| n.dot(side) < 0.0) {
        normals.iter_mut().flatten().for_each(|n| *n = *n * -1.0);
    }
    let Some(el) = i.doc.get(e) else {
        return Ok(None);
    };
    let ElementBody::MepCurve(c) = &el.body else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for k in 1..=count {
        let args = CreateRunArgs {
            curve_type: el.type_id,
            level: el.level_id.or(i.level.map(|l| l.0)),
            points: clean(offset_run(&pts, side, &normals, spacing * f64::from(k)))?,
            size: Some(c.size),
            system_type: c.system_type.filter(|_| t.has_system()),
            slope: None,
            slope_direction: SlopeDirection::default(),
            horizontal_justification: c.horizontal_justification,
            vertical_justification: c.vertical_justification,
            start: None,
            end: None,
            roll: Some(c.roll),
            name: None,
        };
        out.push(run_command(t, args));
    }
    Ok(Some(out))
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
    Done(Box<ToolEvent>),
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

/// A length typed after the run of Parallel runs is picked: the spacing
/// across the picked leg (a riser: in plan), on the cursor's side.
fn parallel_spacing(
    state: &mut ToolState,
    t: MepTool,
    typed: Option<f64>,
    ctx: &ToolCtx,
) -> Result<Option<ToolEvent>, String> {
    let parallel = state.method().is_some_and(|m| m.key.ends_with(".parallel"));
    let (Some(l), true, [first]) = (typed, parallel, state.picks()) else {
        return Ok(None);
    };
    let first = *first;
    if l < SHORT_CURVE_TOL {
        return Err("Type a spacing longer than the fittings allow.".into());
    }
    let cursor = state
        .cursor_pick(ctx)
        .ok_or("Move the cursor to the side to copy to.")?;
    let off = cursor.point - first.point;
    let off = Vec3::new(off.x, off.y, 0.0);
    let across = first
        .element
        .and_then(|e| centre_line(ctx.doc, e, t.domain()))
        .and_then(|(a, b)| {
            let n = Vec3::Z.cross(b - a);
            let n = Vec3::new(n.x, n.y, 0.0);
            (n.length() > VERTEX_TOL).then(|| n * (1.0 / n.length()))
        });
    let dir = match across {
        Some(n) if off.dot(n).abs() > VERTEX_TOL => n * off.dot(n).signum(),
        None if off.length() > VERTEX_TOL => off * (1.0 / off.length()),
        _ => return Err("Move the cursor to the side to copy to.".into()),
    };
    Ok(Some(state.add_pick(ctx, Pick::at(first.point + dir * l))))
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
    if let Some(ev) = parallel_spacing(state, t, length(text.trim()), ctx)? {
        return Ok(Typed::Done(Box::new(ev)));
    }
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
                            return Ok(Typed::Done(Box::new(ev)));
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
        return Ok(Typed::Done(Box::new(ev)));
    }
    Ok(Typed::Rest(rest.join(" ")))
}

// ------------------------------------------------------------- edit grips

/// The ends of a straight rigid MEP curve (start, end), for its end grips
/// (ADR 0019 §12.4); `None` for other elements.
pub fn curve_ends(doc: &Document, e: ElementId) -> Option<(Point3, Point3)> {
    let el = doc.get(e)?;
    let t = MepTool::of_category(el.category).filter(|t| !t.is_flex())?;
    centre_line(doc, e, t.domain())
}

/// The axis a riser's end grip moves along (unit, from the other end to
/// this one); `None` when the curve is not vertical (its ends move in plan).
pub fn riser_axis(doc: &Document, e: ElementId, at_start: bool) -> Option<UnitVec3> {
    let (a, b) = curve_ends(doc, e)?;
    let (fixed, old) = if at_start { (b, a) } else { (a, b) };
    let v = old - fixed;
    let plan = Vec3::new(v.x, v.y, 0.0).length();
    (plan <= VERTEX_TOL).then(|| v.normalize()).flatten()
}

/// Where one end of the straight rigid curve `e` lands when dragged
/// towards `to`: a riser's end along its axis (its length changes); any
/// other end in plan, its height keeping the curve's slope (level stays
/// level). `None` when nothing moves, the curve would be shorter than
/// `SHORT_CURVE_TOL`, or the end would pass the other end.
pub fn end_moved_to(doc: &Document, e: ElementId, at_start: bool, to: Point3) -> Option<Point3> {
    let (a, b) = curve_ends(doc, e)?;
    let (fixed, old) = if at_start { (b, a) } else { (a, b) };
    let to = match riser_axis(doc, e, at_start) {
        Some(u) => fixed + u.as_vec() * (to - fixed).dot(u.as_vec()),
        None => {
            let plan = |p: Point3| Vec3::new(p.x - fixed.x, p.y - fixed.y, 0.0).length();
            let rise = (old.z - fixed.z) / plan(old);
            Point3::new(to.x, to.y, fixed.z + rise * plan(to))
        }
    };
    let moved = to.distance_to(old) > VERTEX_TOL;
    let long = to.distance_to(fixed) >= SHORT_CURVE_TOL;
    // A riser end pulled through the other end would flip the curve.
    let same_way = (to - fixed).dot(old - fixed) > 0.0;
    (moved && long && same_way).then_some(to)
}

/// `set_<noun>` moving one end of the straight rigid curve `e` to
/// [`end_moved_to`]; connected fittings follow (ADR 0019 §7.6). `None`
/// when that gives no point.
pub fn end_moved(doc: &Document, e: ElementId, at_start: bool, to: Point3) -> Option<AnyCommand> {
    let t = MepTool::of_category(doc.get(e)?.category).filter(|t| !t.is_flex())?;
    let to = end_moved_to(doc, e, at_start, to)?;
    let noun = match t {
        MepTool::Pipe => "pipe",
        MepTool::Duct => "duct",
        MepTool::CableTray => "cable_tray",
        _ => "conduit",
    };
    let key = if at_start { "start" } else { "end" };
    AnyCommand::from_tool(
        &format!("set_{noun}"),
        &serde_json::json!({ "id": e, key: to }),
    )
    .ok()
}

/// The open connectors of `e` that start a run from a `+` glyph: (index,
/// point, outward direction) of the curve ends no connection uses.
pub fn open_ends(doc: &Document, e: ElementId) -> Vec<(u32, Point3, Vec3)> {
    let Some(el) = doc.get(e) else {
        return Vec::new();
    };
    let Some(t) = MepTool::of_category(el.category).filter(|t| !t.is_flex()) else {
        return Vec::new();
    };
    connectors_of(doc, el)
        .into_iter()
        .filter(|c| c.domain == t.domain())
        .filter(|c| resolve::connected_to(doc, e, c.index).is_empty())
        .map(|c| (c.index, c.origin, c.direction.as_vec()))
        .collect()
}

/// What draws on from open connector `index` of curve `e` (the `+` glyph
/// of §12.4): the tool, its `<tool>.from_connector` key and the connector
/// as the first pick.
pub fn from_open_end(doc: &Document, e: ElementId, index: u32) -> Option<(ToolKind, String, Pick)> {
    let el = doc.get(e)?;
    let t = MepTool::of_category(el.category).filter(|t| !t.is_flex())?;
    let c = connectors_of(doc, el)
        .into_iter()
        .find(|c| c.index == index)?;
    let prefix = methods_of(t.kind()).first()?.key.split('.').next()?;
    let pick = Pick {
        point: c.origin,
        kind: SnapKind::Endpoint,
        element: Some(e),
        face: None,
        normal: None,
        connector: Some(index),
    };
    Some((t.kind(), format!("{prefix}.from_connector"), pick))
}

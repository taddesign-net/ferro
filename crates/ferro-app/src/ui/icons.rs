//! Vector icons for the Ribbon and the Tool Strip, drawn with egui shapes
//! (no image files, no font glyphs that may be missing).
//!
//! Every icon is drawn on a 24 × 24 grid scaled into the given rect and
//! follows the brand icon rules (`brand/README.md`, ADR 0011 §5): commands
//! that make or edit an element show a small 30° isometric block with
//! `top` / `left` / `right` faces, thin parts use `line`, the modify action
//! is the one `modify` (accent) part, and `new` marks created geometry or
//! snap points. Delete and demolish stay semantic red.

use crate::theme::{self, IconInks};
use crate::tools::ToolKind;
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Warm accent (doors, paint, delete).
pub const WARM: Color32 = Color32::from_rgb(222, 120, 48);
/// Red accent (delete, demolish).
pub const RED: Color32 = Color32::from_rgb(214, 64, 56);
/// Success green of the Accept tick.
const OK: Color32 = Color32::from_rgb(60, 170, 90);
/// White faces of the hidden line style and the clock face.
const PAPER: Color32 = Color32::WHITE;
/// Lit light bulb (Reveal hidden elements).
const BULB: Color32 = Color32::from_rgb(255, 214, 92);
/// Door leaf (wood).
const WOOD: Color32 = Color32::from_rgb(196, 140, 84);
/// Faces of an existing (grey) element.
const GREY: [Color32; 3] = [
    Color32::from_rgb(0xD4, 0xD6, 0xD5),
    Color32::from_rgb(0xA4, 0xA8, 0xA6),
    Color32::from_rgb(0x7C, 0x81, 0x7F),
];

/// cos 30°: the x step of one isometric unit.
const C: f32 = 0.866_025_4;

/// An icon of the Ribbon or the Tool Strip (some are there for the M7
/// feature modules: Start screen, edit handles).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    Freehand,
    FlipAlong,
    Protractor,
    Axes,
    PushPull,
    Offset,
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
    Align,
    Eraser,
    Paint,
    Tape,
    Section,
    Wall,
    Floor,
    Door,
    Window,
    Roof,
    Column,
    Stair,
    Level,
    Subtract,
    Unite,
    Intersect,
    /// Intersect Faces: lines imprinted where two Forms' faces cross.
    IntersectFaces,
    /// Chamfer Edges: a solid edge cut back to a flat face.
    EdgeChamfer,
    /// Fillet Edges: a solid edge rounded to a radius.
    EdgeFillet,
    /// Thicken Faces: joined faces offset together, their neighbours following.
    FaceThicken,
    /// Clean Up: a seam between coplanar faces erased.
    FaceMerge,
    /// Make Faces: a closed loop of edges filled with its face.
    FaceFromEdges,
    /// Follow Me: a flat profile swept along a curved path.
    FollowMe,
    Cut,
    Join,
    Unjoin,
    SwitchJoin,
    Delete,
    Pin,
    Unpin,
    Hide,
    Unhide,
    Undo,
    Redo,
    Save,
    Open,
    New,
    Paste,
    ZoomExtents,
    ViewIso,
    ViewTop,
    ViewFront,
    Parallel,
    Panels,
    ResetLayout,
    Settings,
    Materials,
    Phases,
    Options,
    Keyboard,
    Palette,
    Ai,
    Agent,
    Accept,
    Reject,
    Plugin,
    Reload,
    Existing,
    Demolish,
    NewConstruction,
    EditType,
    Orbit,
    StructuralColumn,
    Beam,
    Foundation,
    Grid,
    ReferencePlane,
    RoofExtrusion,
    Ceiling,
    Railing,
    Room,
    RoomSeparation,
    TextNote,
    Dimension,
    Tag,
    ModelLine,
    FamilyPlace,
    SectionBox,
    PlanSection,
    FlipSection,
    NewView,
    Duct,
    Pipe,
    CableTray,
    Conduit,
    Worksets,
    Synchronize,
    Export,
    Home,
    Report,
    About,
    Quit,
    StyleShaded,
    StyleXRay,
    StyleWireframe,
    StyleHiddenLine,
    ViewScale,
    DetailCoarse,
    DetailMedium,
    DetailFine,
    SunPath,
    Shadows,
    CropView,
    CropRegion,
    TemporaryViewProperties,
    HideIsolate,
    RevealHidden,
    WorksharingDisplay,
    AnalyticalModel,
    ByFace,
    SlabEdge,
    Curtain,
    CurtainGrid,
    Mullion,
    Ramp,
    ModelText,
    Group,
    Area,
    Opening,
    Shaft,
    WorkPlane,
    Truss,
    Brace,
    Rebar,
    Fitting,
    AirTerminal,
    Fixture,
    Equipment,
    Light,
    Link,
    Import,
    Angle,
    Radius,
    Toposolid,
    /// Save as Central: the central's store, a cylinder.
    Central,
    /// Create Local: a page copied out of the central.
    CreateLocal,
    /// Compact Central: change sets packed into an archive box.
    Compact,
    /// Relinquish All Mine: an open padlock.
    Relinquish,
    /// Editing Requests: a speech bubble with a padlock.
    EditingRequests,
    VisibilityGraphics,
    ThinLines,
    Camera,
    Callout,
    SwitchWindows,
    CloseInactive,
    Tile,
    Parameters,
    Scissors,
    MatchType,
    Trim,
    Split,
    Array,
    CreateSimilar,
    /// Tag All Not Tagged: two tags on a row.
    TagAll,
    /// Load Family: a family cube coming out of a folder.
    LoadFamily,
    /// Project Parameters: a list of named values.
    ProjectParameters,
    /// Curve edit tools (ADR 0014 §8.4).
    CurveTrim,
    CurveSplit,
    CurveExtend,
    CurveMerge,
    CurveFillet,
    CurveChamfer,
    CurveBlend,
    CurveOffset,
    CurveRebuild,
    CurveDivide,
    FlexPipe,
    FlexDuct,
    /// Camera tools (ADR 0030 §8): a dashed window with a magnifier, a
    /// camera stepping back, a person with a view arrow, footprints, an eye.
    ZoomWindow,
    PreviousView,
    PositionCamera,
    Walk,
    LookAround,
    FittingUpgrade,
    FittingDowngrade,
}

impl Icon {
    /// The icon of a tool.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn of_tool(k: ToolKind) -> Icon {
        match k {
            ToolKind::Select => Icon::Select,
            ToolKind::Line => Icon::Line,
            ToolKind::Rectangle => Icon::Rectangle,
            ToolKind::Circle => Icon::Circle,
            ToolKind::Arc => Icon::Arc,
            ToolKind::Polygon => Icon::Polygon,
            ToolKind::Freehand => Icon::Freehand,
            ToolKind::Protractor => Icon::Protractor,
            ToolKind::Axes => Icon::Axes,
            ToolKind::PushPull => Icon::PushPull,
            ToolKind::Offset => Icon::Offset,
            ToolKind::Move => Icon::Move,
            ToolKind::Rotate => Icon::Rotate,
            ToolKind::Scale => Icon::Scale,
            ToolKind::Mirror => Icon::Mirror,
            ToolKind::Align => Icon::Align,
            ToolKind::Eraser => Icon::Eraser,
            ToolKind::Paint => Icon::Paint,
            ToolKind::Tape => Icon::Tape,
            ToolKind::Section => Icon::Section,
            ToolKind::Wall => Icon::Wall,
            ToolKind::Floor => Icon::Floor,
            ToolKind::Door => Icon::Door,
            ToolKind::Window => Icon::Window,
            ToolKind::Subtract => Icon::Subtract,
            ToolKind::Unite => Icon::Unite,
            ToolKind::Intersect => Icon::Intersect,
            ToolKind::OuterShell => Icon::Unite,
            ToolKind::IntersectFaces => Icon::IntersectFaces,
            ToolKind::ChamferEdges => Icon::EdgeChamfer,
            ToolKind::FilletEdges => Icon::EdgeFillet,
            ToolKind::ThickenFaces => Icon::FaceThicken,
            ToolKind::FollowMe => Icon::FollowMe,
            ToolKind::Trim => Icon::Subtract,
            ToolKind::Split => Icon::Split,
            ToolKind::CutGeometry => Icon::Cut,
            ToolKind::JoinGeometry => Icon::Join,
            ToolKind::UnjoinGeometry => Icon::Unjoin,
            ToolKind::SwitchJoinOrder => Icon::SwitchJoin,
            ToolKind::Level => Icon::Level,
            ToolKind::Column => Icon::Column,
            ToolKind::Foundation => Icon::Foundation,
            ToolKind::Beam => Icon::Beam,
            ToolKind::Grid => Icon::Grid,
            ToolKind::ReferencePlane => Icon::ReferencePlane,
            ToolKind::WorkPlane => Icon::WorkPlane,
            ToolKind::Roof => Icon::Roof,
            ToolKind::Ceiling => Icon::Ceiling,
            ToolKind::Stair => Icon::Stair,
            ToolKind::Railing => Icon::Railing,
            ToolKind::Room => Icon::Room,
            ToolKind::TextNote => Icon::TextNote,
            ToolKind::Dimension => Icon::Dimension,
            ToolKind::AnnotationTag => Icon::Tag,
            ToolKind::ModelCurve => Icon::ModelLine,
            ToolKind::CurveTrim => Icon::CurveTrim,
            ToolKind::CurveSplit => Icon::CurveSplit,
            ToolKind::CurveExtend => Icon::CurveExtend,
            ToolKind::CurveMerge => Icon::CurveMerge,
            ToolKind::CurveFillet => Icon::CurveFillet,
            ToolKind::CurveChamfer => Icon::CurveChamfer,
            ToolKind::CurveBlend => Icon::CurveBlend,
            ToolKind::CurveOffset => Icon::CurveOffset,
            ToolKind::CurveRebuild => Icon::CurveRebuild,
            ToolKind::CurveDivide => Icon::CurveDivide,
            ToolKind::Pipe => Icon::Pipe,
            ToolKind::Duct => Icon::Duct,
            ToolKind::CableTray => Icon::CableTray,
            ToolKind::Conduit => Icon::Conduit,
            ToolKind::FlexPipe => Icon::FlexPipe,
            ToolKind::FlexDuct => Icon::FlexDuct,
            ToolKind::FamilyPlace => Icon::FamilyPlace,
        }
    }
}

type P2 = (f32, f32);
type P3 = [f32; 3];

/// Maps the 24-unit icon grid into a rect and holds the inks.
struct Pen<'a> {
    painter: &'a egui::Painter,
    min: Pos2,
    k: f32,
    ink: IconInks,
    /// One colour for everything (semantic colours included).
    mono: bool,
}

impl Pen<'_> {
    fn p(&self, (x, y): P2) -> Pos2 {
        Pos2::new(self.min.x + x * self.k, self.min.y + y * self.k)
    }
    /// A semantic colour, or the mono colour.
    fn sem(&self, c: Color32) -> Color32 {
        if self.mono {
            self.ink.line
        } else {
            c
        }
    }
    fn faces(&self) -> [Color32; 3] {
        [self.ink.top, self.ink.left, self.ink.right]
    }
    /// Width in grid units, kept at least 0.8 px.
    fn w(&self, units: f32) -> f32 {
        (units * self.k).max(0.8)
    }

    fn line(&self, pts: &[P2], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.p(*q)).collect();
        self.painter.add(Shape::line(v, Stroke::new(self.w(w), c)));
    }
    fn closed(&self, pts: &[P2], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.p(*q)).collect();
        self.painter
            .add(Shape::closed_line(v, Stroke::new(self.w(w), c)));
    }
    fn fill(&self, pts: &[P2], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.p(*q)).collect();
        self.painter.add(Shape::convex_polygon(v, c, Stroke::NONE));
    }
    fn rect_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
        self.fill(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], c);
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Color32) {
        self.closed(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], w, c);
    }
    fn circle(&self, c: P2, r: f32, w: f32, col: Color32) {
        self.painter
            .circle_stroke(self.p(c), r * self.k, Stroke::new(self.w(w), col));
    }
    fn dot(&self, c: P2, r: f32, col: Color32) {
        self.painter.circle_filled(self.p(c), r * self.k, col);
    }
    fn arc_pts(c: P2, rx: f32, ry: f32, a0: f32, a1: f32) -> Vec<P2> {
        let n = 24;
        (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                (c.0 + rx * a.cos(), c.1 + ry * a.sin())
            })
            .collect()
    }
    /// Arc from angle `a0` to `a1` (radians, y down) around `c`.
    fn arc(&self, c: P2, r: f32, a0: f32, a1: f32, w: f32, col: Color32) {
        self.line(&Self::arc_pts(c, r, r, a0, a1), w, col);
    }
    /// Filled arrow head with its tip at `tip`, pointing along `d`.
    fn head(&self, tip: P2, d: P2, s: f32, c: Color32) {
        let l = (d.0 * d.0 + d.1 * d.1).sqrt().max(1e-3);
        let (ux, uy) = (d.0 / l, d.1 / l);
        let (px, py) = (-uy, ux);
        let b = (tip.0 - ux * s * 1.3, tip.1 - uy * s * 1.3);
        self.fill(
            &[
                tip,
                (b.0 + px * s * 0.85, b.1 + py * s * 0.85),
                (b.0 - px * s * 0.85, b.1 - py * s * 0.85),
            ],
            c,
        );
    }
    /// Shaft and head from `a` to `b`.
    fn arrow(&self, a: P2, b: P2, w: f32, s: f32, c: Color32) {
        let d = (b.0 - a.0, b.1 - a.1);
        let l = (d.0 * d.0 + d.1 * d.1).sqrt().max(1e-3);
        let e = (b.0 - d.0 / l * s, b.1 - d.1 / l * s);
        self.line(&[a, e], w, c);
        self.head(b, d, s, c);
    }
    fn dashed(&self, pts: &[P2], w: f32, c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.p(*q)).collect();
        self.painter.extend(Shape::dashed_line(
            &v,
            Stroke::new(self.w(w), c),
            2.0 * self.k,
            1.6 * self.k,
        ));
    }

    // Isometric drawing: `o` is where the 3D origin lands on the grid,
    // x runs to the lower right, y to the lower left, z up.

    fn iso(o: P2, q: P3) -> P2 {
        (o.0 + (q[0] - q[1]) * C, o.1 + (q[0] + q[1]) * 0.5 - q[2])
    }
    fn isos(o: P2, qs: &[P3]) -> Vec<P2> {
        qs.iter().map(|q| Self::iso(o, *q)).collect()
    }
    /// The origin that centres an `a × b × h` box on `c`.
    fn fit(c: P2, a: f32, b: f32, h: f32) -> P2 {
        (c.0 - (a - b) * C / 2.0, c.1 - ((a + b) / 2.0 - h) / 2.0)
    }
    fn face(&self, o: P2, qs: &[P3], c: Color32) {
        self.fill(&Self::isos(o, qs), c);
    }
    fn edges(&self, o: P2, qs: &[P3], w: f32, c: Color32) {
        self.line(&Self::isos(o, qs), w, c);
    }
    /// A box from `lo` to `hi` with the given face colours (top, left,
    /// right) and a `line` outline.
    fn block_with(&self, o: P2, lo: P3, hi: P3, f: [Color32; 3]) {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        self.face(
            o,
            &[[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            f[0],
        );
        self.face(
            o,
            &[[x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1]],
            f[1],
        );
        self.face(
            o,
            &[[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
            f[2],
        );
        self.box_lines(o, lo, hi, 1.0, self.ink.line);
    }
    fn block(&self, o: P2, lo: P3, hi: P3) {
        self.block_with(o, lo, hi, self.faces());
    }
    /// The visible edges of a box (silhouette and the three front edges).
    fn box_lines(&self, o: P2, lo: P3, hi: P3, w: f32, c: Color32) {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let sil = Self::isos(
            o,
            &[
                [x0, y0, z1],
                [x1, y0, z1],
                [x1, y0, z0],
                [x1, y1, z0],
                [x0, y1, z0],
                [x0, y1, z1],
            ],
        );
        self.closed(&sil, w, c);
        self.edges(o, &[[x0, y1, z1], [x1, y1, z1], [x1, y0, z1]], w, c);
        self.edges(o, &[[x1, y1, z1], [x1, y1, z0]], w, c);
    }
    /// A centred `a × b × h` block; returns its origin.
    fn cube(&self, c: P2, a: f32, b: f32, h: f32) -> P2 {
        let o = Self::fit(c, a, b, h);
        self.block(o, [0.0; 3], [a, b, h]);
        o
    }
}

/// Inks that draw everything in shades of one colour.
fn mono_inks(c: Color32) -> IconInks {
    IconInks {
        line: c,
        top: c.gamma_multiply(0.15),
        left: c.gamma_multiply(0.4),
        right: c.gamma_multiply(0.7),
        new: c,
        modify: c,
    }
}

/// Draw `icon` into `rect` (square-fitted) in the brand icon colours of the
/// painter's theme. A translucent `fg` marks a disabled icon: it is then
/// drawn in shades of `fg` only.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, fg: Color32) {
    if fg.a() < 255 {
        paint_mono(painter, rect, icon, fg);
    } else {
        let dark = painter.ctx().global_style().visuals.dark_mode;
        draw(painter, rect, icon, *theme::icon_inks(dark), false);
    }
}

/// Draw `icon` into `rect` in shades of `color` only (icons on an accent
/// fill or a custom-coloured panel).
pub fn paint_mono(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    draw(painter, rect, icon, mono_inks(color), true);
}

fn draw(painter: &egui::Painter, rect: Rect, icon: Icon, ink: IconInks, mono: bool) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    let pen = Pen {
        painter,
        min: r.min,
        k: s / 24.0,
        ink,
        mono,
    };
    shapes(&pen, icon);
}

/// A cylinder (the central's store) with its top centre at `c`, radius `r`
/// across and `h` high.
fn cylinder(pen: &Pen<'_>, c: (f32, f32), r: f32, h: f32) {
    let (cx, cy) = c;
    let ry = r * 0.35;
    let IconInks {
        line, top, left, ..
    } = pen.ink;
    let mut side = Pen::arc_pts((cx, cy + h), r, ry, 0.0, PI);
    side.extend([(cx - r, cy), (cx + r, cy)]);
    pen.fill(&side, left);
    let lid = Pen::arc_pts((cx, cy), r, ry, 0.0, TAU);
    pen.fill(&lid, top);
    pen.closed(&lid, 1.3, line);
    pen.line(&[(cx - r, cy), (cx - r, cy + h)], 1.3, line);
    pen.line(&[(cx + r, cy), (cx + r, cy + h)], 1.3, line);
    pen.line(&Pen::arc_pts((cx, cy + h), r, ry, 0.0, PI), 1.3, line);
    pen.line(&Pen::arc_pts((cx, cy + h * 0.5), r, ry, 0.0, PI), 1.0, line);
}

fn shapes(pen: &Pen<'_>, icon: Icon) {
    let IconInks {
        line: ln,
        top,
        left,
        right,
        new,
        modify: md,
    } = pen.ink;
    let red = pen.sem(RED);
    let iso = Pen::iso;
    match icon {
        Icon::Select => {
            let pts = [
                (6.0, 3.0),
                (6.0, 19.0),
                (10.0, 15.5),
                (13.0, 21.5),
                (15.5, 20.3),
                (12.6, 14.4),
                (17.5, 14.0),
            ];
            pen.fill(&[pts[0], pts[1], pts[2], pts[5], pts[6]], top);
            pen.fill(&[pts[2], pts[3], pts[4], pts[5]], top);
            pen.closed(&pts, 1.4, ln);
        }
        Icon::Line => {
            pen.line(&[(4.5, 19.5), (19.5, 4.5)], 1.6, ln);
            pen.dot((4.5, 19.5), 2.4, new);
            pen.dot((19.5, 4.5), 2.4, new);
        }
        Icon::Rectangle => {
            let o = (12.0, 5.5);
            let q = Pen::isos(
                o,
                &[
                    [0.0, 0.0, 0.0],
                    [12.0, 0.0, 0.0],
                    [12.0, 12.0, 0.0],
                    [0.0, 12.0, 0.0],
                ],
            );
            pen.fill(&q, top);
            pen.closed(&q, 1.4, ln);
            pen.dot(q[0], 2.2, new);
            pen.dot(q[2], 2.2, new);
        }
        Icon::Circle => {
            let c = (12.0, 13.0);
            let e = Pen::arc_pts(c, 9.5, 5.5, 0.0, TAU);
            pen.fill(&e, top);
            pen.closed(&e, 1.4, ln);
            pen.line(&[c, (21.5, 13.0)], 1.4, new);
            pen.dot(c, 2.0, new);
        }
        Icon::Arc => {
            pen.arc((12.0, 17.0), 9.0, PI, TAU, 1.6, ln);
            pen.dot((3.0, 17.0), 2.2, new);
            pen.dot((21.0, 17.0), 2.2, new);
            pen.dot((12.0, 8.0), 2.2, new);
        }
        Icon::Polygon => {
            let pts: Vec<P2> = (0..6)
                .map(|i| {
                    let t = PI / 3.0 * i as f32;
                    (12.0 + 9.5 * t.cos(), 13.0 + 5.5 * t.sin())
                })
                .collect();
            pen.fill(&pts, top);
            pen.closed(&pts, 1.4, ln);
            pen.dot((12.0, 13.0), 2.0, new);
        }
        Icon::Freehand => {
            let pts = [
                (4.0, 18.0),
                (6.5, 12.5),
                (9.5, 15.5),
                (12.5, 8.5),
                (15.5, 12.5),
                (19.5, 5.5),
            ];
            pen.line(&pts, 1.6, ln);
            pen.dot(pts[0], 2.2, new);
            pen.dot(pts[5], 2.2, new);
        }
        Icon::Protractor => {
            let arc: Vec<P2> = (0..=12)
                .map(|i| {
                    let t = PI * i as f32 / 12.0;
                    (12.0 - 9.0 * t.cos(), 17.0 - 9.0 * t.sin())
                })
                .collect();
            pen.line(&arc, 1.5, ln);
            pen.line(&[(3.0, 17.0), (21.0, 17.0)], 1.5, ln);
            pen.line(&[(12.0, 17.0), (18.5, 7.0)], 1.4, new);
            pen.dot((12.0, 17.0), 2.0, md);
        }
        Icon::Axes => {
            let o = (8.0, 16.0);
            pen.line(&[o, (21.0, 19.0)], 1.6, new);
            pen.line(&[o, (18.0, 9.0)], 1.6, ln);
            pen.line(&[o, (8.0, 3.0)], 1.6, md);
            pen.dot(o, 2.2, md);
        }
        Icon::FlipAlong => {
            pen.line(&[(12.0, 3.0), (12.0, 21.0)], 1.2, md);
            let a = [(10.0, 7.0), (4.0, 12.0), (10.0, 17.0)];
            pen.fill(&a, top);
            pen.closed(&a, 1.4, ln);
            pen.closed(&[(14.0, 7.0), (20.0, 12.0), (14.0, 17.0)], 1.4, new);
        }
        Icon::PushPull => {
            let o = Pen::fit((12.0, 17.0), 12.0, 12.0, 4.0);
            pen.block(o, [0.0; 3], [12.0, 12.0, 4.0]);
            let t = iso(o, [6.0, 6.0, 4.0]);
            pen.arrow(t, (t.0, 2.0), 2.2, 3.2, md);
        }
        Icon::Offset => {
            let o = Pen::fit((12.0, 12.5), 14.0, 14.0, 3.0);
            pen.block(o, [0.0; 3], [14.0, 14.0, 3.0]);
            let q = Pen::isos(
                o,
                &[
                    [3.5, 3.5, 3.0],
                    [10.5, 3.5, 3.0],
                    [10.5, 10.5, 3.0],
                    [3.5, 10.5, 3.0],
                ],
            );
            pen.closed(&q, 1.8, md);
        }
        Icon::Move => {
            let o = Pen::fit((8.0, 15.0), 8.0, 8.0, 8.0);
            pen.block(o, [0.0; 3], [8.0, 8.0, 8.0]);
            pen.arrow((12.0, 10.5), (22.0, 4.7), 2.4, 3.4, md);
        }
        Icon::Copy => {
            let o2 = Pen::fit((16.5, 9.0), 6.0, 6.0, 6.0);
            pen.box_lines(o2, [0.0; 3], [6.0, 6.0, 6.0], 1.4, new);
            let o = Pen::fit((7.0, 16.0), 6.0, 6.0, 6.0);
            pen.block(o, [0.0; 3], [6.0, 6.0, 6.0]);
            pen.line(&[(17.0, 19.5), (23.0, 19.5)], 2.0, md);
            pen.line(&[(20.0, 16.5), (20.0, 22.5)], 2.0, md);
        }
        Icon::Rotate => {
            let o = Pen::fit((12.0, 13.0), 7.0, 7.0, 7.0);
            pen.block(o, [0.0; 3], [7.0, 7.0, 7.0]);
            let c = (12.0, 15.0);
            let a = Pen::arc_pts(c, 10.5, 6.5, 0.15, PI - 0.15);
            pen.line(&a, 2.0, md);
            let n = a.len();
            let d = (a[n - 1].0 - a[n - 3].0, a[n - 1].1 - a[n - 3].1);
            pen.head((a[n - 1].0 - 0.5, a[n - 1].1 - 1.2), d, 3.0, md);
        }
        Icon::Scale => {
            let o = Pen::fit((9.0, 15.0), 7.0, 7.0, 7.0);
            pen.block(o, [0.0; 3], [7.0, 7.0, 7.0]);
            let big = Pen::fit((12.0, 11.5), 12.0, 12.0, 12.0);
            let q = Pen::isos(
                big,
                &[[0.0, 0.0, 12.0], [12.0, 0.0, 12.0], [12.0, 0.0, 0.0]],
            );
            pen.dashed(&q, 1.1, ln);
            pen.arrow(iso(o, [7.0, 0.0, 7.0]), q[1], 2.0, 3.0, md);
        }
        Icon::Mirror => {
            let o = Pen::fit((6.5, 13.0), 5.0, 3.0, 9.0);
            pen.block(o, [0.0; 3], [5.0, 3.0, 9.0]);
            let o2 = Pen::fit((17.5, 13.0), 3.0, 5.0, 9.0);
            pen.box_lines(o2, [0.0; 3], [3.0, 5.0, 9.0], 1.4, new);
            pen.line(&[(12.0, 2.0), (12.0, 22.0)], 2.0, md);
        }
        Icon::Align => {
            pen.rect_fill(7.0, 5.0, 20.0, 10.0, left);
            pen.rect(7.0, 5.0, 20.0, 10.0, 1.2, ln);
            pen.rect_fill(7.0, 14.0, 15.0, 19.0, left);
            pen.rect(7.0, 14.0, 15.0, 19.0, 1.2, ln);
            pen.line(&[(4.0, 2.5), (4.0, 21.5)], 2.2, md);
        }
        Icon::Eraser => {
            let body = [(10.0, 5.0), (19.0, 14.0), (14.0, 19.0), (5.0, 10.0)];
            pen.fill(&body, top);
            pen.fill(&[(10.0, 5.0), (15.0, 0.0), (24.0, 9.0), (19.0, 14.0)], top);
            pen.fill(&[(5.0, 10.0), (10.0, 5.0), (14.5, 9.5), (9.5, 14.5)], red);
            pen.closed(&body, 1.3, ln);
            pen.line(&[(4.0, 21.5), (20.0, 21.5)], 1.3, ln);
        }
        Icon::Paint => {
            let body = [(4.0, 10.0), (15.0, 10.0), (14.0, 21.0), (5.0, 21.0)];
            pen.fill(&body, left);
            pen.closed(&body, 1.2, ln);
            let rim = Pen::arc_pts((9.5, 10.0), 5.5, 2.0, 0.0, TAU);
            pen.fill(&rim, top);
            pen.closed(&rim, 1.2, ln);
            pen.arc((9.5, 10.0), 5.0, PI + 0.3, TAU - 0.3, 1.2, ln);
            pen.line(&[(13.5, 9.0), (18.0, 11.0), (19.0, 15.0)], 2.2, md);
            pen.dot((19.0, 17.0), 2.4, md);
        }
        Icon::Tape => {
            pen.dot((8.5, 12.5), 6.5, left);
            pen.circle((8.5, 12.5), 6.5, 1.3, ln);
            pen.dot((8.5, 12.5), 2.3, top);
            pen.circle((8.5, 12.5), 2.3, 1.0, ln);
            pen.rect_fill(9.0, 16.0, 22.0, 19.0, top);
            pen.rect(9.0, 16.0, 22.0, 19.0, 1.0, ln);
            for i in 0..4 {
                let x = 12.0 + i as f32 * 2.6;
                pen.line(
                    &[(x, 16.0), (x, if i % 2 == 0 { 17.8 } else { 17.0 })],
                    0.9,
                    ln,
                );
            }
            pen.line(&[(22.0, 15.0), (22.0, 20.0)], 1.6, new);
        }
        Icon::Section => {
            let o = Pen::fit((12.0, 13.0), 12.0, 12.0, 8.0);
            pen.block(o, [0.0; 3], [6.0, 12.0, 8.0]);
            let q = Pen::isos(
                o,
                &[
                    [6.0, -1.5, 10.0],
                    [6.0, 13.5, 10.0],
                    [6.0, 13.5, -1.0],
                    [6.0, -1.5, -1.0],
                ],
            );
            pen.closed(&q, 1.4, md);
        }
        Icon::Wall => {
            pen.cube((12.0, 12.0), 15.0, 3.5, 9.0);
        }
        Icon::Floor => {
            pen.cube((12.0, 12.0), 14.0, 12.0, 2.5);
        }
        Icon::Door => {
            let o = Pen::fit((12.0, 12.0), 14.0, 3.0, 12.0);
            pen.block(o, [0.0; 3], [14.0, 3.0, 12.0]);
            let leaf = [
                [4.0, 3.0, 0.0],
                [9.5, 3.0, 0.0],
                [9.5, 3.0, 9.5],
                [4.0, 3.0, 9.5],
            ];
            pen.face(o, &leaf, pen.sem(WOOD));
            pen.edges(o, &[leaf[0], leaf[3], leaf[2], leaf[1]], 1.0, ln);
            pen.dot(iso(o, [8.5, 3.0, 4.8]), 0.9, ln);
        }
        Icon::Window => {
            let o = Pen::fit((12.0, 12.0), 14.0, 3.0, 12.0);
            pen.block(o, [0.0; 3], [14.0, 3.0, 12.0]);
            let g = [
                [3.5, 3.0, 3.5],
                [10.5, 3.0, 3.5],
                [10.5, 3.0, 9.5],
                [3.5, 3.0, 9.5],
            ];
            pen.face(o, &g, top);
            pen.edges(o, &[g[0], g[1], g[2], g[3], g[0]], 1.0, ln);
            pen.edges(o, &[[7.0, 3.0, 3.5], [7.0, 3.0, 9.5]], 0.9, ln);
            pen.edges(o, &[[3.5, 3.0, 6.5], [10.5, 3.0, 6.5]], 0.9, ln);
        }
        Icon::Roof => {
            let (a, b, hw, hr) = (11.0, 10.0, 4.0, 6.0);
            let o = Pen::fit((12.0, 12.0), a, b, hw + hr);
            let o = (o.0, o.1);
            pen.block(o, [0.0; 3], [a, b, hw]);
            let r0 = [0.0, b / 2.0, hw + hr];
            let r1 = [a, b / 2.0, hw + hr];
            pen.face(o, &[[a, 0.0, hw], [a, b, hw], r1], right);
            pen.face(o, &[[0.0, b, hw], [a, b, hw], r1, r0], top);
            pen.edges(o, &[[0.0, b, hw], r0, r1, [a, 0.0, hw]], 1.0, ln);
            pen.edges(o, &[[a, b, hw], r1], 1.0, ln);
            pen.edges(o, &[r0, [-0.6, b / 2.0 - 0.3, hw + hr - 0.6]], 1.0, ln);
        }
        Icon::Column => {
            pen.cube((12.0, 12.0), 5.0, 5.0, 15.0);
        }
        Icon::Stair => {
            let o = Pen::fit((12.0, 12.0), 9.0, 12.0, 12.0);
            let o = (o.0, o.1 + 6.0);
            for i in (0..3).rev() {
                let y0 = -4.0 * (i as f32 + 1.0);
                pen.block(
                    o,
                    [0.0, y0 + 6.0, 0.0],
                    [9.0, y0 + 10.0, 4.0 * (i as f32 + 1.0)],
                );
            }
        }
        Icon::Level => {
            pen.dashed(&[(2.0, 19.0), (22.0, 19.0)], 1.0, ln);
            pen.line(&[(2.0, 11.0), (15.0, 11.0)], 1.6, ln);
            pen.fill(&[(15.0, 11.0), (21.0, 5.5), (21.0, 16.5)], new);
            pen.closed(&[(15.0, 11.0), (21.0, 5.5), (21.0, 16.5)], 1.0, ln);
        }
        Icon::Subtract | Icon::Unite | Icon::Intersect => {
            let o = Pen::fit((12.0, 12.5), 12.0, 12.0, 10.0);
            let (slab, h) = (12.0, 4.0);
            let (t0, t1, th) = (3.5, 8.5, 10.0);
            match icon {
                Icon::Unite => {
                    pen.block(o, [0.0; 3], [slab, slab, h]);
                    pen.block(o, [t0, t0, h], [t1, t1, th]);
                    pen.line(&[(17.5, 4.5), (22.5, 4.5)], 2.0, md);
                    pen.line(&[(20.0, 2.0), (20.0, 7.0)], 2.0, md);
                }
                Icon::Intersect => {
                    let ghost = ln.gamma_multiply(0.5);
                    pen.box_lines(o, [0.0; 3], [slab, slab, h], 1.0, ghost);
                    pen.box_lines(o, [t0, t0, 0.0], [t1, t1, th], 1.0, ghost);
                    pen.block(o, [t0, t0, 0.0], [t1, t1, h]);
                }
                _ => {
                    pen.block(o, [0.0; 3], [slab, slab, h]);
                    let hole = [[t0, t0, h], [t1, t0, h], [t1, t1, h], [t0, t1, h]];
                    pen.face(o, &hole, right);
                    pen.edges(o, &[hole[0], hole[1], hole[2], hole[3], hole[0]], 1.0, ln);
                    pen.box_lines(o, [t0, t0, h + 1.5], [t1, t1, th + 1.5], 1.4, md);
                }
            }
        }
        Icon::IntersectFaces => {
            let o = Pen::fit((12.0, 12.5), 12.0, 12.0, 10.0);
            pen.box_lines(o, [0.0, 0.0, 3.0], [12.0, 12.0, 6.0], 1.0, ln);
            pen.box_lines(o, [4.5, 0.0, 0.0], [7.5, 12.0, 10.0], 1.0, ln);
            for x in [4.5, 7.5] {
                pen.edges(o, &[[x, 0.0, 6.0], [x, 12.0, 6.0]], 2.0, md);
                pen.edges(o, &[[x, 0.0, 3.0], [x, 0.0, 6.0]], 2.0, md);
            }
        }
        Icon::EdgeChamfer => {
            let o = Pen::fit((12.0, 12.5), 12.0, 12.0, 8.0);
            let [top, left, right] = pen.faces();
            let lid = [
                [0.0, 0.0, 8.0],
                [9.0, 0.0, 8.0],
                [9.0, 12.0, 8.0],
                [0.0, 12.0, 8.0],
            ];
            let back = [
                [0.0, 12.0, 0.0],
                [12.0, 12.0, 0.0],
                [12.0, 12.0, 5.0],
                [9.0, 12.0, 8.0],
                [0.0, 12.0, 8.0],
            ];
            let side = [
                [12.0, 0.0, 0.0],
                [12.0, 12.0, 0.0],
                [12.0, 12.0, 5.0],
                [12.0, 0.0, 5.0],
            ];
            let bevel = [
                [9.0, 0.0, 8.0],
                [12.0, 0.0, 5.0],
                [12.0, 12.0, 5.0],
                [9.0, 12.0, 8.0],
            ];
            pen.face(o, &lid, top);
            pen.face(o, &back, left);
            pen.face(o, &side, right);
            pen.face(o, &bevel, md);
            for f in [&lid[..], &back[..], &side[..]] {
                let mut ring = f.to_vec();
                ring.push(f[0]);
                pen.edges(o, &ring, 1.0, ln);
            }
            let mut ring = bevel.to_vec();
            ring.push(bevel[0]);
            pen.edges(o, &ring, 1.4, md);
        }
        Icon::EdgeFillet => {
            let o = Pen::fit((12.0, 12.5), 12.0, 12.0, 8.0);
            let [top, left, right] = pen.faces();
            // A quarter round of radius 4 about (8, ·, 4), from the lid to the side.
            let arc = |y: f32| -> Vec<[f32; 3]> {
                (0..=6)
                    .map(|i| {
                        let a = std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
                        [8.0 + 4.0 * a.sin(), y, 4.0 + 4.0 * a.cos()]
                    })
                    .collect()
            };
            let lid = [
                [0.0, 0.0, 8.0],
                [8.0, 0.0, 8.0],
                [8.0, 12.0, 8.0],
                [0.0, 12.0, 8.0],
            ];
            let mut back = vec![[0.0, 12.0, 0.0], [12.0, 12.0, 0.0]];
            back.extend(arc(12.0).into_iter().rev());
            back.push([0.0, 12.0, 8.0]);
            let side = [
                [12.0, 0.0, 0.0],
                [12.0, 12.0, 0.0],
                [12.0, 12.0, 4.0],
                [12.0, 0.0, 4.0],
            ];
            let (front, rear) = (arc(0.0), arc(12.0));
            pen.face(o, &lid, top);
            pen.face(o, &back, left);
            pen.face(o, &side, right);
            for i in 0..front.len() - 1 {
                let strip = [front[i], front[i + 1], rear[i + 1], rear[i]];
                pen.face(o, &strip, md);
            }
            for f in [&lid[..], &back[..], &side[..]] {
                let mut ring = f.to_vec();
                ring.push(f[0]);
                pen.edges(o, &ring, 1.0, ln);
            }
            pen.edges(o, &front, 1.4, md);
        }
        Icon::FaceThicken => {
            let o = Pen::fit((12.0, 14.0), 12.0, 12.0, 9.0);
            pen.block(o, [0.0; 3], [12.0, 12.0, 2.5]);
            pen.block(o, [0.0, 0.0, 2.5], [2.5, 12.0, 9.0]);
            let t = iso(o, [7.5, 6.0, 2.5]);
            pen.arrow(t, (t.0, t.1 - 7.0), 2.0, 3.0, md);
        }
        Icon::FaceMerge => {
            // A slab whose top seam is erased: dashes where the edge was.
            let o = Pen::fit((12.0, 13.0), 12.0, 12.0, 3.0);
            pen.block(o, [0.0; 3], [12.0, 12.0, 3.0]);
            for (a, b) in [(0.5, 3.0), (4.75, 7.25), (9.0, 11.5)] {
                pen.edges(o, &[[6.0, a, 3.0], [6.0, b, 3.0]], 1.6, md);
            }
        }
        Icon::FaceFromEdges => {
            // A closed loop of edges that gets its face.
            let o = Pen::fit((12.0, 12.5), 12.0, 12.0, 0.0);
            let [top, _, _] = pen.faces();
            let ring = [
                [0.0, 0.0, 0.0],
                [12.0, 0.0, 0.0],
                [12.0, 12.0, 0.0],
                [0.0, 12.0, 0.0],
            ];
            pen.face(o, &ring, top);
            let mut closed = ring.to_vec();
            closed.push(ring[0]);
            pen.edges(o, &closed, 1.6, md);
        }
        Icon::FollowMe => {
            let o = Pen::fit((12.0, 13.0), 14.0, 14.0, 6.0);
            let [top, left, _] = pen.faces();
            // The path: a quarter arc on the ground from the profile's foot.
            let path: Vec<[f32; 3]> = (0..=8)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 * i as f32 / 8.0;
                    [14.0 - 12.0 * a.sin(), 14.0 - 12.0 * a.cos(), 0.0]
                })
                .collect();
            let tube: Vec<[f32; 3]> = path.iter().map(|p| [p[0], p[1], 6.0]).collect();
            for i in 0..path.len() - 1 {
                let band = [tube[i], tube[i + 1], path[i + 1], path[i]];
                pen.face(o, &band, top);
            }
            let profile = [
                [14.0, 2.0, 0.0],
                [14.0, 2.0, 6.0],
                [14.0, 0.0, 6.0],
                [14.0, 0.0, 0.0],
            ];
            pen.face(o, &profile, left);
            pen.edges(o, &tube, 1.0, ln);
            pen.edges(o, &path, 1.4, md);
        }
        Icon::Cut => {
            let o = Pen::fit((12.0, 12.0), 14.0, 7.0, 10.0);
            pen.block(o, [0.0, 0.0, 0.0], [14.0, 3.0, 10.0]);
            let hole = [
                [5.0, 3.0, 3.0],
                [10.0, 3.0, 3.0],
                [10.0, 3.0, 8.0],
                [5.0, 3.0, 8.0],
            ];
            pen.face(o, &hole, pen.ink.top);
            pen.box_lines(o, [5.0, 3.0, 3.0], [10.0, 7.0, 8.0], 1.4, md);
        }
        Icon::Join | Icon::Unjoin | Icon::SwitchJoin => {
            let o = Pen::fit((12.0, 12.0), 13.0, 13.0, 8.0);
            let gap = if icon == Icon::Unjoin { 3.0 } else { 0.0 };
            pen.block(o, [0.0, 0.0, 0.0], [13.0, 3.0, 8.0]);
            pen.block(o, [10.0, 3.0 + gap, 0.0], [13.0, 13.0, 8.0]);
            match icon {
                Icon::Join => {
                    pen.edges(
                        o,
                        &[[10.0, 3.0, 8.0], [13.0, 3.0, 8.0], [13.0, 3.0, 0.0]],
                        2.0,
                        md,
                    );
                }
                Icon::Unjoin => {
                    let a = iso(o, [7.0, 4.25, 8.0]);
                    let b = iso(o, [17.0, 4.25, 8.0]);
                    pen.dashed(&[a, b], 2.0, md);
                }
                _ => {
                    let c = iso(o, [11.5, 1.5, 8.0]);
                    let pts = Pen::arc_pts((c.0, c.1 - 3.0), 5.5, 3.5, PI, TAU);
                    pen.line(&pts, 1.8, md);
                    let n = pts.len();
                    pen.head(
                        (pts[n - 1].0 + 0.2, pts[n - 1].1 + 1.8),
                        (0.0, 1.0),
                        2.6,
                        md,
                    );
                }
            }
        }
        Icon::Delete => {
            pen.line(&[(5.0, 5.0), (19.0, 19.0)], 2.4, red);
            pen.line(&[(19.0, 5.0), (5.0, 19.0)], 2.4, red);
        }
        Icon::Pin | Icon::Unpin => {
            let head = [(8.0, 3.0), (16.0, 3.0), (15.0, 10.0), (9.0, 10.0)];
            if icon == Icon::Pin {
                pen.fill(&head, left);
                pen.rect_fill(5.0, 10.0, 19.0, 13.0, right);
            }
            pen.closed(&head, 1.2, ln);
            pen.rect(5.0, 10.0, 19.0, 13.0, 1.2, ln);
            pen.line(&[(12.0, 13.0), (12.0, 22.0)], 1.6, ln);
            if icon == Icon::Unpin {
                pen.line(&[(3.5, 20.5), (20.5, 3.5)], 2.0, red);
            }
        }
        Icon::Hide | Icon::Unhide => {
            let up = Pen::arc_pts((12.0, 19.0), 12.0, 12.0, -PI + 0.6, -0.6);
            let dn = Pen::arc_pts((12.0, 5.0), 12.0, 12.0, 0.6, PI - 0.6);
            let mut eye = up.clone();
            eye.extend(dn.iter().skip(1));
            pen.fill(&eye, top);
            pen.closed(&eye, 1.4, ln);
            pen.dot((12.0, 12.0), 3.4, new);
            if icon == Icon::Hide {
                pen.line(&[(4.0, 20.0), (20.0, 4.0)], 2.0, ln);
            }
        }
        Icon::Undo | Icon::Redo => {
            let flip = icon == Icon::Redo;
            let x = |v: f32| if flip { 24.0 - v } else { v };
            let pts: Vec<P2> = Pen::arc_pts((12.0, 13.5), 7.0, 6.5, -FRAC_PI_2, FRAC_PI_2)
                .into_iter()
                .map(|(px, py)| (x(px), py))
                .collect();
            let mut all = vec![(x(8.0), 7.0)];
            all.extend(pts);
            all.push((x(7.0), 20.0));
            pen.line(&all, 1.8, ln);
            pen.head((x(3.5), 7.0), (if flip { 1.0 } else { -1.0 }, 0.0), 3.2, ln);
        }
        Icon::Save => {
            pen.closed(
                &[
                    (4.0, 4.0),
                    (17.0, 4.0),
                    (20.0, 7.0),
                    (20.0, 20.0),
                    (4.0, 20.0),
                ],
                1.4,
                ln,
            );
            pen.rect_fill(7.0, 12.0, 17.0, 20.0, left);
            pen.rect(7.0, 12.0, 17.0, 20.0, 1.2, ln);
            pen.rect(8.0, 4.0, 15.0, 8.5, 1.2, ln);
        }
        Icon::Open => {
            pen.closed(
                &[
                    (3.0, 5.0),
                    (9.0, 5.0),
                    (11.0, 7.5),
                    (19.0, 7.5),
                    (19.0, 19.0),
                    (3.0, 19.0),
                ],
                1.4,
                ln,
            );
            let flap = [(6.0, 11.0), (22.0, 11.0), (19.0, 19.0), (3.0, 19.0)];
            pen.fill(&flap, left);
            pen.closed(&flap, 1.2, ln);
        }
        Icon::New => {
            pen.closed(
                &[
                    (5.0, 3.0),
                    (14.0, 3.0),
                    (19.0, 8.0),
                    (19.0, 21.0),
                    (5.0, 21.0),
                ],
                1.4,
                ln,
            );
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)], 1.2, ln);
            pen.line(&[(12.0, 11.0), (12.0, 18.0)], 2.0, new);
            pen.line(&[(8.5, 14.5), (15.5, 14.5)], 2.0, new);
        }
        Icon::Paste => {
            pen.rect(5.0, 5.0, 19.0, 21.0, 1.4, ln);
            pen.rect_fill(8.5, 3.0, 15.5, 7.0, left);
            pen.rect(8.5, 3.0, 15.5, 7.0, 1.2, ln);
            pen.line(&[(8.0, 11.5), (16.0, 11.5)], 1.2, ln);
            pen.line(&[(8.0, 15.0), (16.0, 15.0)], 1.2, ln);
            pen.line(&[(8.0, 18.0), (13.0, 18.0)], 1.2, ln);
        }
        Icon::ZoomExtents => {
            for (x, y, dx, dy) in [
                (2.5, 2.5, 1.0, 1.0),
                (21.5, 2.5, -1.0, 1.0),
                (21.5, 21.5, -1.0, -1.0),
                (2.5, 21.5, 1.0, -1.0),
            ] {
                pen.line(&[(x + dx * 5.0, y), (x, y), (x, y + dy * 5.0)], 1.6, ln);
            }
            pen.cube((12.0, 12.0), 7.0, 7.0, 7.0);
        }
        Icon::ViewIso | Icon::ViewTop | Icon::ViewFront => {
            let f = match icon {
                Icon::ViewIso => pen.faces(),
                Icon::ViewTop => [left, Color32::TRANSPARENT, Color32::TRANSPARENT],
                _ => [Color32::TRANSPARENT, left, Color32::TRANSPARENT],
            };
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 11.0);
            pen.block_with(o, [0.0; 3], [11.0, 11.0, 11.0], f);
        }
        Icon::Parallel => {
            let o = Pen::fit((15.0, 13.0), 7.0, 7.0, 7.0);
            pen.block(o, [0.0; 3], [7.0, 7.0, 7.0]);
            for y in [6.0, 12.0, 18.0] {
                pen.line(&[(1.5, y), (8.0, y)], 1.3, ln);
            }
        }
        Icon::Panels => {
            pen.rect_fill(15.0, 4.0, 21.0, 20.0, left);
            pen.rect(3.0, 4.0, 21.0, 20.0, 1.4, ln);
            pen.line(&[(15.0, 4.0), (15.0, 20.0)], 1.2, ln);
            pen.line(&[(15.0, 12.0), (21.0, 12.0)], 1.2, ln);
        }
        Icon::ResetLayout => {
            pen.rect_fill(15.0, 4.0, 21.0, 20.0, left);
            pen.rect(3.0, 4.0, 21.0, 20.0, 1.4, ln);
            pen.line(&[(15.0, 4.0), (15.0, 20.0)], 1.2, ln);
            pen.arc((9.0, 12.0), 3.8, -2.2, 2.6, 1.6, new);
            let a = -2.2f32;
            pen.head(
                (9.0 + 3.8 * a.cos() + 0.6, 12.0 + 3.8 * a.sin() - 0.6),
                (1.0, -0.6),
                2.2,
                new,
            );
        }
        Icon::Settings => {
            let n = 8;
            let mut pts = Vec::new();
            for i in 0..n {
                let t = TAU * i as f32 / n as f32;
                for (dt, r) in [(-0.22, 6.5), (-0.14, 9.0), (0.14, 9.0), (0.22, 6.5)] {
                    pts.push((12.0 + r * (t + dt).cos(), 12.0 + r * (t + dt).sin()));
                }
            }
            pen.closed(&pts, 1.3, ln);
            pen.dot((12.0, 12.0), 3.0, left);
            pen.circle((12.0, 12.0), 3.0, 1.2, ln);
        }
        Icon::Materials => {
            pen.dot((8.5, 9.0), 5.0, pen.sem(WOOD));
            pen.dot((15.5, 9.0), 5.0, left);
            pen.dot((12.0, 15.5), 5.0, pen.sem(GREY[1]));
            for c in [(8.5, 9.0), (15.5, 9.0), (12.0, 15.5)] {
                pen.circle(c, 5.0, 1.0, ln);
            }
        }
        Icon::ViewScale => {
            pen.fill(&[(2.0, 14.0), (22.0, 8.0), (22.0, 13.0), (2.0, 19.0)], top);
            pen.closed(
                &[(2.0, 14.0), (22.0, 8.0), (22.0, 13.0), (2.0, 19.0)],
                1.3,
                ln,
            );
            for (i, l) in [(0.0, 3.0), (1.0, 2.0), (2.0, 3.0), (3.0, 2.0), (4.0, 3.0)] {
                let x = 5.0 + i * 3.7;
                let y = 14.0 - (x - 2.0) * 0.3;
                pen.line(&[(x, y), (x, y + l)], 1.1, if l > 2.5 { new } else { ln });
            }
        }
        Icon::DetailCoarse | Icon::DetailMedium | Icon::DetailFine => {
            pen.rect_fill(5.0, 3.0, 19.0, 21.0, top);
            let n = match icon {
                Icon::DetailCoarse => 1,
                Icon::DetailMedium => 2,
                _ => 3,
            };
            let w = 14.0 / n as f32;
            for i in 0..n {
                let x0 = 5.0 + w * i as f32;
                if i % 2 == 1 {
                    pen.rect_fill(x0, 3.0, x0 + w, 21.0, left);
                }
                if i > 0 {
                    pen.line(&[(x0, 3.0), (x0, 21.0)], 1.0, ln);
                }
            }
            if n == 3 {
                for k in 0..4 {
                    let y = 6.0 + k as f32 * 4.0;
                    pen.line(&[(5.6, y + 2.5), (9.2, y)], 0.9, new);
                }
            }
            pen.rect(5.0, 3.0, 19.0, 21.0, 1.4, ln);
        }
        Icon::SunPath => {
            pen.dashed(&Pen::arc_pts((12.0, 18.0), 9.5, 9.5, PI, TAU), 1.2, ln);
            pen.line(&[(2.0, 18.0), (22.0, 18.0)], 1.3, ln);
            pen.dot((15.5, 9.3), 3.2, pen.sem(WARM));
            pen.circle((15.5, 9.3), 3.2, 1.0, ln);
        }
        Icon::Shadows => {
            pen.fill(
                &[(10.0, 17.0), (17.0, 17.0), (22.0, 21.0), (15.0, 21.0)],
                ln,
            );
            let o = Pen::fit((9.0, 11.0), 7.0, 7.0, 9.0);
            pen.block(o, [0.0; 3], [7.0, 7.0, 9.0]);
        }
        Icon::CropView => {
            pen.line(&[(7.0, 2.0), (7.0, 17.0), (22.0, 17.0)], 1.8, ln);
            pen.line(&[(2.0, 7.0), (17.0, 7.0), (17.0, 22.0)], 1.8, new);
        }
        Icon::CropRegion => {
            pen.dashed(
                &[
                    (4.0, 5.0),
                    (20.0, 5.0),
                    (20.0, 19.0),
                    (4.0, 19.0),
                    (4.0, 5.0),
                ],
                1.3,
                ln,
            );
            for c in [(4.0, 5.0), (20.0, 5.0), (20.0, 19.0), (4.0, 19.0)] {
                pen.rect_fill(c.0 - 1.8, c.1 - 1.8, c.0 + 1.8, c.1 + 1.8, new);
            }
        }
        Icon::TemporaryViewProperties => {
            pen.rect_fill(2.0, 4.0, 18.0, 17.0, top);
            pen.rect(2.0, 4.0, 18.0, 17.0, 1.4, ln);
            pen.dot((17.0, 16.0), 5.5, pen.sem(PAPER));
            pen.circle((17.0, 16.0), 5.5, 1.3, ln);
            pen.line(&[(17.0, 12.5), (17.0, 16.0), (19.6, 17.5)], 1.3, md);
        }
        Icon::HideIsolate => {
            pen.line(&[(2.0, 10.0), (22.0, 10.0)], 1.3, ln);
            for cx in [7.0, 17.0] {
                let lens = Pen::arc_pts((cx, 10.5), 4.5, 4.5, 0.0, PI);
                let mut l = vec![(cx - 4.5, 10.0), (cx + 4.5, 10.0)];
                l.extend(lens);
                pen.fill(&l, left);
                pen.closed(&l, 1.3, ln);
            }
            pen.arc((12.0, 11.5), 1.8, PI, TAU, 1.3, ln);
        }
        Icon::RevealHidden => {
            let bulb = Pen::arc_pts((12.0, 9.5), 6.5, 6.5, 0.75 * PI, 2.25 * PI);
            let mut b = bulb.clone();
            b.push((9.5, 16.0));
            pen.fill(&b, pen.sem(BULB));
            pen.line(&bulb, 1.3, ln);
            pen.line(&[(7.4, 14.1), (9.5, 16.5), (9.5, 18.0)], 1.3, ln);
            pen.line(&[(16.6, 14.1), (14.5, 16.5), (14.5, 18.0)], 1.3, ln);
            pen.line(&[(9.5, 18.5), (14.5, 18.5)], 1.3, ln);
            pen.line(&[(10.0, 20.5), (14.0, 20.5)], 1.3, ln);
        }
        Icon::WorksharingDisplay => {
            for (c, f) in [((9.0, 8.0), left), ((15.0, 10.0), top)] {
                pen.dot(c, 3.2, f);
                pen.circle(c, 3.2, 1.2, ln);
                let body = Pen::arc_pts((c.0, c.1 + 10.0), 5.5, 5.0, PI, TAU);
                pen.fill(&body, f);
                pen.line(&body, 1.2, ln);
            }
        }
        Icon::TagAll => {
            for (dx, dy) in [(0.0, 0.0), (4.0, 8.0)] {
                let tag = [
                    (3.0 + dx, 3.0 + dy),
                    (13.0 + dx, 3.0 + dy),
                    (16.5 + dx, 6.5 + dy),
                    (13.0 + dx, 10.0 + dy),
                    (3.0 + dx, 10.0 + dy),
                ];
                pen.fill(&tag, top);
                pen.closed(&tag, 1.2, ln);
                pen.line(&[(5.5 + dx, 6.5 + dy), (11.5 + dx, 6.5 + dy)], 1.1, ln);
            }
            pen.dot((20.0, 20.0), 2.2, new);
        }
        Icon::LoadFamily => {
            let folder = [
                (2.0, 9.0),
                (8.0, 9.0),
                (10.0, 11.0),
                (22.0, 11.0),
                (22.0, 21.0),
                (2.0, 21.0),
            ];
            pen.fill(&folder, left);
            pen.closed(&folder, 1.2, ln);
            pen.cube((13.0, 9.0), 5.0, 5.0, 4.0);
            pen.arrow((13.0, 19.0), (13.0, 13.5), 1.8, 2.6, md);
        }
        Icon::ProjectParameters => {
            for (i, y) in [6.0, 12.0, 18.0].into_iter().enumerate() {
                pen.dot((5.0, y), 1.8, if i == 1 { new } else { ln });
                pen.line(&[(8.0, y), (13.0, y)], 1.3, ln);
                pen.rect(14.5, y - 2.5, 21.0, y + 2.5, 1.1, ln);
            }
        }
        Icon::FlexPipe | Icon::FlexDuct => {
            // An S-shaped flexible run: a thick outline with the face
            // colour inside, ribs across the duct.
            let s: Vec<P2> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    (3.0 + 18.0 * t, 12.0 - 5.0 * (t * TAU).sin())
                })
                .collect();
            let duct = matches!(icon, Icon::FlexDuct);
            let (outer, inner) = if duct { (6.0, 3.8) } else { (4.0, 2.0) };
            pen.line(&s, outer, ln);
            pen.line(&s, inner, if duct { left } else { top });
            if duct {
                for k in (2..23).step_by(4) {
                    let (a, b) = (s[k], s[k + 1]);
                    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                    let l = (dx * dx + dy * dy).sqrt().max(1e-3);
                    let (nx, ny) = (-dy / l * 2.2, dx / l * 2.2);
                    pen.line(&[(a.0 + nx, a.1 + ny), (a.0 - nx, a.1 - ny)], 0.9, ln);
                }
            }
            pen.dot(s[0], 1.6, new);
            pen.dot(s[24], 1.6, new);
        }
        Icon::AnalyticalModel => {
            let pts = [(4.0, 20.0), (4.0, 6.0), (20.0, 6.0), (20.0, 20.0)];
            pen.line(&pts, 1.3, ln);
            pen.line(&[(4.0, 13.0), (20.0, 13.0)], 1.3, ln);
            pen.line(&[(4.0, 13.0), (20.0, 6.0)], 1.0, ln);
            for p in [pts[0], pts[1], pts[2], pts[3], (4.0, 13.0), (20.0, 13.0)] {
                pen.dot(p, 1.9, new);
            }
        }
        Icon::Phases => {
            pen.line(&[(3.0, 12.0), (21.0, 12.0)], 1.3, ln);
            pen.dot((5.0, 12.0), 2.4, pen.sem(GREY[1]));
            pen.dot((12.0, 12.0), 2.8, new);
            pen.dot((19.0, 12.0), 2.4, top);
            pen.circle((19.0, 12.0), 2.4, 1.0, ln);
        }
        Icon::Options => {
            pen.line(&[(4.0, 12.0), (10.0, 12.0)], 1.4, ln);
            pen.line(&[(10.0, 12.0), (17.0, 5.0)], 1.4, ln);
            pen.line(&[(10.0, 12.0), (17.0, 19.0)], 1.4, ln);
            pen.dot((4.0, 12.0), 1.8, ln);
            pen.dot((18.0, 5.0), 2.6, new);
            pen.dot((18.0, 19.0), 2.6, top);
            pen.circle((18.0, 19.0), 2.6, 1.0, ln);
        }
        Icon::Keyboard => {
            pen.rect(2.0, 6.0, 22.0, 18.0, 1.4, ln);
            for y in [9.5, 12.5] {
                for i in 0..6 {
                    pen.dot((5.0 + i as f32 * 2.8, y), 0.9, ln);
                }
            }
            pen.line(&[(7.0, 15.5), (17.0, 15.5)], 1.6, new);
        }
        Icon::Palette => {
            pen.rect(3.0, 5.0, 21.0, 19.0, 1.4, ln);
            pen.line(&[(6.5, 9.0), (9.5, 12.0), (6.5, 15.0)], 1.8, new);
            pen.line(&[(11.5, 15.0), (17.5, 15.0)], 1.4, ln);
        }
        Icon::Ai => {
            let star = |c: P2, r: f32, col: Color32| {
                let q = r * 0.28;
                pen.fill(
                    &[(c.0, c.1 - r), (c.0 + q, c.1 - q), c, (c.0 - q, c.1 - q)],
                    col,
                );
                pen.fill(
                    &[(c.0 + r, c.1), (c.0 + q, c.1 + q), c, (c.0 + q, c.1 - q)],
                    col,
                );
                pen.fill(
                    &[(c.0, c.1 + r), (c.0 - q, c.1 + q), c, (c.0 + q, c.1 + q)],
                    col,
                );
                pen.fill(
                    &[(c.0 - r, c.1), (c.0 - q, c.1 - q), c, (c.0 - q, c.1 + q)],
                    col,
                );
            };
            star((10.5, 13.0), 9.0, new);
            star((19.0, 5.0), 3.5, md);
        }
        Icon::Agent => {
            pen.rect_fill(4.0, 7.0, 20.0, 19.0, top);
            pen.rect(4.0, 7.0, 20.0, 19.0, 1.4, ln);
            pen.dot((9.0, 13.0), 1.8, new);
            pen.dot((15.0, 13.0), 1.8, new);
            pen.line(&[(12.0, 7.0), (12.0, 3.5)], 1.3, ln);
            pen.dot((12.0, 3.0), 1.6, md);
        }
        Icon::Accept => {
            pen.line(&[(4.0, 13.0), (10.0, 19.0), (20.0, 6.0)], 2.4, pen.sem(OK));
        }
        Icon::Reject => {
            pen.line(&[(6.0, 6.0), (18.0, 18.0)], 2.4, red);
            pen.line(&[(18.0, 6.0), (6.0, 18.0)], 2.4, red);
        }
        Icon::Plugin => {
            let mut path = vec![(4.0, 8.0)];
            path.extend(Pen::arc_pts((11.0, 7.0), 2.6, 2.6, PI - 0.395, TAU + 0.395));
            path.push((18.0, 8.0));
            path.extend(Pen::arc_pts((19.0, 14.0), 2.6, 2.6, -1.966, 1.966));
            path.extend([(18.0, 20.0), (4.0, 20.0)]);
            pen.rect_fill(4.0, 8.0, 18.0, 20.0, left);
            pen.dot((11.0, 7.0), 2.6, left);
            pen.dot((19.0, 14.0), 2.6, left);
            pen.closed(&path, 1.3, ln);
        }
        Icon::Reload => {
            pen.arc((12.0, 12.0), 7.5, -1.0, 4.4, 1.8, ln);
            let a = -1.0f32;
            pen.head(
                (12.0 + 7.5 * a.cos() + 1.6, 12.0 + 7.5 * a.sin() + 0.8),
                (0.6, 1.0),
                3.0,
                new,
            );
        }
        Icon::Existing => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 7.0);
            pen.block_with(o, [0.0; 3], [11.0, 11.0, 7.0], GREY.map(|c| pen.sem(c)));
        }
        Icon::Demolish => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 7.0);
            let [x1, y1, z1] = [11.0, 11.0, 7.0];
            let sil = Pen::isos(
                o,
                &[
                    [0.0, 0.0, z1],
                    [x1, 0.0, z1],
                    [x1, 0.0, 0.0],
                    [x1, y1, 0.0],
                    [0.0, y1, 0.0],
                    [0.0, y1, z1],
                    [0.0, 0.0, z1],
                ],
            );
            pen.dashed(&sil, 1.3, red);
            pen.dashed(
                &Pen::isos(o, &[[0.0, y1, z1], [x1, y1, z1], [x1, 0.0, z1]]),
                1.3,
                red,
            );
            pen.dashed(&Pen::isos(o, &[[x1, y1, z1], [x1, y1, 0.0]]), 1.3, red);
            pen.line(&[(5.0, 5.0), (19.0, 19.0)], 2.2, red);
        }
        Icon::NewConstruction => {
            pen.cube((10.0, 14.0), 9.0, 9.0, 6.0);
            pen.line(&[(19.0, 2.5), (19.0, 9.5)], 2.0, new);
            pen.line(&[(15.5, 6.0), (22.5, 6.0)], 2.0, new);
        }
        Icon::EditType => {
            let o = Pen::fit((9.5, 11.0), 9.0, 9.0, 8.0);
            pen.block(o, [0.0; 3], [9.0, 9.0, 8.0]);
            pen.line(&[(13.0, 21.0), (21.5, 12.5)], 3.0, md);
            pen.fill(&[(11.0, 23.0), (12.0, 19.8), (14.2, 22.0)], md);
        }
        Icon::Orbit => {
            pen.cube((12.0, 12.0), 6.0, 6.0, 6.0);
            let c = (12.0, 12.5);
            let a = Pen::arc_pts(c, 10.5, 5.0, 0.2, PI + 0.6);
            pen.line(&a, 1.8, new);
            let n = a.len();
            let d = (a[n - 1].0 - a[n - 3].0, a[n - 1].1 - a[n - 3].1);
            pen.head(a[n - 1], d, 2.8, new);
        }
        Icon::StructuralColumn => {
            let o = Pen::fit((12.0, 12.0), 8.0, 8.0, 16.0);
            pen.block(o, [0.0, 0.0, 0.0], [8.0, 8.0, 1.5]);
            pen.block(o, [2.5, 2.5, 1.5], [5.5, 5.5, 14.5]);
            pen.block(o, [0.0, 0.0, 14.5], [8.0, 8.0, 16.0]);
        }
        Icon::Beam => {
            let o = Pen::fit((12.0, 12.0), 16.0, 4.0, 10.0);
            pen.block(o, [0.0, 0.0, 0.0], [2.5, 4.0, 6.5]);
            pen.block(o, [13.5, 0.0, 0.0], [16.0, 4.0, 6.5]);
            pen.block(o, [0.0, 0.0, 6.5], [16.0, 4.0, 10.0]);
            pen.edges(o, &[[0.0, 4.0, 8.25], [16.0, 4.0, 8.25]], 1.6, md);
        }
        Icon::Foundation => {
            let o = Pen::fit((12.0, 13.0), 14.0, 14.0, 9.0);
            pen.block(o, [0.0; 3], [14.0, 14.0, 3.5]);
            pen.block(o, [5.0, 5.0, 3.5], [9.0, 9.0, 9.0]);
        }
        Icon::Grid => {
            for x in [7.0, 17.0] {
                pen.dashed(&[(x, 9.0), (x, 22.0)], 1.2, ln);
                pen.dot((x, 5.0), 3.6, top);
                pen.circle((x, 5.0), 3.6, 1.2, ln);
            }
            pen.dashed(&[(2.0, 15.5), (22.0, 15.5)], 1.2, ln);
            pen.dot((7.0, 15.5), 1.4, new);
            pen.dot((17.0, 15.5), 1.4, new);
        }
        Icon::ReferencePlane => {
            pen.dashed(&[(3.0, 20.0), (21.0, 4.0)], 1.6, new);
            pen.line(&[(1.5, 17.5), (5.5, 22.0)], 1.4, ln);
            pen.line(&[(18.5, 2.0), (22.5, 6.5)], 1.4, ln);
        }
        Icon::RoofExtrusion => {
            let (a, b, h) = (12.0, 10.0, 7.0);
            let o = Pen::fit((12.0, 12.0), a, b, h);
            let g0 = [[0.0, 0.0, 0.0], [0.0, b, 0.0], [0.0, b / 2.0, h]];
            let g1 = [[a, 0.0, 0.0], [a, b, 0.0], [a, b / 2.0, h]];
            pen.face(o, &[g0[1], g1[1], g1[2], g0[2]], top);
            pen.face(o, &[g1[0], g1[1], g1[2]], right);
            pen.edges(o, &[g0[1], g0[2], g1[2], g1[0], g1[1], g0[1]], 1.0, ln);
            pen.edges(o, &[g1[1], g1[2]], 1.0, ln);
            pen.edges(o, &[g0[0], g0[2]], 1.6, md);
            pen.edges(o, &[g0[0], g0[1]], 1.6, md);
        }
        Icon::Ceiling => {
            let o = Pen::fit((12.0, 9.0), 14.0, 12.0, 1.5);
            for (x, y) in [(2.0, 2.0), (12.0, 2.0), (2.0, 10.0), (12.0, 10.0)] {
                let a = iso(o, [x, y, 0.0]);
                pen.dashed(&[a, (a.0, a.1 + 7.0)], 1.0, ln);
            }
            pen.block(o, [0.0; 3], [14.0, 12.0, 1.5]);
        }
        Icon::Railing => {
            pen.line(&[(2.5, 19.0), (21.5, 19.0)], 1.2, ln);
            for x in [4.0, 8.0, 12.0, 16.0, 20.0] {
                pen.line(&[(x, 7.0), (x, 19.0)], 1.1, ln);
            }
            pen.line(&[(2.5, 7.0), (21.5, 7.0)], 2.4, ln);
            pen.line(&[(2.5, 7.0), (21.5, 7.0)], 1.0, new);
        }
        Icon::Room => {
            pen.rect_fill(3.0, 4.0, 21.0, 20.0, top);
            pen.rect(3.0, 4.0, 21.0, 20.0, 1.4, ln);
            pen.line(&[(3.0, 4.0), (21.0, 20.0)], 0.9, ln);
            pen.line(&[(21.0, 4.0), (3.0, 20.0)], 0.9, ln);
            pen.dot((12.0, 12.0), 2.2, new);
        }
        Icon::RoomSeparation => {
            pen.rect_fill(3.0, 4.0, 21.0, 20.0, top);
            pen.dashed(
                &[
                    (3.0, 4.0),
                    (21.0, 4.0),
                    (21.0, 20.0),
                    (3.0, 20.0),
                    (3.0, 4.0),
                ],
                1.4,
                ln,
            );
            pen.line(&[(12.0, 4.0), (12.0, 20.0)], 2.0, new);
        }
        Icon::TextNote => {
            pen.line(&[(4.0, 5.0), (14.0, 5.0)], 2.0, ln);
            pen.line(&[(9.0, 5.0), (9.0, 17.0)], 2.0, ln);
            for (y, x1) in [(10.0, 21.0), (14.0, 20.0), (18.0, 17.0)] {
                pen.line(&[(13.0, y), (x1, y)], 1.2, ln);
            }
            pen.line(&[(4.0, 21.0), (20.0, 21.0)], 1.4, new);
        }
        Icon::Dimension => {
            pen.line(&[(3.0, 6.0), (3.0, 20.0)], 1.0, ln);
            pen.line(&[(21.0, 6.0), (21.0, 20.0)], 1.0, ln);
            pen.line(&[(3.0, 15.0), (21.0, 15.0)], 1.4, ln);
            pen.line(&[(1.5, 16.5), (4.5, 13.5)], 1.8, new);
            pen.line(&[(19.5, 16.5), (22.5, 13.5)], 1.8, new);
            pen.line(&[(8.0, 10.0), (16.0, 10.0)], 1.6, ln);
        }
        Icon::Tag => {
            let tag = [
                (5.0, 4.0),
                (17.0, 4.0),
                (21.0, 8.5),
                (17.0, 13.0),
                (5.0, 13.0),
            ];
            pen.fill(&tag, top);
            pen.closed(&tag, 1.3, ln);
            pen.line(&[(8.0, 8.5), (15.0, 8.5)], 1.2, ln);
            pen.line(&[(8.0, 13.0), (4.0, 20.0)], 1.2, ln);
            pen.dot((4.0, 20.0), 1.8, new);
        }
        Icon::CurveTrim
        | Icon::CurveSplit
        | Icon::CurveExtend
        | Icon::CurveMerge
        | Icon::CurveFillet
        | Icon::CurveChamfer
        | Icon::CurveBlend
        | Icon::CurveOffset
        | Icon::CurveRebuild
        | Icon::CurveDivide => curve_shapes(pen, icon),
        Icon::ModelLine => {
            let pts = Pen::isos(
                (12.0, 6.0),
                &[
                    [0.0, 12.0, 0.0],
                    [4.0, 4.0, 0.0],
                    [9.0, 7.0, 0.0],
                    [13.0, 0.0, 0.0],
                ],
            );
            pen.line(&pts, 1.6, ln);
            for q in pts {
                pen.dot(q, 1.8, new);
            }
        }
        Icon::FamilyPlace => {
            pen.cube((12.0, 15.0), 8.0, 8.0, 6.0);
            pen.arrow((12.0, 1.5), (12.0, 10.0), 2.2, 3.0, md);
        }
        Icon::SectionBox => {
            let o = Pen::fit((11.0, 13.0), 11.0, 11.0, 9.0);
            pen.face(
                o,
                &[
                    [0.0, 0.0, 9.0],
                    [11.0, 0.0, 9.0],
                    [11.0, 11.0, 9.0],
                    [0.0, 11.0, 9.0],
                ],
                top,
            );
            pen.box_lines(o, [0.0; 3], [11.0, 11.0, 9.0], 1.2, ln);
            let c = iso(o, [11.0, 5.5, 4.5]);
            pen.arrow(c, (c.0 + 6.0, c.1 - 3.5), 2.0, 2.8, md);
        }
        Icon::PlanSection => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 10.0);
            pen.block(o, [0.0; 3], [11.0, 11.0, 5.0]);
            let q = Pen::isos(
                o,
                &[
                    [-2.5, -2.5, 6.5],
                    [13.5, -2.5, 6.5],
                    [13.5, 13.5, 6.5],
                    [-2.5, 13.5, 6.5],
                ],
            );
            pen.closed(&q, 1.4, md);
        }
        Icon::FlipSection => {
            pen.line(&[(12.0, 3.0), (12.0, 21.0)], 1.8, ln);
            pen.arrow((10.0, 8.5), (2.5, 8.5), 2.0, 2.8, md);
            pen.arrow((14.0, 15.5), (21.5, 15.5), 2.0, 2.8, new);
        }
        Icon::NewView => {
            pen.rect(2.0, 4.0, 20.0, 20.0, 1.3, ln);
            pen.cube((11.0, 12.5), 6.0, 6.0, 5.0);
            pen.line(&[(19.0, 1.0), (19.0, 8.0)], 2.0, new);
            pen.line(&[(15.5, 4.5), (22.5, 4.5)], 2.0, new);
        }
        Icon::Duct => {
            let o = Pen::fit((12.0, 12.0), 16.0, 6.0, 5.0);
            pen.block(o, [0.0; 3], [16.0, 6.0, 5.0]);
            for x in [5.0, 11.0] {
                pen.edges(o, &[[x, 6.0, 0.0], [x, 6.0, 5.0], [x, 0.0, 5.0]], 1.0, ln);
            }
        }
        Icon::Pipe => {
            let e1 = Pen::arc_pts((19.0, 12.0), 2.6, 5.0, 0.0, TAU);
            pen.rect_fill(5.0, 7.0, 19.0, 17.0, left);
            pen.fill(&e1, top);
            pen.line(&[(5.0, 7.0), (19.0, 7.0)], 1.3, ln);
            pen.line(&[(5.0, 17.0), (19.0, 17.0)], 1.3, ln);
            pen.closed(&e1, 1.3, ln);
            pen.line(
                &Pen::arc_pts((5.0, 12.0), 2.6, 5.0, FRAC_PI_2, 3.0 * FRAC_PI_2),
                1.3,
                ln,
            );
            pen.line(&[(8.0, 12.0), (14.0, 12.0)], 1.6, new);
        }
        Icon::CableTray => {
            let o = Pen::fit((12.0, 12.0), 16.0, 7.0, 3.0);
            pen.face(
                o,
                &[
                    [0.0, 0.0, 0.0],
                    [16.0, 0.0, 0.0],
                    [16.0, 7.0, 0.0],
                    [0.0, 7.0, 0.0],
                ],
                left,
            );
            pen.face(
                o,
                &[
                    [0.0, 7.0, 0.0],
                    [16.0, 7.0, 0.0],
                    [16.0, 7.0, 3.0],
                    [0.0, 7.0, 3.0],
                ],
                right,
            );
            for x in [4.0, 8.0, 12.0] {
                pen.edges(o, &[[x, 0.0, 0.0], [x, 7.0, 0.0]], 0.9, ln);
            }
            pen.edges(
                o,
                &[
                    [0.0, 0.0, 3.0],
                    [0.0, 0.0, 0.0],
                    [16.0, 0.0, 0.0],
                    [16.0, 0.0, 3.0],
                ],
                1.2,
                ln,
            );
            pen.edges(
                o,
                &[
                    [0.0, 7.0, 3.0],
                    [16.0, 7.0, 3.0],
                    [16.0, 7.0, 0.0],
                    [0.0, 7.0, 0.0],
                    [0.0, 7.0, 3.0],
                ],
                1.2,
                ln,
            );
        }
        Icon::Conduit => {
            for (w, c) in [(3.4, ln), (1.4, top)] {
                pen.line(&[(3.0, 18.0), (11.0, 18.0)], w, c);
                pen.arc((11.0, 11.0), 7.0, 0.0, FRAC_PI_2, w, c);
                pen.line(&[(18.0, 11.0), (18.0, 3.0)], w, c);
            }
        }
        Icon::Worksets => {
            for (i, f) in [right, left, top].into_iter().enumerate() {
                let y = 15.0 - i as f32 * 4.5;
                let q = [(12.0, y - 4.0), (21.0, y), (12.0, y + 4.0), (3.0, y)];
                pen.fill(&q, f);
                pen.closed(&q, 1.1, ln);
            }
            pen.dot((12.0, 6.0), 1.6, new);
        }
        Icon::Synchronize => {
            pen.arc((12.0, 12.0), 7.5, PI + 0.4, TAU - 0.2, 1.8, ln);
            pen.arc((12.0, 12.0), 7.5, 0.4, PI - 0.2, 1.8, ln);
            let a = TAU - 0.2;
            pen.head(
                (12.0 + 7.5 * a.cos(), 12.0 + 7.5 * a.sin()),
                (0.3, 1.0),
                2.8,
                new,
            );
            let b = PI - 0.2;
            pen.head(
                (12.0 + 7.5 * b.cos(), 12.0 + 7.5 * b.sin()),
                (-0.3, -1.0),
                2.8,
                md,
            );
        }
        Icon::Export => {
            pen.cube((9.0, 14.0), 8.0, 8.0, 6.0);
            pen.arrow((13.0, 9.0), (22.0, 4.0), 2.0, 3.0, new);
        }
        Icon::Home => {
            let body = [(5.0, 11.0), (19.0, 11.0), (19.0, 21.0), (5.0, 21.0)];
            pen.fill(&body, top);
            pen.closed(&body, 1.3, ln);
            let roof = [(2.5, 12.0), (12.0, 3.5), (21.5, 12.0)];
            pen.fill(&roof, left);
            pen.closed(&roof, 1.3, ln);
            pen.rect_fill(10.0, 15.0, 14.0, 21.0, pen.sem(WOOD));
        }
        Icon::Report => {
            pen.rect_fill(3.0, 4.0, 21.0, 16.0, top);
            pen.closed(
                &[
                    (3.0, 4.0),
                    (21.0, 4.0),
                    (21.0, 16.0),
                    (10.0, 16.0),
                    (5.0, 21.0),
                    (6.0, 16.0),
                    (3.0, 16.0),
                ],
                1.3,
                ln,
            );
            pen.line(&[(12.0, 6.5), (12.0, 11.5)], 2.0, md);
            pen.dot((12.0, 14.0), 1.2, md);
        }
        Icon::About => {
            pen.dot((12.0, 12.0), 9.5, top);
            pen.circle((12.0, 12.0), 9.5, 1.3, ln);
            pen.line(&[(12.0, 10.5), (12.0, 17.5)], 2.2, ln);
            pen.dot((12.0, 7.0), 1.4, new);
        }
        Icon::Quit => {
            pen.arc(
                (12.0, 13.0),
                8.0,
                -FRAC_PI_2 + 0.6,
                3.0 * FRAC_PI_2 - 0.6,
                1.8,
                ln,
            );
            pen.line(&[(12.0, 3.0), (12.0, 12.0)], 2.0, red);
        }
        Icon::StyleShaded => {
            pen.cube((12.0, 12.0), 11.0, 11.0, 10.0);
        }
        Icon::StyleXRay => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 10.0);
            let see = [top, left, right].map(|c| c.gamma_multiply(0.45));
            pen.block_with(o, [0.0; 3], [11.0, 11.0, 10.0], see);
            for q in [[11.0, 0.0, 0.0], [0.0, 11.0, 0.0], [0.0, 0.0, 10.0]] {
                pen.dashed(&Pen::isos(o, &[[0.0; 3], q]), 1.0, ln);
            }
        }
        Icon::StyleWireframe => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 10.0);
            pen.box_lines(o, [0.0; 3], [11.0, 11.0, 10.0], 1.2, ln);
            for q in [[11.0, 0.0, 0.0], [0.0, 11.0, 0.0], [0.0, 0.0, 10.0]] {
                pen.edges(o, &[[0.0; 3], q], 1.0, ln);
            }
        }
        Icon::StyleHiddenLine => {
            let o = Pen::fit((12.0, 12.0), 11.0, 11.0, 10.0);
            pen.box_lines(o, [0.0; 3], [11.0, 11.0, 10.0], 1.6, ln);
        }
        Icon::ByFace => {
            let o = Pen::fit((12.0, 14.0), 12.0, 12.0, 8.0);
            pen.face(
                o,
                &[
                    [0.0, 0.0, 8.0],
                    [12.0, 0.0, 8.0],
                    [12.0, 12.0, 8.0],
                    [0.0, 12.0, 8.0],
                ],
                top,
            );
            pen.box_lines(o, [0.0; 3], [12.0, 12.0, 8.0], 1.0, ln);
            let c = iso(o, [6.0, 6.0, 8.0]);
            pen.dot(c, 2.0, new);
            pen.arrow((c.0, 2.0), (c.0, c.1 - 2.5), 1.8, 2.6, md);
        }
        Icon::SlabEdge => {
            let o = Pen::fit((12.0, 12.0), 14.0, 12.0, 4.0);
            pen.block(o, [0.0; 3], [14.0, 12.0, 3.0]);
            pen.edges(o, &[[0.0, 12.0, 0.0], [14.0, 12.0, 0.0]], 3.0, new);
        }
        Icon::Curtain => {
            let o = Pen::fit((12.0, 12.0), 14.0, 2.0, 14.0);
            pen.block(o, [0.0; 3], [14.0, 2.0, 14.0]);
            for x in [4.7, 9.3] {
                pen.edges(o, &[[x, 2.0, 0.0], [x, 2.0, 14.0]], 1.0, ln);
            }
            pen.edges(o, &[[0.0, 2.0, 7.0], [14.0, 2.0, 7.0]], 1.0, ln);
        }
        Icon::CurtainGrid => {
            pen.rect_fill(4.0, 3.0, 20.0, 21.0, top);
            pen.rect(4.0, 3.0, 20.0, 21.0, 1.3, ln);
            pen.line(&[(12.0, 3.0), (12.0, 21.0)], 1.0, ln);
            pen.dashed(&[(4.0, 12.0), (20.0, 12.0)], 1.8, new);
        }
        Icon::Mullion => {
            pen.rect_fill(3.0, 3.0, 21.0, 21.0, top);
            pen.rect(3.0, 3.0, 21.0, 21.0, 1.0, ln);
            pen.rect_fill(10.5, 3.0, 13.5, 21.0, left);
            pen.rect(10.5, 3.0, 13.5, 21.0, 1.0, ln);
            pen.line(&[(3.0, 12.0), (10.5, 12.0)], 1.0, ln);
            pen.line(&[(13.5, 12.0), (21.0, 12.0)], 1.0, ln);
            pen.line(&[(12.0, 6.0), (12.0, 18.0)], 1.2, new);
        }
        Icon::Ramp => {
            let o = Pen::fit((12.0, 12.0), 16.0, 7.0, 8.0);
            let r = [
                [0.0, 0.0, 0.0],
                [16.0, 0.0, 8.0],
                [16.0, 7.0, 8.0],
                [0.0, 7.0, 0.0],
            ];
            pen.face(o, &r, top);
            pen.face(
                o,
                &[
                    [16.0, 0.0, 0.0],
                    [16.0, 7.0, 0.0],
                    [16.0, 7.0, 8.0],
                    [16.0, 0.0, 8.0],
                ],
                right,
            );
            pen.face(
                o,
                &[[0.0, 7.0, 0.0], [16.0, 7.0, 0.0], [16.0, 7.0, 8.0]],
                left,
            );
            pen.edges(o, &[r[0], r[1], r[2], r[3], r[0]], 1.0, ln);
            pen.edges(
                o,
                &[[0.0, 7.0, 0.0], [16.0, 7.0, 0.0], [16.0, 7.0, 8.0]],
                1.0,
                ln,
            );
            pen.edges(
                o,
                &[[16.0, 7.0, 0.0], [16.0, 0.0, 0.0], [16.0, 0.0, 8.0]],
                1.0,
                ln,
            );
        }
        Icon::ModelText => {
            let o = Pen::fit((12.0, 12.0), 14.0, 3.0, 12.0);
            let t = [
                [0.0, 0.0, 12.0],
                [14.0, 0.0, 12.0],
                [14.0, 0.0, 9.0],
                [8.5, 0.0, 9.0],
                [8.5, 0.0, 0.0],
                [5.5, 0.0, 0.0],
                [5.5, 0.0, 9.0],
                [0.0, 0.0, 9.0],
            ];
            pen.face(o, &[t[0], t[1], t[2], t[7]], left);
            pen.face(o, &[t[3], t[4], t[5], t[6]], left);
            pen.edges(
                o,
                &[t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7], t[0]],
                1.2,
                ln,
            );
            pen.edges(o, &[[14.0, 0.0, 12.0], [14.0, -3.0, 12.0]], 1.0, ln);
        }
        Icon::Group => {
            pen.dashed(
                &[
                    (2.5, 2.5),
                    (21.5, 2.5),
                    (21.5, 21.5),
                    (2.5, 21.5),
                    (2.5, 2.5),
                ],
                1.2,
                ln,
            );
            pen.cube((8.5, 9.5), 6.0, 6.0, 5.0);
            pen.cube((15.5, 15.5), 6.0, 6.0, 5.0);
        }
        Icon::Area => {
            pen.fill(&[(3.0, 4.0), (21.0, 4.0), (21.0, 13.0), (12.0, 13.0)], top);
            pen.fill(&[(3.0, 4.0), (12.0, 13.0), (12.0, 20.0), (3.0, 20.0)], top);
            pen.closed(
                &[
                    (3.0, 4.0),
                    (21.0, 4.0),
                    (21.0, 13.0),
                    (12.0, 13.0),
                    (12.0, 20.0),
                    (3.0, 20.0),
                ],
                1.4,
                ln,
            );
            pen.dot((8.0, 9.0), 2.0, new);
        }
        Icon::Opening => {
            let o = Pen::fit((12.0, 12.0), 16.0, 3.0, 14.0);
            pen.block(o, [0.0; 3], [16.0, 3.0, 14.0]);
            let h = [
                [4.5, 3.0, 3.5],
                [11.5, 3.0, 3.5],
                [11.5, 3.0, 10.5],
                [4.5, 3.0, 10.5],
            ];
            pen.face(o, &h, pen.ink.line.gamma_multiply(0.15));
            pen.edges(o, &[h[0], h[1], h[2], h[3], h[0]], 1.5, md);
        }
        Icon::Shaft => {
            let o = Pen::fit((12.0, 12.0), 14.0, 14.0, 4.0);
            pen.block(o, [0.0; 3], [14.0, 14.0, 2.5]);
            let h = [
                [4.0, 4.0, 2.5],
                [10.0, 4.0, 2.5],
                [10.0, 10.0, 2.5],
                [4.0, 10.0, 2.5],
            ];
            pen.face(o, &h, pen.ink.line.gamma_multiply(0.2));
            pen.edges(o, &[h[0], h[1], h[2], h[3], h[0]], 1.5, md);
            let c = iso(o, [7.0, 7.0, 2.5]);
            pen.arrow((c.0, 1.5), (c.0, c.1 - 1.0), 1.6, 2.4, md);
        }
        Icon::WorkPlane => {
            let q = [(12.0, 5.0), (22.0, 11.0), (12.0, 17.0), (2.0, 11.0)];
            pen.fill(&q, top);
            pen.closed(&q, 1.3, ln);
            pen.line(&[(7.0, 8.0), (17.0, 14.0)], 0.8, ln);
            pen.line(&[(17.0, 8.0), (7.0, 14.0)], 0.8, ln);
            pen.arrow((12.0, 11.0), (12.0, 2.0), 1.8, 2.6, new);
        }
        Icon::Truss => {
            pen.line(&[(2.5, 18.0), (21.5, 18.0)], 1.8, ln);
            pen.line(&[(2.5, 18.0), (12.0, 6.0), (21.5, 18.0)], 1.8, ln);
            pen.line(
                &[
                    (7.0, 18.0),
                    (7.25, 12.0),
                    (12.0, 18.0),
                    (16.75, 12.0),
                    (17.0, 18.0),
                ],
                1.0,
                ln,
            );
            pen.line(&[(12.0, 6.0), (12.0, 18.0)], 1.0, new);
        }
        Icon::Brace => {
            pen.rect(4.0, 4.0, 20.0, 20.0, 1.8, ln);
            pen.line(&[(4.0, 20.0), (20.0, 4.0)], 2.2, new);
        }
        Icon::Rebar => {
            for y in [7.0, 12.0, 17.0] {
                pen.line(&[(3.0, y), (21.0, y)], 1.8, ln);
            }
            for x in [7.0, 12.0, 17.0] {
                pen.line(&[(x, 3.0), (x, 21.0)], 1.0, ln);
            }
            pen.line(&[(3.0, 12.0), (21.0, 12.0)], 1.8, new);
        }
        Icon::Fitting => {
            for (w, c) in [(5.0, ln), (3.2, top)] {
                pen.line(&[(3.0, 17.0), (9.0, 17.0)], w, c);
                pen.arc((9.0, 11.0), 6.0, 0.0, FRAC_PI_2, w, c);
                pen.line(&[(15.0, 11.0), (15.0, 3.0)], w, c);
            }
            pen.line(&[(9.0, 13.5), (9.0, 20.5)], 1.6, new);
            pen.line(&[(11.5, 7.0), (18.5, 7.0)], 1.6, new);
        }
        Icon::FittingUpgrade => {
            for (w, c) in [(5.0, ln), (3.2, top)] {
                pen.line(&[(2.0, 17.0), (18.0, 17.0)], w, c);
                pen.line(&[(10.0, 17.0), (10.0, 9.0)], w, c);
            }
            pen.line(&[(19.0, 2.0), (19.0, 9.0)], 2.0, new);
            pen.line(&[(15.5, 5.5), (22.5, 5.5)], 2.0, new);
        }
        Icon::FittingDowngrade => {
            for (w, c) in [(5.0, ln), (3.2, top)] {
                pen.line(&[(3.0, 17.0), (9.0, 17.0)], w, c);
                pen.arc((9.0, 11.0), 6.0, 0.0, FRAC_PI_2, w, c);
                pen.line(&[(15.0, 11.0), (15.0, 8.0)], w, c);
            }
            pen.line(&[(15.5, 4.0), (22.5, 4.0)], 2.0, new);
        }
        Icon::AirTerminal => {
            pen.rect_fill(3.0, 3.0, 21.0, 21.0, top);
            pen.rect(3.0, 3.0, 21.0, 21.0, 1.3, ln);
            for k in [6.5, 9.5, 12.5, 15.5] {
                pen.rect(k, k, 24.0 - k, 24.0 - k, 0.8, ln);
            }
            pen.dot((12.0, 12.0), 1.6, new);
        }
        Icon::Fixture => {
            let bowl = Pen::arc_pts((12.0, 12.0), 8.0, 7.0, 0.0, PI);
            let mut b = vec![(4.0, 12.0), (20.0, 12.0)];
            b.extend(bowl.iter().rev());
            pen.fill(&bowl, top);
            pen.closed(&b, 1.4, ln);
            pen.line(&[(3.0, 12.0), (21.0, 12.0)], 1.6, ln);
            pen.line(&[(12.0, 12.0), (12.0, 5.0), (16.0, 5.0)], 1.6, ln);
            pen.dot((16.0, 7.5), 1.2, new);
        }
        Icon::Equipment => {
            let o = Pen::fit((12.0, 12.0), 10.0, 6.0, 14.0);
            pen.block(o, [0.0; 3], [10.0, 6.0, 14.0]);
            let c = iso(o, [5.0, 6.0, 7.0]);
            pen.line(
                &[
                    (c.0 + 0.8, c.1 - 4.5),
                    (c.0 - 1.6, c.1 + 0.5),
                    (c.0 + 1.6, c.1 + 0.0),
                    (c.0 - 0.8, c.1 + 4.5),
                ],
                1.4,
                new,
            );
        }
        Icon::Light => {
            pen.dot((12.0, 10.0), 6.5, pen.sem(BULB));
            pen.circle((12.0, 10.0), 6.5, 1.3, ln);
            pen.rect_fill(9.5, 16.0, 14.5, 20.5, left);
            pen.rect(9.5, 16.0, 14.5, 20.5, 1.0, ln);
            pen.line(&[(9.5, 18.2), (14.5, 18.2)], 0.8, ln);
        }
        Icon::Link => {
            for (cx, c) in [(9.0, ln), (15.0, new)] {
                let r = [
                    (cx - 6.0, 9.0),
                    (cx + 6.0, 9.0),
                    (cx + 6.0, 15.0),
                    (cx - 6.0, 15.0),
                ];
                pen.closed(&r, 2.0, c);
            }
        }
        Icon::Import => {
            pen.rect_fill(3.0, 11.0, 21.0, 21.0, top);
            pen.rect(3.0, 11.0, 21.0, 21.0, 1.3, ln);
            pen.line(
                &[(6.0, 17.0), (11.0, 14.0), (14.0, 17.5), (18.0, 15.0)],
                1.0,
                ln,
            );
            pen.arrow((12.0, 1.5), (12.0, 12.5), 2.0, 2.8, new);
        }
        Icon::Angle => {
            pen.line(&[(20.0, 19.0), (4.0, 19.0), (16.0, 5.0)], 1.6, ln);
            pen.arc((4.0, 19.0), 10.0, -0.86, 0.0, 1.0, new);
            pen.dot((14.0, 19.0), 1.4, new);
            pen.dot((10.5, 11.4), 1.4, new);
        }
        Icon::Radius => {
            pen.circle((12.0, 12.0), 8.5, 1.4, ln);
            pen.arrow((12.0, 12.0), (18.0, 6.0), 1.4, 2.4, new);
            pen.dot((12.0, 12.0), 1.4, ln);
        }
        Icon::Toposolid => {
            let o = Pen::fit((12.0, 13.0), 14.0, 14.0, 6.0);
            pen.block(o, [0.0; 3], [14.0, 14.0, 3.0]);
            let hill = Pen::isos(
                o,
                &[
                    [2.0, 7.0, 3.0],
                    [5.0, 7.0, 6.0],
                    [8.0, 7.0, 8.0],
                    [12.0, 7.0, 3.0],
                ],
            );
            pen.fill(&hill, left);
            pen.line(&hill, 1.2, ln);
            pen.dot(hill[2], 1.4, new);
        }
        Icon::Central => cylinder(pen, (12.0, 5.5), 7.5, 13.0),
        Icon::CreateLocal => {
            cylinder(pen, (8.0, 4.5), 5.0, 8.0);
            let page = [
                (12.0, 11.0),
                (18.0, 11.0),
                (21.0, 14.0),
                (21.0, 21.0),
                (12.0, 21.0),
            ];
            pen.fill(&page, top);
            pen.closed(&page, 1.3, ln);
            pen.arrow((8.0, 15.0), (11.0, 18.5), 1.4, 2.6, new);
        }
        Icon::Compact => {
            pen.rect_fill(4.0, 10.0, 20.0, 20.0, left);
            pen.rect(4.0, 10.0, 20.0, 20.0, 1.3, ln);
            pen.rect_fill(3.0, 7.0, 21.0, 10.0, top);
            pen.rect(3.0, 7.0, 21.0, 10.0, 1.3, ln);
            pen.line(&[(10.0, 13.5), (14.0, 13.5)], 1.4, ln);
            pen.arrow((12.0, 1.5), (12.0, 7.0), 1.4, 2.6, new);
        }
        Icon::Relinquish => {
            pen.arc((9.0, 9.0), 4.5, PI, TAU, 1.6, ln);
            pen.line(&[(4.5, 9.0), (4.5, 11.0)], 1.6, ln);
            pen.rect_fill(9.0, 11.0, 21.0, 21.0, left);
            pen.rect(9.0, 11.0, 21.0, 21.0, 1.3, ln);
            pen.dot((15.0, 16.0), 1.5, new);
        }
        Icon::EditingRequests => {
            let bubble = [
                (2.0, 3.0),
                (17.0, 3.0),
                (17.0, 13.0),
                (8.0, 13.0),
                (4.0, 17.0),
                (5.0, 13.0),
                (2.0, 13.0),
            ];
            pen.rect_fill(2.0, 3.0, 17.0, 13.0, top);
            pen.closed(&bubble, 1.3, ln);
            pen.arc((17.0, 14.5), 2.6, PI, TAU, 1.4, ln);
            pen.rect_fill(13.0, 14.5, 21.0, 21.0, left);
            pen.rect(13.0, 14.5, 21.0, 21.0, 1.2, ln);
            pen.dot((17.0, 17.8), 1.2, new);
        }
        Icon::VisibilityGraphics => {
            let up = Pen::arc_pts((12.0, 14.0), 9.0, 6.0, PI, TAU);
            let dn = Pen::arc_pts((12.0, 10.0), 9.0, 6.0, 0.0, PI);
            pen.line(&up, 1.4, ln);
            pen.line(&dn, 1.4, ln);
            pen.dot((12.0, 12.0), 3.4, top);
            pen.circle((12.0, 12.0), 3.4, 1.2, ln);
            pen.dot((12.0, 12.0), 1.4, new);
            pen.line(&[(3.0, 21.0), (9.0, 21.0)], 1.0, ln);
            pen.line(&[(11.0, 21.0), (16.0, 21.0)], 2.0, ln);
            pen.line(&[(18.0, 21.0), (21.0, 21.0)], 3.0, md);
        }
        Icon::ThinLines => {
            pen.line(&[(3.0, 6.0), (21.0, 6.0)], 3.2, ln);
            pen.line(&[(3.0, 12.0), (21.0, 12.0)], 1.8, ln);
            pen.line(&[(3.0, 18.0), (21.0, 18.0)], 0.8, new);
        }
        Icon::Camera => {
            pen.rect_fill(3.0, 8.0, 17.0, 18.0, top);
            pen.rect(3.0, 8.0, 17.0, 18.0, 1.3, ln);
            pen.fill(
                &[(17.0, 11.0), (21.5, 8.5), (21.5, 17.5), (17.0, 15.0)],
                left,
            );
            pen.closed(
                &[(17.0, 11.0), (21.5, 8.5), (21.5, 17.5), (17.0, 15.0)],
                1.2,
                ln,
            );
            pen.dot((7.5, 5.5), 2.2, ln);
            pen.dot((13.0, 5.5), 2.2, ln);
            pen.dot((6.0, 11.0), 1.2, new);
        }
        Icon::ZoomWindow => {
            pen.dashed(
                &[
                    (3.0, 3.0),
                    (15.0, 3.0),
                    (15.0, 13.0),
                    (3.0, 13.0),
                    (3.0, 3.0),
                ],
                1.2,
                ln,
            );
            pen.circle((14.0, 14.0), 4.5, 1.6, new);
            pen.line(&[(17.3, 17.3), (21.5, 21.5)], 2.2, new);
        }
        Icon::PreviousView => {
            pen.rect_fill(9.0, 9.0, 21.0, 19.0, top);
            pen.rect(9.0, 9.0, 21.0, 19.0, 1.3, ln);
            pen.dot((13.0, 6.5), 2.0, ln);
            pen.dot((17.5, 6.5), 2.0, ln);
            pen.arc((8.0, 12.0), 5.0, 3.6, 5.8, 1.6, new);
            pen.head((3.5, 10.0), (0.0, 1.0), 3.0, new);
        }
        Icon::PositionCamera => {
            pen.line(&[(3.0, 20.0), (21.0, 20.0)], 1.2, ln);
            pen.dot((10.0, 5.0), 2.6, ln);
            pen.line(&[(10.0, 8.5), (10.0, 14.0)], 2.0, ln);
            pen.line(&[(7.0, 20.0), (10.0, 14.0), (13.0, 20.0)], 1.6, ln);
            pen.arrow((13.0, 5.0), (21.5, 5.0), 1.4, 2.6, new);
        }
        Icon::Walk => {
            for (x, y) in [(7.5, 15.0), (15.5, 7.0)] {
                let sole = [
                    (x - 2.2, y + 2.0),
                    (x - 2.4, y - 2.5),
                    (x, y - 4.5),
                    (x + 2.4, y - 2.5),
                    (x + 2.2, y + 2.0),
                ];
                pen.fill(&sole, left);
                pen.closed(&sole, 1.1, ln);
                pen.dot((x, y + 4.5), 1.8, ln);
            }
        }
        Icon::LookAround => {
            let eye = [
                (2.5, 14.0),
                (7.0, 10.0),
                (12.0, 8.5),
                (17.0, 10.0),
                (21.5, 14.0),
                (17.0, 18.0),
                (12.0, 19.5),
                (7.0, 18.0),
            ];
            pen.fill(&eye, top);
            pen.closed(&eye, 1.3, ln);
            pen.dot((12.0, 14.0), 3.0, new);
            pen.arc((12.0, 12.0), 9.5, 3.8, 5.6, 1.3, ln);
            pen.head((19.6, 6.4), (1.0, 0.8), 2.2, ln);
        }
        Icon::Callout => {
            pen.rect(2.5, 3.0, 21.5, 21.0, 1.0, ln);
            pen.line(&[(5.0, 9.0), (13.0, 9.0), (13.0, 17.0)], 1.0, ln);
            pen.dashed(
                &[
                    (9.0, 6.0),
                    (18.0, 6.0),
                    (18.0, 14.0),
                    (9.0, 14.0),
                    (9.0, 6.0),
                ],
                1.6,
                new,
            );
            pen.line(&[(18.0, 14.0), (20.5, 19.0)], 1.2, new);
        }
        Icon::SwitchWindows => {
            pen.rect_fill(2.5, 7.0, 15.5, 18.0, top);
            pen.rect(2.5, 7.0, 15.5, 18.0, 1.2, ln);
            pen.rect_fill(8.5, 3.0, 21.5, 14.0, top);
            pen.rect(8.5, 3.0, 21.5, 14.0, 1.2, ln);
            pen.line(&[(8.5, 5.5), (21.5, 5.5)], 1.6, ln);
            pen.arrow((5.0, 21.5), (14.0, 21.5), 1.6, 2.4, new);
        }
        Icon::CloseInactive => {
            pen.rect(2.5, 7.0, 15.5, 20.0, 1.2, ln);
            pen.rect_fill(8.5, 3.0, 21.5, 16.0, top);
            pen.rect(8.5, 3.0, 21.5, 16.0, 1.2, ln);
            pen.line(&[(4.5, 14.0), (8.0, 17.5)], 1.6, red);
            pen.line(&[(8.0, 14.0), (4.5, 17.5)], 1.6, red);
            pen.dot((15.0, 9.5), 1.6, new);
        }
        Icon::Tile => {
            for (x0, y0) in [(3.0, 3.0), (12.5, 3.0), (3.0, 12.5), (12.5, 12.5)] {
                pen.rect_fill(x0, y0, x0 + 8.5, y0 + 8.5, top);
                pen.rect(x0, y0, x0 + 8.5, y0 + 8.5, 1.1, ln);
            }
            pen.dot((7.25, 7.25), 1.4, new);
        }
        Icon::Parameters => {
            pen.rect_fill(4.0, 2.5, 20.0, 21.5, top);
            pen.rect(4.0, 2.5, 20.0, 21.5, 1.3, ln);
            for y in [7.0, 12.0, 17.0] {
                pen.line(&[(7.0, y), (12.0, y)], 1.0, ln);
                pen.line(&[(14.0, y), (17.0, y)], 1.8, new);
            }
        }
        Icon::Scissors => {
            pen.circle((7.0, 17.5), 3.0, 1.5, ln);
            pen.circle((17.0, 17.5), 3.0, 1.5, ln);
            pen.line(&[(8.8, 15.2), (16.0, 3.0)], 1.6, ln);
            pen.line(&[(15.2, 15.2), (8.0, 3.0)], 1.6, ln);
            pen.dot((12.0, 9.0), 1.3, md);
        }
        Icon::MatchType => {
            pen.cube((7.0, 15.0), 6.0, 6.0, 5.0);
            let o = Pen::fit((17.0, 9.0), 6.0, 6.0, 5.0);
            pen.box_lines(o, [0.0; 3], [6.0, 6.0, 5.0], 1.0, ln);
            pen.arrow((10.0, 9.0), (13.5, 9.0), 1.5, 2.2, md);
            pen.line(&[(18.0, 16.0), (20.0, 21.0)], 2.2, pen.sem(WOOD));
        }
        Icon::Trim => {
            pen.line(&[(3.0, 8.0), (21.0, 8.0)], 1.6, ln);
            pen.line(&[(12.0, 21.0), (12.0, 8.0)], 2.0, new);
            pen.dashed(&[(12.0, 8.0), (12.0, 3.0)], 1.2, ln);
            pen.line(&[(15.0, 11.0), (21.0, 17.0)], 1.4, md);
            pen.line(&[(21.0, 11.0), (15.0, 17.0)], 1.4, md);
        }
        Icon::Split => {
            let o = Pen::fit((12.0, 12.0), 18.0, 3.0, 8.0);
            pen.block(o, [0.0; 3], [8.0, 3.0, 8.0]);
            pen.block(o, [10.0, 0.0, 0.0], [18.0, 3.0, 8.0]);
            let a = iso(o, [9.0, 0.0, 11.0]);
            let b = iso(o, [9.0, 3.0, -3.0]);
            pen.line(&[a, b], 1.6, md);
        }
        Icon::Array => {
            for (i, x) in [3.0, 9.5, 16.0].into_iter().enumerate() {
                let o = Pen::fit((x + 2.5, 13.0), 4.0, 4.0, 6.0);
                if i == 0 {
                    pen.block(o, [0.0; 3], [4.0, 4.0, 6.0]);
                } else {
                    pen.box_lines(o, [0.0; 3], [4.0, 4.0, 6.0], 1.1, new);
                }
            }
            pen.line(&[(3.0, 20.5), (21.0, 20.5)], 1.0, ln);
        }
        Icon::CreateSimilar => {
            pen.cube((8.0, 14.0), 7.0, 7.0, 6.0);
            pen.line(&[(17.0, 4.0), (17.0, 12.0)], 2.0, new);
            pen.line(&[(13.0, 8.0), (21.0, 8.0)], 2.0, new);
        }
    }
}

/// The icon of a view detail level (View Control Bar).
pub fn of_detail_level(d: ferro_core::model::DetailLevel) -> Icon {
    use ferro_core::model::DetailLevel;
    match d {
        DetailLevel::Coarse => Icon::DetailCoarse,
        DetailLevel::Medium => Icon::DetailMedium,
        DetailLevel::Fine => Icon::DetailFine,
    }
}

/// The icon of a display style (View Control Bar and View tab).
pub fn of_display_style(s: ferro_core::model::DisplayStyle) -> Icon {
    use ferro_core::model::DisplayStyle;
    match s {
        DisplayStyle::Shaded => Icon::StyleShaded,
        DisplayStyle::XRay => Icon::StyleXRay,
        DisplayStyle::Wireframe => Icon::StyleWireframe,
        DisplayStyle::HiddenLine => Icon::StyleHiddenLine,
    }
}

/// The curve edit icons (ADR 0014 §8.4): the curve in line ink, the part
/// the tool makes in `new` and the edit itself (cut, removed part, end
/// marker) in `modify`.
fn curve_shapes(pen: &Pen<'_>, icon: Icon) {
    let IconInks {
        line: ln,
        new,
        modify: md,
        ..
    } = pen.ink;
    let wave = |x0: f32, y0: f32, s: f32| -> Vec<P2> {
        (0..=16)
            .map(|i| {
                let t = i as f32 / 16.0;
                (x0 + t * 16.0 * s, y0 - (t * TAU * 0.75).sin() * 4.0 * s)
            })
            .collect()
    };
    match icon {
        Icon::CurveTrim => {
            // A cutter across a curve; the removed part dashed.
            pen.line(&[(14.0, 3.0), (14.0, 21.0)], 1.6, ln);
            pen.line(&[(3.0, 15.0), (14.0, 10.0)], 1.6, ln);
            pen.dashed(&[(14.0, 10.0), (21.0, 7.0)], 1.4, md);
            pen.line(&[(17.0, 5.0), (21.0, 10.0)], 1.4, md);
            pen.line(&[(21.0, 5.0), (17.0, 10.0)], 1.4, md);
        }
        Icon::CurveSplit => {
            let w = wave(3.0, 13.0, 1.1);
            let (a, b) = w.split_at(8);
            pen.line(a, 1.6, ln);
            let mut b = b.to_vec();
            if let Some(f) = a.last() {
                b.insert(0, *f);
            }
            pen.line(&b, 1.6, new);
            if let Some(p) = a.last() {
                pen.line(&[(p.0 - 2.0, p.1 - 5.0), (p.0 + 2.0, p.1 + 5.0)], 1.6, md);
            }
        }
        Icon::CurveExtend => {
            pen.line(&[(20.0, 3.0), (20.0, 21.0)], 1.6, ln);
            pen.line(&[(3.0, 16.0), (11.0, 12.0)], 1.6, ln);
            pen.dashed(&[(11.0, 12.0), (20.0, 7.5)], 1.4, new);
            pen.head((20.0, 7.5), (2.0, -1.0), 2.2, md);
        }
        Icon::CurveMerge => {
            pen.line(&[(3.0, 18.0), (8.0, 9.0), (12.0, 13.0)], 1.6, ln);
            pen.line(&[(12.0, 13.0), (16.0, 6.0), (21.0, 10.0)], 1.6, new);
            pen.dot((12.0, 13.0), 2.4, md);
        }
        Icon::CurveFillet => {
            pen.line(&[(4.0, 4.0), (4.0, 12.0)], 1.6, ln);
            pen.line(&[(12.0, 20.0), (20.0, 20.0)], 1.6, ln);
            pen.arc((12.0, 12.0), 8.0, FRAC_PI_2, PI, 1.8, new);
            pen.dashed(&[(4.0, 12.0), (4.0, 20.0), (12.0, 20.0)], 1.0, md);
        }
        Icon::CurveChamfer => {
            pen.line(&[(4.0, 4.0), (4.0, 13.0)], 1.6, ln);
            pen.line(&[(11.0, 20.0), (20.0, 20.0)], 1.6, ln);
            pen.line(&[(4.0, 13.0), (11.0, 20.0)], 1.8, new);
            pen.dashed(&[(4.0, 13.0), (4.0, 20.0), (11.0, 20.0)], 1.0, md);
        }
        Icon::CurveBlend => {
            pen.line(&[(2.0, 18.0), (8.0, 15.0)], 1.6, ln);
            pen.line(&[(16.0, 9.0), (22.0, 6.0)], 1.6, ln);
            let b: Vec<P2> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    let (p0, p1, p2, p3) = ((8.0, 15.0), (12.0, 13.0), (12.0, 11.0), (16.0, 9.0));
                    let x = u * u * u * p0.0
                        + 3.0 * u * u * t * p1.0
                        + 3.0 * u * t * t * p2.0
                        + t * t * t * p3.0;
                    let y = u * u * u * p0.1
                        + 3.0 * u * u * t * p1.1
                        + 3.0 * u * t * t * p2.1
                        + t * t * t * p3.1;
                    (x, y)
                })
                .collect();
            pen.line(&b, 1.8, new);
            pen.dot((8.0, 15.0), 1.6, md);
            pen.dot((16.0, 9.0), 1.6, md);
        }
        Icon::CurveOffset => {
            pen.line(&wave(3.0, 9.0, 1.1), 1.6, ln);
            pen.line(&wave(3.0, 17.0, 1.1), 1.6, new);
            pen.arrow((12.0, 10.5), (12.0, 16.0), 1.2, 1.8, md);
        }
        Icon::CurveRebuild => {
            let cp = [(3.0, 18.0), (8.0, 5.0), (16.0, 19.0), (21.0, 6.0)];
            pen.dashed(&cp, 1.0, ln);
            pen.line(&wave(3.0, 12.0, 1.1), 1.6, new);
            for q in cp {
                pen.dot(q, 1.7, md);
            }
        }
        Icon::CurveDivide => {
            let w = wave(3.0, 12.0, 1.1);
            pen.line(&w, 1.6, ln);
            for i in [0usize, 4, 8, 12, 16] {
                if let Some(p) = w.get(i) {
                    pen.dot(*p, 1.9, if i == 0 || i == 16 { new } else { md });
                }
            }
        }
        _ => {}
    }
}

/// Every icon, in declaration order (contact sheets and registry tests).
#[cfg(test)]
pub(crate) const ALL: [Icon; 192] = [
    Icon::Select,
    Icon::Line,
    Icon::Rectangle,
    Icon::Circle,
    Icon::Arc,
    Icon::Polygon,
    Icon::Freehand,
    Icon::FlipAlong,
    Icon::Protractor,
    Icon::Axes,
    Icon::PushPull,
    Icon::Offset,
    Icon::Move,
    Icon::Copy,
    Icon::Rotate,
    Icon::Scale,
    Icon::Mirror,
    Icon::Align,
    Icon::Eraser,
    Icon::Paint,
    Icon::Tape,
    Icon::Section,
    Icon::Wall,
    Icon::Floor,
    Icon::Door,
    Icon::Window,
    Icon::Roof,
    Icon::Column,
    Icon::Stair,
    Icon::Level,
    Icon::Subtract,
    Icon::Unite,
    Icon::Intersect,
    Icon::IntersectFaces,
    Icon::EdgeChamfer,
    Icon::EdgeFillet,
    Icon::FaceThicken,
    Icon::FaceMerge,
    Icon::FaceFromEdges,
    Icon::FollowMe,
    Icon::Cut,
    Icon::Join,
    Icon::Unjoin,
    Icon::SwitchJoin,
    Icon::Delete,
    Icon::Pin,
    Icon::Unpin,
    Icon::Hide,
    Icon::Unhide,
    Icon::Undo,
    Icon::Redo,
    Icon::Save,
    Icon::Open,
    Icon::New,
    Icon::Paste,
    Icon::ZoomExtents,
    Icon::ViewIso,
    Icon::ViewTop,
    Icon::ViewFront,
    Icon::Parallel,
    Icon::Panels,
    Icon::ResetLayout,
    Icon::Settings,
    Icon::Materials,
    Icon::Phases,
    Icon::Options,
    Icon::Keyboard,
    Icon::Palette,
    Icon::Ai,
    Icon::Agent,
    Icon::Accept,
    Icon::Reject,
    Icon::Plugin,
    Icon::Reload,
    Icon::Existing,
    Icon::Demolish,
    Icon::NewConstruction,
    Icon::EditType,
    Icon::Orbit,
    Icon::StructuralColumn,
    Icon::Beam,
    Icon::Foundation,
    Icon::Grid,
    Icon::ReferencePlane,
    Icon::RoofExtrusion,
    Icon::Ceiling,
    Icon::Railing,
    Icon::Room,
    Icon::RoomSeparation,
    Icon::TextNote,
    Icon::Dimension,
    Icon::Tag,
    Icon::ModelLine,
    Icon::FamilyPlace,
    Icon::SectionBox,
    Icon::PlanSection,
    Icon::FlipSection,
    Icon::NewView,
    Icon::Duct,
    Icon::Pipe,
    Icon::CableTray,
    Icon::Conduit,
    Icon::Worksets,
    Icon::Synchronize,
    Icon::Export,
    Icon::Home,
    Icon::Report,
    Icon::About,
    Icon::Quit,
    Icon::StyleShaded,
    Icon::StyleXRay,
    Icon::StyleWireframe,
    Icon::StyleHiddenLine,
    Icon::ViewScale,
    Icon::DetailCoarse,
    Icon::DetailMedium,
    Icon::DetailFine,
    Icon::SunPath,
    Icon::Shadows,
    Icon::CropView,
    Icon::CropRegion,
    Icon::TemporaryViewProperties,
    Icon::HideIsolate,
    Icon::RevealHidden,
    Icon::WorksharingDisplay,
    Icon::AnalyticalModel,
    Icon::ByFace,
    Icon::SlabEdge,
    Icon::Curtain,
    Icon::CurtainGrid,
    Icon::Mullion,
    Icon::Ramp,
    Icon::ModelText,
    Icon::Group,
    Icon::Area,
    Icon::Opening,
    Icon::Shaft,
    Icon::WorkPlane,
    Icon::Truss,
    Icon::Brace,
    Icon::Rebar,
    Icon::Fitting,
    Icon::AirTerminal,
    Icon::Fixture,
    Icon::Equipment,
    Icon::Light,
    Icon::Link,
    Icon::Import,
    Icon::Angle,
    Icon::Radius,
    Icon::Toposolid,
    Icon::Central,
    Icon::CreateLocal,
    Icon::Compact,
    Icon::Relinquish,
    Icon::EditingRequests,
    Icon::VisibilityGraphics,
    Icon::ThinLines,
    Icon::Camera,
    Icon::Callout,
    Icon::SwitchWindows,
    Icon::CloseInactive,
    Icon::Tile,
    Icon::Parameters,
    Icon::Scissors,
    Icon::MatchType,
    Icon::Trim,
    Icon::Split,
    Icon::Array,
    Icon::CreateSimilar,
    Icon::TagAll,
    Icon::LoadFamily,
    Icon::ProjectParameters,
    Icon::CurveTrim,
    Icon::CurveSplit,
    Icon::CurveExtend,
    Icon::CurveMerge,
    Icon::CurveFillet,
    Icon::CurveChamfer,
    Icon::CurveBlend,
    Icon::CurveOffset,
    Icon::CurveRebuild,
    Icon::CurveDivide,
    Icon::FlexPipe,
    Icon::FlexDuct,
    Icon::ZoomWindow,
    Icon::PreviousView,
    Icon::PositionCamera,
    Icon::Walk,
    Icon::LookAround,
    Icon::FittingUpgrade,
    Icon::FittingDowngrade,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_an_icon() {
        for k in ToolKind::ALL {
            let _ = Icon::of_tool(k);
        }
    }

    /// Tessellates what `draw` paints and fills the triangles into an RGBA
    /// image of `w × h` px over `bg`.
    fn render(w: u32, h: u32, dark: bool, bg: Color32, draw: impl Fn(&egui::Painter)) -> Vec<u8> {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        ctx.set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(w as f32, h as f32),
            )),
            ..Default::default()
        };
        let mut tex: (usize, usize, Vec<Color32>) = (0, 0, Vec::new());
        let mut apply = |out: &mut egui::FullOutput| {
            let set = std::mem::take(&mut out.textures_delta.set);
            for delta in set
                .into_iter()
                .filter(|(id, _)| *id == egui::TextureId::default())
                .flat_map(|(_, d)| d)
            {
                let egui::ImageData::Color(im) = &delta.image;
                match delta.pos {
                    None => tex = (im.size[0], im.size[1], im.pixels.clone()),
                    Some([px, py]) => {
                        for y in 0..im.size[1] {
                            for x in 0..im.size[0] {
                                tex.2[(py + y) * tex.0 + px + x] = im.pixels[y * im.size[0] + x];
                            }
                        }
                    }
                }
            }
            out.textures_delta.free.clear();
        };
        let mut first = ctx.run_ui(input(), |_| {});
        apply(&mut first);
        let mut out = ctx.run_ui(input(), |ui| {
            draw(&ui.ctx().layer_painter(egui::LayerId::background()))
        });
        apply(&mut out);
        let prims = ctx.tessellate(std::mem::take(&mut out.shapes), 1.0);
        let texel = |u: f32, v: f32| -> f32 {
            if tex.0 == 0 {
                return 1.0;
            }
            let x = ((u * tex.0 as f32) as usize).min(tex.0 - 1);
            let y = ((v * tex.1 as f32) as usize).min(tex.1 - 1);
            tex.2[y * tex.0 + x].a() as f32 / 255.0
        };
        let mut img: Vec<[f32; 4]> =
            vec![[bg.r() as f32, bg.g() as f32, bg.b() as f32, 255.0]; (w * h) as usize];
        for prim in prims {
            let egui::epaint::Primitive::Mesh(mesh) = prim.primitive else {
                continue;
            };
            for t in mesh.indices.chunks(3) {
                let v = [0, 1, 2].map(|i| &mesh.vertices[t[i] as usize]);
                let (a, b, c) = (v[0].pos, v[1].pos, v[2].pos);
                let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
                if area.abs() < 1e-6 {
                    continue;
                }
                let x0 = a.x.min(b.x).min(c.x).floor().max(0.0) as u32;
                let x1 = (a.x.max(b.x).max(c.x).ceil() as u32).min(w);
                let y0 = a.y.min(b.y).min(c.y).floor().max(0.0) as u32;
                let y1 = (a.y.max(b.y).max(c.y).ceil() as u32).min(h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
                        let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let ch = |f: fn(&Color32) -> u8| {
                            w0 * f(&v[0].color) as f32
                                + w1 * f(&v[1].color) as f32
                                + w2 * f(&v[2].color) as f32
                        };
                        let uv = |i: usize| w0 * v[0].uv[i] + w1 * v[1].uv[i] + w2 * v[2].uv[i];
                        let t = texel(uv(0), uv(1));
                        let src = [
                            ch(Color32::r),
                            ch(Color32::g),
                            ch(Color32::b),
                            ch(Color32::a),
                        ]
                        .map(|c| c * t);
                        let d = &mut img[(y * w + x) as usize];
                        let k = 1.0 - src[3] / 255.0;
                        for i in 0..4 {
                            d[i] = src[i] + d[i] * k;
                        }
                    }
                }
            }
        }
        img.iter()
            .flat_map(|p| p.map(|c| c.clamp(0.0, 255.0) as u8))
            .collect()
    }

    /// Shares of a rendered icon: (empty + line, green, orange).
    fn shares(img: &[u8], ink: &IconInks, bg: Color32) -> (f32, f32, f32) {
        let d = |p: &[u8], c: Color32| {
            (p[0] as f32 - c.r() as f32).abs()
                + (p[1] as f32 - c.g() as f32).abs()
                + (p[2] as f32 - c.b() as f32).abs()
        };
        let mut n = [0.0f32; 3];
        for p in img.chunks(4) {
            let cands = [
                (bg, 0),
                (ink.line, 0),
                (ink.top, 1),
                (ink.left, 1),
                (ink.right, 1),
                (ink.new, 1),
                (ink.modify, 2),
            ];
            let best = cands
                .iter()
                .min_by(|a, b| d(p, a.0).total_cmp(&d(p, b.0)))
                .map_or(0, |c| c.1);
            n[best] += 1.0;
        }
        let t = n.iter().sum::<f32>();
        (n[0] / t, n[1] / t, n[2] / t)
    }

    /// Writes contact sheets of every icon (48, 24 and 16 px, light and
    /// dark) to `$FERRO_ICON_DIR` (default `target/icons`).
    #[test]
    #[ignore]
    fn write_icon_pngs() {
        let dir = std::env::var_os("FERRO_ICON_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/icons")
            });
        std::fs::create_dir_all(&dir).expect("icon dir");
        let (cols, rows, zoom) = (5u32, 4u32, 2u32);
        let (cw, ch) = (112u32, 60u32);
        for (name, dark) in [("light", false), ("dark", true)] {
            let th = theme::for_mode(dark);
            let (bg, fg) = (th.surface, th.text);
            let (w, h) = (cols * cw, rows * ch);
            for (page, icons) in ALL.chunks((cols * rows) as usize).enumerate() {
                let img = render(w, h, dark, bg, |p| {
                    for (i, icon) in icons.iter().enumerate() {
                        let (cx, cy) = ((i as u32 % cols) * cw, (i as u32 / cols) * ch);
                        let at = |x: u32, y: u32, s: f32| {
                            Rect::from_min_size(
                                Pos2::new((cx + x) as f32, (cy + y) as f32),
                                Vec2::splat(s),
                            )
                        };
                        paint(p, at(4, 6, 48.0), *icon, fg);
                        paint(p, at(58, 6, 24.0), *icon, fg);
                        paint(p, at(88, 10, 16.0), *icon, fg);
                        paint(p, at(58, 33, 24.0), *icon, fg.gamma_multiply(0.6));
                    }
                });
                let (zw, zh) = (w * zoom, h * zoom);
                let mut big = vec![0u8; (zw * zh * 4) as usize];
                for y in 0..zh {
                    for x in 0..zw {
                        let s = (((y / zoom) * w + x / zoom) * 4) as usize;
                        let d = ((y * zw + x) * 4) as usize;
                        big[d..d + 4].copy_from_slice(&img[s..s + 4]);
                    }
                }
                std::fs::write(
                    dir.join(format!("icons_{name}_{page}.png")),
                    crate::logo::tests::png_wh(zw, zh, &big),
                )
                .expect("write png");
            }
            let ink = theme::icon_inks(dark);
            for icon in ALL {
                let one = render(48, 48, dark, bg, |p| {
                    paint(
                        p,
                        Rect::from_min_size(Pos2::ZERO, Vec2::splat(48.0)),
                        icon,
                        fg,
                    )
                });
                let (e, g, o) = shares(&one, ink, bg);
                println!(
                    "{name} {icon:?}: empty+line {:.0}% green {:.0}% orange {:.0}%",
                    e * 100.0,
                    g * 100.0,
                    o * 100.0
                );
            }
        }
    }
}

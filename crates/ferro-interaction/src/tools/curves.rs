//! Curve tools (ADR 0014 §8, M7-7.11.10 / .11): the Model Line tool with
//! its drawing methods in Tab order (line / polyline, arcs, circles,
//! interpolated and control-point curves) and the pick-based curve edit
//! tools (Trim, Split, Extend, Merge, Fillet, Chamfer, Blend, Offset Curve,
//! Rebuild, Divide). Each runs on the shared method engine (ADR 0012), so
//! the preview is the command run on a copy and the finish ends in one
//! named command. Values come from the Options Bar ([`CurveOptions`]); a
//! typed number sets the tool's main value (radius, distance, length).

use super::method::{DrawingMethod, MethodInput, Pick, PickRule, PickTarget, PlaneRule};
use super::{ToolCtx, ToolEvent, ToolKind, ToolOption, ToolState};
use ferro_core::algo::{BlendContinuity, CornerStyle, CurveEnd, ExtensionStyle};
use ferro_core::geom::{plane_through_points, Arc, GeomError};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::{Document, ElementBody, ElementId, ModelCurve};
use ferro_core::ops::curve_commands::{CreateModelCurve, CurvePoints, MAX_DEGREE};
use ferro_core::ops::curve_edit_commands::{
    BlendCurves, ChamferCurves, CurveEndRef, CurvePick, CurvePlane, DivideCurves, ExtendCurves,
    FilletCurves, MergeCurves, OffsetCurves, RebuildCurves, SplitCurves, TrimCurves,
};
use ferro_core::{AnyCommand, Length, Point3, Vec3};
use ferro_snap::vcb::VcbValue;

use PlaneRule::Inferred as I;

type Built = Result<Option<Vec<AnyCommand>>, String>;

fn one(c: impl Into<AnyCommand>) -> Built {
    Ok(Some(vec![c.into()]))
}

/// The Options Bar values of the curve tools (app state, never saved).
/// Lengths in mm.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveOptions {
    /// Degree of interpolated and control-point curves (1 to 11).
    pub degree: u32,
    /// Fillet radius.
    pub fillet_radius: f64,
    /// Chamfer distances along the first and the second curve.
    pub chamfer: [f64; 2],
    /// Fillet / chamfer: merge the result into one model curve.
    pub join: bool,
    /// Blend continuity: G2 (curvature) when on, else G1 (tangent).
    pub blend_g2: bool,
    /// Offset distance; `None` follows the cursor.
    pub offset_distance: Option<f64>,
    /// Offset corners.
    pub corners: CornerStyle,
    /// Offset to both sides.
    pub both_sides: bool,
    /// Rebuild: control point count and degree.
    pub rebuild_points: u32,
    pub rebuild_degree: u32,
    /// Divide into this many curves, or by this length when set.
    pub divide_count: u32,
    pub divide_length: Option<f64>,
    /// Extend by length: the length.
    pub extend_length: f64,
}

impl Default for CurveOptions {
    fn default() -> Self {
        CurveOptions {
            degree: 3,
            fillet_radius: 500.0,
            chamfer: [500.0, 500.0],
            join: false,
            blend_g2: true,
            offset_distance: None,
            corners: CornerStyle::Sharp,
            both_sides: false,
            rebuild_points: 10,
            rebuild_degree: 3,
            divide_count: 4,
            divide_length: None,
            extend_length: 1000.0,
        }
    }
}

macro_rules! method {
    ($key:literal, $label:literal, $picks:expr, [$($prompt:literal),+], $build:path) => {
        DrawingMethod {
            key: $key,
            label: $label,
            picks: $picks,
            plane: &[I],
            prompts: &[$($prompt),+],
            build: $build,
        }
    };
}

const CHAIN: PickRule = PickRule::Chain {
    min: 2,
    region: false,
};

/// Model Line methods (ADR 0014 §8.1-§8.3), Tab order.
pub static MODEL_CURVE: [DrawingMethod; 8] = [
    method!("model_curve.line", "Line / polyline", CHAIN,
        ["Click the start (on a face, an edge or in 3D).", "Click the next point, type a length, or finish (✓, double-click, Enter). Click the first point to close."],
        polyline),
    method!("model_curve.arc_three_points", "Arc: start, end, point on arc", PickRule::Fixed(3),
        ["Click the start of the arc.", "Click the end of the arc.", "Click a point the arc passes through."],
        arc_three_points),
    method!("model_curve.arc_center_ends", "Arc: centre and ends", PickRule::Fixed(3),
        ["Click the centre.", "Click the start (sets the radius).", "Click the end (counter-clockwise from the start)."],
        arc_center_ends),
    method!("model_curve.arc_tangent", "Arc: tangent end", PickRule::Fixed(2),
        ["Click the end of a model line to continue it.", "Click the end of the tangent arc."],
        arc_tangent),
    method!("model_curve.circle_center_radius", "Circle: centre and radius", PickRule::Fixed(2),
        ["Click the centre (on a face to draw on it).", "Click a point on the circle, or type the radius."],
        circle_center_radius),
    method!("model_curve.circle_three_points", "Circle: 3 points", PickRule::Fixed(3),
        ["Click the first point on the circle.", "Click the second point.", "Click the third point."],
        circle_three_points),
    method!("model_curve.interpolated", "Curve through points", CHAIN,
        ["Click the first point the curve passes through.", "Click the next point (d= sets the degree), then finish. Click the first point to close."],
        interpolated),
    method!("model_curve.control_points", "Control point curve", CHAIN,
        ["Click the first control point.", "Click the next control point (d= or the Options Bar sets the degree), then finish."],
        control_points),
];

/// The Trim tool's drawing method.
pub static TRIM: [DrawingMethod; 1] = [method!(
    "curve_trim.pick",
    "Cutter, then the part to remove",
    PickRule::Fixed(2),
    [
        "Click the cutting model line.",
        "Click the part of a crossing model line to remove."
    ],
    trim
)];

/// The Split tool's drawing method.
pub static SPLIT: [DrawingMethod; 1] = [method!(
    "curve_split.pick",
    "Pick a point",
    PickRule::Fixed(1),
    ["Click a model line where it is split."],
    split
)];

/// The Extend tool's drawing methods.
pub static EXTEND: [DrawingMethod; 2] = [
    method!(
        "curve_extend.to_boundary",
        "To a boundary",
        PickRule::Fixed(2),
        [
            "Click the boundary model line.",
            "Click a model line near the end to extend."
        ],
        extend_to_boundary
    ),
    method!(
        "curve_extend.by_length",
        "By a length",
        PickRule::Fixed(1),
        ["Click a model line near the end to extend (type the length first)."],
        extend_by_length
    ),
];

/// The Merge tool's drawing method.
pub static MERGE: [DrawingMethod; 1] = [method!(
    "curve_merge.pick",
    "Pick touching curves",
    PickRule::Elements(PickTarget::Edges),
    ["Click the touching model lines (click again to drop one), then finish."],
    merge
)];

/// The Fillet tool's drawing method.
pub static FILLET: [DrawingMethod; 1] = [method!(
    "curve_fillet.pick",
    "Two curves",
    PickRule::Fixed(2),
    [
        "Click the first model line near the corner (type the radius).",
        "Click the second model line near the corner (type the radius)."
    ],
    fillet
)];

/// The Chamfer tool's drawing method.
pub static CHAMFER: [DrawingMethod; 1] = [method!(
    "curve_chamfer.pick",
    "Two curves",
    PickRule::Fixed(2),
    [
        "Click the first model line near the corner (type the distance).",
        "Click the second model line near the corner."
    ],
    chamfer
)];

/// The Blend tool's drawing method.
pub static BLEND: [DrawingMethod; 1] = [method!(
    "curve_blend.pick",
    "Two curve ends",
    PickRule::Fixed(2),
    [
        "Click the first model line near the end to blend from.",
        "Click the second model line near the end to blend to."
    ],
    blend
)];

/// The Offset curve tool's drawing method.
pub static OFFSET: [DrawingMethod; 1] = [method!(
    "curve_offset.pick",
    "Curve, then side",
    PickRule::Fixed(2),
    [
        "Click the model line to offset.",
        "Click the side (the distance follows the cursor, or type it)."
    ],
    offset
)];

/// The Rebuild tool's drawing method.
pub static REBUILD: [DrawingMethod; 1] = [method!(
    "curve_rebuild.pick",
    "Pick a curve",
    PickRule::Fixed(1),
    ["Click the model line to rebuild (points and degree in the Options Bar)."],
    rebuild
)];

/// The Divide tool's drawing method.
pub static DIVIDE: [DrawingMethod; 1] = [method!(
    "curve_divide.pick",
    "Pick a curve",
    PickRule::Fixed(1),
    ["Click the model line to divide (count or length in the Options Bar)."],
    divide
)];

/// The methods of a curve tool; `None` for other tools.
pub fn methods_of(kind: ToolKind) -> Option<&'static [DrawingMethod]> {
    Some(match kind {
        ToolKind::ModelCurve => &MODEL_CURVE,
        ToolKind::CurveTrim => &TRIM,
        ToolKind::CurveSplit => &SPLIT,
        ToolKind::CurveExtend => &EXTEND,
        ToolKind::CurveMerge => &MERGE,
        ToolKind::CurveFillet => &FILLET,
        ToolKind::CurveChamfer => &CHAMFER,
        ToolKind::CurveBlend => &BLEND,
        ToolKind::CurveOffset => &OFFSET,
        ToolKind::CurveRebuild => &REBUILD,
        ToolKind::CurveDivide => &DIVIDE,
        _ => return None,
    })
}

/// What the Options Bar shows for a curve tool.
pub fn options(kind: ToolKind) -> &'static [ToolOption] {
    use ToolOption::*;
    match kind {
        ToolKind::ModelCurve => &[CurveDegree, Chain],
        ToolKind::CurveFillet => &[FilletRadius, JoinCurves, Multiple],
        ToolKind::CurveChamfer => &[ChamferDistances, JoinCurves, Multiple],
        ToolKind::CurveBlend => &[BlendContinuity, Multiple],
        ToolKind::CurveOffset => &[OffsetDistance, OffsetCorners, BothSides, Multiple],
        ToolKind::CurveRebuild => &[RebuildPoints, Multiple],
        ToolKind::CurveDivide => &[DivideBy, Multiple],
        ToolKind::CurveExtend => &[ExtendLength, Multiple],
        ToolKind::CurveTrim | ToolKind::CurveSplit | ToolKind::CurveMerge => &[Multiple],
        _ => &[],
    }
}

/// The main value a typed bare length sets, with its label.
pub fn value_label(kind: ToolKind) -> Option<&'static str> {
    Some(match kind {
        ToolKind::CurveFillet => "Radius",
        ToolKind::CurveChamfer | ToolKind::CurveOffset => "Distance",
        ToolKind::CurveExtend => "Length",
        ToolKind::CurveRebuild | ToolKind::CurveDivide => "Count",
        _ => return None,
    })
}

// ------------------------------------------------------------ helpers

fn chain_of(doc: &Document, id: ElementId) -> Option<&ModelCurve> {
    match &doc.get(id)?.body {
        ElementBody::ModelCurve(m) => Some(m),
        _ => None,
    }
}

/// The model curve a pick hit.
fn curve_of(doc: &Document, p: &Pick) -> Result<ElementId, String> {
    p.element
        .filter(|e| chain_of(doc, *e).is_some())
        .ok_or_else(|| "Click a model line.".to_string())
}

/// The end of model curve `id` nearer `p`.
fn nearer_end(doc: &Document, id: ElementId, p: Point3) -> CurveEnd {
    match chain_of(doc, id) {
        Some(m) if m.end().distance_to(p) < m.start().distance_to(p) => CurveEnd::End,
        _ => CurveEnd::Start,
    }
}

fn create(i: &MethodInput, f: impl FnOnce(&mut CreateModelCurve)) -> Built {
    let mut c = CreateModelCurve {
        curves: Vec::new(),
        through_points: Vec::new(),
        control_points: Vec::new(),
        degree: None,
        closed: false,
        level: i.level.map(|l| l.0),
        host: i.editing,
        name: None,
    };
    f(&mut c);
    one(c)
}

/// The degree typed (`d=5`) or set in the Options Bar, clamped to 1-11.
fn degree(i: &MethodInput) -> u32 {
    i.fields
        .count("d")
        .unwrap_or(i.opts.curve.degree)
        .clamp(1, MAX_DEGREE)
}

/// The points, and whether the chain was closed by a click on its first
/// point (the repeated point is dropped).
fn closed_points(i: &MethodInput) -> (Vec<Point3>, bool) {
    let mut pts = i.points();
    let closed = pts.len() >= 4
        && pts
            .first()
            .zip(pts.last())
            .is_some_and(|(a, b)| a.distance_to(*b) <= VERTEX_TOL);
    if closed {
        pts.pop();
    }
    (pts, closed)
}

/// A unit normal for a circle or arc drawn from `p`: the face it was
/// picked on, else up.
fn normal_of(p: &Pick) -> Vec3 {
    p.normal.map(|n| n.as_vec()).unwrap_or(Vec3::Z)
}

/// The circle about `c` through `start` (mm) in the plane with normal
/// `n`, as two half arcs from `start`.
fn circle_curves(c: Point3, start: Point3, n: Vec3) -> Result<Vec<CurvePoints>, String> {
    let w = start - c;
    let u = (w - n * w.dot(n))
        .normalize()
        .ok_or("Move the point away from the centre.")?
        .as_vec();
    let r = (w - n * w.dot(n)).length();
    if r < 1.0 {
        return Err("Move the point away from the centre.".into());
    }
    let v = n.cross(u);
    let (s, top, e, bottom) = (c + u * r, c + v * r, c - u * r, c - v * r);
    Ok(vec![
        CurvePoints {
            start: s,
            end: e,
            mid: Some(top),
        },
        CurvePoints {
            start: e,
            end: s,
            mid: Some(bottom),
        },
    ])
}

// ------------------------------------------------------------ drawing

fn polyline(i: &MethodInput) -> Built {
    let pts = i.points();
    if pts.len() < 2 {
        return Ok(None);
    }
    let curves = pts
        .windows(2)
        .map(|w| CurvePoints {
            start: w[0],
            end: w[1],
            mid: None,
        })
        .collect();
    create(i, |c| c.curves = curves)
}

fn arc_three_points(i: &MethodInput) -> Built {
    let [s, e, m] = i.points()[..] else {
        return Ok(None);
    };
    Arc::from_three_points(s, m, e).map_err(|_| "The three points are on one line.".to_string())?;
    create(i, |c| {
        c.curves = vec![CurvePoints {
            start: s,
            end: e,
            mid: Some(m),
        }]
    })
}

fn arc_center_ends(i: &MethodInput) -> Built {
    let [c, s, e] = i.points()[..] else {
        return Ok(None);
    };
    let (ws, we) = (s - c, e - c);
    let r = ws.length();
    if r < 1.0 {
        return Err("Click the start away from the centre.".into());
    }
    // The arc runs counter-clockwise seen from the side its plane normal
    // points to (up, or towards +Y / +X for a vertical plane).
    let mut n = ws
        .cross(we)
        .normalize()
        .ok_or("Click the end off the line through the centre and the start.")?
        .as_vec();
    let up = if n.z.abs() > VERTEX_TOL {
        n.z
    } else if n.y.abs() > VERTEX_TOL {
        n.y
    } else {
        n.x
    };
    if up < 0.0 {
        n = -n;
    }
    let u = ws * (1.0 / r);
    let v = n.cross(u);
    let mut sweep = we.dot(v).atan2(we.dot(u));
    if sweep <= 0.0 {
        sweep += std::f64::consts::TAU;
    }
    let at = |a: f64| c + (u * a.cos() + v * a.sin()) * r;
    create(i, |cmd| {
        cmd.curves = vec![CurvePoints {
            start: s,
            end: at(sweep),
            mid: Some(at(sweep * 0.5)),
        }]
    })
}

/// The point and leaving direction of the model curve end at `p`.
fn curve_end_at(doc: &Document, p: &Pick) -> Option<(Point3, Vec3)> {
    let m = chain_of(doc, p.element?)?;
    let first = m.curves().first()?;
    let last = m.curves().last()?;
    if m.end().distance_to(p.point) <= 1.0 {
        return Some((m.end(), last.tangent_at(1.0)?.as_vec()));
    }
    if m.start().distance_to(p.point) <= 1.0 {
        return Some((m.start(), -first.tangent_at(0.0)?.as_vec()));
    }
    None
}

fn arc_tangent(i: &MethodInput) -> Built {
    let Some(first) = i.picks.first() else {
        return Ok(None);
    };
    let (p0, t) = curve_end_at(i.doc, first)
        .ok_or("Start on the end of a model line: the arc continues it.")?;
    let Some(p1) = i.picks.get(1).map(|p| p.point) else {
        return Ok(None);
    };
    let d = p1 - p0;
    let Some(n) = t.cross(d).normalize().map(|n| n.as_vec()) else {
        // Straight ahead: the tangent continuation is a line.
        return create(i, |c| {
            c.curves = vec![CurvePoints {
                start: p0,
                end: p1,
                mid: None,
            }]
        });
    };
    let u = n.cross(t);
    let r = d.length_squared() / (2.0 * d.dot(u));
    let phi = d.dot(u).atan2(d.dot(t));
    let c = p0 + u * r;
    let mid = c + (-u * phi.cos() + t * phi.sin()) * r;
    create(i, |cmd| {
        cmd.curves = vec![CurvePoints {
            start: p0,
            end: p1,
            mid: Some(mid),
        }]
    })
}

fn circle_center_radius(i: &MethodInput) -> Built {
    let [c, p] = i.picks else {
        return Ok(None);
    };
    let curves = circle_curves(c.point, p.point, normal_of(c))?;
    create(i, |cmd| cmd.curves = curves)
}

fn circle_three_points(i: &MethodInput) -> Built {
    let [a, b, c] = i.points()[..] else {
        return Ok(None);
    };
    let arc = Arc::from_three_points(a, b, c)
        .map_err(|_| "The three points are on one line.".to_string())?;
    let curves = circle_curves(arc.center(), a, arc.normal().as_vec())?;
    create(i, |cmd| cmd.curves = curves)
}

fn interpolated(i: &MethodInput) -> Built {
    let (pts, closed) = closed_points(i);
    if pts.len() < 2 {
        return Ok(None);
    }
    let d = degree(i).min(pts.len() as u32 - 1).max(1);
    create(i, |c| {
        c.through_points = pts;
        c.degree = Some(d);
        c.closed = closed;
    })
}

fn control_points(i: &MethodInput) -> Built {
    let (pts, closed) = closed_points(i);
    if pts.len() < 2 {
        return Ok(None);
    }
    let d = degree(i).min(pts.len() as u32 - 1).max(1);
    create(i, |c| {
        c.control_points = pts;
        c.degree = Some(d);
        c.closed = closed;
    })
}

// ------------------------------------------------------------ editing

/// The two model curves picked (both must be model curves).
fn two(i: &MethodInput) -> Result<Option<[(ElementId, Point3); 2]>, String> {
    let [a, b] = i.picks else {
        if let Some(a) = i.picks.first() {
            curve_of(i.doc, a)?;
        }
        return Ok(None);
    };
    Ok(Some([
        (curve_of(i.doc, a)?, a.point),
        (curve_of(i.doc, b)?, b.point),
    ]))
}

fn trim(i: &MethodInput) -> Built {
    let Some([(cutter, _), (curve, point)]) = two(i)? else {
        return Ok(None);
    };
    if cutter == curve {
        return Err("Click another model line: a curve does not cut itself.".into());
    }
    one(TrimCurves {
        picks: vec![CurvePick { curve, point }],
        cutters: vec![cutter],
    })
}

fn split(i: &MethodInput) -> Built {
    let [p] = i.picks else { return Ok(None) };
    let curve = curve_of(i.doc, p)?;
    one(SplitCurves {
        curves: vec![curve],
        params: Vec::new(),
        points: vec![p.point],
        cutters: Vec::new(),
    })
}

fn extend_to_boundary(i: &MethodInput) -> Built {
    let Some([(boundary, _), (curve, point)]) = two(i)? else {
        return Ok(None);
    };
    if boundary == curve {
        return Err("Click another model line to extend.".into());
    }
    one(ExtendCurves {
        curves: vec![curve],
        curve_end: nearer_end(i.doc, curve, point),
        length: None,
        boundaries: vec![boundary],
        style: ExtensionStyle::Smooth,
    })
}

fn extend_by_length(i: &MethodInput) -> Built {
    let [p] = i.picks else { return Ok(None) };
    let curve = curve_of(i.doc, p)?;
    one(ExtendCurves {
        curves: vec![curve],
        curve_end: nearer_end(i.doc, curve, p.point),
        length: Some(Length::from_mm(i.opts.curve.extend_length)),
        boundaries: Vec::new(),
        style: ExtensionStyle::Smooth,
    })
}

fn merge(i: &MethodInput) -> Built {
    let mut curves: Vec<ElementId> = Vec::new();
    for p in i.picks {
        let e = curve_of(i.doc, p)?;
        if !curves.contains(&e) {
            curves.push(e);
        }
    }
    if curves.len() < 2 {
        return Err("Click two or more touching model lines.".into());
    }
    one(MergeCurves { curves })
}

/// The curves of a corner command: one curve picked twice fillets its own
/// corners.
fn corner_curves(a: ElementId, b: ElementId) -> Vec<ElementId> {
    if a == b {
        vec![a]
    } else {
        vec![a, b]
    }
}

fn fillet(i: &MethodInput) -> Built {
    let Some([(a, pa), (b, pb)]) = two(i)? else {
        return Ok(None);
    };
    one(FilletCurves {
        curves: corner_curves(a, b),
        radius: Length::from_mm(i.opts.curve.fillet_radius),
        picks: vec![pa, pb],
        plane: None,
        join: i.opts.curve.join,
    })
}

fn chamfer(i: &MethodInput) -> Built {
    let Some([(a, pa), (b, pb)]) = two(i)? else {
        return Ok(None);
    };
    let [d1, d2] = i.opts.curve.chamfer;
    one(ChamferCurves {
        curves: corner_curves(a, b),
        distance: Length::from_mm(d1),
        second_distance: Some(Length::from_mm(d2)),
        picks: vec![pa, pb],
        join: i.opts.curve.join,
    })
}

fn blend(i: &MethodInput) -> Built {
    let Some([(a, pa), (b, pb)]) = two(i)? else {
        return Ok(None);
    };
    one(BlendCurves {
        first: CurveEndRef {
            curve: a,
            end: nearer_end(i.doc, a, pa),
        },
        second: CurveEndRef {
            curve: b,
            end: nearer_end(i.doc, b, pb),
        },
        continuity: if i.opts.curve.blend_g2 {
            BlendContinuity::G2
        } else {
            BlendContinuity::G1
        },
        bulges: None,
    })
}

/// The offset plane of a model curve for a side point `side`, the signed
/// distance to `side` in it and the plane, from the chain's points: its
/// own plane (normal up), the horizontal plane through a straight
/// horizontal chain, else the plane through the chain and `side`.
pub fn offset_side(m: &ModelCurve, side: Point3) -> Result<(f64, CurvePlane), String> {
    let pts = m.polyline();
    let (foot, t) = m
        .curves()
        .iter()
        .map(|c| {
            let tt = c.closest_param(side);
            (c.point_at(tt), c.tangent_at(tt))
        })
        .min_by(|a, b| a.0.distance_to(side).total_cmp(&b.0.distance_to(side)))
        .ok_or("The model line is empty.")?;
    let t = t.ok_or("The curve has no direction there.")?.as_vec();
    let v = side - foot;
    let n = match plane_through_points(&pts) {
        Ok(p) => {
            let n = p.normal().as_vec();
            if n.z < 0.0 {
                -n
            } else {
                n
            }
        }
        Err(GeomError::NotPlanar) => return Err("Offset needs a flat model line.".into()),
        Err(_) if t.z.abs() <= VERTEX_TOL => Vec3::Z,
        Err(_) => t
            .cross(v)
            .normalize()
            .ok_or("Move the cursor off the line.")?
            .as_vec(),
    };
    let left = n.cross(t);
    let d = v - n * v.dot(n);
    let sign = if d.dot(left) >= 0.0 { 1.0 } else { -1.0 };
    Ok((
        sign * d.length(),
        CurvePlane {
            point: foot,
            normal: n,
        },
    ))
}

fn offset(i: &MethodInput) -> Built {
    let [p, side] = i.picks else {
        if let Some(p) = i.picks.first() {
            curve_of(i.doc, p)?;
        }
        return Ok(None);
    };
    let curve = curve_of(i.doc, p)?;
    let m = chain_of(i.doc, curve).ok_or("Click a model line.")?;
    let (d, plane) = offset_side(m, side.point)?;
    let o = &i.opts.curve;
    let dist = match o.offset_distance {
        Some(fixed) => fixed.abs() * d.signum(),
        None => d,
    };
    if dist.abs() < 1.0 {
        return Err("Move the cursor away from the curve.".into());
    }
    one(OffsetCurves {
        curves: vec![curve],
        distance: Length::from_mm(dist),
        plane: Some(plane),
        both_sides: o.both_sides,
        cap: false,
        corners: o.corners,
        fit_tol: None,
    })
}

fn rebuild(i: &MethodInput) -> Built {
    let [p] = i.picks else { return Ok(None) };
    let curve = curve_of(i.doc, p)?;
    let o = &i.opts.curve;
    one(RebuildCurves {
        curves: vec![curve],
        point_count: Some(o.rebuild_points.max(2)),
        degree: Some(o.rebuild_degree.clamp(1, MAX_DEGREE)),
        simplify: false,
        fit_tol: None,
    })
}

fn divide(i: &MethodInput) -> Built {
    let [p] = i.picks else { return Ok(None) };
    let curve = curve_of(i.doc, p)?;
    let o = &i.opts.curve;
    let (count, length) = match o.divide_length {
        Some(l) => (None, Some(Length::from_mm(l))),
        None => (Some(o.divide_count.max(2)), None),
    };
    one(DivideCurves {
        curves: vec![curve],
        count,
        length,
        split: true,
    })
}

// ------------------------------------------------------------ typing

/// A typed value for a curve edit tool: a bare number sets the tool's main
/// value (Fillet radius, Chamfer distances, Offset distance, Extend length,
/// Rebuild / Divide count) and, when the cursor gives the last pick, uses
/// it at once. `Ok(None)` leaves the text to the method engine.
pub fn typed(
    t: &mut ToolState,
    ctx: &ToolCtx,
    values: &[VcbValue],
) -> Result<Option<ToolEvent>, String> {
    let [VcbValue::Length(l)] = values else {
        return Ok(None);
    };
    let l = *l;
    let o = &mut t.opts.curve;
    let count = || -> Result<u32, String> {
        let n = l.round();
        if l > 0.0 && (l - n).abs() < 1e-9 && n <= 10_000.0 {
            Ok(n as u32)
        } else {
            Err("type a whole number".into())
        }
    };
    match t.kind {
        ToolKind::CurveFillet if l >= 0.0 => o.fillet_radius = l,
        ToolKind::CurveChamfer if l > 0.0 => o.chamfer = [l, l],
        ToolKind::CurveOffset if l > 0.0 => o.offset_distance = Some(l),
        ToolKind::CurveExtend if l > 0.0 => o.extend_length = l,
        ToolKind::CurveRebuild => o.rebuild_points = count()?.max(2),
        ToolKind::CurveDivide => {
            o.divide_count = count()?.max(2);
            o.divide_length = None;
        }
        ToolKind::CurveFillet
        | ToolKind::CurveChamfer
        | ToolKind::CurveOffset
        | ToolKind::CurveExtend => return Err("type a positive length".into()),
        _ => return Ok(None),
    }
    Ok(Some(t.commit_with_cursor(ctx)))
}

impl ToolState {
    /// Commit a curve edit tool with the cursor as its last pick, when
    /// the picks so far plus the cursor complete it; else nothing.
    fn commit_with_cursor(&mut self, ctx: &ToolCtx) -> ToolEvent {
        let Some(m) = self.method() else {
            return ToolEvent::None;
        };
        let PickRule::Fixed(n) = m.picks else {
            return ToolEvent::None;
        };
        if self.run.picks.len() + 1 != n {
            return ToolEvent::None;
        }
        match self.cursor_pick(ctx) {
            Some(p) if p.element.is_some() || (n == 2 && self.kind == ToolKind::CurveOffset) => {
                self.add_pick(ctx, p)
            }
            _ => ToolEvent::None,
        }
    }

    /// The model curves to highlight for a curve edit tool: those picked
    /// and the one under the cursor (element, its points at the facet
    /// preset).
    /// The idle selection highlights the model curve under the cursor.
    pub fn curve_marks(&self, ctx: &ToolCtx) -> Vec<(Vec<Point3>, bool)> {
        let select = self.kind == ToolKind::Select;
        if !select && (methods_of(self.kind).is_none() || self.kind == ToolKind::ModelCurve) {
            return Vec::new();
        }
        let mut out: Vec<(Vec<Point3>, bool)> = Vec::new();
        let mut seen: Vec<ElementId> = Vec::new();
        for p in &self.run.picks {
            if let Some(e) = p.element.filter(|e| !seen.contains(e)) {
                if let Some(m) = chain_of(ctx.doc, e) {
                    seen.push(e);
                    out.push((m.polyline(), true));
                }
            }
        }
        if let Some(e) = ctx.snap.and_then(|s| s.element) {
            let selected = select && ctx.selection.contains(&e);
            if let Some(m) = chain_of(ctx.doc, e).filter(|_| !seen.contains(&e) && !selected) {
                out.push((m.polyline(), false));
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "curves_tests.rs"]
mod tests;

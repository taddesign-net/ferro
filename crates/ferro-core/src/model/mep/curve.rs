//! MEP curves and their types (ADR 0019 §7.1–§7.4): one body for pipes,
//! ducts, cable trays, conduits, flex pipes and flex ducts; sizes snapped to
//! the type's segments; effective ends at connected fittings; the body
//! generated between them. Lengths in mm, angles in radians.

use super::connector::{side_of, Connector, ConnectorDomain, ConnectorShape, FlowDirection};
use crate::geom::Curve;
use crate::math::{tol, Angle, Point2, Point3, Transform, UnitVec3, Vec3};
use crate::model::cut::CutCache;
use crate::model::generate::GenIssue;
use crate::model::{Category, Document, Element, ElementBody, ElementId};
use crate::topo::Body;
use serde::{Deserialize, Serialize};

/// Facets of a round section.
pub const ROUND_FACETS: usize = 24;
/// Wall and bottom thickness of a cable tray whose type gives none (mm).
pub const DEFAULT_TRAY_THICKNESS: f64 = 2.0;

/// Width and height of a rectangular or oval section (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WidthHeight {
    pub width: f64,
    pub height: f64,
}

/// Size of an MEP curve (mm): `{diameter}` (round; pipes and conduits store
/// the nominal diameter), `{width, height}` (rectangular ducts, trays) or
/// `{oval: {width, height}}`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MepSize {
    Oval { oval: WidthHeight },
    Round { diameter: f64 },
    Rectangular { width: f64, height: f64 },
}

impl MepSize {
    /// The governing size (mm): the diameter, else the larger side.
    pub fn nominal(&self) -> f64 {
        match self {
            MepSize::Round { diameter } => *diameter,
            MepSize::Rectangular { width, height } => width.max(*height),
            MepSize::Oval { oval } => oval.width.max(oval.height),
        }
    }

    /// Stable shape name: `round`, `rectangular` or `oval`.
    pub fn shape_name(&self) -> &'static str {
        match self {
            MepSize::Round { .. } => "round",
            MepSize::Rectangular { .. } => "rectangular",
            MepSize::Oval { .. } => "oval",
        }
    }

    /// Short label such as `Ø50` or `400 × 200`.
    pub fn label(&self) -> String {
        let f = crate::math::format_number;
        match self {
            MepSize::Round { diameter } => format!("Ø{}", f(*diameter)),
            MepSize::Rectangular { width, height } => format!("{} × {}", f(*width), f(*height)),
            MepSize::Oval { oval } => format!("{} × {} oval", f(oval.width), f(oval.height)),
        }
    }
}

/// Section shape of an MEP curve type. Pipes, conduits and flex pipes are
/// `round`; ducts `round`, `rectangular` or `oval`; cable trays `ladder`,
/// `channel`, `solid_bottom` or `trough`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MepShape {
    #[default]
    Round,
    Rectangular,
    Oval,
    Ladder,
    Channel,
    SolidBottom,
    Trough,
}

impl MepShape {
    /// `true` for the cable tray shapes.
    pub fn is_tray(self) -> bool {
        matches!(
            self,
            MepShape::Ladder | MepShape::Channel | MepShape::SolidBottom | MepShape::Trough
        )
    }

    /// The size shape name a curve of this type must have.
    pub fn size_shape(self) -> &'static str {
        match self {
            MepShape::Round => "round",
            MepShape::Oval => "oval",
            _ => "rectangular",
        }
    }
}

/// One listed size of a segment (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SegmentSize {
    pub nominal: f64,
    #[serde(default)]
    pub inner: Option<f64>,
    #[serde(default)]
    pub outer: Option<f64>,
}

/// A segment of a type (Revit `PipeSegment` + schedule, or a duct / tray /
/// conduit size list): its sizes and the nominal range it serves (mm).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MepSegment {
    #[serde(default)]
    pub material: String,
    #[serde(default)]
    pub schedule: String,
    #[serde(default)]
    pub sizes: Vec<SegmentSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

/// A routing rule: a fitting type used for nominal sizes in `[min, max]`
/// (mm; absent = unbounded).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoutingRule {
    pub family_type: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

impl RoutingRule {
    /// `true` when `size` (mm) is within the rule's range.
    pub fn fits(&self, size: f64) -> bool {
        self.min.is_none_or(|m| size + tol::VERTEX_TOL >= m)
            && self.max.is_none_or(|m| size <= m + tol::VERTEX_TOL)
    }
}

/// How a branch joins a main: a `tee` fitting or a `tap` on the main's body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JunctionKind {
    #[default]
    Tee,
    Tap,
}

/// Routing preferences (ADR 0019 §7.3): per rule group, an ordered list of
/// rules; the first whose range contains the size wins.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Routing {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elbow: Vec<RoutingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub junction: Vec<RoutingRule>,
    #[serde(default)]
    pub junction_kind: JunctionKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cross: Vec<RoutingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transition: Vec<RoutingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub union: Vec<RoutingRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cap: Vec<RoutingRule>,
}

impl Routing {
    /// Every rule with its group name, in group order.
    pub fn rules(&self) -> impl Iterator<Item = (&'static str, &RoutingRule)> {
        [
            ("elbow", &self.elbow),
            ("junction", &self.junction),
            ("cross", &self.cross),
            ("transition", &self.transition),
            ("union", &self.union),
            ("cap", &self.cap),
        ]
        .into_iter()
        .flat_map(|(n, v)| v.iter().map(move |r| (n, r)))
    }
}

/// Insulation or lining (ADR 0019 §8): a thickness (mm) and a material.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Covering {
    pub thickness: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
}

/// An MEP curve type (body kind `mep_curve_type`; Revit `PipeType`,
/// `DuctType`, `CableTrayType`, `ConduitType`, `FlexPipeType`,
/// `FlexDuctType`). The element category says which.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MepCurveType {
    #[serde(default)]
    pub shape: MepShape,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<MepSegment>,
    #[serde(default)]
    pub routing: Routing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
    /// Size of a new curve when none is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_size: Option<MepSize>,
    /// Conduit standard (a name only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation: Option<Covering>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lining: Option<Covering>,
    /// Cable trays: side and bottom thickness (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<f64>,
    /// `routing` is filled with the built-in fittings the first time one of
    /// its curves needs a fitting (so unused fitting families are never
    /// loaded); cleared once filled or when routing is given.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub builtin_routing: bool,
}

/// An MEP curve (body kind `mep_curve`; Revit `MEPCurve`). Its type is
/// `Element::type_id`, its level `Element::level_id`. `curve` is the centre
/// line between the two nodes, in model coordinates: a `Line` for rigid
/// curves, an interpolated NURBS curve (or a line) for flex curves. The body
/// runs between the effective ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MepCurve {
    pub curve: Curve,
    pub size: MepSize,
    /// Pipes, ducts and flex: the system type picked while drawing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_type: Option<ElementId>,
    #[serde(default)]
    pub horizontal_justification: HorizontalJustification,
    #[serde(default)]
    pub vertical_justification: VerticalJustification,
    /// Rotation of a rectangular, oval or tray section about the axis.
    #[serde(default)]
    pub roll: Angle,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

/// Where the drawn line sits across the body, looking along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HorizontalJustification {
    Left,
    #[default]
    Center,
    Right,
}

/// Where the drawn line sits on the body vertically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalJustification {
    Top,
    #[default]
    Middle,
    Bottom,
}

/// `true` for the six MEP curve categories.
pub fn is_curve_category(c: Category) -> bool {
    matches!(
        c,
        Category::PipeCurves
            | Category::FlexPipeCurves
            | Category::DuctCurves
            | Category::FlexDuctCurves
            | Category::CableTrays
            | Category::Conduits
    )
}

/// `true` for flex pipe and flex duct.
pub fn is_flex(c: Category) -> bool {
    matches!(c, Category::FlexPipeCurves | Category::FlexDuctCurves)
}

/// The connector domain of an MEP curve category.
pub fn domain_of(c: Category) -> ConnectorDomain {
    match c {
        Category::DuctCurves | Category::FlexDuctCurves => ConnectorDomain::Duct,
        Category::CableTrays => ConnectorDomain::CableTray,
        Category::Conduits => ConnectorDomain::Conduit,
        _ => ConnectorDomain::Piping,
    }
}

/// The fitting category of an MEP curve category.
pub fn fitting_category(c: Category) -> Category {
    match c {
        Category::DuctCurves | Category::FlexDuctCurves => Category::DuctFittings,
        Category::CableTrays => Category::CableTrayFittings,
        Category::Conduits => Category::ConduitFittings,
        _ => Category::PipeFittings,
    }
}

/// The shapes a type of this curve category may have.
pub fn allowed_shapes(c: Category) -> &'static [MepShape] {
    match c {
        Category::DuctCurves => &[MepShape::Round, MepShape::Rectangular, MepShape::Oval],
        Category::FlexDuctCurves => &[MepShape::Round, MepShape::Rectangular],
        Category::CableTrays => &[
            MepShape::Ladder,
            MepShape::Channel,
            MepShape::SolidBottom,
            MepShape::Trough,
        ],
        _ => &[MepShape::Round],
    }
}

/// A size problem: `ferro.mep.size_out_of_range` or
/// `ferro.mep.invalid_curve` (a shape the type does not have).
#[derive(Debug, Clone, PartialEq)]
pub struct SizeError {
    pub code: &'static str,
    pub message: String,
}

/// A size after snapping to the type's segments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedSize {
    pub size: MepSize,
    /// The size was rounded up (`ferro.mep.size_rounded`).
    pub rounded: bool,
    /// Round pipes and conduits: inner and outer diameter of the segment row.
    pub inner: Option<f64>,
    pub outer: Option<f64>,
}

fn out_of_range(v: f64, max: Option<f64>) -> SizeError {
    let f = crate::math::format_number;
    SizeError {
        code: "ferro.mep.size_out_of_range",
        message: match max {
            Some(m) if v > 0.0 => format!("{} mm is above the largest size {} mm", f(v), f(m)),
            _ => format!("{} mm is not a size: sizes are above 0", f(v)),
        },
    }
}

/// Sorted listed sizes of every segment of `t`.
fn listed(t: &MepCurveType) -> Vec<SegmentSize> {
    let mut all: Vec<SegmentSize> = t.segments.iter().flat_map(|s| s.sizes.clone()).collect();
    all.sort_by(|a, b| a.nominal.total_cmp(&b.nominal));
    all.dedup_by(|a, b| tol::eq_len(a.nominal, b.nominal));
    all
}

/// One value snapped up to the listed sizes: `(value, rounded, row)`.
fn snap(v: f64, sizes: &[SegmentSize]) -> Result<(f64, bool, Option<SegmentSize>), SizeError> {
    if !v.is_finite() || v + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(out_of_range(v, None));
    }
    if sizes.is_empty() {
        return Ok((v, false, None));
    }
    match sizes.iter().find(|s| s.nominal + tol::VERTEX_TOL >= v) {
        Some(s) => Ok((s.nominal, !tol::eq_len(s.nominal, v), Some(*s))),
        None => Err(out_of_range(v, sizes.last().map(|s| s.nominal))),
    }
}

/// Snap `size` to the type's sizes (ADR 0019 §7.2): a size not listed
/// rounds up to the next listed one; above the largest, or below
/// `SHORT_CURVE_TOL`, fails `ferro.mep.size_out_of_range`; a shape other
/// than the type's fails `ferro.mep.invalid_curve`.
pub fn resolve_size(t: Option<&MepCurveType>, size: &MepSize) -> Result<ResolvedSize, SizeError> {
    let shape = t.map(|t| t.shape).unwrap_or(match size {
        MepSize::Round { .. } => MepShape::Round,
        MepSize::Rectangular { .. } => MepShape::Rectangular,
        MepSize::Oval { .. } => MepShape::Oval,
    });
    if shape.size_shape() != size.shape_name() {
        return Err(SizeError {
            code: "ferro.mep.invalid_curve",
            message: format!(
                "a {} size does not fit a type of shape {}",
                size.shape_name(),
                shape.size_shape()
            ),
        });
    }
    let sizes = t.map(listed).unwrap_or_default();
    Ok(match *size {
        MepSize::Round { diameter } => {
            let (d, rounded, row) = snap(diameter, &sizes)?;
            ResolvedSize {
                size: MepSize::Round { diameter: d },
                rounded,
                inner: row.and_then(|r| r.inner),
                outer: row.and_then(|r| r.outer),
            }
        }
        MepSize::Rectangular { width, height } => {
            let (w, rw, _) = snap(width, &sizes)?;
            let (h, rh, _) = snap(height, &sizes)?;
            ResolvedSize {
                size: MepSize::Rectangular {
                    width: w,
                    height: h,
                },
                rounded: rw || rh,
                inner: None,
                outer: None,
            }
        }
        MepSize::Oval { oval } => {
            let (w, rw, _) = snap(oval.width, &sizes)?;
            let (h, rh, _) = snap(oval.height, &sizes)?;
            ResolvedSize {
                size: MepSize::Oval {
                    oval: WidthHeight {
                        width: w,
                        height: h,
                    },
                },
                rounded: rw || rh,
                inner: None,
                outer: None,
            }
        }
    })
}

/// The type of an MEP curve element, if it has one.
pub fn curve_type<'a>(doc: &'a Document, e: &Element) -> Option<&'a MepCurveType> {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::MepCurveType(t)) => Some(t),
        _ => None,
    }
}

/// Section frame `(side, up)` of a curve running along `d`, rolled by
/// `roll` radians about it: `side` horizontal to the right, `up` above
/// (model X as side for a vertical `d`).
pub fn section_frame(d: UnitVec3, roll: f64) -> (Vec3, Vec3) {
    let s0 = side_of(d).as_vec();
    let u0 = s0.cross(d.as_vec());
    let (sn, c) = roll.sin_cos();
    (s0 * c + u0 * sn, u0 * c - s0 * sn)
}

/// Section outline of a curve (counter-clockwise in `(side, up)`), mm.
pub fn section_outline(cat: Category, t: Option<&MepCurveType>, r: &ResolvedSize) -> Vec<Point2> {
    match r.size {
        MepSize::Round { diameter } => {
            let d = r.outer.unwrap_or(diameter);
            circle(d * 0.5, ROUND_FACETS)
        }
        MepSize::Rectangular { width, height } => {
            let (w, h) = (width * 0.5, height * 0.5);
            if cat == Category::CableTrays {
                let th = t
                    .and_then(|t| t.thickness)
                    .unwrap_or(DEFAULT_TRAY_THICKNESS)
                    .clamp(tol::SHORT_CURVE_TOL, w.min(height) * 0.5);
                // An open U: bottom and two sides.
                return vec![
                    Point2::new(-w, -h),
                    Point2::new(w, -h),
                    Point2::new(w, h),
                    Point2::new(w - th, h),
                    Point2::new(w - th, -h + th),
                    Point2::new(-w + th, -h + th),
                    Point2::new(-w + th, h),
                    Point2::new(-w, h),
                ];
            }
            vec![
                Point2::new(-w, -h),
                Point2::new(w, -h),
                Point2::new(w, h),
                Point2::new(-w, h),
            ]
        }
        MepSize::Oval { oval } => stadium(oval.width, oval.height),
    }
}

fn circle(r: f64, n: usize) -> Vec<Point2> {
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            Point2::new(r * a.cos(), r * a.sin())
        })
        .collect()
}

/// A flat oval: two half circles joined by straight sides.
fn stadium(w: f64, h: f64) -> Vec<Point2> {
    let (long, short) = (w.max(h), w.min(h));
    let r = short * 0.5;
    let c = (long - short) * 0.5;
    let half = ROUND_FACETS / 2;
    let mut pts = Vec::new();
    for k in 0..=half {
        let a = -std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / half as f64;
        pts.push(Point2::new(c + r * a.cos(), r * a.sin()));
    }
    for k in 0..=half {
        let a = std::f64::consts::FRAC_PI_2 + std::f64::consts::PI * k as f64 / half as f64;
        pts.push(Point2::new(-c + r * a.cos(), r * a.sin()));
    }
    if h > w {
        pts.iter().map(|p| Point2::new(-p.y, p.x)).collect()
    } else {
        pts
    }
}

/// A prism of `outline` (in the section frame) from `a` to `b`.
fn prism(outline: &[Point2], a: Point3, b: Point3, roll: f64) -> Option<Body> {
    let d = (b - a).normalize()?;
    let (s, u) = section_frame(d, roll);
    let m = outline.len();
    let mut pts: Vec<Point3> = Vec::with_capacity(2 * m);
    for p in [a, b] {
        pts.extend(outline.iter().map(|q| p + s * q.x + u * q.y));
    }
    let mut faces: Vec<Vec<usize>> = (0..m)
        .map(|j| vec![j, (j + 1) % m, m + (j + 1) % m, m + j])
        .collect();
    faces.push((0..m).rev().collect());
    faces.push((m..2 * m).collect());
    let (body, _) = Body::from_polygons(&pts, &faces).ok()?;
    if body.volume() >= 0.0 {
        return Some(body);
    }
    faces.iter_mut().for_each(|f| f.reverse());
    Body::from_polygons(&pts, &faces).ok().map(|r| r.0)
}

/// Direction of the curve at its start and end (unit, along the curve).
pub fn end_tangents(c: &Curve) -> Option<(UnitVec3, UnitVec3)> {
    Some((c.tangent_at(0.0)?, c.tangent_at(1.0)?))
}

/// The two effective ends (ADR 0019 §7.4) and the problems found: a curve
/// end connected to a fitting, accessory or equipment connector ends at
/// that connector's origin when it lies on the curve's line within
/// `VERTEX_TOL` (flex: anywhere); otherwise `ferro.mep.connection_broken`
/// and the drawn end.
pub fn effective_ends(doc: &Document, e: &Element, c: &MepCurve) -> ([Point3; 2], Vec<GenIssue>) {
    let mut ends = [c.curve.start(), c.curve.end()];
    let mut issues = Vec::new();
    let flex = is_flex(e.category);
    for r in doc.relationships() {
        let Some(idx) = r.connectors else { continue };
        let Some(pos) = r.elements.iter().position(|x| *x == e.id) else {
            continue;
        };
        let (mine, other, theirs) = (idx[pos], r.elements[1 - pos], idx[1 - pos]);
        if mine > 1 {
            continue;
        }
        let Some(o) = doc.get(other) else { continue };
        if matches!(o.body, ElementBody::MepCurve(_)) {
            continue;
        }
        let Some(oc) = super::connectors_of(doc, o)
            .into_iter()
            .find(|k| k.index == theirs)
        else {
            continue;
        };
        let k = mine as usize;
        let on_line = match &c.curve {
            Curve::Line(l) if !flex => {
                let t = l.closest_param(oc.origin);
                l.point_at(t).distance_to(oc.origin) <= tol::VERTEX_TOL
            }
            _ => true,
        };
        if on_line {
            ends[k] = oc.origin;
        } else {
            issues.push(GenIssue::warning(
                "ferro.mep.connection_broken",
                format!(
                    "{}: connector {} of {} is off the curve; the curve keeps its drawn end",
                    e.label(),
                    theirs,
                    o.label()
                ),
                e.id,
            ));
        }
    }
    (ends, issues)
}

/// The connectors of an MEP curve: index 0 at the effective start pointing
/// back along the curve, index 1 at the effective end pointing on.
pub fn curve_connectors(doc: &Document, e: &Element, c: &MepCurve) -> Vec<Connector> {
    let Some((t0, t1)) = end_tangents(&c.curve) else {
        return Vec::new();
    };
    let (ends, _) = effective_ends(doc, e, c);
    let t = curve_type(doc, e);
    let size = resolve_size(t, &c.size).map(|r| r.size).unwrap_or(c.size);
    let domain = domain_of(e.category);
    let classification = c
        .system_type
        .and_then(|s| super::system::classification_of_type(doc, s));
    let shape = match size {
        MepSize::Round { diameter } => ConnectorShape::Round { diameter },
        MepSize::Rectangular { width, height } => ConnectorShape::Rectangular { width, height },
        MepSize::Oval { oval } => ConnectorShape::Oval {
            width: oval.width,
            height: oval.height,
        },
    };
    let up = |d: UnitVec3| match shape {
        ConnectorShape::Round { .. } | ConnectorShape::None => None,
        _ => section_frame(d, c.roll.rad()).1.normalize(),
    };
    [(0u32, ends[0], -t0, t0), (1u32, ends[1], t1, t1)]
        .into_iter()
        .map(|(index, origin, direction, along)| Connector {
            index,
            name: None,
            domain,
            shape,
            origin,
            direction,
            up: up(along),
            flow: FlowDirection::Bidirectional,
            classification: if domain.has_flow() {
                classification
            } else {
                None
            },
        })
        .collect()
}

fn invalid(e: &Element, why: impl Into<String>) -> GenIssue {
    GenIssue::error(
        "ferro.mep.invalid_curve",
        format!("{}: {}", e.label(), why.into()),
        e.id,
    )
}

/// Check what a curve's category allows: a curve category, a rigid curve
/// that is a `Line`, a type of this category with an allowed shape, and a
/// size of the type's shape. Fails with `ferro.mep.invalid_curve`.
pub fn check_curve(doc: &Document, e: &Element, c: &MepCurve) -> Result<(), GenIssue> {
    if !is_curve_category(e.category) {
        return Err(invalid(
            e,
            format!("{} is not an MEP curve category", e.category),
        ));
    }
    let flex = is_flex(e.category);
    match &c.curve {
        Curve::Line(_) => {}
        Curve::Nurbs(_) if flex => {}
        _ => {
            return Err(invalid(
                e,
                if flex {
                    "a flex curve is a line or an interpolated curve"
                } else {
                    "a rigid MEP curve is a straight line"
                },
            ))
        }
    }
    if let Some(tid) = e.type_id {
        match doc.get(tid) {
            Some(t) if matches!(t.body, ElementBody::MepCurveType(_)) => {
                if t.category != e.category {
                    return Err(invalid(
                        e,
                        format!("its type {} is a {}", t.label(), t.category),
                    ));
                }
            }
            _ => return Err(invalid(e, format!("{tid} is not an MEP curve type"))),
        }
    }
    if let Some(t) = curve_type(doc, e) {
        if !allowed_shapes(e.category).contains(&t.shape) {
            return Err(invalid(
                e,
                format!("a {} type cannot be {:?}", e.category, t.shape),
            ));
        }
    }
    Ok(())
}

/// Build an MEP curve body (ADR 0019 §7.1) between its effective ends, with
/// the warnings found (`ferro.mep.size_rounded`,
/// `ferro.mep.connection_broken`). Fails with `ferro.mep.invalid_curve`,
/// `ferro.mep.size_out_of_range` or `ferro.mep.curve_too_short` (effective
/// ends closer than `SHORT_CURVE_TOL`, or reversed).
pub fn mep_curve_body(
    doc: &Document,
    e: &Element,
    c: &MepCurve,
) -> (Result<Body, GenIssue>, Vec<GenIssue>) {
    mep_curve_body_cached(doc, e, c, None)
}

/// [`mep_curve_body`] with the built body kept in `cache`, keyed by section
/// and path (the same body; sweeping a flex rail is the costly part of
/// regenerating).
pub(crate) fn mep_curve_body_cached(
    doc: &Document,
    e: &Element,
    c: &MepCurve,
    cache: Option<&CutCache>,
) -> (Result<Body, GenIssue>, Vec<GenIssue>) {
    if let Err(i) = check_curve(doc, e, c) {
        return (Err(i), Vec::new());
    }
    let t = curve_type(doc, e);
    let r = match resolve_size(t, &c.size) {
        Ok(r) => r,
        Err(s) => {
            return (
                Err(GenIssue::error(
                    s.code,
                    format!("{}: {}", e.label(), s.message),
                    e.id,
                )),
                Vec::new(),
            )
        }
    };
    let mut warnings = Vec::new();
    if r.rounded {
        warnings.push(GenIssue::warning(
            "ferro.mep.size_rounded",
            format!(
                "{}: size {} is not listed; it uses {}",
                e.label(),
                c.size.label(),
                r.size.label()
            ),
            e.id,
        ));
    }
    let (ends, mut more) = effective_ends(doc, e, c);
    warnings.append(&mut more);
    let too_short = || {
        GenIssue::error(
            "ferro.mep.curve_too_short",
            format!("{} is too short for its fittings", e.label()),
            e.id,
        )
    };
    let outline = section_outline(e.category, t, &r);
    let body = match &c.curve {
        Curve::Line(_) => {
            let (a, b) = (ends[0], ends[1]);
            let drawn = c.curve.end() - c.curve.start();
            if a.distance_to(b) + tol::PARAM_TOL < tol::SHORT_CURVE_TOL || (b - a).dot(drawn) <= 0.0
            {
                return (Err(too_short()), warnings);
            }
            let mut key: Vec<f64> = outline.iter().flat_map(|p| [p.x, p.y]).collect();
            key.extend([a.x, a.y, a.z, b.x, b.y, b.z, c.roll.rad()]);
            CutCache::body_from(cache, "mep_prism", &key, || {
                prism(&outline, a, b, c.roll.rad())
            })
        }
        curve => {
            let mut rail = curve.tessellate();
            if let Some(f) = rail.first_mut() {
                *f = ends[0];
            }
            if let Some(l) = rail.last_mut() {
                *l = ends[1];
            }
            let len: f64 = rail.windows(2).map(|w| w[0].distance_to(w[1])).sum();
            if len + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
                return (Err(too_short()), warnings);
            }
            let prof: Vec<Point2> = outline.iter().map(|p| Point2::new(p.x, p.y)).collect();
            // The profile length first: it splits the key unambiguously.
            let mut key = vec![prof.len() as f64];
            key.extend(prof.iter().flat_map(|p| [p.x, p.y]));
            key.extend(rail.iter().flat_map(|p| [p.x, p.y, p.z]));
            CutCache::body_from(cache, "mep_sweep", &key, || {
                crate::algo::sweep_along_rail(&prof, &rail, false).ok()
            })
        }
    };
    match body {
        Some(b) => (Ok(b), warnings),
        None => (Err(too_short()), warnings),
    }
}

/// Move an MEP curve rigidly.
pub fn transform_curve(c: &mut MepCurve, t: &Transform) -> Result<(), crate::geom::GeomError> {
    c.curve = c.curve.transformed(t)?;
    Ok(())
}

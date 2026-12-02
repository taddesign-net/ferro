//! Stairs by component (ADR 0015 §5, Revit `Stairs` with `StairsRun` and
//! `StairsLanding`): a stair holds its runs and landings as sub-parts, keyed
//! by creation order (ADR 0015 §1). Regeneration spreads the risers over the
//! runs, places landings between them and builds a faceted body; the body
//! is a cache. Lengths in mm.

use super::bim::WallTop;
use super::generate::{level_elevation, GenIssue};
use super::{Document, Element, ElementBody, ElementId};
use crate::algo::sweep_along_rail;
use crate::geom::Curve;
use crate::math::{tol, Length, Point2, Point3, Vec2};
use crate::topo::Body;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default maximum riser height when a stair has no type (mm).
pub const DEFAULT_MAX_RISER: f64 = 180.0;
/// Default minimum tread depth when a stair has no type (mm).
pub const DEFAULT_MIN_TREAD: f64 = 250.0;
/// Default target tread depth (mm), used by tools to lay out a run.
pub const DEFAULT_TREAD_DEPTH: f64 = 280.0;
/// Default run width (mm).
pub const DEFAULT_RUN_WIDTH: f64 = 1200.0;

/// Runs that overlap in plan need at least this much height between them
/// (mm), else `ferro.stair.run_overlap`.
pub const MIN_HEADROOM: f64 = 2000.0;

/// Gap between the separate shells of one body (tread blocks, landings,
/// stringers), so shells never touch (mm).
pub(crate) const SHELL_GAP: f64 = 1.0;

/// Support beam under each side of a straight run (Revit stringer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stringer {
    /// Horizontal width (mm).
    pub width: Length,
    /// Depth below the nosing line, perpendicular to the pitch (mm).
    pub depth: Length,
}

/// A stair type (system family type): code limits and structure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StairType {
    /// Largest riser height allowed; a higher riser warns
    /// `ferro.stair.too_steep` (mm).
    pub max_riser: Length,
    /// Smallest tread depth allowed; a shorter tread warns
    /// `ferro.stair.too_steep` (mm).
    pub min_tread: Length,
    /// Target tread depth used to lay out new runs (mm).
    pub tread_depth: Length,
    /// Waist thickness of a run under its treads, perpendicular to the
    /// pitch (mm).
    pub run_thickness: Length,
    /// Landing slab thickness (mm).
    pub landing_thickness: Length,
    /// Stringers on both sides of straight runs; `None` for a monolithic
    /// stair.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stringer: Option<Stringer>,
    /// Material of the whole stair.
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Default for StairType {
    fn default() -> Self {
        StairType {
            max_riser: Length::from_mm(DEFAULT_MAX_RISER),
            min_tread: Length::from_mm(DEFAULT_MIN_TREAD),
            tread_depth: Length::from_mm(DEFAULT_TREAD_DEPTH),
            run_thickness: Length::from_mm(150.0),
            landing_thickness: Length::from_mm(200.0),
            stringer: None,
            material: None,
        }
    }
}

/// Which line of a run its path runs along (Revit `StairsRunJustification`
/// left / center / right, looking up the run).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunLocationLine {
    #[default]
    Center,
    Left,
    Right,
}

/// One run of a stair: its path in plan (z ignored) walked upwards, and its
/// width. Runs climb in list order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StairRun {
    /// Chain of curves (a line for a straight run, an arc for a spiral
    /// run), start to end.
    pub path: Vec<Curve>,
    pub width: Length,
    #[serde(default)]
    pub location_line: RunLocationLine,
}

/// The landing between two consecutive runs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StairLanding {
    /// Generated from the end of the lower run and the start of the upper
    /// one (Revit `CreateAutomaticLanding`).
    #[default]
    Auto,
    /// A sketched outline in plan (mm).
    Outline { outline: Vec<Point2> },
}

/// A stair by component. Base level = `Element::level_id`; type =
/// `Element::type_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stair {
    #[serde(default)]
    pub base_offset: Length,
    pub top: WallTop,
    pub runs: Vec<StairRun>,
    /// `landings[i]` joins run `i` to run `i + 1`; missing entries are
    /// automatic.
    #[serde(default)]
    pub landings: Vec<StairLanding>,
    /// Number of risers; `None` derives it from the height and the type's
    /// maximum riser.
    #[serde(default)]
    pub riser_count: Option<u32>,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

/// One run as regenerated.
#[derive(Debug, Clone, PartialEq)]
pub struct RunLayout {
    /// Path in plan, as a polyline (arcs faceted).
    pub centre: Vec<Point2>,
    /// Left and right edges, same vertex count as `centre`.
    pub left: Vec<Point2>,
    pub right: Vec<Point2>,
    /// Plan length of the path (mm).
    pub length: f64,
    pub risers: u32,
    /// Tread depth along the path (mm); 0 for a run of one riser.
    pub tread: f64,
    /// Elevation of the floor or landing the run starts on, and of the one
    /// it arrives at (mm).
    pub z_base: f64,
    pub z_top: f64,
}

impl RunLayout {
    /// Point of the centre, left or right edge at plan distance `s` along
    /// the path (clamped to the run).
    pub fn at(&self, line: &[Point2], s: f64) -> Point2 {
        let mut acc = 0.0;
        for k in 0..self.centre.len().saturating_sub(1) {
            let seg = self.centre[k].distance_to(self.centre[k + 1]);
            if s <= acc + seg || k + 2 == self.centre.len() {
                let t = if seg > 0.0 {
                    ((s - acc) / seg).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                return line[k] + (line[k + 1] - line[k]) * t;
            }
            acc += seg;
        }
        line.first().copied().unwrap_or(Point2::ORIGIN)
    }

    /// Height of the nosing line at plan distance `s`: from the first
    /// riser's top at the start to the arrival level at the end (mm).
    pub fn nosing_z(&self, s: f64) -> f64 {
        let h = (self.z_top - self.z_base) / f64::from(self.risers.max(1));
        if self.length <= 0.0 {
            return self.z_top;
        }
        self.z_base + h + (self.z_top - self.z_base - h) * (s / self.length).clamp(0.0, 1.0)
    }

    /// Plan footprint: right edge forward, left edge back (counter-clockwise).
    pub fn footprint(&self) -> Vec<Point2> {
        self.right
            .iter()
            .copied()
            .chain(self.left.iter().rev().copied())
            .collect()
    }
}

/// A landing as regenerated: outline in plan (counter-clockwise) and the
/// elevation of its top (mm).
#[derive(Debug, Clone, PartialEq)]
pub struct LandingLayout {
    pub outline: Vec<Point2>,
    pub z: f64,
}

/// A stair as regenerated: elevations, risers, runs and landings.
#[derive(Debug, Clone, PartialEq)]
pub struct StairLayout {
    pub z0: f64,
    pub z1: f64,
    pub riser_count: u32,
    /// Actual riser height (mm).
    pub riser_height: f64,
    pub runs: Vec<RunLayout>,
    /// One entry per gap between runs; `None` when the runs meet with no
    /// room for a landing.
    pub landings: Vec<Option<LandingLayout>>,
    /// Code-check warnings (`ferro.stair.too_steep`).
    pub warnings: Vec<GenIssue>,
}

/// A stair sub-part, as IFC and Revit see it (ADR 0015 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StairPart {
    /// Run `i` (creation order): `IfcStairFlight`.
    Run(usize),
    /// Landing after run `i`: `IfcSlab` `LANDING`.
    Landing(usize),
    /// Stringer of run `i`, left (`false`) or right: `IfcMember` `STRINGER`.
    Stringer(usize, bool),
}

/// The stair type of `e`, or the defaults.
pub fn stair_type(doc: &Document, e: &Element) -> StairType {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::StairType(t)) => t.clone(),
        _ => StairType::default(),
    }
}

/// Elevation of a `WallTop` above a base elevation (mm). A missing top
/// level counts as no height.
pub(crate) fn top_elevation(doc: &Document, base: f64, top: &WallTop) -> f64 {
    match top {
        WallTop::Unconnected { height } => base + height.mm(),
        WallTop::Level { level, offset } => match doc.get(*level).and_then(|l| l.as_level()) {
            Some(l) => l.elevation.mm() + offset.mm(),
            None => base,
        },
    }
}

/// A chain of curves as a plan polyline (arcs faceted, z dropped,
/// repeated points removed).
pub(crate) fn plan_polyline(path: &[Curve]) -> Vec<Point2> {
    let mut out: Vec<Point2> = Vec::new();
    for c in path {
        for p in c.tessellate() {
            let q = Point2::new(p.x, p.y);
            if out
                .last()
                .is_none_or(|l: &Point2| l.distance_to(q) > tol::VERTEX_TOL)
            {
                out.push(q);
            }
        }
    }
    out
}

/// A polyline offset to its left by `d` (negative = right), with mitred
/// corners. Same vertex count as the input.
pub(crate) fn offset_polyline(pts: &[Point2], d: f64, closed: bool) -> Vec<Point2> {
    let n = pts.len();
    let normal = |a: Point2, b: Point2| {
        let v = b - a;
        let l = v.length();
        if l > 0.0 {
            Vec2::new(-v.y / l, v.x / l)
        } else {
            Vec2::ZERO
        }
    };
    (0..n)
        .map(|i| {
            let prev = if i > 0 {
                Some(normal(pts[i - 1], pts[i]))
            } else if closed && n > 2 {
                Some(normal(pts[n - 1], pts[0]))
            } else {
                None
            };
            let next = if i + 1 < n {
                Some(normal(pts[i], pts[i + 1]))
            } else if closed && n > 2 {
                Some(normal(pts[n - 1], pts[0]))
            } else {
                None
            };
            let m = match (prev, next) {
                (Some(a), Some(b)) => {
                    let c = 1.0 + a.dot(b);
                    if c < 1e-6 {
                        a
                    } else {
                        (a + b) * (1.0 / c)
                    }
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => Vec2::ZERO,
            };
            pts[i] + m * d
        })
        .collect()
}

/// Points and faces of a vertical prism over a plan polygon (any
/// orientation), from `z0` to `z1`, appended to `out`.
pub(crate) fn push_prism(out: &mut Shells, poly: &[Point2], z0: f64, z1: f64) {
    if poly.len() < 3 || z1 - z0 < tol::SHORT_CURVE_TOL {
        return;
    }
    let mut poly = poly.to_vec();
    if crate::geom::predicates::signed_area2(&poly) < 0.0 {
        poly.reverse();
    }
    let n = poly.len();
    let base = out.points.len();
    out.points
        .extend(poly.iter().map(|p| Point3::new(p.x, p.y, z0)));
    out.points
        .extend(poly.iter().map(|p| Point3::new(p.x, p.y, z1)));
    out.faces.push((0..n).rev().map(|i| base + i).collect());
    out.faces.push((0..n).map(|i| base + n + i).collect());
    for i in 0..n {
        let j = (i + 1) % n;
        out.faces
            .push(vec![base + i, base + j, base + n + j, base + n + i]);
    }
}

/// Faces of several closed shells, built into one body at the end.
#[derive(Debug, Default)]
pub(crate) struct Shells {
    pub points: Vec<Point3>,
    pub faces: Vec<Vec<usize>>,
}

impl Shells {
    /// Append every face of `b` (outer loops; the bodies built here have
    /// no holes).
    pub fn push_body(&mut self, b: &Body) {
        let mut index: std::collections::HashMap<crate::topo::VertexId, usize> = Default::default();
        for f in b.face_ids() {
            let Ok(face) = b.face(f) else { continue };
            let mut loop_ix = Vec::new();
            for v in b.loop_vertices(face.outer) {
                let Some(p) = b.point(v) else { continue };
                let i = *index.entry(v).or_insert_with(|| {
                    self.points.push(p);
                    self.points.len() - 1
                });
                loop_ix.push(i);
            }
            self.faces.push(loop_ix);
        }
    }

    /// One body holding every shell; an empty body when there is none.
    pub fn build(self) -> Result<Body, crate::topo::TopoError> {
        if self.faces.is_empty() {
            return Ok(Body::default());
        }
        Ok(Body::from_polygons(&self.points, &self.faces)?.0)
    }
}

/// Spread `total` items over weights by largest remainder (ties to the
/// lower index).
fn distribute(total: u32, weights: &[f64]) -> Vec<u32> {
    let sum: f64 = weights.iter().sum();
    if weights.is_empty() {
        return Vec::new();
    }
    if sum <= 0.0 {
        let mut v = vec![0; weights.len()];
        v[0] = total;
        return v;
    }
    let exact: Vec<f64> = weights.iter().map(|w| f64::from(total) * w / sum).collect();
    let mut out: Vec<u32> = exact.iter().map(|x| x.floor() as u32).collect();
    let mut left = total.saturating_sub(out.iter().sum());
    let mut order: Vec<usize> = (0..weights.len()).collect();
    order.sort_by(|a, b| {
        let ra = exact[*a] - exact[*a].floor();
        let rb = exact[*b] - exact[*b].floor();
        rb.total_cmp(&ra).then(a.cmp(b))
    });
    for i in order {
        if left == 0 {
            break;
        }
        out[i] += 1;
        left -= 1;
    }
    out
}

/// Convex hull of plan points (counter-clockwise, collinear points dropped).
pub(crate) fn convex_hull(pts: &[Point2]) -> Vec<Point2> {
    let mut p: Vec<Point2> = pts.to_vec();
    p.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    p.dedup_by(|a, b| a.distance_to(*b) < tol::SHORT_CURVE_TOL);
    if p.len() < 3 {
        return p;
    }
    let cross = |o: Point2, a: Point2, b: Point2| (a - o).perp_dot(b - o);
    let mut lower: Vec<Point2> = Vec::new();
    for q in &p {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *q) <= 1e-9
        {
            lower.pop();
        }
        lower.push(*q);
    }
    let mut upper: Vec<Point2> = Vec::new();
    for q in p.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *q) <= 1e-9
        {
            upper.pop();
        }
        upper.push(*q);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// `true` when the interiors of two plan polygons overlap by more than
/// `VERTEX_TOL` (touching edges do not count).
pub(crate) fn polygons_overlap(a: &[Point2], b: &[Point2]) -> bool {
    use crate::geom::predicates::point_in_polygon;
    let dist_to_boundary = |p: Point2, poly: &[Point2]| {
        (0..poly.len())
            .map(|i| {
                let (s, e) = (poly[i], poly[(i + 1) % poly.len()]);
                let d = e - s;
                let l2 = d.dot(d);
                let t = if l2 > 0.0 {
                    ((p - s).dot(d) / l2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                p.distance_to(s + d * t)
            })
            .fold(f64::INFINITY, f64::min)
    };
    let strictly_inside = |p: Point2, poly: &[Point2]| {
        point_in_polygon(p, poly) && dist_to_boundary(p, poly) > tol::VERTEX_TOL
    };
    let samples = |poly: &[Point2]| -> Vec<Point2> {
        let n = poly.len();
        let mut v: Vec<Point2> = poly.to_vec();
        v.extend((0..n).map(|i| poly[i] + (poly[(i + 1) % n] - poly[i]) * 0.5));
        if let Some(c) = centroid(poly) {
            v.push(c);
        }
        v
    };
    if samples(a).iter().any(|p| strictly_inside(*p, b))
        || samples(b).iter().any(|p| strictly_inside(*p, a))
    {
        return true;
    }
    // Proper crossings of two edges.
    let (na, nb) = (a.len(), b.len());
    (0..na).any(|i| {
        (0..nb).any(|j| {
            let (p, q) = (a[i], a[(i + 1) % na]);
            let (r, s) = (b[j], b[(j + 1) % nb]);
            let side = |o: Point2, x: Point2, y: Point2| {
                let d = x - o;
                let l = d.length().max(1e-12);
                d.perp_dot(y - o) / l
            };
            let (d1, d2) = (side(p, q, r), side(p, q, s));
            let (d3, d4) = (side(r, s, p), side(r, s, q));
            d1 * d2 < 0.0
                && d3 * d4 < 0.0
                && d1.abs().min(d2.abs()) > tol::VERTEX_TOL
                && d3.abs().min(d4.abs()) > tol::VERTEX_TOL
        })
    })
}

/// Area centroid of a simple polygon; `None` without area.
pub(crate) fn centroid(poly: &[Point2]) -> Option<Point2> {
    let n = poly.len();
    let (mut a, mut cx, mut cy) = (0.0, 0.0, 0.0);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let c = p.x * q.y - q.x * p.y;
        a += c;
        cx += (p.x + q.x) * c;
        cy += (p.y + q.y) * c;
    }
    if a.abs() < 1e-12 {
        return None;
    }
    Some(Point2::new(cx / (3.0 * a), cy / (3.0 * a)))
}

/// Regenerate the layout of a stair: elevations, riser spread, run edges
/// and landings, with code-check warnings. Fails with
/// `ferro.stair.invalid_run`, `ferro.stair.no_height`,
/// `ferro.stair.too_few_risers` or `ferro.stair.run_overlap`.
pub fn stair_layout(doc: &Document, e: &Element, s: &Stair) -> Result<StairLayout, GenIssue> {
    let id = e.id;
    let ty = stair_type(doc, e);
    if s.runs.is_empty() {
        return Err(GenIssue::error(
            "ferro.stair.invalid_run",
            "a stair needs at least one run",
            id,
        ));
    }
    let z0 = level_elevation(doc, e.level_id) + s.base_offset.mm();
    let z1 = top_elevation(doc, z0, &s.top);
    if z1 - z0 < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.stair.no_height",
            "the stair's top is not above its base",
            id,
        ));
    }
    let mut paths = Vec::with_capacity(s.runs.len());
    for (i, r) in s.runs.iter().enumerate() {
        let centre = plan_polyline(&r.path);
        let length: f64 = centre.windows(2).map(|w| w[0].distance_to(w[1])).sum();
        if centre.len() < 2 || length < tol::SHORT_CURVE_TOL {
            return Err(GenIssue::error(
                "ferro.stair.invalid_run",
                format!("run {} is shorter than 0.5 mm", i + 1),
                id,
            ));
        }
        if !r.width.mm().is_finite() || r.width.mm() < tol::SHORT_CURVE_TOL {
            return Err(GenIssue::error(
                "ferro.stair.invalid_run",
                format!("run {} must be at least 0.5 mm wide", i + 1),
                id,
            ));
        }
        paths.push((centre, length));
    }
    let k = s.runs.len() as u32;
    let riser_count = match s.riser_count {
        Some(n) => n,
        None => {
            let n = ((z1 - z0) / ty.max_riser.mm().max(tol::SHORT_CURVE_TOL) - 1e-9).ceil();
            n.clamp(1.0, 10_000.0) as u32
        }
    };
    if riser_count < k {
        return Err(GenIssue::error(
            "ferro.stair.too_few_risers",
            format!("{riser_count} risers cannot climb {k} runs (one riser per run at least)"),
            id,
        ));
    }
    let h = (z1 - z0) / f64::from(riser_count);
    let lengths: Vec<f64> = paths.iter().map(|p| p.1).collect();
    let treads = distribute(riser_count - k, &lengths);
    let mut runs = Vec::with_capacity(s.runs.len());
    let mut z = z0;
    for ((r, (centre, length)), t) in s.runs.iter().zip(paths).zip(treads) {
        let w = r.width.mm();
        let (l, rt) = match r.location_line {
            RunLocationLine::Center => (w * 0.5, -w * 0.5),
            RunLocationLine::Left => (0.0, -w),
            RunLocationLine::Right => (w, 0.0),
        };
        let risers = t + 1;
        let z_top = z + h * f64::from(risers);
        runs.push(RunLayout {
            left: offset_polyline(&centre, l, false),
            right: offset_polyline(&centre, rt, false),
            centre,
            length,
            risers,
            tread: if t > 0 { length / f64::from(t) } else { 0.0 },
            z_base: z,
            z_top,
        });
        z = z_top;
    }
    let mut warnings = Vec::new();
    if h > ty.max_riser.mm() + tol::VERTEX_TOL {
        warnings.push(GenIssue::warning(
            "ferro.stair.too_steep",
            format!(
                "risers of {h:.1} mm are higher than the type's maximum of {:.1} mm",
                ty.max_riser.mm()
            ),
            id,
        ));
    }
    if let Some((i, r)) = runs
        .iter()
        .enumerate()
        .find(|(_, r)| r.risers > 1 && r.tread + tol::VERTEX_TOL < ty.min_tread.mm())
    {
        warnings.push(GenIssue::warning(
            "ferro.stair.too_steep",
            format!(
                "treads of run {} are {:.1} mm deep, less than the type's minimum of {:.1} mm",
                i + 1,
                r.tread,
                ty.min_tread.mm()
            ),
            id,
        ));
    }
    for i in 0..runs.len() {
        for j in i + 1..runs.len() {
            let (a, b) = (&runs[i], &runs[j]);
            let clearance = a.z_base.max(b.z_base) - a.z_top.min(b.z_top);
            if clearance < MIN_HEADROOM && polygons_overlap(&a.footprint(), &b.footprint()) {
                return Err(GenIssue::error(
                    "ferro.stair.run_overlap",
                    format!("runs {} and {} overlap", i + 1, j + 1),
                    id,
                ));
            }
        }
    }
    let mut landings = Vec::with_capacity(runs.len().saturating_sub(1));
    for i in 0..runs.len().saturating_sub(1) {
        let z = runs[i].z_top;
        let outline = match s.landings.get(i) {
            Some(StairLanding::Outline { outline }) => {
                if outline.len() < 3 {
                    return Err(GenIssue::error(
                        "ferro.stair.invalid_run",
                        format!("the outline of landing {} needs 3 points", i + 1),
                        id,
                    ));
                }
                Some(outline.clone())
            }
            _ => auto_landing(&runs[i], &runs[i + 1], s.runs[i + 1].width.mm()),
        };
        landings.push(outline.map(|mut o| {
            if crate::geom::predicates::signed_area2(&o) < 0.0 {
                o.reverse();
            }
            LandingLayout { outline: o, z }
        }));
    }
    Ok(StairLayout {
        z0,
        z1,
        riser_count,
        riser_height: h,
        runs,
        landings,
        warnings,
    })
}

/// Automatic landing between the end of run `a` and the start of run `b`:
/// the gap between them when `b` continues straight ahead, else the hull of
/// both edges pushed across the turn by the other run's width.
fn auto_landing(a: &RunLayout, b: &RunLayout, b_width: f64) -> Option<Vec<Point2>> {
    let unit = |v: Vec2| {
        let l = v.length();
        (l > 0.0).then(|| v * (1.0 / l))
    };
    let na = a.centre.len();
    let da = unit(a.centre[na - 1] - a.centre[na - 2])?;
    let db = unit(b.centre[1] - b.centre[0])?;
    let (ar, al) = (a.right[na - 1], a.left[na - 1]);
    let (br, bl) = (b.right[0], b.left[0]);
    let gap = (b.centre[0] - a.centre[na - 1]).dot(da);
    let a_width = al.distance_to(ar);
    let pts = if da.dot(db) > 1.0 - 1e-6 {
        if gap < tol::SHORT_CURVE_TOL {
            return None;
        }
        vec![ar, al, br, bl]
    } else {
        vec![
            ar,
            al,
            ar + da * b_width,
            al + da * b_width,
            br,
            bl,
            br + db * -a_width,
            bl + db * -a_width,
        ]
    };
    let hull = convex_hull(&pts);
    let area = crate::geom::predicates::signed_area2(&hull) * 0.5;
    (hull.len() >= 3 && area > tol::SHORT_CURVE_TOL * tol::SHORT_CURVE_TOL).then_some(hull)
}

/// Bodies of the stair's sub-parts, in creation order (runs, then each
/// landing after its run, then stringers).
pub fn stair_parts(doc: &Document, e: &Element, lay: &StairLayout) -> Vec<(StairPart, Body)> {
    let ty = stair_type(doc, e);
    let mut out = Vec::new();
    for (i, r) in lay.runs.iter().enumerate() {
        if let Some(b) = run_body(r, ty.run_thickness.mm()) {
            out.push((StairPart::Run(i), b));
        }
        if let Some(Some(l)) = lay.landings.get(i) {
            let mut sh = Shells::default();
            let inset = offset_polyline(&l.outline, SHELL_GAP, true);
            push_prism(&mut sh, &inset, l.z - ty.landing_thickness.mm(), l.z);
            if let Ok(b) = sh.build() {
                if b.face_count() > 0 {
                    out.push((StairPart::Landing(i), b));
                }
            }
        }
    }
    if let Some(st) = &ty.stringer {
        for (i, r) in lay.runs.iter().enumerate() {
            if r.centre.len() != 2 || r.risers < 2 {
                continue;
            }
            for (right, line) in [(false, &r.left), (true, &r.right)] {
                let (w, d) = (st.width.mm(), st.depth.mm());
                let g = SHELL_GAP;
                let xs = if right { (g, g + w) } else { (-w - g, -g) };
                let prof = [
                    Point2::new(xs.0, -d),
                    Point2::new(xs.1, -d),
                    Point2::new(xs.1, 0.0),
                    Point2::new(xs.0, 0.0),
                ];
                let rail = [
                    Point3::new(line[0].x, line[0].y, r.nosing_z(0.0)),
                    Point3::new(line[1].x, line[1].y, r.nosing_z(r.length)),
                ];
                if let Ok(b) = sweep_along_rail(&prof, &rail, false) {
                    out.push((StairPart::Stringer(i, right), b));
                }
            }
        }
    }
    out
}

/// Body of one run: a sawtooth section swept across a straight run, else
/// one block per tread. `None` for a run of one riser (no tread).
fn run_body(r: &RunLayout, waist: f64) -> Option<Body> {
    let t = r.risers.checked_sub(1).filter(|t| *t > 0)?;
    let h = (r.z_top - r.z_base) / f64::from(r.risers);
    let d = r.tread;
    if r.centre.len() == 2 {
        let mut prof = vec![Point2::new(0.0, 0.0)];
        for j in 1..=t {
            prof.push(Point2::new(-(f64::from(j - 1) * d), f64::from(j) * h));
            prof.push(Point2::new(-(f64::from(j) * d), f64::from(j) * h));
        }
        let wv = waist.max(0.0) * (1.0 + (h / d).powi(2)).sqrt();
        let top = f64::from(t) * h;
        if top - wv > tol::SHORT_CURVE_TOL && wv > tol::SHORT_CURVE_TOL {
            prof.push(Point2::new(-r.length, top - wv));
            prof.push(Point2::new(-(wv * d / h), 0.0));
        } else {
            prof.push(Point2::new(-r.length, 0.0));
        }
        let rail = [
            Point3::new(r.left[0].x, r.left[0].y, r.z_base),
            Point3::new(r.right[0].x, r.right[0].y, r.z_base),
        ];
        return sweep_along_rail(&prof, &rail, false).ok();
    }
    let mut sh = Shells::default();
    for j in 0..t {
        let (s0, s1) = (f64::from(j) * d, f64::from(j + 1) * d - SHELL_GAP);
        let mut poly = Vec::new();
        let mut acc = 0.0;
        let mut inner: Vec<usize> = Vec::new();
        for k in 1..r.centre.len() - 1 {
            acc += r.centre[k - 1].distance_to(r.centre[k]);
            if acc > s0 + 2.0 * tol::SHORT_CURVE_TOL && acc < s1 - 2.0 * tol::SHORT_CURVE_TOL {
                inner.push(k);
            }
        }
        poly.push(r.at(&r.right, s0));
        poly.extend(inner.iter().map(|k| r.right[*k]));
        poly.push(r.at(&r.right, s1));
        poly.push(r.at(&r.left, s1));
        poly.extend(inner.iter().rev().map(|k| r.left[*k]));
        poly.push(r.at(&r.left, s0));
        let z_top = r.z_base + f64::from(j + 1) * h;
        push_prism(&mut sh, &poly, (z_top - h - waist).max(r.z_base), z_top);
    }
    sh.build().ok().filter(|b| b.face_count() > 0)
}

/// Regenerate a stair: its layout and its body (every sub-part in one
/// body), plus the code-check warnings.
pub fn stair_body(
    doc: &Document,
    e: &Element,
    s: &Stair,
) -> Result<(Body, Vec<GenIssue>), GenIssue> {
    let lay = stair_layout(doc, e, s)?;
    let mut sh = Shells::default();
    for (_, b) in stair_parts(doc, e, &lay) {
        sh.push_body(&b);
    }
    let body = sh
        .build()
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))?;
    Ok((body, lay.warnings))
}

/// `true` when a stair's or room's top is attached to level `level`.
pub(crate) fn top_refers_to(body: &ElementBody, level: ElementId) -> bool {
    let top = match body {
        ElementBody::Stair(s) => &s.top,
        ElementBody::Room(r) => &r.upper_limit,
        _ => return false,
    };
    matches!(top, WallTop::Level { level: l, .. } if *l == level)
}

/// Keep a stair, room or free railing where it is when level `level`
/// (at elevation `z`) is deleted: a base on it becomes an offset from 0,
/// a top attached to it a height, a railing path on it absolute.
pub(crate) fn keep_in_place(doc: &Document, e: &mut Element, level: ElementId, z: f64) {
    let on_level = e.level_id == Some(level);
    let base_z = if on_level {
        z
    } else {
        level_elevation(doc, e.level_id)
    };
    let fix = |base_offset: &mut Length, top: &mut WallTop| {
        let base = base_z + base_offset.mm();
        let top_z = match top {
            WallTop::Level { level: l, offset } if *l == level => Some(z + offset.mm()),
            _ => None,
        };
        if let Some(t) = top_z {
            *top = WallTop::Unconnected {
                height: Length::from_mm(t - base),
            };
        }
        if on_level {
            *base_offset = Length::from_mm(base);
        }
    };
    match &mut e.body {
        ElementBody::Stair(s) => fix(&mut s.base_offset, &mut s.top),
        ElementBody::Room(r) => fix(&mut r.base_offset, &mut r.upper_limit),
        ElementBody::Railing(r) if on_level && e.host_id.is_none() => {
            let t = crate::math::Transform::translation(crate::math::Vec3::new(0.0, 0.0, z));
            if let Ok(p) = r
                .rail
                .iter()
                .map(|c| c.transformed(&t))
                .collect::<Result<Vec<_>, _>>()
            {
                r.rail = p;
            }
        }
        _ => {}
    }
}

/// Regenerate every stair of `doc` into `bodies`, reporting problems.
pub(crate) fn generate_stairs(
    doc: &Document,
    bodies: &mut BTreeMap<ElementId, Body>,
    issues: &mut Vec<GenIssue>,
) {
    for e in doc.elements() {
        let ElementBody::Stair(s) = &e.body else {
            continue;
        };
        match stair_body(doc, e, s) {
            Ok((b, w)) => {
                bodies.insert(e.id, b);
                issues.extend(w);
            }
            Err(i) => {
                // A top level that was deleted leaves the stair without
                // height: a warning, so the level delete still commits.
                let lost_top =
                    matches!(&s.top, WallTop::Level { level, .. } if doc.get(*level).is_none());
                if lost_top {
                    issues.push(GenIssue::warning(i.code, i.message, e.id));
                    bodies.insert(e.id, Body::default());
                } else {
                    issues.push(i);
                }
            }
        }
    }
}

/// Plan points that place a stair (every run path point and landing
/// outline point), for pin checks.
pub(crate) fn stair_points(s: &Stair) -> Vec<Point3> {
    let mut v: Vec<Point3> = s
        .runs
        .iter()
        .flat_map(|r| {
            r.path
                .iter()
                .flat_map(|c| [c.start(), c.point_at(0.5), c.end()])
        })
        .map(|p| Point3::new(p.x, p.y, 0.0))
        .collect();
    for l in &s.landings {
        if let StairLanding::Outline { outline } = l {
            v.extend(outline.iter().map(|p| Point3::new(p.x, p.y, 0.0)));
        }
    }
    v
}

/// Computed parameters of stairs, railings and rooms: stair height and
/// volume; railing length (along the path) and height; room area (plan,
/// mm²), volume (mm³) and height. Zero area and volume for a room that is
/// not enclosed.
pub(crate) fn circulation_params(
    doc: &Document,
    e: &Element,
) -> Vec<(&'static str, super::ParamValue)> {
    use super::{keys, ParamValue};
    let len = Length::from_mm;
    let volume = |b: &Body| if b.is_closed() { b.volume() } else { 0.0 };
    match &e.body {
        ElementBody::Stair(s) => {
            let z0 = level_elevation(doc, e.level_id) + s.base_offset.mm();
            let z1 = top_elevation(doc, z0, &s.top);
            vec![
                (keys::HEIGHT, ParamValue::Length(len(z1 - z0))),
                (keys::VOLUME, ParamValue::Volume(volume(&s.geometry))),
            ]
        }
        ElementBody::Railing(r) => {
            let path = super::railing::railing_rail(doc, e, r)
                .map(|(p, closed)| {
                    let mut l: f64 = p.windows(2).map(|w| w[0].distance_to(w[1])).sum();
                    if closed && p.len() > 2 {
                        l += p[p.len() - 1].distance_to(p[0]);
                    }
                    l
                })
                .unwrap_or(0.0);
            vec![
                (keys::LENGTH, ParamValue::Length(len(path))),
                (
                    keys::HEIGHT,
                    ParamValue::Length(super::railing::railing_type(doc, e).height),
                ),
            ]
        }
        ElementBody::Room(r) => {
            let b = &r.geometry;
            let floor: f64 = b
                .face_ids()
                .filter(|f| {
                    b.face_normal(*f)
                        .is_ok_and(|n| n.as_vec().z < -1.0 + tol::ANGLE_TOL)
                })
                .filter_map(|f| b.face_area(f).ok())
                .sum();
            let height = b
                .bounding_box()
                .map(|bb| bb.max.z - bb.min.z)
                .unwrap_or(0.0);
            vec![
                (keys::AREA, ParamValue::Area(floor)),
                (keys::VOLUME, ParamValue::Volume(volume(b))),
                (keys::HEIGHT, ParamValue::Length(len(height))),
            ]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distribute_spreads_by_largest_remainder() {
        assert_eq!(distribute(10, &[1.0, 1.0]), vec![5, 5]);
        assert_eq!(distribute(5, &[1.0, 1.0]), vec![3, 2]);
        assert_eq!(distribute(7, &[3.0, 1.0]), vec![5, 2]);
        assert_eq!(distribute(0, &[3.0, 1.0]), vec![0, 0]);
        assert_eq!(distribute(3, &[0.0, 0.0]), vec![3, 0]);
        assert!(distribute(3, &[]).is_empty());
    }

    #[test]
    fn hull_and_overlap() {
        let sq = |x: f64, y: f64, s: f64| {
            vec![
                Point2::new(x, y),
                Point2::new(x + s, y),
                Point2::new(x + s, y + s),
                Point2::new(x, y + s),
            ]
        };
        let mut pts = sq(0.0, 0.0, 10.0);
        pts.push(Point2::new(5.0, 5.0));
        assert_eq!(convex_hull(&pts).len(), 4);
        assert!(polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(5.0, 5.0, 10.0)));
        assert!(
            !polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(10.0, 0.0, 10.0)),
            "touching"
        );
        assert!(
            polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(0.0, 0.0, 10.0)),
            "same"
        );
        assert!(
            polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(2.0, 2.0, 2.0)),
            "inside"
        );
        assert!(!polygons_overlap(
            &sq(0.0, 0.0, 10.0),
            &sq(10.005, 0.0, 10.0)
        ));
        assert!(
            !polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(9.995, 0.0, 10.0)),
            "within tolerance"
        );
        assert!(polygons_overlap(&sq(0.0, 0.0, 10.0), &sq(9.98, 0.0, 10.0)));
    }

    #[test]
    fn offsets_mitre_corners() {
        let l = [
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Point2::new(10.0, 10.0),
        ];
        let o = offset_polyline(&l, 1.0, false);
        assert!(o[0].distance_to(Point2::new(0.0, 1.0)) < 1e-9);
        assert!(o[1].distance_to(Point2::new(9.0, 1.0)) < 1e-9);
        assert!(o[2].distance_to(Point2::new(9.0, 10.0)) < 1e-9);
    }
}

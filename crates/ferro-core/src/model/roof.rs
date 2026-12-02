//! Roofs (ADR 0015 §5): a roof by footprint (a plan outline whose
//! edges may define a slope, as Revit `FootPrintRoof`) or by extrusion (an
//! open profile in a vertical plane swept between two depths, as Revit
//! `ExtrusionRoof`), and the roof type holding its layers. Geometry is
//! regenerated from these inputs. Lengths in mm, angles in radians.

use super::bim::CompoundStructure;
use super::generate::{level_elevation, GenIssue};
use super::slab::{self, clip_convex, envelope_solid, HeightPlane, SolidFaces, MAX_SLOPE};
use super::{Document, Element, ElementBody, ElementId};
use crate::geom::predicates::{polygon_is_simple, signed_area2};
use crate::math::{tol, Angle, Length, Point2, Point3, Vec2};
use crate::topo::Body;
use serde::{Deserialize, Serialize};

/// Default roof thickness when a roof has no type (mm).
pub const DEFAULT_ROOF_THICKNESS: f64 = 300.0;

/// A roof type (system family type, D-70): layers from top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoofType {
    pub structure: CompoundStructure,
}

/// One edge of a roof footprint (Revit `DefinesSlope`, `SlopeAngle`,
/// `Overhang`). A slope-defining edge carries a roof plane rising at
/// `slope` (radians) into the footprint; other edges end in a gable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RoofEdge {
    pub defines_slope: bool,
    #[serde(default)]
    pub slope: Angle,
    /// How far the roof reaches past the edge, outwards (mm, not negative).
    #[serde(default)]
    pub overhang: Length,
}

/// How a roof's shape is given.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RoofShape {
    /// A plan outline (`points`, not repeated at the end) with one
    /// [`RoofEdge`] per edge (edge `i` runs from point `i` to the next).
    /// The underside of each sloped plane passes through its edge at the
    /// roof base; `cut_off` cuts the roof flat at that height above the
    /// base.
    Footprint {
        points: Vec<Point2>,
        edges: Vec<RoofEdge>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cut_off: Option<Length>,
    },
    /// The top of the roof as an open chain of points in one vertical
    /// plane (plan x, y and z above the roof base), swept from `start` to
    /// `end` (mm) along the horizontal normal on the right of the chain's
    /// first → last direction. The roof hangs below the chain by the type
    /// thickness.
    Extrusion {
        profile: Vec<Point3>,
        start: Length,
        end: Length,
    },
}

/// A roof instance. Base level = `Element::level_id`; type =
/// `Element::type_id`. The roof base is level elevation + `base_offset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Roof {
    pub shape: RoofShape,
    #[serde(default)]
    pub base_offset: Length,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

/// Compound structure of a roof from its type (default single 300 mm layer).
pub fn roof_structure(doc: &Document, e: &Element) -> CompoundStructure {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::RoofType(t)) => t.structure.clone(),
        _ => CompoundStructure::single(Length::from_mm(DEFAULT_ROOF_THICKNESS)),
    }
}

/// A footprint checked and turned counter-clockwise, with its edges.
struct Footprint {
    points: Vec<Point2>,
    edges: Vec<RoofEdge>,
}

fn check_footprint(e: &Element, pts: &[Point2], edges: &[RoofEdge]) -> Result<Footprint, GenIssue> {
    let fail = |code, msg: &str| Err(GenIssue::error(code, msg, e.id));
    let n = pts.len();
    if n < 3 || edges.len() != n {
        return fail(
            "ferro.roof.open_footprint",
            "a roof footprint needs at least 3 points and one edge setting per edge",
        );
    }
    if pts.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return fail("ferro.geom.degenerate", "footprint points must be finite");
    }
    if (0..n).any(|i| pts[i].distance_to(pts[(i + 1) % n]) < tol::SHORT_CURVE_TOL) {
        return fail("ferro.geom.short_curve", "a footprint edge is too short");
    }
    if signed_area2(pts).abs() * 0.5 < tol::SHORT_CURVE_TOL * tol::SHORT_CURVE_TOL {
        return fail(
            "ferro.roof.open_footprint",
            "the roof footprint has no area",
        );
    }
    if !polygon_is_simple(pts) {
        return fail(
            "ferro.roof.self_intersecting",
            "the roof footprint crosses itself",
        );
    }
    let (mut points, mut edges) = (pts.to_vec(), edges.to_vec());
    if signed_area2(&points) < 0.0 {
        // Edge i (p_i → p_i+1) becomes edge n - 2 - i of the reversed loop.
        points.reverse();
        let old = edges.clone();
        for (k, e) in edges.iter_mut().enumerate() {
            *e = old[(2 * n - 2 - k) % n];
        }
    }
    // A vertex within VERTEX_TOL of the line through its neighbours, between
    // two edges with the same settings, is dropped: the edges are one.
    let mut i = 0;
    while points.len() > 3 && i < points.len() {
        let m = points.len();
        let (a, b, c) = (points[(i + m - 1) % m], points[i], points[(i + 1) % m]);
        let ac = c - a;
        let off = ac.perp_dot(b - a).abs() / ac.length().max(tol::SHORT_CURVE_TOL);
        let (e0, e1) = (edges[(i + m - 1) % m], edges[i]);
        let same = e0.defines_slope == e1.defines_slope
            && (!e0.defines_slope || tol::eq_angle(e0.slope.rad(), e1.slope.rad()))
            && tol::eq_len(e0.overhang.mm(), e1.overhang.mm());
        if off <= tol::VERTEX_TOL && same && (b - a).dot(c - b) > 0.0 {
            points.remove(i);
            edges.remove(i);
        } else {
            i += 1;
        }
    }
    let n = points.len();
    for i in 0..n {
        // A vertex more than VERTEX_TOL left of the line through its
        // neighbours is a reflex corner.
        let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let ac = c - a;
        let left = ac.perp_dot(b - a) / ac.length().max(tol::SHORT_CURVE_TOL);
        if left > tol::VERTEX_TOL {
            return fail(
                "ferro.roof.concave_footprint",
                "roofs by footprint must be convex for now; split the roof into convex parts",
            );
        }
    }
    for edge in &edges {
        let s = edge.slope.rad();
        if edge.defines_slope && !(s.is_finite() && s > tol::ANGLE_TOL && s <= MAX_SLOPE) {
            return fail(
                "ferro.roof.no_slope",
                "a slope-defining edge needs a slope between 0° and 89°",
            );
        }
        let o = edge.overhang.mm();
        if !o.is_finite() || o < 0.0 {
            return fail("ferro.geom.degenerate", "overhang cannot be negative");
        }
    }
    Ok(Footprint { points, edges })
}

/// Inward unit normal of edge `i` of a counter-clockwise loop.
fn inward(points: &[Point2], i: usize) -> Vec2 {
    let n = points.len();
    slab::inward_normal(points[i], points[(i + 1) % n], 1.0).unwrap_or(Vec2::new(0.0, 0.0))
}

/// The footprint grown outwards by each edge's overhang.
fn with_overhangs(f: &Footprint) -> Vec<Point2> {
    let n = f.points.len();
    let line = |i: usize| {
        let m = inward(&f.points, i);
        let o = f.edges[i].overhang.mm();
        (f.points[i] + m * -o, f.points[(i + 1) % n] - f.points[i])
    };
    (0..n)
        .map(|i| {
            let (p0, d0) = line((i + n - 1) % n);
            let (p1, d1) = line(i);
            let den = d0.perp_dot(d1);
            if den.abs() <= tol::ANGLE_TOL * d0.length() * d1.length() {
                // Collinear edges: move the shared point by the larger overhang.
                let o = f.edges[i]
                    .overhang
                    .mm()
                    .max(f.edges[(i + n - 1) % n].overhang.mm());
                f.points[i] + inward(&f.points, i) * -o
            } else {
                p0 + d0 * ((p1 - p0).perp_dot(d1) / den)
            }
        })
        .collect()
}

/// Underside and top planes of a footprint roof, paired by index.
fn footprint_planes(
    f: &Footprint,
    base: f64,
    t: f64,
    cut_off: Option<f64>,
) -> Vec<(HeightPlane, HeightPlane)> {
    let mut out: Vec<(HeightPlane, HeightPlane)> = f
        .edges
        .iter()
        .enumerate()
        .filter(|(_, e)| e.defines_slope)
        .map(|(i, e)| {
            let under =
                HeightPlane::rising_from(f.points[i], base, e.slope.rad(), inward(&f.points, i));
            (under, under.shifted(under.vertical_thickness(t)))
        })
        .collect();
    let flat = match cut_off {
        Some(h) => Some(base + h),
        None if out.is_empty() => Some(base),
        None => None,
    };
    if let Some(z) = flat {
        out.push((HeightPlane::flat(z), HeightPlane::flat(z + t)));
    }
    out
}

/// Thickness of a roof from its type; fails with `ferro.roof.thin`.
fn thickness(doc: &Document, e: &Element) -> Result<f64, GenIssue> {
    let t = roof_structure(doc, e).thickness();
    if t < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.roof.thin",
            "roof type has no thickness",
            e.id,
        ));
    }
    Ok(t)
}

fn checked_cut_off(e: &Element, cut_off: Option<Length>) -> Result<Option<f64>, GenIssue> {
    match cut_off.map(|c| c.mm()) {
        Some(c) if !c.is_finite() || c < tol::SHORT_CURVE_TOL => Err(GenIssue::error(
            "ferro.geom.degenerate",
            "cut_off must be above the roof base",
            e.id,
        )),
        c => Ok(c),
    }
}

/// An extrusion profile in its vertical plane: plan origin, unit plan
/// direction, and each point as (distance along the direction, height).
struct PlaneProfile {
    origin: Point2,
    dir: Vec2,
    pts: Vec<(f64, f64)>,
}

fn check_profile(
    e: &Element,
    profile: &[Point3],
    start: f64,
    end: f64,
) -> Result<PlaneProfile, GenIssue> {
    let fail = |code, msg: &str| Err(GenIssue::error(code, msg, e.id));
    if profile.len() < 2
        || profile
            .iter()
            .any(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()))
    {
        return fail(
            "ferro.geom.degenerate",
            "an extrusion profile needs at least 2 finite points",
        );
    }
    if !(start.is_finite() && end.is_finite()) || (end - start).abs() < tol::SHORT_CURVE_TOL {
        return fail(
            "ferro.roof.zero_depth",
            "extrusion start and end must differ",
        );
    }
    let (first, last) = (profile[0], profile[profile.len() - 1]);
    if profile.len() > 2 && first.distance_to(last) <= tol::VERTEX_TOL {
        return fail(
            "ferro.roof.profile_closed",
            "an extrusion profile must be open",
        );
    }
    let origin = Point2::new(first.x, first.y);
    let d = Point2::new(last.x, last.y) - origin;
    if d.length() < tol::SHORT_CURVE_TOL {
        return fail(
            "ferro.geom.not_planar",
            "an extrusion profile must lie in a vertical plane",
        );
    }
    let dir = d * (1.0 / d.length());
    let normal = Vec2::new(-dir.y, dir.x);
    let mut pts = Vec::with_capacity(profile.len());
    for p in profile {
        let v = Point2::new(p.x, p.y) - origin;
        if v.dot(normal).abs() > tol::VERTEX_TOL {
            return fail(
                "ferro.geom.not_planar",
                "an extrusion profile must lie in a vertical plane",
            );
        }
        pts.push((v.dot(dir), p.z));
    }
    for w in pts.windows(2) {
        let (ds, dz) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        if (ds * ds + dz * dz).sqrt() < tol::SHORT_CURVE_TOL {
            return fail(
                "ferro.geom.short_curve",
                "an extrusion profile segment is too short",
            );
        }
        if ds < tol::VERTEX_TOL {
            return fail(
                "ferro.geom.self_intersecting_profile",
                "an extrusion profile must run one way along its plane",
            );
        }
    }
    Ok(PlaneProfile { origin, dir, pts })
}

/// The chain moved square to each segment, `t` (mm) downwards, mitred.
fn offset_chain(pts: &[(f64, f64)], t: f64) -> Vec<(f64, f64)> {
    let down = |a: (f64, f64), b: (f64, f64)| {
        let (ds, dz) = (b.0 - a.0, b.1 - a.1);
        let l = (ds * ds + dz * dz).sqrt();
        (dz / l, -ds / l)
    };
    let m = pts.len();
    (0..m)
        .map(|k| {
            let n = if k == 0 {
                down(pts[0], pts[1])
            } else if k == m - 1 {
                down(pts[m - 2], pts[m - 1])
            } else {
                let (a, b) = (down(pts[k - 1], pts[k]), down(pts[k], pts[k + 1]));
                let s = t / (1.0 + a.0 * b.0 + a.1 * b.1);
                return (pts[k].0 + (a.0 + b.0) * s, pts[k].1 + (a.1 + b.1) * s);
            };
            (pts[k].0 + n.0 * t, pts[k].1 + n.1 * t)
        })
        .collect()
}

/// Sweep closed (s, z) polygons along the plane normal from `w0` to `w1`.
fn sweep(
    p: &PlaneProfile,
    base: f64,
    polys: &[Vec<(f64, f64)>],
    w0: f64,
    w1: f64,
) -> Result<Body, crate::topo::TopoError> {
    let (w0, w1) = (w0.min(w1), w0.max(w1));
    let normal = Vec2::new(p.dir.y, -p.dir.x);
    let at = |(s, z): (f64, f64), w: f64| {
        let q = p.origin + p.dir * s + normal * w;
        Point3::new(q.x, q.y, base + z)
    };
    let mut faces = SolidFaces::default();
    for poly in polys {
        let mut poly = poly.clone();
        let area: f64 = (0..poly.len())
            .map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        if area < 0.0 {
            poly.reverse();
        }
        // Counter-clockwise in (s, z) faces +normal (s × z = normal).
        faces.face(&poly.iter().rev().map(|q| at(*q, w0)).collect::<Vec<_>>());
        faces.face(&poly.iter().map(|q| at(*q, w1)).collect::<Vec<_>>());
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            faces.face(&[at(a, w0), at(b, w0), at(b, w1), at(a, w1)]);
        }
    }
    faces.build()
}

fn topo(e: &Element, err: crate::topo::TopoError) -> GenIssue {
    GenIssue::error(err.code(), err.to_string(), e.id)
}

/// Build a roof body (ADR 0015 §5). Fails with `ferro.roof.*` codes and
/// `ferro.geom.*` codes for degenerate input.
pub fn roof_body(doc: &Document, e: &Element, r: &Roof) -> Result<Body, GenIssue> {
    let body = roof_solid(doc, e, r)?;
    // D-06: roof planes that meet in a sliver would leave a short edge.
    if body
        .edges()
        .any(|(_, a, b)| a.distance_to(b) < tol::SHORT_CURVE_TOL)
    {
        return Err(GenIssue::error(
            "ferro.geom.short_curve",
            "the roof planes meet in an edge shorter than 0.5 mm; adjust the slopes or the footprint",
            e.id,
        ));
    }
    Ok(body)
}

fn roof_solid(doc: &Document, e: &Element, r: &Roof) -> Result<Body, GenIssue> {
    let t = thickness(doc, e)?;
    let base = level_elevation(doc, e.level_id) + r.base_offset.mm();
    match &r.shape {
        RoofShape::Footprint {
            points,
            edges,
            cut_off,
        } => {
            let cut = checked_cut_off(e, *cut_off)?;
            let f = check_footprint(e, points, edges)?;
            let planes = footprint_planes(&f, base, t, cut);
            let tops: Vec<HeightPlane> = planes.iter().map(|p| p.1).collect();
            let unders: Vec<HeightPlane> = planes.iter().map(|p| p.0).collect();
            envelope_solid(&with_overhangs(&f), &tops, &unders).map_err(|err| topo(e, err))
        }
        RoofShape::Extrusion {
            profile,
            start,
            end,
        } => {
            let p = check_profile(e, profile, start.mm(), end.mm())?;
            let low = offset_chain(&p.pts, t);
            let mut poly = p.pts.clone();
            poly.extend(low.iter().rev());
            let flat: Vec<Point2> = poly.iter().map(|q| Point2::new(q.0, q.1)).collect();
            if !polygon_is_simple(&flat) {
                return Err(GenIssue::error(
                    "ferro.geom.offset_too_large",
                    "the roof thickness folds the extrusion profile over itself",
                    e.id,
                ));
            }
            sweep(&p, base, &[poly], start.mm(), end.mm()).map_err(|err| topo(e, err))
        }
    }
}

/// The roof cut into one closed solid per roof plane, for IFC (`IfcSlab`
/// `ROOF` parts of `IfcRoof`, ADR 0015 §3): per slope-defining edge (or
/// flat part) of a footprint roof, per profile segment of an extrusion
/// roof. Parts meet with vertical (footprint) or mitred (extrusion) joints.
pub fn roof_planes(doc: &Document, e: &Element, r: &Roof) -> Result<Vec<Body>, GenIssue> {
    let t = thickness(doc, e)?;
    let base = level_elevation(doc, e.level_id) + r.base_offset.mm();
    match &r.shape {
        RoofShape::Footprint {
            points,
            edges,
            cut_off,
        } => {
            let cut = checked_cut_off(e, *cut_off)?;
            let f = check_footprint(e, points, edges)?;
            let planes = footprint_planes(&f, base, t, cut);
            let poly = with_overhangs(&f);
            let mut out = Vec::new();
            for (i, (under, top)) in planes.iter().enumerate() {
                let mut region = poly.clone();
                for (j, (_, other)) in planes.iter().enumerate() {
                    if i != j && region.len() >= 3 && !top.same_as(other) {
                        region = clip_convex(&region, |p| top.z(p) - other.z(p));
                    }
                }
                if region.len() >= 3 && signed_area2(&region).abs() > 1e-6 {
                    out.push(slab::prism(&region, &[], *top, *under).map_err(|err| topo(e, err))?);
                }
            }
            Ok(out)
        }
        RoofShape::Extrusion {
            profile,
            start,
            end,
        } => {
            let p = check_profile(e, profile, start.mm(), end.mm())?;
            let low = offset_chain(&p.pts, t);
            (0..p.pts.len() - 1)
                .map(|k| {
                    let quad = vec![p.pts[k], p.pts[k + 1], low[k + 1], low[k]];
                    sweep(&p, base, &[quad], start.mm(), end.mm()).map_err(|err| topo(e, err))
                })
                .collect()
        }
    }
}

/// The underside of a roof as a height over plan points, for elements
/// attached to it (Revit Attach Top, `attach` rows `[wall, roof]`).
#[derive(Debug, Clone, PartialEq)]
pub enum Underside {
    /// The lowest of `planes` over the convex polygon `poly` (with
    /// overhangs).
    Planes {
        poly: Vec<Point2>,
        planes: Vec<HeightPlane>,
    },
    /// An extrusion's lower chain: heights `chain` (distance along `dir`
    /// from `origin`, absolute z) between depths `w0..w1` along the normal.
    Chain {
        origin: Point2,
        dir: Vec2,
        chain: Vec<(f64, f64)>,
        w0: f64,
        w1: f64,
    },
}

impl Underside {
    /// Height of the underside above plan point `p` (mm); `None` outside
    /// the roof (more than `VERTEX_TOL` away).
    pub fn z(&self, p: Point2) -> Option<f64> {
        match self {
            Underside::Planes { poly, planes } => {
                let n = poly.len();
                let inside = crate::geom::predicates::point_in_polygon(p, poly)
                    || (0..n).any(|i| {
                        let (a, b) = (poly[i], poly[(i + 1) % n]);
                        let d = b - a;
                        let t = ((p - a).dot(d) / d.dot(d)).clamp(0.0, 1.0);
                        (a + d * t).distance_to(p) <= tol::VERTEX_TOL
                    });
                inside.then(|| planes.iter().map(|h| h.z(p)).fold(f64::INFINITY, f64::min))
            }
            Underside::Chain {
                origin,
                dir,
                chain,
                w0,
                w1,
            } => {
                let v = p - *origin;
                let (s, w) = (v.dot(*dir), v.dot(Vec2::new(dir.y, -dir.x)));
                let (first, last) = (chain.first()?, chain.last()?);
                if w < w0 - tol::VERTEX_TOL
                    || w > w1 + tol::VERTEX_TOL
                    || s < first.0 - tol::VERTEX_TOL
                    || s > last.0 + tol::VERTEX_TOL
                {
                    return None;
                }
                let s = s.clamp(first.0, last.0);
                chain.windows(2).find_map(|k| {
                    let (a, b) = (k[0], k[1]);
                    (s >= a.0 && s <= b.0).then(|| {
                        let t = if b.0 - a.0 > 0.0 {
                            (s - a.0) / (b.0 - a.0)
                        } else {
                            0.0
                        };
                        a.1 + (b.1 - a.1) * t
                    })
                })
            }
        }
    }

    /// Parameters `t` in (0, 1), ascending, where the underside along the
    /// plan segment `a → b` changes plane.
    pub fn breaks(&self, a: Point2, b: Point2) -> Vec<f64> {
        let d = b - a;
        let len = d.length();
        if len < tol::SHORT_CURVE_TOL {
            return Vec::new();
        }
        let mut ts: Vec<f64> = match self {
            Underside::Planes { planes, .. } => {
                let mut v = Vec::new();
                for (i, p) in planes.iter().enumerate() {
                    for q in &planes[i + 1..] {
                        let (fa, fb) = (p.z(a) - q.z(a), p.z(b) - q.z(b));
                        if (fa < 0.0 && fb > 0.0) || (fa > 0.0 && fb < 0.0) {
                            let t = fa / (fa - fb);
                            let x = a + d * t;
                            let low = planes.iter().map(|h| h.z(x)).fold(f64::INFINITY, f64::min);
                            if (p.z(x) - low).abs() <= 1e-6 {
                                v.push(t);
                            }
                        }
                    }
                }
                v
            }
            Underside::Chain {
                origin, dir, chain, ..
            } => {
                let (sa, sb) = ((a - *origin).dot(*dir), (b - *origin).dot(*dir));
                chain
                    .iter()
                    .filter_map(|(s, _)| {
                        let t = (s - sa) / (sb - sa);
                        (sb - sa).abs().gt(&tol::VERTEX_TOL).then_some(t)
                    })
                    .filter(|t| *t > 0.0 && *t < 1.0)
                    .collect()
            }
        };
        ts.sort_by(f64::total_cmp);
        let min_dt = tol::SHORT_CURVE_TOL / len;
        let mut out: Vec<f64> = Vec::with_capacity(ts.len());
        for t in ts {
            if t > min_dt && t < 1.0 - min_dt && out.last().is_none_or(|l| t - l > min_dt) {
                out.push(t);
            }
        }
        out
    }
}

/// The underside of roof `e` (its regenerated inputs); `None` when the
/// roof cannot regenerate.
pub fn underside(doc: &Document, e: &Element, r: &Roof) -> Option<Underside> {
    let t = thickness(doc, e).ok()?;
    let base = level_elevation(doc, e.level_id) + r.base_offset.mm();
    match &r.shape {
        RoofShape::Footprint {
            points,
            edges,
            cut_off,
        } => {
            let cut = checked_cut_off(e, *cut_off).ok()?;
            let f = check_footprint(e, points, edges).ok()?;
            let planes = footprint_planes(&f, base, t, cut);
            Some(Underside::Planes {
                poly: with_overhangs(&f),
                planes: planes.iter().map(|p| p.0).collect(),
            })
        }
        RoofShape::Extrusion {
            profile,
            start,
            end,
        } => {
            let p = check_profile(e, profile, start.mm(), end.mm()).ok()?;
            let chain = offset_chain(&p.pts, t)
                .into_iter()
                .map(|(s, z)| (s, base + z))
                .collect();
            Some(Underside::Chain {
                origin: p.origin,
                dir: p.dir,
                chain,
                w0: start.mm().min(end.mm()),
                w1: start.mm().max(end.mm()),
            })
        }
    }
}

/// The roof a wall's top is attached to (the first `attach` row
/// `[wall, roof]`), with its underside.
pub fn attached_roof(doc: &Document, wall: ElementId) -> Option<(ElementId, Underside)> {
    doc.relationships_of(wall)
        .filter(|r| {
            r.kind == super::RelationshipKind::Attach
                && r.elements.len() == 2
                && r.elements[0] == wall
        })
        .find_map(|r| {
            let e = doc.get(r.elements[1])?;
            match &e.body {
                ElementBody::Roof(roof) => Some((e.id, underside(doc, e, roof)?)),
                _ => None,
            }
        })
}

/// Plan points that place a roof (footprint points, or the profile's plan
/// points), for pins and moves.
pub fn roof_points(r: &Roof) -> Vec<Point3> {
    match &r.shape {
        RoofShape::Footprint { points, .. } => {
            points.iter().map(|p| Point3::new(p.x, p.y, 0.0)).collect()
        }
        RoofShape::Extrusion { profile, .. } => profile.clone(),
    }
}

/// IFC `PredefinedType` of a roof: hip when every footprint edge defines a
/// slope, gable with two, shed with one, flat with none.
pub fn ifc_roof_type(r: &Roof) -> &'static str {
    match &r.shape {
        RoofShape::Footprint { edges, .. } => {
            match edges.iter().filter(|e| e.defines_slope).count() {
                0 => ".FLAT_ROOF.",
                1 => ".SHED_ROOF.",
                n if n == edges.len() => ".HIP_ROOF.",
                2 => ".GABLE_ROOF.",
                _ => ".NOTDEFINED.",
            }
        }
        RoofShape::Extrusion { profile, .. } => match profile.len() {
            2 => ".SHED_ROOF.",
            3 => ".GABLE_ROOF.",
            _ => ".NOTDEFINED.",
        },
    }
}

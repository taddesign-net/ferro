//! Railings (ADR 0015 §5, Revit `Railing`): a top rail and balusters along
//! a rail. The rail is the railing's own chain of curves, or derived from
//! its host (`Element::host_id`: a stair or a floor edge) each
//! regeneration, so a hosted railing follows its host. The top rail is a
//! faceted sweep (ADR 0014 §6.2). Lengths in mm.

use super::generate::{level_elevation, GenIssue};
use super::stair::{offset_polyline, stair_layout, Shells};
use super::{Document, Element, ElementBody, ElementId};
use crate::algo::sweep_along_rail;
use crate::geom::Curve;
use crate::math::{tol, Length, Point2, Point3};
use crate::topo::Body;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default railing height above its rail (mm).
pub const DEFAULT_RAILING_HEIGHT: f64 = 1000.0;

/// Facets of the round top rail.
const RAIL_SEGMENTS: usize = 8;

/// A railing type (system family type).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RailingType {
    /// Height of the top of the top rail above the rail (mm).
    pub height: Length,
    /// Diameter of the round top rail (mm).
    pub top_rail_diameter: Length,
    /// Side of the square balusters (mm).
    pub baluster_width: Length,
    /// Distance between baluster centres along the rail (mm).
    pub baluster_spacing: Length,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Default for RailingType {
    fn default() -> Self {
        RailingType {
            height: Length::from_mm(DEFAULT_RAILING_HEIGHT),
            top_rail_diameter: Length::from_mm(50.0),
            baluster_width: Length::from_mm(20.0),
            baluster_spacing: Length::from_mm(120.0),
            material: None,
        }
    }
}

/// Side of a host a railing runs along, looking up a stair run or along a
/// floor edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RailingSide {
    Left,
    #[default]
    Right,
}

/// A railing instance. Level = `Element::level_id`; type =
/// `Element::type_id`; host = `Element::host_id` (stair or floor).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Railing {
    /// The rail when the railing has no host: a 3D chain of curves whose z
    /// is measured from the level's elevation. Empty for a hosted railing.
    #[serde(default)]
    pub rail: Vec<Curve>,
    /// Side of the host (hosted railings).
    #[serde(default)]
    pub side: RailingSide,
    /// Distance from the host's edge towards its inside (mm).
    #[serde(default)]
    pub offset: Length,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

/// The railing type of `e`, or the defaults.
pub fn railing_type(doc: &Document, e: &Element) -> RailingType {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::RailingType(t)) => t.clone(),
        _ => RailingType::default(),
    }
}

/// The 3D rail of a railing (mm) and whether it is closed: its own rail,
/// or the edge of its stair or floor host. Fails with
/// `ferro.railing.no_host` (the host is gone or cannot host railings) or
/// `ferro.railing.too_short`.
pub fn railing_rail(
    doc: &Document,
    e: &Element,
    r: &Railing,
) -> Result<(Vec<Point3>, bool), GenIssue> {
    let id = e.id;
    let (pts, closed) = match e.host_id {
        None => {
            let z = level_elevation(doc, e.level_id);
            let mut pts: Vec<Point3> = Vec::new();
            for c in &r.rail {
                for p in c.tessellate() {
                    let q = Point3::new(p.x, p.y, p.z + z);
                    if pts
                        .last()
                        .is_none_or(|l: &Point3| l.distance_to(q) > tol::VERTEX_TOL)
                    {
                        pts.push(q);
                    }
                }
            }
            let closed = pts.len() > 2 && pts[0].distance_to(pts[pts.len() - 1]) <= tol::VERTEX_TOL;
            if closed {
                pts.pop();
            }
            (pts, closed)
        }
        Some(h) => {
            let host = doc.get(h).ok_or_else(|| {
                GenIssue::warning(
                    "ferro.railing.no_host",
                    format!("the host {h} of {} is gone", e.label()),
                    id,
                )
            })?;
            match &host.body {
                ElementBody::Stair(s) => (stair_path(doc, host, s, r, id)?, false),
                ElementBody::Floor(f) => {
                    let z = level_elevation(doc, host.level_id) + f.offset.mm();
                    let mut ring = f.outer.clone();
                    if crate::geom::predicates::signed_area2(&ring) < 0.0 {
                        ring.reverse();
                    }
                    let inset = offset_polyline(&ring, r.offset.mm(), true);
                    (
                        inset.iter().map(|p| Point3::new(p.x, p.y, z)).collect(),
                        true,
                    )
                }
                _ => {
                    return Err(GenIssue::warning(
                        "ferro.railing.no_host",
                        format!("{} cannot host a railing", host.label()),
                        id,
                    ))
                }
            }
        }
    };
    let len: f64 = pts.windows(2).map(|w| w[0].distance_to(w[1])).sum();
    if pts.len() < 2 || len < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.railing.too_short",
            "a railing path must be at least 0.5 mm long",
            id,
        ));
    }
    Ok((pts, closed))
}

/// Path along one side of a stair: each run's edge along its nosing line,
/// inset by the offset, joined across landings at the landing height.
fn stair_path(
    doc: &Document,
    host: &Element,
    s: &super::stair::Stair,
    r: &Railing,
    id: ElementId,
) -> Result<Vec<Point3>, GenIssue> {
    let lay = stair_layout(doc, host, s).map_err(|i| {
        GenIssue::warning(
            "ferro.railing.no_host",
            format!("the host stair does not regenerate: {}", i.message),
            id,
        )
    })?;
    let mut out: Vec<Point3> = Vec::new();
    let mut prev_dir: Option<(Point2, crate::math::Vec2, f64)> = None;
    for run in &lay.runs {
        let w = run.left[0].distance_to(run.right[0]);
        let inset = r.offset.mm().clamp(0.0, w * 0.5);
        // Edge line moved towards the centre by the offset.
        let (edge, d) = match r.side {
            RailingSide::Left => (&run.left, -inset),
            RailingSide::Right => (&run.right, inset),
        };
        let line = offset_polyline(edge, d, false);
        let mut acc = 0.0;
        let mut pts: Vec<Point3> = Vec::with_capacity(line.len());
        for (k, q) in line.iter().enumerate() {
            if k > 0 {
                acc += run.centre[k - 1].distance_to(run.centre[k]);
            }
            pts.push(Point3::new(q.x, q.y, run.nosing_z(acc)));
        }
        if let (Some((p, dir, z)), Some(first)) = (prev_dir, pts.first()) {
            // Corner across the landing: where the two edge lines meet,
            // when they meet ahead of the lower run and behind the upper.
            let n = line.len();
            let start = Point2::new(first.x, first.y);
            let d2 = line[1.min(n - 1)] - start;
            let l2 = d2.length();
            if l2 > 0.0 {
                let d2 = d2 * (1.0 / l2);
                let den = dir.perp_dot(d2);
                if den.abs() > 1e-6 {
                    let t = (start - p).perp_dot(d2) / den;
                    let u = (start - p).perp_dot(dir) / den;
                    if t > tol::SHORT_CURVE_TOL && u < -tol::SHORT_CURVE_TOL {
                        let c = p + dir * t;
                        out.push(Point3::new(c.x, c.y, z));
                    }
                }
            }
        }
        if let Some(last) = pts.last() {
            let n = line.len();
            let d = line[n - 1] - line[n.saturating_sub(2)];
            let l = d.length();
            if l > 0.0 {
                prev_dir = Some((Point2::new(last.x, last.y), d * (1.0 / l), last.z));
            }
        }
        for p in pts {
            if out
                .last()
                .is_none_or(|l: &Point3| l.distance_to(p) > tol::VERTEX_TOL)
            {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// Regenerate a railing: top rail swept along the rail and balusters
/// at the type's spacing (one at each end of an open rail).
pub fn railing_body(doc: &Document, e: &Element, r: &Railing) -> Result<Body, GenIssue> {
    let (path, closed) = railing_rail(doc, e, r)?;
    let ty = railing_type(doc, e);
    let geo = |err: crate::algo::AlgoError| GenIssue::error(err.code(), err.to_string(), e.id);
    let d = ty.top_rail_diameter.mm().max(tol::SHORT_CURVE_TOL * 2.0);
    let h = ty.height.mm();
    let rc = d * 0.5;
    let centre = h - rc;
    let prof: Vec<Point2> = (0..RAIL_SEGMENTS)
        .map(|i| {
            let a = std::f64::consts::TAU * i as f64 / RAIL_SEGMENTS as f64;
            Point2::new(rc * a.cos(), rc * a.sin())
        })
        .collect();
    // The height is vertical: the top rail follows the rail raised by it,
    // whatever the slope.
    let raised: Vec<Point3> = path
        .iter()
        .map(|p| Point3::new(p.x, p.y, p.z + centre))
        .collect();
    let rail = sweep_along_rail(&prof, &raised, closed).map_err(geo)?;
    let mut sh = Shells::default();
    sh.push_body(&rail);
    let bw = ty.baluster_width.mm();
    let spacing = ty.baluster_spacing.mm();
    // A baluster stops one width below the rail, clear of a sloped rail.
    let top = h - d - bw;
    if bw >= tol::SHORT_CURVE_TOL && top > tol::SHORT_CURVE_TOL && spacing >= bw {
        let mut seg: Vec<(Point3, Point3)> = path.windows(2).map(|w| (w[0], w[1])).collect();
        if closed {
            seg.push((path[path.len() - 1], path[0]));
        }
        let total: f64 = seg
            .iter()
            .map(|(a, b)| Point2::new(a.x, a.y).distance_to(Point2::new(b.x, b.y)))
            .sum();
        let count = (total / spacing).floor() as usize;
        let mut stations: Vec<f64> = (0..=count).map(|i| i as f64 * spacing).collect();
        if !closed && total - stations.last().copied().unwrap_or(0.0) > bw {
            stations.push(total);
        }
        if closed && total - stations.last().copied().unwrap_or(0.0) < bw {
            stations.pop();
        }
        for s in stations {
            let Some(p) = at_plan_distance(&seg, s) else {
                continue;
            };
            let half = bw * 0.5;
            let sq = [
                Point2::new(p.x - half, p.y - half),
                Point2::new(p.x + half, p.y - half),
                Point2::new(p.x + half, p.y + half),
                Point2::new(p.x - half, p.y + half),
            ];
            super::stair::push_prism(&mut sh, &sq, p.z, p.z + top);
        }
    }
    sh.build()
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))
}

/// Point at plan distance `s` along a chain of 3D segments.
fn at_plan_distance(seg: &[(Point3, Point3)], s: f64) -> Option<Point3> {
    let mut acc = 0.0;
    for (i, (a, b)) in seg.iter().enumerate() {
        let l = Point2::new(a.x, a.y).distance_to(Point2::new(b.x, b.y));
        if s <= acc + l + tol::PARAM_TOL || i + 1 == seg.len() {
            let t = if l > 0.0 {
                ((s - acc) / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            return Some(*a + (*b - *a) * t);
        }
        acc += l;
    }
    None
}

/// Regenerate every railing of `doc` into `bodies`. A railing that lost
/// its host warns and keeps no geometry.
pub(crate) fn generate_railings(
    doc: &Document,
    bodies: &mut BTreeMap<ElementId, Body>,
    issues: &mut Vec<GenIssue>,
) {
    for e in doc.elements() {
        let ElementBody::Railing(r) = &e.body else {
            continue;
        };
        match railing_body(doc, e, r) {
            Ok(b) => {
                bodies.insert(e.id, b);
            }
            Err(i) => {
                if !i.is_error {
                    bodies.insert(e.id, Body::default());
                }
                issues.push(i);
            }
        }
    }
}

/// Points that place a railing's own rail, for pin checks (empty for a
/// hosted railing, which moves with its host).
pub(crate) fn railing_points(r: &Railing) -> Vec<Point3> {
    r.rail
        .iter()
        .flat_map(|c| [c.start(), c.point_at(0.5), c.end()])
        .collect()
}

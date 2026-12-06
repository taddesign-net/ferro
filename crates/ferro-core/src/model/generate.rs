//! Regeneration of derived BIM geometry (Foundation Spec §4.4, D-41).
//!
//! Walls, floors and openings store their parameters; their `geometry` is
//! rebuilt from those parameters, the types they use and the levels they sit
//! on. Wall ends join as `model::join` infers them (L mitre or butt, T);
//! openings cut their host wall; `join` and `cut` rows apply through the
//! kernel. The output is deterministic: the same
//! document always yields the same bodies with the same ids.

use super::bim::{CompoundStructure, Floor, LocationLine, OpeningKind, Wall, WallTop};
use super::join::{self, EndCorners, PlanWall};
use super::{
    cut, family, family_instance, Category, Document, Element, ElementBody, ElementId,
    RelationshipKind,
};
use crate::algo::{extrude_profile, Kernel};
use crate::geom::{polygon, Arc, Curve, CurveLoop, Line, Plane, Profile};
use crate::math::{tol, Length, Point2, Point3, Vec2, Vec3};
use crate::topo::{Body, FaceSpec, VertexId};
use std::collections::{BTreeMap, HashMap};

/// Default wall thickness when a wall has no type (mm).
pub const DEFAULT_WALL_THICKNESS: f64 = 200.0;
/// Default floor thickness when a floor has no type (mm).
pub const DEFAULT_FLOOR_THICKNESS: f64 = 200.0;
/// Two wall ends closer than this (mm) are joined.
pub const JOIN_TOL: f64 = 1.0;
/// Smallest gap kept between openings and wall ends (mm).
const OPENING_MARGIN: f64 = 1.0;
/// Sills below this (mm) make a notch (door) instead of a hole.
const NOTCH_SILL: f64 = tol::SHORT_CURVE_TOL;

/// A problem found while regenerating. Errors roll the transaction back;
/// warnings are reported and the element keeps going (Foundation Spec §4.5).
#[derive(Debug, Clone, PartialEq)]
pub struct GenIssue {
    pub code: &'static str,
    pub message: String,
    pub element: ElementId,
    pub is_error: bool,
}

impl GenIssue {
    pub(crate) fn error(
        code: &'static str,
        message: impl Into<String>,
        element: ElementId,
    ) -> Self {
        GenIssue {
            code,
            message: message.into(),
            element,
            is_error: true,
        }
    }
    pub(crate) fn warning(
        code: &'static str,
        message: impl Into<String>,
        element: ElementId,
    ) -> Self {
        GenIssue {
            code,
            message: message.into(),
            element,
            is_error: false,
        }
    }
}

/// `true` for warnings that stay warnings on an element placed in the same
/// transaction (code checks and derived spatial results, as Revit's
/// warnings): stairs too steep, rooms not enclosed or redundant, and MEP
/// warnings (ADR 0019: a pipe placed without a fitting still commits).
pub fn stays_warning(code: &str) -> bool {
    matches!(
        code,
        "ferro.stair.too_steep" | "ferro.room.not_enclosed" | "ferro.room.redundant"
    ) || code.starts_with("ferro.mep.")
}

/// Result of [`regenerate`]: new geometry for elements whose geometry changed.
#[derive(Debug, Default)]
pub struct Regenerated {
    /// New geometry of walls, floors and openings (cuts applied), by id.
    pub updates: Vec<(ElementId, Body)>,
    /// New derived `cut_body` of Forms (`None` = uncut), by id.
    pub cut_updates: Vec<(ElementId, Option<Body>)>,
    /// Generation problems: errors roll back, warnings are reported.
    pub issues: Vec<GenIssue>,
    /// Problems of `cut` rows (`ferro.kernel.*`): always warnings.
    pub cut_issues: Vec<GenIssue>,
    /// New derived locations of family instances (ADR 0013 §4), by id.
    pub locations: Vec<(ElementId, family_instance::InstanceLocation)>,
}

/// Elevation (mm) of a level element; 0 when missing.
pub fn level_elevation(doc: &Document, level: Option<ElementId>) -> f64 {
    level
        .and_then(|l| doc.get(l))
        .and_then(|e| e.as_level())
        .map(|l| l.elevation.mm())
        .unwrap_or(0.0)
}

/// Compound structure of a wall from its type (default single 200 mm layer).
pub fn wall_structure(doc: &Document, e: &Element) -> CompoundStructure {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::WallType(t)) => t.structure.clone(),
        _ => CompoundStructure::single(Length::from_mm(DEFAULT_WALL_THICKNESS)),
    }
}

/// Compound structure of a floor from its type (default single 200 mm layer).
pub fn floor_structure(doc: &Document, e: &Element) -> CompoundStructure {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::FloorType(t)) => t.structure.clone(),
        _ => CompoundStructure::single(Length::from_mm(DEFAULT_FLOOR_THICKNESS)),
    }
}

/// Resolved placement of a wall: offsets of its faces from the location
/// curve (positive = left / exterior) and its vertical extent.
#[derive(Debug, Clone, PartialEq)]
pub struct WallLayout {
    pub curve: Curve,
    /// Offset of the exterior face (left of the curve), mm.
    pub ext: f64,
    /// Offset of the interior face, mm (`ext - thickness`).
    pub int: f64,
    /// Bottom and top elevations, mm.
    pub z0: f64,
    pub z1: f64,
}

impl WallLayout {
    pub fn thickness(&self) -> f64 {
        self.ext - self.int
    }
    pub fn height(&self) -> f64 {
        self.z1 - self.z0
    }
    /// Straight walls only: start, unit direction and left normal in plan.
    pub fn frame(&self) -> Option<(Point2, Vec2, Vec2)> {
        let Curve::Line(l) = self.curve else {
            return None;
        };
        let s = Point2::new(l.start().x, l.start().y);
        let e = Point2::new(l.end().x, l.end().y);
        let d = e - s;
        let len = d.length();
        if len < tol::SHORT_CURVE_TOL {
            return None;
        }
        let d = d * (1.0 / len);
        Some((s, d, Vec2::new(-d.y, d.x)))
    }
    /// Plan length of the location curve, mm.
    pub fn length(&self) -> f64 {
        match self.curve {
            Curve::Line(l) => {
                let (a, b) = (l.start(), l.end());
                Vec2::new(b.x - a.x, b.y - a.y).length()
            }
            Curve::Arc(a) => a.length(),
            Curve::Nurbs(_) => self.curve.length(),
        }
    }
    /// Curve parameter at station `u` (mm along the location curve), clamped.
    ///
    /// `None` for a degenerate curve.
    pub fn param_at(&self, u: f64) -> Option<f64> {
        let len = self.length();
        crate::algo::param_at_length(&self.curve, u.clamp(0.0, len)).ok()
    }
    /// Plan point and unit tangent of the location curve at parameter `t`.
    fn tangent_point(&self, t: f64) -> Option<(Point2, Vec2)> {
        let p = self.curve.point_at(t);
        let d = self.curve.derivatives_at(t, 1).first().copied()?;
        let d = Vec2::new(d.x, d.y);
        let l = d.length();
        if l < tol::PARAM_TOL {
            return None;
        }
        Some((Point2::new(p.x, p.y), d * (1.0 / l)))
    }
    /// Plan point, unit tangent and left normal at station `u` (mm) of any wall.
    ///
    /// A station is the plan arc length from the curve start; past either
    /// end the curve is extended along its end tangent, or, on a closed
    /// curve, taken modulo the curve length.
    pub fn station(&self, u: f64) -> Option<(Point2, Vec2, Vec2)> {
        if let Some((s, d, n)) = self.frame() {
            return Some((s + d * u, d, n));
        }
        if matches!(self.curve, Curve::Line(_)) {
            return None;
        }
        let len = self.length();
        let u = if self.curve.is_closed() && len > tol::SHORT_CURVE_TOL {
            u.rem_euclid(len)
        } else {
            u
        };
        let (p, d) = if u <= 0.0 {
            let (p, d) = self.tangent_point(0.0)?;
            (p + d * u, d)
        } else if u >= len {
            let (p, d) = self.tangent_point(1.0)?;
            (p + d * (u - len), d)
        } else {
            self.tangent_point(self.param_at(u)?)?
        };
        Some((p, d, Vec2::new(-d.y, d.x)))
    }
    /// Station (mm) of the location-curve point nearest to plan point `p`.
    ///
    /// Past the ends of an open curve it is extended along the end tangents.
    pub fn station_of(&self, p: Point2) -> Option<f64> {
        if let Some((s, d, _)) = self.frame() {
            return Some((p - s).dot(d));
        }
        if matches!(self.curve, Curve::Line(_)) {
            return None;
        }
        let z = self.curve.start().z;
        let t = self.curve.closest_param(Point3::new(p.x, p.y, z));
        let len = self.length();
        if !self.curve.is_closed() {
            if t <= tol::PARAM_TOL {
                let (s, d) = self.tangent_point(0.0)?;
                return Some((p - s).dot(d).min(0.0));
            }
            if t >= 1.0 - tol::PARAM_TOL {
                let (e, d) = self.tangent_point(1.0)?;
                return Some(len + (p - e).dot(d).max(0.0));
            }
        }
        Some(self.curve.length_between(0.0, t))
    }
}

/// Placement of a wall element. Fails with `ferro.wall.*` codes.
pub fn wall_layout(doc: &Document, e: &Element, w: &Wall) -> Result<WallLayout, GenIssue> {
    let st = wall_structure(doc, e);
    let t = st.thickness();
    if t < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.wall.thin",
            "wall type has no thickness",
            e.id,
        ));
    }
    let ext = match w.location_line {
        LocationLine::WallCenterline => t * 0.5,
        LocationLine::CoreCenterline => st.core_center_from_exterior(),
        LocationLine::FinishExterior => 0.0,
        LocationLine::FinishInterior => t,
    };
    let base = level_elevation(doc, e.level_id);
    let z0 = base + w.base_offset.mm();
    let z1 = match &w.top {
        WallTop::Unconnected { height } => z0 + height.mm(),
        WallTop::Level { level, offset } => {
            if doc.get(*level).and_then(|l| l.as_level()).is_none() {
                return Err(GenIssue::error(
                    "ferro.wall.top_level_missing",
                    format!("top level {level} does not exist"),
                    e.id,
                ));
            }
            level_elevation(doc, Some(*level)) + offset.mm()
        }
    };
    if z1 - z0 < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.wall.no_height",
            "wall top must be above its base",
            e.id,
        ));
    }
    if let Curve::Arc(a) = w.curve {
        if !a.normal().is_parallel(crate::math::UnitVec3::Z) {
            return Err(GenIssue::error(
                "ferro.wall.not_horizontal",
                "wall curve must lie in a horizontal plane",
                e.id,
            ));
        }
    }
    let lay = WallLayout {
        curve: w.curve.clone(),
        ext,
        int: ext - t,
        z0,
        z1,
    };
    if lay.length() < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.wall.too_short",
            "wall is too short",
            e.id,
        ));
    }
    Ok(lay)
}

// ------------------------------------------------------------------ builder

/// Collects faces given as world-space loops and builds a body, merging
/// coincident vertices and orienting loops by the intended outward normal.
#[derive(Default)]
pub(super) struct Builder {
    points: Vec<Point3>,
    index: HashMap<(i64, i64, i64), usize>,
    faces: Vec<(Vec<usize>, Vec<Vec<usize>>, Vec3)>,
    groups: Vec<Option<u32>>,
}

impl Builder {
    fn vertex(&mut self, p: Point3) -> usize {
        // Quantise to 1 µm: all points are produced by this module, so equal
        // points are computed identically or differ by rounding noise only.
        let k = (
            (p.x * 1000.0).round() as i64,
            (p.y * 1000.0).round() as i64,
            (p.z * 1000.0).round() as i64,
        );
        let n = self.points.len();
        *self.index.entry(k).or_insert_with(|| {
            self.points.push(p);
            n
        })
    }

    pub(super) fn face(&mut self, outer: &[Point3], holes: &[Vec<Point3>], normal: Vec3) {
        self.face_in(outer, holes, normal, None);
    }

    /// A face of smooth group `group`: edges between two faces of one group
    /// come out soft (facets of one curved face).
    pub(super) fn face_in(
        &mut self,
        outer: &[Point3],
        holes: &[Vec<Point3>],
        normal: Vec3,
        group: Option<u32>,
    ) {
        self.groups.push(group);
        let outer: Vec<usize> = outer.iter().map(|p| self.vertex(*p)).collect();
        let holes = holes
            .iter()
            .map(|h| h.iter().map(|p| self.vertex(*p)).collect())
            .collect();
        self.faces.push((outer, holes, normal));
    }

    pub(super) fn build(self) -> Result<Body, crate::topo::TopoError> {
        let mut body = Body::default();
        let vids: Vec<VertexId> = self.points.iter().map(|p| body.add_vertex(*p)).collect();
        let orient = |lp: &[usize], normal: Vec3, ccw: bool| -> Vec<VertexId> {
            let pts: Vec<Point3> = lp.iter().map(|&i| self.points[i]).collect();
            let same = polygon::polygon_normal(&pts)
                .map(|n| n.as_vec().dot(normal) >= 0.0)
                .unwrap_or(true);
            let mut v: Vec<VertexId> = lp.iter().map(|&i| vids[i]).collect();
            if same != ccw {
                v.reverse();
            }
            v
        };
        let specs = self
            .faces
            .iter()
            .map(|(o, hs, n)| {
                let mut s = FaceSpec::new(orient(o, *n, true));
                s.holes = hs.iter().map(|h| orient(h, *n, false)).collect();
                s
            })
            .collect();
        let vertices = body.vertex_map();
        let ids = body.rebuild(vertices, specs)?;
        if self.groups.iter().any(Option::is_some) {
            body.soften_spec_groups(&ids, &self.groups, &Default::default());
        }
        Ok(body)
    }

    /// Axis-aligned box in a local frame (origin, u, v unit plan axes, z up).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn frame_box(
        &mut self,
        o: Point2,
        u: Vec2,
        v: Vec2,
        (u0, u1): (f64, f64),
        (v0, v1): (f64, f64),
        (z0, z1): (f64, f64),
    ) {
        let p = |a: f64, b: f64, z: f64| {
            let q = o + u * a + v * b;
            Point3::new(q.x, q.y, z)
        };
        let u3 = Vec3::new(u.x, u.y, 0.0);
        let v3 = Vec3::new(v.x, v.y, 0.0);
        let z3 = Vec3::new(0.0, 0.0, 1.0);
        let c = |a, b, z| p(a, b, z);
        self.face(
            &[c(u0, v0, z0), c(u1, v0, z0), c(u1, v1, z0), c(u0, v1, z0)],
            &[],
            -z3,
        );
        self.face(
            &[c(u0, v0, z1), c(u1, v0, z1), c(u1, v1, z1), c(u0, v1, z1)],
            &[],
            z3,
        );
        self.face(
            &[c(u0, v0, z0), c(u1, v0, z0), c(u1, v0, z1), c(u0, v0, z1)],
            &[],
            -v3,
        );
        self.face(
            &[c(u0, v1, z0), c(u1, v1, z0), c(u1, v1, z1), c(u0, v1, z1)],
            &[],
            v3,
        );
        self.face(
            &[c(u0, v0, z0), c(u0, v1, z0), c(u0, v1, z1), c(u0, v0, z1)],
            &[],
            -u3,
        );
        self.face(
            &[c(u1, v0, z0), c(u1, v1, z0), c(u1, v1, z1), c(u1, v0, z1)],
            &[],
            u3,
        );
    }
}

pub(super) fn topo_issue(e: crate::topo::TopoError, id: ElementId) -> GenIssue {
    GenIssue::error(e.code(), e.to_string(), id)
}

// -------------------------------------------------------------------- walls

/// An opening resolved against its host, in wall-local coordinates.
#[derive(Debug, Clone, Copy)]
pub(super) struct Cut {
    pub(super) id: ElementId,
    /// `None` for a family instance: it draws its own geometry.
    pub(super) kind: Option<OpeningKind>,
    /// Stations of the two sides (mm along the location curve).
    pub(super) a: f64,
    pub(super) b: f64,
    /// Bottom and top above the wall base.
    pub(super) zb: f64,
    pub(super) zt: f64,
}

impl Cut {
    pub(super) fn is_notch(&self) -> bool {
        self.zb < NOTCH_SILL
    }
}

/// The warning for an opening its curved wall cannot cut (not cut).
fn curved_host(id: ElementId) -> GenIssue {
    GenIssue::warning(
        "ferro.opening.curved_host",
        "the wall curves tighter than its inside face can follow: the opening is not cut",
        id,
    )
}

fn resolve_cuts(
    hosted: &[&Element],
    lay: &WallLayout,
    range: (f64, f64),
    issues: &mut Vec<GenIssue>,
    family_cuts: &BTreeMap<ElementId, (f64, f64, f64, f64)>,
) -> Vec<Cut> {
    let mut cuts: Vec<Cut> = Vec::new();
    let len = lay.length();
    let closed = lay.curve.is_closed() && len > tol::SHORT_CURVE_TOL;
    for e in hosted.iter().copied() {
        let (kind, (a, b, zb, zt)) = match &e.body {
            ElementBody::Opening(o) => {
                let sill = if o.sill.mm() < NOTCH_SILL {
                    0.0
                } else {
                    o.sill.mm()
                };
                let (w, h) = (o.width.mm(), o.height.mm());
                (
                    Some(o.kind),
                    (
                        o.position.mm() - w * 0.5,
                        o.position.mm() + w * 0.5,
                        sill,
                        sill + h,
                    ),
                )
            }
            ElementBody::FamilyInstance(_) => match family_cuts.get(&e.id) {
                Some(&(a, b, zb, zt)) => {
                    let zb = if zb < NOTCH_SILL { 0.0 } else { zb };
                    (None, (a, b, zb, zt))
                }
                None => continue,
            },
            _ => continue,
        };
        let (w, h) = (b - a, zt - zb);
        // On a closed curve the centre station is taken modulo the length.
        let shift = if closed {
            let m = (a + b) * 0.5;
            m.rem_euclid(len) - m
        } else {
            0.0
        };
        let (a, b) = (a + shift, b + shift);
        let c = Cut {
            id: e.id,
            kind,
            a,
            b,
            zb,
            zt,
        };
        if w < tol::SHORT_CURVE_TOL || h < tol::SHORT_CURVE_TOL {
            issues.push(GenIssue::warning(
                "ferro.opening.too_small",
                "opening width and height must be positive",
                e.id,
            ));
        } else if !closed && (c.a < range.0 + OPENING_MARGIN || c.b > range.1 - OPENING_MARGIN) {
            issues.push(GenIssue::warning(
                "ferro.opening.outside_host",
                format!("{} does not fit along its wall", e.label()),
                e.id,
            ));
        } else if wrapped(c.a, c.b, closed, len)
            .iter()
            .any(|&(a, b)| super::curved_wall::too_tight(lay, a, b))
        {
            issues.push(curved_host(e.id));
        } else if c.zt > lay.height() - OPENING_MARGIN {
            issues.push(GenIssue::warning(
                "ferro.opening.too_tall",
                format!("{} is taller than its wall", e.label()),
                e.id,
            ));
        } else if (closed && w > len - OPENING_MARGIN)
            || cuts.iter().any(|o| {
                let shifts: &[f64] = if closed { &[-len, 0.0, len] } else { &[0.0] };
                shifts
                    .iter()
                    .any(|s| c.a < o.b + s + OPENING_MARGIN && o.a + s < c.b + OPENING_MARGIN)
            })
        {
            issues.push(GenIssue::warning(
                "ferro.opening.overlap",
                format!("{} overlaps another opening", e.label()),
                e.id,
            ));
        } else {
            cuts.push(c);
        }
    }
    cuts.sort_by(|x, y| x.a.total_cmp(&y.a));
    cuts
}

/// Top of a wall face along its u range: (u, z) points, ascending in u.
type TopChain = Vec<(f64, f64)>;

/// The top chains of a wall's exterior and interior faces under an
/// attached roof `top`, or `None` when part of the wall top is not under
/// the roof or the roof comes down to the wall base.
fn attached_chains(
    lay: &WallLayout,
    top: &super::roof::Underside,
    (ue0, ue1): (f64, f64),
    (ui0, ui1): (f64, f64),
) -> Option<(TopChain, TopChain)> {
    let (s, d, n) = lay.frame()?;
    let chain = |v: f64, u0: f64, u1: f64| -> Option<TopChain> {
        let at = |u: f64| s + d * u + n * v;
        let mut us = vec![u0];
        us.extend(
            top.breaks(at(u0), at(u1))
                .iter()
                .map(|t| u0 + (u1 - u0) * t),
        );
        us.push(u1);
        us.iter()
            .map(|&u| {
                let z = top.z(at(u))?;
                (z - lay.z0 >= tol::SHORT_CURVE_TOL).then_some((u, z))
            })
            .collect()
    };
    Some((chain(lay.ext, ue0, ue1)?, chain(lay.int, ui0, ui1)?))
}

/// Lowest height (mm) of a top chain over `[a, b]`.
fn chain_min(chain: &[(f64, f64)], a: f64, b: f64) -> f64 {
    let at = |u: f64| {
        chain
            .windows(2)
            .find(|k| u >= k[0].0 && u <= k[1].0)
            .map(|k| {
                let t = if k[1].0 > k[0].0 {
                    (u - k[0].0) / (k[1].0 - k[0].0)
                } else {
                    0.0
                };
                k[0].1 + (k[1].1 - k[0].1) * t
            })
            .unwrap_or(f64::INFINITY)
    };
    chain
        .iter()
        .filter(|(u, _)| *u > a && *u < b)
        .map(|c| c.1)
        .fold(at(a).min(at(b)), f64::min)
}

/// Build a straight wall body with mitred ends and openings, its top
/// following the attached roof's underside `top` when given. Returns the
/// body, the accepted cuts, and `false` when the wall could not follow
/// `top` (it keeps its own top).
fn straight_wall(
    lay: &WallLayout,
    ends: [Option<EndCorners>; 2],
    cuts_for: impl FnOnce((f64, f64)) -> Vec<Cut>,
    top: Option<&super::roof::Underside>,
    id: ElementId,
) -> Result<(Body, Vec<Cut>, bool), GenIssue> {
    let (s, d, n) = lay
        .frame()
        .ok_or_else(|| GenIssue::error("ferro.wall.too_short", "wall is too short", id))?;
    let len = lay.length();
    let u_of = |p: Point2| (p - s).dot(d);
    // u ranges of the exterior and interior faces.
    let (mut ue0, mut ui0) = (0.0, 0.0);
    let (mut ue1, mut ui1) = (len, len);
    if let Some((pe, pi)) = ends[0] {
        ue0 = u_of(pe);
        ui0 = u_of(pi);
    }
    if let Some((pe, pi)) = ends[1] {
        ue1 = u_of(pe);
        ui1 = u_of(pi);
    }
    if ue1 - ue0 < tol::SHORT_CURVE_TOL || ui1 - ui0 < tol::SHORT_CURVE_TOL {
        // Mitres crossed over: fall back to square ends.
        (ue0, ui0, ue1, ui1) = (0.0, 0.0, len, len);
    }
    let range = (ue0.max(ui0), ue1.min(ui1));
    let chains = top.and_then(|t| attached_chains(lay, t, (ue0, ue1), (ui0, ui1)));
    let followed = top.is_none() || chains.is_some();
    let mut cuts = cuts_for(range);
    let (z0, z1) = (lay.z0, lay.z1);
    let (top_e, top_i) =
        chains.unwrap_or_else(|| (vec![(ue0, z1), (ue1, z1)], vec![(ui0, z1), (ui1, z1)]));
    // Openings must stay below an attached top.
    cuts.retain(|c| {
        z0 + c.zt <= chain_min(&top_e, c.a, c.b).min(chain_min(&top_i, c.a, c.b)) - OPENING_MARGIN
    });
    let z_at = |chain: &[(f64, f64)], first: bool| {
        if first {
            chain[0].1
        } else {
            chain[chain.len() - 1].1
        }
    };
    let at = |u: f64, v: f64, z: f64| {
        let q = s + d * u + n * v;
        Point3::new(q.x, q.y, z)
    };
    let ext = |u: f64, z: f64| at(u, lay.ext, z);
    let int = |u: f64, z: f64| at(u, lay.int, z);
    let n3 = Vec3::new(n.x, n.y, 0.0);
    let d3 = Vec3::new(d.x, d.y, 0.0);
    let up = Vec3::new(0.0, 0.0, 1.0);

    let mut b = Builder::default();
    // Side faces: outer loop with notches along the bottom, holes for windows.
    let side =
        |b: &mut Builder, f: &dyn Fn(f64, f64) -> Point3, chain: &[(f64, f64)], normal: Vec3| {
            let (u0, u1) = (chain[0].0, chain[chain.len() - 1].0);
            let mut outer = vec![f(u0, z0)];
            for c in cuts.iter().filter(|c| c.is_notch()) {
                outer.extend([f(c.a, z0), f(c.a, z0 + c.zt), f(c.b, z0 + c.zt), f(c.b, z0)]);
            }
            outer.push(f(u1, z0));
            outer.extend(chain.iter().rev().map(|(u, z)| f(*u, *z)));
            let holes: Vec<Vec<Point3>> = cuts
                .iter()
                .filter(|c| !c.is_notch())
                .map(|c| {
                    vec![
                        f(c.a, z0 + c.zb),
                        f(c.b, z0 + c.zb),
                        f(c.b, z0 + c.zt),
                        f(c.a, z0 + c.zt),
                    ]
                })
                .collect();
            b.face(&outer, &holes, normal);
        };
    side(&mut b, &ext, &top_e, n3);
    side(&mut b, &int, &top_i, -n3);
    // Top: one face when flat, else triangles zipped between the chains.
    if top_e.len() == 2 && top_i.len() == 2 && chains_flat(&top_e, &top_i) {
        b.face(
            &[
                ext(ue0, top_e[0].1),
                ext(ue1, top_e[1].1),
                int(ui1, top_i[1].1),
                int(ui0, top_i[0].1),
            ],
            &[],
            up,
        );
    } else {
        let (mut i, mut j) = (0, 0);
        while i + 1 < top_e.len() || j + 1 < top_i.len() {
            let e_next =
                j + 1 >= top_i.len() || (i + 1 < top_e.len() && top_e[i + 1].0 <= top_i[j + 1].0);
            let (pe, pi) = (ext(top_e[i].0, top_e[i].1), int(top_i[j].0, top_i[j].1));
            if e_next {
                b.face(&[pe, ext(top_e[i + 1].0, top_e[i + 1].1), pi], &[], up);
                i += 1;
            } else {
                b.face(&[pe, int(top_i[j + 1].0, top_i[j + 1].1), pi], &[], up);
                j += 1;
            }
        }
    }
    // Bottom, split by notches.
    let mut from = (ue0, ui0);
    for c in cuts.iter().filter(|c| c.is_notch()) {
        b.face(
            &[ext(from.0, z0), ext(c.a, z0), int(c.a, z0), int(from.1, z0)],
            &[],
            -up,
        );
        from = (c.b, c.b);
    }
    b.face(
        &[ext(from.0, z0), ext(ue1, z0), int(ui1, z0), int(from.1, z0)],
        &[],
        -up,
    );
    // Ends (outward normals approximately -d / +d; mitred ends are skewed).
    b.face(
        &[
            ext(ue0, z0),
            int(ui0, z0),
            int(ui0, z_at(&top_i, true)),
            ext(ue0, z_at(&top_e, true)),
        ],
        &[],
        -d3,
    );
    b.face(
        &[
            ext(ue1, z0),
            int(ui1, z0),
            int(ui1, z_at(&top_i, false)),
            ext(ue1, z_at(&top_e, false)),
        ],
        &[],
        d3,
    );
    // Reveals.
    for c in &cuts {
        let (zb, zt) = (z0 + c.zb, z0 + c.zt);
        b.face(
            &[ext(c.a, zb), ext(c.a, zt), int(c.a, zt), int(c.a, zb)],
            &[],
            d3,
        );
        b.face(
            &[ext(c.b, zb), ext(c.b, zt), int(c.b, zt), int(c.b, zb)],
            &[],
            -d3,
        );
        b.face(
            &[ext(c.a, zt), ext(c.b, zt), int(c.b, zt), int(c.a, zt)],
            &[],
            -up,
        );
        if !c.is_notch() {
            b.face(
                &[ext(c.a, zb), ext(c.b, zb), int(c.b, zb), int(c.a, zb)],
                &[],
                up,
            );
        }
    }
    let body = b.build().map_err(|e| topo_issue(e, id))?;
    Ok((body, cuts, followed))
}

/// `true` when the four corners of a two-point top lie in one plane.
fn chains_flat(e: &[(f64, f64)], i: &[(f64, f64)]) -> bool {
    let z = e[0].1;
    [e[1].1, i[0].1, i[1].1]
        .iter()
        .all(|x| (x - z).abs() <= tol::VERTEX_TOL)
}

fn offset_point(a: &Arc, p: Point3, off: f64, z: f64) -> Point3 {
    let c = a.center();
    let r = Vec2::new(p.x - c.x, p.y - c.y);
    let r = r * (1.0 / r.length());
    // Travelling counter-clockwise (normal up), the left side is the centre.
    let left = if a.normal().as_vec().z > 0.0 {
        r * -1.0
    } else {
        r
    };
    Point3::new(p.x + left.x * off, p.y + left.y * off, z)
}

fn arc_wall(lay: &WallLayout, id: ElementId) -> Result<Body, GenIssue> {
    let Curve::Arc(a) = lay.curve else {
        return Err(GenIssue::error("ferro.wall.too_short", "not an arc", id));
    };
    let geo = |e: crate::geom::GeomError| GenIssue::error(e.code(), e.to_string(), id);
    let plane = Plane::horizontal(lay.z0);
    let offset_arc = |off: f64| -> Result<Arc, GenIssue> {
        Arc::from_three_points(
            offset_point(&a, a.start(), off, lay.z0),
            offset_point(&a, a.point_at(0.5), off, lay.z0),
            offset_point(&a, a.end(), off, lay.z0),
        )
        .map_err(geo)
    };
    let profile = if a.is_closed() {
        let c = a.center();
        let ccw = a.normal().as_vec().z > 0.0;
        let r_of = |off: f64| {
            if ccw {
                a.radius() - off
            } else {
                a.radius() + off
            }
        };
        let (r1, r2) = (r_of(lay.ext), r_of(lay.int));
        let (rmin, rmax) = (r1.min(r2), r1.max(r2));
        if rmin < tol::SHORT_CURVE_TOL {
            return Err(GenIssue::error(
                "ferro.wall.radius_too_small",
                "wall is thicker than its radius",
                id,
            ));
        }
        let circ = |r: f64| -> Result<CurveLoop, GenIssue> {
            let pl = Plane::horizontal(lay.z0);
            let pl = Plane::from_frame(
                Point3::new(c.x, c.y, lay.z0),
                pl.x_axis().as_vec(),
                pl.y_axis().as_vec(),
            )
            .map_err(geo)?;
            CurveLoop::from_curves(vec![Curve::Arc(Arc::circle(pl, r).map_err(geo)?)]).map_err(geo)
        };
        Profile::from_loops(plane, circ(rmax)?, vec![circ(rmin)?]).map_err(geo)?
    } else {
        let el = offset_arc(lay.ext)?;
        let il = offset_arc(lay.int)?;
        let l1 = Line::from_points(el.end(), il.end()).map_err(geo)?;
        let l2 = Line::from_points(il.start(), el.start()).map_err(geo)?;
        // Arcs from three points may come out reversed; orient them.
        let fwd = |arc: Arc, start: Point3| {
            if arc.start().is_almost_equal(start) {
                Curve::Arc(arc)
            } else {
                Curve::Arc(arc.reversed())
            }
        };
        let lp = CurveLoop::from_curves(vec![
            fwd(el, offset_point(&a, a.start(), lay.ext, lay.z0)),
            Curve::Line(l1),
            fwd(il, offset_point(&a, a.end(), lay.int, lay.z0)),
            Curve::Line(l2),
        ])
        .map_err(geo)?;
        Profile::from_loops(plane, lp, vec![]).map_err(geo)?
    };
    let (body, _) = extrude_profile(&profile, lay.height())
        .map_err(|e| GenIssue::error(e.code(), e.to_string(), id))?;
    Ok(body)
}

/// Body of a wall on a horizontal NURBS location curve (ADR 0014 §6.1):
/// the curve offset to both faces within `VERTEX_TOL`, closed by straight
/// ends and extruded to the wall height; side faces are faceted at the
/// facet preset. Fails with `ferro.wall.not_horizontal`,
/// `ferro.algo.unsupported` (a closed NURBS wall) or the offset's
/// `ferro.geom.*` code (`offset_too_large` when the wall is thicker than
/// the curve's radius of curvature).
fn nurbs_wall(lay: &WallLayout, id: ElementId) -> Result<Body, GenIssue> {
    let Curve::Nurbs(n) = &lay.curve else {
        return Err(GenIssue::error(
            "ferro.wall.too_short",
            "not a NURBS curve",
            id,
        ));
    };
    let geo = |e: crate::geom::GeomError| GenIssue::error(e.code(), e.to_string(), id);
    nurbs_precheck(lay, id)?;
    let z = n.control_points().first().map_or(0.0, |p| p.z);
    let lift = crate::math::Transform::translation(Vec3::new(0.0, 0.0, lay.z0 - z));
    let c = lay.curve.transformed(&lift).map_err(geo)?;
    let plane = Plane::horizontal(lay.z0);
    let face = |off: f64| -> Result<Curve, GenIssue> {
        if off.abs() <= tol::VERTEX_TOL {
            return Ok(c.clone());
        }
        crate::algo::offset_curve(&c, off, &plane, tol::VERTEX_TOL)
            .map(|o| o.curve)
            .map_err(geo)
    };
    let (el, il) = (face(lay.ext)?, face(lay.int)?);
    let lp = CurveLoop::from_curves(vec![
        el.clone(),
        Curve::Line(Line::from_points(el.end(), il.end()).map_err(geo)?),
        il.reversed(),
        Curve::Line(Line::from_points(il.start(), el.start()).map_err(geo)?),
    ])
    .map_err(geo)?;
    let profile = Profile::from_loops(plane, lp, vec![]).map_err(geo)?;
    let (body, _) = extrude_profile(&profile, lay.height())
        .map_err(|e| GenIssue::error(e.code(), e.to_string(), id))?;
    Ok(body)
}

/// The cheap refusals of [`nurbs_wall`]: a tilted or a closed NURBS curve.
fn nurbs_precheck(lay: &WallLayout, id: ElementId) -> Result<(), GenIssue> {
    let Curve::Nurbs(n) = &lay.curve else {
        return Ok(());
    };
    if !is_horizontal(&lay.curve) {
        return Err(GenIssue::error(
            "ferro.wall.not_horizontal",
            "wall curve must lie in a horizontal plane",
            id,
        ));
    }
    if n.is_closed() {
        return Err(GenIssue::error(
            "ferro.algo.unsupported",
            "a wall on a closed NURBS curve is not supported; split the curve",
            id,
        ));
    }
    Ok(())
}

/// Why the location curve of wall `e` (with body `w`) gives no wall body,
/// before joins and openings: the layout's issue, or the arc / NURBS
/// side's (`ferro.geom.offset_too_large`, `ferro.algo.unsupported`).
/// `None` when it gives one.
pub fn wall_curve_issue(doc: &Document, e: &Element, w: &Wall) -> Option<GenIssue> {
    let lay = match wall_layout(doc, e, w) {
        Ok(l) => l,
        Err(i) => return Some(i),
    };
    let r = match lay.curve {
        Curve::Line(_) => Ok(()),
        Curve::Arc(_) => arc_wall(&lay, e.id).map(|_| ()),
        Curve::Nurbs(_) => nurbs_wall(&lay, e.id).map(|_| ()),
    };
    r.err()
}

/// Station range `a..b` as pieces inside `0..len`: on a closed curve a
/// range past either end is split at the seam.
fn wrapped(a: f64, b: f64, closed: bool, len: f64) -> Vec<(f64, f64)> {
    if !closed {
        vec![(a, b)]
    } else if a < 0.0 {
        vec![(a + len, len), (0.0, b)]
    } else if b > len {
        vec![(a, len), (0.0, b - len)]
    } else {
        vec![(a, b)]
    }
}

/// Display geometry of an opening: a door leaf or a glass pane.
fn opening_body(lay: &WallLayout, c: &Cut) -> Option<Body> {
    // Rigid in the tangent frame at the centre station (ADR 0001 am. 1 §4).
    let uc = (c.a + c.b) * 0.5;
    let (pc, d, n) = lay.station(uc)?;
    let s = pc + d * -uc;
    let mid = (lay.ext + lay.int) * 0.5;
    let (half, inset) = match c.kind? {
        OpeningKind::Door => (20.0_f64, 10.0_f64),
        OpeningKind::Window => (10.0, 50.0),
    };
    let half = half.min(lay.thickness() * 0.25);
    let w = c.b - c.a;
    let h = c.zt - c.zb;
    let inset = if w > 4.0 * inset && h > 4.0 * inset {
        inset
    } else {
        0.0
    };
    let bottom = if c.is_notch() { 0.0 } else { inset };
    let mut b = Builder::default();
    b.frame_box(
        s,
        d,
        n,
        (c.a + inset, c.b - inset),
        (mid - half, mid + half),
        (lay.z0 + c.zb + bottom, lay.z0 + c.zt - inset),
    );
    b.build().ok()
}

// ------------------------------------------------------------------- floors

/// Build a floor body: the sketch at level + offset, extruded down by the
/// type thickness.
pub fn floor_body(doc: &Document, e: &Element, f: &Floor) -> Result<Body, GenIssue> {
    let geo = |err: crate::geom::GeomError| GenIssue::error(err.code(), err.to_string(), e.id);
    let t = floor_structure(doc, e).thickness();
    if t < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.floor.thin",
            "floor type has no thickness",
            e.id,
        ));
    }
    let z = level_elevation(doc, e.level_id) + f.offset.mm();
    let lp = |pts: &[Point2]| -> Result<CurveLoop, GenIssue> {
        let p3: Vec<Point3> = pts.iter().map(|p| Point3::new(p.x, p.y, z)).collect();
        CurveLoop::from_polygon(&p3).map_err(geo)
    };
    let holes = f
        .holes
        .iter()
        .map(|h| lp(h))
        .collect::<Result<Vec<_>, _>>()?;
    let profile = Profile::from_loops(Plane::horizontal(z), lp(&f.outer)?, holes).map_err(geo)?;
    if let Some(s) = &f.slope {
        let top = s
            .plane(&f.outer, z, "ferro.floor.slope_edge")
            .map_err(|(code, msg)| GenIssue::error(code, msg, e.id))?;
        let bottom = top.shifted(-top.vertical_thickness(t));
        return super::slab::prism(&f.outer, &f.holes, top, bottom)
            .map_err(|err| topo_issue(err, e.id));
    }
    let (body, _) = extrude_profile(&profile, -t)
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))?;
    Ok(body)
}

// ------------------------------------------------------------- regenerate

/// `true` if a change to this element can affect derived BIM geometry.
pub fn affects_bim(e: &Element) -> bool {
    matches!(
        e.body,
        ElementBody::Level(_)
            | ElementBody::WallType(_)
            | ElementBody::FloorType(_)
            | ElementBody::Wall(_)
            | ElementBody::Floor(_)
            | ElementBody::Opening(_)
            | ElementBody::Family(_)
            | ElementBody::FamilyType(_)
            | ElementBody::FamilyInstance(_)
            | ElementBody::Roof(_)
            | ElementBody::RoofType(_)
            | ElementBody::Ceiling(_)
            | ElementBody::CeilingType(_)
            | ElementBody::Stair(_)
            | ElementBody::StairType(_)
            | ElementBody::Railing(_)
            | ElementBody::RailingType(_)
            | ElementBody::Room(_)
            | ElementBody::RoomSeparationLine(_)
            | ElementBody::ColumnType(_)
            | ElementBody::Column(_)
            | ElementBody::FoundationType(_)
            | ElementBody::Foundation(_)
            | ElementBody::BeamType(_)
            | ElementBody::Beam(_)
            | ElementBody::Grid(_)
            | ElementBody::ReferencePlane(_)
            | ElementBody::ReferenceLine(_)
            | ElementBody::ReferencePoint(_)
            | ElementBody::MepCurve(_)
            | ElementBody::MepCurveType(_)
            | ElementBody::MepSystem(_)
            | ElementBody::MepSystemType(_)
    )
}

fn is_horizontal(c: &Curve) -> bool {
    match c {
        Curve::Nurbs(n) => {
            let z = n.control_points().first().map_or(0.0, |p| p.z);
            n.control_points()
                .iter()
                .all(|p| (p.z - z).abs() <= tol::VERTEX_TOL)
        }
        _ => true,
    }
}

/// Every wall with ends, reduced to what end joins need: straight walls
/// and open arc and NURBS walls (by their end tangents, ADR 0001 am. 2).
fn plan_walls_of(doc: &Document, layouts: &[(ElementId, WallLayout)]) -> Vec<PlanWall> {
    layouts
        .iter()
        .filter_map(|(id, l)| {
            let e = doc.get(*id)?;
            let disallow = [true, false]
                .map(|at_start| join::wall_join_at(e, at_start) == super::bim::WallJoin::Disallow);
            let (s, d, ed, de, curve) = match l.frame() {
                Some((s, d, _)) => (s, d, s + d * l.length(), d, None),
                None if matches!(l.curve, Curve::Line(_)) || l.curve.is_closed() => return None,
                // A tilted NURBS wall has no body to join.
                None if !is_horizontal(&l.curve) => return None,
                None => {
                    let (s, d, _) = l.station(0.0)?;
                    let (ed, de, _) = l.station(l.length())?;
                    (s, d, ed, de, Some(l.clone()))
                }
            };
            Some(PlanWall {
                id: *id,
                s,
                e: ed,
                d,
                de,
                curve,
                ext: l.ext,
                int: l.int,
                z0: l.z0,
                z1: l.z1,
                disallow,
            })
        })
        .collect()
}

/// Every wall of `doc` with ends whose layout resolves, as end joins see it.
pub(crate) fn plan_walls(doc: &Document) -> Vec<PlanWall> {
    let layouts: Vec<(ElementId, WallLayout)> = doc
        .by_category(Category::Walls)
        .filter_map(|e| Some((e.id, wall_layout(doc, e, e.as_wall()?).ok()?)))
        .collect();
    plan_walls_of(doc, &layouts)
}

/// Generated geometry of every wall, floor and opening of `doc`, before
/// cuts, with the problems found (errors and warnings).
fn generate_all(doc: &Document) -> (BTreeMap<ElementId, Body>, Vec<GenIssue>) {
    let out = generate_full(doc, None, &family::FamilyCache::new(), None);
    (out.bodies, out.issues)
}

/// [`generate_all`] with the derived locations and `forms` host cuts of
/// family instances; family voids go through `kernel`.
fn generate_full(
    doc: &Document,
    kernel: Option<&dyn Kernel>,
    families: &family::FamilyCache,
    cache: Option<&cut::CutCache>,
) -> Generated {
    let mut out = Generated::default();
    let mut layouts: Vec<(ElementId, WallLayout)> = Vec::new();
    for e in doc.by_category(Category::Walls) {
        let Some(w) = e.as_wall() else { continue };
        match wall_layout(doc, e, w) {
            Ok(l) => layouts.push((e.id, l)),
            Err(i) => out.issues.push(i),
        }
    }
    let straight = plan_walls_of(doc, &layouts);
    let joined = join::wall_ends(doc, &straight).corners;

    // Wall-hosted family instances first: their rectangle cuts shape walls.
    let mut instances: BTreeMap<ElementId, family_instance::InstanceRegen> = BTreeMap::new();
    let mut family_cuts: BTreeMap<ElementId, (f64, f64, f64, f64)> = BTreeMap::new();
    let wall_hosted = |e: &Element| family_instance::is_wall_hosted(doc, e);
    for e in doc.elements().filter(|e| wall_hosted(e)) {
        let none = |_: ElementId| None;
        let (r, mut issues) = family_instance::regenerate_instance(doc, e, &none, kernel, families);
        out.issues.append(&mut issues);
        if let Some(r) = r {
            if let Some(c) = r.wall_cut {
                family_cuts.insert(e.id, c);
            }
            instances.insert(e.id, r);
        }
    }

    // Walls that are the first element of an `attach` row.
    let attaching: std::collections::HashSet<ElementId> = doc
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Attach && r.elements.len() == 2)
        .map(|r| r.elements[0])
        .collect();
    // Elements by host, in id order (one pass, not one per wall).
    let mut hosted_by: HashMap<ElementId, Vec<&Element>> = HashMap::new();
    for e in doc.elements() {
        if let Some(h) = e.host_id {
            hosted_by.entry(h).or_default().push(e);
        }
    }
    let mut opening_geom: HashMap<ElementId, Body> = HashMap::new();
    for (id, lay) in &layouts {
        let Some(e) = doc.get(*id) else { continue };
        let hosted = hosted_by.get(id).map(Vec::as_slice).unwrap_or_default();
        let result = match lay.curve {
            Curve::Line(_) => {
                let ends = joined.get(id).copied().unwrap_or([None, None]);
                let mut issues = Vec::new();
                let attached = if attaching.contains(id) {
                    super::roof::attached_roof(doc, *id)
                } else {
                    None
                };
                let r = straight_wall(
                    lay,
                    ends,
                    |range| resolve_cuts(hosted, lay, range, &mut issues, &family_cuts),
                    attached.as_ref().map(|a| &a.1),
                    *id,
                );
                out.issues.append(&mut issues);
                if let (Ok((_, cuts, followed)), Some((roof, _))) = (&r, &attached) {
                    if !followed {
                        out.issues.push(GenIssue::warning(
                            "ferro.wall.attach_outside",
                            format!(
                                "{} is not under roof {roof} everywhere: it keeps its own top",
                                e.label()
                            ),
                            *id,
                        ));
                    }
                    for o in hosted {
                        let cutter = matches!(o.body, ElementBody::Opening(_))
                            || family_cuts.contains_key(&o.id);
                        if cutter
                            && !cuts.iter().any(|c| c.id == o.id)
                            && out.issues.iter().all(|i| i.element != o.id)
                        {
                            out.issues.push(GenIssue::warning(
                                "ferro.opening.too_tall",
                                format!(
                                    "{} reaches above the roof its wall is attached to",
                                    o.label()
                                ),
                                o.id,
                            ));
                        }
                    }
                }
                r.map(|(body, cuts, _)| {
                    for c in &cuts {
                        if let Some(ob) = opening_body(lay, c) {
                            opening_geom.insert(c.id, ob);
                        }
                    }
                    body
                })
            }
            Curve::Arc(_) | Curve::Nurbs(_) => {
                let plain = || match lay.curve {
                    Curve::Arc(_) => arc_wall(lay, *id),
                    _ => nurbs_wall(lay, *id),
                };
                let ends = joined.get(id).copied().unwrap_or([None, None]);
                let faces = super::curved_wall::face_ranges(lay, ends);
                let range = (faces[0].0.max(faces[1].0), faces[0].1.min(faces[1].1));
                let mut issues = Vec::new();
                let cuts = resolve_cuts(hosted, lay, range, &mut issues, &family_cuts);
                out.issues.append(&mut issues);
                let (cuts, faces) = if lay.curve.is_closed() {
                    let (cuts, s0) = super::curved_wall::seam_cuts(lay, &cuts);
                    let full = (s0, s0 + lay.length());
                    (cuts, [full, full])
                } else {
                    (cuts, faces)
                };
                let joined_end = ends.iter().any(Option::is_some);
                if cuts.is_empty() && !joined_end {
                    plain()
                } else {
                    // The uncut body is built only for its refusal (a wall
                    // close to folding) or as the fallback of a failed cut.
                    let checked = nurbs_precheck(lay, *id).and_then(|()| {
                        if super::curved_wall::near_fold(lay) {
                            plain().map(|_| ())
                        } else {
                            Ok(())
                        }
                    });
                    match checked {
                        Err(i) => Err(i),
                        Ok(()) => match super::curved_wall::curved_wall(lay, &cuts, faces) {
                            Ok(cut) => {
                                for c in &cuts {
                                    if let Some(ob) = opening_body(lay, c) {
                                        opening_geom.insert(c.id, ob);
                                    }
                                }
                                Ok(cut)
                            }
                            // Refused as the uncut builders refuse it.
                            Err(super::curved_wall::CutFailure::NotSimple) => {
                                let e = crate::geom::GeomError::SelfIntersecting;
                                plain().and(Err(GenIssue::error(e.code(), e.to_string(), *id)))
                            }
                            // Never lose the wall: keep it uncut, its openings warned.
                            Err(super::curved_wall::CutFailure::Build) => plain().inspect(|_| {
                                for c in &cuts {
                                    out.issues.push(curved_host(c.id));
                                }
                            }),
                        },
                    }
                }
            }
        };
        match result {
            Ok(body) => {
                out.bodies.insert(*id, body);
            }
            Err(i) => out.issues.push(i),
        }
    }

    for e in doc.elements() {
        match &e.body {
            ElementBody::Floor(f) => match floor_body(doc, e, f) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            ElementBody::Opening(_) => {
                if e.host_id
                    .and_then(|h| doc.get(h))
                    .and_then(|h| h.as_wall())
                    .is_none()
                {
                    out.issues.push(GenIssue::warning(
                        "ferro.opening.no_host",
                        format!("{} is not hosted by a wall", e.label()),
                        e.id,
                    ));
                }
                let body = opening_geom.remove(&e.id).unwrap_or_default();
                out.bodies.insert(e.id, body);
            }
            ElementBody::Roof(r) => match super::roof::roof_body(doc, e, r) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            ElementBody::Ceiling(c) => match super::ceiling::ceiling_body(doc, e, c) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            // Structure and datums (ADR 0015 §5).
            ElementBody::Column(c) => match super::column::column_body(doc, e, c) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            ElementBody::Foundation(f) => match super::foundation::foundation_body(doc, e, f) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            ElementBody::Beam(b) => match super::beam::beam_body(doc, e, b) {
                Ok(body) => {
                    out.bodies.insert(e.id, body);
                }
                Err(i) => out.issues.push(i),
            },
            ElementBody::MepCurve(c) => {
                let (r, warnings) = super::mep::curve::mep_curve_body_cached(doc, e, c, cache);
                out.issues.extend(warnings);
                match r {
                    Ok(body) => {
                        out.bodies.insert(e.id, body);
                    }
                    Err(i) => out.issues.push(i),
                }
            }
            ElementBody::Grid(g) => out.issues.extend(super::grid::grid_issues(e, g)),
            ElementBody::ReferencePlane(r) => out
                .issues
                .extend(super::reference_plane::reference_plane_issues(e, r)),
            ElementBody::ReferenceLine(r) => out
                .issues
                .extend(super::reference_line::reference_line_issues(e, r)),
            ElementBody::ReferencePoint(r) => out
                .issues
                .extend(super::reference_line::reference_point_issues(e, r)),
            _ => {}
        }
    }
    super::stair::generate_stairs(doc, &mut out.bodies, &mut out.issues);
    super::railing::generate_railings(doc, &mut out.bodies, &mut out.issues);
    super::room::generate_rooms(doc, &mut out.bodies, &mut out.issues);
    if doc
        .elements()
        .any(|e| matches!(e.body, ElementBody::MepSystem(_)))
    {
        let m = super::mep::system::membership(doc);
        out.issues
            .extend(super::mep::system::system_issues(doc, &m));
    }

    // Other family instances, on the bodies generated above; a host
    // instance comes before the instances it hosts.
    let others: Vec<&Element> = doc
        .elements()
        .filter(|e| e.as_family_instance().is_some() && !wall_hosted(e))
        .collect();
    let (order, in_cycle) = family_instance::host_order(&others);
    for i in order {
        let e = others[i];
        if in_cycle[i] {
            out.issues.push(GenIssue::warning(
                family::codes::WRONG_HOST,
                format!(
                    "{} is in a hosting cycle; re-host it with set_family_instance",
                    e.label()
                ),
                e.id,
            ));
        }
        let (bodies, done) = (&out.bodies, &instances);
        let host_body = |id: ElementId| -> Option<Body> {
            let fresh = done.get(&id).map(|r| r.body.clone());
            fresh.or_else(|| bodies.get(&id).cloned()).or_else(|| {
                let h = doc.get(id)?;
                match &h.body {
                    ElementBody::Form(f) => Some(f.body.clone()),
                    _ => h.geometry().cloned(),
                }
            })
        };
        let (r, mut issues) =
            family_instance::regenerate_instance(doc, e, &host_body, kernel, families);
        out.issues.append(&mut issues);
        if let Some(r) = r {
            instances.insert(e.id, r);
        }
    }
    for (id, r) in instances {
        if let (Some(c), Some(h)) = (&r.cut_body, &r.placement.host) {
            out.host_cuts.push((h.element, c.clone()));
        }
        out.bodies.insert(id, r.body);
        out.locations.insert(id, r.placement);
    }
    out
}

#[derive(Default)]
struct Generated {
    bodies: BTreeMap<ElementId, Body>,
    issues: Vec<GenIssue>,
    locations: BTreeMap<ElementId, family_instance::InstanceLocation>,
    /// `forms` host cuts: (host, placed void body).
    host_cuts: Vec<(ElementId, Body)>,
}

/// Uncut bodies of every element with geometry: generated walls, floors
/// and openings (before `cut` rows), and the source body of Forms. The
/// input of cuts and of phase views (ADR 0006 §5).
pub fn uncut_bodies(doc: &Document) -> BTreeMap<ElementId, Body> {
    let (mut bodies, _) = generate_all(doc);
    for e in doc.elements() {
        if let Some(f) = e.as_form() {
            bodies.insert(e.id, f.body.clone());
        }
    }
    bodies
}

/// The uncut body of one element ([`uncut_bodies`]); `None` without
/// geometry.
pub fn uncut_body(doc: &Document, id: ElementId) -> Option<Body> {
    let e = doc.get(id)?;
    match &e.body {
        ElementBody::Form(f) => Some(f.body.clone()),
        _ if cut::cuts_of(doc, id).is_empty() && join::joins_of(doc, id).is_empty() => {
            e.geometry().cloned()
        }
        _ => generate_all(doc).0.remove(&id),
    }
}

/// Rebuild the geometry of every wall, floor and opening in `doc`, without
/// a kernel: `cut` rows are not applied (one `ferro.kernel.unavailable`
/// warning when there are any). See [`regenerate_with`].
pub fn regenerate(doc: &Document) -> Regenerated {
    regenerate_with(doc, None)
}

/// Rebuild the geometry of every wall, floor and opening in `doc`, then
/// apply the `cut` relationship rows through `kernel` to walls, floors and
/// Forms ([`cut`], M5-5.3). Only elements whose geometry (or a Form's
/// `cut_body`) differs from the stored one are returned. Cut problems are
/// warnings in `cut_issues` and never errors. [`regenerate_cached`]
/// without a cache.
pub fn regenerate_with(doc: &Document, kernel: Option<&dyn Kernel>) -> Regenerated {
    regenerate_cached(doc, kernel, None)
}

/// [`regenerate_with`] through a [`cut::CutCache`] (M5-5.7): `cut` rows
/// whose cutter body, target source body, row and earlier rows are
/// unchanged since a previous regeneration with the same cache do not
/// call the kernel. The result is the same as without the cache.
pub fn regenerate_cached(
    doc: &Document,
    kernel: Option<&dyn Kernel>,
    cache: Option<&cut::CutCache>,
) -> Regenerated {
    let families = family::FamilyCache::new();
    let generated = generate_full(doc, kernel, &families, cache);
    let (bodies, issues) = (generated.bodies, generated.issues);
    let mut out = Regenerated {
        issues,
        ..Default::default()
    };
    for (id, p) in generated.locations {
        let Some(fi) = doc.get(id).and_then(|e| e.as_family_instance()) else {
            continue;
        };
        if fi.point != p.point || fi.rotation != p.rotation || fi.up != p.up || fi.host != p.host {
            out.locations.push((id, p));
        }
    }
    let host_cuts = generated.host_cuts;
    let mut warned_host_cut = false;
    let cutter_body = |c: ElementId| -> Option<Body> {
        let e = doc.get(c)?;
        match &e.body {
            ElementBody::Form(f) => Some(f.body.clone()),
            _ => bodies.get(&c).or(e.geometry()).cloned(),
        }
    };
    let mut warn = true;
    // Elements some `cut` row targets (one pass over the rows, not one per
    // element).
    let cut_targets: std::collections::HashSet<ElementId> = doc
        .relationships()
        .filter(|r| r.kind == RelationshipKind::Cut)
        .filter_map(|r| r.elements.get(1).copied())
        .collect();
    let mut cut_body = |id: ElementId, uncut: &Body, out: &mut Regenerated| -> Option<Body> {
        if !cut_targets.contains(&id) {
            return None;
        }
        let rows = cut::cuts_of(doc, id);
        if rows.is_empty() {
            return None;
        }
        let o = cut::apply_cuts_cached(kernel, id, uncut, &rows, &cutter_body, warn, cache);
        if kernel.is_none() && !o.issues.is_empty() {
            warn = false;
        }
        out.cut_issues.extend(o.issues);
        Some(o.body)
    };
    // Geometry joins (M5-5.2) apply before cuts; their warnings join the
    // cut warnings.
    let mut joiner = join::Joiner::new(doc, cache);
    for (id, body) in &bodies {
        let Some(e) = doc.get(*id) else { continue };
        let body = match e.body {
            ElementBody::Wall(_)
            | ElementBody::Floor(_)
            | ElementBody::Roof(_)
            | ElementBody::Ceiling(_) => {
                let joined = joiner.apply(kernel, *id, body, &cutter_body, &mut out.cut_issues);
                let base = joined.as_ref().unwrap_or(body);
                let shaped = cut_body(*id, base, &mut out)
                    .or(joined)
                    .unwrap_or_else(|| body.clone());
                apply_host_cuts(
                    kernel,
                    *id,
                    shaped,
                    &host_cuts,
                    &mut warned_host_cut,
                    &mut out.cut_issues,
                )
            }
            _ => body.clone(),
        };
        if e.geometry() != Some(&body) {
            out.updates.push((*id, body));
        }
    }
    for e in doc.elements() {
        let Some(f) = e.as_form() else { continue };
        let joined = joiner.apply(kernel, e.id, &f.body, &cutter_body, &mut out.cut_issues);
        let base = joined.as_ref().unwrap_or(&f.body);
        let new = cut_body(e.id, base, &mut out)
            .or(joined)
            .filter(|b| *b != f.body);
        if new != f.cut_body {
            out.cut_updates.push((e.id, new));
        }
    }
    out
}

/// `forms` host cuts of family instances (ADR 0013 §2.6) subtracted from
/// their host through `kernel`; without one they are skipped with one
/// `ferro.kernel.unavailable` warning.
fn apply_host_cuts(
    kernel: Option<&dyn Kernel>,
    host: ElementId,
    mut body: Body,
    cuts: &[(ElementId, Body)],
    warned: &mut bool,
    issues: &mut Vec<GenIssue>,
) -> Body {
    for (h, c) in cuts.iter().filter(|(h, _)| *h == host) {
        let Some(k) = kernel else {
            if !*warned {
                *warned = true;
                let e = crate::algo::KernelError::unavailable();
                issues.push(GenIssue::warning(
                    e.code,
                    "family host cuts are skipped without a geometry kernel",
                    *h,
                ));
            }
            return body;
        };
        match k.boolean(crate::algo::BooleanOp::Difference, &body, c) {
            Ok(r) => body = r.body,
            Err(e) => issues.push(GenIssue::warning(e.code, e.message, *h)),
        }
    }
    body
}

/// Replace an element's derived geometry (used by `ops::Transaction`).
pub fn set_geometry(e: &mut Element, body: Body) {
    match &mut e.body {
        ElementBody::Form(f) => f.body = body,
        ElementBody::Wall(w) => w.geometry = body,
        ElementBody::Floor(f) => f.geometry = body,
        ElementBody::Opening(o) => o.geometry = body,
        ElementBody::FamilyInstance(i) => i.geometry = body,
        ElementBody::Roof(r) => r.geometry = body,
        ElementBody::Ceiling(c) => c.geometry = body,
        ElementBody::Stair(s) => s.geometry = body,
        ElementBody::Railing(r) => r.geometry = body,
        ElementBody::Room(r) => r.geometry = body,
        ElementBody::RoomSeparationLine(l) => l.geometry = body,
        ElementBody::Column(c) => c.geometry = body,
        ElementBody::Beam(b) => b.geometry = body,
        ElementBody::Foundation(f) => f.geometry = body,
        ElementBody::MepCurve(c) => c.geometry = body,
        _ => {}
    }
}

/// Write a derived family instance placement (used by `ops::Transaction`).
pub fn set_instance_location(e: &mut Element, p: family_instance::InstanceLocation) {
    if let ElementBody::FamilyInstance(i) = &mut e.body {
        i.point = p.point;
        i.rotation = p.rotation;
        i.up = p.up;
        i.host = p.host;
    }
}

/// Plan point on the location curve at station `u` (mm) of any wall.
pub fn point_on_wall(lay: &WallLayout, u: f64) -> Option<Point2> {
    lay.station(u).map(|(p, _, _)| p)
}

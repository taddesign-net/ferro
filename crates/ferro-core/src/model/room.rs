//! Rooms and room separation lines (ADR 0015 §5, Revit `Room` and
//! `ModelCurve` in `OST_RoomSeparationLines`). A room stores only its
//! placement point; its boundary is derived each regeneration from the
//! room-bounding elements around the point, at the computation height, and
//! its volume is the boundary extruded to the upper limit. The `bounds`
//! relationship (`[room, element]`) is derived, never saved
//! ([`room_bounds`]). Lengths in mm, areas in mm², volumes in mm³.

use super::bim::WallTop;
use super::generate::{level_elevation, wall_layout, GenIssue};
use super::stair::top_elevation;
use super::{Category, Document, Element, ElementBody, ElementId, ParamValue};
use crate::geom::{predicates, Curve};
use crate::math::{tol, Length, Point2, Point3, Vec2};
use crate::topo::{Body, FaceSpec};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Parameter that makes an element bound rooms or not (Revit *Room
/// Bounding*); default true for walls, floors, roofs, ceilings, columns and
/// room separation lines.
pub const ROOM_BOUNDING: &str = "ferro.element.room_bounding";

/// Default room height when no upper limit is given (mm).
pub const DEFAULT_ROOM_HEIGHT: f64 = 3000.0;

/// Height above the room's base where boundaries are found (Revit's
/// default computation height, 4 ft ≈ 1200 mm), capped at half the room.
const COMPUTATION_HEIGHT: f64 = 1200.0;

/// Width of the strip drawn for a room separation line (mm).
const LINE_STRIP: f64 = 10.0;

/// A room: a placement point on its level (`Element::level_id`); name =
/// `Element::name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Room {
    /// Placement point in plan (mm).
    pub point: Point2,
    /// Base above the level (mm).
    #[serde(default)]
    pub base_offset: Length,
    /// Upper limit: a height above the base or a level plus offset.
    pub upper_limit: WallTop,
    /// Room number (Revit *Number*).
    #[serde(default)]
    pub number: String,
    /// Derived volume (regenerated): the boundary extruded from base to
    /// upper limit; empty when the room is not enclosed or redundant.
    #[serde(default)]
    pub geometry: Body,
}

/// A room separation line on its level (`Element::level_id`): one curve in
/// plan that bounds rooms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoomSeparationLine {
    /// The line or arc (z ignored).
    pub curve: Curve,
    /// Derived thin strip on the level, drawn in the viewport.
    #[serde(default)]
    pub geometry: Body,
}

/// The boundary of a room as regenerated.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomBoundary {
    /// Outer loop in plan, counter-clockwise (mm).
    pub outer: Vec<Point2>,
    /// Islands (free-standing columns, …), clockwise.
    pub holes: Vec<Vec<Point2>>,
    /// Elements whose boundary segments are on the loops (the derived
    /// `bounds` rows), in id order.
    pub bounding: Vec<ElementId>,
    /// Base and upper limit elevations (mm).
    pub z0: f64,
    pub z1: f64,
}

impl RoomBoundary {
    /// Net plan area (mm²).
    pub fn area(&self) -> f64 {
        let outer = predicates::signed_area2(&self.outer).abs() * 0.5;
        let holes: f64 = self
            .holes
            .iter()
            .map(|h| predicates::signed_area2(h).abs() * 0.5)
            .sum();
        outer - holes
    }

    /// Length of every loop (mm).
    pub fn perimeter(&self) -> f64 {
        std::iter::once(&self.outer)
            .chain(&self.holes)
            .map(|l| {
                (0..l.len())
                    .map(|i| l[i].distance_to(l[(i + 1) % l.len()]))
                    .sum::<f64>()
            })
            .sum()
    }

    /// Volume up to the upper limit (mm³).
    pub fn volume(&self) -> f64 {
        self.area() * (self.z1 - self.z0)
    }
}

/// `true` when `e` bounds rooms: its `ferro.element.room_bounding`
/// parameter, else true for walls, floors, roofs, ceilings, columns and
/// room separation lines.
pub fn is_room_bounding(e: &Element) -> bool {
    if let Some(ParamValue::Bool(b)) = e.param(ROOM_BOUNDING) {
        return *b;
    }
    matches!(
        e.category,
        Category::Walls
            | Category::Floors
            | Category::Roofs
            | Category::Ceilings
            | Category::Columns
            | Category::StructuralColumns
            | Category::RoomSeparationLines
    )
}

/// A boundary segment and the element it comes from.
type Segment = (Point2, Point2, ElementId);

/// Boundary segments at elevation `z` of every room-bounding element
/// whose vertical extent contains `z`: wall faces from the wall layout
/// (openings do not break a room), room separation lines on `level`, and
/// sections of other bounding geometry.
fn segments_at(
    doc: &Document,
    level: Option<ElementId>,
    z: f64,
    bodies: &BTreeMap<ElementId, Body>,
) -> Vec<Segment> {
    let mut out = Vec::new();
    for e in doc.elements() {
        if e.is_definition() || !is_room_bounding(e) {
            continue;
        }
        match &e.body {
            ElementBody::Wall(w) => {
                let Ok(lay) = wall_layout(doc, e, w) else {
                    continue;
                };
                if z < lay.z0 - tol::VERTEX_TOL || z > lay.z1 + tol::VERTEX_TOL {
                    continue;
                }
                let c: Vec<Point2> = w
                    .curve
                    .tessellate()
                    .iter()
                    .map(|p| Point2::new(p.x, p.y))
                    .collect();
                let ext = super::stair::offset_polyline(&c, lay.ext, false);
                let int = super::stair::offset_polyline(&c, lay.int, false);
                let mut ring: Vec<Point2> = ext.clone();
                ring.extend(int.iter().rev());
                push_ring(&mut out, &ring, e.id);
            }
            ElementBody::RoomSeparationLine(l) => {
                if e.level_id != level {
                    continue;
                }
                let pts: Vec<Point2> = l
                    .curve
                    .tessellate()
                    .iter()
                    .map(|p| Point2::new(p.x, p.y))
                    .collect();
                for w in pts.windows(2) {
                    out.push((w[0], w[1], e.id));
                }
            }
            ElementBody::Room(_) | ElementBody::Opening(_) => {}
            _ => {
                let Some(b) = bodies.get(&e.id).or(e.geometry()) else {
                    continue;
                };
                section(&mut out, b, z, e.id);
            }
        }
    }
    out.retain(|(a, b, _)| a.distance_to(*b) > tol::VERTEX_TOL);
    out
}

fn push_ring(out: &mut Vec<Segment>, ring: &[Point2], id: ElementId) {
    let n = ring.len();
    for i in 0..n {
        out.push((ring[i], ring[(i + 1) % n], id));
    }
}

/// Segments where the faces of `b` cross the horizontal plane at `z`.
fn section(out: &mut Vec<Segment>, b: &Body, z: f64, id: ElementId) {
    for f in b.face_ids() {
        let Ok(pts) = b.face_points(f) else { continue };
        let n = pts.len();
        let mut hits: Vec<Point2> = Vec::new();
        for i in 0..n {
            let (p, q) = (pts[i], pts[(i + 1) % n]);
            let (ap, aq) = (p.z >= z, q.z >= z);
            if ap != aq {
                let t = (z - p.z) / (q.z - p.z);
                hits.push(Point2::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t));
            }
        }
        if hits.len() < 2 {
            continue;
        }
        let a = hits[0];
        let far = hits
            .iter()
            .copied()
            .max_by(|x, y| x.distance_to(a).total_cmp(&y.distance_to(a)))
            .unwrap_or(a);
        let dir = far - a;
        hits.sort_by(|x, y| (*x - a).dot(dir).total_cmp(&(*y - a).dot(dir)));
        for pair in hits.chunks(2) {
            if let [x, y] = pair {
                out.push((*x, *y, id));
            }
        }
    }
}

/// Planar arrangement of segments: vertices merged within `VERTEX_TOL`,
/// segments split where they cross or touch, and the cycles of faces.
struct Arrangement {
    verts: Vec<Point2>,
    /// Half-edges `(from, to, source element)`; `i ^ 1` is the twin.
    half: Vec<(usize, usize, ElementId)>,
}

impl Arrangement {
    fn new(segs: &[Segment]) -> Arrangement {
        let mut cuts: Vec<Vec<f64>> = vec![vec![0.0, 1.0]; segs.len()];
        for i in 0..segs.len() {
            for j in i + 1..segs.len() {
                let (a, b, _) = segs[i];
                let (c, d, _) = segs[j];
                for (t, u) in intersections(a, b, c, d) {
                    cuts[i].push(t);
                    cuts[j].push(u);
                }
            }
        }
        let mut arr = Arrangement {
            verts: Vec::new(),
            half: Vec::new(),
        };
        let mut seen: std::collections::BTreeSet<(usize, usize)> = Default::default();
        for (i, (a, b, id)) in segs.iter().enumerate() {
            let mut ts = cuts[i].clone();
            ts.sort_by(f64::total_cmp);
            let mut prev: Option<usize> = None;
            for t in ts {
                let v = arr.vertex(*a + (*b - *a) * t);
                if let Some(p) = prev {
                    let key = (p.min(v), p.max(v));
                    if p != v && seen.insert(key) {
                        arr.half.push((p, v, *id));
                        arr.half.push((v, p, *id));
                    }
                }
                prev = Some(v);
            }
        }
        arr
    }

    fn vertex(&mut self, p: Point2) -> usize {
        if let Some(i) = self
            .verts
            .iter()
            .position(|q| q.distance_to(p) <= tol::VERTEX_TOL)
        {
            return i;
        }
        self.verts.push(p);
        self.verts.len() - 1
    }

    /// Every face cycle as half-edge indices; bounded faces run
    /// counter-clockwise.
    fn cycles(&self) -> Vec<Vec<usize>> {
        let nv = self.verts.len();
        let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for (h, (from, _, _)) in self.half.iter().enumerate() {
            out_edges[*from].push(h);
        }
        let angle = |h: usize| {
            let (f, t, _) = self.half[h];
            let d = self.verts[t] - self.verts[f];
            d.y.atan2(d.x)
        };
        for v in &mut out_edges {
            v.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)).then(a.cmp(b)));
        }
        // next(h): at h's end, the outgoing edge just clockwise of h's twin.
        let next = |h: usize| -> usize {
            let twin = h ^ 1;
            let (_, to, _) = self.half[h];
            let list = &out_edges[to];
            let pos = list.iter().position(|x| *x == twin).unwrap_or(0);
            list[(pos + list.len() - 1) % list.len()]
        };
        let mut used = vec![false; self.half.len()];
        let mut cycles = Vec::new();
        for start in 0..self.half.len() {
            if used[start] {
                continue;
            }
            let mut c = Vec::new();
            let mut h = start;
            while !used[h] {
                used[h] = true;
                c.push(h);
                h = next(h);
            }
            cycles.push(c);
        }
        cycles
    }

    fn points(&self, c: &[usize]) -> Vec<Point2> {
        c.iter().map(|h| self.verts[self.half[*h].0]).collect()
    }
}

/// Parameters along `ab` and `cd` where the segments meet (crossing,
/// touching within `VERTEX_TOL`, or overlapping: both overlap ends).
fn intersections(a: Point2, b: Point2, c: Point2, d: Point2) -> Vec<(f64, f64)> {
    let r = b - a;
    let s = d - c;
    let (lr, ls) = (r.length(), s.length());
    if lr <= 0.0 || ls <= 0.0 {
        return Vec::new();
    }
    let param = |p: Point2, o: Point2, v: Vec2, l: f64| (p - o).dot(v) / (l * l);
    let dist = |p: Point2, o: Point2, v: Vec2, l: f64| {
        let t = param(p, o, v, l).clamp(0.0, 1.0);
        p.distance_to(o + v * t)
    };
    let den = r.perp_dot(s);
    let mut out = Vec::new();
    if den.abs() > 1e-12 * lr * ls {
        let t = (c - a).perp_dot(s) / den;
        let u = (c - a).perp_dot(r) / den;
        let (et, eu) = (tol::VERTEX_TOL / lr, tol::VERTEX_TOL / ls);
        if t >= -et && t <= 1.0 + et && u >= -eu && u <= 1.0 + eu {
            out.push((t.clamp(0.0, 1.0), u.clamp(0.0, 1.0)));
            return out;
        }
    }
    // Parallel or near misses: endpoints lying on the other segment.
    for (p, on_ab) in [(c, true), (d, true), (a, false), (b, false)] {
        if on_ab {
            if dist(p, a, r, lr) <= tol::VERTEX_TOL {
                out.push((
                    param(p, a, r, lr).clamp(0.0, 1.0),
                    param(p, c, s, ls).clamp(0.0, 1.0),
                ));
            }
        } else if dist(p, c, s, ls) <= tol::VERTEX_TOL {
            out.push((
                param(p, a, r, lr).clamp(0.0, 1.0),
                param(p, c, s, ls).clamp(0.0, 1.0),
            ));
        }
    }
    out
}

/// Remove back-and-forth spikes (a dangling segment walked out and back).
fn remove_spikes(pts: &mut Vec<Point2>) {
    let mut changed = true;
    while changed && pts.len() >= 3 {
        changed = false;
        let n = pts.len();
        for i in 0..n {
            let (p, q) = (pts[(i + n - 1) % n], pts[(i + 1) % n]);
            if p.distance_to(q) <= tol::VERTEX_TOL {
                let (lo, hi) = if (i + 1) % n > i { (i, i + 1) } else { (i, 0) };
                pts.remove(hi.max(lo));
                pts.remove(hi.min(lo));
                changed = true;
                break;
            }
        }
    }
    // Edges shorter than SHORT_CURVE_TOL (D-06).
    let mut i = 0;
    while pts.len() > 3 && i < pts.len() {
        let n = pts.len();
        if pts[i].distance_to(pts[(i + 1) % n]) < tol::SHORT_CURVE_TOL {
            pts.remove((i + 1) % n);
        } else {
            i += 1;
        }
    }
    // Collinear vertices.
    let mut i = 0;
    while pts.len() > 3 && i < pts.len() {
        let n = pts.len();
        let (p, c, q) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        let d = q - p;
        let l = d.length();
        let off = if l > 0.0 {
            (c - p).perp_dot(d).abs() / l
        } else {
            0.0
        };
        let between = (c - p).dot(d) >= 0.0 && (c - q).dot(d) <= 0.0;
        if off <= tol::VERTEX_TOL * 0.1 && between {
            pts.remove(i);
        } else {
            i += 1;
        }
    }
}

/// Outcome of finding a room's boundary.
#[derive(Debug, Clone, PartialEq)]
pub enum RoomResult {
    Enclosed(RoomBoundary),
    /// No closed boundary around the point.
    NotEnclosed,
}

/// Find the boundary of a room around its point. `bodies` are freshly
/// regenerated element bodies (elements missing from it use their stored
/// geometry).
pub fn room_boundary(
    doc: &Document,
    e: &Element,
    room: &Room,
    bodies: &BTreeMap<ElementId, Body>,
) -> RoomResult {
    let z0 = level_elevation(doc, e.level_id) + room.base_offset.mm();
    let z1 = top_elevation(doc, z0, &room.upper_limit);
    if z1 - z0 < tol::SHORT_CURVE_TOL {
        return RoomResult::NotEnclosed;
    }
    let zc = z0 + COMPUTATION_HEIGHT.min((z1 - z0) * 0.5);
    let segs = segments_at(doc, e.level_id, zc, bodies);
    let arr = Arrangement::new(&segs);
    let cycles = arr.cycles();
    let area = |c: &[usize]| predicates::signed_area2(&arr.points(c)) * 0.5;
    let p = room.point;
    let outer = cycles
        .iter()
        .filter(|c| area(c) > tol::VERTEX_TOL)
        .filter(|c| predicates::point_in_polygon(p, &arr.points(c)))
        .min_by(|a, b| area(a).total_cmp(&area(b)));
    let Some(outer) = outer else {
        return RoomResult::NotEnclosed;
    };
    let outer_pts = arr.points(outer);
    let mut bounding: Vec<ElementId> = outer.iter().map(|h| arr.half[*h].2).collect();
    let mut holes = Vec::new();
    for c in &cycles {
        if area(c) >= -tol::VERTEX_TOL {
            continue;
        }
        let pts = arr.points(c);
        let inside = pts
            .iter()
            .all(|q| predicates::point_in_polygon(*q, &outer_pts))
            && !pts.iter().any(|q| {
                outer_pts
                    .iter()
                    .any(|o| o.distance_to(*q) <= tol::VERTEX_TOL)
            });
        if inside && !predicates::point_in_polygon(p, &pts) {
            bounding.extend(c.iter().map(|h| arr.half[*h].2));
            let mut h = pts;
            remove_spikes(&mut h);
            if h.len() >= 3 {
                holes.push(h);
            }
        }
    }
    let mut outer_pts = outer_pts;
    remove_spikes(&mut outer_pts);
    if outer_pts.len() < 3 {
        return RoomResult::NotEnclosed;
    }
    bounding.sort();
    bounding.dedup();
    RoomResult::Enclosed(RoomBoundary {
        outer: outer_pts,
        holes,
        bounding,
        z0,
        z1,
    })
}

/// The room's volume body: the boundary extruded from `z0` to `z1`, holes
/// included.
fn boundary_body(b: &RoomBoundary) -> Result<Body, crate::topo::TopoError> {
    let mut body = Body::default();
    let mut specs = Vec::new();
    let mut rings: Vec<(Vec<crate::topo::VertexId>, Vec<crate::topo::VertexId>)> = Vec::new();
    let mut loops: Vec<Vec<Point2>> = vec![b.outer.clone()];
    loops.extend(b.holes.iter().map(|h| {
        let mut h = h.clone();
        if predicates::signed_area2(&h) > 0.0 {
            h.reverse();
        }
        h
    }));
    for l in &loops {
        let bottom: Vec<_> = l
            .iter()
            .map(|p| body.add_vertex(Point3::new(p.x, p.y, b.z0)))
            .collect();
        let top: Vec<_> = l
            .iter()
            .map(|p| body.add_vertex(Point3::new(p.x, p.y, b.z1)))
            .collect();
        rings.push((bottom, top));
    }
    let mut floor = FaceSpec::new(rings[0].0.iter().rev().copied().collect());
    floor.holes = rings[1..]
        .iter()
        .map(|r| r.0.iter().rev().copied().collect())
        .collect();
    let mut ceiling = FaceSpec::new(rings[0].1.clone());
    ceiling.holes = rings[1..].iter().map(|r| r.1.clone()).collect();
    specs.push(floor);
    specs.push(ceiling);
    for (bottom, top) in &rings {
        let n = bottom.len();
        for i in 0..n {
            let j = (i + 1) % n;
            specs.push(FaceSpec::new(vec![bottom[i], bottom[j], top[j], top[i]]));
        }
    }
    let v = body.vertex_map();
    body.rebuild(v, specs)?;
    Ok(body)
}

/// Strip body of a room separation line on its level.
fn line_body(doc: &Document, e: &Element, l: &RoomSeparationLine) -> Body {
    let z = level_elevation(doc, e.level_id);
    let pts: Vec<Point2> = l
        .curve
        .tessellate()
        .iter()
        .map(|p| Point2::new(p.x, p.y))
        .collect();
    let left = super::stair::offset_polyline(&pts, LINE_STRIP * 0.5, false);
    let right = super::stair::offset_polyline(&pts, -LINE_STRIP * 0.5, false);
    let mut points: Vec<Point3> = right.iter().map(|p| Point3::new(p.x, p.y, z)).collect();
    points.extend(left.iter().rev().map(|p| Point3::new(p.x, p.y, z)));
    let face: Vec<usize> = (0..points.len()).collect();
    Body::from_polygons(&points, &[face])
        .map(|(b, _)| b)
        .unwrap_or_default()
}

/// Regenerate every room and room separation line of `doc` into `bodies`
/// (after every other element, whose new bodies rooms read). A room that
/// is not enclosed warns `ferro.room.not_enclosed`; a second room in the
/// same region warns `ferro.room.redundant`; both keep no volume.
pub(crate) fn generate_rooms(
    doc: &Document,
    bodies: &mut BTreeMap<ElementId, Body>,
    issues: &mut Vec<GenIssue>,
) {
    for e in doc.elements() {
        if let ElementBody::RoomSeparationLine(l) = &e.body {
            bodies.insert(e.id, line_body(doc, e, l));
        }
    }
    let mut taken: Vec<(Vec<Point2>, f64, ElementId)> = Vec::new();
    for e in doc.elements() {
        let ElementBody::Room(r) = &e.body else {
            continue;
        };
        let body = match room_boundary(doc, e, r, bodies) {
            RoomResult::NotEnclosed => {
                issues.push(GenIssue::warning(
                    "ferro.room.not_enclosed",
                    format!("{} is not in a properly enclosed region", e.label()),
                    e.id,
                ));
                Body::default()
            }
            RoomResult::Enclosed(b) => {
                let level_z = b.z0;
                let same = taken.iter().find(|(o, z, _)| {
                    (z - level_z).abs() <= tol::VERTEX_TOL
                        && o.len() == b.outer.len()
                        && predicates::point_in_polygon(r.point, o)
                        && super::stair::centroid(o)
                            .zip(super::stair::centroid(&b.outer))
                            .is_some_and(|(p, q)| p.distance_to(q) <= tol::VERTEX_TOL)
                });
                if let Some((_, _, first)) = same {
                    issues.push(GenIssue::warning(
                        "ferro.room.redundant",
                        format!("{} is in the same region as room {first}", e.label()),
                        e.id,
                    ));
                    Body::default()
                } else {
                    taken.push((b.outer.clone(), level_z, e.id));
                    boundary_body(&b).unwrap_or_default()
                }
            }
        };
        bodies.insert(e.id, body);
    }
}

/// The derived `bounds` relationship of a room: the elements on its
/// boundary, in id order (empty when not enclosed).
pub fn room_bounds(doc: &Document, room: ElementId) -> Vec<ElementId> {
    room_boundary_of(doc, room)
        .map(|b| b.bounding)
        .unwrap_or_default()
}

/// The regenerated boundary of a room from the document's stored
/// geometry; `None` when not a room or not enclosed.
pub fn room_boundary_of(doc: &Document, room: ElementId) -> Option<RoomBoundary> {
    let e = doc.get(room)?;
    let ElementBody::Room(r) = &e.body else {
        return None;
    };
    match room_boundary(doc, e, r, &BTreeMap::new()) {
        RoomResult::Enclosed(b) => Some(b),
        RoomResult::NotEnclosed => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(a: (f64, f64), b: (f64, f64)) -> Segment {
        (Point2::new(a.0, a.1), Point2::new(b.0, b.1), ElementId(1))
    }

    #[test]
    fn arrangement_finds_the_faces_of_crossing_lines() {
        // A square crossed by its two mid lines: 4 bounded faces.
        let s = vec![
            seg((0.0, 0.0), (10.0, 0.0)),
            seg((10.0, 0.0), (10.0, 10.0)),
            seg((10.0, 10.0), (0.0, 10.0)),
            seg((0.0, 10.0), (0.0, 0.0)),
            seg((5.0, -2.0), (5.0, 12.0)),
            seg((-2.0, 5.0), (12.0, 5.0)),
        ];
        let arr = Arrangement::new(&s);
        let bounded: Vec<f64> = arr
            .cycles()
            .iter()
            .map(|c| predicates::signed_area2(&arr.points(c)) * 0.5)
            .filter(|a| *a > 0.0)
            .collect();
        assert_eq!(bounded.len(), 4);
        assert!(bounded.iter().all(|a| (a - 25.0).abs() < 1e-9));
    }

    #[test]
    fn segments_meeting_within_tolerance_join() {
        for (gap, joined) in [(0.005, true), (0.01, true), (0.02, false)] {
            let s = vec![
                seg((0.0, 0.0), (10.0, 0.0)),
                seg((10.0, 0.0), (10.0, 10.0)),
                seg((10.0, 10.0), (0.0, 10.0)),
                seg((0.0, 10.0), (0.0, gap)),
            ];
            let arr = Arrangement::new(&s);
            let closed = arr
                .cycles()
                .iter()
                .any(|c| predicates::signed_area2(&arr.points(c)) > 0.0);
            assert_eq!(closed, joined, "gap {gap}");
        }
    }

    #[test]
    fn spikes_and_collinear_points_are_removed() {
        let mut p = vec![
            Point2::new(0.0, 0.0),
            Point2::new(5.0, 0.0),
            Point2::new(10.0, 0.0),
            Point2::new(10.0, 10.0),
            Point2::new(5.0, 10.0),
            Point2::new(5.0, 7.0),
            Point2::new(5.0, 10.0),
            Point2::new(0.0, 10.0),
        ];
        remove_spikes(&mut p);
        assert_eq!(p.len(), 4);
    }
}

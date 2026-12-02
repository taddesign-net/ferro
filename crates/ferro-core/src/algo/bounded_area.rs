//! The area bounded by curves around a point (ADR 0012 §10 `floor.pick_walls`,
//! Revit pick walls): the curves are split at their intersections into a
//! planar graph, dangling pieces removed, faces traced, and the smallest
//! face around the point returned with the islands inside it as holes.
//! Inside tests use the exact predicates (D-53). Lengths in mm.

use super::intersect::{intersect_curve_curve, CurveIntersection};
use super::split::split_curve;
use crate::geom::{predicates, Curve, CurveLoop, GeomError, Plane, TessellationSpec};
use crate::math::{tol, Point2, Point3};

/// A closed area found by [`bounded_area`].
#[derive(Debug, Clone, PartialEq)]
pub struct BoundedArea {
    /// The boundary, counter-clockwise seen from the plane normal.
    pub outer: CurveLoop,
    /// Closed islands inside the boundary, clockwise.
    pub holes: Vec<CurveLoop>,
}

/// The smallest area bounded by `curves` (all in `plane`) that contains
/// `point` (projected onto the plane), or `None` when no closed area does.
/// Curves may cross, touch, overlap or dangle; arcs and NURBS are kept
/// exact in the result.
///
/// Fails with `NotPlanar` when a curve leaves the plane.
pub fn bounded_area(
    curves: &[Curve],
    plane: &Plane,
    point: Point3,
) -> Result<Option<BoundedArea>, GeomError> {
    if curves
        .iter()
        .any(|c| !super::construct::curve_in_plane(c, plane))
    {
        return Err(GeomError::NotPlanar);
    }
    let pieces = pieces(curves)?;
    let mut graph = Graph::build(pieces, plane);
    graph.prune();
    let faces = graph.faces();
    let local =
        |pts: &[Point3]| -> Vec<Point2> { pts.iter().map(|p| plane.to_local(*p)).collect() };
    let at = plane.to_local(point);
    let mut best: Option<(f64, usize)> = None;
    let polys: Vec<Vec<Point2>> = faces.iter().map(|f| local(&graph.polygon(f))).collect();
    for (i, poly) in polys.iter().enumerate() {
        let area = 0.5 * predicates::signed_area2(poly);
        if area > 0.0 && predicates::point_in_polygon(at, poly) && best.is_none_or(|b| area < b.0) {
            best = Some((area, i));
        }
    }
    let Some((_, chosen)) = best else {
        return Ok(None);
    };
    let comp = graph.component(&faces[chosen]);
    // Islands: the outer boundaries (clockwise faces) of other components
    // inside the chosen face, not nested in another island.
    let mut islands: Vec<usize> = Vec::new();
    for (i, poly) in polys.iter().enumerate() {
        if i == chosen
            || predicates::signed_area2(poly) >= 0.0
            || graph.component(&faces[i]) == comp
        {
            continue;
        }
        if poly
            .iter()
            .all(|p| predicates::point_in_polygon(*p, &polys[chosen]))
        {
            islands.push(i);
        }
    }
    let nested = |i: usize| {
        islands.iter().any(|j| {
            *j != i
                && polys[i]
                    .iter()
                    .all(|p| predicates::point_in_polygon(*p, &polys[*j]))
        })
    };
    let holes: Vec<CurveLoop> = islands
        .iter()
        .filter(|i| !nested(**i))
        .map(|i| CurveLoop::from_curves(graph.curves(&faces[*i])))
        .collect::<Result<_, _>>()?;
    Ok(Some(BoundedArea {
        outer: CurveLoop::from_curves(graph.curves(&faces[chosen]))?,
        holes,
    }))
}

/// The curves split at every intersection with the others; closed curves
/// are also split in two so each piece has distinct ends. Coincident pieces
/// count once.
fn pieces(curves: &[Curve]) -> Result<Vec<Curve>, GeomError> {
    let mut out: Vec<Curve> = Vec::new();
    for (i, c) in curves.iter().enumerate() {
        let mut ts: Vec<f64> = Vec::new();
        for (j, d) in curves.iter().enumerate() {
            if i == j {
                continue;
            }
            for x in intersect_curve_curve(c, d) {
                match x {
                    CurveIntersection::Crossing { t_a, .. }
                    | CurveIntersection::Tangent { t_a, .. } => ts.push(t_a),
                    CurveIntersection::Overlap { a, .. } => ts.extend([a.0, a.1]),
                }
            }
        }
        if c.is_closed() {
            ts.extend([0.0, 0.5]);
        }
        let closed = c.is_closed();
        ts.retain(|t| {
            closed
                || (c.length_between(0.0, *t) > tol::VERTEX_TOL
                    && c.length_between(*t, 1.0) > tol::VERTEX_TOL)
        });
        ts.sort_by(f64::total_cmp);
        let mut kept: Vec<f64> = Vec::new();
        for t in ts {
            if kept
                .last()
                .is_none_or(|p| c.length_between(*p, t) > tol::VERTEX_TOL)
            {
                kept.push(t);
            }
        }
        if closed {
            // Split at 0 by rotating the seam: pieces between consecutive cuts.
            kept.retain(|t| *t > tol::PARAM_TOL);
            kept.insert(0, 0.0);
            kept.push(1.0);
            for w in kept.windows(2) {
                if c.length_between(w[0], w[1]) > tol::VERTEX_TOL {
                    out.push(c.sub_curve(w[0], w[1])?);
                }
            }
        } else {
            for p in split_curve(c, &kept)? {
                out.push(p.curve);
            }
        }
    }
    let mut unique: Vec<Curve> = Vec::new();
    for p in out {
        let same = |q: &Curve| {
            let mid = p.point_at(0.5);
            ((q.start().is_almost_equal(p.start()) && q.end().is_almost_equal(p.end()))
                || (q.start().is_almost_equal(p.end()) && q.end().is_almost_equal(p.start())))
                && q.closest_point(mid).is_almost_equal(mid)
        };
        if !unique.iter().any(same) {
            unique.push(p);
        }
    }
    Ok(unique)
}

/// Half-edge `2e` runs along piece `e`, `2e + 1` against it.
struct Graph {
    pieces: Vec<Curve>,
    /// Start and end vertex of each piece.
    ends: Vec<(usize, usize)>,
    alive: Vec<bool>,
    /// Outgoing half-edges per vertex, counter-clockwise.
    around: Vec<Vec<usize>>,
    plane: Plane,
}

impl Graph {
    fn build(pieces: Vec<Curve>, plane: &Plane) -> Graph {
        let mut verts: Vec<Point3> = Vec::new();
        let mut vid = |p: Point3| match verts.iter().position(|q| q.is_almost_equal(p)) {
            Some(i) => i,
            None => {
                verts.push(p);
                verts.len() - 1
            }
        };
        let ends: Vec<(usize, usize)> = pieces
            .iter()
            .map(|c| (vid(c.start()), vid(c.end())))
            .collect();
        let alive = ends.iter().map(|(a, b)| a != b).collect();
        let n = verts.len();
        Graph {
            pieces,
            ends,
            alive,
            around: vec![Vec::new(); n],
            plane: *plane,
        }
    }

    /// Removes pieces with a free end until none is left, then sorts the
    /// outgoing half-edges at each vertex.
    fn prune(&mut self) {
        loop {
            let mut degree = vec![0usize; self.around.len()];
            for (e, (a, b)) in self.ends.iter().enumerate() {
                if self.alive[e] {
                    degree[*a] += 1;
                    degree[*b] += 1;
                }
            }
            let mut changed = false;
            for (e, (a, b)) in self.ends.iter().enumerate() {
                if self.alive[e] && (degree[*a] < 2 || degree[*b] < 2) {
                    self.alive[e] = false;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for v in &mut self.around {
            v.clear();
        }
        for (e, (a, b)) in self.ends.iter().enumerate() {
            if self.alive[e] {
                self.around[*a].push(2 * e);
                self.around[*b].push(2 * e + 1);
            }
        }
        let keys: Vec<Vec<(f64, f64)>> = self
            .around
            .iter()
            .map(|hs| hs.iter().map(|h| self.departure(*h)).collect())
            .collect();
        for (v, hs) in self.around.iter_mut().enumerate() {
            let mut order: Vec<usize> = (0..hs.len()).collect();
            order.sort_by(|i, j| {
                let (a, b) = (keys[v][*i], keys[v][*j]);
                a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
            });
            *hs = order.iter().map(|i| hs[*i]).collect();
        }
    }

    fn curve(&self, h: usize) -> Curve {
        let c = &self.pieces[h / 2];
        if h.is_multiple_of(2) {
            c.clone()
        } else {
            c.reversed()
        }
    }

    fn head(&self, h: usize) -> usize {
        let (a, b) = self.ends[h / 2];
        if h.is_multiple_of(2) {
            b
        } else {
            a
        }
    }

    /// Departure angle in the plane and signed curvature (left positive)
    /// of a half-edge at its start.
    fn departure(&self, h: usize) -> (f64, f64) {
        let c = self.curve(h);
        let d = c.derivatives_at(0.0, 2);
        let (x, y) = (self.plane.x_axis().as_vec(), self.plane.y_axis().as_vec());
        let (u, v) = (d[0].dot(x), d[0].dot(y));
        let s = u.hypot(v).max(f64::MIN_POSITIVE);
        let k = (u * d[1].dot(y) - v * d[1].dot(x)) / (s * s * s);
        (v.atan2(u), k)
    }

    /// Every face cycle, each half-edge used once; a face lies to the left
    /// of its half-edges.
    fn faces(&self) -> Vec<Vec<usize>> {
        let mut used = vec![false; 2 * self.pieces.len()];
        let mut out = Vec::new();
        for start in 0..used.len() {
            if used[start] || !self.alive[start / 2] {
                continue;
            }
            let mut face = Vec::new();
            let mut h = start;
            while !used[h] {
                used[h] = true;
                face.push(h);
                let v = self.head(h);
                let twin = h ^ 1;
                let hs = &self.around[v];
                let Some(k) = hs.iter().position(|x| *x == twin) else {
                    break;
                };
                h = hs[(k + hs.len() - 1) % hs.len()];
            }
            out.push(face);
        }
        out
    }

    fn curves(&self, face: &[usize]) -> Vec<Curve> {
        face.iter().map(|h| self.curve(*h)).collect()
    }

    fn polygon(&self, face: &[usize]) -> Vec<Point3> {
        let mut pts = Vec::new();
        for h in face {
            let p = self.curve(*h).tessellate_with(&TessellationSpec::FACET);
            pts.extend_from_slice(&p[..p.len() - 1]);
        }
        pts
    }

    /// Smallest vertex index reachable from the face's first vertex.
    fn component(&self, face: &[usize]) -> usize {
        let n = self.around.len();
        let mut seen = vec![false; n];
        let start = self.ends[face[0] / 2].0;
        let mut stack = vec![start];
        let mut min = start;
        while let Some(v) = stack.pop() {
            if seen[v] {
                continue;
            }
            seen[v] = true;
            min = min.min(v);
            for h in &self.around[v] {
                stack.push(self.head(*h));
            }
        }
        min
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line};
    use crate::math::{Angle, Transform, UnitVec3, Vec3};

    fn frames() -> Vec<Transform> {
        let mut v = Vec::new();
        for far in [0.0, 5.0e6] {
            for deg in [0.0, 30.0, 45.0] {
                v.push(
                    Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                        .then(&Transform::translation(Vec3::new(far, far, 3000.0))),
                );
            }
        }
        v
    }

    fn seg(f: &Transform, a: (f64, f64), b: (f64, f64)) -> Curve {
        Curve::Line(
            Line::from_points(
                f.apply(Point3::new(a.0, a.1, 0.0)),
                f.apply(Point3::new(b.0, b.1, 0.0)),
            )
            .unwrap(),
        )
    }

    /// Wall faces of two rooms side by side with overshooting ends and a
    /// dangling stub, plus a column box inside the left room.
    fn plan(f: &Transform) -> Vec<Curve> {
        vec![
            seg(f, (-200.0, 0.0), (8200.0, 0.0)),
            seg(f, (-200.0, 4000.0), (8200.0, 4000.0)),
            seg(f, (0.0, -200.0), (0.0, 4200.0)),
            seg(f, (4000.0, -200.0), (4000.0, 4200.0)),
            seg(f, (8000.0, -200.0), (8000.0, 4200.0)),
            seg(f, (4000.0, 2000.0), (5000.0, 2000.0)),
            seg(f, (1000.0, 1000.0), (1500.0, 1000.0)),
            seg(f, (1500.0, 1000.0), (1500.0, 1500.0)),
            seg(f, (1500.0, 1500.0), (1000.0, 1500.0)),
            seg(f, (1000.0, 1500.0), (1000.0, 1000.0)),
        ]
    }

    #[test]
    fn picks_the_room_around_the_point_with_its_island() {
        for f in frames() {
            let plane = Plane::from_origin_normal(f.apply(Point3::ORIGIN), UnitVec3::Z);
            let curves = plan(&f);
            let left = bounded_area(&curves, &plane, f.apply(Point3::new(3000.0, 3000.0, 0.0)))
                .unwrap()
                .unwrap();
            assert!(tol::eq_len(left.outer.signed_area(&plane), 16.0e6));
            assert_eq!(left.holes.len(), 1);
            assert!(tol::eq_len(left.holes[0].signed_area(&plane).abs(), 0.25e6));
            let right = bounded_area(&curves, &plane, f.apply(Point3::new(6000.0, 3000.0, 0.0)))
                .unwrap()
                .unwrap();
            assert!(tol::eq_len(right.outer.signed_area(&plane), 16.0e6));
            assert!(right.holes.is_empty());
            let column = bounded_area(&curves, &plane, f.apply(Point3::new(1200.0, 1200.0, 0.0)))
                .unwrap()
                .unwrap();
            assert!(tol::eq_len(column.outer.signed_area(&plane), 0.25e6));
            assert!(
                bounded_area(&curves, &plane, f.apply(Point3::new(9000.0, 3000.0, 0.0)))
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[test]
    fn arcs_and_circles_bound_areas() {
        let plane = Plane::XY;
        let half = Curve::Arc(
            Arc::from_center(Plane::XY, 2000.0, Angle::ZERO, Angle::from_deg(180.0)).unwrap(),
        );
        let base = Curve::Line(
            Line::from_points(
                Point3::new(-2500.0, 0.0, 0.0),
                Point3::new(2500.0, 0.0, 0.0),
            )
            .unwrap(),
        );
        let a = bounded_area(&[half, base], &plane, Point3::new(0.0, 500.0, 0.0))
            .unwrap()
            .unwrap();
        let exact = std::f64::consts::PI * 2000.0f64.powi(2) / 2.0;
        assert!((a.outer.signed_area(&plane) - exact).abs() < 5e-3 * exact);
        assert!(a.outer.curves().iter().any(|c| matches!(c, Curve::Arc(_))));
        let circle = Curve::Arc(Arc::circle(Plane::XY, 1000.0).unwrap());
        let c = bounded_area(&[circle], &plane, Point3::ORIGIN)
            .unwrap()
            .unwrap();
        assert_eq!(c.outer.curves().len(), 2);
        let up =
            Curve::Line(Line::from_points(Point3::ORIGIN, Point3::new(0.0, 0.0, 100.0)).unwrap());
        assert_eq!(
            bounded_area(&[up], &plane, Point3::ORIGIN),
            Err(GeomError::NotPlanar)
        );
    }

    #[test]
    fn gaps_at_the_tolerance_edge() {
        let f = Transform::IDENTITY;
        let mut closed = vec![
            seg(&f, (0.0, 0.0), (1000.0, 0.0)),
            seg(&f, (1000.0, 0.0), (1000.0, 1000.0)),
            seg(&f, (1000.0, 1000.0), (0.0, 1000.0)),
        ];
        let mut open = closed.clone();
        closed.push(seg(&f, (0.0, 1000.0), (0.0, 0.005)));
        open.push(seg(&f, (0.0, 1000.0), (0.0, 0.015)));
        let p = Point3::new(500.0, 500.0, 0.0);
        assert!(bounded_area(&closed, &Plane::XY, p).unwrap().is_some());
        assert!(bounded_area(&open, &Plane::XY, p).unwrap().is_none());
    }
}

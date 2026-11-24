//! Sloped slabs (ADR 0015 §5): the slope of a floor or ceiling, and the
//! solids that floors, ceilings and roofs regenerate into. Every solid here
//! has vertical sides over a plan outline, with planar top and bottom
//! surfaces given as height planes. Lengths in mm, angles in radians.

use crate::geom::predicates::signed_area2;
use crate::math::{tol, Angle, Point2, Point3, Vec2};
use crate::topo::{Body, FaceSpec, TopoError, VertexId};
use serde::{Deserialize, Serialize};

/// Steepest slope a floor, ceiling or roof edge may have: 89° in radians.
pub const MAX_SLOPE: f64 = 89.0 * std::f64::consts::PI / 180.0;

/// Slope of a floor or ceiling (Revit slope arrow on an edge): the outline
/// edge `edge` (from point `edge` to the next) stays at the element's
/// height, and the surface rises at `angle` (radians) away from it, into
/// the outline; a negative angle falls.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Slope {
    pub edge: usize,
    pub angle: Angle,
}

/// A non-vertical plane as a height function `z = a·x + b·y + c` (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeightPlane {
    pub a: f64,
    pub b: f64,
    pub c: f64,
}

impl HeightPlane {
    /// The horizontal plane at height `z` (mm).
    pub fn flat(z: f64) -> HeightPlane {
        HeightPlane {
            a: 0.0,
            b: 0.0,
            c: z,
        }
    }

    /// The plane through the line `a → b` at height `z`, rising at `angle`
    /// (radians) towards the unit plan direction `inward`.
    pub fn rising_from(a: Point2, z: f64, angle: f64, inward: Vec2) -> HeightPlane {
        let t = angle.tan();
        HeightPlane {
            a: t * inward.x,
            b: t * inward.y,
            c: z - t * (a.x * inward.x + a.y * inward.y),
        }
    }

    /// Height of the plane above plan point `p` (mm).
    pub fn z(&self, p: Point2) -> f64 {
        self.a * p.x + self.b * p.y + self.c
    }

    /// The same plane moved up by `dz` (mm).
    pub fn shifted(&self, dz: f64) -> HeightPlane {
        HeightPlane {
            c: self.c + dz,
            ..*self
        }
    }

    /// Vertical distance between two surfaces `t` (mm) apart measured
    /// square to this plane.
    pub fn vertical_thickness(&self, t: f64) -> f64 {
        t * (1.0 + self.a * self.a + self.b * self.b).sqrt()
    }

    /// `true` when both planes are the same within tolerance.
    pub fn same_as(&self, o: &HeightPlane) -> bool {
        (self.a - o.a).abs() <= tol::ANGLE_TOL
            && (self.b - o.b).abs() <= tol::ANGLE_TOL
            && (self.c - o.c).abs() <= tol::VERTEX_TOL
    }
}

/// Unit direction from the edge `a → b` into the outline whose signed
/// area is `area2` (twice the area, positive = counter-clockwise).
pub fn inward_normal(a: Point2, b: Point2, area2: f64) -> Option<Vec2> {
    let d = b - a;
    let len = d.length();
    if len < tol::SHORT_CURVE_TOL {
        return None;
    }
    let d = d * (1.0 / len);
    Some(if area2 > 0.0 {
        Vec2::new(-d.y, d.x)
    } else {
        Vec2::new(d.y, -d.x)
    })
}

impl Slope {
    /// The sloped plane of an outline whose edge `edge` stays at height `z`
    /// (mm). Fails with `code` when the edge does not exist or is shorter
    /// than `SHORT_CURVE_TOL`, and with `ferro.geom.degenerate` when the
    /// angle is not finite or steeper than [`MAX_SLOPE`].
    pub fn plane(
        &self,
        outer: &[Point2],
        z: f64,
        code: &'static str,
    ) -> Result<HeightPlane, (&'static str, String)> {
        let a = self.angle.rad();
        if !a.is_finite() || a.abs() > MAX_SLOPE {
            return Err((
                "ferro.geom.degenerate",
                "slope must be between -89° and 89°".into(),
            ));
        }
        let n = outer.len();
        if self.edge >= n {
            return Err((
                code,
                format!("slope edge {} does not exist ({n} edges)", self.edge),
            ));
        }
        let (p, q) = (outer[self.edge], outer[(self.edge + 1) % n]);
        let inward = inward_normal(p, q, signed_area2(outer))
            .ok_or_else(|| (code, format!("slope edge {} is too short", self.edge)))?;
        Ok(HeightPlane::rising_from(p, z, a, inward))
    }
}

impl Slope {
    /// The slope of a planar outline drawn with 3D points (ADR 0012 §3
    /// Planar mode): the plane must contain an outline edge that is
    /// horizontal within `VERTEX_TOL`; the lowest such edge becomes
    /// `edge`. Returns the slope and the height of that edge (mm), or
    /// `None` for a flat outline. Fails with `code` when no edge is
    /// horizontal, with `ferro.geom.not_planar` when the points are not in
    /// one plane and with `ferro.geom.degenerate` for fewer than 3 points
    /// or a vertical or too steep plane.
    pub fn through(
        points: &[Point3],
        code: &'static str,
    ) -> Result<Option<(Slope, f64)>, (&'static str, String)> {
        let n = points.len();
        if n < 3
            || points
                .iter()
                .any(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()))
        {
            return Err((
                "ferro.geom.degenerate",
                "an outline needs at least 3 finite points".into(),
            ));
        }
        let z0 = points[0].z;
        if points.iter().all(|p| (p.z - z0).abs() <= tol::VERTEX_TOL) {
            return Ok(None);
        }
        let normal = crate::geom::polygon::polygon_normal(points)
            .ok_or_else(|| {
                (
                    "ferro.geom.degenerate",
                    "the outline has no area".to_string(),
                )
            })?
            .as_vec();
        let origin = points[0];
        if points
            .iter()
            .any(|p| (*p - origin).dot(normal).abs() > tol::VERTEX_TOL)
        {
            return Err((
                "ferro.geom.not_planar",
                "the outline points are not in one plane".into(),
            ));
        }
        let angle = normal.z.abs().clamp(-1.0, 1.0).acos();
        if angle > MAX_SLOPE {
            return Err((
                "ferro.geom.degenerate",
                "the outline plane is too steep".into(),
            ));
        }
        let plan: Vec<Point2> = points.iter().map(|p| Point2::new(p.x, p.y)).collect();
        let area2 = signed_area2(&plan);
        let edge = (0..n)
            .filter(|&i| {
                let (a, b) = (points[i], points[(i + 1) % n]);
                (a.z - b.z).abs() <= tol::VERTEX_TOL
                    && Point2::new(a.x, a.y).distance_to(Point2::new(b.x, b.y))
                        >= tol::SHORT_CURVE_TOL
            })
            .min_by(|&i, &j| points[i].z.total_cmp(&points[j].z))
            .ok_or_else(|| {
                (
                    code,
                    "no outline edge is horizontal: the slope needs one".to_string(),
                )
            })?;
        let (a, b) = (plan[edge], plan[(edge + 1) % n]);
        let inward = inward_normal(a, b, area2)
            .ok_or_else(|| (code, "the slope edge is too short".to_string()))?;
        let rise = points[(edge + 2) % n].z - points[edge].z;
        let run = (plan[(edge + 2) % n] - a).dot(inward);
        let signed = if rise * run < 0.0 { -angle } else { angle };
        Ok(Some((
            Slope {
                edge,
                angle: Angle::from_rad(signed),
            },
            points[edge].z,
        )))
    }
}

/// The edge index `edge` of a loop after `mirror_elements` reverses it with
/// its first vertex kept (`n` edges).
pub fn mirrored_edge(edge: usize, n: usize) -> usize {
    if n == 0 {
        edge
    } else {
        (2 * n - edge % n - 1) % n
    }
}

/// A solid over a plan outline with holes, between the planes `bottom` and
/// `top`, with vertical sides. `top` must be above `bottom` over the whole
/// outline.
pub fn prism(
    outer: &[Point2],
    holes: &[Vec<Point2>],
    top: HeightPlane,
    bottom: HeightPlane,
) -> Result<Body, TopoError> {
    let ccw = |pts: &[Point2], want: bool| -> Vec<Point2> {
        let mut v = pts.to_vec();
        if (signed_area2(&v) > 0.0) != want {
            v.reverse();
        }
        v
    };
    let mut loops = vec![ccw(outer, true)];
    loops.extend(holes.iter().map(|h| ccw(h, false)));
    let mut body = Body::default();
    let ids: Vec<Vec<(VertexId, VertexId)>> = loops
        .iter()
        .map(|l| {
            l.iter()
                .map(|p| {
                    (
                        body.add_vertex(Point3::new(p.x, p.y, bottom.z(*p))),
                        body.add_vertex(Point3::new(p.x, p.y, top.z(*p))),
                    )
                })
                .collect()
        })
        .collect();
    let mut specs = Vec::new();
    let mut up = FaceSpec::new(ids[0].iter().map(|v| v.1).collect());
    up.holes = ids[1..]
        .iter()
        .map(|l| l.iter().map(|v| v.1).collect())
        .collect();
    specs.push(up);
    let mut down = FaceSpec::new(ids[0].iter().rev().map(|v| v.0).collect());
    down.holes = ids[1..]
        .iter()
        .map(|l| l.iter().rev().map(|v| v.0).collect())
        .collect();
    specs.push(down);
    for l in &ids {
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            specs.push(FaceSpec::new(vec![a.0, b.0, b.1, a.1]));
        }
    }
    let vertices = body.vertex_map();
    body.rebuild(vertices, specs)?;
    Ok(body)
}

/// Faces of a closed polyhedron given as world-space loops, counter-clockwise
/// about their outward normals. Points within `SNAP` are merged, and a
/// vertex lying inside another face's edge is inserted into that edge, so
/// faces built separately share their edges.
#[derive(Default)]
pub(crate) struct SolidFaces {
    points: Vec<Point3>,
    faces: Vec<Vec<usize>>,
}

/// Points closer than this (mm) are one vertex of a [`SolidFaces`].
const SNAP: f64 = 1e-6;

impl SolidFaces {
    fn vertex(&mut self, p: Point3) -> usize {
        if let Some(i) = self.points.iter().position(|q| q.distance_to(p) <= SNAP) {
            return i;
        }
        self.points.push(p);
        self.points.len() - 1
    }

    /// Add one face; consecutive repeated points are dropped and a face
    /// with fewer than three vertices is skipped.
    pub(crate) fn face(&mut self, pts: &[Point3]) {
        let mut f: Vec<usize> = Vec::with_capacity(pts.len());
        for p in pts {
            let i = self.vertex(*p);
            if f.last() != Some(&i) {
                f.push(i);
            }
        }
        while f.len() > 1 && f.first() == f.last() {
            f.pop();
        }
        if f.len() >= 3 {
            self.faces.push(f);
        }
    }

    /// Insert into each face edge the vertices lying strictly inside it.
    fn split_edges(&mut self) {
        let pts = &self.points;
        for f in &mut self.faces {
            let mut out = Vec::with_capacity(f.len());
            for k in 0..f.len() {
                let (a, b) = (f[k], f[(k + 1) % f.len()]);
                out.push(a);
                let (pa, pb) = (pts[a], pts[b]);
                let d = pb - pa;
                let len2 = d.length_squared();
                if len2 <= SNAP * SNAP {
                    continue;
                }
                let mut inside: Vec<(f64, usize)> = pts
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != a && *i != b)
                    .filter_map(|(i, p)| {
                        let t = (*p - pa).dot(d) / len2;
                        let foot = pa + d * t;
                        (t > 0.0 && t < 1.0 && foot.distance_to(*p) <= SNAP).then_some((t, i))
                    })
                    .collect();
                inside.sort_by(|x, y| x.0.total_cmp(&y.0));
                out.extend(inside.into_iter().map(|(_, i)| i));
            }
            *f = out;
        }
    }

    /// The closed body of the faces added so far.
    pub(crate) fn build(mut self) -> Result<Body, TopoError> {
        self.split_edges();
        let (body, _) = Body::from_polygons(&self.points, &self.faces)?;
        if !body.is_closed() {
            return Err(TopoError::NotClosed);
        }
        Ok(body)
    }
}

/// `poly` (convex, counter-clockwise) clipped to the half-plane where
/// `f(p) <= 0`, for an affine `f`.
pub(crate) fn clip_convex(poly: &[Point2], f: impl Fn(Point2) -> f64) -> Vec<Point2> {
    let n = poly.len();
    let mut out = Vec::with_capacity(n + 1);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let (fp, fq) = (f(p), f(q));
        if fp <= 0.0 {
            out.push(p);
        }
        if (fp < 0.0 && fq > 0.0) || (fp > 0.0 && fq < 0.0) {
            let t = fp / (fp - fq);
            out.push(p + (q - p) * t);
        }
    }
    out.dedup_by(|a, b| a.distance_to(*b) <= SNAP);
    while out.len() > 1 && out[0].distance_to(out[out.len() - 1]) <= SNAP {
        out.pop();
    }
    out
}

/// A closed solid over the convex, counter-clockwise plan polygon `poly`:
/// its top is the lowest of the `tops` planes and its bottom the lowest of
/// the `bottoms` planes at each point, with vertical sides. Every bottom
/// plane must lie below the top plane of the same index, so the bottom is
/// below the top everywhere.
pub(crate) fn envelope_solid(
    poly: &[Point2],
    tops: &[HeightPlane],
    bottoms: &[HeightPlane],
) -> Result<Body, TopoError> {
    let regions = |planes: &[HeightPlane]| -> Vec<(HeightPlane, Vec<Point2>)> {
        let mut unique: Vec<HeightPlane> = Vec::new();
        for p in planes {
            if !unique.iter().any(|u| u.same_as(p)) {
                unique.push(*p);
            }
        }
        unique
            .iter()
            .enumerate()
            .filter_map(|(i, pi)| {
                let mut r = poly.to_vec();
                for (j, pj) in unique.iter().enumerate() {
                    if i != j && r.len() >= 3 {
                        r = clip_convex(&r, |p| pi.z(p) - pj.z(p));
                    }
                }
                (r.len() >= 3 && signed_area2(&r).abs() > 1e-6).then_some((*pi, r))
            })
            .collect()
    };
    let low = |planes: &[HeightPlane], p: Point2| {
        planes.iter().map(|h| h.z(p)).fold(f64::INFINITY, f64::min)
    };
    let top_regions = regions(tops);
    let bottom_regions = regions(bottoms);
    let mut faces = SolidFaces::default();
    let lift = |p: Point2, z: f64| Point3::new(p.x, p.y, z);
    for (_, r) in &top_regions {
        let pts: Vec<Point3> = r.iter().map(|p| lift(*p, low(tops, *p))).collect();
        faces.face(&pts);
    }
    for (_, r) in &bottom_regions {
        let pts: Vec<Point3> = r.iter().rev().map(|p| lift(*p, low(bottoms, *p))).collect();
        faces.face(&pts);
    }
    // Vertical sides: along each edge, every vertex of either surface.
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        let d = b - a;
        let len2 = d.dot(d);
        if len2 <= SNAP * SNAP {
            continue;
        }
        let on_edge = |rs: &[(HeightPlane, Vec<Point2>)]| -> Vec<(f64, Point2)> {
            let mut v: Vec<(f64, Point2)> = vec![(0.0, a), (1.0, b)];
            for p in rs.iter().flat_map(|(_, r)| r.iter()) {
                let t = (*p - a).dot(d) / len2;
                let foot = a + d * t;
                if t > 0.0 && t < 1.0 && foot.distance_to(*p) <= SNAP {
                    v.push((t, *p));
                }
            }
            v.sort_by(|x, y| x.0.total_cmp(&y.0));
            v
        };
        let mut side: Vec<Point3> = on_edge(&bottom_regions)
            .iter()
            .map(|(_, p)| lift(*p, low(bottoms, *p)))
            .collect();
        side.extend(
            on_edge(&top_regions)
                .iter()
                .rev()
                .map(|(_, p)| lift(*p, low(tops, *p))),
        );
        faces.face(&side);
    }
    faces.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Vec<Point2> {
        vec![
            Point2::new(0.0, 0.0),
            Point2::new(s, 0.0),
            Point2::new(s, s),
            Point2::new(0.0, s),
        ]
    }

    #[test]
    fn slope_plane_rises_into_the_outline_for_both_windings() {
        let s = Slope {
            edge: 0,
            angle: Angle::from_deg(30.0),
        };
        let h = s.plane(&square(1000.0), 100.0, "x").expect("plane");
        assert!(tol::eq_len(h.z(Point2::new(500.0, 0.0)), 100.0));
        let rise = 1000.0 * Angle::from_deg(30.0).rad().tan();
        assert!(tol::eq_len(h.z(Point2::new(0.0, 1000.0)), 100.0 + rise));
        let mut cw = square(1000.0);
        cw.reverse();
        // Edge 0 of the reversed loop runs (0,1000) → (1000,1000).
        let h = s.plane(&cw, 0.0, "x").expect("plane");
        assert!(tol::eq_len(h.z(Point2::new(0.0, 0.0)), rise));
    }

    #[test]
    fn slope_plane_degenerate_cases_fail() {
        let pts = square(1000.0);
        let bad = |edge, deg: f64| {
            Slope {
                edge,
                angle: Angle::from_deg(deg),
            }
            .plane(&pts, 0.0, "ferro.floor.slope_edge")
            .map_err(|e| e.0)
        };
        assert_eq!(bad(4, 10.0), Err("ferro.floor.slope_edge"));
        assert_eq!(bad(0, 90.0), Err("ferro.geom.degenerate"));
        assert_eq!(bad(0, f64::NAN), Err("ferro.geom.degenerate"));
        assert!(bad(0, 89.0).is_ok());
        assert!(bad(0, -89.0).is_ok());
        let short = [
            Point2::new(0.0, 0.0),
            Point2::new(0.4, 0.0),
            Point2::new(0.4, 1000.0),
            Point2::new(0.0, 1000.0),
        ];
        let r = Slope {
            edge: 0,
            angle: Angle::from_deg(10.0),
        }
        .plane(&short, 0.0, "ferro.floor.slope_edge");
        assert_eq!(r.map_err(|e| e.0), Err("ferro.floor.slope_edge"));
    }

    #[test]
    fn slope_through_three_heights_finds_the_horizontal_edge() {
        let h = 1000.0 * Angle::from_deg(20.0).rad().tan();
        let pts = [
            Point3::new(0.0, 0.0, 500.0),
            Point3::new(1000.0, 0.0, 500.0),
            Point3::new(1000.0, 1000.0, 500.0 + h),
            Point3::new(0.0, 1000.0, 500.0 + h),
        ];
        let (s, z) = Slope::through(&pts, "ferro.floor.slope_edge")
            .expect("slope")
            .expect("sloped");
        assert_eq!(s.edge, 0);
        assert!(tol::eq_angle(s.angle.rad(), Angle::from_deg(20.0).rad()));
        assert!(tol::eq_len(z, 500.0));
        // The plane reproduces every point.
        let plan: Vec<Point2> = pts.iter().map(|p| Point2::new(p.x, p.y)).collect();
        let pl = s.plane(&plan, z, "x").expect("plane");
        assert!(pts
            .iter()
            .all(|p| (pl.z(Point2::new(p.x, p.y)) - p.z).abs() < 1e-6));
        // Flat points: no slope.
        let flat: Vec<Point3> = plan.iter().map(|p| Point3::new(p.x, p.y, 10.0)).collect();
        assert_eq!(Slope::through(&flat, "x"), Ok(None));
    }

    #[test]
    fn slope_through_needs_a_horizontal_edge_and_one_plane() {
        // A triangle tilted about a diagonal: no horizontal edge.
        let tri = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 100.0),
            Point3::new(0.0, 1000.0, 300.0),
        ];
        let r = Slope::through(&tri, "ferro.floor.slope_edge").map_err(|e| e.0);
        assert_eq!(r, Err("ferro.floor.slope_edge"));
        let warped = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 100.0),
            Point3::new(0.0, 1000.0, 300.0),
        ];
        let r = Slope::through(&warped, "ferro.floor.slope_edge").map_err(|e| e.0);
        assert_eq!(r, Err("ferro.geom.not_planar"));
        let r = Slope::through(&tri[..2], "x").map_err(|e| e.0);
        assert_eq!(r, Err("ferro.geom.degenerate"));
        // Within VERTEX_TOL of horizontal still counts: 0.005 mm off.
        let near = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.005),
            Point3::new(1000.0, 1000.0, 100.005),
            Point3::new(0.0, 1000.0, 100.0),
        ];
        assert!(Slope::through(&near, "x").is_ok_and(|s| s.is_some()));
    }

    #[test]
    fn mirrored_edges_follow_the_reversed_loop() {
        // [v0 v1 v2 v3] → [v0 v3 v2 v1]: edge 0 (v0 v1) becomes edge 3.
        assert_eq!(mirrored_edge(0, 4), 3);
        assert_eq!(mirrored_edge(1, 4), 2);
        assert_eq!(mirrored_edge(3, 4), 0);
        assert_eq!(mirrored_edge(2, 0), 2);
    }

    #[test]
    fn sloped_prism_is_closed_with_its_volume() {
        let top = Slope {
            edge: 0,
            angle: Angle::from_deg(10.0),
        }
        .plane(&square(1000.0), 0.0, "x")
        .expect("plane");
        let t = top.vertical_thickness(200.0);
        let b = prism(&square(1000.0), &[], top, top.shifted(-t)).expect("prism");
        assert!(b.validate_solid().is_ok());
        assert!((b.volume() - 1e6 * t).abs() < 1e-3 * 1e6 * t);
        let hole = vec![
            Point2::new(400.0, 400.0),
            Point2::new(600.0, 400.0),
            Point2::new(600.0, 600.0),
            Point2::new(400.0, 600.0),
        ];
        let b = prism(&square(1000.0), &[hole], top, top.shifted(-t)).expect("holed");
        assert!(b.validate_solid().is_ok());
    }

    #[test]
    fn envelope_of_four_planes_is_a_closed_hip() {
        let pts = square(4000.0);
        let area2 = signed_area2(&pts);
        let planes: Vec<HeightPlane> = (0..4)
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % 4]);
                HeightPlane::rising_from(
                    a,
                    0.0,
                    Angle::from_deg(30.0).rad(),
                    inward_normal(a, b, area2).expect("edge"),
                )
            })
            .collect();
        let bottoms: Vec<HeightPlane> = planes.iter().map(|p| p.shifted(-200.0)).collect();
        let b = envelope_solid(&pts, &planes, &bottoms).expect("hip");
        assert!(b.validate_solid().is_ok());
        let bb = b.bounding_box().expect("bbox");
        let apex = 2000.0 * Angle::from_deg(30.0).rad().tan();
        assert!(tol::eq_len(bb.max.z, apex));
    }

    #[test]
    fn clipping_keeps_the_inside_and_cuts_at_zero() {
        let r = clip_convex(&square(10.0), |p| p.x - 4.0);
        assert_eq!(r.len(), 4);
        assert!(r.iter().all(|p| p.x <= 4.0 + 1e-12));
        assert!(clip_convex(&square(10.0), |p| p.x + 1.0).is_empty());
    }
}

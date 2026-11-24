use super::AlgoError;
use crate::geom::{predicates, GeomError};
use crate::math::{tol, Point2, Point3, Vec3};
use crate::topo::Body;

/// Smallest cosine between a rail segment and the mitre plane normal: a
/// turn sharper than about 170° would make an unbounded mitre.
const MIN_MITRE_COS: f64 = 0.087;

/// Faceted sweep of a closed 2D profile along a 3D rail polyline (ADR 0014
/// §6.2; the kernel's `sweep_profile_rail` is the exact one): the profile is
/// extruded along each rail segment and the segments meet in mitres.
///
/// The profile is given in mm in the rail's Roadlike frame: `x` to the
/// right of the direction of travel (horizontal), `y` up, in the vertical
/// plane through the rail tangent. A vertical rail segment keeps the frame
/// of its neighbour. Mitres are exact for turns in plan and for slope
/// changes in a vertical plane; other 3D turns average the two sections.
/// Rail points closer than `SHORT_CURVE_TOL` are merged; a `closed` rail
/// joins its last point to its first and has no end caps.
///
/// Returns a closed, outward-facing body (one shell). Fails with
/// `ferro.geom.degenerate` (fewer than 3 profile points or no area),
/// `ferro.geom.short_curve` (a rail shorter than `SHORT_CURVE_TOL`) or
/// `ferro.algo.unsupported` (the rail turns back on itself).
pub fn sweep_along_rail(
    profile: &[Point2],
    rail: &[Point3],
    closed: bool,
) -> Result<Body, AlgoError> {
    let mut prof: Vec<Point2> = Vec::with_capacity(profile.len());
    for p in profile {
        if prof
            .last()
            .is_none_or(|q: &Point2| q.distance_to(*p) >= tol::SHORT_CURVE_TOL)
        {
            prof.push(*p);
        }
    }
    while prof.len() > 1 && prof[0].distance_to(prof[prof.len() - 1]) < tol::SHORT_CURVE_TOL {
        prof.pop();
    }
    if prof.len() < 3 || predicates::points_are_collinear(&prof) {
        return Err(GeomError::Degenerate.into());
    }
    if predicates::signed_area2(&prof) < 0.0 {
        prof.reverse();
    }

    let mut pts: Vec<Point3> = Vec::with_capacity(rail.len());
    for p in rail {
        if pts
            .last()
            .is_none_or(|q: &Point3| q.distance_to(*p) >= tol::SHORT_CURVE_TOL)
        {
            pts.push(*p);
        }
    }
    if closed {
        while pts.len() > 1 && pts[0].distance_to(pts[pts.len() - 1]) < tol::SHORT_CURVE_TOL {
            pts.pop();
        }
    }
    let n = pts.len();
    if n < 2 || (closed && n < 3) {
        return Err(GeomError::ShortCurve.into());
    }
    let segs = if closed { n } else { n - 1 };
    let tangents: Vec<Vec3> = (0..segs)
        .map(|k| {
            let d = pts[(k + 1) % n] - pts[k];
            d / d.length()
        })
        .collect();
    let sides = roadlike_sides(&tangents);
    let frame = |k: usize| {
        let side = sides[k];
        (side, side.cross(tangents[k]))
    };

    let section = |i: usize| -> Result<Vec<Point3>, AlgoError> {
        let p = pts[i];
        let at = |k: usize| -> Vec<Point3> {
            let (s, u) = frame(k);
            prof.iter().map(|q| p + s * q.x + u * q.y).collect()
        };
        let incoming = if i > 0 {
            Some(i - 1)
        } else if closed {
            Some(segs - 1)
        } else {
            None
        };
        let outgoing = if i < segs { Some(i) } else { None };
        match (incoming, outgoing) {
            (Some(a), Some(b)) => {
                let m = tangents[a] + tangents[b];
                let len = m.length();
                if len < 1e-9 {
                    return Err(AlgoError::Unsupported("a rail that turns back on itself"));
                }
                let m = m / len;
                let (ca, cb) = (tangents[a].dot(m), tangents[b].dot(m));
                if ca < MIN_MITRE_COS || cb < MIN_MITRE_COS {
                    return Err(AlgoError::Unsupported("a rail that turns back on itself"));
                }
                let onto = |q: Point3, t: Vec3, c: f64| q - t * ((q - p).dot(m) / c);
                Ok(at(a)
                    .into_iter()
                    .zip(at(b))
                    .map(|(qa, qb)| {
                        Point3::midpoint(onto(qa, tangents[a], ca), onto(qb, tangents[b], cb))
                    })
                    .collect())
            }
            (Some(a), None) => Ok(at(a)),
            (None, Some(b)) => Ok(at(b)),
            (None, None) => Err(GeomError::ShortCurve.into()),
        }
    };

    let m = prof.len();
    let mut points: Vec<Point3> = Vec::with_capacity(n * m);
    for i in 0..n {
        points.extend(section(i)?);
    }
    let idx = |i: usize, j: usize| (i % n) * m + (j % m);
    let mut faces: Vec<Vec<usize>> = Vec::new();
    for k in 0..segs {
        for j in 0..m {
            let quad = [idx(k, j), idx(k, j + 1), idx(k + 1, j + 1), idx(k + 1, j)];
            if is_planar(&quad.map(|q| points[q])) {
                faces.push(quad.to_vec());
            } else {
                faces.push(vec![quad[0], quad[1], quad[2]]);
                faces.push(vec![quad[0], quad[2], quad[3]]);
            }
        }
    }
    if !closed {
        faces.push((0..m).rev().map(|j| idx(0, j)).collect());
        faces.push((0..m).map(|j| idx(n - 1, j)).collect());
    }
    let (body, _) = Body::from_polygons(&points, &faces)?;
    if body.volume() >= 0.0 {
        return Ok(body);
    }
    for f in &mut faces {
        f.reverse();
    }
    Ok(Body::from_polygons(&points, &faces)?.0)
}

/// Right-hand side direction of each rail segment in its Roadlike frame
/// (horizontal, perpendicular to the tangent). Vertical segments take the
/// side of the nearest non-vertical segment, else +X.
fn roadlike_sides(tangents: &[Vec3]) -> Vec<Vec3> {
    let own: Vec<Option<Vec3>> = tangents
        .iter()
        .map(|t| {
            let s = t.cross(Vec3::Z);
            let l = s.length();
            (l > 1e-9).then(|| s / l)
        })
        .collect();
    (0..tangents.len())
        .map(|k| {
            own[k]
                .or_else(|| (0..k).rev().find_map(|i| own[i]))
                .or_else(|| own[k..].iter().find_map(|s| *s))
                .unwrap_or(Vec3::X)
        })
        .collect()
}

/// `true` when the four corners lie in one plane within `VERTEX_TOL`.
fn is_planar(q: &[Point3; 4]) -> bool {
    let n = (q[2] - q[0]).cross(q[3] - q[1]);
    let l = n.length();
    if l < 1e-12 {
        return true;
    }
    q.iter()
        .all(|p| ((*p - q[0]).dot(n) / l).abs() <= tol::VERTEX_TOL * 0.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(s: f64) -> Vec<Point2> {
        let h = s * 0.5;
        vec![
            Point2::new(-h, -h),
            Point2::new(h, -h),
            Point2::new(h, h),
            Point2::new(-h, h),
        ]
    }

    fn p(x: f64, y: f64, z: f64) -> Point3 {
        Point3::new(x, y, z)
    }

    fn solid(b: &Body) {
        b.validate_solid().expect("closed outward solid");
    }

    fn close(a: f64, b: f64, rel: f64) -> bool {
        (a - b).abs() <= rel * b.abs().max(1.0)
    }

    #[test]
    fn straight_rail_is_a_prism() {
        let b = sweep_along_rail(
            &square(50.0),
            &[p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)],
            false,
        )
        .unwrap();
        solid(&b);
        assert_eq!(b.face_count(), 6);
        assert!(close(b.volume(), 2500.0 * 1000.0, 1e-9));
        let bb = b.bounding_box().unwrap();
        assert!((bb.max.z - 25.0).abs() < 1e-9 && (bb.min.y + 25.0).abs() < 1e-9);
    }

    #[test]
    fn profile_x_is_right_and_y_is_up() {
        let off = vec![
            Point2::new(10.0, 100.0),
            Point2::new(20.0, 100.0),
            Point2::new(20.0, 110.0),
            Point2::new(10.0, 110.0),
        ];
        let b = sweep_along_rail(&off, &[p(0.0, 0.0, 0.0), p(500.0, 0.0, 0.0)], false).unwrap();
        let bb = b.bounding_box().unwrap();
        // Travel +X: right is -Y.
        assert!((bb.max.y + 10.0).abs() < 1e-9 && (bb.min.y + 20.0).abs() < 1e-9);
        assert!((bb.min.z - 100.0).abs() < 1e-9);
    }

    #[test]
    fn mitred_turns_keep_the_centreline_volume() {
        // Plan turn of 90° and of 30°, and a slope change (a stair rail
        // running onto a landing): exact mitres.
        let a = 40.0 * 40.0;
        for rail in [
            vec![
                p(0.0, 0.0, 900.0),
                p(2000.0, 0.0, 900.0),
                p(2000.0, 1500.0, 900.0),
            ],
            vec![
                p(0.0, 0.0, 0.0),
                p(1000.0, 0.0, 0.0),
                p(1000.0 + 866.0254037844386, 500.0, 0.0),
            ],
            vec![
                p(0.0, 0.0, 0.0),
                p(3000.0, 0.0, 1800.0),
                p(4200.0, 0.0, 1800.0),
            ],
        ] {
            let b = sweep_along_rail(&square(40.0), &rail, false).unwrap();
            solid(&b);
            let len: f64 = rail.windows(2).map(|w| w[0].distance_to(w[1])).sum();
            assert!(
                close(b.volume(), a * len, 1e-9),
                "{} vs {}",
                b.volume(),
                a * len
            );
        }
    }

    #[test]
    fn closed_rail_has_no_caps() {
        let rail = [
            p(0.0, 0.0, 0.0),
            p(4000.0, 0.0, 0.0),
            p(4000.0, 3000.0, 0.0),
            p(0.0, 3000.0, 0.0),
        ];
        let b = sweep_along_rail(&square(50.0), &rail, true).unwrap();
        solid(&b);
        assert_eq!(b.face_count(), 16);
        assert!(close(b.volume(), 2500.0 * 14_000.0, 1e-9));
        // Drawn clockwise: same solid.
        let mut cw = rail.to_vec();
        cw.reverse();
        let c = sweep_along_rail(&square(50.0), &cw, true).unwrap();
        assert!(close(c.volume(), b.volume(), 1e-9));
    }

    #[test]
    fn vertical_segments_keep_the_neighbour_frame() {
        let rail = [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(1000.0, 0.0, 800.0)];
        let b = sweep_along_rail(&square(40.0), &rail, false).unwrap();
        solid(&b);
        let only_vertical = sweep_along_rail(&square(40.0), &rail[1..], false).unwrap();
        solid(&only_vertical);
        assert!(close(only_vertical.volume(), 1600.0 * 800.0, 1e-9));
    }

    #[test]
    fn degenerate_inputs_fail_with_codes() {
        let r = [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)];
        let line = [
            Point2::new(0.0, 0.0),
            Point2::new(10.0, 0.0),
            Point2::new(20.0, 0.0),
        ];
        assert_eq!(
            sweep_along_rail(&line, &r, false).unwrap_err().code(),
            "ferro.geom.degenerate"
        );
        assert_eq!(
            sweep_along_rail(&square(10.0)[..2], &r, false)
                .unwrap_err()
                .code(),
            "ferro.geom.degenerate"
        );
        assert_eq!(
            sweep_along_rail(&square(10.0), &r[..1], false)
                .unwrap_err()
                .code(),
            "ferro.geom.short_curve"
        );
        assert_eq!(
            sweep_along_rail(&square(10.0), &[r[0], p(0.4, 0.0, 0.0)], false)
                .unwrap_err()
                .code(),
            "ferro.geom.short_curve"
        );
        assert_eq!(
            sweep_along_rail(&square(10.0), &[r[0], r[1], p(0.0, 0.0, 0.0)], false)
                .unwrap_err()
                .code(),
            "ferro.algo.unsupported"
        );
        assert_eq!(
            sweep_along_rail(&square(10.0), &r, true)
                .unwrap_err()
                .code(),
            "ferro.geom.short_curve"
        );
    }

    #[test]
    fn tolerance_edges_and_far_rails() {
        // Jitter of 0.005 / 0.01 / 0.02 mm across a straight rail keeps a
        // valid solid of the same volume within tolerance.
        for d in [0.005, 0.01, 0.02] {
            let rail = [p(0.0, 0.0, 0.0), p(1000.0, d, 0.0), p(2000.0, 0.0, d)];
            let b = sweep_along_rail(&square(40.0), &rail, false).unwrap();
            solid(&b);
            assert!(close(b.volume(), 1600.0 * 2000.0, 1e-6));
        }
        // Points closer than SHORT_CURVE_TOL merge.
        let rail = [p(0.0, 0.0, 0.0), p(0.3, 0.0, 0.0), p(1000.0, 0.0, 0.0)];
        let b = sweep_along_rail(&square(40.0), &rail, false).unwrap();
        assert_eq!(b.face_count(), 6);
        // 5 km from the origin.
        let o = 5_000_000.0;
        let rail = [
            p(o, o, 0.0),
            p(o + 3000.0, o, 1800.0),
            p(o + 4200.0, o, 1800.0),
        ];
        let b = sweep_along_rail(&square(40.0), &rail, false).unwrap();
        solid(&b);
        let len: f64 = rail.windows(2).map(|w| w[0].distance_to(w[1])).sum();
        assert!(close(b.volume(), 1600.0 * len, 1e-6));
    }
}

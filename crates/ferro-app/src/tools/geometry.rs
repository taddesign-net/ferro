//! Pure geometry helpers of the drawing tools (mm, radians).

use ferro_core::{Point2, Point3, UnitVec3, Vec3};
use ferro_snap::Ray;

/// `points` (plan, mm) moved sideways by `d` mm, to the left of the drawing
/// direction for `d > 0` (the exterior of walls drawn clockwise). Corners
/// are mitred; points closer than `VERTEX_TOL` are merged first. `None`
/// when fewer than two distinct points remain.
pub fn offset_polyline(points: &[Point2], closed: bool, d: f64) -> Option<Vec<Point2>> {
    use ferro_core::math::tol::VERTEX_TOL;
    let mut pts: Vec<Point2> = Vec::with_capacity(points.len());
    for p in points {
        if pts
            .last()
            .is_none_or(|q: &Point2| q.distance_to(*p) > VERTEX_TOL)
        {
            pts.push(*p);
        }
    }
    if closed && pts.len() > 2 && pts[0].distance_to(pts[pts.len() - 1]) <= VERTEX_TOL {
        pts.pop();
    }
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len();
    let seg_count = if closed { n } else { n - 1 };
    // Left normal of every segment, scaled by d.
    let shift: Vec<(f64, f64)> = (0..seg_count)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let len = (dx * dx + dy * dy).sqrt();
            (-dy / len * d, dx / len * d)
        })
        .collect();
    let dir = |i: usize| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        (b.x - a.x, b.y - a.y)
    };
    let out = (0..n)
        .map(|i| {
            let p = pts[i];
            let prev = if i > 0 {
                Some(i - 1)
            } else if closed {
                Some(seg_count - 1)
            } else {
                None
            };
            let next = (i < seg_count).then_some(i);
            match (prev, next) {
                (Some(a), Some(b)) => {
                    // Intersect the two shifted lines; parallel → plain shift.
                    let (sa, sb) = (shift[a], shift[b]);
                    let (da, db) = (dir(a), dir(b));
                    let den = da.0 * db.1 - da.1 * db.0;
                    let la = (da.0 * da.0 + da.1 * da.1).sqrt();
                    let lb = (db.0 * db.0 + db.1 * db.1).sqrt();
                    if den.abs() <= 1e-9 * la * lb {
                        return Point2::new(p.x + sb.0, p.y + sb.1);
                    }
                    let pa = (p.x + sa.0, p.y + sa.1);
                    let pb = (p.x + sb.0, p.y + sb.1);
                    let t = ((pb.0 - pa.0) * db.1 - (pb.1 - pa.1) * db.0) / den;
                    Point2::new(pa.0 + da.0 * t, pa.1 + da.1 * t)
                }
                (Some(a), None) => Point2::new(p.x + shift[a].0, p.y + shift[a].1),
                (None, Some(b)) => Point2::new(p.x + shift[b].0, p.y + shift[b].1),
                (None, None) => p,
            }
        })
        .collect();
    Some(out)
}

/// Parameter along the line `start + t·dir` of the point closest to `ray`.
/// `None` when the ray runs along the line.
pub(super) fn line_param(start: Point3, dir: UnitVec3, ray: &Ray) -> Option<f64> {
    let u = dir.as_vec();
    let r = ray.dir.as_vec();
    let w = ray.origin - start;
    let (ur, rr, uw, rw) = (u.dot(r), r.dot(r), u.dot(w), r.dot(w));
    let den = rr - ur * ur;
    if den.abs() < 1e-9 {
        return None;
    }
    Some((rr * uw - ur * rw) / den)
}

/// `v` kept along its largest component only (Options Bar *Constrain*).
pub fn constrained(v: Vec3) -> Vec3 {
    let (ax, ay, az) = (v.x.abs(), v.y.abs(), v.z.abs());
    if ax >= ay && ax >= az {
        Vec3::new(v.x, 0.0, 0.0)
    } else if ay >= az {
        Vec3::new(0.0, v.y, 0.0)
    } else {
        Vec3::new(0.0, 0.0, v.z)
    }
}

/// Length of `a`-`b` in plan (mm).
pub(super) fn plan_len(a: Point3, b: Point3) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
}

//! The plane a drawing tool draws on, with an in-plane frame.

use ferro_core::model::ElementId;
use ferro_core::topo::FaceId;
use ferro_core::{Point2, Point3, UnitVec3, Vec3};

/// A plane to draw on, with an in-plane frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawPlane {
    pub origin: Point3,
    pub u: Vec3,
    pub v: Vec3,
    pub n: UnitVec3,
    /// The Form face this plane belongs to (shapes are imprinted on it).
    pub face: Option<(ElementId, FaceId)>,
    /// Horizontal at the active level (shapes are placed on that level).
    pub level: Option<ElementId>,
}

impl DrawPlane {
    pub(super) fn horizontal(z: f64, level: Option<ElementId>) -> Self {
        DrawPlane {
            origin: Point3::new(0.0, 0.0, z),
            u: Vec3::X,
            v: Vec3::Y,
            n: UnitVec3::Z,
            face: None,
            level,
        }
    }

    pub(super) fn on_face(p: Point3, n: UnitVec3, face: Option<(ElementId, FaceId)>) -> Self {
        // u: world X projected into the plane (world Y for faces facing X).
        let a = if n.as_vec().x.abs() > 0.9 {
            Vec3::Y
        } else {
            Vec3::X
        };
        let nv = n.as_vec();
        let u = (a - nv * a.dot(nv))
            .normalize()
            .map(|x| x.as_vec())
            .unwrap_or(Vec3::X);
        let v = nv.cross(u);
        DrawPlane {
            origin: p,
            u,
            v,
            n,
            face,
            level: None,
        }
    }

    pub fn is_horizontal(&self) -> bool {
        self.n.as_vec().z.abs() > 1.0 - 1e-9
    }

    pub(super) fn local(&self, p: Point3) -> (f64, f64) {
        let d = p - self.origin;
        (d.dot(self.u), d.dot(self.v))
    }

    pub(super) fn at(&self, a: f64, b: f64) -> Point3 {
        self.origin + self.u * a + self.v * b
    }

    pub(super) fn project(&self, p: Point3) -> Point3 {
        let d = p - self.origin;
        p - self.n.as_vec() * d.dot(self.n.as_vec())
    }
}

/// Points of the arc from `a` to `b` (in `plane`), about every 7.5°. As in
/// SketchUp, `m` sets the bulge: the arc's apex is as far from the chord as
/// `m` is, on the same side. `None` when there is no bulge.
pub(super) fn arc_points(
    plane: &DrawPlane,
    a: Point3,
    b: Point3,
    m: Point3,
) -> Option<Vec<Point3>> {
    let (ax, ay) = plane.local(a);
    let (bx, by) = plane.local(b);
    let (px, py) = plane.local(m);
    let len = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt();
    if len < 1e-6 {
        return None;
    }
    // Unit normal of the chord and the signed bulge.
    let (nx, ny) = (-(by - ay) / len, (bx - ax) / len);
    let h = (px - ax) * nx + (py - ay) * ny;
    let (mx, my) = ((ax + bx) / 2.0 + h * nx, (ay + by) / 2.0 + h * ny);
    let d = 2.0 * (ax * (by - my) + bx * (my - ay) + mx * (ay - by));
    if d.abs() < 1e-6 {
        return None;
    }
    let sq = |x: f64, y: f64| x * x + y * y;
    let cx = (sq(ax, ay) * (by - my) + sq(bx, by) * (my - ay) + sq(mx, my) * (ay - by)) / d;
    let cy = (sq(ax, ay) * (mx - bx) + sq(bx, by) * (ax - mx) + sq(mx, my) * (bx - ax)) / d;
    let r = ((ax - cx).powi(2) + (ay - cy).powi(2)).sqrt();
    let ang = |x: f64, y: f64| (y - cy).atan2(x - cx);
    let (t0, t1, tm) = (ang(ax, ay), ang(bx, by), ang(mx, my));
    let tau = std::f64::consts::TAU;
    let ccw = |from: f64, to: f64| (to - from).rem_euclid(tau);
    // Sweep from a to b passing through m.
    let sweep = if ccw(t0, tm) <= ccw(t0, t1) {
        ccw(t0, t1)
    } else {
        -(tau - ccw(t0, t1))
    };
    // Even, so the apex is one of the points.
    let n = ((sweep.abs() / 15f64.to_radians()).ceil() as usize).max(1) * 2;
    Some(
        (0..=n)
            .map(|i| {
                let t = t0 + sweep * i as f64 / n as f64;
                plane.at(cx + r * t.cos(), cy + r * t.sin())
            })
            .collect(),
    )
}

/// Closest distance from `p` to the polygon boundary (2D in `plane`).
pub(super) fn distance_to_boundary(plane: &DrawPlane, p: Point3, boundary: &[Point3]) -> f64 {
    let (px, py) = plane.local(p);
    let q = Point2::new(px, py);
    let n = boundary.len();
    (0..n)
        .map(|i| {
            let (ax, ay) = plane.local(boundary[i]);
            let (bx, by) = plane.local(boundary[(i + 1) % n]);
            let (a, b) = (Point2::new(ax, ay), Point2::new(bx, by));
            let ab = b - a;
            let t = ((q - a).dot(ab) / ab.dot(ab).max(1e-12)).clamp(0.0, 1.0);
            (a + ab * t).distance_to(q)
        })
        .fold(f64::INFINITY, f64::min)
}

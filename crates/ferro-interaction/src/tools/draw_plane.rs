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
    /// A horizontal plane at height `z` (mm), on `level` if given.
    pub fn horizontal(z: f64, level: Option<ElementId>) -> Self {
        DrawPlane {
            origin: Point3::new(0.0, 0.0, z),
            u: Vec3::X,
            v: Vec3::Y,
            n: UnitVec3::Z,
            face: None,
            level,
        }
    }

    /// The plane through `p` with normal `n`, on a picked `face` if given.
    pub fn on_face(p: Point3, n: UnitVec3, face: Option<(ElementId, FaceId)>) -> Self {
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

    /// The plane with u along `frame`'s red laid into it (v = n × u), when
    /// red is more than `ANGLE_TOL` off the normal; unchanged otherwise or
    /// without a frame.
    pub fn aligned(mut self, frame: Option<&ferro_core::geom::Plane>) -> Self {
        let Some(f) = frame else { return self };
        let (n, red) = (self.n.as_vec(), f.x_axis().as_vec());
        let laid = red - n * red.dot(n);
        if laid.length() <= ferro_core::math::tol::ANGLE_TOL {
            return self;
        }
        if let Some(u) = laid.normalize() {
            self.u = u.as_vec();
            self.v = n.cross(self.u);
        }
        self
    }

    /// u is model X (a horizontal plane's rectangle is `create_rectangle`).
    pub fn is_model_aligned(&self) -> bool {
        self.u.dot(Vec3::X) > 1.0 - 1e-9
    }

    /// Whether the plane faces up or down.
    pub fn is_horizontal(&self) -> bool {
        self.n.as_vec().z.abs() > 1.0 - 1e-9
    }

    /// `p` in the plane's (u, v) coordinates (mm).
    pub fn local(&self, p: Point3) -> (f64, f64) {
        let d = p - self.origin;
        (d.dot(self.u), d.dot(self.v))
    }

    /// The model point at plane coordinates (`a`, `b`) (mm).
    pub fn at(&self, a: f64, b: f64) -> Point3 {
        self.origin + self.u * a + self.v * b
    }

    /// `p` projected onto the plane along its normal.
    pub fn project(&self, p: Point3) -> Point3 {
        let d = p - self.origin;
        p - self.n.as_vec() * d.dot(self.n.as_vec())
    }
}

/// Closest distance from `p` to the polygon boundary (2D in `plane`).
pub fn distance_to_boundary(plane: &DrawPlane, p: Point3, boundary: &[Point3]) -> f64 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::geom::Plane;

    #[test]
    fn aligned_follows_the_frame_red_unless_it_is_along_the_normal() {
        let a = 30f64.to_radians();
        let turned = Plane::from_frame(
            Point3::ORIGIN,
            Vec3::new(a.cos(), a.sin(), 0.0),
            Vec3::new(-a.sin(), a.cos(), 0.0),
        )
        .unwrap();
        let p = DrawPlane::horizontal(0.0, None).aligned(Some(&turned));
        assert!(p.u.is_almost_equal(Vec3::new(a.cos(), a.sin(), 0.0)));
        assert!(p.v.is_almost_equal(Vec3::new(-a.sin(), a.cos(), 0.0)));
        assert!(!p.is_model_aligned());
        // Red a hair (below ANGLE_TOL) off the plane's normal: u stays.
        let e = ferro_core::math::tol::ANGLE_TOL * 0.5;
        let steep = Plane::from_frame(Point3::ORIGIN, Vec3::new(e, 0.0, 1.0), Vec3::Y).unwrap();
        let q = DrawPlane::horizontal(0.0, None).aligned(Some(&steep));
        assert!(q.u.is_almost_equal(Vec3::X) && q.is_model_aligned());
        assert!(DrawPlane::horizontal(0.0, None)
            .aligned(None)
            .is_model_aligned());
    }
}

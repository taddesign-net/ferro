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

    /// The plane with u along `frame`'s red laid into it (v = n × u), when
    /// that is not along the normal; unchanged without a frame.
    pub(super) fn aligned(mut self, frame: Option<&ferro_core::geom::Plane>) -> Self {
        let Some(f) = frame else { return self };
        let (n, red) = (self.n.as_vec(), f.x_axis().as_vec());
        if let Some(u) = (red - n * red.dot(n)).normalize() {
            self.u = u.as_vec();
            self.v = n.cross(self.u);
        }
        self
    }

    /// u is model X (a horizontal plane's rectangle is `create_rectangle`).
    pub fn is_model_aligned(&self) -> bool {
        self.u.dot(Vec3::X) > 1.0 - 1e-9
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

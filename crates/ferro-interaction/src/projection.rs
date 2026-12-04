//! The view projection that snapping reads (ADR 0038 §3.1).

use ferro_core::Point3;
use ferro_snap::Projector;

/// A view's projection: an origin-relative view-projection matrix and the
/// viewport rect in points, as the host's camera keeps them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Projection {
    /// Model point the matrix is relative to (mm), so far-off models keep
    /// sub-millimetre picks.
    pub origin: Point3,
    /// Column-major 4×4 view-projection matrix applied to `p - origin`.
    pub view_proj: [f32; 16],
    /// Viewport `[x, y, width, height]` in points.
    pub rect: [f32; 4],
}

impl Projector for Projection {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        let v = p - self.origin;
        let (x, y, z) = (v.x as f32, v.y as f32, v.z as f32);
        let m = &self.view_proj;
        let row = |i: usize| m[i] * x + m[4 + i] * y + m[8 + i] * z + m[12 + i];
        let w = row(3);
        if w <= 1e-6 {
            return None;
        }
        let (nx, ny) = (row(0) / w, row(1) / w);
        Some([
            self.rect[0] + (nx + 1.0) * 0.5 * self.rect[2],
            self.rect[1] + (1.0 - ny) * 0.5 * self.rect[3],
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plan view: 1 point per `mm_per_point` mm, looking down Z.
    fn plan(origin: Point3, mm_per_point: f32, rect: [f32; 4]) -> Projection {
        let (sx, sy) = (
            2.0 / (rect[2] * mm_per_point),
            2.0 / (rect[3] * mm_per_point),
        );
        let mut view_proj = [0.0; 16];
        view_proj[0] = sx;
        view_proj[5] = sy;
        view_proj[10] = -1e-6;
        view_proj[15] = 1.0;
        Projection {
            origin,
            view_proj,
            rect,
        }
    }

    #[test]
    fn origin_projects_to_the_rect_centre_and_y_points_up_the_screen() {
        let pr = plan(Point3::ORIGIN, 10.0, [100.0, 50.0, 800.0, 600.0]);
        let [cx, cy] = pr.project(Point3::ORIGIN).expect("in front");
        assert!(
            (cx - 500.0).abs() < 1e-3 && (cy - 350.0).abs() < 1e-3,
            "{cx} {cy}"
        );
        let [x, y] = pr
            .project(Point3::new(1000.0, 1000.0, 0.0))
            .expect("in front");
        assert!(
            (x - 600.0).abs() < 1e-3 && (y - 250.0).abs() < 1e-3,
            "{x} {y}"
        );
    }

    #[test]
    fn points_behind_the_eye_do_not_project() {
        let mut pr = plan(Point3::ORIGIN, 10.0, [0.0, 0.0, 800.0, 600.0]);
        pr.view_proj[15] = 0.0;
        assert_eq!(pr.project(Point3::ORIGIN), None);
    }

    #[test]
    fn five_km_out_keeps_a_millimetre_apart() {
        let far = Point3::new(5.0e6, -5.0e6, 0.0);
        let pr = plan(far, 0.01, [0.0, 0.0, 800.0, 600.0]);
        let a = pr.project(far).expect("a");
        let b = pr
            .project(Point3::new(5.0e6 + 1.0, -5.0e6, 0.0))
            .expect("b");
        assert!((b[0] - a[0] - 100.0).abs() < 1e-2, "{a:?} {b:?}");
    }
}

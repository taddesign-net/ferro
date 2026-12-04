//! The view projection that snapping reads (ADR 0038 §3.1).

use ferro_core::{Point3, Vec3};
use ferro_snap::{Projector, Ray};

/// A view's projection: an origin-relative view-projection matrix and the
/// viewport rect in points, as the host's camera keeps them.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Projection {
    /// Model point the matrix is relative to (mm), so far-off models keep
    /// sub-millimetre picks.
    pub origin: Point3,
    /// Column-major 4×4 view-projection matrix applied to `p - origin`,
    /// depth in [0, 1].
    pub view_proj: [f64; 16],
    /// Viewport `[x, y, width, height]` in points.
    pub rect: [f32; 4],
}

/// Height of a plan view's eye above its centre (mm).
const PLAN_EYE_MM: f64 = 100_000.0;

/// How the view spreads: the tangent of half the vertical field of view,
/// or the half view height (mm) of a parallel view.
#[derive(Clone, Copy)]
enum Spread {
    Perspective(f64),
    Parallel(f64),
}

impl Projection {
    /// A view from `eye` towards `target` with `up` as the screen up:
    /// perspective with the vertical field of view `fov_y` (radians), or
    /// with `parallel` the parallel view framed as the perspective one at
    /// the target. `None` when eye and target coincide, `up` lies along the
    /// view or `fov_y` is outside (0, π).
    pub fn looking(
        eye: Point3,
        target: Point3,
        up: Vec3,
        fov_y: f64,
        parallel: bool,
        rect: [f32; 4],
    ) -> Option<Projection> {
        if !(fov_y > 0.0 && fov_y < std::f64::consts::PI) {
            return None;
        }
        let t = (fov_y * 0.5).tan();
        let spread = if parallel {
            Spread::Parallel(eye.distance_to(target) * t)
        } else {
            Spread::Perspective(t)
        };
        Projection::build(eye, target, up, spread, rect)
    }

    /// A plan view down onto the horizontal plane through `centre`, screen
    /// up along +Y, `mm_per_point` model mm per screen point. `None` unless
    /// `mm_per_point` is positive and finite.
    pub fn plan(centre: Point3, mm_per_point: f64, rect: [f32; 4]) -> Option<Projection> {
        if !(mm_per_point > 0.0 && mm_per_point.is_finite()) {
            return None;
        }
        let half_height = mm_per_point * f64::from(rect[3].max(1.0)) * 0.5;
        Projection::build(
            centre + Vec3::Z * PLAN_EYE_MM,
            centre,
            Vec3::Y,
            Spread::Parallel(half_height),
            rect,
        )
    }

    /// Relative to `target`; near and far as the app camera keeps them.
    fn build(
        eye: Point3,
        target: Point3,
        up: Vec3,
        spread: Spread,
        rect: [f32; 4],
    ) -> Option<Projection> {
        let d = eye.distance_to(target);
        if !d.is_finite() {
            return None;
        }
        let f = (target - eye).normalize()?.as_vec();
        let s = f.cross(up).normalize()?.as_vec();
        let u = s.cross(f);
        let e = eye - target;
        let view = [
            s.x,
            u.x,
            -f.x,
            0.0,
            s.y,
            u.y,
            -f.y,
            0.0,
            s.z,
            u.z,
            -f.z,
            0.0,
            -s.dot(e),
            -u.dot(e),
            f.dot(e),
            1.0,
        ];
        let aspect = (f64::from(rect[2]) / f64::from(rect[3]).max(1.0)).max(0.01);
        let near = (d * 0.002).max(5.0);
        let far = d * 200.0 + 2_000_000.0;
        let proj = match spread {
            Spread::Perspective(t) if t > 0.0 => {
                let k = 1.0 / t;
                let c = far / (near - far);
                [
                    k / aspect,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    k,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    c,
                    -1.0,
                    0.0,
                    0.0,
                    near * c,
                    0.0,
                ]
            }
            Spread::Parallel(hh) if hh > 0.0 && hh.is_finite() => {
                // Depth from `far` behind the eye to `far` in front, so a
                // parallel view has no near clip in front of the model.
                let (n, fr) = (-far, far);
                [
                    1.0 / (hh * aspect),
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0 / hh,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1.0 / (n - fr),
                    0.0,
                    0.0,
                    0.0,
                    n / (n - fr),
                    1.0,
                ]
            }
            _ => return None,
        };
        Some(Projection {
            origin: target,
            view_proj: mul(&proj, &view),
            rect,
        })
    }

    /// Whether the view is parallel (orthographic): every ray has the same
    /// direction.
    pub fn is_parallel(&self) -> bool {
        let m = &self.view_proj;
        (m[3] * m[3] + m[7] * m[7] + m[11] * m[11]).sqrt() <= 1e-12 * m[15].abs()
    }

    /// The picking ray through the screen point `cursor` (points): from the
    /// eye in perspective, from the far distance behind the eye in a
    /// parallel view. `None` when the matrix is singular.
    pub fn ray(&self, cursor: [f32; 2]) -> Option<Ray> {
        let (w, h) = (
            f64::from(self.rect[2]).max(1.0),
            f64::from(self.rect[3]).max(1.0),
        );
        let nx = f64::from(cursor[0] - self.rect[0]) / w * 2.0 - 1.0;
        let ny = 1.0 - f64::from(cursor[1] - self.rect[1]) / h * 2.0;
        let inv = invert(&self.view_proj)?;
        let point = |c: [f64; 4]| {
            let q = mul_vec(&inv, c);
            (q[3].abs() > f64::MIN_POSITIVE)
                .then(|| self.origin + Vec3::new(q[0] / q[3], q[1] / q[3], q[2] / q[3]))
        };
        let on_near = point([nx, ny, 0.0, 1.0])?;
        if self.is_parallel() {
            let on_far = point([nx, ny, 1.0, 1.0])?;
            return Some(Ray {
                origin: on_near,
                dir: (on_far - on_near).normalize()?,
            });
        }
        // The eye is the point the matrix sends to w = 0 on the view axis.
        let eye = point([0.0, 0.0, 1.0, 0.0])?;
        Some(Ray {
            origin: eye,
            dir: (on_near - eye).normalize()?,
        })
    }

    /// Model length (mm) one screen point spans at `p`, across the screen:
    /// constant in a parallel view, growing with depth in perspective.
    /// `None` when `p` is at or behind the eye or the viewport has no
    /// height.
    pub fn mm_per_point(&self, p: Point3) -> Option<f64> {
        if self.rect[3] < 1.0 {
            return None;
        }
        let m = &self.view_proj;
        let v = p - self.origin;
        let w = m[3] * v.x + m[7] * v.y + m[11] * v.z + m[15];
        let k = (m[1] * m[1] + m[5] * m[5] + m[9] * m[9]).sqrt();
        if !(w > 0.0 && k > 0.0) {
            return None;
        }
        Some(2.0 * w / (k * f64::from(self.rect[3])))
    }
}

impl Projector for Projection {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        let v = p - self.origin;
        let c = mul_vec(&self.view_proj, [v.x, v.y, v.z, 1.0]);
        if c[3] <= 1e-6 {
            return None;
        }
        let (nx, ny) = (c[0] / c[3], c[1] / c[3]);
        let r = self.rect.map(f64::from);
        Some([
            (r[0] + (nx + 1.0) * 0.5 * r[2]) as f32,
            (r[1] + (1.0 - ny) * 0.5 * r[3]) as f32,
        ])
    }
}

/// Column-major 4×4 product `a · b`.
fn mul(a: &[f64; 16], b: &[f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

/// Column-major 4×4 matrix times a column vector.
fn mul_vec(m: &[f64; 16], v: [f64; 4]) -> [f64; 4] {
    std::array::from_fn(|r| (0..4).map(|k| m[k * 4 + r] * v[k]).sum())
}

/// Inverse of a column-major 4×4 matrix (Gauss–Jordan, partial pivoting);
/// `None` when singular.
fn invert(m: &[f64; 16]) -> Option<[f64; 16]> {
    let scale = m.iter().fold(0.0f64, |a, x| a.max(x.abs()));
    if !(scale > 0.0 && scale.is_finite()) {
        return None;
    }
    let mut a = [[0.0f64; 8]; 4];
    for (r, row) in a.iter_mut().enumerate() {
        for c in 0..4 {
            row[c] = m[c * 4 + r];
        }
        row[4 + r] = 1.0;
    }
    for col in 0..4 {
        let piv = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[piv][col].abs() <= 1e-14 * scale {
            return None;
        }
        a.swap(col, piv);
        let d = a[col][col];
        for x in a[col].iter_mut() {
            *x /= d;
        }
        let pivot_row = a[col];
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let k = row[col];
                for (x, p) in row.iter_mut().zip(pivot_row) {
                    *x -= k * p;
                }
            }
        }
    }
    let mut out = [0.0; 16];
    for (r, row) in a.iter().enumerate() {
        for c in 0..4 {
            out[c * 4 + r] = row[4 + c];
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::math::tol::VERTEX_TOL;

    const RECT: [f32; 4] = [100.0, 50.0, 800.0, 600.0];

    fn plan(centre: Point3, mm_per_point: f64, rect: [f32; 4]) -> Projection {
        Projection::plan(centre, mm_per_point, rect).expect("plan")
    }

    /// A view of `target` from `distance` mm away at `pitch_deg` above the
    /// horizon, from the south-west.
    fn looking(target: Point3, pitch_deg: f64, distance: f64, parallel: bool) -> Projection {
        let (p, y) = (pitch_deg.to_radians(), (-135f64).to_radians());
        let dir = Vec3::new(p.cos() * y.cos(), p.cos() * y.sin(), p.sin());
        Projection::looking(
            target + dir * distance,
            target,
            Vec3::Z,
            45f64.to_radians(),
            parallel,
            RECT,
        )
        .expect("looking")
    }

    fn miss(pr: &Projection, p: Point3) -> f64 {
        let s = pr.project(p).expect("in front");
        let r = pr.ray(s).expect("ray");
        r.at(r.param_of(p)).distance_to(p)
    }

    /// Where the ray through the screen point of `p` meets the plane z = `p.z`.
    fn pick_on_plane(pr: &Projection, p: Point3) -> Point3 {
        let r = pr.ray(pr.project(p).expect("in front")).expect("ray");
        let t = (p.z - r.origin.z) / r.dir.as_vec().z;
        r.at(t)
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
        let pe = looking(Point3::ORIGIN, 30.0, 10_000.0, false);
        let eye = pe.ray([500.0, 350.0]).expect("ray").origin;
        assert_eq!(pe.project(eye + (eye - Point3::ORIGIN)), None);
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

    #[test]
    fn ray_and_project_round_trip_at_0_30_45_degrees_and_in_plan() {
        let target = Point3::new(1000.0, 2000.0, 0.0);
        let points = [
            target,
            Point3::new(4000.0, -1500.0, 300.0),
            Point3::new(-2500.0, 3500.0, 2800.0),
        ];
        for parallel in [false, true] {
            for pitch in [0.0, 30.0, 45.0] {
                let pr = looking(target, pitch, 20_000.0, parallel);
                assert_eq!(pr.is_parallel(), parallel);
                for p in points {
                    let d = miss(&pr, p);
                    assert!(d < VERTEX_TOL, "{pitch}° parallel={parallel} {p:?}: {d}");
                }
            }
        }
        let pp = plan(target, 5.0, RECT);
        assert!(pp.is_parallel());
        for p in points {
            assert!(miss(&pp, p) < VERTEX_TOL, "plan {p:?}");
        }
    }

    #[test]
    fn a_pick_5_km_out_lands_within_vertex_tol() {
        let far = Point3::new(5.0e6, -5.0e6, 0.0);
        let near_far = Point3::new(5.0e6 + 1234.5, -5.0e6 - 678.9, 0.0);
        let pp = plan(far, 2.0, RECT);
        let d = pick_on_plane(&pp, near_far).distance_to(near_far);
        assert!(d < VERTEX_TOL, "plan: {d}");
        for parallel in [false, true] {
            for pitch in [30.0, 45.0] {
                let pr = looking(far, pitch, 15_000.0, parallel);
                let d = pick_on_plane(&pr, near_far).distance_to(near_far);
                assert!(d < VERTEX_TOL, "{pitch}° parallel={parallel}: {d}");
            }
        }
    }

    #[test]
    fn parallel_rays_start_behind_the_eye_and_perspective_rays_at_it() {
        let target = Point3::new(0.0, 0.0, 0.0);
        let eye_dist = 20_000.0;
        let pr = looking(target, 30.0, eye_dist, false);
        let r = pr.ray([500.0, 350.0]).expect("ray");
        assert!((r.origin.distance_to(target) - eye_dist).abs() < 1e-6);
        let pp = looking(target, 30.0, eye_dist, true);
        let r = pp.ray([500.0, 350.0]).expect("ray");
        let behind = eye_dist * 200.0 + 2_000_000.0;
        assert!((r.origin.distance_to(target) - eye_dist - behind).abs() < 1e-3);
        // A point a metre behind the eye is still ahead of a parallel ray.
        let eye = pr.ray([500.0, 350.0]).expect("ray").origin;
        let back = eye + (eye - target).normalize().expect("view").as_vec() * 1000.0;
        assert!(r.param_of(back) > 0.0);
    }

    #[test]
    fn mm_per_point_matches_the_ray_spread() {
        let target = Point3::new(300.0, -200.0, 0.0);
        let pp = plan(target, 7.5, RECT);
        assert!((pp.mm_per_point(target).expect("plan") - 7.5).abs() < 1e-9);
        assert!((pp.mm_per_point(Point3::new(9e5, 9e5, 4e3)).expect("plan") - 7.5).abs() < 1e-9);
        for parallel in [false, true] {
            let pr = looking(target, 30.0, 20_000.0, parallel);
            let a = pr.mm_per_point(target).expect("at target");
            let expect = 2.0 * 20_000.0 * (22.5f64).to_radians().tan() / 600.0;
            assert!((a - expect).abs() < expect * 1e-9, "{a} {expect}");
            let s = pr.project(target).expect("target");
            // Measured in the plane through the target, square to the view.
            let f = pr.ray(s).expect("centre ray").dir.as_vec();
            let r = pr.ray([s[0], s[1] - 100.0]).expect("ray");
            let q = r.at((target - r.origin).dot(f) / r.dir.as_vec().dot(f));
            let k = q.distance_to(target) / (100.0 * a);
            assert!((k - 1.0).abs() < 1e-3, "{k}");
        }
        let pe = looking(target, 30.0, 20_000.0, false);
        let eye = pe.ray([0.0, 0.0]).expect("ray").origin;
        let twice = eye + (target - eye) * 2.0;
        let k = pe.mm_per_point(twice).expect("far") / pe.mm_per_point(target).expect("near");
        assert!((k - 2.0).abs() < 1e-9, "{k}");
    }

    #[test]
    fn degenerate_inputs_give_none() {
        let p = Point3::new(10.0, 20.0, 30.0);
        let fov = 45f64.to_radians();
        assert!(Projection::looking(p, p, Vec3::Z, fov, false, RECT).is_none());
        assert!(Projection::looking(p + Vec3::Z, p, Vec3::Z, fov, false, RECT).is_none());
        assert!(Projection::looking(p + Vec3::X, p, Vec3::Z, 0.0, false, RECT).is_none());
        assert!(Projection::looking(p + Vec3::X, p, Vec3::Z, f64::NAN, true, RECT).is_none());
        for mpp in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(Projection::plan(p, mpp, RECT).is_none(), "{mpp}");
        }
        let zero = Projection {
            origin: p,
            view_proj: [0.0; 16],
            rect: RECT,
        };
        assert!(zero.ray([0.0, 0.0]).is_none());
        let flat = plan(p, 1.0, [0.0, 0.0, 800.0, 0.0]);
        assert!(flat.mm_per_point(p).is_none());
        assert!(flat.ray([400.0, 0.0]).is_some());
        let pe = looking(p, 30.0, 10_000.0, false);
        let eye = pe.ray([0.0, 0.0]).expect("ray").origin;
        assert!(pe.mm_per_point(eye + (eye - p)).is_none());
        // Straight down still has a screen up when `up` is not vertical.
        assert!(Projection::looking(p + Vec3::Z, p, Vec3::Y, fov, false, RECT).is_some());
    }
}

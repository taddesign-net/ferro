//! Orbit camera (Z up). Rendering is camera-relative (D-05): GPU positions are
//! `f32` offsets from `origin`, picking and snapping stay in `f64`.

use ferro_core::{BoundingBox3, Point3, UnitVec3, Vec3};
use ferro_snap::{Projector, Ray};
use glam::{Mat4, Vec3 as G3, Vec4};

/// Pitch of Top / Bottom views, degrees (as the Ribbon's Top view).
pub const TOP_PITCH_DEG: f64 = 89.9;
/// Views this close to straight down / up (degrees) count as Top / Bottom.
pub const VERTICAL_DEG: f64 = 0.5;

#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub target: Point3,
    /// Radians from +X, counter-clockwise seen from above.
    pub yaw: f64,
    /// Radians above the horizon.
    pub pitch: f64,
    /// Distance from target (mm).
    pub distance: f64,
    pub fov_y: f64,
    /// Orthographic (parallel) projection.
    pub parallel: bool,
    /// Radians the view is turned about the view direction (View Cube
    /// roll arrows); 0 = upright.
    pub roll: f64,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        OrbitCamera {
            target: Point3::new(2000.0, 2000.0, 0.0),
            yaw: (-60f64).to_radians(),
            pitch: 30f64.to_radians(),
            distance: 20_000.0,
            fov_y: 45f64.to_radians(),
            parallel: false,
            roll: 0.0,
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Point3 {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        self.target + Vec3::new(cp * self.yaw.cos(), cp * self.yaw.sin(), sp) * self.distance
    }

    /// Unit screen right, screen up and eye direction (from the target
    /// towards the eye), roll applied. Straight down / up views take their
    /// up from the yaw. Rendering, panning and the View Cube use these.
    pub fn axes(&self) -> (Vec3, Vec3, Vec3) {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        let eye = Vec3::new(cp * self.yaw.cos(), cp * self.yaw.sin(), sp);
        // (−eye) × Z, normalised: independent of pitch, so it also holds
        // looking straight down.
        let right = Vec3::new(-self.yaw.sin(), self.yaw.cos(), 0.0);
        let up = eye.cross(right);
        let (sr, cr) = self.roll.sin_cos();
        (right * cr + up * sr, up * cr - right * sr, eye)
    }

    /// The roll (radians) that makes `up` the screen up for this yaw and
    /// pitch: the inverse of [`OrbitCamera::axes`].
    pub fn roll_for_up(&self, up: Vec3) -> f64 {
        let upright = OrbitCamera {
            roll: 0.0,
            ..self.clone()
        };
        let (r, u, _) = upright.axes();
        let (x, y) = (up.dot(r), up.dot(u));
        if x.hypot(y) <= 1e-12 {
            return 0.0;
        }
        (-x).atan2(y)
    }

    /// Turn so the eye lies along `eye_dir` from the target (the view looks
    /// along −`eye_dir`) with `up` as the screen up as far as it allows.
    /// Views within [`VERTICAL_DEG`] of straight down / up become Top /
    /// Bottom views at ±[`TOP_PITCH_DEG`], their yaw taken from `up` (or
    /// the current screen up when `up` is vertical). Target and distance
    /// are kept; a zero `eye_dir` changes nothing.
    pub fn look_along(&mut self, eye_dir: Vec3, up: Vec3) {
        let Some(e) = eye_dir.normalize().map(|u| u.as_vec()) else {
            return;
        };
        if e.z.abs() >= (90.0 - VERTICAL_DEG).to_radians().sin() {
            let flat = Vec3::new(up.x, up.y, 0.0);
            let flat = if flat.length() > 1e-9 {
                flat
            } else {
                let (r, u, _) = self.axes();
                let pick = if u.x.hypot(u.y) > 1e-9 { u } else { r };
                Vec3::new(pick.x, pick.y, 0.0)
            };
            // Upright Top views look north-up for yaw −90°: their screen
            // up is (−cos yaw, −sin yaw); Bottom views the opposite.
            let sign = e.z.signum();
            self.yaw = (-sign * flat.y).atan2(-sign * flat.x);
            self.pitch = sign * TOP_PITCH_DEG.to_radians();
            self.roll = 0.0;
            return;
        }
        self.yaw = e.y.atan2(e.x);
        self.pitch = e.z.clamp(-1.0, 1.0).asin();
        self.roll = 0.0;
        let up = up - e * up.dot(e);
        if up.length() > 1e-9 {
            let roll = self.roll_for_up(up);
            // Upright is exact: no drift from a model Z hint.
            self.roll = if roll.abs() < 1e-12 { 0.0 } else { roll };
        }
    }

    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }

    /// Pan by screen pixels.
    pub fn pan(&mut self, dx: f64, dy: f64, viewport_h: f64) {
        let world_per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_h.max(1.0);
        let (right, up, _) = self.axes();
        self.target = self.target - right * (dx * world_per_px) + up * (dy * world_per_px);
    }

    /// Zoom by a factor (> 1 = closer), moving towards `focus` when given.
    pub fn zoom(&mut self, factor: f64, focus: Option<Point3>) {
        let factor = factor.clamp(0.2, 5.0);
        let new_d = (self.distance / factor).clamp(50.0, 5_000_000.0);
        if let Some(f) = focus {
            let k = 1.0 - new_d / self.distance;
            self.target = self.target + (f - self.target) * k;
        }
        self.distance = new_d;
    }

    pub fn zoom_extents(&mut self, bb: Option<BoundingBox3>) {
        let Some(bb) = bb else {
            *self = OrbitCamera {
                yaw: self.yaw,
                pitch: self.pitch,
                ..Default::default()
            };
            return;
        };
        self.target = bb.center();
        let r = (bb.size().length() * 0.5).max(1000.0);
        self.distance = r / (self.fov_y * 0.5).sin() * 1.1;
    }

    /// Turn to a yaw / pitch (degrees), upright (roll 0).
    pub fn set_view(&mut self, yaw_deg: f64, pitch_deg: f64) {
        self.yaw = yaw_deg.to_radians();
        self.pitch = pitch_deg.to_radians();
        self.roll = 0.0;
    }

    /// View-projection relative to `origin`, for a viewport aspect.
    pub fn view_proj(&self, origin: Point3, aspect: f32) -> Mat4 {
        let rel = |p: Point3| {
            let v = p - origin;
            G3::new(v.x as f32, v.y as f32, v.z as f32)
        };
        let (_, u, _) = self.axes();
        let up = G3::new(u.x as f32, u.y as f32, u.z as f32);
        let view = look_at_rh(rel(self.eye()), rel(self.target), up);
        let near = (self.distance * 0.002).max(5.0) as f32;
        let far = (self.distance * 200.0 + 2_000_000.0) as f32;
        let proj = if self.parallel {
            // Same framing as the perspective view at the target distance.
            let h = (self.distance * (self.fov_y * 0.5).tan()) as f32;
            orthographic_rh(h * aspect.max(0.01), h, -far, far)
        } else {
            perspective_rh(self.fov_y as f32, aspect.max(0.01), near, far)
        };
        proj * view
    }
}

/// Right-handed view matrix.
fn look_at_rh(eye: G3, center: G3, up: G3) -> Mat4 {
    let f = (center - eye).normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        Vec4::new(s.x, u.x, -f.x, 0.0),
        Vec4::new(s.y, u.y, -f.y, 0.0),
        Vec4::new(s.z, u.z, -f.z, 0.0),
        Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective with depth in [0, 1] (wgpu convention).
fn perspective_rh(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y * 0.5).tan();
    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

/// Right-handed orthographic projection with depth in [0, 1]; `hw`, `hh` are
/// half extents.
fn orthographic_rh(hw: f32, hh: f32, near: f32, far: f32) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(1.0 / hw, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0 / hh, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0 / (near - far), 0.0),
        Vec4::new(0.0, 0.0, near / (near - far), 1.0),
    )
}

/// Camera snapshot for one frame: projection and picking in a viewport rect.
#[derive(Debug, Clone, Copy)]
pub struct FrameCamera {
    pub view_proj: Mat4,
    pub inv_view_proj: Mat4,
    pub origin: Point3,
    /// Viewport rect in egui points: min x, min y, width, height.
    pub rect: [f32; 4],
    /// Eye and unit view direction, in `f64` for screen sizes.
    eye: Point3,
    forward: Vec3,
    /// tan(fov_y / 2).
    tan_half_fov: f64,
    /// Half the view height (mm) in parallel projection.
    parallel_half_height: Option<f64>,
}

impl FrameCamera {
    pub fn new(cam: &OrbitCamera, origin: Point3, rect: [f32; 4]) -> FrameCamera {
        let vp = cam.view_proj(origin, rect[2] / rect[3].max(1.0));
        let eye = cam.eye();
        let tan_half_fov = (cam.fov_y * 0.5).tan();
        FrameCamera {
            view_proj: vp,
            inv_view_proj: vp.inverse(),
            origin,
            rect,
            eye,
            forward: (cam.target - eye)
                .normalize()
                .map(|u| u.as_vec())
                .unwrap_or(-Vec3::Z),
            tan_half_fov,
            parallel_half_height: cam.parallel.then_some(cam.distance * tan_half_fov),
        }
    }

    /// Picking ray through a screen position (egui points).
    pub fn ray(&self, pos: [f32; 2]) -> Ray {
        let nx = (pos[0] - self.rect[0]) / self.rect[2] * 2.0 - 1.0;
        let ny = 1.0 - (pos[1] - self.rect[1]) / self.rect[3] * 2.0;
        let un = |z: f32| {
            let p = self.inv_view_proj * Vec4::new(nx, ny, z, 1.0);
            let p = p / p.w;
            self.origin + Vec3::new(p.x as f64, p.y as f64, p.z as f64)
        };
        let a = un(0.0);
        let b = un(1.0);
        Ray {
            origin: a,
            dir: (b - a).normalize().unwrap_or(-UnitVec3::Z),
        }
    }
}

impl FrameCamera {
    /// Model length (mm) one screen point spans at `p`, measured across
    /// the screen. Constant over the view in parallel projection, growing
    /// with depth in perspective. `None` when `p` is at or behind the eye
    /// or the viewport has no height.
    pub fn mm_per_point(&self, p: Point3) -> Option<f64> {
        if self.rect[3] < 1.0 {
            return None;
        }
        // In `f64` from the camera: the `f32` inverse view-projection is
        // a few per cent off at depth.
        let half = match self.parallel_half_height {
            Some(h) => h,
            None => {
                let depth = (p - self.eye).dot(self.forward);
                if depth <= 0.0 {
                    return None;
                }
                depth * self.tan_half_fov
            }
        };
        Some(2.0 * half / f64::from(self.rect[3]))
    }

    /// Unit direction from `p` towards the eye (in parallel projection,
    /// against the view). `None` when `p` is at or behind the eye.
    pub fn toward_eye(&self, p: Point3) -> Option<UnitVec3> {
        if self.parallel_half_height.is_some() {
            return (-self.forward).normalize();
        }
        let v = self.eye - p;
        if v.dot(self.forward) >= 0.0 {
            return None;
        }
        v.normalize()
    }
}

impl FrameCamera {
    /// The visible part of model segment `a`–`b` on screen (egui points):
    /// cut where it passes behind the eye, then to the viewport grown by
    /// `margin` points. `None` when nothing of it shows.
    pub fn clip_segment(&self, a: Point3, b: Point3, margin: f32) -> Option<[[f32; 2]; 2]> {
        let clip = |p: Point3| {
            let v = p - self.origin;
            self.view_proj * Vec4::new(v.x as f32, v.y as f32, v.z as f32, 1.0)
        };
        let (mut ca, mut cb) = (clip(a), clip(b));
        // Perspective `w` is the depth in mm; keep a millimetre in front.
        const NEAR_W: f32 = 1.0;
        if ca.w < NEAR_W && cb.w < NEAR_W {
            return None;
        }
        if ca.w < NEAR_W || cb.w < NEAR_W {
            let t = (NEAR_W - ca.w) / (cb.w - ca.w);
            let cut = ca + (cb - ca) * t;
            if ca.w < NEAR_W {
                ca = cut;
            } else {
                cb = cut;
            }
        }
        let screen = |c: Vec4| {
            [
                self.rect[0] + (c.x / c.w + 1.0) * 0.5 * self.rect[2],
                self.rect[1] + (1.0 - c.y / c.w) * 0.5 * self.rect[3],
            ]
        };
        let (p, q) = (screen(ca), screen(cb));
        let lo = [self.rect[0] - margin, self.rect[1] - margin];
        let hi = [
            self.rect[0] + self.rect[2] + margin,
            self.rect[1] + self.rect[3] + margin,
        ];
        // Liang–Barsky against the grown viewport.
        let d = [q[0] - p[0], q[1] - p[1]];
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        for k in 0..2 {
            for (num, den) in [(p[k] - lo[k], -d[k]), (hi[k] - p[k], d[k])] {
                if den.abs() < 1e-12 {
                    if num < 0.0 {
                        return None;
                    }
                } else {
                    let t = num / den;
                    if den < 0.0 {
                        t0 = t0.max(t);
                    } else {
                        t1 = t1.min(t);
                    }
                }
            }
        }
        (t0 <= t1).then(|| {
            [
                [p[0] + d[0] * t0, p[1] + d[1] * t0],
                [p[0] + d[0] * t1, p[1] + d[1] * t1],
            ]
        })
    }
}

impl Projector for FrameCamera {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        let v = p - self.origin;
        let c = self.view_proj * Vec4::new(v.x as f32, v.y as f32, v.z as f32, 1.0);
        if c.w <= 1e-6 {
            return None;
        }
        let (nx, ny) = (c.x / c.w, c.y / c.w);
        Some([
            self.rect[0] + (nx + 1.0) * 0.5 * self.rect[2],
            self.rect[1] + (1.0 - ny) * 0.5 * self.rect[3],
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_through_projected_point_hits_it() {
        let cam = OrbitCamera::default();
        let fc = FrameCamera::new(
            &cam,
            Point3::new(1000.0, 1000.0, 0.0),
            [0.0, 0.0, 800.0, 600.0],
        );
        let p = Point3::new(3000.0, 4000.0, 500.0);
        let s = fc.project(p).unwrap();
        let r = fc.ray(s);
        let t = r.param_of(p);
        assert!(r.at(t).distance_to(p) < 5.0, "{}", r.at(t).distance_to(p));
    }

    #[test]
    fn parallel_projection_picks_too() {
        let cam = OrbitCamera {
            parallel: true,
            ..Default::default()
        };
        let fc = FrameCamera::new(
            &cam,
            Point3::new(1000.0, 1000.0, 0.0),
            [0.0, 0.0, 800.0, 600.0],
        );
        let p = Point3::new(3000.0, 4000.0, 500.0);
        let s = fc.project(p).unwrap();
        let r = fc.ray(s);
        let t = r.param_of(p);
        assert!(r.at(t).distance_to(p) < 5.0);
        // All rays are parallel.
        let r2 = fc.ray([10.0, 10.0]);
        assert!(r.dir.dot(r2.dir) > 1.0 - 1e-9);
    }

    #[test]
    fn mm_per_point_scales_with_depth_and_projection() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        let cam = OrbitCamera::default();
        let fc = FrameCamera::new(&cam, Point3::new(0.0, 0.0, 0.0), rect);
        // At the target: the view spans 2 d tan(fov / 2) over 600 points.
        let expect = 2.0 * cam.distance * (cam.fov_y * 0.5).tan() / 600.0;
        let at = fc.mm_per_point(cam.target).unwrap();
        assert!((at - expect).abs() < expect * 0.01, "{at} vs {expect}");
        // Twice as far from the eye: twice the length per point.
        let far = cam.eye() + (cam.target - cam.eye()) * 2.0;
        let k = fc.mm_per_point(far).unwrap() / at;
        assert!((k - 2.0).abs() < 0.02, "{k}");
        // Parallel: the same everywhere.
        let par = OrbitCamera {
            parallel: true,
            ..Default::default()
        };
        let fp = FrameCamera::new(&par, Point3::ORIGIN, rect);
        let a = fp.mm_per_point(par.target).unwrap();
        let b = fp.mm_per_point(far).unwrap();
        assert!((a - b).abs() < a * 1e-3, "{a} {b}");
        // ... and it matches the projection: 100 points up the screen.
        let s = fp.project(par.target).unwrap();
        let r = fp.ray([s[0], s[1] - 100.0]);
        let q = r.at(r.param_of(par.target));
        let k = q.distance_to(par.target) / (a * 100.0);
        assert!((k - 1.0).abs() < 0.01, "{k}");
        // Degenerate: behind the eye, or a viewport with no height.
        let behind = cam.eye() + (cam.eye() - cam.target);
        assert!(fc.mm_per_point(behind).is_none());
        let flat = FrameCamera::new(&cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 0.0]);
        assert!(flat.mm_per_point(cam.target).is_none());
        // Toward the eye from the target is the reversed view direction.
        let t = fc.toward_eye(cam.target).unwrap();
        let back = (cam.eye() - cam.target).normalize().unwrap();
        assert!(t.dot(back) > 1.0 - 1e-6);
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn axes_are_the_view_projection_axes_and_roll_turns_them() {
        let mut cam = OrbitCamera::default();
        cam.set_view(-90.0, 0.0);
        let (r, u, e) = cam.axes();
        assert!(near(r, Vec3::X) && near(u, Vec3::Z) && near(e, -Vec3::Y));
        // Roll +90°: model up now points to screen left, screen up is −X.
        cam.roll = std::f64::consts::FRAC_PI_2;
        let (r, u, e2) = cam.axes();
        assert!(
            near(r, Vec3::Z) && near(u, -Vec3::X) && near(e2, e),
            "{r:?} {u:?}"
        );
        assert!((cam.roll_for_up(u) - cam.roll).abs() < 1e-12);
        // Roll −90°.
        cam.roll = -std::f64::consts::FRAC_PI_2;
        let (r, u, _) = cam.axes();
        assert!(near(r, -Vec3::Z) && near(u, Vec3::X));
        // The rendered view agrees: a point to the screen right of the
        // target projects to the right.
        let fc = FrameCamera::new(&cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
        let c = fc.project(cam.target).unwrap();
        let p = fc.project(cam.target + r * 1000.0).unwrap();
        let q = fc.project(cam.target + u * 1000.0).unwrap();
        assert!(
            p[0] > c[0] + 1.0 && (p[1] - c[1]).abs() < 0.5,
            "{c:?} {p:?}"
        );
        assert!(
            q[1] < c[1] - 1.0 && (q[0] - c[0]).abs() < 0.5,
            "{c:?} {q:?}"
        );
        // Panning moves along the rolled axes.
        let t0 = cam.target;
        cam.pan(-10.0, 0.0, 600.0);
        let moved = (cam.target - t0).normalize().unwrap().as_vec();
        assert!(near(moved, r), "{moved:?}");
    }

    #[test]
    fn look_along_faces_a_plane_square() {
        // A 30° slope facing south-east, 5 km from the origin.
        let n = Vec3::new(
            0.5f64.sqrt() * 0.5,
            -(0.5f64.sqrt()) * 0.5,
            3f64.sqrt() * 0.5,
        );
        for at in [
            Point3::new(5_000_000.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
        ] {
            let mut cam = OrbitCamera {
                target: at,
                ..Default::default()
            };
            cam.look_along(n, Vec3::Z);
            let (_, u, e) = cam.axes();
            assert!(near(e, n), "{e:?}");
            assert!(cam.roll.abs() < 1e-12);
            assert!(u.z > 0.0);
            let fc = FrameCamera::new(&cam, at, [0.0, 0.0, 800.0, 600.0]);
            let c = fc.project(at).unwrap();
            assert!((c[0] - 400.0).abs() < 0.01 && (c[1] - 300.0).abs() < 0.01);
            let ray = fc.ray([400.0, 300.0]);
            assert!(ray.dir.as_vec().dot(n) < -1.0 + 1e-6);
        }
        // A vertical face, up = the plane's own up (a tilted reference
        // plane): rolled.
        let mut cam = OrbitCamera::default();
        let x = Vec3::new(0.0, 0.0, 1.0);
        cam.look_along(Vec3::X, Vec3::new(0.0, 1.0, 0.0));
        let (r, u, e) = cam.axes();
        assert!(near(e, Vec3::X) && near(u, Vec3::Y), "{r:?} {u:?}");
        assert!(near(r, -x) || near(r, x));
        // Horizontal: a Top view, yaw from the up hint (north up).
        cam.look_along(Vec3::Z, Vec3::Y);
        assert!((cam.pitch - TOP_PITCH_DEG.to_radians()).abs() < 1e-12);
        let (_, u, _) = cam.axes();
        assert!(u.y > 0.99, "{u:?}");
        // Vertical up hint on a horizontal face: keeps the screen up.
        cam.look_along(Vec3::Z, Vec3::Z);
        let (_, u2, _) = cam.axes();
        assert!(near(u, u2));
        // From below: a Bottom view.
        cam.look_along(-Vec3::Z, Vec3::Y);
        assert!(cam.pitch < -1.5);
        // Degenerate direction: unchanged.
        let before = cam.clone();
        cam.look_along(Vec3::ZERO, Vec3::Z);
        assert_eq!(cam.yaw, before.yaw);
    }

    #[test]
    fn zoom_towards_focus_moves_target() {
        let mut cam = OrbitCamera::default();
        let before = cam.target;
        cam.zoom(2.0, Some(Point3::new(10_000.0, 0.0, 0.0)));
        assert!(cam.distance < 20_000.0);
        assert!(cam.target.x > before.x);
    }

    #[test]
    fn clip_segment_cuts_behind_the_eye_and_to_the_viewport() {
        let cam = OrbitCamera::default();
        let rect = [0.0, 0.0, 800.0, 600.0];
        let fc = FrameCamera::new(&cam, Point3::ORIGIN, rect);
        let inside =
            |p: [f32; 2]| (-10.0..=810.0).contains(&p[0]) && (-10.0..=610.0).contains(&p[1]);
        // Basic: a short visible segment is unchanged.
        let (a, b) = (
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(3000.0, 2000.0, 0.0),
        );
        let s = fc.clip_segment(a, b, 10.0).expect("visible");
        let (pa, pb) = (fc.project(a).expect("a"), fc.project(b).expect("b"));
        assert!((s[0][0] - pa[0]).abs() < 0.01 && (s[1][1] - pb[1]).abs() < 0.01);
        // A 100 km line through the target and past the eye: cut, bounded.
        let eye = cam.eye();
        let d = (eye - cam.target).normalize().expect("dir").as_vec();
        let s = fc
            .clip_segment(
                cam.target - d * 50_000_000.0,
                cam.target + d * 50_000_000.0,
                10.0,
            )
            .expect("the front half shows");
        assert!(inside(s[0]) && inside(s[1]), "{s:?}");
        // Degenerate: entirely behind the eye.
        assert!(fc
            .clip_segment(eye + d * 1000.0, eye + d * 5000.0, 10.0)
            .is_none());
        // Off to the side: nothing.
        let far = cam.target + d.cross(Vec3::Z) * 10_000_000.0;
        assert!(fc.clip_segment(far, far + Vec3::Z * 100.0, 10.0).is_none());
    }
}

//! Orbit camera (Z up). Rendering is camera-relative (D-05): GPU positions are
//! `f32` offsets from `origin`, picking and snapping stay in `f64`.

use ferro_core::{BoundingBox3, Point3, UnitVec3, Vec3};
use ferro_snap::{Projector, Ray};
use glam::{Mat4, Vec3 as G3, Vec4};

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
        }
    }
}

impl OrbitCamera {
    pub fn eye(&self) -> Point3 {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        self.target + Vec3::new(cp * self.yaw.cos(), cp * self.yaw.sin(), sp) * self.distance
    }

    pub fn orbit(&mut self, dx: f64, dy: f64) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.55, 1.55);
    }

    /// Pan by screen pixels.
    pub fn pan(&mut self, dx: f64, dy: f64, viewport_h: f64) {
        let world_per_px = 2.0 * self.distance * (self.fov_y * 0.5).tan() / viewport_h.max(1.0);
        let fwd = (self.target - self.eye())
            .normalize()
            .map(|u| u.as_vec())
            .unwrap_or(Vec3::Y);
        let right = fwd
            .cross(Vec3::Z)
            .normalize()
            .map(|u| u.as_vec())
            .unwrap_or(Vec3::X);
        let up = right.cross(fwd);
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

    pub fn set_view(&mut self, yaw_deg: f64, pitch_deg: f64) {
        self.yaw = yaw_deg.to_radians();
        self.pitch = pitch_deg.to_radians();
    }

    /// Unit direction from the target to the eye.
    fn back(&self) -> Vec3 {
        let (cp, sp) = (self.pitch.cos(), self.pitch.sin());
        Vec3::new(cp * self.yaw.cos(), cp * self.yaw.sin(), sp)
    }

    /// Move the camera so the eye is at `eye`, view direction unchanged.
    fn set_eye(&mut self, eye: Point3) {
        self.target = eye - self.back() * self.distance;
    }

    /// Unit right, up and forward (eye to target) directions of the view,
    /// as [`OrbitCamera::view_proj`] builds them.
    pub fn basis(&self) -> (Vec3, Vec3, Vec3) {
        let f = -self.back();
        let up = if self.pitch.abs() > 1.54 {
            Vec3::new(-self.yaw.cos(), -self.yaw.sin(), 0.0)
        } else {
            Vec3::Z
        };
        let r = f
            .cross(up)
            .normalize()
            .map(|u| u.as_vec())
            .unwrap_or(Vec3::X);
        (r, r.cross(f), f)
    }

    /// Zoom Window: the screen rectangle `a`–`b` (points) of viewport
    /// `rect` (min x, min y, width, height) fills the view. `focus` is the
    /// model point seen at the rectangle's centre (the surface there); it
    /// becomes the target, and the rectangle is filled at its depth.
    /// Without one, the point at the target's depth is used. `false` for
    /// an empty rectangle or viewport.
    pub fn zoom_window(
        &mut self,
        rect: [f32; 4],
        a: [f32; 2],
        b: [f32; 2],
        focus: Option<Point3>,
    ) -> bool {
        let (w, h) = (f64::from(rect[2]), f64::from(rect[3]));
        let (dx, dy) = (
            f64::from((a[0] - b[0]).abs()),
            f64::from((a[1] - b[1]).abs()),
        );
        if w < 1.0 || h < 1.0 || dx < 1.0 || dy < 1.0 {
            return false;
        }
        let cx = f64::from((a[0] + b[0]) * 0.5 - rect[0]);
        let cy = f64::from((a[1] + b[1]) * 0.5 - rect[1]);
        let (nx, ny) = (cx / w * 2.0 - 1.0, 1.0 - cy / h * 2.0);
        let half_h = self.distance * (self.fov_y * 0.5).tan();
        let (r, u, f) = self.basis();
        let eye = self.eye();
        let on_plane = self.target + r * (nx * half_h * w / h) + u * (ny * half_h);
        let (p, depth) = match focus.map(|p| (p, (p - eye).dot(f))) {
            Some((p, d)) if self.parallel || d > 1.0 => (p, d),
            _ => (on_plane, self.distance),
        };
        let depth = if self.parallel { self.distance } else { depth };
        self.target = p;
        self.distance = (depth * (dx / w).max(dy / h)).clamp(50.0, 5_000_000.0);
        true
    }

    /// Look Around: turn the view about the eye by a screen drag (points),
    /// the eye staying where it is; dragging right looks right.
    pub fn look_around(&mut self, dx: f64, dy: f64) {
        let eye = self.eye();
        self.yaw -= dx * LOOK_RAD_PER_POINT;
        self.pitch = (self.pitch + dy * LOOK_RAD_PER_POINT).clamp(-1.55, 1.55);
        self.set_eye(eye);
    }

    /// Walk: move the eye `ahead` mm along the level view direction,
    /// `side` mm to the right and `rise` mm up, then turn `turn` radians
    /// to the left (counter-clockwise seen from above) about the eye.
    pub fn walk(&mut self, ahead: f64, side: f64, rise: f64, turn: f64) {
        let fwd = Vec3::new(-self.yaw.cos(), -self.yaw.sin(), 0.0);
        let right = Vec3::new(-self.yaw.sin(), self.yaw.cos(), 0.0);
        let eye = self.eye() + fwd * ahead + right * side + Vec3::Z * rise;
        self.yaw += turn;
        self.set_eye(eye);
    }

    /// Position Camera: the eye at `eye`, looking at `look_at` when given,
    /// else level along the current view direction; perspective.
    pub fn position(&mut self, eye: Point3, look_at: Option<Point3>) {
        self.parallel = false;
        match look_at.map(|p| p - eye).filter(|d| d.length() > 1.0) {
            Some(d) => {
                let l = d.length();
                self.yaw = (-d.y).atan2(-d.x);
                self.pitch = (-d.z / l).asin().clamp(-1.55, 1.55);
                self.distance = l.max(POSITION_DISTANCE_MIN);
            }
            None => {
                self.pitch = 0.0;
                self.distance = POSITION_DISTANCE;
            }
        }
        self.set_eye(eye);
    }

    /// The same view: yaw, pitch, target, distance and projection.
    pub fn same_view(&self, other: &OrbitCamera) -> bool {
        self.yaw == other.yaw
            && self.pitch == other.pitch
            && self.target == other.target
            && self.distance == other.distance
            && self.parallel == other.parallel
    }

    /// View-projection relative to `origin`, for a viewport aspect.
    pub fn view_proj(&self, origin: Point3, aspect: f32) -> Mat4 {
        let rel = |p: Point3| {
            let v = p - origin;
            G3::new(v.x as f32, v.y as f32, v.z as f32)
        };
        let up = if self.pitch.abs() > 1.54 {
            // Looking straight down/up: use yaw direction as up.
            G3::new(-(self.yaw.cos() as f32), -(self.yaw.sin() as f32), 0.0)
        } else {
            G3::Z
        };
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

/// Eye height above the picked point for Position Camera, mm (ADR 0035 §5).
pub const EYE_HEIGHT: f64 = 1600.0;
/// Target distance after Position Camera without a look-at point, mm.
const POSITION_DISTANCE: f64 = 5000.0;
/// Shortest target distance after Position Camera, mm.
const POSITION_DISTANCE_MIN: f64 = 500.0;
/// Look Around turn per dragged point, radians.
const LOOK_RAD_PER_POINT: f64 = 0.004;
/// A view held this long (seconds) before it changes goes into Previous.
const SETTLE_SECS: f64 = 0.4;
/// Views Previous can step back through.
const HISTORY_MAX: usize = 50;

/// A SketchUp camera tool; while one runs it takes the viewport's primary
/// button, Esc ends it (ADR 0030 §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraTool {
    /// Drag a rectangle to fill the view with it.
    ZoomWindow,
    /// Click where to stand, or drag from there to where to look.
    PositionCamera,
    /// Drag to walk: up / down goes ahead / back, left / right turns.
    Walk,
    /// Drag to turn the view about the eye.
    LookAround,
}

impl CameraTool {
    /// The prompt shown while the tool runs.
    pub fn prompt(self) -> &'static str {
        match self {
            CameraTool::ZoomWindow => "Zoom Window: drag a rectangle to zoom to · Esc ends",
            CameraTool::PositionCamera => {
                "Position Camera: click where to stand, or drag from there to where to look · Esc ends"
            }
            CameraTool::Walk => {
                "Walk: drag up / down to walk, left / right to turn · Shift: sidestep and rise · Ctrl: run · Esc ends"
            }
            CameraTool::LookAround => "Look Around: drag to look around · Esc ends",
        }
    }
}

/// The running camera tool and the views Previous goes back to.
#[derive(Debug, Clone, Default)]
pub struct CameraTools {
    /// The running camera tool.
    pub tool: Option<CameraTool>,
    /// Earlier views, oldest first.
    back: Vec<OrbitCamera>,
    /// The latest view seen and since when (seconds).
    still: Option<(OrbitCamera, f64)>,
    /// Where the primary button went down for the running tool: screen
    /// point and the model point under it.
    pub press: Option<([f32; 2], Option<Point3>)>,
}

impl CameraTools {
    /// Note the camera at time `now` (seconds): a view held for
    /// [`SETTLE_SECS`] before it changed is remembered, so one orbit, zoom
    /// or tool use is one step back.
    pub fn observe(&mut self, cam: &OrbitCamera, now: f64) {
        match &self.still {
            Some((c, _)) if c.same_view(cam) => return,
            Some((c, since)) if now - since >= SETTLE_SECS => {
                if self.back.len() == HISTORY_MAX {
                    self.back.remove(0);
                }
                self.back.push(c.clone());
            }
            _ => {}
        }
        self.still = Some((cam.clone(), now));
    }

    /// Is there a view to go back to?
    pub fn has_previous(&self) -> bool {
        !self.back.is_empty()
    }

    /// Previous view: put `cam` back in the view before the last change
    /// (projection and field of view included). `false` when there is none.
    pub fn previous(&mut self, cam: &mut OrbitCamera) -> bool {
        let Some(p) = self.back.pop() else {
            return false;
        };
        let since = self.still.as_ref().map_or(0.0, |s| s.1);
        *cam = p.clone();
        self.still = Some((p, since));
        true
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
    fn near(a: Point3, b: Point3, tol: f64) -> bool {
        a.distance_to(b) < tol
    }

    #[test]
    fn zoom_window_frames_the_rectangle_in_both_projections() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        for parallel in [false, true] {
            let mut cam = OrbitCamera {
                parallel,
                ..Default::default()
            };
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, rect);
            // A point on the target's depth plane, right of and above centre.
            let (r, u, _) = cam.basis();
            let p = cam.target + r * 3000.0 + u * 1500.0;
            let s = fc.project(p).expect("on screen");
            let (a, b) = ([s[0] - 40.0, s[1] - 30.0], [s[0] + 40.0, s[1] + 30.0]);
            let d0 = cam.distance;
            // The window's top-right corner on the target's depth plane.
            let ray = fc.ray([b[0], a[1]]);
            let (_, _, f) = cam.basis();
            let t = (p - ray.origin).dot(f) / ray.dir.as_vec().dot(f);
            let corner = ray.at(t);
            assert!(cam.zoom_window(rect, a, b, None));
            // Its centre is the new target; 80 × 60 of 800 × 600 is a tenth.
            assert!(near(cam.target, p, 1.0), "{parallel}: {:?}", cam.target);
            assert!((cam.distance / (d0 * 0.1) - 1.0).abs() < 1e-4);
            // The centre lands on the viewport's centre, the corner on its corner.
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, rect);
            let q = fc.project(p).expect("centre");
            assert!(
                (q[0] - 400.0).abs() < 0.5 && (q[1] - 300.0).abs() < 0.5,
                "{q:?}"
            );
            let q = fc.project(corner).expect("corner");
            assert!(
                (q[0] - 800.0).abs() < 1.0 && q[1].abs() < 1.0,
                "{parallel}: {q:?}"
            );
        }
        // Degenerate: a line or a point is not a window; the camera stays.
        let mut cam = OrbitCamera::default();
        let before = cam.clone();
        assert!(!cam.zoom_window(rect, [10.0, 10.0], [200.0, 10.0], None));
        assert!(!cam.zoom_window([0.0, 0.0, 0.0, 600.0], [1.0, 1.0], [9.0, 9.0], None));
        assert!(cam.same_view(&before));
        // Tolerance edge: a tiny window stops at the closest zoom.
        assert!(cam.zoom_window(rect, [400.0, 300.0], [401.0, 301.0], None));
        assert!((cam.distance - 50.0).abs() < 1e-9);
    }

    #[test]
    fn zoom_window_frames_the_surface_under_its_centre() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        for parallel in [false, true] {
            let mut cam = OrbitCamera {
                parallel,
                ..Default::default()
            };
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, rect);
            // A surface point a third of the way from the eye to the target
            // depth, seen at (500, 250); a point 1 m right of it.
            let ray = fc.ray([500.0, 250.0]);
            let (r, _, f) = cam.basis();
            let t = (cam.distance / 3.0) / ray.dir.as_vec().dot(f);
            let p = ray.at(t);
            let side = p + r * 1000.0;
            let s = fc.project(side).expect("side");
            // The window reaches exactly to `side` on the right.
            let half = s[0] - 500.0;
            let (a, b) = (
                [500.0 - half, 250.0 - half * 0.75],
                [500.0 + half, 250.0 + half * 0.75],
            );
            assert!(cam.zoom_window(rect, a, b, Some(p)));
            assert!(near(cam.target, p, 1e-6));
            let fc = FrameCamera::new(&cam, Point3::ORIGIN, rect);
            let q = fc.project(p).expect("centre");
            assert!(
                (q[0] - 400.0).abs() < 0.5 && (q[1] - 300.0).abs() < 0.5,
                "{q:?}"
            );
            let q = fc.project(side).expect("side");
            assert!((q[0] - 800.0).abs() < 2.0, "{parallel}: {q:?}");
        }
        // Degenerate: a focus behind the eye falls back to the target depth.
        let mut cam = OrbitCamera::default();
        let behind = cam.eye() + (cam.eye() - cam.target);
        let d0 = cam.distance;
        assert!(cam.zoom_window(rect, [300.0, 200.0], [500.0, 400.0], Some(behind)));
        // 200 × 200 of 800 × 600: a third of the height.
        assert!((cam.distance / (d0 / 3.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn look_around_turns_about_the_eye() {
        let mut cam = OrbitCamera::default();
        let eye = cam.eye();
        let (r0, _, f0) = cam.basis();
        cam.look_around(50.0, 0.0);
        assert!(near(cam.eye(), eye, 1e-6));
        // Dragging right looks right.
        let (_, _, f) = cam.basis();
        assert!(f.dot(r0) > 0.0, "{f:?}");
        // Dragging up looks up; the pitch stops short of straight up.
        let up0 = f.z;
        cam.look_around(0.0, -50.0);
        assert!(cam.basis().2.z > up0);
        cam.look_around(0.0, -1.0e6);
        assert!(near(cam.eye(), eye, 1e-6));
        assert!(cam.pitch >= -1.55 - 1e-12);
        assert!(f0.dot(cam.basis().2) < 1.0);
    }

    #[test]
    fn walk_moves_the_eye_level_and_turns() {
        let mut cam = OrbitCamera::default();
        let eye = cam.eye();
        let (_, _, f) = cam.basis();
        let level = Vec3::new(f.x, f.y, 0.0).normalize().unwrap().as_vec();
        cam.walk(1000.0, 0.0, 0.0, 0.0);
        let moved = cam.eye() - eye;
        assert!((moved.dot(level) - 1000.0).abs() < 1e-6);
        assert!(moved.z.abs() < 1e-9, "walking keeps the eye height");
        // Sidestep right and rise.
        let eye = cam.eye();
        let (r, _, _) = cam.basis();
        cam.walk(0.0, 500.0, 200.0, 0.0);
        let moved = cam.eye() - eye;
        assert!((moved.dot(r) - 500.0).abs() < 1e-6 && (moved.z - 200.0).abs() < 1e-9);
        // Turning left keeps the eye and turns counter-clockwise.
        let eye = cam.eye();
        let yaw = cam.yaw;
        cam.walk(0.0, 0.0, 0.0, 0.1);
        assert!(near(cam.eye(), eye, 1e-6) && (cam.yaw - yaw - 0.1).abs() < 1e-12);
        // Straight down (Top view) still walks level, along the screen's up.
        let mut top = OrbitCamera::default();
        top.set_view(-90.0, 89.9);
        let e = top.eye();
        top.walk(1000.0, 0.0, 0.0, 0.0);
        let m = top.eye() - e;
        assert!(m.z.abs() < 1e-9 && (m.length() - 1000.0).abs() < 1e-6);
        assert!(m.dot(top.basis().1) > 0.0);
    }

    #[test]
    fn position_camera_stands_at_the_eye_and_looks() {
        let mut cam = OrbitCamera {
            parallel: true,
            ..Default::default()
        };
        let stand = Point3::new(5_000_000.0, -3000.0, 0.0) + Vec3::Z * EYE_HEIGHT;
        cam.position(stand, None);
        assert!(!cam.parallel, "position camera is perspective");
        assert!(near(cam.eye(), stand, 1e-6));
        assert!(cam.pitch.abs() < 1e-12, "looks level");
        // Drag: looks at the second point, from the eye.
        let look = Point3::new(5_004_000.0, 0.0, 0.0);
        cam.position(stand, Some(look));
        assert!(near(cam.eye(), stand, 1e-6));
        let want = (look - stand).normalize().unwrap().as_vec();
        assert!(cam.basis().2.dot(want) > 1.0 - 1e-9);
        assert!(near(cam.target, look, 1e-6));
        // Degenerate: looking at the eye itself keeps the direction, level.
        let yaw = cam.yaw;
        cam.position(stand, Some(stand));
        assert!((cam.yaw - yaw).abs() < 1e-12 && cam.pitch.abs() < 1e-12);
        // Close look-at points keep a usable orbit distance.
        cam.position(stand, Some(stand + Vec3::X * 10.0));
        assert!(cam.distance >= 500.0 && near(cam.eye(), stand, 1e-6));
    }

    #[test]
    fn previous_steps_back_through_settled_views() {
        let mut t = CameraTools::default();
        let mut cam = OrbitCamera::default();
        let a = cam.clone();
        t.observe(&cam, 0.0);
        assert!(!t.has_previous());
        // One zoom gesture over many frames is one step.
        for k in 1..10 {
            cam.zoom(1.05, None);
            t.observe(&cam, 1.0 + f64::from(k) * 0.016);
        }
        let b = cam.clone();
        // Held, then orbited: b is remembered too.
        cam.orbit(30.0, 0.0);
        t.observe(&cam, 3.0);
        cam.parallel = true;
        t.observe(&cam, 3.01);
        assert!(t.previous(&mut cam));
        assert!(cam.same_view(&b), "back to b");
        t.observe(&cam, 3.1);
        assert!(t.previous(&mut cam));
        assert!(cam.same_view(&a), "then a");
        t.observe(&cam, 3.2);
        assert!(!t.previous(&mut cam), "nothing before a");
        assert!(cam.same_view(&a));
        // The history is bounded.
        let mut t = CameraTools::default();
        let mut cam = OrbitCamera::default();
        for k in 0..200 {
            cam.orbit(1.0, 0.0);
            t.observe(&cam, f64::from(k));
        }
        let mut n = 0;
        while t.previous(&mut cam) {
            n += 1;
        }
        assert_eq!(n, HISTORY_MAX);
    }
}

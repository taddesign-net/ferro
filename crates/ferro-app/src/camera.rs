//! Orbit camera (Z up). Rendering is camera-relative (D-05): GPU positions are
//! `f32` offsets from `origin`, picking and snapping stay in `f64`.

use ferro_core::{BoundingBox3, Point3, UnitVec3, Vec3};
use ferro_interaction::Projection;
use ferro_snap::{Projector, Ray};
use glam::{DVec4, Mat4, Vec3 as G3, Vec4};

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

    /// Turn freely by screen pixels about the screen up (`dx`) and screen
    /// right (`dy`): unlike [`OrbitCamera::orbit`] the view may pass over
    /// the top and end upside down (View Cube drag, *Keep scene upright* off).
    pub fn tumble(&mut self, dx: f64, dy: f64) {
        let rot = |v: Vec3, axis: Vec3, a: f64| {
            let (s, c) = a.sin_cos();
            v * c + axis.cross(v) * s + axis * (axis.dot(v) * (1.0 - c))
        };
        let (right, up, eye) = self.axes();
        let (a, b) = (-dx * 0.008, -dy * 0.008);
        let (eye, right) = (rot(eye, up, a), rot(right, up, a));
        let (eye, up) = (rot(eye, right, b), rot(up, right, b));
        self.yaw = eye.y.atan2(eye.x);
        self.pitch = eye.z.clamp(-1.0, 1.0).asin();
        self.roll = 0.0;
        self.roll = self.roll_for_up(up);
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

    /// Far clip distance from the eye, mm; a parallel view also reaches
    /// this far behind the eye.
    pub fn far(&self) -> f64 {
        self.distance * 200.0 + 2_000_000.0
    }

    /// Move the camera so the eye is at `eye`, view direction unchanged.
    fn set_eye(&mut self, eye: Point3) {
        self.target = eye - self.axes().2 * self.distance;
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
        let (r, u, back) = self.axes();
        let f = -back;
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
    /// else level along the current view direction; perspective, upright.
    pub fn position(&mut self, eye: Point3, look_at: Option<Point3>) {
        self.parallel = false;
        self.roll = 0.0;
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

    /// The same view: yaw, pitch, roll, target, distance and projection.
    pub fn same_view(&self, other: &OrbitCamera) -> bool {
        self.yaw == other.yaw
            && self.pitch == other.pitch
            && self.roll == other.roll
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
        let (_, u, _) = self.axes();
        let up = G3::new(u.x as f32, u.y as f32, u.z as f32);
        let view = look_at_rh(rel(self.eye()), rel(self.target), up);
        let near = (self.distance * 0.002).max(5.0) as f32;
        let far = self.far() as f32;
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
    /// Unit screen right and up directions, model space.
    right: Vec3,
    up: Vec3,
    /// How far behind the eye parallel rays start (mm): the far distance,
    /// so a parallel view has no near clip in front of the model.
    behind: f64,
    /// The same view in `f64` for the interaction layer (ADR 0038 §3.1).
    projection: Option<Projection>,
}

impl FrameCamera {
    pub fn new(cam: &OrbitCamera, origin: Point3, rect: [f32; 4]) -> FrameCamera {
        let vp = cam.view_proj(origin, rect[2] / rect[3].max(1.0));
        let eye = cam.eye();
        let tan_half_fov = (cam.fov_y * 0.5).tan();
        let (right, up, _) = cam.axes();
        let projection = Projection::looking(eye, cam.target, up, cam.fov_y, cam.parallel, rect);
        FrameCamera {
            view_proj: vp,
            origin,
            rect,
            eye,
            forward: (cam.target - eye)
                .normalize()
                .map(|u| u.as_vec())
                .unwrap_or(-Vec3::Z),
            tan_half_fov,
            parallel_half_height: cam.parallel.then_some(cam.distance * tan_half_fov),
            right,
            up,
            behind: cam.far(),
            projection,
        }
    }

    /// This frame's view as a [`Projection`] (ADR 0038 §3.1); `None` for a
    /// camera with no view direction.
    pub fn projection(&self) -> Option<Projection> {
        self.projection
    }

    /// Picking ray through a screen position (egui points), in `f64` from
    /// the camera: from the eye in perspective; in parallel projection
    /// along the view from the far distance behind the eye. The one ray
    /// function of picking, snapping and the edit handles; it is
    /// [`Projection::ray`], so headless and app rays match.
    pub fn ray(&self, pos: [f32; 2]) -> Ray {
        self.projection
            .and_then(|p| p.ray(pos))
            .unwrap_or_else(|| self.camera_ray(pos))
    }

    /// The same ray from the camera's own axes.
    fn camera_ray(&self, pos: [f32; 2]) -> Ray {
        let (w, h) = (
            f64::from(self.rect[2]).max(1.0),
            f64::from(self.rect[3]).max(1.0),
        );
        let nx = f64::from(pos[0] - self.rect[0]) / w * 2.0 - 1.0;
        let ny = 1.0 - f64::from(pos[1] - self.rect[1]) / h * 2.0;
        let dir = |v: Vec3| v.normalize().unwrap_or(-UnitVec3::Z);
        match self.parallel_half_height {
            Some(hh) => Ray {
                origin: self.eye + self.right * (nx * hh * w / h) + self.up * (ny * hh)
                    - self.forward * self.behind,
                dir: dir(self.forward),
            },
            None => {
                let t = self.tan_half_fov;
                Ray {
                    origin: self.eye,
                    dir: dir(self.forward + self.right * (nx * t * w / h) + self.up * (ny * t)),
                }
            }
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
        // Clipped in homogeneous clip space and f64, so a far or infinite
        // line never goes through huge screen coordinates.
        let m = self.view_proj.as_dmat4();
        let clip = |p: Point3| {
            let v = p - self.origin;
            m * DVec4::new(v.x, v.y, v.z, 1.0)
        };
        let (ca, cb) = (clip(a), clip(b));
        let gx = 1.0 + 2.0 * margin as f64 / (self.rect[2] as f64).max(1.0);
        let gy = 1.0 + 2.0 * margin as f64 / (self.rect[3] as f64).max(1.0);
        // Perspective `w` is the depth in mm; keep a millimetre in front.
        const NEAR_W: f64 = 1.0 - 1e-9;
        let planes: [fn(DVec4, f64, f64) -> f64; 5] = [
            |c, _, _| c.w - NEAR_W,
            |c, gx, _| c.x + c.w * gx,
            |c, gx, _| c.w * gx - c.x,
            |c, _, gy| c.y + c.w * gy,
            |c, _, gy| c.w * gy - c.y,
        ];
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for f in planes {
            let (fa, fb) = (f(ca, gx, gy), f(cb, gx, gy));
            if fa < 0.0 && fb < 0.0 {
                return None;
            }
            if fa < 0.0 {
                t0 = t0.max(fa / (fa - fb));
            } else if fb < 0.0 {
                t1 = t1.min(fa / (fa - fb));
            }
        }
        if t0 > t1 {
            return None;
        }
        let screen = |t: f64| {
            let c = ca + (cb - ca) * t;
            [
                self.rect[0] + ((c.x / c.w + 1.0) * 0.5 * self.rect[2] as f64) as f32,
                self.rect[1] + ((1.0 - c.y / c.w) * 0.5 * self.rect[3] as f64) as f32,
            ]
        };
        Some([screen(t0), screen(t1)])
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
    fn tumble_passes_over_the_top_and_keeps_the_view_turning_rigidly() {
        let mut cam = OrbitCamera::default();
        let (_, _, e0) = cam.axes();
        // 120° up from a 30° view: over the top, upside down.
        cam.tumble(0.0, 120f64.to_radians() / 0.008);
        let (r, u, e) = cam.axes();
        assert!(u.z < 0.0, "upside down: {u:?}");
        assert!((e.dot(e0) - 120f64.to_radians().cos()).abs() < 1e-9);
        assert!(r.dot(u).abs() < 1e-9 && e.dot(u).abs() < 1e-9);
        // A sideways tumble turns about the screen up, which it keeps.
        let mut cam = OrbitCamera::default();
        let (_, u0, _) = cam.axes();
        cam.tumble(50.0, 0.0);
        let (_, u, _) = cam.axes();
        assert!((u - u0).length() < 1e-9, "{u:?} {u0:?}");
        // orbit still clamps short of the pole.
        let mut cam = OrbitCamera::default();
        cam.orbit(0.0, 1e4);
        assert!(cam.axes().1.z > 0.0);
    }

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
    #[test]
    fn switching_projection_keeps_target_and_visible_height() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        let persp = OrbitCamera::default();
        let ortho = OrbitCamera {
            parallel: true,
            ..persp.clone()
        };
        let (r, u, _) = persp.axes();
        let o = Point3::ORIGIN;
        let (fp, fo) = (
            FrameCamera::new(&persp, o, rect),
            FrameCamera::new(&ortho, o, rect),
        );
        // On the target's depth plane, points land on the same pixels.
        for p in [
            persp.target,
            persp.target + r * 3000.0,
            persp.target + u * 2500.0 - r * 4000.0,
        ] {
            let (a, b) = (fp.project(p).expect("p"), fo.project(p).expect("o"));
            assert!(
                (a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05,
                "{a:?} {b:?}"
            );
        }
        // The same length per point at the target.
        let (a, b) = (
            fp.mm_per_point(persp.target).expect("p"),
            fo.mm_per_point(persp.target).expect("o"),
        );
        assert!((a / b - 1.0).abs() < 1e-9);
    }

    /// `FrameCamera::ray` is `Projection::ray`: it matches the camera's own
    /// `f64` ray over the screen, in perspective and parallel, rolled, from
    /// the top and 5 km out (ADR 0038 §3.1).
    #[test]
    fn projection_rays_match_the_camera_rays() {
        let rect = [20.0, 40.0, 1000.0, 640.0];
        let far = Point3::new(5_000_000.0, -5_000_000.0, 3000.0);
        let cams = [
            OrbitCamera::default(),
            OrbitCamera {
                parallel: true,
                ..Default::default()
            },
            OrbitCamera {
                roll: 0.4,
                pitch: 0.0,
                ..Default::default()
            },
            OrbitCamera {
                pitch: TOP_PITCH_DEG.to_radians(),
                parallel: true,
                ..Default::default()
            },
            OrbitCamera {
                target: far,
                distance: 8000.0,
                ..Default::default()
            },
            OrbitCamera {
                target: far,
                distance: 8000.0,
                parallel: true,
                pitch: 45f64.to_radians(),
                ..Default::default()
            },
        ];
        for (i, cam) in cams.iter().enumerate() {
            let origin = Point3::new(cam.target.x.round(), cam.target.y.round(), 0.0);
            let fc = FrameCamera::new(cam, origin, rect);
            let pr = fc.projection().expect("a view");
            assert_eq!(pr.is_parallel(), cam.parallel, "cam {i}");
            for pos in [
                [20.0, 40.0],
                [520.0, 360.0],
                [1020.0, 680.0],
                [137.5, 611.25],
            ] {
                let (a, b) = (fc.ray(pos), fc.camera_ray(pos));
                assert!(a.origin.distance_to(b.origin) < 1e-3, "cam {i} {pos:?}");
                assert!(a.dir.dot(b.dir) > 1.0 - 1e-12, "cam {i} {pos:?}");
            }
            let at = cam.target + Vec3::new(300.0, -400.0, 0.0);
            let expect = fc.mm_per_point(at).expect("in front");
            let got = pr.mm_per_point(at).expect("in front");
            assert!((got / expect - 1.0).abs() < 1e-9, "cam {i}: {got} {expect}");
            let (s, t) = (fc.project(at).expect("fc"), pr.project(at).expect("pr"));
            assert!(
                (s[0] - t[0]).abs() < 0.01 && (s[1] - t[1]).abs() < 0.01,
                "cam {i}"
            );
        }
    }

    #[test]
    fn parallel_rays_pick_a_face_5_km_out_and_behind_the_eye() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        let target = Point3::new(5_000_000.0, -5_000_000.0, 3000.0);
        let mut cam = OrbitCamera {
            parallel: true,
            target,
            distance: 8000.0,
            ..Default::default()
        };
        let origin = Point3::new(5_000_000.0, -5_000_000.0, 0.0);
        let tri = [
            target + Vec3::new(-2000.0, -2000.0, 0.0),
            target + Vec3::new(2000.0, -2000.0, 0.0),
            target + Vec3::new(0.0, 2000.0, 0.0),
        ];
        for pitch in [30.0f64, 89.9] {
            cam.pitch = pitch.to_radians();
            let fc = FrameCamera::new(&cam, origin, rect);
            let p = target + Vec3::new(300.0, -400.0, 0.0);
            let s = fc.project(p).expect("on screen");
            let ray = fc.ray(s);
            let t = ferro_snap::ray_triangle(&ray, &tri).expect("the face is hit");
            assert!(
                ray.at(t).distance_to(p) < 1.0,
                "{pitch}: {}",
                ray.at(t).distance_to(p)
            );
            // Every ray is along the view.
            let other = fc.ray([10.0, 590.0]);
            assert!(other.dir.dot(ray.dir) > 1.0 - 1e-12);
            // No near clip: a point behind the eye is still in front of the ray.
            let behind = cam.eye() + (cam.eye() - cam.target) * 3.0;
            let s = fc.project(behind).expect("behind the eye, still drawn");
            let r = fc.ray(s);
            assert!(r.param_of(behind) > 0.0);
            assert!(r.at(r.param_of(behind)).distance_to(behind) < 1.0);
        }
        // Perspective: the ray starts at the eye and passes through p.
        cam.parallel = false;
        cam.pitch = 0.5;
        let fc = FrameCamera::new(&cam, origin, rect);
        let s = fc.project(tri[0]).expect("corner");
        let r = fc.ray(s);
        assert!(r.origin.distance_to(cam.eye()) < 1e-6);
        assert!(r.at(r.param_of(tri[0])).distance_to(tri[0]) < 1.0);
    }

    #[test]
    fn orthographic_zoom_keeps_the_point_under_the_cursor() {
        let rect = [0.0, 0.0, 800.0, 600.0];
        let mut cam = OrbitCamera {
            parallel: true,
            ..Default::default()
        };
        let focus = Point3::new(6000.0, -1000.0, 1500.0);
        let before = FrameCamera::new(&cam, Point3::ORIGIN, rect)
            .project(focus)
            .expect("on screen");
        for factor in [1.5, 0.5, 3.0] {
            cam.zoom(factor, Some(focus));
            let s = FrameCamera::new(&cam, Point3::ORIGIN, rect)
                .project(focus)
                .expect("on screen");
            assert!(
                (s[0] - before[0]).abs() < 0.05 && (s[1] - before[1]).abs() < 0.05,
                "{s:?}"
            );
        }
    }

    /// Right, up and forward (eye to target) of `c`.
    fn basis(c: &OrbitCamera) -> (Vec3, Vec3, Vec3) {
        let (r, u, back) = c.axes();
        (r, u, -back)
    }

    fn near_pt(a: Point3, b: Point3, tol: f64) -> bool {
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
            let (r, u, _) = basis(&cam);
            let p = cam.target + r * 3000.0 + u * 1500.0;
            let s = fc.project(p).expect("on screen");
            let (a, b) = ([s[0] - 40.0, s[1] - 30.0], [s[0] + 40.0, s[1] + 30.0]);
            let d0 = cam.distance;
            // The window's top-right corner on the target's depth plane.
            let ray = fc.ray([b[0], a[1]]);
            let (_, _, f) = basis(&cam);
            let t = (p - ray.origin).dot(f) / ray.dir.as_vec().dot(f);
            let corner = ray.at(t);
            assert!(cam.zoom_window(rect, a, b, None));
            // Its centre is the new target; 80 × 60 of 800 × 600 is a tenth.
            assert!(near_pt(cam.target, p, 1.0), "{parallel}: {:?}", cam.target);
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
            let (r, _, f) = basis(&cam);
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
            assert!(near_pt(cam.target, p, 1e-6));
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
        let (r0, _, f0) = basis(&cam);
        cam.look_around(50.0, 0.0);
        assert!(near_pt(cam.eye(), eye, 1e-6));
        // Dragging right looks right.
        let (_, _, f) = basis(&cam);
        assert!(f.dot(r0) > 0.0, "{f:?}");
        // Dragging up looks up; the pitch stops short of straight up.
        let up0 = f.z;
        cam.look_around(0.0, -50.0);
        assert!(basis(&cam).2.z > up0);
        cam.look_around(0.0, -1.0e6);
        assert!(near_pt(cam.eye(), eye, 1e-6));
        assert!(cam.pitch >= -1.55 - 1e-12);
        assert!(f0.dot(basis(&cam).2) < 1.0);
    }

    #[test]
    fn walk_moves_the_eye_level_and_turns() {
        let mut cam = OrbitCamera::default();
        let eye = cam.eye();
        let (_, _, f) = basis(&cam);
        let level = Vec3::new(f.x, f.y, 0.0).normalize().unwrap().as_vec();
        cam.walk(1000.0, 0.0, 0.0, 0.0);
        let moved = cam.eye() - eye;
        assert!((moved.dot(level) - 1000.0).abs() < 1e-6);
        assert!(moved.z.abs() < 1e-9, "walking keeps the eye height");
        // Sidestep right and rise.
        let eye = cam.eye();
        let (r, _, _) = basis(&cam);
        cam.walk(0.0, 500.0, 200.0, 0.0);
        let moved = cam.eye() - eye;
        assert!((moved.dot(r) - 500.0).abs() < 1e-6 && (moved.z - 200.0).abs() < 1e-9);
        // Turning left keeps the eye and turns counter-clockwise.
        let eye = cam.eye();
        let yaw = cam.yaw;
        cam.walk(0.0, 0.0, 0.0, 0.1);
        assert!(near_pt(cam.eye(), eye, 1e-6) && (cam.yaw - yaw - 0.1).abs() < 1e-12);
        // Straight down (Top view) still walks level, along the screen's up.
        let mut top = OrbitCamera::default();
        top.set_view(-90.0, 89.9);
        let e = top.eye();
        top.walk(1000.0, 0.0, 0.0, 0.0);
        let m = top.eye() - e;
        assert!(m.z.abs() < 1e-9 && (m.length() - 1000.0).abs() < 1e-6);
        assert!(m.dot(basis(&top).1) > 0.0);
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
        assert!(near_pt(cam.eye(), stand, 1e-6));
        assert!(cam.pitch.abs() < 1e-12, "looks level");
        // Drag: looks at the second point, from the eye.
        let look = Point3::new(5_004_000.0, 0.0, 0.0);
        cam.position(stand, Some(look));
        assert!(near_pt(cam.eye(), stand, 1e-6));
        let want = (look - stand).normalize().unwrap().as_vec();
        assert!(basis(&cam).2.dot(want) > 1.0 - 1e-9);
        assert!(near_pt(cam.target, look, 1e-6));
        // Degenerate: looking at the eye itself keeps the direction, level.
        let yaw = cam.yaw;
        cam.position(stand, Some(stand));
        assert!((cam.yaw - yaw).abs() < 1e-12 && cam.pitch.abs() < 1e-12);
        // Close look-at points keep a usable orbit distance.
        cam.position(stand, Some(stand + Vec3::X * 10.0));
        assert!(cam.distance >= 500.0 && near_pt(cam.eye(), stand, 1e-6));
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

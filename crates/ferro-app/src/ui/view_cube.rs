//! The View Cube (glossary, ADR 0010 §6, ADR 0028), in a corner of the
//! viewport sized and placed by `app.settings.view_cube`, and its orbit settings (`app.settings.orbit_style`, saved with
//! `app.settings.save()`).
//!
//! The cube is a small box drawn in its own fixed perspective from the
//! camera's rotation (Ferro is Z up; FRONT faces −Y, RIGHT faces +X, TOP
//! faces +Z), over a compass ring (N = +Y). [`Basis::project`] draws it and
//! [`Basis::on_plane`] inverts the same projection for hit testing, so what
//! lights up is what a click picks. Its 6 faces, 12 edges and 8 corners
//! turn the camera, animated. Face-on, four triangles turn to the adjacent
//! face and two arrows roll the view. Dragging the cube orbits, dragging the
//! ring turns about the vertical. The house button goes Home; right-click
//! (or the ▾ button) opens Revit's ViewCube menu; the switch under the ring
//! picks the `OrbitStyle`.
//!
//! [`navigate`] maps mouse drags to camera moves per `OrbitStyle`; the
//! viewport calls it.

use crate::app::FerroApp;
use crate::app_settings::{HomeView, OrbitStyle, ViewCubePosition, ViewCubeSettings};
use crate::camera::{OrbitCamera, TOP_PITCH_DEG};
use crate::scene;
use eframe::egui::{
    self, Color32, Id, Mesh, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2,
};
use ferro_core::model::view::ViewType;
use ferro_core::model::ElementBody;
use ferro_core::{BoundingBox3, ElementId, Point3, Vec3};
use ferro_snap::SnapResult;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Half the cube's edge on screen at its centre at Normal size, points.
const HALF: f32 = 20.0;
/// The cube's eye: 3.5 cube sizes (7 half-edges) from its centre, so the
/// cube fills about a 30° field of view (ADR 0028 §1).
const EYE: f64 = 7.0;
/// Inner and outer radius of the compass ring, in half-edges.
const RING_IN: f64 = 1.5;
const RING_OUT: f64 = 1.85;
/// The ring lies in the plane of the cube's bottom face.
const RING_Z: f64 = -1.0;
/// Face coordinates beyond this (of 1) are edge or corner cells.
const EDGE_BAND: f64 = 0.6;
/// Faces seen more edge-on than this (cosine past the eye) are neither
/// drawn nor hit.
const MIN_FACING: f64 = 0.02;
/// A view this close to a face normal (cosine) is face-on: triangles and
/// roll arrows show.
const FACE_ON_COS: f64 = 0.9998;
/// Distance of the adjacent-face triangles from the centre, half-edges.
const TRI_AT: f32 = 1.62;
/// Radius of the roll arrows' arc, half-edges.
const ROLL_R: f32 = 1.7;
/// Camera animation length, seconds.
const ANIM_SECS: f64 = 0.3;
/// Default Home view orientation, degrees (as the ribbon's Iso view).
const HOME_YAW_DEG: f64 = -60.0;
const HOME_PITCH_DEG: f64 = 30.0;
/// Gap between the cube's box and the viewport edge, points.
const MARGIN: f32 = 10.0;
/// Half the side of the square holding cube, ring, Home and ▾, in half-edges.
const REACH: f32 = 2.45;
/// Gap between that square and the orbit style switch under it, points.
const SWITCH_GAP: f32 = 4.0;
/// The orbit style switch's size, points.
const SWITCH_SIZE: Vec2 = Vec2::new(96.0, 16.0);

/// Where and how large the cube draws in a viewport (`ViewCubeSettings`
/// size and position).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    /// Screen centre of the cube.
    center: Pos2,
    /// Half the cube's edge on screen, points.
    half: f32,
}

impl Layout {
    fn new(viewport_rect: Rect, s: &ViewCubeSettings) -> Layout {
        let half = HALF * s.size.scale();
        let reach = REACH * half;
        let w = reach.max(SWITCH_SIZE.x * 0.5);
        let below = reach + SWITCH_GAP + SWITCH_SIZE.y;
        let r = viewport_rect;
        let (x, y) = match s.position {
            ViewCubePosition::TopRight => (r.right() - MARGIN - w, r.top() + MARGIN + reach),
            ViewCubePosition::TopLeft => (r.left() + MARGIN + w, r.top() + MARGIN + reach),
            ViewCubePosition::BottomRight => (r.right() - MARGIN - w, r.bottom() - MARGIN - below),
            ViewCubePosition::BottomLeft => (r.left() + MARGIN + w, r.bottom() - MARGIN - below),
        };
        Layout {
            center: Pos2::new(x, y),
            half,
        }
    }

    /// Half the side of the square holding cube, ring, Home and ▾, points.
    fn reach(&self) -> f32 {
        REACH * self.half
    }

    /// Screen point of cube-local `v` (half-edges).
    fn at(&self, v: Vec2) -> Pos2 {
        self.center + v * self.half
    }

    /// The orbit style switch's rect.
    fn switch_rect(&self) -> Rect {
        Rect::from_min_size(
            self.center + Vec2::new(-SWITCH_SIZE.x * 0.5, self.reach() + SWITCH_GAP),
            SWITCH_SIZE,
        )
    }

    /// The box of cube, ring, Home and ▾ buttons and switch.
    fn bbox(&self) -> Rect {
        let w = self.reach().max(SWITCH_SIZE.x * 0.5);
        Rect::from_min_max(
            Pos2::new(self.center.x - w, self.center.y - self.reach()),
            Pos2::new(self.center.x + w, self.switch_rect().bottom()),
        )
    }
}

/// A cube direction: each component −1, 0 or 1, not all 0. A face has one
/// non-zero component, an edge two, a corner three.
pub(crate) type CubeDir = [i8; 3];

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: V3, b: V3, k: f64) -> V3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

fn f(d: CubeDir) -> V3 {
    [d[0] as f64, d[1] as f64, d[2] as f64]
}

fn v3(v: Vec3) -> V3 {
    [v.x, v.y, v.z]
}

/// The cube direction of the axis `v` lies nearest to.
fn snap_axis(v: V3) -> CubeDir {
    let k = (0..3)
        .max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs()))
        .unwrap_or(2);
    let mut d = [0i8; 3];
    d[k] = if v[k] < 0.0 { -1 } else { 1 };
    d
}

/// `v` (cube space) turned by `front` radians about Z into model space.
fn to_model(v: V3, front: f64) -> Vec3 {
    let (s, c) = front.sin_cos();
    Vec3::new(v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2])
}

/// The cube's camera: screen `right`, screen `up` and `eye` (from the cube
/// centre towards the eye) in cube space, from [`OrbitCamera::axes`].
#[derive(Debug, Clone, Copy)]
struct Basis {
    right: V3,
    up: V3,
    eye: V3,
}

impl Basis {
    fn new(yaw: f64, pitch: f64, roll: f64) -> Basis {
        let cam = OrbitCamera {
            yaw,
            pitch,
            roll,
            ..Default::default()
        };
        let (r, u, e) = cam.axes();
        Basis {
            right: v3(r),
            up: v3(u),
            eye: v3(e),
        }
    }

    /// The cube of `cam` whose FRONT is turned `front` radians about Z.
    fn of(cam: &OrbitCamera, front: f64) -> Basis {
        Basis::new(cam.yaw - front, cam.pitch, cam.roll)
    }

    /// Screen offset of a cube-space point, in half-edges at the cube's
    /// centre plane (y down): the cube's fixed perspective.
    fn project(&self, p: V3) -> Vec2 {
        let k = EYE / (EYE - dot(p, self.eye)).max(0.1);
        Vec2::new(
            (dot(p, self.right) * k) as f32,
            (-dot(p, self.up) * k) as f32,
        )
    }

    /// Where the eye ray through screen offset `s` meets the plane
    /// `n · x = c`: ray parameter and point. The inverse of
    /// [`Basis::project`]; `None` when parallel or behind the eye.
    fn on_plane(&self, s: Vec2, n: V3, c: f64) -> Option<(f64, V3)> {
        let e = add([0.0; 3], self.eye, EYE);
        let p = add(add([0.0; 3], self.right, s.x as f64), self.up, -s.y as f64);
        let d = add(p, e, -1.0);
        let den = dot(n, d);
        if den.abs() < 1e-12 {
            return None;
        }
        let t = (c - dot(n, e)) / den;
        (t > 0.0).then(|| (t, add(e, d, t)))
    }

    /// How far the eye lies outside the plane of the face with normal `n`
    /// (> 0: the face is seen from outside).
    fn facing(&self, n: V3) -> f64 {
        dot(n, self.eye) - 1.0 / EYE
    }

    /// The face looked at square on, if any.
    fn face_on(&self) -> Option<CubeDir> {
        FACES
            .iter()
            .map(|fc| fc.n)
            .find(|n| dot(f(*n), self.eye) > FACE_ON_COS)
    }
}

/// One cube face: outward normal, text right (`a`) and text up (`b`)
/// directions seen from outside, label.
struct Face {
    n: CubeDir,
    a: CubeDir,
    b: CubeDir,
    label: &'static str,
}

const FACES: [Face; 6] = [
    Face {
        n: [0, 0, 1],
        a: [1, 0, 0],
        b: [0, 1, 0],
        label: "TOP",
    },
    Face {
        n: [0, 0, -1],
        a: [1, 0, 0],
        b: [0, -1, 0],
        label: "BOTTOM",
    },
    Face {
        n: [0, -1, 0],
        a: [1, 0, 0],
        b: [0, 0, 1],
        label: "FRONT",
    },
    Face {
        n: [0, 1, 0],
        a: [-1, 0, 0],
        b: [0, 0, 1],
        label: "BACK",
    },
    Face {
        n: [1, 0, 0],
        a: [0, 1, 0],
        b: [0, 0, 1],
        label: "RIGHT",
    },
    Face {
        n: [-1, 0, 0],
        a: [0, -1, 0],
        b: [0, 0, 1],
        label: "LEFT",
    },
];

impl Face {
    /// Cube-space point at face coordinates `(u, v)` ∈ [−1, 1]².
    fn at(&self, u: f64, v: f64) -> V3 {
        add(add(f(self.n), f(self.a), u), f(self.b), v)
    }

    /// Screen points (half-edges) of the face-coordinate rectangle
    /// `[u0, u1] × [v0, v1]`, counter-clockwise seen from outside.
    fn quad(&self, b: &Basis, (u0, u1): (f64, f64), (v0, v1): (f64, f64)) -> [Vec2; 4] {
        [
            b.project(self.at(u0, v0)),
            b.project(self.at(u1, v0)),
            b.project(self.at(u1, v1)),
            b.project(self.at(u0, v1)),
        ]
    }

    /// The region (face, edge or corner) of face cell `(su, sv)`.
    fn region(&self, su: i8, sv: i8) -> CubeDir {
        let mut d = [0i8; 3];
        for (k, dk) in d.iter_mut().enumerate() {
            *dk = self.n[k] + su * self.a[k] + sv * self.b[k];
        }
        d
    }
}

/// Which cell of a face a face coordinate falls in: −1, 0 or 1.
fn cell(t: f64) -> i8 {
    if t > EDGE_BAND {
        1
    } else if t < -EDGE_BAND {
        -1
    } else {
        0
    }
}

/// Face-coordinate interval of a cell.
fn cell_range(c: i8) -> (f64, f64) {
    match c {
        -1 => (-1.0, -EDGE_BAND),
        0 => (-EDGE_BAND, EDGE_BAND),
        _ => (EDGE_BAND, 1.0),
    }
}

/// The face hit (index in [`FACES`]) and the region under screen offset
/// `local` from the cube's centre (half-edges, y down). Only faces seen
/// from outside are tested; the nearest hit wins.
fn hit_face(b: &Basis, local: Vec2) -> Option<(usize, CubeDir)> {
    let mut best: Option<(f64, usize, CubeDir)> = None;
    for (i, face) in FACES.iter().enumerate() {
        if b.facing(f(face.n)) <= MIN_FACING {
            continue;
        }
        let Some((t, x)) = b.on_plane(local, f(face.n), 1.0) else {
            continue;
        };
        let (u, v) = (dot(x, f(face.a)), dot(x, f(face.b)));
        if u.abs() > 1.0 + 1e-6 || v.abs() > 1.0 + 1e-6 {
            continue;
        }
        if best.is_none_or(|(bt, _, _)| t < bt) {
            best = Some((t, i, face.region(cell(u), cell(v))));
        }
    }
    best.map(|(_, i, d)| (i, d))
}

/// The face, edge or corner of the cube under a screen offset `local` from
/// the cube's centre, in half-edges (y down). `None` when it misses.
fn hit_test(b: &Basis, local: Vec2) -> Option<CubeDir> {
    hit_face(b, local).map(|(_, d)| d)
}

/// The camera yaw and pitch (radians, cube space) looking from cube
/// direction `dir` towards the centre. Top and Bottom keep the current yaw
/// rounded to a quarter turn, so the plan does not spin.
pub(crate) fn target_view(dir: CubeDir, current_yaw: f64) -> (f64, f64) {
    let d = f(dir);
    let h = d[0].hypot(d[1]);
    if h < 0.5 {
        let yaw = (current_yaw / FRAC_PI_2).round() * FRAC_PI_2;
        let pitch = TOP_PITCH_DEG.to_radians() * d[2].signum();
        (yaw, pitch)
    } else {
        (d[1].atan2(d[0]), d[2].atan2(h))
    }
}

/// Human name of a cube direction, for tooltips and the *Orient to a
/// Direction* menu ("Top", "Front Right", "Top Front Left").
pub(crate) fn dir_name(dir: CubeDir) -> String {
    let mut parts = Vec::new();
    match dir[2] {
        1 => parts.push("Top"),
        -1 => parts.push("Bottom"),
        _ => {}
    }
    match dir[1] {
        -1 => parts.push("Front"),
        1 => parts.push("Back"),
        _ => {}
    }
    match dir[0] {
        1 => parts.push("Right"),
        -1 => parts.push("Left"),
        _ => {}
    }
    parts.join(" ")
}

/// The 26 cube directions: faces, then edges, then corners.
pub(crate) fn all_dirs() -> Vec<CubeDir> {
    let mut v: Vec<CubeDir> = Vec::with_capacity(26);
    for x in -1i8..=1 {
        for y in -1i8..=1 {
            for z in -1i8..=1 {
                if [x, y, z] != [0, 0, 0] {
                    v.push([x, y, z]);
                }
            }
        }
    }
    v.sort_by_key(|d| d.iter().filter(|c| **c != 0).count());
    v
}

/// `a` minus `b`, wrapped into (−π, π].
fn angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (a - b) % TAU;
    if d > PI {
        d -= TAU;
    } else if d <= -PI {
        d += TAU;
    }
    d
}

/// A camera pose the View Cube animates between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    /// Radians.
    pub yaw: f64,
    /// Radians.
    pub pitch: f64,
    /// Radians about the view direction.
    pub roll: f64,
    /// Model mm.
    pub target: [f64; 3],
    /// mm.
    pub distance: f64,
}

impl Pose {
    /// The pose of `cam`.
    pub fn of(cam: &OrbitCamera) -> Pose {
        Pose {
            yaw: cam.yaw,
            pitch: cam.pitch,
            roll: cam.roll,
            target: [cam.target.x, cam.target.y, cam.target.z],
            distance: cam.distance,
        }
    }

    /// Put `cam` in this pose (projection unchanged).
    pub fn apply(&self, cam: &mut OrbitCamera) {
        cam.yaw = self.yaw;
        cam.pitch = self.pitch;
        cam.roll = self.roll;
        cam.target = Point3::new(self.target[0], self.target[1], self.target[2]);
        cam.distance = self.distance;
    }

    /// The pose a fraction `t` ∈ [0, 1] of the way from `a` to `b`; yaw
    /// and roll turn the short way round, distance interpolates
    /// geometrically.
    pub fn lerp(a: &Pose, b: &Pose, t: f64) -> Pose {
        if t <= 0.0 {
            return *a;
        }
        if t >= 1.0 {
            return *b;
        }
        let l = |x: f64, y: f64| x + (y - x) * t;
        Pose {
            yaw: a.yaw + angle_diff(b.yaw, a.yaw) * t,
            pitch: l(a.pitch, b.pitch),
            roll: a.roll + angle_diff(b.roll, a.roll) * t,
            target: [
                l(a.target[0], b.target[0]),
                l(a.target[1], b.target[1]),
                l(a.target[2], b.target[2]),
            ],
            distance: (a.distance.max(1e-9).ln() * (1.0 - t) + b.distance.max(1e-9).ln() * t).exp(),
        }
    }
}

impl From<HomeView> for Pose {
    fn from(h: HomeView) -> Pose {
        Pose {
            yaw: h.yaw,
            pitch: h.pitch,
            roll: 0.0,
            target: h.target,
            distance: h.distance,
        }
    }
}

impl From<Pose> for HomeView {
    fn from(p: Pose) -> HomeView {
        HomeView {
            yaw: p.yaw,
            pitch: p.pitch,
            target: p.target,
            distance: p.distance,
        }
    }
}

/// Smoothstep easing.
fn ease(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A running camera animation (egui temp memory).
#[derive(Debug, Clone, Copy)]
struct Anim {
    from: Pose,
    to: Pose,
    start: f64,
}

fn anim_id() -> Id {
    Id::unique("ferro_view_cube_anim")
}

/// Animate the camera to `to` over [`ANIM_SECS`].
fn animate_to(app: &FerroApp, ctx: &egui::Context, to: Pose) {
    let anim = Anim {
        from: Pose::of(&app.camera),
        to,
        start: ctx.input(|i| i.time),
    };
    ctx.data_mut(|d| d.insert_temp(anim_id(), anim));
    ctx.request_repaint();
}

/// Stop a running View Cube animation (the user took the camera).
pub(crate) fn cancel_animation(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Anim>(anim_id()));
}

/// Is a View Cube camera animation running? (The UI script driver's
/// `wait_idle` waits for it.)
pub(crate) fn animating(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Anim>(anim_id()).is_some())
}

/// Advance a running animation.
fn tick(app: &mut FerroApp, ctx: &egui::Context) {
    let Some(anim) = ctx.data(|d| d.get_temp::<Anim>(anim_id())) else {
        return;
    };
    let t = (ctx.input(|i| i.time) - anim.start) / ANIM_SECS;
    Pose::lerp(&anim.from, &anim.to, ease(t)).apply(&mut app.camera);
    if t >= 1.0 {
        cancel_animation(ctx);
    } else {
        ctx.request_repaint();
    }
}

/// The Home pose: the saved Home view, else the default 3D view zoomed to
/// the model's extents.
fn home_pose(app: &FerroApp) -> Pose {
    if let Some(h) = app.settings.home_view {
        return h.into();
    }
    let mut cam = app.camera.clone();
    cam.set_view(HOME_YAW_DEG, HOME_PITCH_DEG);
    cam.zoom_extents(scene::doc_bounds(app.doc()));
    Pose::of(&cam)
}

/// *Go Home*: the Home view, animated.
pub(crate) fn go_home(app: &mut FerroApp, ctx: &egui::Context) {
    let to = framed(app, ctx, home_pose(app));
    animate_to(app, ctx, to);
}

/// Session state of the cube (egui temp memory): *Lock to Selection*,
/// a pending *Orient to a Plane* pick, the *Save View* name being typed
/// and the *Options…* window.
#[derive(Debug, Clone, Default)]
struct CubeState {
    lock: bool,
    orient_pick: bool,
    save_name: Option<String>,
    options: bool,
}

fn state_id() -> Id {
    Id::unique("ferro_view_cube_state")
}

fn state(ctx: &egui::Context) -> CubeState {
    ctx.data(|d| d.get_temp::<CubeState>(state_id()))
        .unwrap_or_default()
}

fn set_state(ctx: &egui::Context, f: impl FnOnce(&mut CubeState)) {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<CubeState>(state_id())));
}

/// Is *Lock to Selection* on?
pub(crate) fn locked_to_selection(ctx: &egui::Context) -> bool {
    state(ctx).lock
}

/// *Lock to Selection*: orbiting and cube clicks centre on the selection.
pub(crate) fn toggle_lock_to_selection(ctx: &egui::Context) {
    set_state(ctx, |s| s.lock = !s.lock);
}

/// The selection's bounding box, if anything with geometry is selected.
fn selection_box(app: &FerroApp) -> Option<BoundingBox3> {
    let doc = app.doc();
    app.interaction
        .selection()
        .iter()
        .filter_map(|id| doc.get(*id).and_then(|e| e.bounding_box()))
        .reduce(|a, b| a.union(b))
}

/// `to`, framed on the selection when *Lock to Selection* is on, else on
/// the model when *Fit on change* is on.
fn framed(app: &FerroApp, ctx: &egui::Context, to: Pose) -> Pose {
    let bb = selection_box(app).filter(|_| locked_to_selection(ctx));
    let fit = app.settings.view_cube.fit_on_change;
    let Some(bb) = bb.or_else(|| fit.then(|| scene::doc_bounds(app.doc())).flatten()) else {
        return to;
    };
    let mut cam = app.camera.clone();
    to.apply(&mut cam);
    cam.zoom_extents(Some(bb));
    Pose::of(&cam)
}

/// The settings key of the active view for *Set View as Front*.
fn front_key(app: &FerroApp) -> String {
    app.active_view()
        .map(|id| id.to_string())
        .unwrap_or_else(|| "default".into())
}

/// Radians the cube's FRONT is turned about Z in the active view.
fn front(app: &FerroApp) -> f64 {
    app.settings
        .view_cube
        .fronts
        .get(&front_key(app))
        .copied()
        .unwrap_or(0.0)
}

/// The cube of the app's camera.
fn basis(app: &FerroApp) -> Basis {
    Basis::of(&app.camera, front(app))
}

/// Click a face, edge or corner, or *Orient to a Direction*: animate to
/// the view from cube direction `dir`, upright, projection kept.
pub(crate) fn turn_to(app: &mut FerroApp, ctx: &egui::Context, dir: CubeDir) {
    let to = framed(app, ctx, turn_pose(app, dir));
    animate_to(app, ctx, to);
}

/// The camera's pose turned to look from cube direction `dir`, upright.
fn turn_pose(app: &FerroApp, dir: CubeDir) -> Pose {
    let fr = front(app);
    let (yaw, pitch) = target_view(dir, app.camera.yaw - fr);
    let mut to = Pose::of(&app.camera);
    to.yaw = yaw + fr;
    to.pitch = pitch;
    to.roll = 0.0;
    to
}

/// The face, edge or corner direction closest to the cube's eye
/// (*Snap to closest view*).
fn closest_dir(b: &Basis) -> CubeDir {
    let cos = |d: CubeDir| dot(f(d), b.eye) / dot(f(d), f(d)).sqrt();
    all_dirs()
        .into_iter()
        .max_by(|x, y| cos(*x).total_cmp(&cos(*y)))
        .unwrap_or([0, -1, 0])
}

/// A side of the face-on cube on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Right,
    Left,
    Up,
    Down,
}

impl Side {
    const ALL: [Side; 4] = [Side::Right, Side::Left, Side::Up, Side::Down];

    /// Screen direction (y down).
    fn screen(self) -> Vec2 {
        match self {
            Side::Right => Vec2::new(1.0, 0.0),
            Side::Left => Vec2::new(-1.0, 0.0),
            Side::Up => Vec2::new(0.0, -1.0),
            Side::Down => Vec2::new(0.0, 1.0),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Side::Right => "right",
            Side::Left => "left",
            Side::Up => "up",
            Side::Down => "down",
        }
    }
}

/// The eye and up directions (cube space, snapped to axes) after turning a
/// face-on view to the face on `side`: the cube turns about the screen
/// axis, so screen up stays up for left / right turns.
fn adjacent(b: &Basis, side: Side) -> (CubeDir, CubeDir) {
    let neg = |d: CubeDir| d.map(|c| -c);
    let (r, u, e) = (snap_axis(b.right), snap_axis(b.up), snap_axis(b.eye));
    match side {
        Side::Right => (r, u),
        Side::Left => (neg(r), u),
        Side::Up => (u, neg(e)),
        Side::Down => (neg(u), e),
    }
}

/// The eye and up directions (cube space) after rolling the view a quarter
/// turn: `clockwise` turns the model clockwise on screen.
fn rolled(b: &Basis, clockwise: bool) -> (CubeDir, CubeDir) {
    let (r, e) = (snap_axis(b.right), snap_axis(b.eye));
    (e, if clockwise { r.map(|c| -c) } else { r })
}

/// Animate the camera to look from cube-space `eye` with cube-space `up`.
fn look_cube(app: &mut FerroApp, ctx: &egui::Context, (eye, up): (CubeDir, CubeDir)) {
    let fr = front(app);
    let mut cam = app.camera.clone();
    cam.look_along(to_model(f(eye), fr), to_model(f(up), fr));
    let to = framed(app, ctx, Pose::of(&cam));
    animate_to(app, ctx, to);
}

/// A face-on triangle: turn to the adjacent face on `side`.
pub(crate) fn turn_adjacent(app: &mut FerroApp, ctx: &egui::Context, side: Side) {
    let b = basis(app);
    look_cube(app, ctx, adjacent(&b, side));
}

/// A roll arrow: roll the view 90° about the view direction.
pub(crate) fn roll_view(app: &mut FerroApp, ctx: &egui::Context, clockwise: bool) {
    let b = basis(app);
    look_cube(app, ctx, rolled(&b, clockwise));
}

/// *Perspective* / *Orthographic*: the active view's projection.
pub(crate) fn set_orthographic(app: &mut FerroApp, orthographic: bool) {
    app.set_projection(orthographic);
}

/// *Set Current View as Home*.
pub(crate) fn set_home(app: &mut FerroApp) {
    app.settings.home_view = Some(Pose::of(&app.camera).into());
    save_settings(app);
    app.say("Home view set", false);
}

/// *Set View as Front*: the cube's FRONT faces the current view direction
/// in the active view (app setting).
pub(crate) fn set_front(app: &mut FerroApp) {
    let front = angle_diff(app.camera.yaw + FRAC_PI_2, 0.0);
    let key = front_key(app);
    app.settings.view_cube.fronts.insert(key, front);
    save_settings(app);
    app.say("This view is now the cube's Front", false);
}

/// *Reset Front*: FRONT faces −Y again in the active view.
pub(crate) fn reset_front(app: &mut FerroApp) {
    let key = front_key(app);
    if app.settings.view_cube.fronts.remove(&key).is_some() {
        save_settings(app);
    }
}

/// *Show Compass*.
pub(crate) fn toggle_compass(app: &mut FerroApp) {
    app.settings.view_cube.show_compass = !app.settings.view_cube.show_compass;
    save_settings(app);
}

/// *Orient to View*: look along view `id` (plan, section or 3D), framed on
/// its section box when it has an active one, else on the model.
pub(crate) fn orient_to_view(app: &mut FerroApp, ctx: &egui::Context, id: ElementId) {
    let doc = app.doc();
    let Some(view) = doc.get(id).and_then(|e| e.as_view()) else {
        return;
    };
    let eye = view.camera.eye - view.camera.target;
    let up = view.camera.up.as_vec();
    let bb = match view.view_type {
        ViewType::View3D {
            section_box: Some(b),
            ..
        } if view.section_box_active => Some(b),
        _ => None,
    }
    .or_else(|| scene::doc_bounds(doc));
    let mut cam = app.camera.clone();
    cam.look_along(eye, up);
    if bb.is_some() {
        cam.zoom_extents(bb);
    }
    animate_to(app, ctx, Pose::of(&cam));
}

/// *Orient to a Plane…*: the next viewport click picks a face, a reference
/// plane or a level (Esc cancels).
pub(crate) fn start_orient_to_plane(app: &mut FerroApp, ctx: &egui::Context) {
    set_state(ctx, |s| s.orient_pick = true);
    app.say(
        "Orient to a Plane: click a face, a reference plane or a level (Esc cancels)",
        false,
    );
}

/// Is an *Orient to a Plane* pick waiting for a viewport click?
pub(crate) fn orient_pending(ctx: &egui::Context) -> bool {
    state(ctx).orient_pick
}

/// Stop waiting for an *Orient to a Plane* pick.
pub(crate) fn cancel_orient(ctx: &egui::Context) {
    set_state(ctx, |s| s.orient_pick = false);
}

/// The plane of a level or reference plane at `near`: a point on it, its
/// normal and its own up direction (model Z for a level, so a plan keeps
/// the screen's up).
fn datum_plane(app: &FerroApp, id: ElementId, near: Point3) -> Option<(Point3, Vec3, Vec3)> {
    let e = app.doc().get(id)?;
    match &e.body {
        ElementBody::Level(l) => Some((
            Point3::new(near.x, near.y, l.elevation.mm()),
            Vec3::Z,
            Vec3::Z,
        )),
        ElementBody::ReferencePlane(r) => {
            let p = r.plane().ok()?;
            Some((p.project(near), p.normal().as_vec(), p.y_axis().as_vec()))
        }
        _ => None,
    }
}

/// The camera looking square at the plane through `point` with normal `n`
/// (turned towards the eye), its up `up` as far as it allows; distance
/// kept.
pub(crate) fn facing_plane(cam: &OrbitCamera, point: Point3, n: Vec3, up: Vec3) -> OrbitCamera {
    let n = if (cam.eye() - point).dot(n) < 0.0 {
        -n
    } else {
        n
    };
    let mut c = cam.clone();
    c.target = point;
    c.look_along(n, up);
    c
}

/// The viewport click of an *Orient to a Plane* pick: `snap` is what lies
/// under the cursor, `datum` a level or reference plane drawn there.
/// Returns `true` when the camera turned (the pick is over).
pub(crate) fn orient_pick(
    app: &mut FerroApp,
    ctx: &egui::Context,
    snap: Option<SnapResult>,
    datum: Option<ElementId>,
) -> bool {
    let near = snap.map_or(app.camera.target, |s| s.point);
    let on_datum = datum.and_then(|id| Some((datum_plane(app, id, near)?, Some(id))));
    let plane = on_datum
        .or_else(|| snap.and_then(|s| Some(((s.point, s.normal?.as_vec(), Vec3::Z), None))));
    let Some(((p, n, up), datum)) = plane else {
        app.say(
            "Orient to a Plane: no face here; click a face, a reference plane or a level",
            true,
        );
        return false;
    };
    cancel_orient(ctx);
    let what = oriented_label(app, datum, snap.and_then(|s| s.element));
    let cam = facing_plane(&app.camera, p, n, up);
    animate_to(app, ctx, Pose::of(&cam));
    app.say(format!("Oriented to {what}"), false);
    true
}

/// What an *Orient to a Plane* pick turned to, for the status line:
/// "level Ground", "reference plane Axis A", "a face of Walls #3", "the
/// ground".
fn oriented_label(app: &FerroApp, datum: Option<ElementId>, face_of: Option<ElementId>) -> String {
    let doc = app.doc();
    if let Some(e) = datum.and_then(|id| doc.get(id)) {
        let kind = match e.body {
            ElementBody::Level(_) => "level",
            _ => "reference plane",
        };
        return format!("{kind} {}", e.label());
    }
    match face_of.and_then(|id| doc.get(id)) {
        Some(e) => format!("a face of {}", crate::ui::element_label(e)),
        None => "the ground".to_string(),
    }
}

/// *Save View*: ask for a name, then create a 3D view from the screen.
pub(crate) fn start_save_view(app: &FerroApp, ctx: &egui::Context) {
    let name = crate::app::views::unique_view_name(app.doc(), "3D View");
    set_state(ctx, |s| s.save_name = Some(name));
}

/// *Options…*: the cube's options window.
pub(crate) fn open_options(ctx: &egui::Context) {
    set_state(ctx, |s| s.options = true);
}

/// Close the cube's options window (its ✕, Esc).
pub(crate) fn close_options(ctx: &egui::Context) {
    set_state(ctx, |s| s.options = false);
}

/// Whether the cube's options window is open.
#[cfg(test)]
pub(crate) fn options_open(ctx: &egui::Context) -> bool {
    state(ctx).options
}

/// What the pointer is over in the View Cube.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Over {
    Cube(CubeDir),
    /// The compass ring; `Some(dir)` on a letter (N = +Y …).
    Ring(Option<CubeDir>),
    /// A face-on triangle.
    Turn(Side),
    /// A roll arrow: `true` = clockwise.
    Roll(bool),
}

/// Compass letters: direction (cube space) and label.
const COMPASS: [(CubeDir, &str); 4] = [
    ([0, 1, 0], "N"),
    ([1, 0, 0], "E"),
    ([0, -1, 0], "S"),
    ([-1, 0, 0], "W"),
];

/// The ring under `local` (half-edges from the cube centre), if any.
fn ring_hit(b: &Basis, local: Vec2) -> Option<Over> {
    // Seen edge-on (the eye at the ring's height) the ring is a line.
    if (b.eye[2] * EYE - RING_Z).abs() < 0.05 {
        return None;
    }
    let (_, p) = b.on_plane(local, [0.0, 0.0, 1.0], RING_Z)?;
    let (x, y) = (p[0], p[1]);
    let r = x.hypot(y);
    if !(RING_IN - 0.15..=RING_OUT + 0.15).contains(&r) {
        return None;
    }
    let letter = COMPASS
        .iter()
        .find(|(d, _)| (x * d[0] as f64 + y * d[1] as f64) / r > 25f64.to_radians().cos())
        .map(|(d, _)| *d);
    Some(Over::Ring(letter))
}

/// Angular span (degrees, counter-clockwise from screen right, y up) of a
/// roll arrow's arc, from its tail to its head.
fn roll_span(clockwise: bool) -> (f32, f32) {
    if clockwise {
        (38.0, 16.0)
    } else {
        (52.0, 74.0)
    }
}

/// The face-on triangle or roll arrow under `local`, if the view is
/// face-on.
fn control_hit(b: &Basis, local: Vec2) -> Option<Over> {
    b.face_on()?;
    for side in Side::ALL {
        if (local - side.screen() * TRI_AT).length() < 0.3 {
            return Some(Over::Turn(side));
        }
    }
    let r = local.length();
    if (r - ROLL_R).abs() < 0.3 {
        let deg = (-local.y).atan2(local.x).to_degrees();
        for cw in [true, false] {
            let (a, z) = roll_span(cw);
            if deg >= a.min(z) - 4.0 && deg <= a.max(z) + 4.0 {
                return Some(Over::Roll(cw));
            }
        }
    }
    None
}

/// What lies under `local`: controls first, then the cube, then the ring.
fn over_at(b: &Basis, local: Vec2, compass: bool) -> Option<Over> {
    control_hit(b, local)
        .or_else(|| hit_test(b, local).map(Over::Cube))
        .or_else(|| compass.then(|| ring_hit(b, local)).flatten())
}

/// The screen rect the View Cube's box (cube, ring, Home and menu buttons,
/// orbit style switch) takes in `viewport_rect`, so overlays such as the
/// command prompt keep clear of it.
pub fn cube_box(viewport_rect: Rect, s: &ViewCubeSettings) -> Rect {
    Layout::new(viewport_rect, s).bbox()
}

/// Opacity of the cube: 1 while active, else the settings' idle opacity.
fn cube_opacity(active: bool, s: &ViewCubeSettings) -> f32 {
    if active {
        1.0
    } else if s.idle_opacity.is_finite() {
        s.idle_opacity.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Draw the View Cube in its corner of `viewport_rect` and
/// handle its clicks (turning `app.camera`). Called last in the viewport,
/// so it paints over the model and overlays; its widgets, created after
/// the viewport's, get the pointer first.
pub fn view_cube(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: egui::Rect) {
    let ctx = ui.ctx().clone();
    tick(app, &ctx);
    dialogs(app, &ctx, viewport_rect);
    let lay = Layout::new(viewport_rect, &app.settings.view_cube);
    let bbox = lay.bbox();
    if viewport_rect.width() < bbox.width() + 2.0 * MARGIN + 40.0
        || viewport_rect.height() < bbox.height() + 2.0 * MARGIN
    {
        return;
    }
    let center = lay.center;
    let reach = lay.reach();
    let area = Rect::from_center_size(center, Vec2::splat(2.0 * reach));
    let id = Id::unique("ferro_view_cube");
    let b = basis(app);
    let compass = app.settings.view_cube.show_compass;

    // What the pointer is over (only when nothing else covers it).
    let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| {
        viewport_rect.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l == ui.layer_id())
    });
    let over = pointer.and_then(|p| over_at(&b, (p - center) / lay.half, compass));
    let dragging = ctx.is_being_dragged(id) || ctx.drag_stopped_id() == Some(id);
    if over.is_some() || dragging {
        // A user grabbing the cube takes the camera from any animation.
        if ctx.input(|i| i.pointer.any_pressed()) {
            cancel_animation(&ctx);
        }
    } else if ctx.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta != Vec2::ZERO)
        && pointer.is_some_and(|p| !bbox.contains(p))
    {
        cancel_animation(&ctx);
    }

    let painter = ui.painter_at(viewport_rect);
    let active = over.is_some() || dragging;
    let opacity = cube_opacity(active, &app.settings.view_cube);
    paint(ui, &painter, &b, lay, over, (active, opacity), compass);
    note_cells(ui, &b, lay, compass);

    // The cube's widget exists only while the pointer is over the cube,
    // ring or a control (or dragging it), so the rest of the box stays the
    // viewport's.
    let mut open_menu = false;
    if over.is_some() || dragging {
        let resp = ui.interact(area, id, Sense::click_and_drag());
        open_menu = resp.secondary_clicked();
        cube_input(app, &ctx, &resp, id, over);
    }

    // Home button, top left of the box.
    let home_rect = Rect::from_center_size(
        center + Vec2::new(-reach + 9.0, -reach + 9.0),
        Vec2::splat(18.0),
    );
    let home = ui
        .interact(home_rect, id.with("home"), Sense::click())
        .on_hover_text("Home: default 3D view, zoomed to the model (or your saved Home)");
    super::drawn::note(ui, "view_cube:home", "", home_rect);
    paint_home(&painter, home_rect, home.hovered(), ui.visuals().dark_mode);
    if home.clicked() {
        go_home(app, &ctx);
    }

    // Options menu, bottom right of the cube's square (right-click the
    // cube opens the same menu).
    let menu_rect = Rect::from_center_size(
        center + Vec2::new(reach - 8.0, reach - 8.0),
        Vec2::splat(16.0),
    );
    let menu = ui
        .interact(menu_rect, id.with("menu"), Sense::click())
        .on_hover_text("View Cube menu (or right-click the cube)");
    super::drawn::note(ui, "view_cube:menu", "", menu_rect);
    paint_chevron(&painter, menu_rect, menu.hovered(), ui.visuals().dark_mode);
    if open_menu {
        egui::Popup::open_id(&ctx, egui::Popup::default_response_id(&menu));
    }
    egui::Popup::menu(&menu).show(|ui| context_menu(app, ui));

    orbit_switch(app, ui, &painter, lay.switch_rect());
}

/// Record a clickable point of every visible face, edge and corner cell,
/// compass letter and face-on control for the UI script driver (ADR 0023):
/// `view_cube:top`, `view_cube:top_front_right`, `view_cube:compass:n`,
/// `view_cube:turn:right`, `view_cube:roll:cw`.
fn note_cells(ui: &egui::Ui, b: &Basis, lay: Layout, compass: bool) {
    let note = |key: &str, label: &str, local: Vec2| {
        let at = lay.at(local);
        super::drawn::note(ui, key, label, Rect::from_center_size(at, Vec2::splat(4.0)));
    };
    for d in all_dirs() {
        // The cell's centre on the most facing face holding it.
        let best = FACES
            .iter()
            .filter(|fc| dot(f(fc.n), f(d)) > 0.5 && b.facing(f(fc.n)) > MIN_FACING)
            .max_by(|x, y| b.facing(f(x.n)).total_cmp(&b.facing(f(y.n))));
        let Some(face) = best else {
            continue;
        };
        let su = dot(f(d), f(face.a)) * 0.8;
        let sv = dot(f(d), f(face.b)) * 0.8;
        let local = b.project(face.at(su, sv));
        if hit_test(b, local) != Some(d) {
            continue;
        }
        let name = dir_name(d);
        note(
            &format!("view_cube:{}", name.to_lowercase().replace(' ', "_")),
            &name,
            local,
        );
    }
    if compass {
        let mid = (RING_IN + RING_OUT) * 0.5;
        for (d, label) in COMPASS {
            let local = b.project([mid * d[0] as f64, mid * d[1] as f64, RING_Z]);
            if ring_hit(b, local) == Some(Over::Ring(Some(d))) && hit_test(b, local).is_none() {
                note(
                    &format!("view_cube:compass:{}", label.to_lowercase()),
                    label,
                    local,
                );
            }
        }
    }
    if b.face_on().is_some() {
        for side in Side::ALL {
            note(
                &format!("view_cube:turn:{}", side.key()),
                "",
                side.screen() * TRI_AT,
            );
        }
        for cw in [true, false] {
            let (a, z) = roll_span(cw);
            let m = ((a + z) * 0.5).to_radians();
            note(
                if cw {
                    "view_cube:roll:cw"
                } else {
                    "view_cube:roll:ccw"
                },
                "",
                Vec2::new(m.cos(), -m.sin()) * ROLL_R,
            );
        }
    }
}

/// Clicks and drags on the cube, ring and controls.
fn cube_input(
    app: &mut FerroApp,
    ctx: &egui::Context,
    resp: &Response,
    id: Id,
    over: Option<Over>,
) {
    let mode_id = id.with("mode");
    if resp.drag_started() {
        let ring = matches!(over, Some(Over::Ring(_)));
        ctx.data_mut(|d| d.insert_temp(mode_id, ring));
    }
    let ring = ctx.data(|m| m.get_temp::<bool>(mode_id)).unwrap_or(false);
    if resp.dragged() {
        cancel_animation(ctx);
        let d = resp.drag_delta();
        let (dx, dy) = (d.x as f64, if ring { 0.0 } else { d.y as f64 });
        let upright = ring || app.settings.view_cube.keep_upright;
        let turn = |c: &mut OrbitCamera| {
            if upright {
                c.orbit(dx, dy)
            } else {
                c.tumble(dx, dy)
            }
        };
        match selection_box(app).filter(|_| locked_to_selection(ctx)) {
            Some(bb) => turn_about(&mut app.camera, bb.center(), turn),
            None => turn(&mut app.camera),
        }
        ctx.request_repaint();
        return;
    }
    if resp.drag_stopped() && !ring && app.settings.view_cube.snap_to_closest {
        let dir = closest_dir(&basis(app));
        let to = turn_pose(app, dir);
        animate_to(app, ctx, to);
        return;
    }
    let tip = match over {
        Some(Over::Cube(dir)) => dir_name(dir),
        Some(Over::Ring(Some(d))) => format!("View from {}", compass_name(d)),
        Some(Over::Ring(None)) => "Drag to turn the view".to_string(),
        Some(Over::Turn(_)) => "Turn to this side".to_string(),
        Some(Over::Roll(true)) => "Roll the view 90° clockwise".to_string(),
        Some(Over::Roll(false)) => "Roll the view 90° counter-clockwise".to_string(),
        None => return,
    };
    let resp = resp.clone().on_hover_text(tip);
    if !resp.clicked() {
        return;
    }
    match over {
        Some(Over::Cube(dir)) => turn_to(app, ctx, dir),
        Some(Over::Ring(Some(d))) => {
            let fr = front(app);
            let (yaw, _) = target_view(d, app.camera.yaw - fr);
            let mut to = Pose::of(&app.camera);
            to.yaw = yaw + fr;
            let to = framed(app, ctx, to);
            animate_to(app, ctx, to);
        }
        Some(Over::Turn(side)) => turn_adjacent(app, ctx, side),
        Some(Over::Roll(cw)) => roll_view(app, ctx, cw),
        _ => {}
    }
}

fn compass_name(d: CubeDir) -> &'static str {
    match d {
        [0, 1, 0] => "North",
        [1, 0, 0] => "East",
        [0, -1, 0] => "South",
        _ => "West",
    }
}

/// The two-segment orbit style switch under the ring (ADR 0028 §3).
fn orbit_switch(app: &mut FerroApp, ui: &mut egui::Ui, painter: &egui::Painter, r: Rect) {
    let dark = ui.visuals().dark_mode;
    let accent = crate::theme::of_painter(painter).accent;
    let (bg, fg, line) = if dark {
        (
            Color32::from_rgba_unmultiplied(60, 63, 70, 220),
            Color32::from_gray(215),
            Color32::from_gray(110),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(236, 238, 242, 230),
            Color32::from_gray(60),
            Color32::from_gray(160),
        )
    };
    painter.rect_filled(r, 4.0, bg);
    let half = r.width() * 0.5;
    for (k, style) in [OrbitStyle::Revit, OrbitStyle::SketchUp]
        .into_iter()
        .enumerate()
    {
        let seg = Rect::from_min_size(
            r.min + Vec2::new(half * k as f32, 0.0),
            r.size() * Vec2::new(0.5, 1.0),
        );
        let tip = match style {
            OrbitStyle::Revit => {
                "Revit: Shift + middle drag orbits around the selection or the \
                 point under the cursor, middle drag pans"
            }
            OrbitStyle::SketchUp => "SketchUp: middle drag orbits, Shift + middle drag pans",
        };
        let resp = ui
            .interact(
                seg,
                Id::unique("ferro_view_cube_orbit").with(k),
                Sense::click(),
            )
            .on_hover_text(tip);
        super::drawn::note(
            ui,
            &format!("view_cube:orbit:{}", style.label().to_lowercase()),
            style.label(),
            seg,
        );
        let on = app.settings.orbit_style == style;
        if on {
            painter.rect_filled(seg.shrink(1.0), 3.0, accent.gamma_multiply(0.85));
        } else if resp.hovered() {
            painter.rect_filled(seg.shrink(1.0), 3.0, accent.gamma_multiply(0.25));
        }
        painter.text(
            seg.center(),
            egui::Align2::CENTER_CENTER,
            style.label(),
            egui::FontId::proportional(10.0),
            if on { Color32::WHITE } else { fg },
        );
        if resp.clicked() && !on {
            app.settings.orbit_style = style;
            save_settings(app);
        }
    }
    painter.rect_stroke(r, 4.0, Stroke::new(0.8, line), egui::StrokeKind::Inside);
}

/// Record a menu line for the UI script driver (ADR 0023) as
/// `view_cube:item:<label in lower case, spaces as _, no …>`.
fn menu_note(ui: &egui::Ui, label: &str, r: &egui::Response) {
    let key = format!(
        "view_cube:item:{}",
        label.to_lowercase().replace('…', "").replace(' ', "_")
    );
    super::drawn::note(ui, &key, label, r.rect);
}

/// A menu button that closes the menu when clicked.
fn item(ui: &mut egui::Ui, label: &str, tip: &str) -> bool {
    let r = ui.button(label);
    let r = if tip.is_empty() {
        r
    } else {
        r.on_hover_text(tip)
    };
    menu_note(ui, label, &r);
    let clicked = r.clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Revit's ViewCube context menu, in Revit's order (ADR 0028 §2).
fn context_menu(app: &mut FerroApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if item(ui, "Go Home", "") {
        go_home(app, &ctx);
    }
    if item(
        ui,
        "Save View",
        "Create a 3D view from the screen, named by you",
    ) {
        start_save_view(app, &ctx);
    }
    let mut lock = locked_to_selection(&ctx);
    let r = ui
        .checkbox(&mut lock, "Lock to Selection")
        .on_hover_text("Orbiting and cube clicks centre on the selection");
    menu_note(ui, "Lock to Selection", &r);
    if r.changed() {
        toggle_lock_to_selection(&ctx);
    }
    ui.separator();
    let reason = app.projection_locked();
    for (ortho, label) in [(false, "Perspective"), (true, "Orthographic")] {
        let r = ui.add_enabled(
            reason.is_none(),
            egui::RadioButton::new(app.camera.parallel == ortho, label),
        );
        let r = match reason {
            Some(why) => r.on_disabled_hover_text(why),
            None => r,
        };
        menu_note(ui, label, &r);
        if r.clicked() {
            set_orthographic(app, ortho);
        }
    }
    ui.separator();
    if item(
        ui,
        "Set Current View as Home",
        "The house button returns to this view (saved for this computer)",
    ) {
        set_home(app);
    }
    if item(
        ui,
        "Set View as Front",
        "The cube's FRONT faces this view direction",
    ) {
        set_front(app);
    }
    if item(ui, "Reset Front", "FRONT faces south (−Y) again") {
        reset_front(app);
    }
    ui.separator();
    let r = ui.menu_button("Orient to View", |ui| {
        let views: Vec<(ElementId, String)> = app
            .doc()
            .views()
            .iter()
            .map(|e| (e.id, e.label()))
            .collect();
        if views.is_empty() {
            ui.label("No saved views");
        }
        for (id, label) in views {
            let r = ui.button(&label);
            super::drawn::note(
                ui,
                &format!(
                    "view_cube:item:view:{}",
                    label.to_lowercase().replace(' ', "_")
                ),
                &label,
                r.rect,
            );
            if r.clicked() {
                orient_to_view(app, &ctx, id);
                ui.close();
            }
        }
    });
    menu_note(ui, "Orient to View", &r.response);
    let r = ui.menu_button("Orient to a Direction", |ui| {
        for d in all_dirs() {
            let name = dir_name(d);
            let r = ui.button(&name);
            super::drawn::note(
                ui,
                &format!(
                    "view_cube:item:dir:{}",
                    name.to_lowercase().replace(' ', "_")
                ),
                &name,
                r.rect,
            );
            if r.clicked() {
                turn_to(app, &ctx, d);
                ui.close();
            }
        }
    });
    menu_note(ui, "Orient to a Direction", &r.response);
    if item(
        ui,
        "Orient to a Plane…",
        "Click a face, a reference plane or a level: the view looks square at it",
    ) {
        start_orient_to_plane(app, &ctx);
    }
    ui.separator();
    let mut show = app.settings.view_cube.show_compass;
    let r = ui.checkbox(&mut show, "Show Compass");
    menu_note(ui, "Show Compass", &r);
    if r.changed() {
        toggle_compass(app);
    }
    if item(ui, "Options…", "") {
        open_options(&ctx);
    }
}

/// The *Save View* name prompt and the *Options…* window.
fn dialogs(app: &mut FerroApp, ctx: &egui::Context, viewport_rect: Rect) {
    let st = state(ctx);
    if let Some(mut name) = st.save_name {
        let mut done: Option<bool> = None;
        egui::Window::new("Save View")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label("Name of the new 3D view:");
                let r = ui.text_edit_singleline(&mut name);
                super::drawn::note(ui, "view_cube:save_view:name", "", r.rect);
                r.request_focus();
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    let ok = ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Save"));
                    super::drawn::note(ui, "view_cube:save_view:save", "Save", ok.rect);
                    if ok.clicked() || (enter && !name.trim().is_empty()) {
                        done = Some(true);
                    }
                    let cancel = ui.button("Cancel");
                    if cancel.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(save) => {
                set_state(ctx, |s| s.save_name = None);
                if save {
                    app.save_view_as(name.trim().to_string());
                }
            }
            None => set_state(ctx, |s| s.save_name = Some(name)),
        }
    }
    if st.options {
        let mut open = true;
        let bx = cube_box(viewport_rect, &app.settings.view_cube);
        let x = if bx.center().x > viewport_rect.center().x {
            bx.left() - 200.0
        } else {
            bx.right() + 8.0
        };
        let y = if bx.center().y < viewport_rect.center().y {
            bx.bottom() + 8.0
        } else {
            bx.top() - 300.0
        };
        egui::Window::new("View Cube Options")
            .default_pos(Pos2::new(x, y.max(viewport_rect.top())))
            .collapsible(false)
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                super::drawn::note(ui, "view_cube:options", "View Cube Options", ui.max_rect());
                let mut show = app.settings.view_cube.show_compass;
                if ui.checkbox(&mut show, "Show compass").changed() {
                    toggle_compass(app);
                }
                if crate::settings_window::view_cube_section(ui, &mut app.settings.view_cube) {
                    save_settings(app);
                }
                ui.separator();
                ui.label("Orbit style");
                for s in OrbitStyle::ALL {
                    if ui.radio(app.settings.orbit_style == s, s.label()).clicked() {
                        app.settings.orbit_style = s;
                        save_settings(app);
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(
                        app.settings.home_view.is_some(),
                        egui::Button::new("Reset Home"),
                    )
                    .on_hover_text("Home returns to the default 3D view, zoomed to the model")
                    .clicked()
                {
                    app.settings.home_view = None;
                    save_settings(app);
                }
                if ui.button("Reset Front").clicked() {
                    reset_front(app);
                }
            });
        if !open {
            close_options(ctx);
        }
    }
}

fn save_settings(app: &mut FerroApp) {
    if let Err(e) = app.settings.save() {
        app.say(format!("Could not save settings: {e}"), true);
    }
}

/// Colours of the cube for the theme.
struct Palette {
    face: [f32; 3],
    edge: Color32,
    text: Color32,
    ring: Color32,
    ring_edge: Color32,
    letter: Color32,
    control: Color32,
}

fn palette(dark: bool, opacity: f32) -> Palette {
    let a = |c: Color32| c.gamma_multiply(opacity);
    if dark {
        Palette {
            face: [112.0, 117.0, 126.0],
            edge: a(Color32::from_gray(40)),
            text: a(Color32::from_gray(235)),
            ring: a(Color32::from_rgba_unmultiplied(70, 74, 82, 200)),
            ring_edge: a(Color32::from_gray(120)),
            letter: a(Color32::from_gray(210)),
            control: a(Color32::from_gray(200)),
        }
    } else {
        Palette {
            face: [240.0, 242.0, 246.0],
            edge: a(Color32::from_gray(105)),
            text: a(Color32::from_gray(55)),
            ring: a(Color32::from_rgba_unmultiplied(205, 208, 214, 210)),
            ring_edge: a(Color32::from_gray(150)),
            letter: a(Color32::from_gray(70)),
            control: a(Color32::from_gray(95)),
        }
    }
}

/// Brightness of a face with outward normal `n`: a fixed light from the
/// viewer's upper left, so the face most towards the viewer is lightest.
fn shade(b: &Basis, n: V3) -> f32 {
    let l = add(add(add([0.0; 3], b.right, -0.45), b.up, 0.55), b.eye, 1.0);
    let len = dot(l, l).sqrt();
    let k = (dot(n, l) / len).max(0.0);
    (0.58 + 0.42 * k) as f32
}

/// Paint the ring, the cube, the hover highlight and the face-on controls.
fn paint(
    ui: &egui::Ui,
    painter: &egui::Painter,
    b: &Basis,
    lay: Layout,
    over: Option<Over>,
    (active, opacity): (bool, f32),
    compass: bool,
) {
    let accent = crate::theme::of_painter(painter).accent;
    let pal = palette(ui.visuals().dark_mode, opacity);
    let to_screen = |v: Vec2| lay.at(v);

    if compass {
        let font = 10.0 * lay.half / HALF;
        paint_ring(painter, b, &pal, accent, over, (active, font), to_screen);
    }

    // Faces seen from outside; the cube is convex, so they never overlap.
    let hover_dir = match over {
        Some(Over::Cube(d)) => Some(d),
        _ => None,
    };
    for face in FACES.iter().filter(|fc| b.facing(f(fc.n)) > MIN_FACING) {
        let nf = f(face.n);
        let k = shade(b, nf);
        let c = pal.face;
        let fill = Color32::from_rgb(
            (c[0] * k).min(255.0) as u8,
            (c[1] * k).min(255.0) as u8,
            (c[2] * k).min(255.0) as u8,
        )
        .gamma_multiply(opacity);
        let quad = face.quad(b, (-1.0, 1.0), (-1.0, 1.0)).map(to_screen);
        painter.add(Shape::convex_polygon(quad.to_vec(), fill, Stroke::NONE));
        if let Some(d) = hover_dir {
            // The hovered region covers this face where d·n = 1.
            if dot(f(d), nf) > 0.5 {
                let su = dot(f(d), f(face.a)).round() as i8;
                let sv = dot(f(d), f(face.b)).round() as i8;
                let cell = face.quad(b, cell_range(su), cell_range(sv)).map(to_screen);
                painter.add(Shape::convex_polygon(
                    cell.to_vec(),
                    accent.gamma_multiply(0.55),
                    Stroke::new(1.0, accent),
                ));
            }
        }
        if b.facing(nf) > 0.15 {
            face_label(ui, painter, face, b, lay, pal.text);
        }
        let mut outline = quad.to_vec();
        outline.push(quad[0]);
        painter.add(Shape::line(outline, Stroke::new(1.0, pal.edge)));
    }

    if b.face_on().is_some() {
        paint_controls(painter, &pal, accent, over, to_screen);
    }
}

/// The compass ring and its letters.
fn paint_ring(
    painter: &egui::Painter,
    b: &Basis,
    pal: &Palette,
    accent: Color32,
    over: Option<Over>,
    (active, font): (bool, f32),
    to_screen: impl Fn(Vec2) -> Pos2,
) {
    let ring_hover = matches!(over, Some(Over::Ring(_)));
    let mut mesh = Mesh::default();
    let n = 64;
    let ring_fill = if ring_hover {
        accent.gamma_multiply(0.45)
    } else {
        pal.ring
    };
    let pt = |r: f64, k: usize| {
        let t = k as f64 / n as f64 * TAU;
        to_screen(b.project([r * t.cos(), r * t.sin(), RING_Z]))
    };
    for k in 0..=n {
        mesh.colored_vertex(pt(RING_IN, k), ring_fill);
        mesh.colored_vertex(pt(RING_OUT, k), ring_fill);
    }
    for k in 0..n as u32 {
        let i = 2 * k;
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i + 1, i + 3, i + 2);
    }
    painter.add(Shape::mesh(mesh));
    for r in [RING_IN, RING_OUT] {
        let pts: Vec<Pos2> = (0..=n).map(|k| pt(r, k)).collect();
        painter.add(Shape::line(pts, Stroke::new(0.8, pal.ring_edge)));
    }
    let mid = (RING_IN + RING_OUT) * 0.5;
    for (d, label) in COMPASS {
        let p = to_screen(b.project([mid * d[0] as f64, mid * d[1] as f64, RING_Z]));
        let hot = over == Some(Over::Ring(Some(d)));
        let color = if hot {
            accent
        } else if label == "N" {
            crate::ui::icons::RED.gamma_multiply(if active { 1.0 } else { 0.8 })
        } else {
            pal.letter
        };
        painter.text(
            p,
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(font),
            color,
        );
    }
}

/// The face-on triangles and roll arrows.
fn paint_controls(
    painter: &egui::Painter,
    pal: &Palette,
    accent: Color32,
    over: Option<Over>,
    to_screen: impl Fn(Vec2) -> Pos2,
) {
    for side in Side::ALL {
        let d = side.screen();
        let perp = Vec2::new(-d.y, d.x);
        let color = if over == Some(Over::Turn(side)) {
            accent
        } else {
            pal.control
        };
        let pts = vec![
            to_screen(d * (TRI_AT + 0.2)),
            to_screen(d * (TRI_AT - 0.1) + perp * 0.24),
            to_screen(d * (TRI_AT - 0.1) - perp * 0.24),
        ];
        painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
    }
    for cw in [true, false] {
        let color = if over == Some(Over::Roll(cw)) {
            accent
        } else {
            pal.control
        };
        let (a, z) = roll_span(cw);
        let at = |deg: f32| {
            let t = deg.to_radians();
            Vec2::new(t.cos(), -t.sin()) * ROLL_R
        };
        let steps = 10;
        let arc: Vec<Pos2> = (0..=steps)
            .map(|k| to_screen(at(a + (z - a) * k as f32 / steps as f32)))
            .collect();
        painter.add(Shape::line(arc, Stroke::new(1.6, color)));
        // Arrow head at the arc's end, along the arc.
        let tip = at(z);
        let back = at(z - (z - a).signum() * 9.0);
        let dir = (tip - back).normalized();
        let perp = Vec2::new(-dir.y, dir.x);
        painter.add(Shape::convex_polygon(
            vec![
                to_screen(tip + dir * 0.16),
                to_screen(tip - dir * 0.08 + perp * 0.15),
                to_screen(tip - dir * 0.08 - perp * 0.15),
            ],
            color,
            Stroke::NONE,
        ));
    }
}

/// The face's label, laid on the face plane in the cube's perspective.
fn face_label(
    ui: &egui::Ui,
    painter: &egui::Painter,
    face: &Face,
    b: &Basis,
    lay: Layout,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(
        face.label.to_string(),
        egui::FontId::proportional(13.0),
        color,
    );
    let size = galley.size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    // Face units per text point: fit 1.5 wide and 0.7 high.
    let k = (1.5 / size.x).min(0.7 / size.y) as f64;
    let tex = ui.ctx().fonts(|fo| fo.font_image_size());
    let uv_scale = Vec2::new(1.0 / tex[0].max(1) as f32, 1.0 / tex[1].max(1) as f32);
    let mut mesh = Mesh::with_texture(egui::TextureId::default());
    for row in &galley.rows {
        let base = mesh.vertices.len() as u32;
        for v in &row.visuals.mesh.vertices {
            let g = row.pos + v.pos.to_vec2();
            let u = (g.x - size.x * 0.5) as f64 * k;
            let w = -(g.y - size.y * 0.5) as f64 * k;
            let p = lay.at(b.project(face.at(u, w)));
            mesh.vertices.push(egui::epaint::Vertex {
                pos: p,
                uv: Pos2::new(v.uv.x * uv_scale.x, v.uv.y * uv_scale.y),
                color,
            });
        }
        mesh.indices
            .extend(row.visuals.mesh.indices.iter().map(|i| base + i));
    }
    painter.add(Shape::mesh(mesh));
}

/// The Home button: a small house.
fn paint_home(painter: &egui::Painter, r: Rect, hovered: bool, dark: bool) {
    let accent = crate::theme::of_painter(painter).accent;
    let fg = if hovered {
        accent
    } else if dark {
        Color32::from_gray(200)
    } else {
        Color32::from_gray(80)
    };
    if hovered {
        let bg = if dark {
            Color32::from_gray(60)
        } else {
            Color32::from_gray(225)
        };
        painter.rect_filled(r, 3.0, bg);
    }
    let c = r.center();
    let s = r.width() * 0.32;
    let stroke = Stroke::new(1.4, fg);
    // Roof.
    painter.add(Shape::line(
        vec![
            c + Vec2::new(-s * 1.15, -s * 0.05),
            c + Vec2::new(0.0, -s * 1.1),
            c + Vec2::new(s * 1.15, -s * 0.05),
        ],
        stroke,
    ));
    // Walls with a door.
    painter.add(Shape::line(
        vec![
            c + Vec2::new(-s * 0.8, -s * 0.3),
            c + Vec2::new(-s * 0.8, s),
            c + Vec2::new(-s * 0.22, s),
            c + Vec2::new(-s * 0.22, s * 0.35),
            c + Vec2::new(s * 0.22, s * 0.35),
            c + Vec2::new(s * 0.22, s),
            c + Vec2::new(s * 0.8, s),
            c + Vec2::new(s * 0.8, -s * 0.3),
        ],
        stroke,
    ));
}

/// The options button: a small down-pointing triangle.
fn paint_chevron(painter: &egui::Painter, r: Rect, hovered: bool, dark: bool) {
    let accent = crate::theme::of_painter(painter).accent;
    let fg = if hovered {
        accent
    } else if dark {
        Color32::from_gray(190)
    } else {
        Color32::from_gray(90)
    };
    if hovered {
        let bg = if dark {
            Color32::from_gray(60)
        } else {
            Color32::from_gray(225)
        };
        painter.rect_filled(r, 3.0, bg);
    }
    let c = r.center();
    painter.add(Shape::convex_polygon(
        vec![
            c + Vec2::new(-4.0, -2.0),
            c + Vec2::new(4.0, -2.0),
            c + Vec2::new(0.0, 3.0),
        ],
        fg,
        Stroke::NONE,
    ));
}

/// Orbit the camera by a screen drag `(dx, dy)` about `pivot` instead of
/// the target: the pivot keeps its place on screen (Revit orbit).
pub(crate) fn orbit_about(cam: &mut OrbitCamera, pivot: Point3, dx: f64, dy: f64) {
    turn_about(cam, pivot, |c| c.orbit(dx, dy));
}

/// Turn `cam` by `turn`, keeping `pivot` where it is on screen.
fn turn_about(cam: &mut OrbitCamera, pivot: Point3, turn: impl FnOnce(&mut OrbitCamera)) {
    let before = Basis::new(cam.yaw, cam.pitch, cam.roll);
    let o = cam.target - pivot;
    let o = [o.x, o.y, o.z];
    let (os, ou, oe) = (dot(o, before.right), dot(o, before.up), dot(o, before.eye));
    turn(cam);
    let after = Basis::new(cam.yaw, cam.pitch, cam.roll);
    let v = |k: usize| after.right[k] * os + after.up[k] * ou + after.eye[k] * oe;
    cam.target = pivot + Vec3::new(v(0), v(1), v(2));
}

/// The Revit orbit centre: the selection's centre, else the point under
/// the cursor, else the camera target.
fn orbit_pivot(app: &FerroApp) -> Point3 {
    if let Some(bb) = selection_box(app) {
        return bb.center();
    }
    app.last_snap.map(|s| s.point).unwrap_or(app.camera.target)
}

/// Camera navigation by mouse drags on the viewport, per `OrbitStyle`:
/// SketchUp = middle / right drag orbits about the target, with Shift
/// pans; Revit = middle / right drag pans, with Shift orbits about the
/// selection or the point under the cursor. Alt + left drag orbits in both.
/// With *Lock to Selection* both orbit about the selection.
/// `resp` is the viewport's response, `rect` its rect.
pub(crate) fn navigate(app: &mut FerroApp, ctx: &egui::Context, resp: &Response, rect: Rect) {
    let locked = locked_to_selection(ctx) && !app.interaction.selection().is_empty();
    let revit = app.settings.orbit_style == OrbitStyle::Revit;
    let pivot_id = Id::unique("ferro_orbit_pivot");
    let shift = ctx.input(|i| i.modifiers.shift);
    let alt_left = resp.dragged_by(PointerButton::Primary) && ctx.input(|i| i.modifiers.alt);
    let mut orbit = alt_left;
    let mut pan = false;
    for b in [PointerButton::Middle, PointerButton::Secondary] {
        if resp.dragged_by(b) {
            if shift != revit {
                pan = true;
            } else {
                orbit = true;
            }
        }
    }
    if !(orbit || pan) {
        return;
    }
    cancel_animation(ctx);
    let d = resp.drag_delta();
    let (dx, dy) = (d.x as f64, d.y as f64);
    if pan {
        app.camera.pan(dx, dy, rect.height() as f64);
    } else if revit || locked {
        let pivot = match ctx.data(|m| m.get_temp::<[f64; 3]>(pivot_id)) {
            Some(p) if !resp.drag_started() => Point3::new(p[0], p[1], p[2]),
            _ => {
                let p = orbit_pivot(app);
                ctx.data_mut(|m| m.insert_temp(pivot_id, [p.x, p.y, p.z]));
                p
            }
        };
        orbit_about(&mut app.camera, pivot, dx, dy);
    } else {
        app.camera.orbit(dx, dy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::FrameCamera;
    use ferro_snap::Projector;

    fn deg(d: f64) -> f64 {
        d.to_radians()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    fn view(yaw: f64, pitch: f64) -> Basis {
        Basis::new(deg(yaw), deg(pitch), 0.0)
    }

    /// Views the tests sweep: faces, the ADR's 0° / 30° / 45° orbits at
    /// several yaws, corners, below, rolled.
    fn views() -> Vec<Basis> {
        let mut v = Vec::new();
        for yaw in [-90.0, -60.0, -45.0, 0.0, 30.0, 135.0, 200.0] {
            for pitch in [0.0, 30.0, 45.0, -30.0, TOP_PITCH_DEG] {
                v.push(view(yaw, pitch));
            }
        }
        v.push(view(-45.0, 35.264));
        v.push(Basis::new(deg(-90.0), 0.0, FRAC_PI_2));
        v.push(Basis::new(deg(-60.0), deg(30.0), 0.4));
        v
    }

    #[test]
    fn vertical_edges_converge_in_a_30_degree_pitch_view() {
        // Looking down at 30°, the bottom of the cube is farther from the
        // eye than the top: its vertical edges close in downwards.
        for yaw in [-90.0, -60.0, -45.0] {
            let b = view(yaw, 30.0);
            let width = |z: f64| {
                let xs: Vec<f32> = [[1.0, 1.0], [1.0, -1.0], [-1.0, 1.0], [-1.0, -1.0]]
                    .iter()
                    .map(|[x, y]| b.project([*x, *y, z]).x)
                    .collect();
                xs.iter().cloned().fold(f32::MIN, f32::max)
                    - xs.iter().cloned().fold(f32::MAX, f32::min)
            };
            let (top, bottom) = (width(1.0), width(-1.0));
            assert!(bottom < top * 0.97, "yaw {yaw}: top {top} bottom {bottom}");
            // The same edge is not parallel on screen: its direction changes
            // from one vertical edge to the opposite one.
            let dir = |x: f64, y: f64| {
                let d = b.project([x, y, 1.0]) - b.project([x, y, -1.0]);
                d.x / d.y
            };
            assert!((dir(1.0, -1.0) - dir(-1.0, -1.0)).abs() > 0.02, "yaw {yaw}");
        }
    }

    #[test]
    fn every_sampled_point_of_each_of_26_regions_hits_that_region() {
        for b in views() {
            let mut seen = std::collections::HashSet::new();
            for (fi, face) in FACES.iter().enumerate() {
                if b.facing(f(face.n)) <= MIN_FACING + 0.05 {
                    continue;
                }
                for su in -1i8..=1 {
                    for sv in -1i8..=1 {
                        let want = face.region(su, sv);
                        let (u0, u1) = cell_range(su);
                        let (v0, v1) = cell_range(sv);
                        for i in 1..=4 {
                            for j in 1..=4 {
                                let u = u0 + (u1 - u0) * i as f64 / 5.0;
                                let v = v0 + (v1 - v0) * j as f64 / 5.0;
                                let s = b.project(face.at(u, v));
                                assert_eq!(
                                    hit_face(&b, s),
                                    Some((fi, want)),
                                    "{b:?} {} ({u}, {v})",
                                    face.label
                                );
                            }
                        }
                        seen.insert(want);
                    }
                }
            }
            assert!(seen.len() >= 9, "{b:?}: {}", seen.len());
        }
        // Over all views, all 26 regions were sampled.
        let mut all = std::collections::HashSet::new();
        for b in views() {
            for face in FACES.iter().filter(|fc| b.facing(f(fc.n)) > MIN_FACING) {
                for su in -1i8..=1 {
                    for sv in -1i8..=1 {
                        all.insert(face.region(su, sv));
                    }
                }
            }
        }
        assert_eq!(all.len(), 26);
    }

    #[test]
    fn back_faces_never_hit() {
        for b in views() {
            // A screen grid over the whole cube.
            for i in -30..=30 {
                for j in -30..=30 {
                    let s = Vec2::new(i as f32 * 0.08, j as f32 * 0.08);
                    if let Some((fi, d)) = hit_face(&b, s) {
                        let n = f(FACES[fi].n);
                        assert!(b.facing(n) > MIN_FACING, "{b:?} {s:?}");
                        // The region lies on the face hit.
                        assert!(dot(f(d), n) > 0.5);
                    }
                }
            }
            // Points on back faces project inside the cube's outline, but
            // they pick a front face.
            for face in FACES.iter().filter(|fc| b.facing(f(fc.n)) < 0.0) {
                let s = b.project(face.at(0.0, 0.0));
                if let Some((fi, _)) = hit_face(&b, s) {
                    assert!(b.facing(f(FACES[fi].n)) > 0.0);
                }
            }
        }
    }

    #[test]
    fn front_view_shows_front_face_in_the_middle() {
        let b = view(-90.0, 0.0);
        assert_eq!(hit_test(&b, Vec2::ZERO), Some([0, -1, 0]));
        let front = &FACES[2];
        let at = |u: f64, v: f64| b.project(front.at(u, v));
        assert_eq!(hit_test(&b, at(0.9, 0.0)), Some([1, -1, 0]));
        assert_eq!(hit_test(&b, at(0.9, 0.9)), Some([1, -1, 1]));
        assert_eq!(hit_test(&b, at(-0.9, -0.9)), Some([-1, -1, -1]));
        assert_eq!(hit_test(&b, at(0.0, 0.95)), Some([0, -1, 1]));
        // Edge band: just inside the face cell vs just inside the edge cell.
        assert_eq!(hit_test(&b, at(EDGE_BAND - 1e-3, 0.0)), Some([0, -1, 0]));
        assert_eq!(hit_test(&b, at(EDGE_BAND + 1e-3, 0.0)), Some([1, -1, 0]));
        // Outside the cube; the near face looks bigger than the half-edge.
        assert_eq!(hit_test(&b, at(1.02, 0.0)), None);
        assert!(at(1.0, 0.0).x > 1.1);
        // Only the front face is seen from straight ahead.
        assert!(b.facing([0.0, 0.0, 1.0]) < 0.0 && b.facing([1.0, 0.0, 0.0]) < 0.0);
    }

    #[test]
    fn top_view_has_north_up() {
        let b = view(-90.0, TOP_PITCH_DEG);
        assert_eq!(hit_test(&b, Vec2::ZERO), Some([0, 0, 1]));
        let top = &FACES[0];
        // Screen up (negative y) is north = back.
        let n = b.project(top.at(0.0, 0.9));
        assert!(n.y < 0.0);
        assert_eq!(hit_test(&b, n), Some([0, 1, 1]));
        assert_eq!(hit_test(&b, b.project(top.at(0.9, 0.0))), Some([1, 0, 1]));
    }

    #[test]
    fn every_dir_is_reachable_and_hits_itself_when_viewed_from_it() {
        for d in all_dirs() {
            let (yaw, pitch) = target_view(d, deg(-60.0));
            let b = Basis::new(yaw, pitch, 0.0);
            // Looking from d, the cube centre is d itself.
            assert_eq!(hit_test(&b, Vec2::ZERO), Some(d), "{d:?}");
        }
        assert_eq!(all_dirs().len(), 26);
        let names: std::collections::HashSet<String> =
            all_dirs().into_iter().map(dir_name).collect();
        assert_eq!(names.len(), 26);
    }

    #[test]
    fn target_views_match_the_ribbon() {
        let cur = deg(-60.0);
        let (y, p) = target_view([0, -1, 0], cur);
        assert!(close(y, deg(-90.0)) && close(p, 0.0));
        let (y, p) = target_view([1, 0, 0], cur);
        assert!(close(y, 0.0) && close(p, 0.0));
        let (y, p) = target_view([0, 1, 0], cur);
        assert!(close(y, deg(90.0)) && close(p, 0.0));
        let (y, p) = target_view([-1, 0, 0], cur);
        assert!(close(y, deg(180.0)) && close(p, 0.0));
        let (y, p) = target_view([0, 0, 1], cur);
        assert!(close(y, deg(-90.0)) && close(p, deg(TOP_PITCH_DEG)));
        let (_, p) = target_view([0, 0, -1], cur);
        assert!(close(p, -deg(TOP_PITCH_DEG)));
        // Top keeps the nearest quarter turn: from the back stays north-down.
        let (y, _) = target_view([0, 0, 1], deg(100.0));
        assert!(close(y, deg(90.0)));
        // Corner: the classic isometric.
        let (y, p) = target_view([1, -1, 1], cur);
        assert!(close(y, deg(-45.0)));
        assert!((p - 1f64.atan2(2f64.sqrt())).abs() < 1e-12);
        // Edge.
        let (y, p) = target_view([0, -1, 1], cur);
        assert!(close(y, deg(-90.0)) && close(p, deg(45.0)));
    }

    #[test]
    fn basis_matches_the_camera_projection() {
        // A cube point to the right on screen in the cube is to the right
        // in the rendered view too, rolled or not.
        for roll in [0.0, 0.5, FRAC_PI_2] {
            let cam = OrbitCamera {
                yaw: deg(-60.0),
                pitch: deg(30.0),
                roll,
                ..Default::default()
            };
            let fc = FrameCamera::new(&cam, cam.target, [0.0, 0.0, 800.0, 800.0]);
            let b = Basis::of(&cam, 0.0);
            for p in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
                let s = b.project(p);
                let w = cam.target + Vec3::new(p[0], p[1], p[2]) * 100.0;
                let c = fc.project(cam.target).unwrap_or([0.0; 2]);
                let q = fc.project(w).unwrap_or([0.0; 2]);
                let (sx, sy) = (q[0] - c[0], q[1] - c[1]);
                let (len_s, len_q) = (s.length(), sx.hypot(sy));
                let cos = (s.x * sx + s.y * sy) / (len_s * len_q).max(1e-6);
                assert!(cos > 0.95, "{roll} {p:?} {s:?} {sx} {sy}");
            }
        }
    }

    #[test]
    fn triangles_and_roll_arrows_only_face_on() {
        let front = view(-90.0, 0.0);
        assert_eq!(front.face_on(), Some([0, -1, 0]));
        assert_eq!(
            control_hit(&front, Vec2::new(TRI_AT, 0.0)),
            Some(Over::Turn(Side::Right))
        );
        assert_eq!(
            control_hit(&front, Vec2::new(0.0, -TRI_AT)),
            Some(Over::Turn(Side::Up))
        );
        let m = 27f32.to_radians();
        assert_eq!(
            control_hit(&front, Vec2::new(m.cos(), -m.sin()) * ROLL_R),
            Some(Over::Roll(true))
        );
        let m = 63f32.to_radians();
        assert_eq!(
            control_hit(&front, Vec2::new(m.cos(), -m.sin()) * ROLL_R),
            Some(Over::Roll(false))
        );
        // Top views (89.9°) count as face-on.
        assert_eq!(view(-90.0, TOP_PITCH_DEG).face_on(), Some([0, 0, 1]));
        // Not face-on: nothing, whatever the point.
        for b in [
            view(-60.0, 30.0),
            view(-90.0, 30.0),
            view(-90.0, 45.0),
            view(-45.0, 0.0),
        ] {
            assert_eq!(b.face_on(), None);
            for side in Side::ALL {
                assert_eq!(control_hit(&b, side.screen() * TRI_AT), None);
            }
        }
        // Face-on, the triangles miss the cube and win over the ring.
        for side in Side::ALL {
            assert_eq!(hit_test(&front, side.screen() * TRI_AT), None);
            assert!(matches!(
                over_at(&front, side.screen() * TRI_AT, true),
                Some(Over::Turn(_))
            ));
        }
    }

    #[test]
    fn triangles_turn_to_the_adjacent_face() {
        let front = view(-90.0, 0.0);
        assert_eq!(adjacent(&front, Side::Right), ([1, 0, 0], [0, 0, 1]));
        assert_eq!(adjacent(&front, Side::Left), ([-1, 0, 0], [0, 0, 1]));
        // Up from Front is Top, north up.
        assert_eq!(adjacent(&front, Side::Up), ([0, 0, 1], [0, 1, 0]));
        assert_eq!(adjacent(&front, Side::Down), ([0, 0, -1], [0, -1, 0]));
        // Down from Top (north up) is Front, upright.
        let top = view(-90.0, TOP_PITCH_DEG);
        assert_eq!(adjacent(&top, Side::Down), ([0, -1, 0], [0, 0, 1]));
        // The camera lands there.
        let mut cam = OrbitCamera::default();
        let (e, u) = adjacent(&front, Side::Up);
        cam.look_along(to_model(f(e), 0.0), to_model(f(u), 0.0));
        let b = Basis::of(&cam, 0.0);
        assert_eq!(hit_test(&b, Vec2::ZERO), Some([0, 0, 1]));
        assert!(b.up[1] > 0.99);
    }

    #[test]
    fn roll_arrows_roll_plus_and_minus_90_degrees() {
        for (yaw, pitch) in [(-90.0, 0.0), (0.0, 0.0), (-90.0, TOP_PITCH_DEG)] {
            let b = view(yaw, pitch);
            for cw in [true, false] {
                let (e, u) = rolled(&b, cw);
                let mut cam = OrbitCamera::default();
                cam.set_view(yaw, pitch);
                cam.look_along(to_model(f(e), 0.0), to_model(f(u), 0.0));
                let (r1, u1, e1) = cam.axes();
                // Same view direction, screen up turned a quarter: the old
                // right is the new up (counter-clockwise) or down.
                assert!(dot(v3(e1), b.eye) > 0.9999, "{yaw} {pitch} {cw}");
                let want = if cw { -1.0 } else { 1.0 };
                assert!(
                    (dot(v3(u1), b.right) - want).abs() < 1e-3,
                    "{yaw} {pitch} {cw} {u1:?}"
                );
                assert!(dot(v3(r1), b.up).abs() > 0.999);
                // Four turns come back upright.
                let mut c = cam.clone();
                for _ in 0..3 {
                    let bb = Basis::of(&c, 0.0);
                    let (e, u) = rolled(&bb, cw);
                    c.look_along(to_model(f(e), 0.0), to_model(f(u), 0.0));
                }
                let (_, u4, _) = c.axes();
                assert!(dot(v3(u4), b.up) > 0.999, "{yaw} {pitch} {cw}");
            }
        }
    }

    #[test]
    fn orient_to_a_plane_looks_square_at_it() {
        // A 30° roof face and a vertical face 5 km from the origin.
        let slope = Vec3::new(0.0, -(30f64.to_radians().sin()), 30f64.to_radians().cos());
        for (p, n) in [
            (Point3::new(1000.0, -500.0, 3000.0), slope),
            (Point3::new(5_000_000.0, 2000.0, 1500.0), Vec3::X),
            (Point3::new(5_000_000.0, 2000.0, 1500.0), -Vec3::Y),
        ] {
            // A camera on the other side picks the plane's other side.
            for side in [1.0, -1.0] {
                let mut start = OrbitCamera::default();
                start.look_along(n * side + Vec3::new(0.3, 0.2, 0.1), Vec3::Z);
                start.target = p + Vec3::new(700.0, -300.0, 200.0);
                let c = facing_plane(&start, p, n, Vec3::Z);
                let rect = [0.0, 0.0, 800.0, 600.0];
                let fc = FrameCamera::new(&c, p, rect);
                let ray = fc.ray([400.0, 300.0]);
                assert!(
                    (ray.dir.as_vec().dot(n) + side).abs() < 1e-6,
                    "{p:?} {n:?} {side}"
                );
                let s = fc.project(p).expect("in view");
                assert!((s[0] - 400.0).abs() < 0.01 && (s[1] - 300.0).abs() < 0.01);
                // Square on: two points of the plane at the same depth.
                let (r, u, _) = c.axes();
                let a = fc.project(p + r * 1000.0).expect("a");
                let b = fc.project(p - r * 1000.0).expect("b");
                assert!(((a[0] - 400.0) + (b[0] - 400.0)).abs() < 0.05);
                // Upright: model Z, projected, points up the screen.
                assert!(u.z >= 0.0, "{u:?}");
                assert!(c.distance == start.distance);
            }
        }
    }

    #[test]
    fn a_redefined_front_turns_the_cube() {
        // Front set while looking from yaw 0 (from the east): the cube's
        // FRONT is now east, so a FRONT click keeps yaw 0.
        let fr = angle_diff(0.0 + FRAC_PI_2, 0.0);
        let (yaw, _) = target_view([0, -1, 0], 0.0 - fr);
        assert!(angle_diff(yaw + fr, 0.0).abs() < 1e-12);
        // And the cube of that camera shows FRONT in the middle.
        let cam = OrbitCamera {
            yaw: 0.0,
            pitch: 0.0,
            ..Default::default()
        };
        assert_eq!(hit_test(&Basis::of(&cam, fr), Vec2::ZERO), Some([0, -1, 0]));
        let m = to_model([0.0, -1.0, 0.0], fr);
        assert!((m.x - 1.0).abs() < 1e-12 && m.y.abs() < 1e-12);
    }

    #[test]
    fn yaw_and_roll_animate_the_short_way() {
        let a = Pose {
            yaw: deg(170.0),
            pitch: 0.0,
            roll: deg(170.0),
            target: [0.0; 3],
            distance: 1000.0,
        };
        let b = Pose {
            yaw: deg(-170.0),
            roll: deg(-170.0),
            distance: 4000.0,
            ..a
        };
        let m = Pose::lerp(&a, &b, 0.5);
        assert!((angle_diff(m.yaw, deg(180.0))).abs() < 1e-9);
        assert!((angle_diff(m.roll, deg(180.0))).abs() < 1e-9);
        assert!((m.distance - 2000.0).abs() < 1e-6);
        assert_eq!(Pose::lerp(&a, &b, 0.0), a);
        let end = Pose::lerp(&a, &b, 1.0);
        assert!(angle_diff(end.yaw, b.yaw).abs() < 1e-9);
        assert!(close(ease(0.0), 0.0) && close(ease(1.0), 1.0) && close(ease(2.0), 1.0));
    }

    #[test]
    fn orbit_about_keeps_the_pivot_on_screen() {
        let mut cam = OrbitCamera::default();
        let pivot = Point3::new(6000.0, -3000.0, 1500.0);
        let rect = [0.0, 0.0, 1000.0, 700.0];
        let origin = Point3::new(0.0, 0.0, 0.0);
        let before = FrameCamera::new(&cam, origin, rect)
            .project(pivot)
            .unwrap_or([0.0; 2]);
        orbit_about(&mut cam, pivot, 40.0, -25.0);
        let after = FrameCamera::new(&cam, origin, rect)
            .project(pivot)
            .unwrap_or([f32::MAX; 2]);
        assert!(
            (before[0] - after[0]).abs() < 0.05 && (before[1] - after[1]).abs() < 0.05,
            "{before:?} {after:?}"
        );
        // The eye stays at the same distance from the pivot.
        let d0 = OrbitCamera::default().eye().distance_to(pivot);
        assert!((cam.eye().distance_to(pivot) - d0).abs() < 1e-6);
    }

    #[test]
    fn ring_hits_letters_and_misses_the_middle() {
        let b = view(-90.0, TOP_PITCH_DEG);
        let mid = (RING_IN + RING_OUT) * 0.5;
        let north = b.project([0.0, mid, RING_Z]);
        assert_eq!(ring_hit(&b, north), Some(Over::Ring(Some([0, 1, 0]))));
        let ne = b.project([mid * 0.707, mid * 0.707, RING_Z]);
        assert_eq!(ring_hit(&b, ne), Some(Over::Ring(None)));
        assert_eq!(ring_hit(&b, b.project([0.0, 0.0, RING_Z])), None);
        // In the 30° view the ring is drawn and hit with the same
        // perspective: the south letter, nearest the eye.
        let b = view(-90.0, 30.0);
        let south = b.project([0.0, -mid, RING_Z]);
        assert_eq!(over_at(&b, south, true), Some(Over::Ring(Some([0, -1, 0]))));
        assert_eq!(over_at(&b, south, false), None);
        // Eye at the ring's height: a line, not a target.
        let b = view(-90.0, (RING_Z / EYE).asin().to_degrees());
        assert_eq!(ring_hit(&b, b.project([0.0, -mid, RING_Z])), None);
    }

    /// Click the FRONT face in a headless UI: the camera turns to the
    /// Front view, animated. Ignored by default like `ui_smoke` (it starts
    /// Ferro Link and sets `FERRO_HOME`); run it with
    /// `cargo test -p ferro-app view_cube_click -- --ignored`.
    #[test]
    #[ignore]
    fn view_cube_click_animates_to_front() {
        use eframe::App as _;
        let home = std::env::temp_dir().join(format!("ferro-cube-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        app.new_document();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut step = |app: &mut FerroApp, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
        };
        step(&mut app, vec![]);
        step(&mut app, vec![]);
        let vr = app.viewport_rect.unwrap_or(Rect::NOTHING);
        app.camera.set_view(-60.0, 30.0);
        let b = Basis::of(&app.camera, 0.0);
        let lay = Layout::new(vr, &app.settings.view_cube);
        let p = lay.at(b.project([0.0, -1.0, 0.0]));
        let button = |pressed| egui::Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        step(&mut app, vec![egui::Event::PointerMoved(p)]);
        step(&mut app, vec![button(true)]);
        step(&mut app, vec![button(false)]);
        for _ in 0..10 {
            step(&mut app, vec![]);
        }
        assert!(close(app.camera.yaw, deg(-90.0)), "{}", app.camera.yaw);
        assert!(close(app.camera.pitch, 0.0), "{}", app.camera.pitch);
    }

    #[test]
    fn layout_follows_size_and_corner() {
        let vr = Rect::from_min_size(Pos2::new(100.0, 50.0), Vec2::new(1000.0, 700.0));
        let mut s = ViewCubeSettings::default();
        // Normal, top right: today's place and size.
        let n = Layout::new(vr, &s);
        assert_eq!(n.half, HALF);
        assert!((n.center.x - (vr.right() - MARGIN - REACH * HALF)).abs() < 1e-4);
        assert!((n.center.y - (vr.top() + MARGIN + REACH * HALF)).abs() < 1e-4);
        for size in crate::app_settings::ViewCubeSize::ALL {
            s.size = size;
            for position in ViewCubePosition::ALL {
                s.position = position;
                let l = Layout::new(vr, &s);
                let b = cube_box(vr, &s);
                assert!((l.half - HALF * size.scale()).abs() < 1e-4);
                // The whole box sits MARGIN inside its own corner.
                assert!(
                    vr.shrink(MARGIN - 1e-3).contains_rect(b),
                    "{size:?} {position:?}"
                );
                let (right, bottom) = match position {
                    ViewCubePosition::TopRight => (true, false),
                    ViewCubePosition::TopLeft => (false, false),
                    ViewCubePosition::BottomRight => (true, true),
                    ViewCubePosition::BottomLeft => (false, true),
                };
                let gap_x = if right {
                    vr.right() - b.right()
                } else {
                    b.left() - vr.left()
                };
                let gap_y = if bottom {
                    vr.bottom() - b.bottom()
                } else {
                    b.top() - vr.top()
                };
                assert!((gap_x - MARGIN).abs() < 1e-3 && (gap_y - MARGIN).abs() < 1e-3);
                assert!(b.contains_rect(l.switch_rect()));
            }
        }
        s.position = ViewCubePosition::TopRight;
        s.size = crate::app_settings::ViewCubeSize::Large;
        assert!(cube_box(vr, &s).width() > cube_box(vr, &ViewCubeSettings::default()).width());
    }

    #[test]
    fn idle_opacity_is_clamped_on_read() {
        let mut s = ViewCubeSettings::default();
        assert!((cube_opacity(false, &s) - 0.72).abs() < 1e-6);
        assert_eq!(cube_opacity(true, &s), 1.0);
        for (v, want) in [(-0.5, 0.0), (0.3, 0.3), (7.0, 1.0), (f32::NAN, 1.0)] {
            s.idle_opacity = v;
            assert!((cube_opacity(false, &s) - want).abs() < 1e-6, "{v}");
        }
    }

    #[test]
    fn closest_dir_snaps_to_the_nearest_face_edge_or_corner() {
        assert_eq!(closest_dir(&view(-90.0, 5.0)), [0, -1, 0]);
        assert_eq!(closest_dir(&view(-45.0, 3.0)), [1, -1, 0]);
        assert_eq!(closest_dir(&view(-45.0, 33.0)), [1, -1, 1]);
        assert_eq!(closest_dir(&view(10.0, 80.0)), [0, 0, 1]);
        // Rolled views snap by direction alone.
        assert_eq!(closest_dir(&Basis::new(deg(-90.0), 0.0, 1.0)), [0, -1, 0]);
    }

    #[test]
    fn dir_names() {
        assert_eq!(dir_name([0, 0, 1]), "Top");
        assert_eq!(dir_name([1, -1, 0]), "Front Right");
        assert_eq!(dir_name([-1, -1, 1]), "Top Front Left");
    }
}

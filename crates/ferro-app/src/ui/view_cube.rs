//! The View Cube (glossary, ADR 0010 §6), top right of the viewport, and
//! its orbit settings (`app.settings.orbit_style`, saved with
//! `app.settings.save()`).
//!
//! The cube is drawn with the camera's orientation (Ferro is Z up; FRONT
//! faces −Y, RIGHT faces +X, TOP faces +Z) above a compass ring (N = +Y).
//! Its 6 faces, 12 edges and 8 corners are clickable: each turns the
//! camera, animated, to look from that direction. Dragging the cube
//! orbits, dragging the ring turns about the vertical. The house button
//! goes to the Home view; the small menu holds the `OrbitStyle`,
//! Perspective / Parallel and *Set current view as Home*.
//!
//! [`navigate`] maps mouse drags to camera moves per `OrbitStyle`; the
//! viewport calls it.

use crate::app::FerroApp;
use crate::app_settings::{HomeView, OrbitStyle};
use crate::camera::OrbitCamera;
use crate::scene;
use eframe::egui::{
    self, Color32, Id, Mesh, PointerButton, Pos2, Rect, Response, Sense, Shape, Stroke, Vec2,
};
use ferro_core::{Point3, Vec3};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Half the cube's edge on screen, points.
const HALF: f32 = 22.0;
/// Inner and outer radius of the compass ring, in half-edges.
const RING_IN: f64 = 1.5;
const RING_OUT: f64 = 1.85;
/// The ring lies in the plane of the cube's bottom face.
const RING_Z: f64 = -1.0;
/// Face coordinates beyond this (of 1) are edge or corner cells.
const EDGE_BAND: f64 = 0.6;
/// Faces seen more edge-on than this (cosine) are neither drawn nor hit.
const MIN_FACING: f64 = 0.02;
/// Camera animation length, seconds.
const ANIM_SECS: f64 = 0.3;
/// Pitch of the Top / Bottom views, degrees (as the ribbon's Top view).
const TOP_PITCH_DEG: f64 = 89.9;
/// Default Home view orientation, degrees (as the ribbon's Iso view).
const HOME_YAW_DEG: f64 = -60.0;
const HOME_PITCH_DEG: f64 = 30.0;
/// Gap between the cube's box and the viewport edge, points.
const MARGIN: f32 = 10.0;

/// A cube direction: each component −1, 0 or 1, not all 0. A face has one
/// non-zero component, an edge two, a corner three.
pub(crate) type CubeDir = [i8; 3];

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn f(d: CubeDir) -> V3 {
    [d[0] as f64, d[1] as f64, d[2] as f64]
}

/// Camera axes for a yaw / pitch: `right`, screen `up`, and `eye` (from
/// the target towards the eye). Matches [`OrbitCamera::view_proj`],
/// including straight down / up views.
#[derive(Debug, Clone, Copy)]
struct Basis {
    right: V3,
    up: V3,
    eye: V3,
}

impl Basis {
    fn new(yaw: f64, pitch: f64) -> Basis {
        let (cp, sp) = (pitch.cos(), pitch.sin());
        let eye = [cp * yaw.cos(), cp * yaw.sin(), sp];
        // (−eye) × Z, normalised: independent of pitch, so it also holds
        // looking straight down.
        let right = [-yaw.sin(), yaw.cos(), 0.0];
        let up = cross(eye, right);
        Basis { right, up, eye }
    }

    /// Screen offset of a cube-space point, in half-edges (y down).
    fn project(&self, p: V3) -> Vec2 {
        Vec2::new(dot(p, self.right) as f32, -dot(p, self.up) as f32)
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
        let (n, a, b) = (f(self.n), f(self.a), f(self.b));
        [
            n[0] + a[0] * u + b[0] * v,
            n[1] + a[1] * u + b[1] * v,
            n[2] + a[2] * u + b[2] * v,
        ]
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

/// The face, edge or corner of the cube under a screen offset `local`
/// from the cube's centre, in half-edges (y down), for a camera at `yaw`,
/// `pitch` (radians). `None` when the offset misses the cube.
pub(crate) fn hit_test(yaw: f64, pitch: f64, local: Vec2) -> Option<CubeDir> {
    let b = Basis::new(yaw, pitch);
    let mut best: Option<(f64, CubeDir)> = None;
    for face in &FACES {
        let facing = dot(f(face.n), b.eye);
        if facing <= MIN_FACING {
            continue;
        }
        let c = b.project(f(face.n));
        let ax = b.project(f(face.a));
        let bx = b.project(f(face.b));
        let det = (ax.x * bx.y - ax.y * bx.x) as f64;
        if det.abs() < 1e-6 {
            continue;
        }
        let q = local - c;
        let u = (q.x * bx.y - q.y * bx.x) as f64 / det;
        let v = (ax.x * q.y - ax.y * q.x) as f64 / det;
        if u.abs() > 1.0 + 1e-6 || v.abs() > 1.0 + 1e-6 {
            continue;
        }
        let (su, sv) = (cell(u), cell(v));
        let mut d = [0i8; 3];
        for (k, dk) in d.iter_mut().enumerate() {
            *dk = face.n[k] + su * face.a[k] + sv * face.b[k];
        }
        if best.is_none_or(|(bf, _)| facing > bf) {
            best = Some((facing, d));
        }
    }
    best.map(|(_, d)| d)
}

/// The camera yaw and pitch (radians) looking from cube direction `dir`
/// towards the centre. Top and Bottom keep the current yaw rounded to a
/// quarter turn, so the plan does not spin.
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

/// Human name of a cube direction, for tooltips ("Top", "Front Right",
/// "Top Front Left").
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
            target: [cam.target.x, cam.target.y, cam.target.z],
            distance: cam.distance,
        }
    }

    /// Put `cam` in this pose (projection unchanged).
    pub fn apply(&self, cam: &mut OrbitCamera) {
        cam.yaw = self.yaw;
        cam.pitch = self.pitch;
        cam.target = Point3::new(self.target[0], self.target[1], self.target[2]);
        cam.distance = self.distance;
    }

    /// The pose a fraction `t` ∈ [0, 1] of the way from `a` to `b`; yaw
    /// turns the short way round, distance interpolates geometrically.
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

/// Go to the Home view, animated.
pub(crate) fn go_home(app: &mut FerroApp, ctx: &egui::Context) {
    let to = home_pose(app);
    animate_to(app, ctx, to);
}

/// What the pointer is over in the View Cube.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Over {
    Cube(CubeDir),
    /// The compass ring; `Some(dir)` on a letter (N = +Y …).
    Ring(Option<CubeDir>),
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
    let px = b.project([1.0, 0.0, 0.0]);
    let py = b.project([0.0, 1.0, 0.0]);
    let det = (px.x * py.y - px.y * py.x) as f64;
    if det.abs() < 0.05 {
        // Seen edge-on: the ring is a line.
        return None;
    }
    let q = local - b.project([0.0, 0.0, RING_Z]);
    let x = (q.x * py.y - q.y * py.x) as f64 / det;
    let y = (px.x * q.y - px.y * q.x) as f64 / det;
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

/// Half the side of the View Cube's box (ring, Home and menu buttons).
const REACH: f32 = RING_OUT as f32 * HALF + 4.0;

/// Screen centre of the cube in a viewport rect.
fn cube_center(viewport_rect: Rect) -> Pos2 {
    Pos2::new(
        viewport_rect.right() - MARGIN - REACH,
        viewport_rect.top() + MARGIN + REACH + 6.0,
    )
}

/// The screen rect the View Cube's box (cube, ring, Home and menu buttons)
/// takes in `viewport_rect`, so overlays such as the command prompt keep
/// clear of it.
pub fn cube_box(viewport_rect: Rect) -> Rect {
    Rect::from_center_size(cube_center(viewport_rect), Vec2::splat(2.0 * REACH))
}

/// Draw the View Cube in the top-right corner of `viewport_rect` and
/// handle its clicks (turning `app.camera`). Called last in the viewport,
/// so it paints over the model and overlays; its widgets, created after
/// the viewport's, get the pointer first.
pub fn view_cube(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: egui::Rect) {
    let ctx = ui.ctx().clone();
    tick(app, &ctx);
    if viewport_rect.width() < 8.0 * HALF || viewport_rect.height() < 8.0 * HALF {
        return;
    }
    let reach = REACH;
    let center = cube_center(viewport_rect);
    let area = Rect::from_center_size(center, Vec2::splat(2.0 * reach));
    let id = Id::unique("ferro_view_cube");
    let basis = Basis::new(app.camera.yaw, app.camera.pitch);

    // What the pointer is over (only when nothing else covers it).
    let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| {
        viewport_rect.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l == ui.layer_id())
    });
    let over = pointer.and_then(|p| {
        let local = (p - center) / HALF;
        hit_test(app.camera.yaw, app.camera.pitch, local)
            .map(Over::Cube)
            .or_else(|| ring_hit(&basis, local))
    });
    let dragging = ctx.is_being_dragged(id);
    if over.is_some() || dragging {
        // A user grabbing the cube takes the camera from any animation.
        if ctx.input(|i| i.pointer.any_pressed()) {
            cancel_animation(&ctx);
        }
    } else if ctx.input(|i| i.pointer.any_pressed() || i.smooth_scroll_delta != Vec2::ZERO)
        && pointer.is_some_and(|p| !area.contains(p))
    {
        cancel_animation(&ctx);
    }

    let painter = ui.painter_at(viewport_rect);
    let active = over.is_some() || dragging;
    paint(ui, &painter, &basis, center, over, active);
    note_cells(ui, app.camera.yaw, app.camera.pitch, center);

    // The cube's widget exists only while the pointer is over the cube or
    // ring (or dragging it), so the rest of the box stays the viewport's.
    if over.is_some() || dragging {
        let resp = ui.interact(area, id, Sense::click_and_drag());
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

    // Options menu, bottom right of the box.
    let menu_rect = Rect::from_center_size(
        center + Vec2::new(reach - 8.0, reach - 8.0),
        Vec2::splat(16.0),
    );
    let menu = ui
        .interact(menu_rect, id.with("menu"), Sense::click())
        .on_hover_text("View Cube options: orbit style, projection, Home");
    super::drawn::note(ui, "view_cube:menu", "", menu_rect);
    paint_chevron(&painter, menu_rect, menu.hovered(), ui.visuals().dark_mode);
    egui::Popup::menu(&menu).show(|ui| options_menu(app, ui));
}

/// Record a clickable point of every visible face, edge and corner cell
/// for the UI script driver (ADR 0023): `view_cube:top`,
/// `view_cube:top_front_right`.
fn note_cells(ui: &egui::Ui, yaw: f64, pitch: f64, center: Pos2) {
    let b = Basis::new(yaw, pitch);
    for x in -1i8..=1 {
        for y in -1i8..=1 {
            for z in -1i8..=1 {
                let d: CubeDir = [x, y, z];
                if d == [0, 0, 0] {
                    continue;
                }
                // The cell on the most facing face among the direction's
                // components, inside its edge band.
                let Some(n) = (0..3)
                    .filter(|k| d[*k] != 0)
                    .map(|k| {
                        let mut n = [0i8; 3];
                        n[k] = d[k];
                        n
                    })
                    .max_by(|a, c| dot(f(*a), b.eye).total_cmp(&dot(f(*c), b.eye)))
                else {
                    continue;
                };
                let p = [0, 1, 2].map(|k| f64::from(n[k]) + 0.8 * f64::from(d[k] - n[k]));
                let local = b.project(p);
                if hit_test(yaw, pitch, local) != Some(d) {
                    continue;
                }
                let name = dir_name(d);
                let key = format!("view_cube:{}", name.to_lowercase().replace(' ', "_"));
                let at = center + local * HALF;
                super::drawn::note(
                    ui,
                    &key,
                    &name,
                    Rect::from_center_size(at, Vec2::splat(4.0)),
                );
            }
        }
    }
}

/// Clicks and drags on the cube or ring.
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
    if resp.dragged() {
        cancel_animation(ctx);
        let d = resp.drag_delta();
        let ring = ctx.data(|m| m.get_temp::<bool>(mode_id)).unwrap_or(false);
        let dy = if ring { 0.0 } else { d.y as f64 };
        app.camera.orbit(d.x as f64, dy);
        ctx.request_repaint();
        return;
    }
    match over {
        Some(Over::Cube(dir)) => {
            let resp = resp.clone().on_hover_text(dir_name(dir));
            if resp.clicked() {
                let (yaw, pitch) = target_view(dir, app.camera.yaw);
                let mut to = Pose::of(&app.camera);
                to.yaw = yaw;
                to.pitch = pitch;
                animate_to(app, ctx, to);
            }
        }
        Some(Over::Ring(letter)) => {
            let tip = match letter {
                Some(d) => format!("View from {}", compass_name(d)),
                None => "Drag to turn the view".to_string(),
            };
            let resp = resp.clone().on_hover_text(tip);
            if let (true, Some(d)) = (resp.clicked(), letter) {
                let (yaw, _) = target_view(d, app.camera.yaw);
                let mut to = Pose::of(&app.camera);
                to.yaw = yaw;
                animate_to(app, ctx, to);
            }
        }
        None => {}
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

/// The ▾ menu: orbit style, projection, Home.
fn options_menu(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.label(egui::RichText::new("Orbit style").strong());
    for s in OrbitStyle::ALL {
        let tip = match s {
            OrbitStyle::SketchUp => "Middle drag orbits, Shift + middle drag pans",
            OrbitStyle::Revit => {
                "Shift + middle drag orbits around the selection or the point \
                 under the cursor, middle drag pans"
            }
        };
        let r = ui
            .radio(app.settings.orbit_style == s, s.label())
            .on_hover_text(tip);
        menu_note(ui, s.label(), &r);
        if r.clicked() {
            app.settings.orbit_style = s;
            save_settings(app);
        }
    }
    ui.separator();
    ui.label(egui::RichText::new("Projection").strong());
    let r = ui.radio(!app.camera.parallel, "Perspective");
    menu_note(ui, "Perspective", &r);
    if r.clicked() {
        app.camera.parallel = false;
    }
    let r = ui.radio(app.camera.parallel, "Parallel");
    menu_note(ui, "Parallel", &r);
    if r.clicked() {
        app.camera.parallel = true;
    }
    ui.separator();
    let ctx = ui.ctx().clone();
    let r = ui.button("Go Home");
    menu_note(ui, "Go Home", &r);
    if r.clicked() {
        go_home(app, &ctx);
        ui.close();
    }
    let r = ui
        .button("Set current view as Home")
        .on_hover_text("The house button returns to this view (saved for this computer)");
    menu_note(ui, "Set current view as Home", &r);
    if r.clicked() {
        app.settings.home_view = Some(Pose::of(&app.camera).into());
        save_settings(app);
        app.say("Home view set".to_string(), false);
        ui.close();
    }
    let r = ui
        .add_enabled(
            app.settings.home_view.is_some(),
            egui::Button::new("Reset Home"),
        )
        .on_hover_text("Home returns to the default 3D view, zoomed to the model");
    menu_note(ui, "Reset Home", &r);
    if r.clicked() {
        app.settings.home_view = None;
        save_settings(app);
        ui.close();
    }
}

/// Record an options menu line for the UI script driver (ADR 0023) as
/// `view_cube:item:<label in lower case, spaces as _>`, labelled `label`.
fn menu_note(ui: &egui::Ui, label: &str, r: &egui::Response) {
    let key = format!("view_cube:item:{}", label.to_lowercase().replace(' ', "_"));
    super::drawn::note(ui, &key, label, r.rect);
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
}

fn palette(dark: bool, opacity: f32) -> Palette {
    let a = |c: Color32| c.gamma_multiply(opacity);
    if dark {
        Palette {
            face: [92.0, 96.0, 104.0],
            edge: a(Color32::from_gray(150)),
            text: a(Color32::from_gray(225)),
            ring: a(Color32::from_rgba_unmultiplied(70, 74, 82, 200)),
            ring_edge: a(Color32::from_gray(120)),
            letter: a(Color32::from_gray(210)),
        }
    } else {
        Palette {
            face: [236.0, 238.0, 242.0],
            edge: a(Color32::from_gray(125)),
            text: a(Color32::from_gray(60)),
            ring: a(Color32::from_rgba_unmultiplied(205, 208, 214, 210)),
            ring_edge: a(Color32::from_gray(150)),
            letter: a(Color32::from_gray(70)),
        }
    }
}

/// Paint the ring, the cube and the hover highlight.
fn paint(
    ui: &egui::Ui,
    painter: &egui::Painter,
    b: &Basis,
    center: Pos2,
    over: Option<Over>,
    active: bool,
) {
    let accent = crate::theme::of_painter(painter).accent;
    let pal = palette(ui.visuals().dark_mode, if active { 1.0 } else { 0.72 });
    let to_screen = |v: Vec2| center + v * HALF;

    // Compass ring.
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
            egui::FontId::proportional(10.0),
            color,
        );
    }

    // Faces, farthest first.
    let mut faces: Vec<(&Face, f64)> = FACES
        .iter()
        .map(|fc| (fc, dot(f(fc.n), b.eye)))
        .filter(|(_, k)| *k > MIN_FACING)
        .collect();
    faces.sort_by(|x, y| x.1.total_cmp(&y.1));
    let hover_dir = match over {
        Some(Over::Cube(d)) => Some(d),
        _ => None,
    };
    let opacity = if active { 1.0 } else { 0.72 };
    for (face, facing) in faces {
        let nf = f(face.n);
        let shade = (0.74 + 0.22 * facing + 0.06 * nf[2]).clamp(0.0, 1.0) as f32;
        let c = pal.face;
        let fill = Color32::from_rgb(
            (c[0] * shade).min(255.0) as u8,
            (c[1] * shade).min(255.0) as u8,
            (c[2] * shade).min(255.0) as u8,
        )
        .gamma_multiply(opacity);
        let quad = face.quad(b, (-1.0, 1.0), (-1.0, 1.0)).map(to_screen);
        painter.add(Shape::convex_polygon(
            quad.to_vec(),
            fill,
            Stroke::new(1.0, pal.edge),
        ));
        if let Some(d) = hover_dir {
            // The hovered element covers this face where d·n = 1.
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
        if facing > 0.2 {
            face_label(ui, painter, face, b, center, pal.text);
        }
    }
}

/// The face's label, laid flat on the face (skewed with it).
fn face_label(
    ui: &egui::Ui,
    painter: &egui::Painter,
    face: &Face,
    b: &Basis,
    center: Pos2,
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
            let p = center + b.project(face.at(u, w)) * HALF;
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
    let before = Basis::new(cam.yaw, cam.pitch);
    let o = cam.target - pivot;
    let o = [o.x, o.y, o.z];
    let (os, ou, oe) = (dot(o, before.right), dot(o, before.up), dot(o, before.eye));
    cam.orbit(dx, dy);
    let after = Basis::new(cam.yaw, cam.pitch);
    let v = |k: usize| after.right[k] * os + after.up[k] * ou + after.eye[k] * oe;
    cam.target = pivot + Vec3::new(v(0), v(1), v(2));
}

/// The Revit orbit centre: the selection's centre, else the point under
/// the cursor, else the camera target.
fn orbit_pivot(app: &FerroApp) -> Point3 {
    let doc = app.doc();
    let sel = app
        .selection
        .iter()
        .filter_map(|id| doc.get(*id).and_then(|e| e.bounding_box()))
        .reduce(|a, b| a.union(b));
    if let Some(bb) = sel {
        return bb.center();
    }
    app.last_snap.map(|s| s.point).unwrap_or(app.camera.target)
}

/// Camera navigation by mouse drags on the viewport, per `OrbitStyle`:
/// SketchUp = middle / right drag orbits about the target, with Shift
/// pans; Revit = middle / right drag pans, with Shift orbits about the
/// selection or the point under the cursor. Alt + left drag orbits in both.
/// `resp` is the viewport's response, `rect` its rect.
pub(crate) fn navigate(app: &mut FerroApp, ctx: &egui::Context, resp: &Response, rect: Rect) {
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
    } else if revit {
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

    /// Screen offset (half-edges) of a cube-space point.
    fn at(yaw: f64, pitch: f64, p: V3) -> Vec2 {
        Basis::new(yaw, pitch).project(p)
    }

    #[test]
    fn front_view_shows_front_face_in_the_middle() {
        let (yaw, pitch) = (deg(-90.0), 0.0);
        assert_eq!(hit_test(yaw, pitch, Vec2::ZERO), Some([0, -1, 0]));
        // Right edge of the front face is the front-right edge; its top
        // right corner the top-front-right corner.
        assert_eq!(hit_test(yaw, pitch, Vec2::new(0.9, 0.0)), Some([1, -1, 0]));
        assert_eq!(hit_test(yaw, pitch, Vec2::new(0.9, -0.9)), Some([1, -1, 1]));
        assert_eq!(
            hit_test(yaw, pitch, Vec2::new(-0.9, 0.9)),
            Some([-1, -1, -1])
        );
        assert_eq!(
            hit_test(yaw, pitch, Vec2::new(0.0, -0.95)),
            Some([0, -1, 1])
        );
        // Outside the cube.
        assert_eq!(hit_test(yaw, pitch, Vec2::new(1.2, 0.0)), None);
    }

    #[test]
    fn top_view_has_north_up() {
        let (yaw, pitch) = (deg(-90.0), deg(TOP_PITCH_DEG));
        assert_eq!(hit_test(yaw, pitch, Vec2::ZERO), Some([0, 0, 1]));
        // Screen up (negative y) is north = back.
        assert_eq!(hit_test(yaw, pitch, Vec2::new(0.0, -0.9)), Some([0, 1, 1]));
        assert_eq!(hit_test(yaw, pitch, Vec2::new(0.9, 0.0)), Some([1, 0, 1]));
    }

    #[test]
    fn iso_view_hits_the_three_visible_faces_and_their_corner() {
        let (yaw, pitch) = (deg(-45.0), deg(35.264));
        for (p, want) in [
            ([0.0, 0.0, 1.0], [0, 0, 1]),
            ([0.0, -1.0, 0.0], [0, -1, 0]),
            ([1.0, 0.0, 0.0], [1, 0, 0]),
            ([1.0, -1.0, 1.0], [1, -1, 1]),
            ([0.0, -1.0, 1.0], [0, -1, 1]),
        ] {
            let s = at(yaw, pitch, p);
            // Nudge slightly towards the screen centre to stay inside.
            let s = s * 0.97;
            assert_eq!(hit_test(yaw, pitch, s), Some(want), "{p:?}");
        }
        // The hidden corner (behind the visible one) is never hit.
        let s = at(yaw, pitch, [-1.0, 1.0, -1.0]);
        assert_eq!(hit_test(yaw, pitch, s), Some([1, -1, 1]));
    }

    #[test]
    fn edge_band_tolerance() {
        let (yaw, pitch) = (deg(-90.0), 0.0);
        // Just inside the face cell vs just inside the edge cell.
        assert_eq!(
            hit_test(yaw, pitch, Vec2::new((EDGE_BAND - 1e-3) as f32, 0.0)),
            Some([0, -1, 0])
        );
        assert_eq!(
            hit_test(yaw, pitch, Vec2::new((EDGE_BAND + 1e-3) as f32, 0.0)),
            Some([1, -1, 0])
        );
        // On the outline (|u| = 1) still hits; beyond misses.
        assert_eq!(hit_test(yaw, pitch, Vec2::new(1.0, 0.0)), Some([1, -1, 0]));
        assert_eq!(hit_test(yaw, pitch, Vec2::new(1.0 + 1e-3, 0.0)), None);
    }

    #[test]
    fn every_dir_is_reachable_and_hits_itself_when_viewed_from_it() {
        for x in -1i8..=1 {
            for y in -1i8..=1 {
                for z in -1i8..=1 {
                    let d = [x, y, z];
                    if d == [0, 0, 0] {
                        continue;
                    }
                    let (yaw, pitch) = target_view(d, deg(-60.0));
                    // Looking from d, the cube centre is d itself.
                    assert_eq!(hit_test(yaw, pitch, Vec2::ZERO), Some(d), "{d:?}");
                }
            }
        }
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
        // in the rendered view too.
        let cam = OrbitCamera {
            yaw: deg(-60.0),
            pitch: deg(30.0),
            ..Default::default()
        };
        let fc = FrameCamera::new(&cam, cam.target, [0.0, 0.0, 800.0, 800.0]);
        let b = Basis::new(cam.yaw, cam.pitch);
        for p in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] {
            let s = b.project(p);
            let w = cam.target + Vec3::new(p[0], p[1], p[2]) * 100.0;
            let c = fc.project(cam.target).unwrap_or([0.0; 2]);
            let q = fc.project(w).unwrap_or([0.0; 2]);
            let (sx, sy) = (q[0] - c[0], q[1] - c[1]);
            assert!(
                s.x * sx >= -1e-3 && s.y * sy >= -1e-3,
                "{p:?} {s:?} {sx} {sy}"
            );
        }
    }

    #[test]
    fn yaw_animates_the_short_way() {
        let a = Pose {
            yaw: deg(170.0),
            pitch: 0.0,
            target: [0.0; 3],
            distance: 1000.0,
        };
        let b = Pose {
            yaw: deg(-170.0),
            distance: 4000.0,
            ..a
        };
        let m = Pose::lerp(&a, &b, 0.5);
        assert!((angle_diff(m.yaw, deg(180.0))).abs() < 1e-9);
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
        let b = Basis::new(deg(-90.0), deg(TOP_PITCH_DEG));
        let mid = (RING_IN + RING_OUT) * 0.5;
        let north = b.project([0.0, mid, RING_Z]);
        assert_eq!(ring_hit(&b, north), Some(Over::Ring(Some([0, 1, 0]))));
        let ne = b.project([mid * 0.707, mid * 0.707, RING_Z]);
        assert_eq!(ring_hit(&b, ne), Some(Over::Ring(None)));
        assert_eq!(ring_hit(&b, b.project([0.0, 0.0, RING_Z])), None);
        // Edge-on (front view) the ring cannot be hit.
        assert_eq!(ring_hit(&Basis::new(deg(-90.0), 0.0), Vec2::ZERO), None);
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
        let b = Basis::new(app.camera.yaw, app.camera.pitch);
        let p = cube_center(vr) + b.project([0.0, -1.0, 0.0]) * HALF;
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
    fn dir_names() {
        assert_eq!(dir_name([0, 0, 1]), "Top");
        assert_eq!(dir_name([1, -1, 0]), "Front Right");
        assert_eq!(dir_name([-1, -1, 1]), "Top Front Left");
    }
}

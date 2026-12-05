//! The active 3D view's section plane and section box in the viewport,
//! drawn the way SketchUp and Revit draw them so a cut is never hidden.
//!
//! - **Section plane** (SketchUp section plane object): a translucent
//!   tinted rectangle on the plane over the model's bounds, its border in
//!   the accent colour, both drawn in the scene so depth reads right, a
//!   faint overlay border on top, and SketchUp's four corner arrows pointing
//!   to the kept side. Hovering highlights it; clicking the border, an
//!   arrow or the grip selects it (the Properties panel then shows Flip /
//!   Clear / Hide); dragging the centre grip moves it along its normal,
//!   live, and writes it to the view on release (one `set_view` step).
//! - **Section box** (Revit): it always clips; its 12 edges in the scene,
//!   faint translucent faces, and a triangle grip on each of the 6 faces
//!   are drawn only while it is selected (click where an edge runs; the
//!   edges show on hover; turning the box on selects it) or the Section
//!   tool is active. Dragging a grip moves that face, live; release writes
//!   one `set_view`.
//! - **Crop region** (Revit, plan and section views): clipped when the
//!   view's `crop_view` is on; its frame and four edge grips drawn when
//!   `show_crop_region` is on. Dragging a grip moves that edge, live;
//!   release writes one `set_view { crop_region }`.
//!
//! Esc cancels a drag or clears the plane's and the box's selection.

use crate::app::FerroApp;
use crate::scene;
use crate::tools::{SectionPlane, ToolKind};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::math::BoundingBox3;
use ferro_core::model::view::CropRegion;
use ferro_core::{Document, Point3, UnitVec3, Vec3};
use ferro_scene::crop::{crop_edge_at, crop_edge_handle, crop_with_edge, CropEdge, CropFrame};
use ferro_snap::{Projector, Ray};

/// Pick distance to the outline, points.
const EDGE_PICK_PX: f32 = 6.0;
/// Grip radius, points.
const GRIP_R: f32 = 5.0;
/// Length of the grip's arrow, points.
const ARROW_PX: f32 = 26.0;
/// The outline extends past the model's bounds by this share of its size…
const MARGIN_SHARE: f64 = 0.05;
/// …and by at least this much, mm.
const MARGIN_MIN_MM: f64 = 200.0;

/// Viewport state of the section plane and section box (app state).
#[derive(Default)]
pub struct SectionGripState {
    /// The plane was clicked: drawn stronger until Esc or a click elsewhere.
    pub(crate) selected: bool,
    /// The plane's grip being dragged.
    pub(crate) drag: Option<SectionDrag>,
    /// A section box face grip being dragged.
    pub(crate) box_drag: Option<BoxDrag>,
    /// The section box was clicked (or just turned on): its frame and
    /// grips are drawn until Esc or a click elsewhere.
    pub(crate) box_selected: bool,
    /// A crop region edge grip being dragged.
    pub(crate) crop_drag: Option<CropDrag>,
    /// Ignore the pointer until the button is released (after Esc in a drag).
    swallow: bool,
    /// Model bounds of the last document seen.
    bounds: Option<(Document, Option<BoundingBox3>)>,
    /// Translucent triangles to draw in the scene this frame (model mm,
    /// RGBA 0..1).
    pub(crate) scene_tris: Vec<([Point3; 3], [f32; 4])>,
    /// Lines to draw in the scene this frame (model mm, RGBA 0..1).
    pub(crate) scene_lines: Vec<(Point3, Point3, [f32; 4])>,
}

/// A crop region edge drag in progress.
pub(crate) struct CropDrag {
    /// The region when the drag started.
    start: CropRegion,
    edge: CropEdge,
    /// Pointer position along the edge's outward direction at the start.
    t0: f64,
    /// The region now (drawn and clipped live).
    now: CropRegion,
}

/// The active plan or section view's crop region (ADR 0021 §3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ViewCrop {
    /// The plane the region is measured in.
    pub frame: CropFrame,
    /// The stored region, `None` before first use.
    pub region: Option<CropRegion>,
    /// `crop_view`: clip to the region.
    pub clip: bool,
    /// `show_crop_region`: draw the frame and grips.
    pub shown: bool,
}

/// The region after a crop grip drag from `start` to `now`: `Some` (one
/// `set_view`) only when an edge moved.
pub fn crop_release(start: &CropRegion, now: &CropRegion) -> Option<CropRegion> {
    let moved = (0..2).any(|k| {
        (now.min[k] - start.min[k]).abs() > VERTEX_TOL
            || (now.max[k] - start.max[k]).abs() > VERTEX_TOL
    });
    moved.then_some(*now)
}

/// Crop planes (normal, offset) relative to `origin`, for the renderer.
pub fn crop_clip(frame: &CropFrame, r: &CropRegion, origin: Point3) -> [[f32; 4]; 4] {
    frame.clip_planes(r).map(|(n, w)| {
        let v = n.as_vec();
        let w = w - v.dot(origin - Point3::ORIGIN);
        [v.x as f32, v.y as f32, v.z as f32, w as f32]
    })
}

/// Line-list vertices (pairs) clipped to the keep side of `planes`
/// (normal, offset; cut where `n · p > offset`), as [`crop_clip`] gives
/// them. Cut outlines go through the unclipped overlay pass, so the crop
/// trims them here.
pub fn clip_lines(
    v: &[crate::render::Vertex],
    planes: &[[f32; 4]; 4],
) -> Vec<crate::render::Vertex> {
    let side = |c: &[f32; 4], p: [f32; 3]| c[0] * p[0] + c[1] * p[1] + c[2] * p[2] - c[3];
    let mut out = Vec::with_capacity(v.len());
    for pair in v.chunks_exact(2) {
        let (mut a, mut b) = (pair[0], pair[1]);
        let kept = planes.iter().all(|c| {
            let (da, db) = (side(c, a.pos), side(c, b.pos));
            if da > 0.0 && db > 0.0 {
                return false;
            }
            if da > 0.0 || db > 0.0 {
                let t = da / (da - db);
                let at = std::array::from_fn(|k| a.pos[k] + (b.pos[k] - a.pos[k]) * t);
                if da > 0.0 {
                    a.pos = at;
                } else {
                    b.pos = at;
                }
            }
            true
        });
        if kept {
            out.push(a);
            out.push(b);
        }
    }
    out
}

/// A section box face drag in progress.
pub(crate) struct BoxDrag {
    /// The box when the drag started.
    start: BoundingBox3,
    /// The face: `axis * 2 + side` (side 0 = min, 1 = max).
    face: usize,
    /// Where the pointer ray met the face's normal line at the start, mm.
    t0: f64,
    /// The box under the pointer now (drawn and cutting live).
    pub(crate) now: BoundingBox3,
}

/// Smallest size a box drag may leave on an axis, mm.
const MIN_BOX_MM: f64 = 10.0;
/// Side of a box face grip's triangle, points.
const BOX_GRIP_PX: f32 = 11.0;

/// A grip drag in progress.
pub(crate) struct SectionDrag {
    /// The plane when the drag started.
    start: SectionPlane,
    /// Where the pointer ray met the normal line at the start, mm along it.
    t0: f64,
    /// The plane under the pointer now (drawn and cutting live).
    pub(crate) now: SectionPlane,
}

/// The outline of a section plane: a rectangle on the plane covering the
/// model's bounds, and its centre, where the grip is (mm, model coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaneOutline {
    /// Corners in order around the rectangle.
    pub corners: [Point3; 4],
    /// The rectangle's centre, on the plane.
    pub center: Point3,
}

/// `true` when all of `b` lies on the side of `plane` that is cut away
/// (more than `VERTEX_TOL` beyond it). A box touching the plane is not.
pub fn cut_away(plane: &SectionPlane, b: &BoundingBox3) -> bool {
    let n = plane.normal.as_vec();
    corners(b)
        .iter()
        .all(|c| n.dot(*c - plane.point) > VERTEX_TOL)
}

/// The eight corners of `b`.
fn corners(b: &BoundingBox3) -> [Point3; 8] {
    let (lo, hi) = (b.min, b.max);
    [
        Point3::new(lo.x, lo.y, lo.z),
        Point3::new(hi.x, lo.y, lo.z),
        Point3::new(lo.x, hi.y, lo.z),
        Point3::new(hi.x, hi.y, lo.z),
        Point3::new(lo.x, lo.y, hi.z),
        Point3::new(hi.x, lo.y, hi.z),
        Point3::new(lo.x, hi.y, hi.z),
        Point3::new(hi.x, hi.y, hi.z),
    ]
}

/// Two unit directions spanning `plane` (horizontal first when the plane
/// is not horizontal).
fn plane_axes(n: UnitVec3) -> (Vec3, Vec3) {
    let n = n.as_vec();
    let u = n
        .cross(Vec3::Z)
        .normalize()
        .or_else(|| n.cross(Vec3::X).normalize())
        .map(|u| u.as_vec())
        .unwrap_or(Vec3::X);
    (u, n.cross(u))
}

/// The rectangle drawn for `plane`: the model's bounds `b` projected onto
/// the plane, grown by 5 % of its size (at least 200 mm) on every side.
/// A plane outside the bounds still gets its rectangle, so it can be found.
pub fn outline(plane: &SectionPlane, b: &BoundingBox3) -> PlaneOutline {
    let n = plane.normal.as_vec();
    let on_plane = |q: Point3| q - n * n.dot(q - plane.point);
    let center = on_plane(b.center());
    let (u, v) = plane_axes(plane.normal);
    let (mut u0, mut u1, mut v0, mut v1) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for c in corners(b) {
        let d = c - center;
        let (a, e) = (d.dot(u), d.dot(v));
        u0 = u0.min(a);
        u1 = u1.max(a);
        v0 = v0.min(e);
        v1 = v1.max(e);
    }
    let mu = ((u1 - u0) * MARGIN_SHARE).max(MARGIN_MIN_MM);
    let mv = ((v1 - v0) * MARGIN_SHARE).max(MARGIN_MIN_MM);
    let (u0, u1, v0, v1) = (u0 - mu, u1 + mu, v0 - mv, v1 + mv);
    let at = |a: f64, e: f64| center + u * a + v * e;
    PlaneOutline {
        corners: [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)],
        center,
    }
}

/// The point of `plane`'s outline `o` closest to `q` projected onto the
/// plane: where the grip goes when the outline's centre is off screen (a
/// model with far-away parts), so the plane can still be dragged. `q` is
/// the camera target, model mm.
pub fn grip_anchor(plane: &SectionPlane, o: &PlaneOutline, q: Point3) -> Point3 {
    let (u, v) = plane_axes(plane.normal);
    let n = plane.normal.as_vec();
    let d = (q - n * n.dot(q - plane.point)) - o.center;
    let (lo, hi) = (o.corners[0] - o.center, o.corners[2] - o.center);
    let a = d.dot(u).clamp(lo.dot(u), hi.dot(u));
    let e = d.dot(v).clamp(lo.dot(v), hi.dot(v));
    o.center + u * a + v * e
}

/// Where `ray` passes closest to the line through `c` along `n`, in mm
/// along `n` from `c`. `None` when the ray runs along the line (looking
/// straight along the normal), where dragging cannot tell a distance.
pub fn along_normal(c: Point3, n: UnitVec3, ray: &Ray) -> Option<f64> {
    let (d, r) = (n.as_vec(), ray.dir.as_vec());
    let w = ray.origin - c;
    let (dr, dw, rw) = (d.dot(r), d.dot(w), r.dot(w));
    let den = 1.0 - dr * dr;
    (den > 1e-6).then(|| (dw - dr * rw) / den)
}

/// `plane` moved by `d` mm along its normal.
pub fn moved(plane: &SectionPlane, d: f64) -> SectionPlane {
    SectionPlane {
        point: plane.point + plane.normal.as_vec() * d,
        normal: plane.normal,
    }
}

/// `v` scaled to length 1; `None` when it is shorter than 1 point.
fn unit(v: Vec2) -> Option<Vec2> {
    (v.length() >= 1.0).then(|| v.normalized())
}

/// Distance from `p` to the segment `a`–`b`, points.
fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

/// The face `face` of `b` (`axis * 2 + side`): its centre and outward normal.
pub fn box_face(b: &BoundingBox3, face: usize) -> (Point3, UnitVec3) {
    let c = b.center();
    let (axis, max) = (face / 2 % 3, face % 2 == 1);
    let pick = |lo: f64, hi: f64| if max { hi } else { lo };
    let (p, n) = match axis {
        0 => (Point3::new(pick(b.min.x, b.max.x), c.y, c.z), UnitVec3::X),
        1 => (Point3::new(c.x, pick(b.min.y, b.max.y), c.z), UnitVec3::Y),
        _ => (Point3::new(c.x, c.y, pick(b.min.z, b.max.z)), UnitVec3::Z),
    };
    (p, if max { n } else { -n })
}

/// `b` with face `face` moved to coordinate `at` (mm on its axis), kept
/// at least [`MIN_BOX_MM`] from the opposite face.
pub fn box_with_face(b: &BoundingBox3, face: usize, at: f64) -> BoundingBox3 {
    let mut r = *b;
    let (axis, max) = (face / 2 % 3, face % 2 == 1);
    let get = |p: &Point3| match axis {
        0 => p.x,
        1 => p.y,
        _ => p.z,
    };
    let set = |p: &mut Point3, v: f64| match axis {
        0 => p.x = v,
        1 => p.y = v,
        _ => p.z = v,
    };
    if max {
        let v = at.max(get(&b.min) + MIN_BOX_MM);
        set(&mut r.max, v);
    } else {
        let v = at.min(get(&b.max) - MIN_BOX_MM);
        set(&mut r.min, v);
    }
    r
}

/// The 12 edges of `b`.
pub fn box_edges(b: &BoundingBox3) -> [(Point3, Point3); 12] {
    let c = corners(b);
    [
        (c[0], c[1]),
        (c[2], c[3]),
        (c[4], c[5]),
        (c[6], c[7]),
        (c[0], c[2]),
        (c[1], c[3]),
        (c[4], c[6]),
        (c[5], c[7]),
        (c[0], c[4]),
        (c[1], c[5]),
        (c[2], c[6]),
        (c[3], c[7]),
    ]
}

/// The 6 faces of `b` as corner loops, in `box_face` order.
fn box_faces(b: &BoundingBox3) -> [[Point3; 4]; 6] {
    let c = corners(b);
    [
        [c[0], c[2], c[6], c[4]],
        [c[1], c[3], c[7], c[5]],
        [c[0], c[1], c[5], c[4]],
        [c[2], c[3], c[7], c[6]],
        [c[0], c[1], c[3], c[2]],
        [c[4], c[5], c[7], c[6]],
    ]
}

/// A section box around `b`, grown by `share` of its size on every side
/// (at least 100 mm, so a flat selection still gets a volume).
pub fn fit_box(b: &BoundingBox3, share: f64) -> BoundingBox3 {
    let s = b.size();
    let m = |d: f64| (d * share).max(100.0);
    let g = Vec3::new(m(s.x), m(s.y), m(s.z));
    BoundingBox3 {
        min: b.min - g,
        max: b.max + g,
    }
}

/// Colour as linear RGBA in 0..1 for the scene, with alpha `a`.
fn rgba(c: Color32, a: f32) -> [f32; 4] {
    [
        c.r() as f32 / 255.0,
        c.g() as f32 / 255.0,
        c.b() as f32 / 255.0,
        a,
    ]
}

impl FerroApp {
    /// The section plane being dragged, which cuts the view live.
    pub(crate) fn section_drag_preview(&self) -> Option<SectionPlane> {
        self.section_grip.drag.as_ref().map(|d| d.now)
    }

    /// The active plan or section view's crop region and flags; `None`
    /// in a 3D view.
    pub(crate) fn view_crop(&self) -> Option<ViewCrop> {
        let doc = self.session.doc();
        let e = doc.get(self.active_view()?)?;
        let v = e.as_view()?;
        let elevation = ferro_core::model::generate::level_elevation(doc, e.level_id);
        Some(ViewCrop {
            frame: CropFrame::of(v, elevation)?,
            region: v.crop_region,
            clip: v.crop_view,
            shown: v.show_crop_region,
        })
    }

    /// The crop region being dragged, which clips the view live.
    pub(crate) fn crop_preview(&self) -> Option<CropRegion> {
        self.section_grip.crop_drag.as_ref().map(|d| d.now)
    }

    /// The crop to clip the scene with: the active view's region while
    /// `crop_view` is on (the dragged one during a drag).
    pub(crate) fn shown_crop(&self) -> Option<(CropFrame, CropRegion)> {
        let c = self.view_crop().filter(|c| c.clip)?;
        Some((c.frame, self.crop_preview().or(c.region)?))
    }

    /// The section box being resized, which cuts the view live.
    pub(crate) fn section_box_preview(&self) -> Option<BoundingBox3> {
        self.section_grip.box_drag.as_ref().map(|d| d.now)
    }

    /// The section box to draw and cut with: the active 3D view's while it
    /// is on, unless the section indicator's Hide is on.
    pub(crate) fn shown_section_box(&self) -> Option<BoundingBox3> {
        self.section_state()
            .filter(|s| s.shown && s.box_active)
            .and_then(|s| s.section_box)
    }

    /// View > Section Box (Revit check box): turn the active view's box
    /// off keeping its extents, turn a kept box back on, or add a box
    /// around the selection (or the whole model) with a 5 % margin. One
    /// `set_view` step.
    pub(crate) fn toggle_section_box(&mut self) {
        if self
            .section_state()
            .is_some_and(|s| s.box_active && s.section_box.is_some())
        {
            if self.set_section_box_active(false) {
                self.say(
                    "Section box off; it keeps its extents for when you turn it on again",
                    false,
                );
            }
            return;
        }
        if self.parked_section_box().is_some() {
            if self.set_section_box_active(true) {
                self.section_grip.box_selected = true;
                self.say("Section box on where it was", false);
            }
            return;
        }
        let picked = self
            .interaction
            .selection()
            .iter()
            .filter_map(|e| self.doc().get(*e).and_then(|x| x.bounding_box()))
            .reduce(|a, b| a.union(b));
        // Else what the view draws: elements with geometry, not hidden.
        let shown = || {
            self.doc()
                .elements()
                .filter(|e| {
                    e.geometry().is_some()
                        && !e.is_definition()
                        && !self.scene.hidden.contains(&e.id)
                })
                .filter_map(|e| e.bounding_box())
                .reduce(|a, b| a.union(b))
        };
        let Some(b) = picked.or_else(shown) else {
            self.say("Nothing to put a section box around", true);
            return;
        };
        if self.set_view_section_box(Some(fit_box(&b, 0.05))) {
            self.section_grip.box_selected = true;
            self.say(
                "Section box on: drag its arrows to resize; Section Box again removes it",
                false,
            );
        }
    }

    /// Model bounds, recomputed only when the document changed.
    fn model_bounds(&mut self) -> Option<BoundingBox3> {
        let doc = self.session.doc();
        match &self.section_grip.bounds {
            Some((d, b)) if scene::same_doc(d, doc) => *b,
            _ => {
                let b = scene::doc_bounds(doc);
                self.section_grip.bounds = Some((doc.clone(), b));
                b
            }
        }
    }
}

/// Draw the active 3D view's section plane and section box and handle
/// their grips. Called by the viewport after the edit handles
/// (`others_busy` = they have the pointer). Returns `true` while one of
/// them has the pointer, so tools and picking ignore it.
pub fn section_grip(app: &mut FerroApp, ui: &mut egui::Ui, rect: Rect, others_busy: bool) -> bool {
    app.section_grip.scene_tris.clear();
    app.section_grip.scene_lines.clear();
    let down = ui.ctx().input(|i| i.pointer.primary_down());
    if app.section_grip.swallow {
        if !down {
            app.section_grip.swallow = false;
        }
        return true;
    }
    let interactive = !others_busy
        && app.interaction.tool().kind == ToolKind::Select
        && !app.interaction.tool().is_active()
        && app.interaction.editing().is_none();
    // The Section tool shows the box with live grips while it is idle.
    let box_tool = !others_busy
        && app.interaction.tool().kind == ToolKind::Section
        && !app.interaction.tool().is_active()
        && app.interaction.editing().is_none();
    let plane_busy = plane_part(app, ui, rect, interactive);
    let box_busy = box_part(app, ui, rect, (interactive || box_tool) && !plane_busy);
    let crop_busy = crop_part(app, ui, rect, interactive && !plane_busy && !box_busy);
    plane_busy || box_busy || crop_busy
}

/// The section plane: rectangle, corner arrows, grip. See the module docs.
fn plane_part(app: &mut FerroApp, ui: &mut egui::Ui, rect: Rect, interactive: bool) -> bool {
    let ctx = ui.ctx().clone();
    let (pointer, down, clicked, esc) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_clicked(),
            i.key_pressed(egui::Key::Escape),
        )
    });
    let plane = app
        .section_state()
        .filter(|s| s.shown)
        .and_then(|s| s.plane)
        .filter(|_| app.interaction.tool().kind != ToolKind::Section);
    let Some(plane) = plane else {
        app.section_grip.drag = None;
        app.section_grip.selected = false;
        return false;
    };
    let Some(bounds) = app.model_bounds() else {
        app.section_grip.drag = None;
        return false;
    };
    let fc = app.frame_camera(rect);
    let painter = ui.painter_at(rect);
    let theme = crate::theme::of_painter(&painter);
    let accent = theme.accent;

    // A drag owns the pointer until release; Esc cancels it.
    if let Some(d) = &mut app.section_grip.drag {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        if let Some(t) = pointer
            .map(|p| fc.ray([p.x, p.y]))
            .and_then(|r| along_normal(d.start.point, d.start.normal, &r))
        {
            d.now = moved(&d.start, t - d.t0);
        }
        if esc {
            app.section_grip.drag = None;
            app.section_grip.swallow = down;
        } else if !down {
            if let Some(d) = app.section_grip.drag.take() {
                if d.now.point.distance_to(d.start.point) > VERTEX_TOL
                    && app.set_view_section(Some(d.now))
                {
                    app.say("Section plane moved (Undo puts it back)", false);
                }
            }
        }
        ctx.request_repaint();
    }
    let dragging = app.section_grip.drag.is_some();
    let shown = app.section_drag_preview().unwrap_or(plane);
    let o = outline(&shown, &bounds);

    let pts: Vec<Option<Pos2>> = o
        .corners
        .iter()
        .map(|c| fc.project(*c).map(|q| Pos2::new(q[0], q[1])))
        .collect();
    let edges: Vec<(Pos2, Pos2)> = (0..4)
        .filter_map(|i| Some((pts[i]?, pts[(i + 1) % 4]?)))
        .collect();
    // SketchUp's corner arrows: from each corner towards the kept side.
    let reach = (app.camera.distance * 0.04).max(80.0);
    let back = -shown.normal.as_vec();
    let arrows: Vec<(Pos2, Vec2)> = o
        .corners
        .iter()
        .filter_map(|c| {
            let a = fc.project(*c)?;
            let b = fc.project(*c + back * reach)?;
            let (a, b) = (Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1]));
            Some((a, unit(b - a)?))
        })
        .collect();
    let edge_hot = interactive
        && !dragging
        && pointer.is_some_and(|p| {
            rect.contains(p)
                && (edges
                    .iter()
                    .any(|(a, b)| segment_distance(p, *a, *b) <= EDGE_PICK_PX)
                    || arrows
                        .iter()
                        .any(|(a, d)| segment_distance(p, *a, *a + *d * ARROW_PX) <= EDGE_PICK_PX))
        });

    // Grip at the centre (or, when that is off screen, at the outline's
    // point nearest the camera target), with an arrow towards the cut-away
    // side.
    let on_screen = |p: Point3| {
        fc.project(p)
            .map(|q| Pos2::new(q[0], q[1]))
            .filter(|c| rect.shrink(2.0).contains(*c))
            .map(|c| (p, c))
    };
    let grip =
        on_screen(o.center).or_else(|| on_screen(grip_anchor(&shown, &o, app.camera.target)));
    let mut grip_hot = false;
    if let Some((at, c)) = grip {
        let reach = (app.camera.distance * 0.05).max(100.0);
        let tip = fc
            .project(at + shown.normal.as_vec() * reach)
            .map(|q| Pos2::new(q[0], q[1]))
            .and_then(|t| unit(t - c))
            .map(|dir| c + dir * ARROW_PX);
        if interactive || dragging {
            let mut area = Rect::from_center_size(c, Vec2::splat(GRIP_R * 2.0 + 8.0));
            if let Some(t) = tip {
                area = area.union(Rect::from_center_size(t, Vec2::splat(10.0)));
            }
            let resp = ui
                .interact(
                    area,
                    ui.scope_id().with("section_grip"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Section plane: drag along the arrow to move it");
            grip_hot = resp.hovered() || resp.dragged() || dragging;
            if resp.clicked() {
                app.section_grip.selected = true;
            }
            if resp.drag_started() && !dragging {
                let t0 = resp
                    .interact_pointer_pos()
                    .or(pointer)
                    .map(|p| fc.ray([p.x, p.y]))
                    .and_then(|r| along_normal(plane.point, plane.normal, &r));
                match t0 {
                    Some(t0) => {
                        app.section_grip.selected = true;
                        app.section_grip.drag = Some(SectionDrag {
                            start: plane,
                            t0,
                            now: plane,
                        });
                    }
                    None => app.say("Turn the view to drag the section plane", false),
                }
            }
        }
        let hot = grip_hot || app.section_grip.selected;
        let stroke = Stroke::new(if hot { 2.0 } else { 1.5 }, accent);
        if let Some(t) = tip {
            painter.line_segment([c, t], stroke);
            if let Some(dir) = unit(t - c) {
                let side = Vec2::new(-dir.y, dir.x) * 4.0;
                painter.add(Shape::convex_polygon(
                    vec![t + dir * 6.0, t + side, t - side],
                    accent,
                    Stroke::NONE,
                ));
            }
        }
        let fill = if hot { accent } else { theme.surface };
        painter.circle(c, GRIP_R, fill, stroke);
        super::drawn::note(
            ui,
            "section:plane_grip",
            "",
            Rect::from_center_size(c, Vec2::splat(GRIP_R * 2.0)),
        );
    }

    if edge_hot && clicked {
        app.section_grip.selected = true;
        app.interaction.selection_mut().clear();
    } else if interactive && clicked && !grip_hot && pointer.is_some_and(|p| rect.contains(p)) {
        app.section_grip.selected = false;
    }
    if !app.interaction.selection().is_empty() && !edge_hot && !grip_hot {
        app.section_grip.selected = false;
    }
    if esc && !dragging {
        app.section_grip.selected = false;
    }
    let strong = app.section_grip.selected || edge_hot || grip_hot;

    // In the scene: the tinted rectangle and its border (depth-tested).
    let c = o.corners;
    let fill = rgba(accent, if strong { 0.22 } else { 0.12 });
    app.section_grip.scene_tris.push(([c[0], c[1], c[2]], fill));
    app.section_grip.scene_tris.push(([c[0], c[2], c[3]], fill));
    let border = rgba(accent, 1.0);
    for i in 0..4 {
        app.section_grip
            .scene_lines
            .push((c[i], c[(i + 1) % 4], border));
    }
    // On top: a faint border so the plane reads through the model, and the
    // corner arrows.
    let edge_stroke = Stroke::new(
        if strong { 2.0 } else { 1.0 },
        accent.gamma_multiply(if strong { 0.9 } else { 0.4 }),
    );
    for (a, b) in &edges {
        painter.line_segment([*a, *b], edge_stroke);
    }
    let arrow_stroke = Stroke::new(if strong { 2.0 } else { 1.5 }, accent);
    for (a, d) in &arrows {
        let t = *a + *d * ARROW_PX;
        painter.line_segment([*a, t], arrow_stroke);
        let side = Vec2::new(-d.y, d.x) * 4.0;
        painter.add(Shape::convex_polygon(
            vec![t + *d * 6.0, t + side, t - side],
            accent,
            Stroke::NONE,
        ));
    }
    if edge_hot {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    dragging || grip_hot || edge_hot
}

/// The section box: edges, faint faces and the 6 face grips.
fn box_part(app: &mut FerroApp, ui: &mut egui::Ui, rect: Rect, interactive: bool) -> bool {
    let ctx = ui.ctx().clone();
    let (pointer, down, clicked, esc) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_clicked(),
            i.key_pressed(egui::Key::Escape),
        )
    });
    // No box yet keeps `box_selected`: turning the box on selects it a
    // frame before the view sync shows it.
    let Some(stored) = app.shown_section_box() else {
        app.section_grip.box_drag = None;
        return false;
    };
    let fc = app.frame_camera(rect);
    let painter = ui.painter_at(rect);
    let theme = crate::theme::of_painter(&painter);
    let accent = theme.accent;

    if let Some(d) = &mut app.section_grip.box_drag {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let (c, n) = box_face(&d.start, d.face);
        if let Some(t) = pointer
            .map(|p| fc.ray([p.x, p.y]))
            .and_then(|r| along_normal(c, n, &r))
        {
            // Along the outward normal: back to the axis coordinate.
            let nv = n.as_vec();
            let axis_coord = nv.x * c.x + nv.y * c.y + nv.z * c.z;
            let sign = nv.x + nv.y + nv.z;
            d.now = box_with_face(&d.start, d.face, (axis_coord + (t - d.t0)) * sign);
        }
        if esc {
            app.section_grip.box_drag = None;
            app.section_grip.swallow = down;
        } else if !down {
            if let Some(d) = app.section_grip.box_drag.take() {
                let moved = d.now.min.distance_to(d.start.min) > VERTEX_TOL
                    || d.now.max.distance_to(d.start.max) > VERTEX_TOL;
                if moved && app.set_view_section_box(Some(d.now)) {
                    app.say("Section box resized (Undo puts it back)", false);
                }
            }
        }
        ctx.request_repaint();
    }
    let dragging = app.section_grip.box_drag.as_ref().map(|d| d.face);
    let shown = app.section_box_preview().unwrap_or(stored);

    // Hover over where an edge runs shows the box; a click selects it.
    let screen_edges: Vec<(Pos2, Pos2)> = box_edges(&shown)
        .iter()
        .filter_map(|(a, b)| {
            let (a, b) = (fc.project(*a)?, fc.project(*b)?);
            Some((Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1])))
        })
        .collect();
    let edge_hot = interactive
        && dragging.is_none()
        && pointer.is_some_and(|p| {
            rect.contains(p)
                && screen_edges
                    .iter()
                    .any(|(a, b)| segment_distance(p, *a, *b) <= EDGE_PICK_PX)
        });
    if edge_hot && clicked {
        app.section_grip.box_selected = true;
        app.interaction.selection_mut().clear();
    }
    if esc && dragging.is_none() {
        app.section_grip.box_selected = false;
    }
    let show = app.section_grip.box_selected
        || dragging.is_some()
        || app.interaction.tool().kind == ToolKind::Section;
    if !show {
        if edge_hot {
            let hover = Stroke::new(1.0, accent.gamma_multiply(0.6));
            for (a, b) in &screen_edges {
                painter.line_segment([*a, *b], hover);
            }
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        return edge_hot;
    }

    // In the scene: the 12 edges. On top: faint faces.
    let edge = rgba(accent, 1.0);
    for (a, b) in box_edges(&shown) {
        app.section_grip.scene_lines.push((a, b, edge));
    }
    for f in box_faces(&shown) {
        let q: Option<Vec<Pos2>> = f
            .iter()
            .map(|p| fc.project(*p).map(|s| Pos2::new(s[0], s[1])))
            .collect();
        if let Some(q) = q {
            painter.add(Shape::convex_polygon(
                q.clone(),
                accent.gamma_multiply(0.04),
                Stroke::NONE,
            ));
            painter.add(Shape::closed_line(
                q,
                Stroke::new(1.0, accent.gamma_multiply(0.35)),
            ));
        }
    }
    // Face grips: Revit's triangle arrows, pointing out of each face.
    let reach = (app.camera.distance * 0.05).max(100.0);
    let mut busy = dragging.is_some();
    for face in 0..6 {
        let (c, n) = box_face(&shown, face);
        let (Some(a), Some(b)) = (fc.project(c), fc.project(c + n.as_vec() * reach)) else {
            continue;
        };
        let a = Pos2::new(a[0], a[1]);
        let Some(dir) = unit(Pos2::new(b[0], b[1]) - a) else {
            continue;
        };
        if !rect.shrink(4.0).contains(a) {
            continue;
        }
        let tip = a + dir * (BOX_GRIP_PX + 6.0);
        let base = a + dir * 4.0;
        let side = Vec2::new(-dir.y, dir.x) * (BOX_GRIP_PX * 0.6);
        let tri = vec![tip, base + side, base - side];
        // UI script key (ADR 0023): `section:box_grip:z_max`.
        let name = ["x_min", "x_max", "y_min", "y_max", "z_min", "z_max"][face];
        let grip = Rect::from_center_size(a + dir * (BOX_GRIP_PX * 0.5 + 4.0), Vec2::splat(4.0));
        super::drawn::note(ui, &format!("section:box_grip:{name}"), "", grip);
        let mut hot = dragging == Some(face);
        if interactive && dragging.is_none() {
            let area = Rect::from_points(&tri).expand(4.0);
            let resp = ui
                .interact(
                    area,
                    ui.scope_id().with(("section_box_grip", face)),
                    Sense::drag(),
                )
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Section box: drag to move this face");
            hot |= resp.hovered() || resp.dragged();
            if resp.drag_started() {
                let t0 = resp
                    .interact_pointer_pos()
                    .or(pointer)
                    .map(|p| fc.ray([p.x, p.y]))
                    .and_then(|r| along_normal(c, n, &r));
                match t0 {
                    Some(t0) => {
                        app.section_grip.box_drag = Some(BoxDrag {
                            start: stored,
                            face,
                            t0,
                            now: stored,
                        });
                    }
                    None => app.say("Turn the view to drag this face", false),
                }
            }
        }
        busy |= hot;
        let fill = if hot {
            accent
        } else {
            accent.gamma_multiply(0.85)
        };
        painter.add(Shape::convex_polygon(
            tri,
            fill,
            Stroke::new(1.0, theme.surface),
        ));
    }
    // A click away from the box and its grips drops its selection.
    if interactive
        && clicked
        && !busy
        && !edge_hot
        && app.interaction.tool().kind == ToolKind::Select
        && pointer.is_some_and(|p| rect.contains(p))
    {
        app.section_grip.box_selected = false;
    }
    busy || edge_hot
}

/// The crop region of a plan or section view: its frame and 4 edge grips
/// while `show_crop_region` is on.
fn crop_part(app: &mut FerroApp, ui: &mut egui::Ui, rect: Rect, interactive: bool) -> bool {
    let ctx = ui.ctx().clone();
    let (pointer, down, esc) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.key_pressed(egui::Key::Escape),
        )
    });
    let Some((crop, stored)) = app
        .view_crop()
        .filter(|c| c.shown)
        .and_then(|c| Some((c, c.region?)))
    else {
        app.section_grip.crop_drag = None;
        return false;
    };
    let frame = crop.frame;
    let fc = app.frame_camera(rect);
    let painter = ui.painter_at(rect);
    let theme = crate::theme::of_painter(&painter);
    let accent = theme.accent;

    if let Some(d) = &mut app.section_grip.crop_drag {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let (c, n) = crop_edge_handle(&frame, &d.start, d.edge);
        if let Some(t) = pointer
            .map(|p| fc.ray([p.x, p.y]))
            .and_then(|r| along_normal(c, n, &r))
        {
            // Outward is +axis on the right and top edges, -axis on the others.
            let sign = match d.edge {
                CropEdge::Right | CropEdge::Top => 1.0,
                CropEdge::Left | CropEdge::Bottom => -1.0,
            };
            let at = crop_edge_at(&d.start, d.edge) + sign * (t - d.t0);
            d.now = crop_with_edge(&d.start, d.edge, at);
        }
        if esc {
            app.section_grip.crop_drag = None;
            app.section_grip.swallow = down;
        } else if !down {
            if let Some(d) = app.section_grip.crop_drag.take() {
                if let Some(r) = crop_release(&d.start, &d.now) {
                    if app.edit_view(|c| c.settings.crop_region = Some(Some(r))) {
                        app.say("Crop region resized (Undo puts it back)", false);
                    }
                }
            }
        }
        ctx.request_repaint();
    }
    let dragging = app.section_grip.crop_drag.as_ref().map(|d| d.edge);
    let shown = app.crop_preview().unwrap_or(stored);

    // The frame, in the scene so it sits on the view's plane.
    let edge = rgba(accent, 1.0);
    let c = frame.corners(&shown);
    for i in 0..4 {
        app.section_grip
            .scene_lines
            .push((c[i], c[(i + 1) % 4], edge));
    }
    // Edge grips: a triangle at each edge's middle, pointing out.
    let reach = (app.camera.distance * 0.05).max(100.0);
    let mut busy = dragging.is_some();
    for e in CropEdge::ALL {
        let (m, n) = crop_edge_handle(&frame, &shown, e);
        let (Some(a), Some(b)) = (fc.project(m), fc.project(m + n.as_vec() * reach)) else {
            continue;
        };
        let a = Pos2::new(a[0], a[1]);
        let Some(dir) = unit(Pos2::new(b[0], b[1]) - a) else {
            continue;
        };
        if !rect.shrink(4.0).contains(a) {
            continue;
        }
        let tip = a + dir * (BOX_GRIP_PX + 6.0);
        let base = a + dir * 4.0;
        let side = Vec2::new(-dir.y, dir.x) * (BOX_GRIP_PX * 0.6);
        let tri = vec![tip, base + side, base - side];
        // UI script key (ADR 0023): `crop:grip:right`.
        let grip = Rect::from_center_size(a + dir * (BOX_GRIP_PX * 0.5 + 4.0), Vec2::splat(4.0));
        super::drawn::note(ui, &format!("crop:grip:{}", e.name()), "", grip);
        let mut hot = dragging == Some(e);
        if interactive && dragging.is_none() {
            let area = Rect::from_points(&tri).expand(4.0);
            let resp = ui
                .interact(
                    area,
                    ui.scope_id().with(("crop_grip", e.name())),
                    Sense::drag(),
                )
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Crop region: drag to move this edge");
            hot |= resp.hovered() || resp.dragged();
            if resp.drag_started() {
                let t0 = resp
                    .interact_pointer_pos()
                    .or(pointer)
                    .map(|p| fc.ray([p.x, p.y]))
                    .and_then(|r| along_normal(m, n, &r));
                match t0 {
                    Some(t0) => {
                        app.section_grip.crop_drag = Some(CropDrag {
                            start: stored,
                            edge: e,
                            t0,
                            now: stored,
                        });
                    }
                    None => app.say("Turn the view to drag this edge", false),
                }
            }
        }
        busy |= hot;
        let fill = if hot {
            accent
        } else {
            accent.gamma_multiply(0.85)
        };
        painter.add(Shape::convex_polygon(
            tri,
            fill,
            Stroke::new(1.0, theme.surface),
        ));
    }
    busy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bb(min: [f64; 3], max: [f64; 3]) -> BoundingBox3 {
        BoundingBox3 {
            min: Point3::new(min[0], min[1], min[2]),
            max: Point3::new(max[0], max[1], max[2]),
        }
    }

    fn plane(p: [f64; 3], n: UnitVec3) -> SectionPlane {
        SectionPlane {
            point: Point3::new(p[0], p[1], p[2]),
            normal: n,
        }
    }

    #[test]
    fn cut_away_needs_the_whole_box_beyond_the_plane() {
        let s = plane([0.0, 8355.0, 0.0], UnitVec3::Y);
        assert!(cut_away(
            &s,
            &bb([0.0, 9000.0, 0.0], [1000.0, 10_000.0, 1000.0])
        ));
        assert!(!cut_away(
            &s,
            &bb([0.0, 8000.0, 0.0], [1000.0, 9000.0, 1000.0])
        ));
        assert!(!cut_away(
            &s,
            &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0])
        ));
        // The other side is cut away when the normal flips.
        let f = plane([0.0, 8355.0, 0.0], -UnitVec3::Y);
        assert!(cut_away(&f, &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0])));
    }

    #[test]
    fn cut_away_degenerate_and_tolerance_edge() {
        let s = plane([0.0, 0.0, 1000.0], UnitVec3::Z);
        // A flat box lying on the plane is not cut away…
        assert!(!cut_away(&s, &bb([0.0, 0.0, 1000.0], [10.0, 10.0, 1000.0])));
        // …nor one within VERTEX_TOL beyond it…
        let z = 1000.0 + VERTEX_TOL * 0.5;
        assert!(!cut_away(&s, &bb([0.0, 0.0, z], [10.0, 10.0, z + 5.0])));
        // …but one clearly beyond it is, even a single point.
        let z = 1000.0 + VERTEX_TOL * 2.0;
        assert!(cut_away(&s, &bb([0.0, 0.0, z], [0.0, 0.0, z])));
    }

    #[test]
    fn outline_covers_the_bounds_on_the_plane() {
        let b = bb([0.0, 0.0, 0.0], [10_000.0, 20_000.0, 3000.0]);
        let s = plane([0.0, 8355.0, 0.0], UnitVec3::Y);
        let o = outline(&s, &b);
        for c in o.corners.iter().chain([&o.center]) {
            assert!((c.y - 8355.0).abs() < 1e-9, "on the plane: {c:?}");
        }
        assert!((o.center.x - 5000.0).abs() < 1e-9 && (o.center.z - 1500.0).abs() < 1e-9);
        let xs: Vec<f64> = o.corners.iter().map(|c| c.x).collect();
        let zs: Vec<f64> = o.corners.iter().map(|c| c.z).collect();
        let (x0, x1) = (
            xs.iter().cloned().fold(f64::MAX, f64::min),
            xs.iter().cloned().fold(f64::MIN, f64::max),
        );
        let (z0, z1) = (
            zs.iter().cloned().fold(f64::MAX, f64::min),
            zs.iter().cloned().fold(f64::MIN, f64::max),
        );
        assert!(
            (x0 + 500.0).abs() < 1e-9 && (x1 - 10_500.0).abs() < 1e-9,
            "{x0} {x1}"
        );
        assert!(
            (z0 + 200.0).abs() < 1e-9 && (z1 - 3200.0).abs() < 1e-9,
            "{z0} {z1}"
        );
        // A plane outside the bounds still gets its rectangle.
        let far = outline(&plane([0.0, 50_000.0, 0.0], UnitVec3::Y), &b);
        assert!((far.center.y - 50_000.0).abs() < 1e-9);
    }

    #[test]
    fn outline_degenerate_bounds_and_slanted_planes() {
        // A single point gets the minimum margin square.
        let p = bb([100.0, 100.0, 100.0], [100.0, 100.0, 100.0]);
        let o = outline(&plane([0.0, 0.0, 0.0], UnitVec3::Z), &p);
        let side = o.corners[0].distance_to(o.corners[1]);
        assert!((side - 2.0 * MARGIN_MIN_MM).abs() < 1e-9, "{side}");
        assert!(o.center.z.abs() < 1e-9);
        // A slanted plane: corners stay on it.
        let n = Vec3::new(1.0, 1.0, 1.0).normalize().unwrap();
        let s = SectionPlane {
            point: Point3::new(500.0, 0.0, 0.0),
            normal: n,
        };
        let o = outline(&s, &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]));
        for c in o.corners {
            assert!(n.as_vec().dot(c - s.point).abs() < 1e-6);
        }
    }

    #[test]
    fn grip_anchor_is_the_outline_point_nearest_the_target() {
        let b = bb([0.0, 0.0, 0.0], [100_000.0, 100_000.0, 3000.0]);
        let s = plane([0.0, 2000.0, 0.0], UnitVec3::Y);
        let o = outline(&s, &b);
        // Inside: the target projected onto the plane.
        let a = grip_anchor(&s, &o, Point3::new(3000.0, 9000.0, 1000.0));
        assert!(
            a.distance_to(Point3::new(3000.0, 2000.0, 1000.0)) < 1e-9,
            "{a:?}"
        );
        // Beyond the outline: clamped onto its edge, still on the plane.
        let a = grip_anchor(&s, &o, Point3::new(-90_000.0, 0.0, 50_000.0));
        assert!((a.y - 2000.0).abs() < 1e-9);
        assert!(
            (a.x + 5000.0).abs() < 1e-9 && (a.z - 3200.0).abs() < 1e-9,
            "{a:?}"
        );
        // At the centre: the centre.
        assert!(grip_anchor(&s, &o, o.center).distance_to(o.center) < 1e-9);
    }

    #[test]
    fn dragging_follows_the_normal_and_refuses_looking_along_it() {
        let c = Point3::new(0.0, 1000.0, 0.0);
        // A ray across the normal line at y = 1500.
        let r = Ray {
            origin: Point3::new(-5000.0, 1500.0, 2000.0),
            dir: UnitVec3::X,
        };
        let t = along_normal(c, UnitVec3::Y, &r).unwrap();
        assert!((t - 500.0).abs() < 1e-9, "{t}");
        let m = moved(
            &SectionPlane {
                point: c,
                normal: UnitVec3::Y,
            },
            t,
        );
        assert!(m.point.is_almost_equal(Point3::new(0.0, 1500.0, 0.0)));
        // Looking straight along the normal: no distance.
        let along = Ray {
            origin: Point3::new(0.0, -5000.0, 0.0),
            dir: UnitVec3::Y,
        };
        assert!(along_normal(c, UnitVec3::Y, &along).is_none());
        // Nearly along it, just past the tolerance, still works.
        let d = Vec3::new(0.01, 1.0, 0.0).normalize().unwrap();
        let near = Ray {
            origin: Point3::new(-10.0, 0.0, 0.0),
            dir: d,
        };
        assert!(along_normal(c, UnitVec3::Y, &near).is_some());
    }

    #[test]
    fn box_faces_move_and_keep_a_minimum_size() {
        let b = bb([0.0, 0.0, 0.0], [1000.0, 2000.0, 3000.0]);
        let (c, n) = box_face(&b, 1);
        assert!(c.is_almost_equal(Point3::new(1000.0, 1000.0, 1500.0)));
        assert_eq!(n, UnitVec3::X);
        let (c, n) = box_face(&b, 4);
        assert!(c.is_almost_equal(Point3::new(500.0, 1000.0, 0.0)));
        assert_eq!(n, -UnitVec3::Z);
        // Moving the +X face out, the -Y face in.
        let m = box_with_face(&b, 1, 1500.0);
        assert_eq!((m.min.x, m.max.x), (0.0, 1500.0));
        let m = box_with_face(&b, 2, 500.0);
        assert_eq!((m.min.y, m.max.y), (500.0, 2000.0));
        // Past the opposite face: stops MIN_BOX_MM short of it.
        let m = box_with_face(&b, 1, -50.0);
        assert!((m.max.x - MIN_BOX_MM).abs() < 1e-9, "{m:?}");
        let m = box_with_face(&b, 5, 0.0);
        assert!((m.max.z - MIN_BOX_MM).abs() < 1e-9, "{m:?}");
        // Exactly at the minimum is allowed.
        let m = box_with_face(&b, 0, 1000.0 - MIN_BOX_MM);
        assert!((m.min.x - (1000.0 - MIN_BOX_MM)).abs() < 1e-9);
        assert_eq!(box_edges(&b).len(), 12);
        for (a, e) in box_edges(&b) {
            let d = e - a;
            let axes = [d.x, d.y, d.z].iter().filter(|v| v.abs() > 0.0).count();
            assert_eq!(axes, 1, "edges run along one axis");
        }
    }

    #[test]
    fn fit_box_adds_the_margin_and_a_volume_to_flat_bounds() {
        let b = fit_box(&bb([0.0, 0.0, 0.0], [10_000.0, 4000.0, 3000.0]), 0.05);
        assert!((b.min.x + 500.0).abs() < 1e-9 && (b.max.x - 10_500.0).abs() < 1e-9);
        assert!((b.min.y + 200.0).abs() < 1e-9, "5 % of 4000");
        // Flat or empty bounds still get 100 mm on each side.
        let f = fit_box(&bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 0.0]), 0.05);
        assert!((f.max.z - 100.0).abs() < 1e-9 && (f.min.z + 100.0).abs() < 1e-9);
        let p = fit_box(&bb([5.0, 5.0, 5.0], [5.0, 5.0, 5.0]), 0.05);
        assert!(ferro_core::model::view::validate_section_box(&p).is_ok());
    }

    fn session() -> ferro_core::Session {
        ferro_core::Session::new(
            Document::new("t"),
            Box::new(ferro_core::ops::SequentialIds::new(1)),
        )
    }

    fn run(s: &mut ferro_core::Session, tool: &str, args: serde_json::Value) -> serde_json::Value {
        let cmd = ferro_core::AnyCommand::from_tool(tool, &args).unwrap();
        s.execute(cmd, &ferro_core::ExecContext::user())
            .unwrap()
            .output
    }

    fn view_of(s: &ferro_core::Session, v: ferro_core::ElementId) -> ferro_core::model::View {
        s.doc().get(v).and_then(|e| e.as_view()).cloned().unwrap()
    }

    #[test]
    fn crop_region_grip_release_is_one_set_view_only_when_an_edge_moved() {
        use serde_json::json;
        let mut s = session();
        let l = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        let v = run(
            &mut s,
            "create_view",
            json!({"name": "Plan", "view_type": "plan_view", "level": l["element"],
                   "crop_region": {"min": [0, 0], "max": [8000, 6000]},
                   "crop_view": true, "show_crop_region": true}),
        );
        let v: ferro_core::ElementId = serde_json::from_value(v["element"].clone()).unwrap();
        let start = view_of(&s, v).crop_region.unwrap();
        let f = CropFrame::of(&view_of(&s, v), 0.0).unwrap();
        assert!(crop_release(&start, &start).is_none(), "a click is no step");
        // Drag the right edge 1 m out.
        let now = crop_with_edge(&start, CropEdge::Right, 9000.0);
        let r = crop_release(&start, &now).expect("moved");
        let depth = s.undo_depth();
        let mut cmd = ferro_core::ops::view_commands::SetView::new(v);
        cmd.settings.crop_region = Some(Some(r));
        s.execute(cmd.into(), &ferro_core::ExecContext::user())
            .unwrap();
        assert_eq!(s.undo_depth(), depth + 1);
        assert_eq!(s.undo_name(), Some("set_view"));
        assert_eq!(view_of(&s, v).crop_region, Some(now));
        // The clip keeps a point inside the new strip and cuts one beyond.
        let o = Point3::new(1000.0, 1000.0, 0.0);
        let planes = crop_clip(&f, &now, o);
        let cut = |p: Point3| {
            let q = p - o;
            planes
                .iter()
                .any(|c| (c[0] as f64 * q.x + c[1] as f64 * q.y + c[2] as f64 * q.z) > c[3] as f64)
        };
        assert!(!cut(Point3::new(8500.0, 3000.0, 2000.0)));
        assert!(cut(Point3::new(9100.0, 3000.0, 0.0)));
        assert!(cut(Point3::new(4000.0, 6100.0, 0.0)));
    }

    #[test]
    fn section_box_toggle_off_and_on_restores_the_same_extents() {
        use serde_json::json;
        let mut s = session();
        let v = run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d",
                   "section_box": {"min": {"x": -200, "y": -200, "z": 0},
                                   "max": {"x": 4200, "y": 4200, "z": 3150}}}),
        );
        let v: ferro_core::ElementId = serde_json::from_value(v["element"].clone()).unwrap();
        let boxed = |s: &ferro_core::Session| match view_of(s, v).view_type {
            ferro_core::model::view::ViewType::View3D { section_box, .. } => section_box,
            _ => None,
        };
        let before = boxed(&s).unwrap();
        for on in [false, true] {
            let mut cmd = ferro_core::ops::view_commands::SetView::new(v);
            cmd.settings.section_box_active = Some(on);
            s.execute(cmd.into(), &ferro_core::ExecContext::user())
                .unwrap();
            assert_eq!(view_of(&s, v).section_box_active, on);
            assert_eq!(boxed(&s), Some(before), "the box is kept");
        }
    }

    #[test]
    fn crop_region_trims_cut_outlines_at_its_edges() {
        let v = |x: f32, y: f32| scene::line_vertex([x, y, 0.0], [0.0, 0.0, 0.0, 1.0]);
        let f = CropFrame {
            origin: Point3::new(0.0, 0.0, 1200.0),
            right: UnitVec3::X,
            up: UnitVec3::Y,
        };
        let r = CropRegion {
            min: [0.0, 0.0],
            max: [6000.0, 6000.0],
        };
        let planes = crop_clip(&f, &r, Point3::ORIGIN);
        let lines = [
            v(1000.0, 1000.0),
            v(2000.0, 1000.0),
            v(5000.0, 3000.0),
            v(9000.0, 3000.0),
            v(7000.0, 0.0),
            v(8000.0, 0.0),
        ];
        let out = clip_lines(&lines, &planes);
        assert_eq!(
            out.len(),
            4,
            "inside kept, crossing trimmed, outside dropped"
        );
        assert_eq!(out[1].pos, [2000.0, 1000.0, 0.0]);
        assert!((out[3].pos[0] - 6000.0).abs() < 1e-3, "{:?}", out[3].pos);
    }
}

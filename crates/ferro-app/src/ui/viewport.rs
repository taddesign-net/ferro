//! The viewport (Viewport dock tab): navigation, snapping, selection,
//! tool interaction, offscreen rendering and screen-space overlays.
//!
//! Hooks for the M7 feature modules are called here: [`super::handles`]
//! and [`super::section_grip`] (before tools, may consume the pointer),
//! [`super::type_edit`] (double click, ghosting) and [`super::view_cube`]
//! (last, on top).

use crate::app::{design_options, failure_text, phases, FerroApp};
use crate::camera::{CameraTool, FrameCamera, EYE_HEIGHT};
use crate::render::{FrameData, Renderer, Vertex};
use crate::scene::{self, line_vertex};
use crate::tools::sub::SubOp;
use crate::tools::{RefMark, SelectOp, SubPick, ToolCtx, ToolEvent, ToolKind};
use crate::units;
use eframe::egui::{self, Color32, Key, PointerButton, Pos2, Rect, Sense, Vec2};
use eframe::wgpu;
use ferro_core::algo::Mesh;
use ferro_core::model::{DetailLevel, Document};
use ferro_core::AnyCommand;
use ferro_core::{ElementId, Point3, Vec3};
use ferro_interaction::interaction::{SelectFrom, SelectionOp};
use ferro_interaction::pointer::{Hover, Modifiers, Pointer, SnapInputs};
use ferro_interaction::Input;
use ferro_snap::{Projector, SnapKind, SnapResult, SnapScene};
use std::collections::HashMap;

/// Ghost faces of a transform tool's result (accent, translucent).
pub const GHOST_FACE: [f32; 4] = [0.18, 0.45, 0.95, 0.28];
/// Ghost edges of a transform tool's result.
pub const GHOST_EDGE: [f32; 4] = [0.10, 0.35, 0.90, 0.95];

/// Ghost preview (ADR 0017 amendment): a transform tool's result drawn translucent over the unchanged model.
#[derive(Default)]
pub struct GhostPreview {
    /// The previewed document of the last frame, to reuse meshes.
    doc: Option<Document>,
    /// Model-space mesh and edges of each ghosted element.
    meshes: HashMap<ElementId, (Mesh, Vec<(Point3, Point3)>)>,
    /// Elements the preview changes or adds, drawn as the ghost.
    pub elements: Vec<ElementId>,
    /// Align / Mirror references highlighted this frame (picked: `true`).
    pub marks: Vec<(RefMark, bool)>,
}

impl GhostPreview {
    /// Show the elements of `preview` that differ from `base`.
    pub fn show(&mut self, base: &Document, preview: Document) {
        let ids: Vec<ElementId> = preview
            .elements()
            .filter(|e| e.geometry().is_some() && !base.same_element(&preview, e.id))
            .map(|e| e.id)
            .collect();
        let mut meshes = HashMap::new();
        for id in &ids {
            let kept = self
                .doc
                .as_ref()
                .filter(|d| d.same_element(&preview, *id))
                .and_then(|_| self.meshes.remove(id));
            let m = kept.or_else(|| {
                let body = preview.get(*id)?.geometry()?;
                let mesh = ferro_core::algo::body_mesh(body).unwrap_or_default();
                Some((mesh, ferro_scene::visible_edges(body)))
            });
            if let Some(m) = m {
                meshes.insert(*id, m);
            }
        }
        self.meshes = meshes;
        self.elements = ids;
        self.doc = Some(preview);
    }

    /// Nothing is ghosted.
    pub fn clear(&mut self) {
        if self.doc.is_some() || !self.elements.is_empty() {
            *self = GhostPreview::default();
        }
    }

    /// Ghost faces and edges, camera-relative through `rel`.
    fn vertices(&self, rel: impl Fn(Point3) -> [f32; 3]) -> (Vec<Vertex>, Vec<Vertex>) {
        let (mut tris, mut lines) = (Vec::new(), Vec::new());
        for id in &self.elements {
            let Some((m, edges)) = self.meshes.get(id) else {
                continue;
            };
            for t in &m.indices {
                for &i in t {
                    let (Some(p), Some(n)) =
                        (m.positions.get(i as usize), m.normals.get(i as usize))
                    else {
                        continue;
                    };
                    tris.push(Vertex {
                        pos: rel(*p),
                        normal: [n.x as f32, n.y as f32, n.z as f32],
                        color: GHOST_FACE,
                    });
                }
            }
            for (a, b) in edges {
                lines.push(line_vertex(rel(*a), GHOST_EDGE));
                lines.push(line_vertex(rel(*b), GHOST_EDGE));
            }
        }
        (tris, lines)
    }
}

/// Pick distance from an overlay line, screen points.
const OVERLAY_PICK: f32 = 5.0;

/// Screen shapes of one element drawn by an overlay (datums, annotation)
/// this frame: what clicks and window selection test, since these
/// elements have no mesh.
#[derive(Debug, Clone)]
pub struct OverlayHit {
    /// The drawn element.
    pub element: ElementId,
    /// Visible line pieces, points.
    pub segments: Vec<[Pos2; 2]>,
    /// Bubbles: centre and radius, points.
    pub discs: Vec<(Pos2, f32)>,
    /// Text boxes.
    pub rects: Vec<Rect>,
    /// Part of it lies outside the viewport (or behind the eye), so a
    /// window cannot hold all of it.
    pub clipped: bool,
}

impl OverlayHit {
    /// An empty hit of `element`.
    pub fn new(element: ElementId, clipped: bool) -> OverlayHit {
        OverlayHit {
            element,
            segments: Vec::new(),
            discs: Vec::new(),
            rects: Vec::new(),
            clipped,
        }
    }

    /// `true` when nothing of it is on screen.
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty() && self.discs.is_empty() && self.rects.is_empty()
    }

    /// Screen distance (points) from `p` to it; 0 inside a bubble or box.
    pub fn distance(&self, p: Pos2) -> f32 {
        let seg = self.segments.iter().map(|[a, b]| {
            let ab = *b - *a;
            let t = if ab.length_sq() > 0.0 {
                ((p - *a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            p.distance(*a + ab * t)
        });
        let disc = self
            .discs
            .iter()
            .map(|(c, r)| (p.distance(*c) - r).max(0.0));
        let rect = self.rects.iter().map(|r| r.distance_to_pos(p));
        seg.chain(disc).chain(rect).fold(f32::INFINITY, f32::min)
    }

    /// Window (fully inside `r`) or crossing (touching `r`) selection.
    pub fn in_selection_rect(&self, r: Rect, window: bool) -> bool {
        let points = self
            .segments
            .iter()
            .flatten()
            .copied()
            .chain(
                self.discs
                    .iter()
                    .flat_map(|(c, d)| [*c - Vec2::splat(*d), *c + Vec2::splat(*d)]),
            )
            .chain(self.rects.iter().flat_map(|b| [b.min, b.max]));
        if window {
            !self.clipped && !self.is_empty() && points.into_iter().all(|q| r.contains(q))
        } else {
            let mut pts = points.peekable();
            pts.peek().is_some() && {
                let v: Vec<Pos2> = pts.collect();
                v.iter().any(|q| r.contains(*q))
                    || self
                        .segments
                        .iter()
                        .any(|[a, b]| segment_touches(r, *a, *b))
                    || self.rects.iter().any(|b| b.intersects(r))
                    || self.discs.iter().any(|(c, d)| r.distance_to_pos(*c) <= *d)
            }
        }
    }
}

/// `true` when segment `a`–`b` touches rectangle `r`.
fn segment_touches(r: Rect, a: Pos2, b: Pos2) -> bool {
    if r.contains(a) || r.contains(b) {
        return true;
    }
    let corners = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    let cross = |o: Pos2, p: Pos2, q: Pos2| (p - o).x * (q - o).y - (p - o).y * (q - o).x;
    (0..4).any(|i| {
        let (c, d) = (corners[i], corners[(i + 1) % 4]);
        let (d1, d2) = (cross(c, d, a), cross(c, d, b));
        let (d3, d4) = (cross(a, b, c), cross(a, b, d));
        d1 * d2 <= 0.0 && d3 * d4 <= 0.0
    })
}

/// The overlay element nearest to `p` within the pick distance; the last
/// drawn (topmost) wins a tie.
pub fn overlay_pick(hits: &[OverlayHit], p: Pos2) -> Option<ElementId> {
    hits.iter()
        .map(|h| (h.distance(p), h.element))
        .filter(|(d, _)| *d <= OVERLAY_PICK)
        .fold(None, |best: Option<(f32, ElementId)>, (d, e)| match best {
            Some((bd, _)) if bd < d => best,
            _ => Some((d, e)),
        })
        .map(|(_, e)| e)
}

/// Work plane frame axes: the scene's red and green axis colours.
const WORK_PLANE_AXES: [Color32; 2] = [
    Color32::from_rgb(217, 38, 38),
    Color32::from_rgb(38, 166, 51),
];

impl FerroApp {
    /// Paint the frame (outline, axes, name) of each selected work plane
    /// over the 3D image in `rect` (ADR 0037 §1); returns their screen
    /// shapes for picking, so hovering one highlights it.
    pub(crate) fn work_plane_overlay(&self, ui: &egui::Ui, rect: Rect) -> Vec<OverlayHit> {
        let fc = self.frame_camera(rect);
        let half = (self.camera.distance * 0.12).clamp(500.0, 20_000.0);
        let frames = ferro_scene::work_plane::work_plane_frames(
            self.doc(),
            self.interaction.selection().iter().copied(),
            half,
        );
        if frames.is_empty() {
            return Vec::new();
        }
        let painter = ui.painter_at(rect);
        let theme = crate::theme::of_painter(&painter);
        let screen = |p: Point3| fc.project(p).map(|q| Pos2::new(q[0], q[1]));
        let seg = |a: Point3, b: Point3| Some([screen(a)?, screen(b)?]);
        let mut hits = Vec::new();
        for f in &frames {
            let o = &f.outline;
            let outline: Vec<[Pos2; 2]> =
                (0..4).filter_map(|i| seg(o[i], o[(i + 1) % 4])).collect();
            let mut hit = OverlayHit::new(f.element, outline.len() < 4);
            hit.segments.clone_from(&outline);
            hits.push(hit);
        }
        let hovered = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|p| rect.contains(*p))
            .and_then(|p| overlay_pick(&hits, p));
        let mut labels: Vec<Rect> = Vec::new();
        for (f, hit) in frames.iter().zip(&hits) {
            let width = if hovered == Some(f.element) { 2.6 } else { 1.6 };
            let stroke = egui::Stroke::new(width, theme.accent);
            for s in &hit.segments {
                painter.line_segment(*s, stroke);
            }
            for (axis, color) in [f.x_axis, f.y_axis].iter().zip(WORK_PLANE_AXES) {
                if let Some(s) = seg(axis[0], axis[1]) {
                    painter.line_segment(s, egui::Stroke::new(1.6, color));
                }
            }
            let name = f
                .name
                .clone()
                .unwrap_or_else(|| format!("Work plane {}", f.element.0));
            if let Some(at) = screen(f.outline[3]).filter(|p| rect.contains(*p)) {
                let galley = painter.layout_no_wrap(
                    name.clone(),
                    egui::FontId::proportional(12.0),
                    theme.accent,
                );
                let r = free_label_rect(at + Vec2::new(4.0, -4.0), galley.size(), &labels);
                painter.galley(r.min, galley, theme.accent);
                labels.push(r);
            }
            if let Some(s) = hit.segments.first() {
                let at = Rect::from_center_size(s[0].lerp(s[1], 0.5), Vec2::splat(6.0));
                super::drawn::note(ui, &format!("work_plane:frame:{name}"), "", at);
            }
        }
        hits
    }

    /// Toggle *Show Work Plane* in the active open view (app state).
    pub(crate) fn toggle_show_work_plane(&mut self) {
        let v = self.active_view();
        if !self.scene.show_work_plane.remove(&v) {
            self.scene.show_work_plane.insert(v);
        }
    }

    /// Whether the active open view shows its work plane grid.
    pub(crate) fn show_work_plane(&self) -> bool {
        self.scene.show_work_plane.contains(&self.active_view())
    }

    /// Model point the camera-relative render coordinates are taken from
    /// (D-05): the camera target rounded to 10 m, on the ground.
    pub(crate) fn view_origin(&self) -> Point3 {
        Point3::new(
            (self.camera.target.x / 10_000.0).round() * 10_000.0,
            (self.camera.target.y / 10_000.0).round() * 10_000.0,
            0.0,
        )
    }

    /// The camera of the viewport occupying `rect` (screen points): use
    /// `project(point) -> Option<[x, y]>` for screen positions and
    /// `ray([x, y])` for picking rays. Edit handles and the View Cube use it.
    pub(crate) fn frame_camera(&self, rect: Rect) -> FrameCamera {
        FrameCamera::new(
            &self.camera,
            self.view_origin(),
            [rect.min.x, rect.min.y, rect.width(), rect.height()],
        )
    }

    /// Draw the viewport filling `ui` (the Viewport tab right of the Tool
    /// Strip) and handle its input.
    pub(crate) fn viewport(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let rect = ui.available_rect_before_wrap();
        self.viewport_rect = Some(rect);
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        // The rendered image goes into this slot, so everything painted
        // after (edit handles, overlays, View Cube) lands on top of it.
        let image_slot = ui.painter_at(rect).add(egui::Shape::Noop);
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();

        // Navigation per OrbitStyle (View Cube module); scroll / pinch
        // zoom towards the point under the cursor.
        super::view_cube::navigate(self, &ctx, &resp, rect);
        if resp.hovered() {
            let (scroll, zoom) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let focus = self.last_snap.map(|s| s.point);
            if scroll.abs() > 0.0 {
                self.camera.zoom((scroll as f64 * 0.004).exp(), focus);
            }
            if (zoom - 1.0).abs() > 1e-4 {
                self.camera.zoom(zoom as f64, focus);
            }
        }
        let camera_busy = self.camera_tool_input(&ctx, &resp, rect);
        self.camera_tools
            .observe(&self.camera, ctx.input(|i| i.time));
        // Scene, overlays and view-projection share one origin, taken
        // after navigation moved the camera.
        let fc = self.frame_camera(rect);
        let cam = self.camera.clone();
        let origin = fc.origin;
        let mut overlay_hits = self.datum_overlay(ui, rect);
        overlay_hits.extend(self.reference_overlay(ui, rect));
        overlay_hits.extend(self.annotation_overlay(ui, rect));
        let scene_text = self.scene_text(ui, rect);
        overlay_hits.extend(scene_text.hits);
        overlay_hits.extend(self.symbolic_hits(&fc));
        overlay_hits.extend(self.work_plane_overlay(ui, rect));
        overlay_hits.extend(self.coarse_mep_hits(&fc));
        // A double-click while no command runs edits the element under the
        // cursor. Read from the raw pointer before the edit handles and
        // section grips, which may sit under the cursor after the first
        // click and would otherwise swallow it.
        let double_click = !self.command_active()
            && !camera_busy
            && !self.handles.dragging()
            && self.section_grip.drag.is_none()
            && self.section_grip.box_drag.is_none()
            && ctx.input(|i| {
                i.pointer.button_double_clicked(PointerButton::Primary)
                    && i.pointer.interact_pos().is_some_and(|p| rect.contains(p))
            });
        // Edit handles first: when one takes the pointer, tools and
        // picking ignore this frame's clicks and drags.
        let handles_busy = super::handles::edit_handles(self, ui, rect);
        let grip_busy = super::section_grip::section_grip(self, ui, rect, handles_busy);
        let primary_free = !handles_busy && !grip_busy && !camera_busy;

        let mut hidden = self.hidden_elements();
        let phased = self.phase_display();
        hidden.extend(phased.hidden.iter().copied());
        self.scene.phase = phased.looks;
        hidden.extend(ferro_scene::workset::closed_elements(
            self.doc(),
            &self.scene.closed_worksets,
        ));
        self.scene.tint =
            if self.worksharing_display() == ferro_core::model::WorksharingDisplay::Worksets {
                let colors = ferro_scene::workset::workset_colors(self.doc());
                self.doc()
                    .elements()
                    .filter_map(|e| {
                        let w = e.workset?;
                        colors
                            .iter()
                            .find(|(id, _)| *id == w)
                            .map(|(_, c)| (e.id, *c))
                    })
                    .collect()
            } else {
                std::collections::HashMap::new()
            };
        self.scene.voids = phases::voids(self.doc());
        hidden.extend(phases::hidden_voids(
            self.doc(),
            &self.scene.voids,
            self.interaction.selection(),
            self.show_voids,
        ));
        self.interaction
            .selection_mut()
            .retain(|id| !hidden.contains(id));
        self.scene.revealed = if self.revealing() {
            let mut r = self.view_hidden_elements();
            r.retain(|id| !hidden.contains(id));
            r
        } else {
            std::collections::HashSet::new()
        };
        self.scene.hidden = hidden;
        let hover = resp.hover_pos().or_else(|| {
            ctx.input(|i| i.pointer.latest_pos())
                .filter(|p| rect.contains(*p))
        });
        let level = self.level_info();
        let axes = self.axis_frame();
        let modifiers = ctx.input(|i| Modifiers {
            shift: i.modifiers.shift,
            ctrl: i.modifiers.ctrl || i.modifiers.mac_cmd,
            alt: i.modifiers.alt,
        });
        let projection = fc.projection();
        let pointer_at = |p: Pos2| {
            projection.map(|projection| Pointer {
                cursor: [p.x, p.y],
                projection,
                modifiers,
            })
        };
        // `Interaction` snaps (ADR 0038 §5), skipping the tool's moving
        // elements and what the view hides.
        let mut hidden_ids: Vec<ElementId> = self.scene.hidden.iter().copied().collect();
        hidden_ids.sort();
        self.interaction.set_snap_inputs(SnapInputs {
            level,
            frame: axes,
            hidden: hidden_ids,
        });
        let mut snap_res = None;
        let mut ray = fc.ray([rect.center().x, rect.center().y]);
        let (mut near_first, mut connector, mut under_raw) = (None, None, None);
        let mut preview = None;
        if let Some(pointer) = hover.and_then(pointer_at) {
            let (h, ghost) = self.send_pointer(pointer);
            preview = ghost;
            if let Some(h) = h {
                ray = h.ray;
                snap_res = h.snap;
                near_first = h.near_first_px;
                connector = h.connector;
                under_raw = h.under;
            }
        }
        // Datums and annotation are drawn on top and have no mesh: under
        // the cursor, the Select tool picks them before the model.
        if self.interaction.tool().kind == ToolKind::Select && self.interaction.editing().is_none()
        {
            if let Some(e) = hover.and_then(|p| overlay_pick(&overlay_hits, p)) {
                let point = snap_res.map_or_else(|| ray.at(ray.param_of(cam.target)), |s| s.point);
                snap_res = Some(SnapResult {
                    point,
                    kind: snap_res.map_or(SnapKind::Ground, |s| s.kind),
                    element: Some(e),
                    face: None,
                    normal: None,
                    edge_dir: None,
                });
                under_raw = Some(e);
            } else if let Some(s) = snap_res.as_mut().filter(|s| self.coarse_body(s.element)) {
                // At coarse an MEP body is not drawn: only its line picks.
                s.element = None;
                s.face = None;
                s.normal = None;
                under_raw = None;
            }
        }
        self.last_snap = snap_res;

        // View Cube *Orient to a Plane*: this click picks the plane, not
        // the tool.
        let orienting = super::view_cube::orient_pending(&ctx);
        if orienting {
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                super::view_cube::cancel_orient(&ctx);
            } else if primary_free && resp.clicked_by(PointerButton::Primary) {
                let datum = hover.and_then(|p| overlay_pick(&overlay_hits, p));
                super::view_cube::orient_pick(self, &ctx, snap_res, datum);
            }
        }

        // Window (left→right: fully inside) / crossing (right→left: touching)
        // selection while no command runs.
        let mut sel_rect: Option<(Rect, bool)> = None;
        if self.interaction.tool().kind == ToolKind::Select
            && !ctx.input(|i| i.modifiers.alt)
            && primary_free
            && !double_click
        {
            if resp.drag_started_by(PointerButton::Primary) {
                self.select_drag = ctx.input(|i| i.pointer.press_origin());
            }
            if let (Some(a), Some(b)) = (self.select_drag, hover) {
                let r = Rect::from_two_pos(a, b);
                let window = b.x >= a.x;
                sel_rect = Some((r, window));
                if let (true, Some(e)) = (
                    resp.drag_stopped_by(PointerButton::Primary),
                    self.sub_editing(),
                ) {
                    // In editing the box picks faces and edges of the element.
                    let inside = |p: ferro_core::Point3| {
                        fc.project(p)
                            .is_some_and(|q| r.contains(Pos2::new(q[0], q[1])))
                    };
                    let picks = crate::tools::sub::in_box(self.doc(), e, inside, window);
                    let picks = crate::tools::sub::expand(self.doc(), e, &picks);
                    let (ctrl, shift) =
                        ctx.input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd, i.modifiers.shift));
                    let op = match SubOp::from_mods(ctrl, shift) {
                        SubOp::Set if picks.is_empty() => SubOp::Set,
                        op => op,
                    };
                    crate::tools::sub::apply(self.interaction.sub_selection_mut(), op, &picks);
                    self.select_drag = None;
                    sel_rect = None;
                } else if resp.drag_stopped_by(PointerButton::Primary) {
                    let mut picked = Vec::new();
                    for e in self.doc().elements() {
                        if self.scene.hidden.contains(&e.id)
                            || !super::type_edit::editable(self, e.id)
                            || self.coarse_body(Some(e.id))
                        {
                            continue;
                        }
                        let Some(m) = self.scene.mesh(e.id) else {
                            continue;
                        };
                        let pts: Vec<Pos2> = m
                            .positions
                            .iter()
                            .filter_map(|p| fc.project(*p))
                            .map(|q| Pos2::new(q[0], q[1]))
                            .collect();
                        if pts.is_empty() {
                            continue;
                        }
                        let hit = if window {
                            pts.len() == m.positions.len() && pts.iter().all(|q| r.contains(*q))
                        } else {
                            let bb = Rect::from_points(&pts);
                            pts.iter().any(|q| r.contains(*q)) || bb.intersects(r)
                        };
                        if hit {
                            picked.push(e.id);
                        }
                    }
                    let overlay: Vec<ElementId> = overlay_hits
                        .iter()
                        .filter(|h| {
                            !self.scene.hidden.contains(&h.element)
                                && h.in_selection_rect(r, window)
                        })
                        .map(|h| h.element)
                        .collect();
                    // Shift toggles each pick; without it the box replaces
                    // the selection.
                    let shift = ctx.input(|i| i.modifiers.shift);
                    let op = if shift {
                        SelectionOp::Toggle
                    } else {
                        SelectionOp::Set
                    };
                    self.interact(Input::Select {
                        ids: picked,
                        op,
                        from: SelectFrom::Viewport,
                    });
                    // Datum overlays are picked by id: editing never
                    // filtered them.
                    let mut overlay = overlay;
                    if !shift {
                        let mut seen = std::collections::HashSet::new();
                        overlay.retain(|id| {
                            !self.interaction.selection().contains(id) && seen.insert(*id)
                        });
                    }
                    if !overlay.is_empty() {
                        self.interact(Input::Select {
                            ids: overlay,
                            op: SelectionOp::Toggle,
                            from: SelectFrom::ById,
                        });
                    }
                    self.select_drag = None;
                    sel_rect = None;
                }
            }
            if !resp.dragged_by(PointerButton::Primary)
                && !resp.drag_stopped_by(PointerButton::Primary)
            {
                self.select_drag = None;
            }
        }

        // Tool interaction.
        // A quick third click after a pick counts as a triple click in egui;
        // for a drawing method it is the same finish gesture.
        let raw_double = ctx.input(|i| {
            (i.pointer.button_double_clicked(PointerButton::Primary)
                || i.pointer.button_triple_clicked(PointerButton::Primary))
                && i.pointer.interact_pos().is_some_and(|p| rect.contains(p))
        });
        let shift = ctx.input(|i| i.modifiers.shift);
        let copy = ctx.input(|i| i.modifiers.ctrl || i.modifiers.mac_cmd);
        // The raw events: app shortcuts (undo) consume theirs before this.
        let shortcut = ctx.input(|i| {
            i.raw.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key { pressed: true, .. }
                        | egui::Event::Copy
                        | egui::Event::Cut
                        | egui::Event::Paste(_)
                )
            })
        });
        self.interaction.tool_mut().ctrl(copy, shortcut);
        if primary_free
            && !orienting
            && !double_click
            && (resp.clicked_by(PointerButton::Primary)
                || (self.interaction.tool().kind.drags()
                    && resp.drag_started_by(PointerButton::Primary)))
            && !ctx.input(|i| i.modifiers.alt)
            && super::type_edit::auto_edit_freely(self, snap_res)
        {
            // The element is a Form now, with its own faces: snap again so
            // this same click lands on the face (drawing on it) instead of
            // the plane under the old wall / floor.
            if let Some(pointer) = hover.and_then(pointer_at) {
                let (h, ghost) = self.send_pointer(pointer);
                preview = ghost;
                snap_res = h.and_then(|h| h.snap);
                self.last_snap = snap_res;
            }
        }
        // Press, drag and release (ADR 0030 §4): the press is the first
        // pick of an idle tool, taken where the button went down; the
        // release is the next pick, or the typed value when one was typed
        // while held. The document changes only at the release.
        let (mut press_pick, mut release_pick) = (false, false);
        if self.interaction.tool().kind.drags()
            && primary_free
            && !double_click
            && !ctx.input(|i| i.modifiers.alt)
        {
            if resp.drag_started_by(PointerButton::Primary) {
                if !self.interaction.tool().is_active()
                    && !self.interaction.tool().awaiting_confirm()
                {
                    if let Some(pointer) =
                        ctx.input(|i| i.pointer.press_origin()).and_then(pointer_at)
                    {
                        if let Some(r) = pointer.ray() {
                            ray = r;
                        }
                        let doc = design_options::view_doc(&self.session, &self.options);
                        snap_res = self.interaction.press_snap(doc, &pointer);
                    }
                    press_pick = true;
                }
                self.interaction.tool_mut().set_held(true);
            } else if resp.drag_stopped_by(PointerButton::Primary) && self.interaction.tool().held()
            {
                self.interaction.tool_mut().set_held(false);
                release_pick = true;
            }
        }
        let typed_at_release = release_pick && !self.vcb.trim().is_empty();
        let mut event = ToolEvent::None;
        let (mut double_clicked, mut exit_edit) = (None, false);
        let mut sub_op: Option<(SubOp, Vec<SubPick>)> = None;
        let sub_edit = self.sub_editing();
        let sub_hover = if self.interaction.tool().kind == ToolKind::Select && sub_edit.is_some() {
            self.sub_under(snap_res)
        } else {
            None
        };
        self.interaction.tool_mut().sub_hover = match (sub_edit, sub_hover) {
            (Some(e), Some(p)) => Some(crate::tools::sub::name_in(self.doc(), e, p)),
            _ => None,
        };
        let editing_form = self.editing_form();
        let acted = press_pick
            || release_pick
            || raw_double
            || resp.clicked_by(PointerButton::Primary)
            || resp.double_clicked_by(PointerButton::Primary);
        let (typed_ghost, hover_face, rubber, section_live, marks, arrow, refusal) = {
            let (tool, selection, sub) = self.interaction.tool_parts_mut();
            let tctx = ToolCtx {
                doc: design_options::view_doc(&self.session, &self.options),
                snap: snap_res,
                ray,
                selection,
                level,
                copy,
                near_first_px: near_first,
                material: self.material,
                editing: editing_form,
                sub,
                connector,
                frame: axes,
            };
            tool.track(&tctx);
            let under = under_raw;
            if double_click {
                double_clicked = under;
            } else if !primary_free || orienting {
                // An edit handle or an *Orient to a Plane* pick has the
                // pointer.
            } else if resp.double_clicked_by(PointerButton::Primary)
                || (tool.kind.has_methods() && raw_double)
            {
                event = tool.double_click(&tctx);
            } else if let (ToolKind::Select, Some(_), true) =
                (tool.kind, sub_edit, resp.clicked_by(PointerButton::Primary))
            {
                // Click picks, Ctrl adds, Shift toggles, Ctrl+Shift removes
                // (ADR 0030 amendment 1 §3).
                match sub_hover {
                    Some(p) => sub_op = Some((SubOp::from_mods(copy, shift), vec![p])),
                    None if copy || shift => {}
                    None => exit_edit = true,
                }
            } else if press_pick || (release_pick && !typed_at_release) {
                event = tool.click(&tctx, shift);
                if release_pick && matches!(event, ToolEvent::None) && tool.awaiting_confirm() {
                    event = tool.confirm(&tctx);
                }
            } else if release_pick {
                // The typed value is applied below, after this frame's picks.
            } else if resp.clicked_by(PointerButton::Primary) && !ctx.input(|i| i.modifiers.alt) {
                // Fields typed but not entered (`*3 s=1200`) apply to the click.
                if tool.take_typed_fields(&self.vcb, &tctx) {
                    self.vcb.clear();
                }
                event = tool.click(&tctx, shift);
            }
            (
                tool.typed_preview(&self.vcb, &tctx),
                tool.hover_face(&tctx),
                tool.rubber_band(&tctx),
                tool.section_preview(&tctx),
                {
                    let mut m = tool.marks(&tctx);
                    if let (Some(e), Some(p)) = (sub_edit, sub_hover) {
                        if !sub.contains(&p) {
                            m.extend(
                                crate::tools::sub::marks(tctx.doc, e, p)
                                    .into_iter()
                                    .map(|k| (k, false)),
                            );
                        }
                    }
                    m
                },
                tool.align_arrow(&tctx),
                tool.refusal(&tctx),
            )
        };
        // A pick changed the tool: its ghost comes from the pointer again.
        if acted || !matches!(event, ToolEvent::None) {
            if let Some(pointer) = hover.and_then(pointer_at) {
                preview = self.send_pointer(pointer).1;
            }
        }
        let preview_cmd = typed_ghost.or(preview);
        // While editing, only the edited element (or the type's instances)
        // can be picked.
        if self.interaction.editing().is_some() {
            event = match event {
                ToolEvent::Select(SelectOp::Set(v)) => {
                    let v: Vec<ElementId> = v
                        .into_iter()
                        .filter(|e| super::type_edit::editable(self, *e))
                        .collect();
                    if v.is_empty() {
                        ToolEvent::None
                    } else {
                        ToolEvent::Select(SelectOp::Set(v))
                    }
                }
                ToolEvent::Select(SelectOp::Toggle(e)) if !super::type_edit::editable(self, e) => {
                    ToolEvent::None
                }
                other => other,
            };
        }
        if typed_at_release {
            self.apply_vcb();
        }
        if ctx.input(|i| i.key_pressed(Key::Enter)) && !ctx.egui_wants_keyboard_input() {
            if self.interaction.tool().is_active()
                || self.interaction.tool().kind.is_chain()
                || !self.vcb.is_empty()
            {
                self.apply_vcb();
            } else if !self.command_active() && self.interaction.editing().is_some() {
                self.finish_current();
            }
        }
        if !matches!(event, ToolEvent::None)
            || (primary_free && resp.clicked_by(PointerButton::Primary))
        {
            let locks = self.interaction.locks_mut();
            locks.axis = None;
            locks.edge = None;
        }
        match (double_clicked, sub_edit) {
            // In editing, a double-click on a face picks it with its edges,
            // a triple-click everything connected (SketchUp).
            (Some(e), Some(edited)) if e == edited => {
                let triple = ctx.input(|i| i.pointer.button_triple_clicked(PointerButton::Primary));
                let picks = if triple {
                    crate::tools::sub::all(self.doc(), e)
                } else {
                    match snap_res.and_then(|s| s.face) {
                        Some(f) => crate::tools::sub::face_with_edges(self.doc(), e, f),
                        None => Vec::new(),
                    }
                };
                if !picks.is_empty() {
                    sub_op = Some((SubOp::from_mods(copy, shift), picks));
                }
            }
            (Some(e), _) => super::type_edit::on_double_click(self, e),
            _ => {}
        }
        if exit_edit {
            // A click off the edited element clears its sub-selection; Esc
            // or Finish leaves editing (Revit Edit Group).
            self.interaction.sub_selection_mut().clear();
        }
        if let (Some((op, picks)), Some(e)) = (sub_op, self.sub_editing()) {
            let picks = crate::tools::sub::expand(self.doc(), e, &picks);
            crate::tools::sub::apply(self.interaction.sub_selection_mut(), op, &picks);
        }
        match event {
            ToolEvent::Commit(c) => {
                if self.run(c) {
                    self.command_finished();
                }
            }
            ToolEvent::Amend(c) => self.amend_last(*c),
            ToolEvent::CommitAll(cmds) => {
                if self.run_all(cmds) {
                    self.command_finished();
                }
            }
            ToolEvent::Select(op) => {
                let (ids, op) = match op {
                    SelectOp::Set(v) => (v, SelectionOp::Set),
                    SelectOp::Toggle(e) => (vec![e], SelectionOp::Toggle),
                    SelectOp::Clear => (Vec::new(), SelectionOp::Clear),
                };
                self.interact(Input::Select {
                    ids,
                    op,
                    from: SelectFrom::Viewport,
                });
            }
            ToolEvent::Message(m) => self.say(m, false),
            ToolEvent::SetMaterial(m) => {
                self.material = Some(m);
                let name = self.doc().get(m).map(|e| e.label()).unwrap_or_default();
                self.say(format!("Paint: sampled {name}"), false);
            }
            ToolEvent::Section(p) => {
                self.set_section(Some(p));
                self.command_finished();
            }
            ToolEvent::Axes(f) => {
                self.set_axes(f);
                self.say("Axes set for this view".to_string(), false);
                self.command_finished();
            }
            ToolEvent::None => {}
        }

        // Document to display: the committed one (as seen in the view
        // phase when phased cuts differ, M5-23.6, with demolished parts,
        // M5-23.10), or the tool preview.
        let mut display = match self.phase_cut_display() {
            Some(shown) => {
                phases::mark_parts(&shown.parts, &mut self.scene.hidden, &mut self.scene.phase);
                shown.doc
            }
            None => self.doc().clone(),
        };
        let mut preview_err = refusal;
        let mut ghosted = false;
        if let Some(cmd) = preview_cmd {
            match self.preview_here(&cmd) {
                Ok((d, _)) if self.interaction.tool().ghosts_preview() => {
                    let base = self.doc().clone();
                    self.ghost.show(&base, d);
                    ghosted = true;
                }
                Ok((d, _)) => display = d,
                Err(f) => preview_err = Some(failure_text(&f)),
            }
        }
        if !ghosted {
            self.ghost.clear();
        }
        self.ghost.marks.clone_from(&marks);
        self.scene.section = section_live
            .or(self.section_drag_preview())
            .or(self.shown_section())
            .map(|p| (p.point, p.normal));
        self.scene.section_box = self.section_box_preview().or(self.shown_section_box());
        self.scene.hidden_line = self.hidden_line;
        self.scene.layers_in_cut =
            self.view_detail_level() != ferro_core::model::view::DetailLevel::Coarse;
        // Ghosting while something is edited (Type editing, ADR 0010 §8).
        if self.interaction.editing().is_some() {
            let ghost: std::collections::HashMap<ElementId, f32> = display
                .elements()
                .filter_map(|e| super::type_edit::ghost_alpha(self, e.id).map(|a| (e.id, a)))
                .collect();
            self.scene.ghost = ghost;
        } else if !self.scene.revealed.is_empty() || self.revealing() {
            let revealed = &self.scene.revealed;
            self.scene.ghost = display
                .elements()
                .filter(|e| !revealed.contains(&e.id))
                .map(|e| (e.id, crate::scene::REVEAL_GHOST))
                .collect();
        } else if !self.scene.ghost.is_empty() {
            self.scene.ghost.clear();
        }
        // Type editing tints the edited type's instances like the selection;
        // the edited element itself is emphasised more strongly.
        let emphasis = super::type_edit::emphasized(self);
        if self.scene.emphasis != emphasis {
            self.scene.emphasis = emphasis;
        }
        let tinted = super::type_edit::highlighted(self);
        let detail = self.view_detail_level();
        self.scene.detail = detail;
        if self.scene.kernel.is_none() {
            self.scene.kernel = self.session.kernel().cloned();
        }
        self.scene.symbolic_view = self.symbolic_view();
        if self.scene.symbolic_view.is_some() {
            let kernel = self.session.kernel().cloned();
            self.scene
                .symbolic
                .sync(&display, detail, kernel.as_deref());
        }
        self.scene.update(
            &display,
            origin,
            tinted.as_ref().unwrap_or(self.interaction.selection()),
        );

        // Overlays: hovered face, rubber band, snap marker, grid.
        let rel = |p: Point3| {
            let v = p - origin;
            [v.x as f32, v.y as f32, v.z as f32]
        };
        let mut otris: Vec<Vertex> = Vec::new();
        let eye = cam.eye();
        let forward = (cam.target - eye)
            .normalize()
            .map(|u| u.as_vec())
            .unwrap_or(ferro_core::Vec3::Y);
        let mut olines: Vec<Vertex> = match self.shown_crop() {
            Some((f, r)) => super::section_grip::clip_lines(
                &self.scene.cut,
                &super::section_grip::crop_clip(&f, &r, origin),
            ),
            None => self.scene.cut.clone(),
        };
        for (a, b, c) in &scene_text.lines {
            olines.push(line_vertex(rel(*a), *c));
            olines.push(line_vertex(rel(*b), *c));
        }
        olines.extend(scene::grid_lines(
            origin,
            &axes.unwrap_or(ferro_core::geom::Plane::XY),
            cam.target,
            (cam.distance * 1.2).clamp(10_000.0, 500_000.0),
            eye,
            forward,
            (cam.distance * 0.01).max(50.0),
        ));
        // Show Work Plane (ADR 0037 §1): the active view's work plane grid.
        if self.show_work_plane() {
            if let Some(plane) =
                ferro_scene::work_plane::view_work_plane(self.doc(), self.active_view())
            {
                let far = (cam.distance * 20.0).clamp(50_000.0, 2_000_000.0);
                olines.extend(scene::work_plane_lines(&plane, &fc, far));
            }
        }
        // Planar mode (ADR 0012 §3): the fixed plane, translucent, around
        // the picks.
        if let Some(pl) = self.interaction.tool().planar() {
            let loc: Vec<ferro_core::Point2> = self
                .interaction
                .tool()
                .picks()
                .iter()
                .map(|p| pl.to_local(p.point))
                .collect();
            let (mut lo, mut hi) = (loc[0], loc[0]);
            for q in &loc {
                lo = ferro_core::Point2::new(lo.x.min(q.x), lo.y.min(q.y));
                hi = ferro_core::Point2::new(hi.x.max(q.x), hi.y.max(q.y));
            }
            let pad = ((hi - lo).length() * 0.15).max(300.0);
            let c = |x: f64, y: f64| pl.to_world(ferro_core::Point2::new(x, y));
            let quad = [
                c(lo.x - pad, lo.y - pad),
                c(hi.x + pad, lo.y - pad),
                c(hi.x + pad, hi.y + pad),
                c(lo.x - pad, hi.y + pad),
            ];
            let n = pl.normal().as_vec();
            for i in [0, 1, 2, 0, 2, 3] {
                otris.push(Vertex {
                    pos: rel(quad[i]),
                    normal: [n.x as f32, n.y as f32, n.z as f32],
                    color: [0.95, 0.55, 0.15, 0.18],
                });
            }
        }
        let (gt, gl) = self.ghost.vertices(rel);
        otris.extend(gt);
        olines.extend(gl);
        let mark_faces = marks.iter().filter_map(|(m, picked)| match m {
            RefMark::Face(e, f) => Some(((*e, *f), if *picked { 0.5 } else { 0.35 })),
            _ => None,
        });
        for ((e, f), alpha) in hover_face.map(|h| (h, 0.35)).into_iter().chain(mark_faces) {
            if let Some(m) = self.scene.mesh(e) {
                for t in scene::face_triangles(&m, f) {
                    let n = (t[1] - t[0])
                        .cross(t[2] - t[0])
                        .normalize()
                        .map(|u| u.as_vec())
                        .unwrap_or_default();
                    for p in t {
                        let q = p + n * 2.0;
                        otris.push(Vertex {
                            pos: rel(q),
                            normal: [n.x as f32, n.y as f32, n.z as f32],
                            color: [0.20, 0.45, 0.95, alpha],
                        });
                    }
                }
            }
        }
        if let Some(e) = self.sub_editing() {
            let sel = [0.18f32, 0.45, 0.95];
            if let Some(g) = display.get(e).and_then(|x| x.geometry()) {
                for p in self.interaction.sub_selection() {
                    match p {
                        SubPick::Face(f) => {
                            if let Some(m) = self.scene.mesh(e) {
                                for t in scene::face_triangles(&m, *f) {
                                    let n = (t[1] - t[0])
                                        .cross(t[2] - t[0])
                                        .normalize()
                                        .map(|u| u.as_vec())
                                        .unwrap_or_default();
                                    for q in t {
                                        otris.push(Vertex {
                                            pos: rel(q + n * 2.0),
                                            normal: [n.x as f32, n.y as f32, n.z as f32],
                                            color: [sel[0], sel[1], sel[2], 0.45],
                                        });
                                    }
                                }
                            }
                        }
                        SubPick::Edge(x) => {
                            if let Some((_, a, b)) = g.edges().find(|(id, _, _)| id == x) {
                                olines.push(line_vertex(rel(a), [sel[0], sel[1], sel[2], 1.0]));
                                olines.push(line_vertex(rel(b), [sel[0], sel[1], sel[2], 1.0]));
                            }
                        }
                        SubPick::Vertex(_) => {}
                    }
                }
            }
        }
        for (a, b) in rubber {
            olines.push(line_vertex(rel(a), [0.05, 0.05, 0.05, 1.0]));
            olines.push(line_vertex(rel(b), [0.05, 0.05, 0.05, 1.0]));
        }
        // The section plane's rectangle and the section box's edges, in
        // the scene so the model hides what is behind them.
        for (t, color) in &self.section_grip.scene_tris {
            let n = (t[1] - t[0])
                .cross(t[2] - t[0])
                .normalize()
                .map(|u| u.as_vec())
                .unwrap_or_default();
            for p in t {
                otris.push(Vertex {
                    pos: rel(*p),
                    normal: [n.x as f32, n.y as f32, n.z as f32],
                    color: *color,
                });
            }
        }
        for (a, b, color) in &self.section_grip.scene_lines {
            olines.push(line_vertex(rel(*a), *color));
            olines.push(line_vertex(rel(*b), *color));
        }
        // Open MEP connectors: a cross with a screen minimum.
        olines.extend(self.scene.open_connector_lines(&fc));
        // The edited element's outline, depth-tested like the model.
        for id in &self.scene.emphasis {
            let Some((r, m)) = self.scene.drawn_mesh(*id) else {
                continue;
            };
            let off = r.offset;
            otris.extend(scene::wide_lines(
                m.edges.iter().map(|[a, b]| (*a + off, *b + off)),
                &fc,
                scene::EMPHASIS_OUTLINE_WIDTH,
                scene::EMPHASIS_OUTLINE,
            ));
        }

        let text_tris: Vec<crate::render::TextVertex> = scene_text
            .quads
            .iter()
            .map(|(p, uv, color)| crate::render::TextVertex {
                pos: rel(*p),
                uv: *uv,
                color: *color,
            })
            .collect();
        let glyphs = scene_text.atlas;

        // Render offscreen and show as an image.
        let size = [
            (rect.width() * ppp).round().max(1.0) as u32,
            (rect.height() * ppp).round().max(1.0) as u32,
        ];
        let crop = self
            .shown_crop()
            .map(|(f, r)| super::section_grip::crop_clip(&f, &r, origin));
        if let Some(rs) = frame.wgpu_render_state() {
            let r = self
                .renderer
                .get_or_insert_with(|| Renderer::new(&rs.device));
            let recreated = r.render(
                &rs.device,
                &rs.queue,
                size,
                &FrameData {
                    view_proj: fc.view_proj,
                    eye: rel(eye),
                    scene_version: self.scene.version,
                    scene_tris: &self.scene.tris,
                    scene_lines: &self.scene.lines,
                    scene_translucent_from: u32::try_from(self.scene.translucent_from)
                        .unwrap_or(u32::MAX),
                    selection_version: self.scene.selection_version,
                    selection_tris: &self.scene.selection_tris,
                    selection_lines: &self.scene.selection_lines,
                    overlay_tris: &otris,
                    xray: self.scene.xray,
                    clip: self.scene.section.map(|(p, n)| {
                        let n = n.as_vec();
                        [n.x as f32, n.y as f32, n.z as f32, n.dot(p - origin) as f32]
                    }),
                    clip_box: self.scene.section_box.map(|b| (rel(b.min), rel(b.max))),
                    crop,
                    hidden_line: self.hidden_line,
                    overlay_lines: &olines,
                    text_tris: &text_tris,
                    glyphs: glyphs
                        .as_ref()
                        .map(|(v, size, rgba)| crate::render::GlyphAtlas {
                            version: *v,
                            size: *size,
                            rgba,
                        }),
                    clear: [0.93, 0.94, 0.96],
                },
            );
            if let Some(view) = r.output_view() {
                let mut egui_r = rs.renderer.write();
                match self.texture {
                    Some(id) if recreated => egui_r.update_egui_texture_from_wgpu_texture(
                        &rs.device,
                        view,
                        wgpu::FilterMode::Linear,
                        id,
                    ),
                    Some(_) => {}
                    None => {
                        self.texture = Some(egui_r.register_native_texture(
                            &rs.device,
                            view,
                            wgpu::FilterMode::Linear,
                        ))
                    }
                }
            }
        }
        let painter = ui.painter_at(rect);
        if let Some(id) = self.texture {
            painter.set(
                image_slot,
                egui::Shape::image(
                    id,
                    rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                ),
            );
        } else {
            painter.set(
                image_slot,
                egui::Shape::rect_filled(rect, 0.0, Color32::from_gray(235)),
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "GPU renderer unavailable",
                egui::FontId::proportional(16.0),
                Color32::DARK_RED,
            );
        }

        if let Some((r, window)) = sel_rect {
            let (fill, stroke) = if window {
                (
                    Color32::from_rgba_unmultiplied(40, 90, 220, 30),
                    Color32::from_rgb(40, 90, 220),
                )
            } else {
                (
                    Color32::from_rgba_unmultiplied(40, 170, 80, 30),
                    Color32::from_rgb(40, 150, 70),
                )
            };
            painter.rect_filled(r, 0.0, fill);
            if window {
                painter.rect_stroke(
                    r,
                    0.0,
                    egui::Stroke::new(1.0, stroke),
                    egui::StrokeKind::Inside,
                );
            } else {
                for (a, b) in [
                    (r.left_top(), r.right_top()),
                    (r.right_top(), r.right_bottom()),
                    (r.right_bottom(), r.left_bottom()),
                    (r.left_bottom(), r.left_top()),
                ] {
                    painter.extend(egui::Shape::dashed_line(
                        &[a, b],
                        egui::Stroke::new(1.0, stroke),
                        6.0,
                        4.0,
                    ));
                }
            }
        }

        // Snap marker and label (screen space).
        if let Some(s) = snap_res {
            if let Some(p) = fc.project(s.point) {
                let p = Pos2::new(p[0], p[1]);
                let (color, label) = match s.kind {
                    SnapKind::Endpoint | SnapKind::Origin => (Color32::from_rgb(20, 160, 60), true),
                    SnapKind::Midpoint => (Color32::from_rgb(0, 170, 200), true),
                    SnapKind::OnEdge => (Color32::from_rgb(200, 30, 30), true),
                    SnapKind::OnAxis(ferro_snap::Axis::X) => (Color32::from_rgb(220, 40, 40), true),
                    SnapKind::OnAxis(ferro_snap::Axis::Y) => (Color32::from_rgb(40, 160, 60), true),
                    SnapKind::OnAxis(ferro_snap::Axis::Z) => (Color32::from_rgb(40, 80, 220), true),
                    SnapKind::Parallel | SnapKind::Perpendicular => {
                        (Color32::from_rgb(200, 40, 200), true)
                    }
                    SnapKind::OnFace => (Color32::from_rgb(40, 60, 200), false),
                    SnapKind::Ground => (Color32::GRAY, false),
                    SnapKind::Intersection => (Color32::from_rgb(20, 160, 60), true),
                    SnapKind::ReferencePoint | SnapKind::OnReferenceLine => {
                        (Color32::from_rgb(120, 120, 120), true)
                    }
                    SnapKind::Center | SnapKind::Quadrant | SnapKind::Knot => {
                        (Color32::from_rgb(0, 170, 200), true)
                    }
                    SnapKind::Tangent | SnapKind::PerpendicularFoot => {
                        (Color32::from_rgb(200, 40, 200), true)
                    }
                };
                painter.circle_stroke(p, 5.0, egui::Stroke::new(2.0, color));
                // A hot MEP connector writes its own "Connector" label at
                // the same spot; the snap's would overprint it.
                if label && self.interaction.tool().kind != ToolKind::Select && connector.is_none()
                {
                    painter.text(
                        p + Vec2::new(10.0, -14.0),
                        egui::Align2::LEFT_BOTTOM,
                        s.kind.label(),
                        egui::FontId::proportional(13.0),
                        color,
                    );
                }
            }
        }
        // Live measurement near the cursor while a tool is active.
        if let Some(p) = hover {
            let m = {
                let tctx = ToolCtx {
                    doc: self.doc(),
                    snap: snap_res,
                    ray,
                    selection: self.interaction.selection(),
                    level,
                    copy,
                    near_first_px: near_first,
                    material: self.material,
                    editing: self.editing_form(),
                    sub: self.interaction.sub_selection(),
                    connector,
                    frame: axes,
                };
                self.interaction.tool().measurement(&tctx)
            };
            let shown = if self.vcb.is_empty() {
                m
            } else {
                format!("{} ⏎", self.vcb)
            };
            if self.interaction.tool().is_active() && !shown.is_empty() {
                painter.text(
                    p + Vec2::new(14.0, 10.0),
                    egui::Align2::LEFT_TOP,
                    shown,
                    egui::FontId::monospace(13.0),
                    Color32::from_gray(30),
                );
            }
        }
        draw_marks(&painter, &fc, &marks, arrow);
        self.connector_glyphs(&painter, &fc, connector);
        self.finish_button(ui, rect, &fc);
        self.pinned_markers(&painter, rect, &fc);
        self.wall_end_handles(&painter, &fc);
        resp.context_menu(|ui| {
            if self.command_active() {
                if self.interaction.tool().kind.is_chain()
                    && self.interaction.tool().is_active()
                    && ui.button("Finish").clicked()
                {
                    self.vcb.clear();
                    self.apply_vcb();
                    ui.close();
                }
                if ui.button("Cancel (Esc)").clicked() {
                    self.end_command();
                    ui.close();
                }
                return;
            }
            if self.sub_editing().is_some() {
                use crate::tools::sub::SubKind;
                for (k, label) in [
                    (SubKind::Face, "Select faces"),
                    (SubKind::Edge, "Select edges"),
                    (SubKind::Corner, "Select corners"),
                ] {
                    if ui.button(label).clicked() {
                        self.select_sub_kind(k);
                        ui.close();
                    }
                }
                ui.separator();
            }
            self.pin_menu(ui);
            self.join_menu(ui);
        });
        if let Some(e) = preview_err {
            painter.text(
                rect.left_bottom() + Vec2::new(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                e,
                egui::FontId::proportional(13.0),
                Color32::from_rgb(200, 40, 40),
            );
        }
        if let Some(e) = self.sub_editing() {
            if let Some(g) = self.doc().get(e).and_then(|x| x.geometry()) {
                for p in self.interaction.sub_selection() {
                    if let SubPick::Vertex(v) = p {
                        if let Some(q) = g.point(*v).and_then(|q| fc.project(q)) {
                            painter.circle_filled(
                                Pos2::new(q[0], q[1]),
                                4.0,
                                Color32::from_rgb(40, 90, 220),
                            );
                        }
                    }
                }
            }
        }
        // Workspace and view distance, bottom right (the View Cube owns
        // the top right).
        painter.text(
            rect.right_bottom() + Vec2::new(-10.0, -8.0),
            egui::Align2::RIGHT_BOTTOM,
            format!(
                "{}  ·  {} view",
                self.workspace.label(),
                units::length(&self.doc().project().settings.units, self.camera.distance)
            ),
            egui::FontId::proportional(12.0),
            Color32::from_gray(90),
        );

        super::type_edit::banner(self, ui, rect);
        self.camera_tool_marks(&ctx, &painter);
        self.command_prompt(&painter, rect);
        super::view_cube::view_cube(self, ui, rect);

        if self.interaction.tool().is_active() || resp.hovered() {
            ctx.request_repaint();
        }
    }

    /// `true` when `e` is an MEP element drawn as its single line (coarse
    /// detail level), so its body is not on screen.
    fn coarse_body(&self, e: Option<ElementId>) -> bool {
        self.scene.detail == DetailLevel::Coarse
            && e.and_then(|e| self.scene.scene.record(e))
                .is_some_and(|r| r.mep.is_some())
    }

    /// Screen shapes of the MEP single lines drawn at the coarse detail
    /// level (ADR 0019 §7.1): the Select tool picks the line, and window
    /// selection tests it, instead of the body it replaces.
    fn coarse_mep_hits(&self, fc: &FrameCamera) -> Vec<OverlayHit> {
        if self.scene.detail != DetailLevel::Coarse {
            return Vec::new();
        }
        let whole = |s: [f32; 2], q: Point3| {
            fc.project(q)
                .is_some_and(|t| (t[0] - s[0]).abs() < 0.5 && (t[1] - s[1]).abs() < 0.5)
        };
        let mut out = Vec::new();
        for r in self.scene.scene.records() {
            let Some(p) = r.mep else { continue };
            if self.scene.hidden.contains(&r.element) {
                continue;
            }
            let Some(m) = self.scene.scene.shared_mesh(p.coarse.mesh) else {
                continue;
            };
            let mut hit = OverlayHit::new(r.element, false);
            for [a, b] in &m.edges {
                let (a, b) = (*a + p.coarse.offset, *b + p.coarse.offset);
                match fc.clip_segment(a, b, 0.0) {
                    Some([sa, sb]) => {
                        hit.clipped |= !(whole(sa, a) && whole(sb, b));
                        hit.segments
                            .push([Pos2::new(sa[0], sa[1]), Pos2::new(sb[0], sb[1])]);
                    }
                    None => hit.clipped = true,
                }
            }
            if !hit.is_empty() {
                out.push(hit);
            }
        }
        out
    }

    /// Send the pointer to `Interaction` (ADR 0038 §5): it snaps, applies
    /// the locks and tracks the tool. The hover it leaves, and the ghost.
    fn send_pointer(&mut self, pointer: Pointer) -> (Option<Hover>, Option<AnyCommand>) {
        let doc = design_options::view_doc(&self.session, &self.options);
        let out = self.interaction.input(doc, Input::Pointer(pointer));
        (self.interaction.hover().copied(), out.preview)
    }

    /// The open connectors of the committed document (cached).
    fn connectors_now(&mut self) -> &ferro_snap::connector::ConnectorScene {
        let stale = match &self.connector_scene {
            Some((d, _)) => !scene::same_doc(d, self.doc()),
            None => true,
        };
        if stale {
            let c = ferro_snap::connector::ConnectorScene::from_document(self.doc(), &[]);
            self.connector_scene = Some((self.doc().clone(), c));
        }
        match &self.connector_scene {
            Some((_, c)) => c,
            None => no_connectors(),
        }
    }

    /// `+` glyphs on the open connectors of the running MEP tool's domain,
    /// the one under the cursor ringed (ADR 0019 §12, Revit).
    fn connector_glyphs(
        &mut self,
        painter: &egui::Painter,
        fc: &FrameCamera,
        hot: Option<ferro_snap::connector::OpenConnector>,
    ) {
        let Some(t) = crate::tools::MepTool::of(self.interaction.tool().kind) else {
            return;
        };
        let color = Color32::from_rgb(20, 120, 220);
        let pts: Vec<Pos2> = self
            .connectors_now()
            .of_domain(t.domain())
            .filter_map(|c| fc.project(c.point))
            .map(|q| Pos2::new(q[0], q[1]))
            .collect();
        for p in pts {
            let s = egui::Stroke::new(1.6, color);
            painter.line_segment([p - Vec2::new(5.0, 0.0), p + Vec2::new(5.0, 0.0)], s);
            painter.line_segment([p - Vec2::new(0.0, 5.0), p + Vec2::new(0.0, 5.0)], s);
        }
        if let Some(q) = hot.and_then(|c| fc.project(c.point)) {
            let p = Pos2::new(q[0], q[1]);
            painter.circle_stroke(
                p,
                9.0,
                egui::Stroke::new(2.5, Color32::from_rgb(230, 120, 20)),
            );
            painter.text(
                p + Vec2::new(12.0, -12.0),
                egui::Align2::LEFT_BOTTOM,
                "Connector",
                egui::FontId::proportional(13.0),
                Color32::from_rgb(230, 120, 20),
            );
        }
    }

    /// The finish button (ADR 0012 §6): a ✓ about 24 px up and left of the
    /// last pick while a chain or element-pick method has enough picks.
    /// Left, because the snap label and the live measurement are drawn to
    /// the right of the cursor, which sits on the last pick after a click.
    fn finish_button(&mut self, ui: &mut egui::Ui, rect: Rect, fc: &FrameCamera) {
        if !self.interaction.tool().can_finish() {
            return;
        }
        let Some(q) = self
            .interaction
            .tool()
            .picks()
            .last()
            .and_then(|p| fc.project(p.point))
        else {
            return;
        };
        let at = Pos2::new(q[0] - 24.0, q[1] - 24.0)
            .clamp(rect.min + Vec2::splat(14.0), rect.max - Vec2::splat(14.0));
        let r = Rect::from_center_size(at, Vec2::splat(24.0));
        let theme = crate::theme::of_painter(ui.painter());
        let b = egui::Button::new(egui::RichText::new("✓").strong().color(theme.accent));
        if ui
            .put(r, b)
            .on_hover_text("Finish (double-click, or Enter)")
            .clicked()
        {
            self.vcb.clear();
            self.apply_vcb();
        }
    }

    /// The running camera tool takes the viewport's primary button
    /// (ADR 0030 §8): Zoom Window, Position Camera, Walk, Look Around.
    /// `true` while one runs, so tools and picking ignore the pointer.
    fn camera_tool_input(
        &mut self,
        ctx: &egui::Context,
        resp: &egui::Response,
        rect: Rect,
    ) -> bool {
        let Some(tool) = self.camera_tools.tool else {
            return false;
        };
        let (pressed, released, down, pos, delta, dt, shift, run) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
                i.pointer.delta(),
                f64::from(i.stable_dt.min(0.1)),
                i.modifiers.shift,
                i.modifiers.ctrl || i.modifiers.mac_cmd,
            )
        });
        if pressed && pos.is_some_and(|p| rect.contains(p)) {
            if let Some(p) = pos {
                let at = self.last_snap.map(|s| s.point);
                self.camera_tools.press = Some(([p.x, p.y], at));
            }
            super::view_cube::cancel_animation(ctx);
        }
        let press = self.camera_tools.press;
        let moved = |p: Pos2, a: [f32; 2]| (p - Pos2::new(a[0], a[1])).length() >= DRAG_MIN;
        match (tool, press, pos) {
            (CameraTool::ZoomWindow, Some((a, _)), Some(p)) if released && moved(p, a) => {
                let r = [rect.min.x, rect.min.y, rect.width(), rect.height()];
                let centre = [(a[0] + p.x) * 0.5, (a[1] + p.y) * 0.5];
                let ray = self.frame_camera(rect).ray(centre);
                // Built on demand: the snap cache now lives in `Interaction`.
                let skip: Vec<ElementId> = self.scene.hidden.iter().copied().collect();
                let focus = SnapScene::from_document(self.doc(), &skip)
                    .raycast(&ray)
                    .map(|(t, _)| ray.at(t));
                if self.camera.zoom_window(r, a, [p.x, p.y], focus) {
                    self.camera_tools.tool = None;
                }
            }
            (CameraTool::PositionCamera, Some((a, stand)), Some(p)) if released => match stand {
                Some(stand) => {
                    let look = if moved(p, a) {
                        self.last_snap.map(|s| s.point)
                    } else {
                        None
                    };
                    self.camera.position(stand + Vec3::Z * EYE_HEIGHT, look);
                    self.camera_tools.tool = Some(CameraTool::LookAround);
                }
                None => self.say("Click on the model or the ground to stand there", true),
            },
            (CameraTool::LookAround, Some(_), _) if down => {
                self.camera
                    .look_around(f64::from(delta.x), f64::from(delta.y));
            }
            (CameraTool::Walk, Some((a, _)), Some(p)) if down => {
                let off = p - Pos2::new(a[0], a[1]);
                if off.length() >= DRAG_MIN {
                    self.camera.parallel = false;
                    let k = WALK_MM_PER_POINT_S * dt * if run { WALK_RUN } else { 1.0 };
                    let (x, y) = (f64::from(off.x), f64::from(off.y));
                    if shift {
                        self.camera.walk(0.0, x * k, -y * k, 0.0);
                    } else {
                        self.camera
                            .walk(-y * k, 0.0, 0.0, -x * WALK_TURN_PER_POINT_S * dt);
                    }
                }
                ctx.request_repaint();
            }
            _ => {}
        }
        if released || !down {
            self.camera_tools.press = None;
        }
        if resp.hovered() {
            ctx.set_cursor_icon(match tool {
                CameraTool::ZoomWindow | CameraTool::PositionCamera => egui::CursorIcon::Crosshair,
                CameraTool::Walk => egui::CursorIcon::AllScroll,
                CameraTool::LookAround => egui::CursorIcon::Grab,
            });
        }
        true
    }

    /// What the running camera tool draws while the button is held: the
    /// Zoom Window rectangle, the Position Camera line, the Walk centre.
    fn camera_tool_marks(&self, ctx: &egui::Context, painter: &egui::Painter) {
        let (Some(tool), Some((a, _))) = (self.camera_tools.tool, self.camera_tools.press) else {
            return;
        };
        let Some(p) = ctx.input(|i| i.pointer.interact_pos()) else {
            return;
        };
        let theme = crate::theme::of_painter(painter);
        let a = Pos2::new(a[0], a[1]);
        let stroke = egui::Stroke::new(1.2, theme.accent);
        match tool {
            CameraTool::ZoomWindow => {
                let r = Rect::from_two_pos(a, p);
                painter.rect_filled(r, 0.0, theme.accent.gamma_multiply(0.08));
                painter.extend(egui::Shape::dashed_line(
                    &[
                        r.left_top(),
                        r.right_top(),
                        r.right_bottom(),
                        r.left_bottom(),
                        r.left_top(),
                    ],
                    stroke,
                    6.0,
                    4.0,
                ));
            }
            CameraTool::PositionCamera => {
                painter.circle_stroke(a, 4.0, stroke);
                painter.line_segment([a, p], stroke);
            }
            CameraTool::Walk => {
                painter.line_segment([a - Vec2::X * 6.0, a + Vec2::X * 6.0], stroke);
                painter.line_segment([a - Vec2::Y * 6.0, a + Vec2::Y * 6.0], stroke);
            }
            CameraTool::LookAround => {}
        }
    }

    /// The prompt at the top of the viewport while a command runs: what to
    /// do next and the keys that apply (below the editing banner, if any).
    fn command_prompt(&self, painter: &egui::Painter, rect: Rect) {
        let text = match self.camera_tools.tool {
            Some(t) => t.prompt().to_string(),
            None if self.command_active() => self.interaction.tool().prompt(),
            None => return,
        };
        let theme = crate::theme::of_painter(painter);
        let font = egui::FontId::proportional(13.0);
        let cube = super::view_cube::cube_box(rect, &self.settings.view_cube);
        let galley = painter.layout(text, font, theme.text, prompt_wrap(rect, cube));
        let size = galley.size() + Vec2::new(24.0, 12.0);
        let top = super::type_edit::banner_bottom(self, rect.top() + 10.0);
        let r = prompt_rect(rect, cube, top, size);
        painter.rect(
            r,
            egui::CornerRadius::same(6),
            theme.surface,
            egui::Stroke::new(1.0, theme.accent),
            egui::StrokeKind::Inside,
        );
        painter.galley(r.min + Vec2::new(12.0, 6.0), galley, theme.text);
    }
}

/// Wrap width of the command prompt in viewport `rect`: centred, it stays
/// clear of the View Cube's box `cube` on both sides (at least 160 points).
fn prompt_wrap(rect: Rect, cube: Rect) -> f32 {
    let side = rect.right() - cube.left() + 8.0;
    (rect.width() - 2.0 * side - 24.0).max(160.0)
}

/// The command prompt's rect of `size`, centred at `top`; moved below the
/// View Cube's box `cube` when the viewport is too narrow to clear it.
fn prompt_rect(rect: Rect, cube: Rect, top: f32, size: Vec2) -> Rect {
    let left = rect.center().x - size.x / 2.0;
    let r = Rect::from_min_size(Pos2::new(left, top), size);
    if r.intersects(cube.expand(4.0)) {
        Rect::from_min_size(Pos2::new(left, top.max(cube.bottom() + 6.0)), size)
    } else {
        r
    }
}

/// Accent of the Align / Mirror reference highlight.
const MARK: Color32 = Color32::from_rgb(40, 110, 240);
/// Colour of the Align motion arrow.
const ARROW: Color32 = Color32::from_rgb(230, 120, 20);

/// Picked (thick) and hovered (thinner) Align / Mirror references and the
/// Align motion arrow, in screen space so they read over the model.
/// A camera tool press that moves this far (points) is a drag.
const DRAG_MIN: f32 = 4.0;
/// Walk speed per point the pointer is off the press point, mm/s.
const WALK_MM_PER_POINT_S: f64 = 20.0;
/// Walk turn rate per point the pointer is off the press point, rad/s.
const WALK_TURN_PER_POINT_S: f64 = 0.01;
/// Walk speed factor with Ctrl (run).
const WALK_RUN: f64 = 3.0;

/// An empty connector scene, the fallback of `connectors_now`.
fn no_connectors() -> &'static ferro_snap::connector::ConnectorScene {
    static EMPTY: std::sync::OnceLock<ferro_snap::connector::ConnectorScene> =
        std::sync::OnceLock::new();
    EMPTY.get_or_init(Default::default)
}

fn draw_marks(
    painter: &egui::Painter,
    fc: &FrameCamera,
    marks: &[(RefMark, bool)],
    arrow: Option<(Point3, Point3)>,
) {
    let at = |p: Point3| fc.project(p).map(|q| Pos2::new(q[0], q[1]));
    for (m, picked) in marks {
        let w = if *picked { 4.5 } else { 3.0 };
        match m {
            RefMark::Edge(a, b) => {
                if let (Some(a), Some(b)) = (at(*a), at(*b)) {
                    painter.line_segment([a, b], egui::Stroke::new(w, MARK));
                }
            }
            RefMark::Point(p) => {
                if let Some(p) = at(*p) {
                    painter.circle_filled(p, w + 1.5, MARK);
                }
            }
            RefMark::Face(..) => {}
        }
    }
    if let Some((a, b)) = arrow {
        if let (Some(a), Some(b)) = (at(a), at(b)) {
            let d = b - a;
            if d.length() > 4.0 {
                let u = d.normalized();
                let side = Vec2::new(-u.y, u.x) * 5.0;
                let stroke = egui::Stroke::new(2.0, ARROW);
                painter.line_segment([a, b], stroke);
                painter.line_segment([b, b - u * 10.0 + side], stroke);
                painter.line_segment([b, b - u * 10.0 - side], stroke);
            }
        }
    }
}

impl FerroApp {
    /// Where the active view draws symbolic lines (ADR 0013 amendment
    /// *symbolic lines* §5); `None` in a 3D view.
    fn symbolic_view(&self) -> Option<ferro_scene::symbolic::SymbolicView> {
        let doc = self.session.doc();
        let e = doc.get(self.active_view()?)?;
        let elevation = ferro_core::model::generate::level_elevation(doc, e.level_id);
        ferro_scene::symbolic::SymbolicView::of(e.as_view()?, elevation)
    }

    /// Pick shapes of the symbolic lines drawn last frame: picking one
    /// picks its instance.
    fn symbolic_hits(&self, fc: &FrameCamera) -> Vec<OverlayHit> {
        let mut hits: Vec<OverlayHit> = Vec::new();
        for s in &self.scene.symbolic_segments {
            let Some([a, b]) = fc.clip_segment(s.a, s.b, 32.0) else {
                continue;
            };
            if hits.last().is_none_or(|h| h.element != s.element) {
                hits.push(OverlayHit::new(s.element, false));
            }
            if let Some(h) = hits.last_mut() {
                h.segments
                    .push([Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1])]);
            }
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_settings::ViewCubeSettings;
    use crate::ui::view_cube::cube_box;

    #[test]
    fn command_prompt_keeps_clear_of_the_view_cube() {
        // A wide viewport: the wrapped prompt sits beside the cube's box.
        let rect = Rect::from_min_size(Pos2::new(300.0, 200.0), Vec2::new(820.0, 600.0));
        let cube = cube_box(rect, &ViewCubeSettings::default());
        let wrap = prompt_wrap(rect, cube);
        let r = prompt_rect(rect, cube, rect.top() + 10.0, Vec2::new(wrap + 24.0, 30.0));
        assert!(!r.intersects(cube), "{r:?} vs {cube:?}");
        assert!((r.center().x - rect.center().x).abs() < 0.5);
        // A narrow one: the minimum width overlaps, so it moves below.
        let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 400.0));
        let cube = cube_box(narrow, &ViewCubeSettings::default());
        let wrap = prompt_wrap(narrow, cube);
        assert!((wrap - 160.0).abs() < 1e-3);
        let r = prompt_rect(narrow, cube, 10.0, Vec2::new(wrap + 24.0, 30.0));
        assert!(!r.intersects(cube) && r.top() > cube.bottom());
        // A small prompt clear of the box stays where it was asked.
        let r = prompt_rect(
            rect,
            cube_box(rect, &ViewCubeSettings::default()),
            210.0,
            Vec2::new(10.0, 10.0),
        );
        assert!((r.top() - 210.0).abs() < 1e-3);
    }
}

/// Headless runs of projection as view state (ADR 0028 §4). Ignored by
/// default like `ui::ux_tests` (they set `FERRO_HOME`); run with
/// `cargo test -p ferro-app ux_projection -- --ignored --test-threads=1`.
#[cfg(test)]
mod projection_tests {
    use crate::app::FerroApp;
    use crate::ui::registry::AppCommand;
    use eframe::egui::{self, Pos2, Rect, Vec2};
    use eframe::App as _;
    use ferro_core::model::{Projection, ViewCamera};
    use ferro_core::ops::view_commands::{CreateView, ViewTypeName};

    struct Harness {
        ctx: egui::Context,
        app: FerroApp,
        frame: eframe::Frame,
        time: f64,
        home: std::path::PathBuf,
    }

    impl Harness {
        fn new(tag: &str) -> Harness {
            let home =
                std::env::temp_dir().join(format!("ferro-ux-proj-{tag}-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&home);
            std::env::set_var("FERRO_HOME", &home);
            let ctx = egui::Context::default();
            let mut app = FerroApp::with_context(&ctx, None);
            app.new_document();
            let mut h = Harness {
                ctx,
                app,
                frame: eframe::Frame::_new_kittest(),
                time: 0.0,
                home,
            };
            h.frames(3);
            h
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.time += 0.05;
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                    time: Some(self.time),
                    ..Default::default()
                };
                let (app, frame) = (&mut self.app, &mut self.frame);
                let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
                out.textures_delta.clear();
            }
        }

        fn view_projection(&self) -> Option<Projection> {
            let v = self.app.active_view()?;
            Some(self.app.doc().get(v)?.as_view()?.camera.projection)
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    /// The toggle is one `set_view` of the view's projection: the camera
    /// keeps its target and distance, the view saves `parallel`, one undo
    /// brings perspective back. A new 3D view starts orthographic.
    #[test]
    #[ignore]
    fn ux_projection_toggle_is_one_view_change() {
        let mut h = Harness::new("toggle");
        assert!(!h.app.camera.parallel);
        let (target, distance) = (h.app.camera.target, h.app.camera.distance);
        let undo_before = h.app.undo_list().len();
        h.app.run_app_command(AppCommand::Parallel);
        h.frames(3);
        assert!(h.app.camera.parallel);
        assert!(h.app.camera.target.distance_to(target) < 1e-6);
        assert!((h.app.camera.distance - distance).abs() < 1e-6);
        assert_eq!(h.view_projection(), Some(Projection::Parallel));
        assert_eq!(h.app.undo_list().len(), undo_before + 1, "one undo step");
        h.app.undo();
        h.frames(3);
        assert!(!h.app.camera.parallel, "undo restores perspective");
        // New 3D view: orthographic.
        h.app.redo();
        h.frames(2);
        h.app.run_app_command(AppCommand::Parallel);
        h.frames(2);
        assert!(!h.app.camera.parallel);
        h.app.run_app_command(AppCommand::New3dView);
        h.frames(3);
        assert!(h.app.camera.parallel, "a new 3D view is orthographic");
        assert_eq!(h.view_projection(), Some(Projection::Parallel));
    }

    /// Plan views are orthographic only: the toggle is disabled with the
    /// reason and refuses, and nothing is written.
    #[test]
    #[ignore]
    fn ux_projection_plan_views_stay_orthographic() {
        let mut h = Harness::new("plan");
        let lv = ferro_core::AnyCommand::from_tool(
            "create_level",
            &serde_json::json!({"name": "L1", "elevation": 0}),
        )
        .expect("create_level");
        assert!(h.app.run(lv));
        let level = h.app.doc().levels().first().map(|e| e.id).expect("a level");
        let z = 0.0;
        let mut cmd = CreateView::view_3d("Plan", ViewCamera::plan(0.0, 0.0, z));
        cmd.view_type = ViewTypeName::PlanView;
        cmd.level = Some(level);
        cmd.view_range = Some(Box::default());
        assert!(h.app.run(cmd.into()));
        let plan = h
            .app
            .doc()
            .views()
            .iter()
            .find(|e| e.label() == "Plan")
            .map(|e| e.id)
            .expect("plan view");
        h.app.activate_view(plan);
        h.frames(3);
        assert!(h.app.camera.parallel);
        assert_eq!(
            AppCommand::Parallel.available(&h.app),
            Err(crate::app::views::ORTHOGRAPHIC_ONLY)
        );
        let undo_before = h.app.undo_list().len();
        assert!(!h.app.set_projection(false));
        h.frames(2);
        assert!(h.app.camera.parallel);
        assert_eq!(h.app.undo_list().len(), undo_before, "nothing written");
    }
}

/// Headless runs of the camera tools through the app's frames. Ignored by
/// default like `ui::ux_tests` (they set `FERRO_HOME`); run with
/// `cargo test -p ferro-app ux_camera -- --ignored --test-threads=1`.
#[cfg(test)]
mod camera_tool_tests {
    use crate::app::FerroApp;
    use crate::camera::{CameraTool, EYE_HEIGHT};
    use crate::ui::registry::AppCommand;
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
    use eframe::App as _;
    use ferro_core::{AnyCommand, Point3};
    use ferro_snap::Projector;
    use serde_json::json;

    struct Harness {
        ctx: egui::Context,
        app: FerroApp,
        frame: eframe::Frame,
        time: f64,
        home: std::path::PathBuf,
    }

    impl Harness {
        fn new(tag: &str) -> Harness {
            let home =
                std::env::temp_dir().join(format!("ferro-ux-cam-{tag}-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&home);
            std::env::set_var("FERRO_HOME", &home);
            let ctx = egui::Context::default();
            let mut app = FerroApp::with_context(&ctx, None);
            app.new_document();
            let mut h = Harness {
                ctx,
                app,
                frame: eframe::Frame::_new_kittest(),
                time: 0.0,
                home,
            };
            h.frames(3);
            h
        }

        fn step(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (app, frame) = (&mut self.app, &mut self.frame);
            let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
            out.textures_delta.clear();
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.step(vec![]);
            }
        }

        fn button(&mut self, p: Pos2, pressed: bool) {
            self.step(vec![Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }

        fn drag(&mut self, a: Pos2, b: Pos2, n: usize) {
            self.step(vec![Event::PointerMoved(a)]);
            self.button(a, true);
            for k in 1..=n {
                self.step(vec![Event::PointerMoved(a.lerp(b, k as f32 / n as f32))]);
            }
            self.button(b, false);
            self.frames(1);
        }

        fn click(&mut self, p: Pos2) {
            self.step(vec![Event::PointerMoved(p)]);
            self.button(p, true);
            self.button(p, false);
            self.frames(1);
        }

        fn key(&mut self, key: Key) {
            let ev = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.step(vec![ev(true), ev(false)]);
        }

        fn rect(&self) -> Rect {
            self.app.viewport_rect.expect("viewport")
        }

        fn screen(&self, p: Point3) -> Pos2 {
            let q = self
                .app
                .frame_camera(self.rect())
                .project(p)
                .expect("on screen");
            Pos2::new(q[0], q[1])
        }

        fn one_box(&mut self) {
            let c = AnyCommand::from_tool(
                "create_box",
                &json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 3000, "depth": 3000, "height": 3000}),
            )
            .expect("create_box");
            assert!(self.app.run(c));
            self.app.interaction.selection_mut().clear();
            self.frames(2);
        }
    }

    impl Drop for Harness {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home);
        }
    }

    /// Zoom Window: a dragged rectangle around the top of a box fills the
    /// view at the box's depth, nothing is window selected, the tool ends;
    /// Previous goes back to the view before it.
    #[test]
    #[ignore]
    fn ux_camera_zoom_window_then_previous() {
        let mut h = Harness::new("zoomwin");
        h.one_box();
        let before = h.app.camera.clone();
        h.frames(12);
        h.app
            .run_app_command(AppCommand::Camera(CameraTool::ZoomWindow));
        assert_eq!(h.app.camera_tools.tool, Some(CameraTool::ZoomWindow));
        let rect = h.rect();
        // Around the top of the box, off centre: the window centres it.
        let aim = Point3::new(1500.0, 1500.0, 3000.0);
        let c = h.screen(aim);
        let half = Vec2::new(rect.width() * 0.1, rect.height() * 0.1);
        // Where the window's right edge meets the box top's depth.
        let fc0 = h.app.frame_camera(rect);
        let edge_ray = fc0.ray([c.x + half.x, c.y]);
        let f = -before.axes().2;
        let t = (aim - edge_ray.origin).dot(f) / edge_ray.dir.as_vec().dot(f);
        let edge = edge_ray.at(t);
        h.drag(c - half, c + half, 6);
        assert!(
            h.app.interaction.selection().is_empty(),
            "the drag did not window-select"
        );
        assert_eq!(
            h.app.camera_tools.tool, None,
            "one zoom, then the tool ends"
        );
        assert!(h.app.camera.distance < before.distance * 0.2, "zoomed in");
        let q = h.screen(aim);
        assert!(
            (q - rect.center()).length() < 2.0,
            "{q:?} vs {:?}",
            rect.center()
        );
        // The window's width spans the view at the box top's depth.
        let q = h.screen(edge);
        assert!(
            (q.x - rect.right()).abs() < 3.0,
            "{q:?} vs {}",
            rect.right()
        );
        // Previous: back to where the zoom started.
        h.frames(12);
        assert!(AppCommand::PreviousView.available(&h.app).is_ok());
        h.app.run_app_command(AppCommand::PreviousView);
        h.frames(1);
        assert!(h.app.camera.same_view(&before));
    }

    /// Position Camera on the ground: eye 1600 mm above the click, level,
    /// then Look Around turns about the eye; Walk moves it level; Esc ends
    /// the camera tool and leaves the selection and the tool alone.
    #[test]
    #[ignore]
    fn ux_camera_position_look_around_walk_and_esc() {
        let mut h = Harness::new("position");
        h.one_box();
        h.app
            .run_app_command(AppCommand::Camera(CameraTool::PositionCamera));
        let ground = Point3::new(-4000.0, -4000.0, 0.0);
        let p = h.screen(ground);
        h.click(p);
        let eye = h.app.camera.eye();
        assert!((eye.z - EYE_HEIGHT).abs() < 1.0, "{eye:?}");
        assert!(h.app.camera.pitch.abs() < 1e-9);
        assert!(!h.app.camera.parallel);
        assert_eq!(h.app.camera_tools.tool, Some(CameraTool::LookAround));
        assert!(h.app.interaction.selection().is_empty());

        let c = h.rect().center();
        let yaw = h.app.camera.yaw;
        h.drag(c, c + Vec2::new(120.0, 0.0), 4);
        assert!(h.app.camera.yaw < yaw, "dragging right turns right");
        assert!(h.app.camera.eye().distance_to(eye) < 1e-6);

        h.app.run_app_command(AppCommand::Camera(CameraTool::Walk));
        let eye = h.app.camera.eye();
        let f = -h.app.camera.axes().2;
        h.step(vec![Event::PointerMoved(c)]);
        h.button(c, true);
        h.step(vec![Event::PointerMoved(c - Vec2::new(0.0, 100.0))]);
        h.frames(10);
        h.button(c - Vec2::new(0.0, 100.0), false);
        let moved = h.app.camera.eye() - eye;
        assert!(moved.dot(f) > 100.0, "walked ahead: {moved:?}");
        assert!(moved.z.abs() < 1e-6, "at the same eye height");

        h.key(Key::Escape);
        assert_eq!(h.app.camera_tools.tool, None);
        assert!(!h.app.command_active());
        // A drag now window-selects again (the Select tool has the pointer).
        h.app.camera = before_box_view();
        h.frames(2);
        let r = h.rect();
        h.drag(r.min + Vec2::splat(20.0), r.max - Vec2::splat(20.0), 4);
        assert!(
            !h.app.interaction.selection().is_empty(),
            "back to selecting"
        );
    }

    fn before_box_view() -> crate::camera::OrbitCamera {
        let mut cam = crate::camera::OrbitCamera::default();
        cam.zoom_extents(Some(ferro_core::BoundingBox3 {
            min: Point3::new(0.0, 0.0, 0.0),
            max: Point3::new(3000.0, 3000.0, 3000.0),
        }));
        cam
    }
}

/// Raster size (points) scene text is laid out at; its glyph quads are then
/// scaled to the text height in mm.
const SCENE_TEXT_POINTS: f32 = 48.0;

/// Scene text of one frame: glyph quads (model mm, atlas uv, colour), the
/// screen boxes for picking, and the glyph atlas when it changed (version,
/// size, RGBA pixels).
#[derive(Default)]
pub(crate) struct SceneText {
    pub quads: Vec<(Point3, [f32; 2], [f32; 4])>,
    pub hits: Vec<OverlayHit>,
    pub atlas: Option<(u64, [u32; 2], Vec<u8>)>,
    /// Tag frames on the text plane: segments (model mm) and colour.
    pub lines: Vec<(Point3, Point3, [f32; 4])>,
}

/// Padding (points at the raster size) between scene text and its tag
/// frame.
const SCENE_FRAME_PAD: f32 = 6.0;

/// The closed outline (block points) of tag frame `frame` around a block at
/// `top_left` of `size`, as the overlay draws it: a box, a circle or an
/// ellipse; empty for none.
pub(crate) fn frame_outline(
    frame: ferro_core::model::annotation_tag::TagFrame,
    top_left: Vec2,
    size: Vec2,
) -> Vec<Vec2> {
    use ferro_core::model::annotation_tag::TagFrame;
    let pad = Vec2::splat(SCENE_FRAME_PAD);
    let (a, b) = (top_left - pad, top_left + size + pad);
    let c = top_left + size * 0.5;
    let ring = |rx: f32, ry: f32| -> Vec<Vec2> {
        (0..=48)
            .map(|i| {
                let t = i as f32 / 48.0 * std::f32::consts::TAU;
                c + Vec2::new(rx * t.cos(), ry * t.sin())
            })
            .collect()
    };
    match frame {
        TagFrame::None => Vec::new(),
        TagFrame::Box => vec![a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y), a],
        TagFrame::Circle => {
            let r = (b - a).max_elem() * 0.5;
            ring(r, r)
        }
        TagFrame::Ellipse => {
            let r = (b - a) * 0.6;
            ring(r.x, r.y)
        }
    }
}

/// The model point of text-block point (`u`, `v`) (points, `v` down) on a
/// plane through `anchor` with unit axes `x_dir` and `up`, `k` mm per point.
pub(crate) fn plane_point(anchor: Point3, x_dir: Vec3, up: Vec3, k: f64, u: f32, v: f32) -> Point3 {
    anchor + x_dir * (f64::from(u) * k) - up * (f64::from(v) * k)
}

/// Offset (points) from the anchor to a galley's origin for `align`, and
/// the block's top-left corner relative to the anchor, as the overlay
/// places text.
fn block_offset(size: Vec2, align: ferro_core::model::text_note::TextAlign) -> (Vec2, Vec2) {
    use ferro_core::model::text_note::{HorizontalAlign, VerticalAlign};
    let dx = match align.horizontal {
        HorizontalAlign::Left => 0.0,
        HorizontalAlign::Center => size.x * 0.5,
        HorizontalAlign::Right => size.x,
    };
    let dy = match align.vertical {
        VerticalAlign::Top => 0.0,
        VerticalAlign::Middle => size.y * 0.5,
        VerticalAlign::Bottom => size.y,
    };
    // Rows of centred / right text already sit around x = 0, so only the
    // vertical offset moves the galley; the block's box starts at -dx.
    (Vec2::new(0.0, -dy), Vec2::new(-dx, -dy))
}

impl FerroApp {
    /// Scene text (ADR 0016 §8 wave 2) of the visible annotation: glyph
    /// quads on each text's plane for the 3D pass, plus their screen boxes
    /// for picking and scripts.
    fn scene_text(&mut self, ui: &egui::Ui, rect: Rect) -> SceneText {
        use ferro_core::model::text_note::TextFacing;
        let mut out = SceneText::default();
        let doc = self.doc();
        let records: Vec<_> = ferro_scene::annotation::annotation_records(doc)
            .into_iter()
            .filter(ferro_scene::annotation::is_scene_text)
            .collect();
        if records.is_empty() {
            return out;
        }
        let ctx = ui.ctx().clone();
        super::annotation_overlay::install_fonts(&ctx);
        let fc = self.frame_camera(rect);
        let theme = crate::theme::of_painter(ui.painter());
        let hidden = self.hidden_elements();
        let view = self.active_view();
        let mut key = std::collections::hash_map::DefaultHasher::new();
        for r in &records {
            if hidden.contains(&r.element) || r.view.is_some_and(|v| Some(v) != view) {
                continue;
            }
            let TextFacing::Plane { x_dir, up } = r.facing else {
                continue;
            };
            let (Some(x_dir), Some(up)) = (x_dir.normalize(), up.normalize()) else {
                continue;
            };
            let (x_dir, up) = (x_dir.as_vec(), up.as_vec());
            let c = if self.interaction.selection().contains(&r.element) {
                theme.primary
            } else {
                theme.text
            };
            let color = [
                f32::from(c.r()) / 255.0,
                f32::from(c.g()) / 255.0,
                f32::from(c.b()) / 255.0,
                f32::from(c.a()) / 255.0,
            ];
            let k = r.height.max(1e-6) / f64::from(SCENE_TEXT_POINTS);
            let mut hit = OverlayHit::new(r.element, false);
            for t in &r.texts {
                let galley = layout_scene_text(&ctx, r, t, c);
                let size = galley.size();
                let (origin, top_left) = block_offset(size, t.align);
                let atlas = ctx.fonts(|f| f.font_image_size());
                let (aw, ah) = (atlas[0].max(1) as f32, atlas[1].max(1) as f32);
                for placed in &galley.rows {
                    let mesh = &placed.row.visuals.mesh;
                    for tri in mesh.indices.chunks_exact(3) {
                        for &i in tri {
                            let Some(v) = mesh.vertices.get(i as usize) else {
                                continue;
                            };
                            let p = origin + placed.pos.to_vec2() + v.pos.to_vec2();
                            out.quads.push((
                                plane_point(t.anchor, x_dir, up, k, p.x, p.y),
                                [v.uv.x / aw, v.uv.y / ah],
                                color,
                            ));
                        }
                    }
                }
                let ring = frame_outline(r.frame, top_left, size);
                for w in ring.windows(2) {
                    out.lines.push((
                        plane_point(t.anchor, x_dir, up, k, w[0].x, w[0].y),
                        plane_point(t.anchor, x_dir, up, k, w[1].x, w[1].y),
                        color,
                    ));
                }
                // Screen box of the block's four corners, for picking.
                let corners = [
                    top_left,
                    top_left + Vec2::new(size.x, 0.0),
                    top_left + size,
                    top_left + Vec2::new(0.0, size.y),
                ]
                .map(|q| fc.project(plane_point(t.anchor, x_dir, up, k, q.x, q.y)));
                let pts: Vec<Pos2> = corners
                    .iter()
                    .flatten()
                    .map(|p| Pos2::new(p[0], p[1]))
                    .collect();
                if pts.len() == 4 {
                    let bb = Rect::from_points(&pts);
                    if bb.intersects(rect) {
                        hit.rects.push(bb);
                        let first = t.lines.first().map_or("", String::as_str);
                        super::drawn::note(ui, &format!("annotation:{first}"), "", bb);
                    }
                }
            }
            if !hit.is_empty() {
                out.hits.push(hit);
            }
        }
        // The atlas is re-sent when the glyph places used change (egui
        // rebuilds its atlas when fonts are added, at the same size).
        for (_, uv, _) in &out.quads {
            std::hash::Hash::hash(&uv.map(f32::to_bits), &mut key);
        }
        let size = ctx.fonts(|f| f.font_image_size());
        std::hash::Hash::hash(&size, &mut key);
        std::hash::Hash::hash(&ctx.pixels_per_point().to_bits(), &mut key);
        let key = std::hash::Hasher::finish(&key);
        if self.scene.text_atlas != Some(key) && !out.quads.is_empty() {
            let img = ctx.fonts(|f| f.image());
            let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_array()).collect();
            out.atlas = Some((key, [img.size[0] as u32, img.size[1] as u32], rgba));
            self.scene.text_atlas = Some(key);
        }
        out
    }
}

/// Lay out one text block of `r` at the scene text raster size.
fn layout_scene_text(
    ctx: &egui::Context,
    r: &ferro_scene::annotation::AnnotationRecord,
    t: &ferro_scene::annotation::AnnotationText,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    use ferro_core::model::text_note::HorizontalAlign;
    let size = SCENE_TEXT_POINTS;
    let mut job = egui::text::LayoutJob::default();
    let underline = if r.format.underline {
        egui::Stroke::new((size / 14.0).max(1.0), color)
    } else {
        egui::Stroke::NONE
    };
    job.append(
        &t.lines.join("\n"),
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(
                size,
                super::annotation_overlay::face(r.format.bold, r.format.italic),
            ),
            color,
            underline,
            ..Default::default()
        },
    );
    if let Some(w) = r.width {
        job.wrap.max_width = (w as f32 * size / r.height.max(1e-6) as f32).max(size);
    }
    job.halign = match t.align.horizontal {
        HorizontalAlign::Left => egui::Align::LEFT,
        HorizontalAlign::Center => egui::Align::Center,
        HorizontalAlign::Right => egui::Align::RIGHT,
    };
    ctx.fonts_mut(|f| f.layout_job(job))
}

#[cfg(test)]
mod scene_text_tests {
    use super::*;
    use ferro_core::model::text_note::{HorizontalAlign, TextAlign, VerticalAlign};

    #[test]
    fn scene_text_points_land_on_their_plane_at_the_text_height() {
        let anchor = Point3::new(2000.0, 0.0, 1000.0);
        let k = 400.0 / f64::from(SCENE_TEXT_POINTS);
        // One raster height across and down: 400 mm along x, 400 mm down z.
        let p = plane_point(
            anchor,
            Vec3::X,
            Vec3::Z,
            k,
            SCENE_TEXT_POINTS,
            SCENE_TEXT_POINTS,
        );
        assert!(
            p.distance_to(Point3::new(2400.0, 0.0, 600.0)) < 1e-9,
            "{p:?}"
        );
        assert!(plane_point(anchor, Vec3::X, Vec3::Z, k, 0.0, 0.0).distance_to(anchor) < 1e-12);
        // Every point stays in the plane y = 0.
        let q = plane_point(anchor, Vec3::X, Vec3::Z, k, -123.0, 77.0);
        assert!(q.y.abs() < 1e-12);
    }

    #[test]
    fn scene_text_block_is_placed_like_the_overlay_text() {
        let size = Vec2::new(200.0, 50.0);
        let at = |h, v| {
            block_offset(
                size,
                TextAlign {
                    horizontal: h,
                    vertical: v,
                },
            )
        };
        let near = |a: Vec2, b: Vec2| (a - b).length() < 1e-4;
        let (o, tl) = at(HorizontalAlign::Left, VerticalAlign::Top);
        assert!(near(o, Vec2::ZERO) && near(tl, Vec2::ZERO));
        let (o, tl) = at(HorizontalAlign::Center, VerticalAlign::Middle);
        assert!(near(o, Vec2::new(0.0, -25.0)) && near(tl, Vec2::new(-100.0, -25.0)));
        let (o, tl) = at(HorizontalAlign::Right, VerticalAlign::Bottom);
        assert!(near(o, Vec2::new(0.0, -50.0)) && near(tl, Vec2::new(-200.0, -50.0)));
        // Tag frames: a closed box around the padded block; a circle and an
        // ellipse centred on it; none for no frame.
        use ferro_core::model::annotation_tag::TagFrame;
        let tl = Vec2::new(-100.0, -25.0);
        let boxed = frame_outline(TagFrame::Box, tl, size);
        assert_eq!(boxed.len(), 5);
        assert!(near(boxed[0], boxed[4]), "closed");
        assert!(near(boxed[0], tl - Vec2::splat(SCENE_FRAME_PAD)));
        assert!(near(boxed[2], tl + size + Vec2::splat(SCENE_FRAME_PAD)));
        let circle = frame_outline(TagFrame::Circle, tl, size);
        let r = 100.0 + SCENE_FRAME_PAD;
        assert!(
            circle.iter().all(|p| (p.length() - r).abs() < 1e-3),
            "centred on the block"
        );
        let ellipse = frame_outline(TagFrame::Ellipse, tl, size);
        assert!(near(
            ellipse[0],
            Vec2::new((200.0 + 2.0 * SCENE_FRAME_PAD) * 0.6, 0.0)
        ));
        assert!(frame_outline(TagFrame::None, tl, size).is_empty());
        // Degenerate: an empty block sits on its anchor.
        let (o, tl) = block_offset(
            Vec2::ZERO,
            TextAlign {
                horizontal: HorizontalAlign::Center,
                vertical: VerticalAlign::Middle,
            },
        );
        assert!(near(o, Vec2::ZERO) && near(tl, Vec2::ZERO));
    }
}

/// Where a label of `size` with its bottom-left at `at` goes so it does not
/// overlap the labels already placed (`placed`): moved up one row at a time.
pub(crate) fn free_label_rect(at: Pos2, size: Vec2, placed: &[Rect]) -> Rect {
    let mut r = Rect::from_min_size(at - Vec2::new(0.0, size.y), size);
    for _ in 0..placed.len() {
        match placed.iter().find(|p| p.intersects(r)) {
            Some(p) => r = r.translate(Vec2::new(0.0, p.min.y - 2.0 - r.max.y)),
            None => break,
        }
    }
    r
}

#[cfg(test)]
mod label_tests {
    use super::*;

    #[test]
    fn work_plane_labels_at_the_same_corner_stack_without_overlap() {
        let size = Vec2::new(80.0, 14.0);
        let at = Pos2::new(100.0, 200.0);
        let a = free_label_rect(at, size, &[]);
        let near = |p: Pos2, q: Pos2| (p - q).length() < 1e-3;
        assert!(near(a.min, Pos2::new(100.0, 186.0)) && near(a.max, Pos2::new(180.0, 200.0)));
        let b = free_label_rect(at, size, &[a]);
        assert!(!b.intersects(a), "{a:?} {b:?}");
        assert!(b.max.y <= a.min.y && (a.min.y - b.max.y - 2.0).abs() < 1e-3);
        let c = free_label_rect(at + Vec2::new(5.0, 3.0), size, &[a, b]);
        assert!(!c.intersects(a) && !c.intersects(b), "{c:?}");
        // Far away: left where it is.
        let d = free_label_rect(Pos2::new(600.0, 200.0), size, &[a, b, c]);
        assert!(near(d.min, Pos2::new(600.0, 186.0)), "{d:?}");
    }
}

/// Headless runs of picking MEP single lines at the coarse detail level.
/// Ignored by default (they set `FERRO_HOME`); run them with
/// `cargo test -p ferro-app ux_coarse -- --ignored --test-threads=1`.
#[cfg(test)]
mod coarse_pick_tests {
    use super::*;
    use eframe::App as _;
    use egui::Event;
    use ferro_core::AnyCommand;
    use serde_json::json;

    struct Harness {
        ctx: egui::Context,
        app: FerroApp,
        frame: eframe::Frame,
        time: f64,
    }

    impl Harness {
        fn new(tag: &str) -> Harness {
            let home = std::env::temp_dir().join(format!("ferro-ux-{tag}-{}", std::process::id()));
            let _ = std::fs::create_dir_all(&home);
            std::env::set_var("FERRO_HOME", &home);
            let ctx = egui::Context::default();
            let mut app = FerroApp::with_context(&ctx, None);
            app.new_document();
            let mut h = Harness {
                ctx,
                app,
                frame: eframe::Frame::_new_kittest(),
                time: 0.0,
            };
            h.frames(3);
            h
        }

        fn step(&mut self, events: Vec<Event>) {
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440.0, 900.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let (app, frame) = (&mut self.app, &mut self.frame);
            let mut out = self.ctx.run_ui(input, |ui| app.ui(ui, frame));
            out.textures_delta.clear();
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.step(vec![]);
            }
        }

        fn click(&mut self, p: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.step(vec![Event::PointerMoved(p)]);
            self.step(vec![button(true)]);
            self.step(vec![button(false)]);
            self.frames(2);
        }

        fn esc(&mut self) {
            let key = |pressed| Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            self.step(vec![key(true), key(false)]);
            self.frames(2);
        }

        fn run(&mut self, tool: &str, args: serde_json::Value) -> serde_json::Value {
            let c = AnyCommand::from_tool(tool, &args).expect("arguments");
            assert!(self.app.run(c), "{tool} failed");
            serde_json::Value::Null
        }

        fn screen(&self, p: Point3) -> Pos2 {
            let rect = self.app.viewport_rect.unwrap_or(Rect::NOTHING);
            let q = self.app.frame_camera(rect).project(p).unwrap_or([0.0, 0.0]);
            Pos2::new(q[0], q[1])
        }
    }

    /// A DN 300 pipe along X seen from above: at medium a click on its
    /// body selects it; at coarse only a click on its line does, and a
    /// window around the line selects it.
    #[test]
    #[ignore]
    fn ux_coarse_mep_picks_the_single_line_not_the_body() {
        let mut h = Harness::new("coarse-pick");
        h.run("create_level", json!({"name": "L1", "elevation": 0}));
        h.run(
            "create_pipe",
            json!({"size": {"diameter": 300},
                   "points": [{"x": -3000, "y": 0, "z": 0}, {"x": 3000, "y": 0, "z": 0}]}),
        );
        let pipe = h
            .app
            .doc()
            .elements()
            .find(|e| matches!(e.body, ferro_core::ElementBody::MepCurve(_)))
            .map(|e| e.id)
            .expect("pipe");
        h.app.camera.target = Point3::ORIGIN;
        h.app.camera.distance = 6000.0;
        h.app.camera.set_view(-90.0, 89.0);
        h.frames(3);
        // A point on the body's top, 130 mm off the centre line: well over
        // the 5 pt pick distance at this zoom.
        let body = Point3::new(1000.0, 130.0, 160.0);
        let line = Point3::new(1000.0, 0.0, 0.0);
        let off = h.screen(body).distance(h.screen(line));
        assert!(off > 2.0 * OVERLAY_PICK, "{off}");

        h.click(h.screen(body));
        assert!(
            h.app.interaction.selection().contains(&pipe),
            "medium: the body picks"
        );
        h.esc();
        assert!(h.app.interaction.selection().is_empty());

        h.app.set_view_detail_level(DetailLevel::Coarse);
        h.frames(3);
        assert_eq!(h.app.scene.detail, DetailLevel::Coarse);
        h.click(h.screen(body));
        assert!(
            h.app.interaction.selection().is_empty(),
            "coarse: no body on screen"
        );
        h.click(h.screen(line));
        assert!(
            h.app.interaction.selection().contains(&pipe),
            "coarse: the line picks"
        );
        h.esc();

        // A window (left to right) around the whole line selects it; zoomed
        // out so all of it is on screen.
        h.app.camera.distance = 16000.0;
        h.frames(3);
        let (a, b) = (
            h.screen(Point3::new(-3500.0, -400.0, 0.0)),
            h.screen(Point3::new(3500.0, 400.0, 0.0)),
        );
        let (lo, hi) = (a.min(b), a.max(b));
        let press = |p: Pos2, pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        h.step(vec![Event::PointerMoved(lo)]);
        h.step(vec![press(lo, true)]);
        for k in 1..=8 {
            let t = k as f32 / 8.0;
            h.step(vec![Event::PointerMoved(lo + (hi - lo) * t)]);
        }
        h.step(vec![press(hi, false)]);
        h.frames(2);
        assert!(
            h.app.interaction.selection().contains(&pipe),
            "window around the line"
        );
    }
}

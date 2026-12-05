//! Edit handles (glossary, ADR 0010 §7): the handle button and radial menu
//! next to a selected element (ArchiCAD pet palette), and drag grips that
//! run one command on release (Revit grips: `set_wall`, `set_floor`,
//! `move_elements`, `scale_elements`).
//!
//! - **Handle button**: a small round button at the selection's top corner
//!   (screen space). Clicking it opens a ring of round buttons: Move, Copy,
//!   Rotate, Mirror, Delete, Pin / Unpin, and the commands of the
//!   element's category: floor *Add point on edge*, wall *Flip* and
//!   *Disallow / Allow join* per end, Form *Edit Form*.
//! - **Drag grips** (one selected element): wall ends (snapped like a tool
//!   point) and the wall's mid *move* grip; floor outline vertices and edge
//!   midpoints (dragging a midpoint inserts a vertex there); a Form's six
//!   bounding-box face arrows (stretch with `scale_elements` about the
//!   opposite face); a model line's points (ADR 0014 §8.5: chain
//!   vertices, or a NURBS curve's control points; `set_model_curve`).
//!   While dragging, a ghost outline and the drag distance
//!   (project display units) are drawn; exactly one command runs on
//!   release; Esc cancels.
//!
//! Nothing here mutates the document except through [`FerroApp::run`].

use super::icons::{self, Icon};
use crate::app::FerroApp;
use crate::keymap::Target;
use crate::tools::ToolKind;
use crate::units;
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ferro_core::geom::Curve;
use ferro_core::math::tol::{SHORT_CURVE_TOL, VERTEX_TOL};
use ferro_core::model::bim::WallJoin;
use ferro_core::model::generate;
use ferro_core::ops::bim_commands::{SetFloor, SetWall};
use ferro_core::ops::commands::MoveElements;
use ferro_core::ops::curve_commands::{CurvePoints, SetModelCurve};
use ferro_core::ops::form_commands::{geometry_vertices, MoveGeometry};
use ferro_core::topo::{Body, FaceId};
use ferro_core::{
    AnyCommand, BoundingBox3, Document, Element, ElementBody, ElementId, Point2, Point3, Vec3,
};
use ferro_snap::{snap, Projector, Ray, SnapScene, SnapSettings};

/// Radius of the handle button, points.
const BUTTON_R: f32 = 11.0;
/// Radius of one radial menu button, points.
const ITEM_R: f32 = 15.0;
/// Half side of a square grip, points.
const GRIP: f32 = 4.5;
/// Screen distance within which an edge is picked in *Add point on edge*.
const EDGE_PICK_PX: f32 = 10.0;

/// What a drag grip changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GripKind {
    /// A wall end (`set_wall` start or end).
    WallEnd { at_start: bool },
    /// The wall's mid grip: moves the whole wall (`move_elements`).
    WallMove,
    /// Floor outline vertex `i` (`set_floor`).
    FloorVertex(usize),
    /// Floor edge `i` (from vertex `i` to `i + 1`): dragging inserts a
    /// vertex on it (`set_floor`).
    FloorEdge(usize),
    /// The shape handle of a planar face of a Form body: moves the face
    /// along its normal (`move_geometry`), adjacent faces stretch.
    ShapeFace(FaceId),
    /// Point `i` of a model line ([`curve_grip_points`]; `set_model_curve`).
    CurvePoint(usize),
    /// An end of a pipe, duct, cable tray or conduit (`set_<noun>`;
    /// connected fittings follow, ADR 0019 §12.4).
    MepEnd { at_start: bool },
    /// The `+` of an open connector of an MEP curve: dragging it draws on
    /// from there (`<tool>.from_connector`).
    MepPlus(u32),
    /// A text note's origin: moves the text, its leaders keep their ends
    /// (`set_text_note`).
    NoteMove,
    /// The end of a text note's leader `i` (`set_text_note`).
    NoteLeaderEnd(usize),
    /// The right edge of a wrapped note lying in a plane: its width
    /// (`set_text_note`).
    NoteWidth,
    /// A dimension's line: its offset from the witness points
    /// (`set_dimension`).
    DimensionLine,
}

/// How far beyond an open end its `+` glyph sits on screen, points.
const PLUS_OUT: f32 = 24.0;

/// One grip of an element: what it changes and where it is (model mm).
#[derive(Debug, Clone, Copy)]
struct Grip {
    element: ElementId,
    kind: GripKind,
    at: Point3,
}

/// A grip being dragged.
struct Drag {
    grip: Grip,
    /// Where the grip would be dropped now (model mm).
    current: Point3,
    /// Geometry to snap to: the document without the dragged element.
    scene: Option<SnapScene>,
    /// Exit *Add point on edge* when this drag ends.
    ends_add_point: bool,
    /// Where the button went down, screen points: until the pointer leaves
    /// [`CLICK_SLOP`] around it the grip stays where it was.
    from: Option<Pos2>,
    /// What a shape handle drag snapped to this frame.
    snapped: Option<ferro_snap::SnapKind>,
}

/// A grip press that moves less than this, points, is a click: it changes
/// nothing (ADR 0030 §4).
const CLICK_SLOP: f32 = 4.0;

/// Edit handle state kept between frames (`FerroApp::handles`): the open
/// radial menu, the grip being dragged and the *Add point on edge* mode.
#[derive(Default)]
pub struct HandleState {
    /// The radial menu is open for this (sorted) selection.
    menu_for: Option<Vec<ElementId>>,
    drag: Option<Drag>,
    /// *Add point on edge* is active for this floor.
    add_point: Option<ElementId>,
    /// Ignore the primary button until it is released (after Esc or a
    /// click that closed the menu), so the press does not reach the
    /// viewport.
    swallow: bool,
    /// The text being typed in the in-place editor of a text note.
    note: Option<String>,
}

impl HandleState {
    /// A grip drag is in progress.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }
    /// The text typed so far in the in-place editor of a text note.
    #[cfg(test)]
    pub fn note_draft(&self) -> Option<&str> {
        self.note.as_deref()
    }
}

/// Cancel what the edit handles are doing (a drag, the radial menu, *Add
/// point on edge*). Returns `true` when something was cancelled: the
/// caller then does not treat Esc as "clear the selection".
pub fn cancel(app: &mut FerroApp) -> bool {
    if app.interaction.tool().awaits_text() {
        app.interaction.tool_mut().cancel_note();
        app.handles.note = None;
        app.vcb.clear();
        return true;
    }
    let h = &mut app.handles;
    let any = h.drag.is_some() || h.menu_for.is_some() || h.add_point.is_some();
    if h.drag.is_some() {
        h.swallow = true;
        app.vcb.clear();
    }
    h.drag = None;
    h.menu_for = None;
    h.add_point = None;
    any
}

/// What a radial menu button does.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MenuAction {
    Move,
    Copy,
    Rotate,
    Mirror,
    Delete,
    Pin(bool),
    AddPoint(ElementId),
    Flip(ElementId),
    Join {
        wall: ElementId,
        at_start: bool,
        state: WallJoin,
    },
    EditForm(ElementId),
}

/// One radial menu button.
struct MenuItem {
    icon: Icon,
    tip: String,
    enabled: bool,
    action: MenuAction,
}

/// Draw the edit handles of the selection in `viewport_rect` and handle
/// their input. Returns `true` when a handle took the pointer this frame
/// (hover-press, click or drag): the viewport then ignores clicks, drags
/// and double clicks for tools and picking.
///
/// Called after camera navigation and before snapping / tools; what it
/// paints lands above the rendered model (the image is placed in a shape
/// slot reserved before this call). Handles show only with the Select
/// tool idle and outside Form editing.
pub fn edit_handles(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: Rect) -> bool {
    let ctx = ui.ctx().clone();
    let (pointer, down, pressed) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_pressed(),
        )
    });
    if app.handles.swallow {
        if !down {
            app.handles.swallow = false;
        }
        return true;
    }
    app.interaction.tool_mut().view = app.active_view();
    if app.interaction.tool().work_plane_set {
        if let Some(host) = app.interaction.tool_mut().work_plane_pending.take() {
            app.set_work_plane_host(host);
        }
        app.set_tool(ToolKind::Select);
        // A work plane is not drawn: selecting it would only switch tabs.
        let doc = app.session.doc();
        app.interaction.selection_mut().retain(|id| {
            !doc.get(*id)
                .is_some_and(ferro_core::model::work_plane::is_work_plane)
        });
    }
    if note_editor(app, ui, viewport_rect) {
        return true;
    }
    let ids = handled_selection(app);
    let idle = app.interaction.tool().kind == ToolKind::Select
        && !app.interaction.tool().is_active()
        && app.editing_form().is_none();
    if !idle || ids.is_empty() {
        app.handles.drag = None;
        app.handles.menu_for = None;
        app.handles.add_point = None;
        return false;
    }
    // Forget states that no longer match the selection.
    if app
        .handles
        .drag
        .as_ref()
        .is_some_and(|d| !ids.contains(&d.grip.element))
    {
        app.handles.drag = None;
    }
    if app.handles.menu_for.as_ref() != Some(&ids) {
        app.handles.menu_for = None;
    }
    if app.handles.add_point.is_some_and(|f| ids != [f]) {
        app.handles.add_point = None;
    }

    let fc = app.frame_camera(viewport_rect);
    let painter = ui.painter_at(viewport_rect);
    let accent = crate::theme::of_painter(&painter).accent;
    let visuals = ui.visuals().clone();

    // A drag in progress owns the pointer until release.
    if app.handles.drag.is_some() {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        update_drag(app, &fc, pointer);
        let typed = typed_length(app);
        if let (Some(len), Some(d)) = (typed, app.handles.drag.as_mut()) {
            if let Some(dir) = (d.current - d.grip.at).normalize() {
                d.current = d.grip.at + dir.as_vec() * len;
            }
            d.snapped = None;
        }
        if down {
            paint_drag(app, &painter, &fc, pointer);
        } else if let Some(d) = app.handles.drag.take() {
            if d.ends_add_point {
                app.handles.add_point = None;
            }
            app.vcb.clear();
            match drag_command(app.doc(), &d) {
                Some(cmd) => {
                    app.run(cmd);
                }
                None => app.say("Nothing changed: drag a little further", false),
            }
        }
        ctx.request_repaint();
        return true;
    }

    let mut busy = false;
    let single = (ids.len() == 1).then(|| ids[0]);

    // Drag grips (one element; none on a pinned element, which cannot be
    // moved or reshaped).
    if let Some(id) = single {
        let grips = app
            .doc()
            .get(id)
            .filter(|e| !e.pinned)
            .map(|e| grips_of(app.doc(), e))
            .unwrap_or_default();
        let show_grips = app.handles.add_point.is_none();
        for (n, g) in grips.iter().enumerate() {
            if !show_grips && !matches!(g.kind, GripKind::FloorVertex(_)) {
                continue;
            }
            let Some(c) = grip_screen(app.doc(), &fc, g) else {
                continue;
            };
            if !viewport_rect.shrink(2.0).contains(c) {
                continue;
            }
            // A face turned away from the eye hides its handle: it would sit
            // over the front face's handle.
            if shape_normal(app.doc(), g)
                .is_some_and(|n| fc.ray([c.x, c.y]).dir.as_vec().dot(n) >= 0.0)
            {
                continue;
            }
            let rect = Rect::from_center_size(c, Vec2::splat(GRIP * 2.0 + 6.0));
            let resp = ui
                .interact(
                    rect,
                    ui.scope_id().with(("edit_grip", id, n)),
                    if matches!(g.kind, GripKind::MepPlus(_)) {
                        Sense::click_and_drag()
                    } else {
                        Sense::drag()
                    },
                )
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text(grip_tip(g.kind));
            let hot = resp.hovered() || resp.dragged();
            paint_grip(&painter, &fc, app.doc(), g, c, hot);
            busy |= hot;
            if let (true, GripKind::MepPlus(i)) = (resp.drag_started() || resp.clicked(), g.kind) {
                draw_on_from(app, g.element, i);
                return true;
            }
            if resp.drag_started() && show_grips {
                start_drag(app, *g, false);
                if let Some(d) = app.handles.drag.as_mut() {
                    d.from = ctx.input(|i| i.pointer.press_origin());
                }
                busy = true;
            }
        }
    }

    // Add point on edge: hover an edge of the floor, press to insert.
    if let (Some(floor), Some(p)) = (app.handles.add_point, pointer) {
        if let Some((edge, at)) = edge_under(app.doc(), floor, &fc, p) {
            if let Some(q) = fc.project(at) {
                let c = Pos2::new(q[0], q[1]);
                painter.circle_filled(c, 5.0, Color32::WHITE);
                painter.circle_stroke(c, 5.0, Stroke::new(1.5, accent));
                painter.line_segment(
                    [c - Vec2::new(3.0, 0.0), c + Vec2::new(3.0, 0.0)],
                    Stroke::new(1.5, accent),
                );
                painter.line_segment(
                    [c - Vec2::new(0.0, 3.0), c + Vec2::new(0.0, 3.0)],
                    Stroke::new(1.5, accent),
                );
            }
            ctx.set_cursor_icon(CursorIcon::Crosshair);
            busy = true;
            if pressed {
                start_drag(
                    app,
                    Grip {
                        element: floor,
                        kind: GripKind::FloorEdge(edge),
                        at,
                    },
                    true,
                );
            }
        }
        painter.text(
            viewport_rect.left_top() + Vec2::new(10.0, 30.0),
            egui::Align2::LEFT_TOP,
            "Add point on edge: press on an edge of the floor and drag  ·  Esc to cancel",
            egui::FontId::proportional(13.0),
            accent,
        );
    }

    // Handle button at the selection's top corner, and the radial menu.
    let Some((corner_px, corner_model)) = top_corner_of(app, &ids, &fc) else {
        return busy;
    };
    let inner = viewport_rect.shrink(BUTTON_R + 4.0);
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return busy;
    }
    let center = (corner_px + Vec2::new(-16.0, -16.0)).clamp(inner.min, inner.max);
    let button_rect = Rect::from_center_size(center, Vec2::splat(BUTTON_R * 2.0 + 2.0));
    let open = app.handles.menu_for.is_some();
    let resp = ui
        .interact(
            button_rect,
            ui.scope_id().with("edit_handle_button"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if open {
            "Close the edit menu"
        } else {
            "Edit: move, copy, rotate, delete, pin and commands of this element"
        });
    let hot = resp.hovered() || open;
    painter.circle_filled(
        center + Vec2::new(0.0, 1.5),
        BUTTON_R + 1.0,
        Color32::from_black_alpha(40),
    );
    painter.circle_filled(
        center,
        BUTTON_R,
        if hot { accent } else { visuals.window_fill },
    );
    painter.circle_stroke(center, BUTTON_R, Stroke::new(1.5, accent));
    icons::paint_mono(
        &painter,
        Rect::from_center_size(center, Vec2::splat(BUTTON_R * 1.5)),
        Icon::Move,
        if hot { Color32::WHITE } else { accent },
    );
    busy |= resp.hovered();
    if resp.clicked() {
        app.handles.menu_for = if open { None } else { Some(ids.clone()) };
    }

    let open = app.handles.menu_for.is_some();
    let t = ctx.animate_bool_with_time(ui.scope_id().with("edit_handle_menu"), open, 0.14);
    if !open {
        return busy;
    }
    let items = menu_items(app, &ids);
    let ring = ring_radius(items.len());
    let reach = ring + ITEM_R + 6.0;
    let ease = 1.0 - (1.0 - t).powi(3);
    let radius = ring * (0.35 + 0.65 * ease);
    painter.circle_filled(
        center,
        reach * (0.5 + 0.5 * ease),
        visuals.window_fill.gamma_multiply(0.55 * ease),
    );
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, accent.gamma_multiply(0.35 * ease)),
    );
    let mut chosen = None;
    for (i, (item, off)) in items
        .iter()
        .zip(ring_positions(items.len(), radius))
        .enumerate()
    {
        let c = center + Vec2::new(off[0], off[1]);
        let rect = Rect::from_center_size(c, Vec2::splat(ITEM_R * 2.0));
        let sense = if item.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let r = ui
            .interact(rect, ui.scope_id().with(("edit_menu_item", i)), sense)
            .on_hover_text(&item.tip);
        let hovered = r.hovered() && item.enabled;
        painter.circle_filled(
            c + Vec2::new(0.0, 1.5),
            ITEM_R + 0.5,
            Color32::from_black_alpha((40.0 * ease) as u8),
        );
        let fill = if hovered { accent } else { visuals.window_fill };
        painter.circle_filled(c, ITEM_R, fill.gamma_multiply(ease));
        painter.circle_stroke(
            c,
            ITEM_R,
            Stroke::new(
                1.0,
                visuals
                    .widgets
                    .noninteractive
                    .bg_stroke
                    .color
                    .gamma_multiply(ease),
            ),
        );
        let icon_rect = Rect::from_center_size(c, Vec2::splat(ITEM_R * 1.25));
        if !item.enabled || hovered {
            let fg = if hovered {
                Color32::WHITE
            } else {
                visuals.weak_text_color()
            };
            icons::paint_mono(&painter, icon_rect, item.icon, fg.gamma_multiply(ease));
        } else {
            let mut faded = painter.clone();
            faded.multiply_opacity(ease);
            icons::paint(&faded, icon_rect, item.icon, visuals.text_color());
        }
        if r.hovered() {
            ctx.set_cursor_icon(if item.enabled {
                CursorIcon::PointingHand
            } else {
                CursorIcon::NotAllowed
            });
        }
        if r.clicked() && item.enabled {
            chosen = Some(item.action);
        }
    }
    if t < 1.0 {
        ctx.request_repaint();
    }
    let inside = pointer.is_some_and(|p| p.distance(center) <= reach);
    busy |= inside;
    if let Some(a) = chosen {
        app.handles.menu_for = None;
        apply(app, a, corner_model);
        return true;
    }
    if pressed && !inside {
        // A click outside closes the menu and goes no further.
        app.handles.menu_for = None;
        app.handles.swallow = true;
        return true;
    }
    busy
}

/// The selected elements that get handles: in the document, with
/// geometry, not hidden; sorted.
fn handled_selection(app: &FerroApp) -> Vec<ElementId> {
    let doc = app.doc();
    let mut ids: Vec<ElementId> = app
        .interaction
        .selection()
        .iter()
        .copied()
        .filter(|id| !app.scene.hidden.contains(id))
        .filter(|id| {
            doc.get(*id).is_some_and(|e| {
                e.geometry().is_some()
                    || matches!(e.body, ElementBody::TextNote(_) | ElementBody::Dimension(_))
            })
        })
        .collect();
    ids.sort();
    ids
}

/// Width of the in-place text editor (points).
const NOTE_WIDTH: f32 = 240.0;

/// The in-place editor of a text note waiting for its text (ADR 0016 §9):
/// Enter is a new line; Ctrl / Cmd + Enter, ✓ or a click outside commits
/// one `create_text_note`; Esc drops the note; Ctrl / Cmd + B, I, U toggle
/// the format. `true` while it is open: the viewport does not pick.
fn note_editor(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: Rect) -> bool {
    let Some(anchor) = app.interaction.tool().text_anchor() else {
        app.handles.note = None;
        return false;
    };
    let ctx = ui.ctx().clone();
    let fresh = app.handles.note.is_none();
    if fresh {
        app.handles.note = Some(std::mem::take(&mut app.vcb));
    }
    let at = app
        .frame_camera(viewport_rect)
        .project(anchor)
        .map(|q| Pos2::new(q[0], q[1]))
        .unwrap_or(viewport_rect.center());
    let at = (at + Vec2::new(8.0, -8.0)).clamp(
        viewport_rect.min,
        viewport_rect.max - Vec2::new(NOTE_WIDTH + 40.0, 60.0),
    );
    let (commit_key, esc) = ctx.input_mut(|i| {
        (
            i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter),
            i.key_pressed(egui::Key::Escape),
        )
    });
    for (key, flag) in [(egui::Key::B, 0), (egui::Key::I, 1), (egui::Key::U, 2)] {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
            let f = app.interaction.tool_mut().note_format_mut();
            let v = match flag {
                0 => &mut f.bold,
                1 => &mut f.italic,
                _ => &mut f.underline,
            };
            *v = if v.unwrap_or(false) { None } else { Some(true) };
        }
    }
    let format = *app.interaction.tool_mut().note_format_mut();
    let id = egui::Id::unique("text_note_in_place_editor");
    let mut ok = false;
    let area = egui::Area::new(id.with("area"))
        .fixed_pos(at)
        .order(egui::Order::Foreground)
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let draft = app.handles.note.get_or_insert_with(String::new);
                    let mut font = egui::TextStyle::Body.resolve(ui.style());
                    font.size *= if format.bold == Some(true) { 1.05 } else { 1.0 };
                    let edit = egui::TextEdit::multiline(draft)
                        .id(id)
                        .desired_rows(1)
                        .desired_width(NOTE_WIDTH)
                        .font(font)
                        .hint_text("Type the text");
                    let resp = ui.add(edit);
                    let nothing_focused = ui.ctx().memory(|m| m.focused().is_none());
                    if fresh || nothing_focused {
                        resp.request_focus();
                    }
                    ok = ui
                        .button("✓")
                        .on_hover_text("Place the text (Ctrl+Enter)")
                        .clicked();
                });
            });
        });
    let outside = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| viewport_rect.contains(p) && !area.response.rect.contains(p))
    });
    if esc {
        app.interaction.tool_mut().cancel_note();
        app.handles.note = None;
        app.vcb.clear();
        return true;
    }
    if commit_key || ok || (outside && !fresh) {
        let text = app.handles.note.take().unwrap_or_default();
        if text.trim().is_empty() {
            app.interaction.tool_mut().cancel_note();
        } else {
            app.vcb = text;
            app.apply_vcb();
        }
        if outside {
            app.handles.swallow = true;
        }
    }
    true
}

/// Screen and model position of the selection's top corner (of the union
/// of the bounding boxes), if any corner is in front of the camera.
fn top_corner_of(app: &FerroApp, ids: &[ElementId], fc: &dyn Projector) -> Option<(Pos2, Point3)> {
    let doc = app.doc();
    let bb = ids
        .iter()
        .filter_map(|id| doc.get(*id).and_then(|e| e.bounding_box()))
        .reduce(|a, b| a.union(b))?;
    let corners = box_corners(&bb);
    let projected: Vec<(Point3, [f32; 2])> = corners
        .iter()
        .filter_map(|p| fc.project(*p).map(|q| (*p, q)))
        .collect();
    let pts: Vec<[f32; 2]> = projected.iter().map(|x| x.1).collect();
    let i = top_corner(&pts)?;
    let (p, q) = projected[i];
    Some((Pos2::new(q[0], q[1]), p))
}

/// The radial menu of the selection `ids`: common commands, then the
/// commands of the element's category when one element is selected.
fn menu_items(app: &FerroApp, ids: &[ElementId]) -> Vec<MenuItem> {
    let key = |t: Target| {
        let k = app.keymap.label_for(t);
        if k.is_empty() {
            String::new()
        } else {
            format!(" ({k})")
        }
    };
    let doc = app.doc();
    let all_pinned = ids.iter().all(|id| doc.get(*id).is_some_and(|e| e.pinned));
    let mut v = vec![
        MenuItem {
            icon: Icon::Move,
            tip: format!(
                "Move{}: click a base point, then the destination",
                key(Target::Move)
            ),
            enabled: true,
            action: MenuAction::Move,
        },
        MenuItem {
            icon: Icon::Copy,
            tip: "Copy: click where the copy goes (from the handle corner); type 5x for an array"
                .into(),
            enabled: true,
            action: MenuAction::Copy,
        },
        MenuItem {
            icon: Icon::Rotate,
            tip: format!(
                "Rotate{}: click the centre, then the angle",
                key(Target::Rotate)
            ),
            enabled: true,
            action: MenuAction::Rotate,
        },
        MenuItem {
            icon: Icon::Mirror,
            tip: format!(
                "Mirror{}: click an edge, or two points of the axis; Ctrl keeps the original",
                key(Target::Mirror)
            ),
            enabled: true,
            action: MenuAction::Mirror,
        },
        MenuItem {
            icon: Icon::Delete,
            tip: format!("Delete{}", key(Target::Delete)),
            enabled: !all_pinned,
            action: MenuAction::Delete,
        },
        if all_pinned {
            MenuItem {
                icon: Icon::Unpin,
                tip: format!("Unpin{}", key(Target::Unpin)),
                enabled: true,
                action: MenuAction::Pin(false),
            }
        } else {
            MenuItem {
                icon: Icon::Pin,
                tip: format!(
                    "Pin{}: a pinned element cannot be moved or deleted",
                    key(Target::Pin)
                ),
                enabled: true,
                action: MenuAction::Pin(true),
            }
        },
    ];
    let [id] = ids else { return v };
    let Some(e) = doc.get(*id) else { return v };
    match &e.body {
        ElementBody::Floor(_) => v.push(MenuItem {
            icon: Icon::Polygon,
            tip: "Add point on edge: press on an edge of the floor and drag the new point".into(),
            enabled: true,
            action: MenuAction::AddPoint(*id),
        }),
        ElementBody::Wall(w) => {
            v.push(MenuItem {
                icon: Icon::SwitchJoin,
                tip: "Flip: swap the wall's exterior and interior sides".into(),
                enabled: true,
                action: MenuAction::Flip(*id),
            });
            for (at_start, state) in [(true, w.join_start), (false, w.join_end)] {
                let end = if at_start { "start" } else { "end" };
                let (icon, tip, next) = match state {
                    WallJoin::Auto => (
                        Icon::Unjoin,
                        format!("Disallow join at {end}: this end stays square"),
                        WallJoin::Disallow,
                    ),
                    WallJoin::Disallow => {
                        (Icon::Join, format!("Allow join at {end}"), WallJoin::Auto)
                    }
                };
                v.push(MenuItem {
                    icon,
                    tip,
                    enabled: true,
                    action: MenuAction::Join {
                        wall: *id,
                        at_start,
                        state: next,
                    },
                });
            }
        }
        ElementBody::Form(_) => v.push(MenuItem {
            icon: Icon::EditType,
            tip: "Edit Form: pick faces, edges and corners; drawing tools draw into it".into(),
            enabled: true,
            action: MenuAction::EditForm(*id),
        }),
        _ => {}
    }
    v
}

/// Run a radial menu action. `corner` is the model point of the handle
/// corner (the base of Copy).
fn apply(app: &mut FerroApp, a: MenuAction, corner: Point3) {
    match a {
        MenuAction::Move => {
            app.set_tool(ToolKind::Move);
            app.say("Move: click a base point, then the destination", false);
        }
        MenuAction::Copy => {
            let mut ids: Vec<ElementId> = app.interaction.selection().iter().copied().collect();
            ids.sort();
            app.set_tool(ToolKind::Move);
            app.interaction.tool_mut().start_paste(ids, corner);
            app.say(
                "Copy: click where the handle corner goes, or type a distance",
                false,
            );
        }
        MenuAction::Rotate => {
            app.set_tool(ToolKind::Rotate);
            app.say("Rotate: click the centre of rotation", false);
        }
        MenuAction::Mirror => {
            app.set_tool(ToolKind::Mirror);
            app.say(
                "Mirror: click an edge or two points of the axis (Ctrl copies)",
                false,
            );
        }
        MenuAction::Delete => app.delete_selection(),
        MenuAction::Pin(p) => app.pin_selection(p),
        MenuAction::AddPoint(f) => {
            app.handles.add_point = Some(f);
            app.say(
                "Add point on edge: press on an edge of the floor and drag; Esc to cancel",
                false,
            );
        }
        MenuAction::Flip(w) => match app.doc().get(w).and_then(flip_wall) {
            Some(c) => {
                app.run(c.into());
            }
            None => app.say("This wall cannot be flipped", true),
        },
        MenuAction::Join {
            wall,
            at_start,
            state,
        } => {
            let mut c = set_wall(wall);
            if at_start {
                c.join_start = Some(state);
            } else {
                c.join_end = Some(state);
            }
            app.run(c.into());
        }
        MenuAction::EditForm(f) => super::type_edit::on_double_click(app, f),
    }
}

/// `set_wall` changing nothing yet.
fn set_wall(wall: ElementId) -> SetWall {
    SetWall {
        level: None,
        wall,
        start: None,
        end: None,
        mid: None,
        base_offset: None,
        height: None,
        top_level: None,
        top_offset: None,
        location_line: None,
        join_start: None,
        join_end: None,
    }
}

/// Flip a wall (Revit's flip arrows): reverse its curve, which swaps the
/// exterior and interior sides about the location line, and swap the end
/// join states with it.
fn flip_wall(e: &Element) -> Option<SetWall> {
    let w = e.as_wall()?;
    let mut c = set_wall(e.id);
    c.start = Some(w.curve.end());
    c.end = Some(w.curve.start());
    if let Curve::Arc(_) = w.curve {
        c.mid = Some(w.curve.point_at(0.5));
    }
    c.join_start = Some(w.join_end);
    c.join_end = Some(w.join_start);
    Some(c)
}

/// Grips of an element (model mm): wall ends and mid, floor vertices and
/// edge midpoints (at the floor's top), one shape handle per planar Form face.
fn grips_of(doc: &Document, e: &Element) -> Vec<Grip> {
    let grip = |kind, at| Grip {
        element: e.id,
        kind,
        at,
    };
    match &e.body {
        ElementBody::Wall(w) => {
            let Ok(l) = generate::wall_layout(doc, e, w) else {
                return Vec::new();
            };
            let at = |p: Point3| Point3::new(p.x, p.y, l.z0);
            vec![
                grip(GripKind::WallEnd { at_start: true }, at(w.curve.start())),
                grip(GripKind::WallEnd { at_start: false }, at(w.curve.end())),
                grip(GripKind::WallMove, at(w.curve.point_at(0.5))),
            ]
        }
        ElementBody::Floor(f) => {
            let Some(z) = e.bounding_box().map(|b| b.max.z) else {
                return Vec::new();
            };
            let at = |p: Point2| Point3::new(p.x, p.y, z);
            let mut v: Vec<Grip> = f
                .outer
                .iter()
                .enumerate()
                .map(|(i, p)| grip(GripKind::FloorVertex(i), at(*p)))
                .collect();
            v.extend(
                edge_midpoints(&f.outer)
                    .into_iter()
                    .map(|(i, m)| grip(GripKind::FloorEdge(i), at(m))),
            );
            v
        }
        ElementBody::ModelCurve(m) => curve_grip_points(m)
            .into_iter()
            .enumerate()
            .map(|(i, p)| grip(GripKind::CurvePoint(i), p))
            .collect(),
        ElementBody::Form(f) => shape_faces(&f.body)
            .into_iter()
            .map(|(face, at, _)| grip(GripKind::ShapeFace(face), at))
            .collect(),
        ElementBody::MepCurve(_) => {
            let Some((a, b)) = crate::tools::mep::curve_ends(doc, e.id) else {
                return Vec::new();
            };
            let mut v = vec![
                grip(GripKind::MepEnd { at_start: true }, a),
                grip(GripKind::MepEnd { at_start: false }, b),
            ];
            v.extend(
                crate::tools::mep::open_ends(doc, e.id)
                    .into_iter()
                    .map(|(i, at, _)| grip(GripKind::MepPlus(i), at)),
            );
            v
        }
        ElementBody::TextNote(n) => {
            let mut v = vec![grip(GripKind::NoteMove, n.origin)];
            v.extend(
                n.leaders
                    .iter()
                    .enumerate()
                    .map(|(i, l)| grip(GripKind::NoteLeaderEnd(i), l.end)),
            );
            if let (Some(w), Some(x)) = (n.width, note_x(n)) {
                v.push(grip(GripKind::NoteWidth, n.origin + x * w.mm()));
            }
            v
        }
        ElementBody::Dimension(d) => match (d.segments().first(), d.segments().last()) {
            (Some(a), Some(b)) => vec![grip(GripKind::DimensionLine, a[0] + (b[1] - a[0]) * 0.5)],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The text direction of a note lying in a plane (`None`: camera-facing).
fn note_x(n: &ferro_core::model::text_note::TextNote) -> Option<Vec3> {
    match n.facing {
        ferro_core::model::text_note::TextFacing::Plane { x_dir, .. } => {
            x_dir.normalize().map(|u| u.as_vec())
        }
        _ => None,
    }
}

/// The unit direction a positive offset moves a dimension line: the plane
/// normal × the measured direction (as `Dimension::segments`).
fn dimension_side(d: &ferro_core::model::dimension::Dimension) -> Option<Vec3> {
    let p = d.points();
    let n = d.unit_normal()?;
    let raw = match (d.kind, d.direction) {
        (ferro_core::model::dimension::DimensionKind::Linear, Some(v)) => v,
        _ => *p.last()? - *p.first()?,
    };
    let a = (raw - n * raw.dot(n)).normalize()?.as_vec();
    Some(n.cross(a))
}

/// A text note's command after its grip `k` moved to `to`.
fn note_moved(
    id: ElementId,
    n: &ferro_core::model::text_note::TextNote,
    k: GripKind,
    to: Point3,
) -> Option<AnyCommand> {
    let mut args = serde_json::json!({ "text_note": id });
    match k {
        GripKind::NoteMove => args["origin"] = serde_json::json!(to),
        GripKind::NoteLeaderEnd(i) => {
            let mut leaders = n.leaders.clone();
            leaders.get_mut(i)?.end = to;
            args["leaders"] = serde_json::to_value(leaders).ok()?;
        }
        GripKind::NoteWidth => {
            let w = (to - n.origin).dot(note_x(n)?);
            if w <= SHORT_CURVE_TOL {
                return None;
            }
            args["width"] = serde_json::json!(w);
        }
        _ => return None,
    }
    AnyCommand::from_tool("set_text_note", &args).ok()
}

/// A dimension's offset after its line grip moved by `delta`, mm.
fn dimension_offset(d: &ferro_core::model::dimension::Dimension, delta: Vec3) -> Option<f64> {
    let t = delta.dot(dimension_side(d)?);
    (t.abs() > VERTEX_TOL).then(|| d.offset.mm() + t)
}

/// Tooltip of a grip.
fn grip_tip(k: GripKind) -> &'static str {
    match k {
        GripKind::WallEnd { .. } => "Drag the wall end (snaps)",
        GripKind::WallMove => "Drag to move the wall",
        GripKind::FloorVertex(_) => "Drag the floor corner",
        GripKind::FloorEdge(_) => "Drag to add a corner on this edge",
        GripKind::ShapeFace(_) => "Drag to move the face (adjacent faces stretch)",
        GripKind::CurvePoint(_) => "Drag the model line's point (snaps)",
        GripKind::MepEnd { .. } => "Drag the end (snaps; connected fittings follow)",
        GripKind::MepPlus(_) => "Drag to draw on from this open end",
        GripKind::NoteMove => "Drag to move the text (leaders keep their ends)",
        GripKind::NoteLeaderEnd(_) => "Drag the leader's end (snaps)",
        GripKind::NoteWidth => "Drag to change the text width",
        GripKind::DimensionLine => "Drag to move the dimension line",
    }
}

/// Where grip `g` is drawn: its projection; an MEP `+` sits
/// [`PLUS_OUT`] beyond the open end along the curve on screen.
fn grip_screen(doc: &Document, fc: &dyn Projector, g: &Grip) -> Option<Pos2> {
    let q = fc.project(g.at)?;
    let c = Pos2::new(q[0], q[1]);
    let GripKind::MepPlus(_) = g.kind else {
        return Some(c);
    };
    let (a, b) = crate::tools::mep::curve_ends(doc, g.element)?;
    let other = if a.distance_to(g.at) < b.distance_to(g.at) {
        b
    } else {
        a
    };
    let o = fc.project(other)?;
    let d = c - Pos2::new(o[0], o[1]);
    Some(if d.length() > 0.5 {
        c + d.normalized() * PLUS_OUT
    } else {
        c + Vec2::new(PLUS_OUT, 0.0)
    })
}

/// Start the element's MEP tool on `<tool>.from_connector` with open
/// connector `index` of `element` picked (the `+` glyph).
fn draw_on_from(app: &mut FerroApp, element: ElementId, index: u32) {
    let Some((kind, key, pick)) = crate::tools::mep::from_open_end(app.doc(), element, index)
    else {
        return;
    };
    app.interaction.selection_mut().clear();
    app.handles = HandleState::default();
    app.set_tool(kind);
    app.interaction.tool_mut().set_method_key(&key);
    app.interaction.tool_mut().seed_pick(pick);
}

/// Begin dragging `g`.
fn start_drag(app: &mut FerroApp, g: Grip, ends_add_point: bool) {
    // A shape handle snaps to the element's own other corners too.
    let skip: &[ElementId] = match g.kind {
        GripKind::ShapeFace(_) => &[],
        _ => &[g.element],
    };
    let scene = Some(SnapScene::from_document_editing(
        app.doc(),
        skip,
        app.sub_editing(),
    ));
    app.handles.menu_for = None;
    app.handles.drag = Some(Drag {
        grip: g,
        current: g.at,
        scene,
        ends_add_point,
        from: None,
        snapped: None,
    });
}

/// The length typed in the value box while a grip is held, mm: how far the
/// grip moves along the dragged direction (ADR 0030 §4).
fn typed_length(app: &FerroApp) -> Option<f64> {
    let t = app.vcb.trim();
    if t.is_empty() {
        return None;
    }
    crate::units::parse_length(&app.doc().project().settings.units, t).filter(|l| l.is_finite())
}

/// Move the dragged grip to the pointer: snapped on the grip's horizontal
/// plane, or along the face normal for a Form face.
fn update_drag(app: &mut FerroApp, fc: &crate::camera::FrameCamera, pointer: Option<Pos2>) {
    let Some(p) = pointer else { return };
    if let Some(d) = app.handles.drag.as_mut() {
        if d.from.is_some_and(|f| f.distance(p) < CLICK_SLOP) {
            d.current = d.grip.at;
            return;
        }
    }
    let ray = fc.ray([p.x, p.y]);
    let anchor = app.handles.drag.as_ref().and_then(|d| match d.grip.kind {
        GripKind::WallEnd { at_start } => app
            .doc()
            .get(d.grip.element)
            .and_then(|e| e.as_wall())
            .map(|w| {
                let o = if at_start {
                    w.curve.end()
                } else {
                    w.curve.start()
                };
                Point3::new(o.x, o.y, d.grip.at.z)
            }),
        GripKind::MepEnd { at_start } => crate::tools::mep::curve_ends(app.doc(), d.grip.element)
            .map(|(a, b)| if at_start { b } else { a }),
        _ => Some(d.grip.at),
    });
    let frame = app.axis_frame();
    let normal = app
        .handles
        .drag
        .as_ref()
        .and_then(|d| shape_normal(app.doc(), &d.grip));
    let riser = app.handles.drag.as_ref().and_then(|d| match d.grip.kind {
        GripKind::MepEnd { at_start } => {
            crate::tools::mep::riser_axis(app.doc(), d.grip.element, at_start)
        }
        _ => None,
    });
    let Some(d) = app.handles.drag.as_mut() else {
        return;
    };
    let z = d.grip.at.z;
    let settings = SnapSettings {
        ground_z: z,
        frame,
        ..Default::default()
    };
    if let Some(u) = riser {
        let s = d
            .scene
            .as_ref()
            .and_then(|sc| snap(sc, &ray, [p.x, p.y], fc, None, &settings));
        if let Some(t) = crate::tools::distance_along(d.grip.at, u, s, &ray) {
            d.current = d.grip.at + u.as_vec() * t;
        }
        return;
    }
    match d.grip.kind {
        GripKind::ShapeFace(_) => {
            let Some(n) = normal.and_then(|n| n.normalize()) else {
                return;
            };
            let s = d
                .scene
                .as_ref()
                .and_then(|sc| snap(sc, &ray, [p.x, p.y], fc, None, &settings));
            let t = crate::tools::distance_along(d.grip.at, n, s, &ray);
            if let Some(t) = t {
                d.current = d.grip.at + n.as_vec() * t;
                let along = |q: Point3| (q - d.grip.at).dot(n.as_vec());
                d.snapped = s
                    .filter(|s| s.kind.is_point() && (along(s.point) - t).abs() < VERTEX_TOL)
                    .map(|s| s.kind);
            }
        }
        _ => {
            let snapped = d
                .scene
                .as_ref()
                .and_then(|sc| snap(sc, &ray, [p.x, p.y], fc, anchor, &settings))
                .map(|s| s.point)
                .or_else(|| ray_at_z(&ray, z));
            if let Some(s) = snapped {
                d.current = Point3::new(s.x, s.y, z);
            }
        }
    }
}

/// The one command a finished drag runs, or `None` when it changes
/// nothing (or would make a degenerate element).
fn drag_command(doc: &Document, d: &Drag) -> Option<AnyCommand> {
    let e = doc.get(d.grip.element)?;
    let delta = d.current - d.grip.at;
    let moved = delta.length() > VERTEX_TOL;
    match (&e.body, d.grip.kind) {
        (ElementBody::Wall(w), GripKind::WallEnd { at_start }) if moved => {
            let flat = |p: Point3, z: f64| Point3::new(p.x, p.y, z);
            let (s, t) = (w.curve.start(), w.curve.end());
            let (start, end) = if at_start {
                (flat(d.current, s.z), t)
            } else {
                (s, flat(d.current, t.z))
            };
            if Point2::new(start.x, start.y).distance_to(Point2::new(end.x, end.y))
                < SHORT_CURVE_TOL
            {
                return None;
            }
            let mut c = set_wall(e.id);
            c.start = Some(start);
            c.end = Some(end);
            if let Curve::Arc(_) = w.curve {
                c.mid = Some(w.curve.point_at(0.5));
            }
            Some(c.into())
        }
        (ElementBody::Wall(_), GripKind::WallMove) if moved => Some(
            MoveElements {
                elements: vec![e.id],
                vector: Vec3::new(delta.x, delta.y, 0.0),
            }
            .into(),
        ),
        (ElementBody::Floor(f), GripKind::FloorVertex(i)) if moved => {
            let points = move_vertex(&f.outer, i, flat2(d.current))?;
            Some(set_floor(e.id, points))
        }
        (ElementBody::Floor(f), GripKind::FloorEdge(i)) => {
            let points = insert_vertex(&f.outer, i, flat2(d.current))?;
            Some(set_floor(e.id, points))
        }
        (ElementBody::MepCurve(_), GripKind::MepEnd { at_start }) if moved => {
            crate::tools::mep::end_moved(doc, e.id, at_start, d.current)
        }
        (ElementBody::ModelCurve(m), GripKind::CurvePoint(i)) if moved => {
            curve_point_moved(e.id, m, i, d.current).map(|(c, _)| c.into())
        }
        (ElementBody::TextNote(n), k) if moved => note_moved(e.id, n, k, d.current),
        (ElementBody::Dimension(dim), GripKind::DimensionLine) => {
            let offset = dimension_offset(dim, delta)?;
            let args = serde_json::json!({"dimension": e.id, "offset": offset});
            AnyCommand::from_tool("set_dimension", &args).ok()
        }
        (ElementBody::Form(_), GripKind::ShapeFace(face)) => {
            let n = shape_normal(doc, &d.grip)?;
            let t = delta.dot(n);
            (t.abs() > VERTEX_TOL).then(|| {
                MoveGeometry {
                    element: e.id,
                    vertices: Vec::new(),
                    edges: Vec::new(),
                    faces: vec![face],
                    vector: n * t,
                }
                .into()
            })
        }
        _ => None,
    }
}

/// The grip points of a model line (mm): a single non-rational NURBS
/// curve's control points, else the chain's vertices (each curve's start,
/// and the last end of an open chain).
fn curve_grip_points(m: &ferro_core::model::ModelCurve) -> Vec<Point3> {
    if let [Curve::Nurbs(n)] = m.curves() {
        return if n.is_rational() {
            Vec::new()
        } else {
            n.control_points().to_vec()
        };
    }
    if m.curves().iter().any(|c| matches!(c, Curve::Nurbs(_))) {
        return Vec::new();
    }
    let mut v: Vec<Point3> = m.curves().iter().map(Curve::start).collect();
    if !m.is_closed() {
        v.push(m.end());
    }
    v
}

/// `set_model_curve` with grip point `i` moved to `p`, and the chain it
/// gives; `None` when the result is degenerate. Arcs keep their middle
/// point; a NURBS curve keeps its degree (its knots become uniform).
fn curve_point_moved(
    id: ElementId,
    m: &ferro_core::model::ModelCurve,
    i: usize,
    p: Point3,
) -> Option<(SetModelCurve, ferro_core::model::ModelCurve)> {
    let mut pts = curve_grip_points(m);
    *pts.get_mut(i)? = p;
    let mut cmd = SetModelCurve {
        model_curve: id,
        curves: Vec::new(),
        through_points: Vec::new(),
        control_points: Vec::new(),
        degree: None,
        closed: false,
        reverse: false,
    };
    if let [Curve::Nurbs(n)] = m.curves() {
        let after = ferro_core::algo::curve_from_control_points(&pts, n.degree()).ok()?;
        cmd.control_points = pts;
        cmd.degree = u32::try_from(n.degree()).ok();
        let chain = ferro_core::model::ModelCurve::from_curves(vec![Curve::Nurbs(after)]).ok()?;
        return Some((cmd, chain));
    }
    let n = m.curves().len();
    let vertex = |k: usize| pts[k % pts.len()];
    cmd.curves = m
        .curves()
        .iter()
        .enumerate()
        .map(|(k, c)| CurvePoints {
            start: vertex(k),
            end: if m.is_closed() && k + 1 == n {
                vertex(0)
            } else {
                vertex(k + 1)
            },
            mid: matches!(c, Curve::Arc(_)).then(|| c.point_at(0.5)),
        })
        .collect();
    let curves = cmd
        .curves
        .iter()
        .map(|c| c.curve().ok())
        .collect::<Option<Vec<_>>>()?;
    let chain = ferro_core::model::ModelCurve::from_curves(curves).ok()?;
    Some((cmd, chain))
}

/// `set_floor` with a new outline.
fn set_floor(floor: ElementId, points: Vec<Point2>) -> AnyCommand {
    SetFloor {
        level: None,
        floor,
        points: Some(points),
        holes: None,
        offset: None,
        slope: None,
    }
    .into()
}

/// Outward unit normal of a shape handle's face; `None` for other grips.
fn shape_normal(doc: &Document, g: &Grip) -> Option<Vec3> {
    let GripKind::ShapeFace(f) = g.kind else {
        return None;
    };
    let body = &doc.get(g.element)?.as_form()?.body;
    body.face_normal(f).ok().map(|n| n.as_vec())
}

/// Signed drag distance of a shape handle along its face normal, positive
/// outward (mm).
fn outward(doc: &Document, d: &Drag) -> Option<f64> {
    Some((d.current - d.grip.at).dot(shape_normal(doc, &d.grip)?))
}

/// Model segments of the dragged element's ghost: what it would look like
/// after release.
fn preview_segments(doc: &Document, d: &Drag) -> Vec<(Point3, Point3)> {
    let Some(e) = doc.get(d.grip.element) else {
        return Vec::new();
    };
    let delta = d.current - d.grip.at;
    match (&e.body, d.grip.kind) {
        (ElementBody::Wall(w), GripKind::WallEnd { .. } | GripKind::WallMove) => {
            let Ok(l) = generate::wall_layout(doc, e, w) else {
                return Vec::new();
            };
            let mut pts: Vec<Point3> = w.curve.tessellate();
            match d.grip.kind {
                GripKind::WallEnd { at_start: true } => {
                    if let Some(p) = pts.first_mut() {
                        *p = d.current;
                    }
                }
                GripKind::WallEnd { at_start: false } => {
                    if let Some(p) = pts.last_mut() {
                        *p = d.current;
                    }
                }
                _ => {
                    for p in &mut pts {
                        *p += Vec3::new(delta.x, delta.y, 0.0);
                    }
                }
            }
            let base: Vec<Point3> = pts.iter().map(|p| Point3::new(p.x, p.y, l.z0)).collect();
            let top: Vec<Point3> = pts.iter().map(|p| Point3::new(p.x, p.y, l.z1)).collect();
            let mut v = Vec::new();
            for line in [&base, &top] {
                v.extend(line.windows(2).map(|s| (s[0], s[1])));
            }
            if let (Some(a), Some(b)) = (base.first(), top.first()) {
                v.push((*a, *b));
            }
            if let (Some(a), Some(b)) = (base.last(), top.last()) {
                v.push((*a, *b));
            }
            v
        }
        (ElementBody::Floor(f), GripKind::FloorVertex(_) | GripKind::FloorEdge(_)) => {
            let outline = match d.grip.kind {
                GripKind::FloorVertex(i) => move_vertex(&f.outer, i, flat2(d.current)),
                GripKind::FloorEdge(i) => insert_vertex(&f.outer, i, flat2(d.current)),
                _ => None,
            };
            let z = d.grip.at.z;
            outline
                .map(|o| {
                    let at = |p: Point2| Point3::new(p.x, p.y, z);
                    (0..o.len())
                        .map(|i| (at(o[i]), at(o[(i + 1) % o.len()])))
                        .collect()
                })
                .unwrap_or_default()
        }
        (ElementBody::ModelCurve(m), GripKind::CurvePoint(i)) => {
            curve_point_moved(e.id, m, i, d.current)
                .map(|(_, after)| after.polyline().windows(2).map(|w| (w[0], w[1])).collect())
                .unwrap_or_default()
        }
        (ElementBody::MepCurve(_), GripKind::MepEnd { at_start }) => {
            crate::tools::mep::curve_ends(doc, e.id)
                .map(|(a, b)| {
                    let to = crate::tools::mep::end_moved_to(doc, e.id, at_start, d.current)
                        .unwrap_or(d.grip.at);
                    vec![if at_start { (to, b) } else { (a, to) }]
                })
                .unwrap_or_default()
        }
        (ElementBody::TextNote(n), GripKind::NoteMove) => {
            let mut v = vec![(d.grip.at, d.current)];
            v.extend(n.leaders.iter().map(|l| (d.current, l.end)));
            v
        }
        (ElementBody::TextNote(n), GripKind::NoteLeaderEnd(_) | GripKind::NoteWidth) => {
            vec![(n.origin, d.current)]
        }
        (ElementBody::Dimension(dim), GripKind::DimensionLine) => {
            let shift = dimension_side(dim).map_or(Vec3::ZERO, |s| s * delta.dot(s));
            let segs: Vec<[Point3; 2]> = dim
                .segments()
                .iter()
                .map(|s| [s[0] + shift, s[1] + shift])
                .collect();
            let ends = segs.iter().map(|s| s[0]).chain(segs.last().map(|s| s[1]));
            let mut v: Vec<(Point3, Point3)> = segs.iter().map(|s| (s[0], s[1])).collect();
            v.extend(dim.points().into_iter().zip(ends));
            v
        }
        (ElementBody::Form(f), GripKind::ShapeFace(face)) => {
            let (Some(n), Some(t)) = (shape_normal(doc, &d.grip), outward(doc, d)) else {
                return Vec::new();
            };
            face_moved_edges(&f.body, face, n * t)
        }
        _ => Vec::new(),
    }
}

/// Paint the drag preview: ghost outline, distance line and its value.
fn paint_drag(
    app: &FerroApp,
    painter: &egui::Painter,
    fc: &crate::camera::FrameCamera,
    pointer: Option<Pos2>,
) {
    let accent = crate::theme::of_painter(painter).accent;
    let Some(d) = app.handles.drag.as_ref() else {
        return;
    };
    let doc = app.doc();
    let ghost = Stroke::new(2.0, accent);
    for (a, b) in preview_segments(doc, d) {
        if let (Some(p), Some(q)) = (fc.project(a), fc.project(b)) {
            painter.line_segment([Pos2::new(p[0], p[1]), Pos2::new(q[0], q[1])], ghost);
        }
    }
    let (Some(a), Some(b)) = (fc.project(d.grip.at), fc.project(d.current)) else {
        return;
    };
    let (a, b) = (Pos2::new(a[0], a[1]), Pos2::new(b[0], b[1]));
    painter.extend(Shape::dashed_line(
        &[a, b],
        Stroke::new(1.0, icons::WARM),
        5.0,
        3.0,
    ));
    painter.circle_filled(a, 3.0, icons::WARM);
    painter.rect_filled(
        Rect::from_center_size(b, Vec2::splat(GRIP * 2.0)),
        1.0,
        accent,
    );
    let u = &doc.project().settings.units;
    let dist = match d.grip.kind {
        GripKind::ShapeFace(_) => {
            let o = outward(doc, d).unwrap_or(0.0);
            let s = units::length(u, o.abs());
            let sign = if o < 0.0 { "−" } else { "+" };
            match d.snapped {
                Some(k) => format!("{sign}{s} · {}", k.label()),
                None => format!("{sign}{s}"),
            }
        }
        GripKind::FloorEdge(_) if (d.current - d.grip.at).length() <= VERTEX_TOL => {
            "new corner".to_string()
        }
        _ => units::length(u, (d.current - d.grip.at).length()),
    };
    let at = pointer.unwrap_or(b) + Vec2::new(16.0, 12.0);
    let galley = painter.layout_no_wrap(dist, egui::FontId::monospace(13.0), Color32::WHITE);
    let bg = Rect::from_min_size(at, galley.size()).expand2(Vec2::new(6.0, 3.0));
    painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(30, 34, 42, 230));
    painter.galley(at, galley, Color32::WHITE);
}

/// Paint one grip at screen position `c`.
fn paint_grip(
    painter: &egui::Painter,
    fc: &dyn Projector,
    doc: &Document,
    g: &Grip,
    c: Pos2,
    hot: bool,
) {
    let accent = crate::theme::of_painter(painter).accent;
    let fill = if hot { icons::WARM } else { accent };
    let outline = Stroke::new(1.5, Color32::WHITE);
    let grow = if hot { 1.5 } else { 0.0 };
    match g.kind {
        GripKind::WallEnd { .. }
        | GripKind::FloorVertex(_)
        | GripKind::CurvePoint(_)
        | GripKind::MepEnd { .. }
        | GripKind::NoteLeaderEnd(_)
        | GripKind::DimensionLine => {
            let r = Rect::from_center_size(c, Vec2::splat((GRIP + grow) * 2.0));
            painter.rect_filled(r, 1.0, fill);
            painter.rect_stroke(r, 1.0, outline, egui::StrokeKind::Outside);
        }
        GripKind::MepPlus(_) => {
            let r = 7.0 + grow;
            painter.circle_filled(c, r, fill);
            painter.circle_stroke(c, r, outline);
            let w = Stroke::new(2.0, Color32::WHITE);
            painter.line_segment([c - Vec2::new(4.0, 0.0), c + Vec2::new(4.0, 0.0)], w);
            painter.line_segment([c - Vec2::new(0.0, 4.0), c + Vec2::new(0.0, 4.0)], w);
        }
        GripKind::FloorEdge(_) | GripKind::NoteWidth => {
            let r = 3.5 + grow;
            painter.circle_filled(c, r, Color32::WHITE);
            painter.circle_stroke(c, r, Stroke::new(1.5, fill));
        }
        GripKind::WallMove | GripKind::NoteMove => {
            let r = 9.0 + grow;
            painter.circle_filled(c, r, fill);
            painter.circle_stroke(c, r, outline);
            icons::paint_mono(
                painter,
                Rect::from_center_size(c, Vec2::splat(r * 1.5)),
                Icon::Move,
                Color32::WHITE,
            );
        }
        GripKind::ShapeFace(_) => {
            // A triangle pointing out of the face, in screen space.
            let size = doc
                .get(g.element)
                .and_then(|e| e.bounding_box())
                .map(|b| (b.max - b.min).length() * 0.1)
                .unwrap_or(100.0)
                .max(1.0);
            let dir = shape_normal(doc, g)
                .and_then(|n| fc.project(g.at + n * size))
                .map(|q| Vec2::new(q[0] - c.x, q[1] - c.y))
                .filter(|v| v.length() > 0.5)
                .map(|v| v.normalized());
            match dir {
                Some(d) => {
                    let k = 1.0 + grow / 6.0;
                    let n = Vec2::new(-d.y, d.x);
                    let pts = vec![
                        c + d * 8.0 * k,
                        c - d * 4.0 * k + n * 6.0 * k,
                        c - d * 4.0 * k - n * 6.0 * k,
                    ];
                    painter.add(Shape::convex_polygon(pts, fill, outline));
                }
                None => {
                    painter.circle_filled(c, GRIP + grow, fill);
                    painter.circle_stroke(c, GRIP + grow, outline);
                }
            }
        }
    }
}

/// The floor edge under screen point `p` (within [`EDGE_PICK_PX`]) and the
/// model point on it under the cursor (at the floor's top).
fn edge_under(
    doc: &Document,
    floor: ElementId,
    fc: &crate::camera::FrameCamera,
    p: Pos2,
) -> Option<(usize, Point3)> {
    let e = doc.get(floor)?;
    let ElementBody::Floor(f) = &e.body else {
        return None;
    };
    let z = e.bounding_box()?.max.z;
    let n = f.outer.len();
    if n < 3 {
        return None;
    }
    let at = |q: Point2| Point3::new(q.x, q.y, z);
    let mut best: Option<(usize, f32)> = None;
    for i in 0..n {
        let (a, b) = (f.outer[i], f.outer[(i + 1) % n]);
        let (Some(sa), Some(sb)) = (fc.project(at(a)), fc.project(at(b))) else {
            continue;
        };
        let dist = segment_distance_px([p.x, p.y], sa, sb);
        if dist <= EDGE_PICK_PX && best.is_none_or(|(_, d)| dist < d) {
            best = Some((i, dist));
        }
    }
    let (i, _) = best?;
    let (a, b) = (f.outer[i], f.outer[(i + 1) % n]);
    let hit = ray_at_z(&fc.ray([p.x, p.y]), z)?;
    let (q, _) = closest_on_segment2(flat2(hit), a, b)?;
    if q.distance_to(a) <= VERTEX_TOL || q.distance_to(b) <= VERTEX_TOL {
        return None;
    }
    Some((i, at(q)))
}

// ------------------------------------------------------------ pure helpers

/// `p` without its height.
fn flat2(p: Point3) -> Point2 {
    Point2::new(p.x, p.y)
}

/// Midpoint of a segment.
fn midpoint2(a: Point2, b: Point2) -> Point2 {
    Point2::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5)
}

/// Midpoints of the edges of a closed outline, with the edge index (edge
/// `i` runs from vertex `i` to `i + 1`). Zero-length edges are skipped;
/// fewer than 3 points is not an outline and has none.
fn edge_midpoints(outline: &[Point2]) -> Vec<(usize, Point2)> {
    let n = outline.len();
    if n < 3 {
        return Vec::new();
    }
    (0..n)
        .filter_map(|i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            (a.distance_to(b) > VERTEX_TOL).then(|| (i, midpoint2(a, b)))
        })
        .collect()
}

/// The outline with a new vertex `p` on edge `edge` (between vertex
/// `edge` and `edge + 1`). `None` when the edge does not exist or `p`
/// coincides with one of its ends.
fn insert_vertex(outline: &[Point2], edge: usize, p: Point2) -> Option<Vec<Point2>> {
    let n = outline.len();
    if n < 3 || edge >= n {
        return None;
    }
    let (a, b) = (outline[edge], outline[(edge + 1) % n]);
    if p.distance_to(a) <= VERTEX_TOL || p.distance_to(b) <= VERTEX_TOL {
        return None;
    }
    let mut v = outline.to_vec();
    v.insert(edge + 1, p);
    Some(v)
}

/// The outline with vertex `i` moved to `p`. `None` when `i` does not
/// exist or `p` lands on a neighbouring vertex.
fn move_vertex(outline: &[Point2], i: usize, p: Point2) -> Option<Vec<Point2>> {
    let n = outline.len();
    if n < 3 || i >= n {
        return None;
    }
    let (prev, next) = (outline[(i + n - 1) % n], outline[(i + 1) % n]);
    if p.distance_to(prev) <= VERTEX_TOL || p.distance_to(next) <= VERTEX_TOL {
        return None;
    }
    let mut v = outline.to_vec();
    v[i] = p;
    Some(v)
}

/// The 8 corners of a box.
fn box_corners(bb: &BoundingBox3) -> [Point3; 8] {
    let (a, b) = (bb.min, bb.max);
    [
        Point3::new(a.x, a.y, a.z),
        Point3::new(b.x, a.y, a.z),
        Point3::new(b.x, b.y, a.z),
        Point3::new(a.x, b.y, a.z),
        Point3::new(a.x, a.y, b.z),
        Point3::new(b.x, a.y, b.z),
        Point3::new(b.x, b.y, b.z),
        Point3::new(a.x, b.y, b.z),
    ]
}

/// The planar faces of `body` that get a shape handle (facets of a curved
/// surface do not): `(face, centroid, outward unit normal)`.
fn shape_faces(body: &Body) -> Vec<(FaceId, Point3, Vec3)> {
    body.face_ids()
        .filter_map(|f| {
            let face = body.face(f).ok()?;
            if !face.surface.is_planar() || face.smooth_group.is_some() {
                return None;
            }
            let n = body.face_normal(f).ok()?.as_vec();
            let at = polygon_centroid(&body.face_points(f).ok()?, n)?;
            Some((f, at, n))
        })
        .collect()
}

/// Area centroid of a planar polygon with normal `n`; `None` when it has
/// no area.
fn polygon_centroid(pts: &[Point3], n: Vec3) -> Option<Point3> {
    let o = *pts.first()?;
    let (mut area, mut moment) = (0.0, Vec3::ZERO);
    for w in pts.get(1..)?.windows(2) {
        let (a, b) = (w[0] - o, w[1] - o);
        let t = a.cross(b).dot(n) * 0.5;
        area += t;
        moment += (a + b) * (t / 3.0);
    }
    (area.abs() > VERTEX_TOL * VERTEX_TOL).then(|| o + moment * (1.0 / area))
}

/// The edges of `body` with the vertices of `face` moved by `v`: the
/// ghost of a shape handle drag.
fn face_moved_edges(body: &Body, face: FaceId, v: Vec3) -> Vec<(Point3, Point3)> {
    let Ok(moved) = geometry_vertices(body, &[], &[], &[face]) else {
        return Vec::new();
    };
    let at = |id, p: Point3| if moved.contains(&id) { p + v } else { p };
    body.edges()
        .filter_map(|(e, a, b)| {
            let (va, vb) = body.edge_vertices(e)?;
            Some((at(va, a), at(vb, b)))
        })
        .collect()
}

/// Index of the top screen point (smallest y, then smallest x): where the
/// handle button goes. `None` for no points.
fn top_corner(pts: &[[f32; 2]]) -> Option<usize> {
    pts.iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])))
        .map(|(i, _)| i)
}

/// Radius of a radial menu with `n` buttons, so they do not overlap.
fn ring_radius(n: usize) -> f32 {
    let needed = n as f32 * (ITEM_R * 2.0 + 6.0) / std::f32::consts::TAU;
    needed.max(44.0)
}

/// Offsets of `n` buttons on a ring of `radius`, the first at the top,
/// going clockwise on screen.
fn ring_positions(n: usize, radius: f32) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / n as f32;
            [radius * a.cos(), radius * a.sin()]
        })
        .collect()
}

/// Where `ray` meets the horizontal plane at height `z` (in front of its
/// origin), if it does.
fn ray_at_z(ray: &Ray, z: f64) -> Option<Point3> {
    let d = ray.dir.as_vec();
    if d.z.abs() < 1e-9 {
        return None;
    }
    let t = (z - ray.origin.z) / d.z;
    (t >= 0.0).then(|| ray.origin + d * t)
}

/// Closest point to `p` on segment `a`–`b`, with its parameter in 0..1;
/// `None` for a zero-length segment.
fn closest_on_segment2(p: Point2, a: Point2, b: Point2) -> Option<(Point2, f64)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len2 = dx * dx + dy * dy;
    if len2 <= VERTEX_TOL * VERTEX_TOL {
        return None;
    }
    let t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
    Some((Point2::new(a.x + dx * t, a.y + dy * t), t))
}

/// Screen distance from `p` to segment `a`–`b` (points).
fn segment_distance_px(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= f32::EPSILON {
        0.0
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
    };
    let (x, y) = (a[0] + dx * t, a[1] + dy * t);
    ((p[0] - x).powi(2) + (p[1] - y).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::math::tol;

    fn square() -> Vec<Point2> {
        vec![
            Point2::new(0.0, 0.0),
            Point2::new(4000.0, 0.0),
            Point2::new(4000.0, 3000.0),
            Point2::new(0.0, 3000.0),
        ]
    }

    fn line_chain(pts: &[Point3]) -> ferro_core::model::ModelCurve {
        let cs = pts
            .windows(2)
            .map(|w| Curve::Line(ferro_core::geom::Line::from_points(w[0], w[1]).unwrap()))
            .collect();
        ferro_core::model::ModelCurve::from_curves(cs).unwrap()
    }

    #[test]
    fn a_polyline_has_a_grip_per_vertex_and_a_drag_moves_one() {
        let pts = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 500.0),
        ];
        let m = line_chain(&pts);
        assert_eq!(curve_grip_points(&m), pts.to_vec());
        let to = Point3::new(1200.0, -300.0, 0.0);
        let (cmd, after) = curve_point_moved(ElementId(7), &m, 1, to).unwrap();
        assert_eq!(cmd.curves.len(), 2);
        assert!(after.curves()[0].end().is_almost_equal(to));
        assert!(after.end().is_almost_equal(pts[2]), "the others stay");
        // A grip past the last point is no grip.
        assert!(curve_point_moved(ElementId(7), &m, 3, to).is_none());
    }

    #[test]
    fn a_closed_chain_moves_its_shared_corner_once() {
        let pts = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(0.0, 0.0, 0.0),
        ];
        let m = line_chain(&pts);
        assert_eq!(curve_grip_points(&m).len(), 3);
        let to = Point3::new(-100.0, -100.0, 0.0);
        let (_, after) = curve_point_moved(ElementId(7), &m, 0, to).unwrap();
        assert!(after.is_closed());
        assert!(after.start().is_almost_equal(to));
        // Dropping a corner onto its neighbour leaves a degenerate curve.
        assert!(curve_point_moved(ElementId(7), &m, 0, pts[1]).is_none());
    }

    #[test]
    fn a_nurbs_curve_drags_its_control_points() {
        let cp = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 2000.0, 0.0),
            Point3::new(2000.0, 0.0, 0.0),
            Point3::new(3000.0, 1000.0, 0.0),
        ];
        let n = ferro_core::algo::curve_from_control_points(&cp, 3).unwrap();
        let m = ferro_core::model::ModelCurve::from_curves(vec![Curve::Nurbs(n)]).unwrap();
        assert_eq!(curve_grip_points(&m), cp);
        let to = Point3::new(1000.0, 3000.0, 0.0);
        let (cmd, after) = curve_point_moved(ElementId(7), &m, 1, to).unwrap();
        assert_eq!(cmd.degree, Some(3));
        assert_eq!(cmd.control_points[1], to);
        assert!(after.end().is_almost_equal(cp[3]));
    }

    #[test]
    fn midpoints_of_a_square() {
        let m = edge_midpoints(&square());
        assert_eq!(m.len(), 4);
        assert_eq!(m[0].0, 0);
        assert!(m[0].1.is_almost_equal(Point2::new(2000.0, 0.0)));
        // The closing edge (3 → 0).
        assert_eq!(m[3].0, 3);
        assert!(m[3].1.is_almost_equal(Point2::new(0.0, 1500.0)));
    }

    #[test]
    fn midpoints_skip_degenerate_edges_and_outlines() {
        let mut o = square();
        o.insert(1, Point2::new(0.0, 0.0)); // zero-length edge 0
        let m = edge_midpoints(&o);
        assert_eq!(m.len(), 4);
        assert!(m.iter().all(|(i, _)| *i != 0));
        assert!(edge_midpoints(&o[..2]).is_empty());
        assert!(edge_midpoints(&[]).is_empty());
    }

    #[test]
    fn insert_vertex_on_an_edge() {
        let o = square();
        let v = insert_vertex(&o, 1, Point2::new(4500.0, 1500.0)).unwrap();
        assert_eq!(v.len(), 5);
        assert!(v[2].is_almost_equal(Point2::new(4500.0, 1500.0)));
        assert!(v[3].is_almost_equal(o[2]));
        // The closing edge appends after the last vertex.
        let w = insert_vertex(&o, 3, Point2::new(-10.0, 1500.0)).unwrap();
        assert!(w[4].is_almost_equal(Point2::new(-10.0, 1500.0)));
    }

    #[test]
    fn insert_vertex_refuses_bad_input() {
        let o = square();
        assert!(insert_vertex(&o, 4, Point2::new(1.0, 1.0)).is_none());
        // On an end of the edge, within tolerance.
        let near = Point2::new(4000.0 + tol::VERTEX_TOL * 0.5, 0.0);
        assert!(insert_vertex(&o, 0, near).is_none());
        assert!(insert_vertex(&o[..2], 0, Point2::new(1.0, 1.0)).is_none());
    }

    #[test]
    fn move_vertex_keeps_others() {
        let o = square();
        let v = move_vertex(&o, 2, Point2::new(5000.0, 3500.0)).unwrap();
        assert!(v[2].is_almost_equal(Point2::new(5000.0, 3500.0)));
        assert!(v[0].is_almost_equal(o[0]));
        assert!(move_vertex(&o, 2, o[1]).is_none());
        assert!(move_vertex(&o, 9, o[1]).is_none());
    }

    #[test]
    fn polygon_centroid_of_square_l_shape_and_degenerate() {
        let n = Vec3::Z;
        let sq = [
            Point3::new(0.0, 0.0, 5.0),
            Point3::new(2000.0, 0.0, 5.0),
            Point3::new(2000.0, 1000.0, 5.0),
            Point3::new(0.0, 1000.0, 5.0),
        ];
        let c = polygon_centroid(&sq, n).unwrap();
        assert!(c.is_almost_equal(Point3::new(1000.0, 500.0, 5.0)));
        // L: 2×1 bar plus a 1×1 square on top of its left end, area 3.
        let l = [
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2000.0, 0.0, 0.0),
            Point3::new(2000.0, 1000.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
            Point3::new(1000.0, 2000.0, 0.0),
            Point3::new(0.0, 2000.0, 0.0),
        ];
        let c = polygon_centroid(&l, n).unwrap();
        assert!(c.is_almost_equal(Point3::new(2500.0 / 3.0, 2500.0 / 3.0, 0.0)));
        // Collinear points and too few points have no centroid.
        let line = [sq[0], sq[1], Point3::new(4000.0, 0.0, 5.0)];
        assert!(polygon_centroid(&line, n).is_none());
        assert!(polygon_centroid(&sq[..1], n).is_none());
        assert!(polygon_centroid(&[], n).is_none());
    }

    #[test]
    fn top_corner_is_the_highest_then_leftmost() {
        let pts = [[50.0, 80.0], [10.0, 20.0], [5.0, 20.0], [70.0, 90.0]];
        assert_eq!(top_corner(&pts), Some(2));
        assert_eq!(top_corner(&[]), None);
    }

    #[test]
    fn ring_starts_at_the_top_and_fits() {
        let p = ring_positions(4, 50.0);
        assert!((p[0][0]).abs() < 1e-4 && (p[0][1] + 50.0).abs() < 1e-4);
        assert!((p[1][0] - 50.0).abs() < 1e-4); // clockwise: right next
        assert!(ring_positions(0, 50.0).is_empty());
        // Neighbours never overlap.
        for n in 1..12 {
            let r = ring_radius(n);
            let q = ring_positions(n, r);
            if n > 1 {
                let d = ((q[0][0] - q[1][0]).powi(2) + (q[0][1] - q[1][1]).powi(2)).sqrt();
                assert!(d >= ITEM_R * 2.0, "n {n}: {d}");
            }
        }
    }

    #[test]
    fn segment_helpers() {
        let (q, t) = closest_on_segment2(
            Point2::new(1000.0, 500.0),
            Point2::new(0.0, 0.0),
            Point2::new(4000.0, 0.0),
        )
        .unwrap();
        assert!(q.is_almost_equal(Point2::new(1000.0, 0.0)) && tol::eq_param(t, 0.25));
        assert!(closest_on_segment2(Point2::ORIGIN, Point2::ORIGIN, Point2::ORIGIN).is_none());
        assert!((segment_distance_px([5.0, 3.0], [0.0, 0.0], [10.0, 0.0]) - 3.0).abs() < 1e-5);
        // A zero-length segment measures to its point.
        assert!((segment_distance_px([3.0, 4.0], [0.0, 0.0], [0.0, 0.0]) - 5.0).abs() < 1e-5);
        assert!(tol::eq_len(
            midpoint2(Point2::new(0.0, 0.0), Point2::new(10.0, 4.0)).y,
            2.0
        ));
    }

    #[test]
    fn rays_meet_planes_and_lines() {
        let down = Ray {
            origin: Point3::new(100.0, 200.0, 5000.0),
            dir: -ferro_core::UnitVec3::Z,
        };
        let p = ray_at_z(&down, 1000.0).unwrap();
        assert!(p.is_almost_equal(Point3::new(100.0, 200.0, 1000.0)));
        // Plane behind the ray, and a ray parallel to the plane.
        assert!(ray_at_z(&down, 6000.0).is_none());
        let flat = Ray {
            origin: Point3::ORIGIN,
            dir: ferro_core::UnitVec3::X,
        };
        assert!(ray_at_z(&flat, 10.0).is_none());
    }

    #[test]
    fn flip_swaps_ends_and_joins() {
        use ferro_core::ops::{ExecContext, SequentialIds};
        let mut s = ferro_core::Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let args = serde_json::json!({"start": [0, 0, 0], "end": [4000, 0, 0]});
        let cmd = AnyCommand::from_tool("create_wall", &args).unwrap();
        let o = s.execute(cmd, &ExecContext::user()).unwrap();
        let id: ElementId = serde_json::from_value(o.output["element"].clone()).unwrap();
        let disallow = AnyCommand::from(SetWall {
            join_end: Some(WallJoin::Disallow),
            ..set_wall(id)
        });
        s.execute(disallow, &ExecContext::user()).unwrap();
        let c = flip_wall(s.doc().get(id).unwrap()).unwrap();
        assert!(c
            .start
            .unwrap()
            .is_almost_equal(Point3::new(4000.0, 0.0, 0.0)));
        assert!(c.end.unwrap().is_almost_equal(Point3::ORIGIN));
        assert!(c.mid.is_none());
        assert_eq!(c.join_start, Some(WallJoin::Disallow));
        assert_eq!(c.join_end, Some(WallJoin::Auto));
        // The wall's grips: both ends at its base and the mid move grip.
        let g = grips_of(s.doc(), s.doc().get(id).unwrap());
        assert_eq!(g.len(), 3);
        assert!(flat2(g[2].at).is_almost_equal(Point2::new(2000.0, 0.0)));
        // Dragging the end runs one set_wall; a drop on the other end
        // (degenerate) runs nothing.
        let drag = |current| Drag {
            grip: g[1],
            current,
            scene: None,
            ends_add_point: false,
            from: None,
            snapped: None,
        };
        assert!(matches!(
            drag_command(s.doc(), &drag(Point3::new(5000.0, 0.0, g[1].at.z))),
            Some(AnyCommand::SetWall(_))
        ));
        assert!(drag_command(s.doc(), &drag(g[0].at)).is_none());
        assert!(drag_command(s.doc(), &drag(g[1].at)).is_none());
    }

    fn session() -> ferro_core::Session {
        ferro_core::Session::new(
            Document::new("t"),
            Box::new(ferro_core::ops::SequentialIds::new(1)),
        )
    }

    fn exec(s: &mut ferro_core::Session, c: AnyCommand) -> serde_json::Value {
        s.execute(c, &ferro_core::ops::ExecContext::user())
            .expect("runs")
            .output
    }

    fn make(s: &mut ferro_core::Session, tool: &str, args: serde_json::Value) -> ElementId {
        let o = exec(s, AnyCommand::from_tool(tool, &args).expect("args"));
        serde_json::from_value(o["element"].clone()).expect("element")
    }

    fn dragged(grip: Grip, current: Point3) -> Drag {
        Drag {
            grip,
            current,
            scene: None,
            ends_add_point: false,
            from: None,
            snapped: None,
        }
    }

    fn xyz(x: f64, y: f64, z: f64) -> serde_json::Value {
        serde_json::json!({"x": x, "y": y, "z": z})
    }

    #[test]
    fn text_note_grips() {
        let mut s = session();
        let note = make(
            &mut s,
            "create_text_note",
            serde_json::json!({
                "content": "Hello", "scope": "model", "origin": xyz(1000.0, 1000.0, 0.0),
                "facing": {"kind": "plane", "x_dir": xyz(1.0, 0.0, 0.0), "up": xyz(0.0, 1.0, 0.0)},
                "width": 2000, "leaders": [{"end": xyz(0.0, 0.0, 0.0)}],
            }),
        );
        let g = grips_of(s.doc(), s.doc().get(note).expect("note"));
        let kinds: Vec<GripKind> = g.iter().map(|g| g.kind).collect();
        assert!(matches!(
            kinds[..],
            [
                GripKind::NoteMove,
                GripKind::NoteLeaderEnd(0),
                GripKind::NoteWidth
            ]
        ));
        assert!(
            g[2].at.is_almost_equal(Point3::new(3000.0, 1000.0, 0.0)),
            "right edge"
        );
        let n = |s: &ferro_core::Session| match &s.doc().get(note).expect("note").body {
            ElementBody::TextNote(n) => n.clone(),
            _ => panic!("not a note"),
        };
        // Move: the origin moves, the leader keeps its end.
        let c = drag_command(s.doc(), &dragged(g[0], Point3::new(1500.0, 2000.0, 0.0)));
        exec(&mut s, c.expect("set_text_note"));
        assert!(n(&s)
            .origin
            .is_almost_equal(Point3::new(1500.0, 2000.0, 0.0)));
        assert!(n(&s).leaders[0].end.is_almost_equal(Point3::ORIGIN));
        // Leader end.
        let g = grips_of(s.doc(), s.doc().get(note).expect("note"));
        let c = drag_command(s.doc(), &dragged(g[1], Point3::new(-500.0, 300.0, 0.0)));
        exec(&mut s, c.expect("set_text_note"));
        assert!(n(&s).leaders[0]
            .end
            .is_almost_equal(Point3::new(-500.0, 300.0, 0.0)));
        // Width: along the text direction; zero or negative is no command.
        let g = grips_of(s.doc(), s.doc().get(note).expect("note"));
        let c = drag_command(s.doc(), &dragged(g[2], Point3::new(2700.0, 2600.0, 0.0)));
        exec(&mut s, c.expect("set_text_note"));
        assert!(tol::eq_len(n(&s).width.expect("width").mm(), 1200.0));
        let g = grips_of(s.doc(), s.doc().get(note).expect("note"));
        assert!(drag_command(s.doc(), &dragged(g[2], Point3::new(1000.0, 2000.0, 0.0))).is_none());
        // No move, no command; a camera-facing note has no width grip.
        assert!(drag_command(s.doc(), &dragged(g[0], g[0].at)).is_none());
        let cam = make(
            &mut s,
            "create_text_note",
            serde_json::json!({"content": "A", "scope": "model", "origin": xyz(0.0, 0.0, 0.0), "width": 1000}),
        );
        assert_eq!(grips_of(s.doc(), s.doc().get(cam).expect("note")).len(), 1);
    }

    #[test]
    fn dimension_grips() {
        let mut s = session();
        let dim = make(
            &mut s,
            "create_dimension",
            serde_json::json!({
                "references": [{"kind": "point", "at": xyz(0.0, 0.0, 0.0)}, {"kind": "point", "at": xyz(4000.0, 0.0, 0.0)}],
                "scope": "model", "offset": 500,
            }),
        );
        let g = grips_of(s.doc(), s.doc().get(dim).expect("dim"));
        assert_eq!(g.len(), 1);
        assert!(matches!(g[0].kind, GripKind::DimensionLine));
        let off = |s: &ferro_core::Session| match &s.doc().get(dim).expect("dim").body {
            ElementBody::Dimension(d) => d.offset.mm(),
            _ => panic!("not a dimension"),
        };
        let line_y = g[0].at.y;
        assert!(tol::eq_len(line_y.abs(), 500.0), "{line_y}");
        // Dragging the line 700 mm further out (and along it) sets the offset.
        let out = Point3::new(g[0].at.x + 900.0, line_y + line_y.signum() * 700.0, 0.0);
        let d = dragged(g[0], out);
        assert_eq!(preview_segments(s.doc(), &d).len(), 3, "line + 2 witnesses");
        let c = drag_command(s.doc(), &d).expect("set_dimension");
        exec(&mut s, c);
        assert!(tol::eq_len(off(&s), 1200.0), "{}", off(&s));
        // Back across the witness points: a negative offset.
        let g = grips_of(s.doc(), s.doc().get(dim).expect("dim"));
        let to = Point3::new(g[0].at.x, -line_y.signum() * 300.0, 0.0);
        let c = drag_command(s.doc(), &dragged(g[0], to)).expect("set_dimension");
        exec(&mut s, c);
        assert!(tol::eq_len(off(&s), -300.0), "{}", off(&s));
        // Along the line only: no command.
        let g = grips_of(s.doc(), s.doc().get(dim).expect("dim"));
        let along = g[0].at + Vec3::new(1000.0, 0.0, 0.0);
        assert!(drag_command(s.doc(), &dragged(g[0], along)).is_none());
    }

    #[test]
    fn floor_and_form_drags_run_one_command_each() {
        use ferro_core::ops::{ExecContext, SequentialIds};
        let mut s = ferro_core::Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let mut make = |tool: &str, args: serde_json::Value| {
            let cmd = AnyCommand::from_tool(tool, &args).unwrap();
            let o = s.execute(cmd, &ExecContext::user()).unwrap();
            serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap()
        };
        let floor = make(
            "create_floor",
            serde_json::json!({"points": [[0, 0], [4000, 0], [4000, 3000], [0, 3000]]}),
        );
        let form = make(
            "create_box",
            serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000}),
        );
        let doc = s.doc();
        let g = grips_of(doc, doc.get(floor).unwrap());
        assert_eq!(g.len(), 8, "4 corners + 4 edge midpoints");
        let drag = |grip: Grip, current| Drag {
            grip,
            current,
            scene: None,
            ends_add_point: false,
            from: None,
            snapped: None,
        };
        let points = |c: Option<AnyCommand>| match c {
            Some(AnyCommand::SetFloor(f)) => f.points.unwrap_or_default().len(),
            _ => 0,
        };
        let mid = g[4];
        assert!(matches!(mid.kind, GripKind::FloorEdge(0)));
        let pulled = mid.at + Vec3::new(0.0, -500.0, 0.0);
        assert_eq!(points(drag_command(doc, &drag(mid, pulled))), 5);
        // A midpoint released where it was still adds the corner.
        assert_eq!(points(drag_command(doc, &drag(mid, mid.at))), 5);
        assert_eq!(points(drag_command(doc, &drag(g[2], pulled))), 4);
        assert!(drag_command(doc, &drag(g[2], g[2].at)).is_none());
        assert_eq!(preview_segments(doc, &drag(mid, pulled)).len(), 5);
        // Form: one shape handle per face; the +X face 500 mm out moves
        // that face only, along its normal.
        let g = grips_of(doc, doc.get(form).unwrap());
        assert_eq!(g.len(), 6);
        let px = *g
            .iter()
            .find(|g| shape_normal(doc, g).is_some_and(|n| n.dot(Vec3::X) > 0.999))
            .unwrap();
        assert!(px.at.is_almost_equal(Point3::new(1000.0, 500.0, 500.0)));
        let out = drag(px, px.at + Vec3::new(500.0, 0.0, 0.0));
        let cmd = match drag_command(doc, &out) {
            Some(AnyCommand::MoveGeometry(c)) => {
                let GripKind::ShapeFace(f) = px.kind else {
                    panic!("{:?}", px.kind)
                };
                assert_eq!(c.faces, vec![f]);
                assert!(c.vector.is_almost_equal(Vec3::new(500.0, 0.0, 0.0)));
                c
            }
            other => panic!("{other:?}"),
        };
        // Only the normal component counts; a drag across the face or
        // within tolerance changes nothing.
        let across = drag(px, px.at + Vec3::new(0.0, 300.0, 0.0));
        assert!(drag_command(doc, &across).is_none());
        let tiny = drag(px, px.at + Vec3::new(VERTEX_TOL * 0.5, 0.0, 0.0));
        assert!(drag_command(doc, &tiny).is_none());
        let ghost = preview_segments(doc, &out);
        assert_eq!(ghost.len(), 12);
        assert!(ghost.iter().any(|(a, _)| tol::eq_len(a.x, 1500.0)));
        let faces = doc
            .get(form)
            .and_then(|e| e.geometry())
            .unwrap()
            .face_count();
        s.execute(cmd.into(), &ExecContext::user()).unwrap();
        let e = s.doc().get(form).unwrap();
        assert_eq!(e.geometry().unwrap().face_count(), faces);
        assert!(tol::eq_len(e.bounding_box().unwrap().max.x, 1500.0));
    }

    /// Headless frames: drag a wall end grip, open the radial menu, flip.
    /// Ignored by default like `ui_smoke` (it starts Ferro Link and sets
    /// `FERRO_HOME`); run with `cargo test -p ferro-app handles_ui -- --ignored`.
    #[test]
    #[ignore]
    fn handles_ui_drag_wall_end_and_menu() {
        use eframe::App as _;
        let home = std::env::temp_dir().join(format!("ferro-handles-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let mut frame = eframe::Frame::_new_kittest();
        app.new_document();
        let args = serde_json::json!({"start": [0, 0, 0], "end": [4000, 0, 0]});
        assert!(app.run(AnyCommand::from_tool("create_wall", &args).unwrap()));
        let id = *app
            .interaction
            .selection()
            .iter()
            .find(|id| app.doc().get(**id).is_some_and(|e| e.as_wall().is_some()))
            .unwrap();
        *app.interaction.selection_mut() = [id].into_iter().collect();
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
        for _ in 0..3 {
            step(&mut app, vec![]);
        }
        let rect = app.viewport_rect.unwrap();
        let fc = app.frame_camera(rect);
        let grips = grips_of(app.doc(), app.doc().get(id).unwrap());
        let end = fc.project(grips[1].at).unwrap();
        let p0 = Pos2::new(end[0], end[1]);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        step(&mut app, vec![egui::Event::PointerMoved(p0)]);
        step(&mut app, vec![button(p0, true)]);
        for k in 1..=6 {
            let p = p0 + Vec2::new(10.0 * k as f32, 0.0);
            step(&mut app, vec![egui::Event::PointerMoved(p)]);
        }
        assert!(app.handles.drag.is_some(), "the grip drag started");
        let p1 = p0 + Vec2::new(60.0, 0.0);
        step(&mut app, vec![button(p1, false)]);
        step(&mut app, vec![]);
        assert!(app.handles.drag.is_none());
        let w = app.doc().get(id).and_then(|e| e.as_wall()).unwrap();
        assert!(
            w.curve.end().distance_to(Point3::new(4000.0, 0.0, 0.0)) > 10.0,
            "the end moved: {:?}",
            w.curve.end()
        );
        assert!(w.curve.start().is_almost_equal(Point3::ORIGIN));
        assert!(app.interaction.selection().contains(&id));
        // Esc during a drag cancels it and keeps the selection.
        let end = fc
            .project(grips_of(app.doc(), app.doc().get(id).unwrap())[1].at)
            .unwrap();
        let p0 = Pos2::new(end[0], end[1]);
        let before = app.doc().get(id).unwrap().clone();
        step(&mut app, vec![egui::Event::PointerMoved(p0)]);
        step(&mut app, vec![button(p0, true)]);
        for k in 1..=4 {
            step(
                &mut app,
                vec![egui::Event::PointerMoved(
                    p0 + Vec2::new(0.0, 12.0 * k as f32),
                )],
            );
        }
        assert!(app.handles.drag.is_some());
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        };
        step(&mut app, vec![esc]);
        step(&mut app, vec![button(p0 + Vec2::new(0.0, 48.0), false)]);
        step(&mut app, vec![]);
        assert!(app.handles.drag.is_none());
        assert_eq!(app.doc().get(id), Some(&before), "nothing ran");
        assert!(
            app.interaction.selection().contains(&id),
            "Esc kept the selection"
        );
        // The handle button opens the radial menu; its Flip runs set_wall.
        let ids = handled_selection(&app);
        let (corner, _) = top_corner_of(&app, &ids, &fc).unwrap();
        let inner = rect.shrink(BUTTON_R + 4.0);
        let c = (corner + Vec2::new(-16.0, -16.0)).clamp(inner.min, inner.max);
        step(&mut app, vec![egui::Event::PointerMoved(c)]);
        step(&mut app, vec![button(c, true)]);
        step(&mut app, vec![button(c, false)]);
        assert!(app.handles.menu_for.is_some(), "menu open");
        for _ in 0..6 {
            step(&mut app, vec![]);
        }
        let items = menu_items(&app, &ids);
        let flip = items
            .iter()
            .position(|i| matches!(i.action, MenuAction::Flip(_)))
            .unwrap();
        let off = ring_positions(items.len(), ring_radius(items.len()))[flip];
        let f = c + Vec2::new(off[0], off[1]);
        let start = app
            .doc()
            .get(id)
            .and_then(|e| e.as_wall())
            .unwrap()
            .curve
            .start();
        step(&mut app, vec![egui::Event::PointerMoved(f)]);
        step(&mut app, vec![button(f, true)]);
        step(&mut app, vec![button(f, false)]);
        step(&mut app, vec![]);
        assert!(app.handles.menu_for.is_none());
        let w = app.doc().get(id).and_then(|e| e.as_wall()).unwrap();
        assert!(w.curve.end().is_almost_equal(start), "flipped");
        let _ = std::fs::remove_dir_all(&home);
    }
}

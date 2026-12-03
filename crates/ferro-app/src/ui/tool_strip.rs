//! The Tool Strip (glossary, ADR 0010 §4): SketchUp's vertical icon column
//! at the left of the viewport, inside the Viewport dock tab.
//!
//! There is no Select button: selecting is what the app does when no
//! command runs (Revit). Modify tools, Mirror and Align included, are
//! enabled when no command runs. Drawing tools are enabled when a Form is
//! being edited or nothing is selected (drawing then creates a Form), as in
//! Revit's in-place mass editor. While a command runs every button but its
//! own is dimmed. The buttons come from the command registry
//! (`registry::TOOL_STRIP`, ADR 0022).

use super::icons::{self, Icon};
use super::registry;
use crate::app::FerroApp;
use crate::tools::ToolKind;
use eframe::egui::{self, Color32, CornerRadius, Margin, Sense, Stroke, Vec2};

/// Width of the strip, points.
pub const WIDTH: f32 = 40.0;
/// Side of one button, points.
const BUTTON: f32 = 32.0;

/// Whether `k` is a drawing tool of the strip (gated by [`drawing_enabled`]).
pub fn is_drawing_tool(k: ToolKind) -> bool {
    matches!(
        k,
        ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Arc
            | ToolKind::Polygon
            | ToolKind::Freehand
            | ToolKind::PushPull
    )
}

/// Drawing tools are enabled while a Form or a parametric element that converts to Direct is edited, or nothing is selected.
pub fn drawing_enabled(app: &FerroApp) -> bool {
    app.editing_form().is_some()
        || app.selection.is_empty()
        || super::type_edit::free_target(app).is_some()
}

/// Whether `k` can start: drawing tools per [`drawing_enabled`], Push/Pull also while editing.
pub fn tool_drawable(app: &FerroApp, k: ToolKind) -> bool {
    !is_drawing_tool(k)
        || drawing_enabled(app)
        || (k == ToolKind::PushPull && app.editing.is_some())
}

/// Frame of the strip: the panel colour with a hairline on the right.
pub fn frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::new()
        .fill(style.visuals.panel_fill)
        .inner_margin(Margin::symmetric(4, 6))
        .stroke(Stroke::NONE)
}

/// Draw one square icon button; `selected` paints the accent background.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    selected: bool,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), sense);
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        let (fill, stroke) = if selected {
            (
                crate::theme::of(ui).accent.gamma_multiply(0.28),
                Stroke::new(1.0, crate::theme::of(ui).accent),
            )
        } else if resp.hovered() && enabled {
            (v.widgets.hovered.weak_bg_fill, v.widgets.hovered.bg_stroke)
        } else {
            (Color32::TRANSPARENT, Stroke::NONE)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let fg = if enabled {
            v.text_color()
        } else {
            v.weak_text_color().gamma_multiply(0.6)
        };
        icons::paint(ui.painter(), rect.shrink(size * 0.17), icon, fg);
    }
    resp
}

/// A thin separator line between strip sections.
fn gap(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().hline(
        r.x_range().shrink(6.0),
        r.center().y,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.add_space(3.0);
}

/// The tooltip of entry `e` on the strip, with why it is disabled.
fn strip_tip(app: &FerroApp, e: &registry::RegistryEntry, enabled: bool, dim: bool) -> String {
    let tip = e.tooltip(app);
    if enabled {
        tip
    } else if dim {
        format!("{tip} — finish or cancel the running command first (Esc)")
    } else {
        let why = e.state(app).enabled.err().unwrap_or_default();
        format!("{tip} — {why}")
    }
}

/// Whether entry `e` is running, and whether it can be clicked now.
fn live(app: &FerroApp, e: &registry::RegistryEntry, dim: bool) -> (bool, bool) {
    let st = e.state(app);
    (st.on, st.on || (!dim && st.enabled.is_ok()))
}

/// One tool button of the strip: the entry to run, and the button's rect.
fn tool_button(
    app: &FerroApp,
    ui: &mut egui::Ui,
    e: &'static registry::RegistryEntry,
    dim: bool,
) -> (Option<&'static registry::RegistryEntry>, egui::Rect) {
    let (running, enabled) = live(app, e, dim);
    let r = icon_button(ui, e.icon, running, enabled, BUTTON);
    super::drawn::note_in(ui, "tool_strip", e.id, e.label, r.rect);
    let rect = r.rect;
    let r = r.on_hover_text(strip_tip(app, e, enabled, dim));
    ((r.clicked() && !running).then_some(e), rect)
}

/// A flyout button: shows the running member, else the one last used, and
/// runs it; the arrow in its corner lists every member.
fn flyout_button(
    app: &FerroApp,
    ui: &mut egui::Ui,
    head: &'static str,
    ids: &'static [&'static str],
    dim: bool,
) -> Option<&'static registry::RegistryEntry> {
    let members: Vec<&'static registry::RegistryEntry> =
        ids.iter().filter_map(|id| registry::get(id)).collect();
    let key = ui.make_persistent_id(("tool_strip_flyout", head));
    let last = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(0);
    let shown = members
        .iter()
        .position(|e| e.state(app).on)
        .unwrap_or(last)
        .min(members.len().saturating_sub(1));
    let e = *members.get(shown)?;
    let (mut pick, button) = tool_button(app, ui, e, dim);
    super::drawn::note(
        ui,
        head,
        registry::get(head).map_or(head, |h| h.label),
        button,
    );
    let corner = egui::Rect::from_min_max(button.max - Vec2::splat(11.0), button.max);
    let arrow = ui.interact(corner, key.with("arrow"), Sense::click());
    let fg = ui.visuals().text_color();
    let m = corner.max - Vec2::splat(2.0);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![m, m - Vec2::new(6.0, 0.0), m - Vec2::new(0.0, 6.0)],
        fg,
        Stroke::NONE,
    ));
    super::drawn::note(ui, &super::drawn::arrow_key(head), "", corner);
    let arrow = arrow.on_hover_text("More tools");
    egui::Popup::menu(&arrow)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            for (i, m) in members.iter().enumerate() {
                let (running, enabled) = live(app, m, dim);
                let (row, resp) = ui.allocate_exact_size(Vec2::new(190.0, 26.0), Sense::click());
                if enabled && resp.hovered() {
                    ui.painter().rect_filled(
                        row,
                        CornerRadius::same(4),
                        ui.visuals().widgets.hovered.weak_bg_fill,
                    );
                }
                let fg = if enabled {
                    ui.visuals().text_color()
                } else {
                    ui.visuals().weak_text_color()
                };
                let icon =
                    egui::Rect::from_min_size(row.min + Vec2::new(4.0, 4.0), Vec2::splat(18.0));
                icons::paint(ui.painter(), icon, m.icon, fg);
                ui.painter().text(
                    egui::pos2(icon.right() + 8.0, row.center().y),
                    egui::Align2::LEFT_CENTER,
                    m.label,
                    crate::theme::typography::body(),
                    fg,
                );
                super::drawn::note_in(ui, "tool_strip", m.id, m.label, row);
                let resp = resp.on_hover_text(strip_tip(app, m, enabled, dim));
                if resp.clicked() && enabled && !running {
                    ui.data_mut(|d| d.insert_temp(key, i));
                    pick = Some(*m);
                }
            }
        });
    pick
}

/// Draw the Tool Strip into `ui` (the left side of the Viewport tab).
pub fn tool_strip(app: &mut FerroApp, ui: &mut egui::Ui) {
    let dim = super::options_bar::dim_now(app);
    app.dimmed.tool_strip = dim;
    let mut pick = None;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
            ui.vertical_centered(|ui| {
                for item in registry::TOOL_STRIP {
                    let p = match *item {
                        registry::StripItem::Gap => {
                            gap(ui);
                            None
                        }
                        registry::StripItem::Tool(id) => {
                            registry::get(id).and_then(|e| tool_button(app, ui, e, dim).0)
                        }
                        registry::StripItem::Flyout(head, ids) => {
                            flyout_button(app, ui, head, ids, dim)
                        }
                    };
                    pick = pick.or(p);
                }
            });
        });
    if let Some(e) = pick {
        registry::invoke(app, e);
    }
}

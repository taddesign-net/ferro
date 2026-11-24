//! The Tool Strip (glossary, ADR 0010 §4): SketchUp's vertical icon column
//! at the left of the viewport, inside the Viewport dock tab.
//!
//! There is no Select button: selecting is what the app does when no
//! command runs (Revit). Modify tools are enabled when no command runs.
//! Drawing tools are enabled when a Form is being edited or nothing is
//! selected (drawing then creates a Form), as in Revit's in-place mass
//! editor. While a command runs every button but its own is dimmed. Mirror
//! and Align wait for their commands (ADR pending) and are shown disabled.

use super::icons::{self, Icon};
use crate::app::FerroApp;
use crate::keymap::Target;
use crate::tools::ToolKind;
use eframe::egui::{self, Color32, CornerRadius, Margin, Sense, Stroke, Vec2};

/// Width of the strip, points.
pub const WIDTH: f32 = 40.0;
/// Side of one button, points.
const BUTTON: f32 = 32.0;

/// Tooltip of the Mirror buttons until `mirror_elements` exists.
pub const MIRROR_PENDING: &str = "Needs mirror_elements (ADR pending)";
/// Tooltip of the Align buttons until `align_elements` exists.
pub const ALIGN_PENDING: &str = "Needs align_elements (ADR pending)";

/// One entry of the strip.
#[derive(Debug, Clone, Copy)]
enum Item {
    Tool(ToolKind),
    /// Shown, disabled, with a reason.
    Pending(Icon, &'static str, &'static str),
    Gap,
}

/// Modify tools, then drawing tools.
const ITEMS: [Item; 17] = [
    Item::Tool(ToolKind::Move),
    Item::Tool(ToolKind::Rotate),
    Item::Tool(ToolKind::Scale),
    Item::Pending(Icon::Mirror, "Mirror", MIRROR_PENDING),
    Item::Pending(Icon::Align, "Align", ALIGN_PENDING),
    Item::Tool(ToolKind::Offset),
    Item::Tool(ToolKind::Eraser),
    Item::Tool(ToolKind::Paint),
    Item::Tool(ToolKind::Tape),
    Item::Gap,
    Item::Tool(ToolKind::Line),
    Item::Tool(ToolKind::Rectangle),
    Item::Tool(ToolKind::Circle),
    Item::Tool(ToolKind::Arc),
    Item::Tool(ToolKind::Polygon),
    Item::Tool(ToolKind::PushPull),
    Item::Gap,
];

/// Whether `k` is a drawing tool of the strip (gated by [`drawing_enabled`]).
pub fn is_drawing_tool(k: ToolKind) -> bool {
    matches!(
        k,
        ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Arc
            | ToolKind::Polygon
            | ToolKind::PushPull
    )
}

/// Drawing tools are enabled while a Form is edited or nothing is selected.
pub fn drawing_enabled(app: &FerroApp) -> bool {
    app.editing_form().is_some() || app.selection.is_empty()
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

/// Draw the Tool Strip into `ui` (the left side of the Viewport tab).
pub fn tool_strip(app: &mut FerroApp, ui: &mut egui::Ui) {
    let draw_ok = drawing_enabled(app);
    let dim = super::options_bar::dim_now(app);
    app.dimmed.tool_strip = dim;
    let mut pick = None;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
            ui.vertical_centered(|ui| {
                for item in ITEMS {
                    match item {
                        Item::Gap => {
                            ui.add_space(3.0);
                            let w = ui.available_width();
                            let (r, _) =
                                ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
                            ui.painter().hline(
                                r.x_range().shrink(6.0),
                                r.center().y,
                                ui.visuals().widgets.noninteractive.bg_stroke,
                            );
                            ui.add_space(3.0);
                        }
                        Item::Pending(icon, label, why) => {
                            icon_button(ui, icon, false, false, BUTTON)
                                .on_hover_text(format!("{label} — {why}"));
                        }
                        Item::Tool(k) => {
                            let running = app.tool.kind == k;
                            let enabled = running || (!dim && (!is_drawing_tool(k) || draw_ok));
                            let key = app.keymap.label_for(Target::from_tool(k));
                            let tip = if key.is_empty() {
                                k.label().to_string()
                            } else {
                                format!("{} ({key})", k.label())
                            };
                            let r = icon_button(
                                ui,
                                Icon::of_tool(k),
                                app.tool.kind == k,
                                enabled,
                                BUTTON,
                            );
                            let r = if enabled {
                                r.on_hover_text(tip)
                            } else if dim {
                                r.on_hover_text(format!(
                                    "{tip} — finish or cancel the running command first (Esc)"
                                ))
                            } else {
                                r.on_hover_text(format!(
                                    "{tip} — draws when nothing is selected or inside a Form being edited (double-click a Form)"
                                ))
                            };
                            if r.clicked() && !running {
                                pick = Some(k);
                            }
                        }
                    }
                }
            });
        });
    if let Some(k) = pick {
        app.set_tool(k);
    }
}

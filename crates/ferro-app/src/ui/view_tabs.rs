//! View tabs (glossary): a tab bar above the viewport with one tab per
//! open View, as Revit's document tabs. A click shows the view, × closes
//! its tab, + creates a 3D view. The open tabs are app state only.

use crate::app::FerroApp;
use crate::theme;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Sense, Stroke, Vec2};
use ferro_core::ElementId;

/// Height of the View tab bar, points.
pub const HEIGHT: f32 = 26.0;

/// The bar's frame.
pub fn frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::new()
        .fill(style.visuals.panel_fill)
        .inner_margin(egui::Margin {
            left: 4,
            right: 4,
            top: 3,
            bottom: 0,
        })
}

/// What a click on the bar asks for.
enum TabAction {
    Activate(ElementId),
    Close(ElementId),
    New3d,
}

/// Draw the View tab bar.
pub fn view_tabs(app: &mut FerroApp, ui: &mut egui::Ui) {
    let tabs = app.view_tabs();
    let active = app.active_view();
    let closeable = tabs.len() > 1;
    let mut action = None;
    let bottom = ui.max_rect().bottom();
    ui.painter().hline(
        ui.max_rect().x_range(),
        bottom - 0.5,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    egui::ScrollArea::horizontal()
        .id_salt("view_tabs")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                if tabs.is_empty() {
                    view_tab(ui, "3D", "3D View", true, false)
                        .0
                        .on_hover_text("Default 3D view (not saved until you change it)");
                }
                for t in &tabs {
                    let on = active == Some(t.view);
                    let (resp, close) = view_tab(ui, t.kind, &t.label, on, closeable);
                    if close {
                        action = Some(TabAction::Close(t.view));
                    } else if resp
                        .on_hover_text(format!("{} view: {}", t.kind, t.label))
                        .clicked()
                    {
                        action = Some(TabAction::Activate(t.view));
                    }
                }
                ui.add_space(2.0);
                let plus = ui
                    .add(
                        egui::Button::new(egui::RichText::new("+").size(15.0))
                            .frame(false)
                            .min_size(Vec2::new(22.0, HEIGHT - 4.0)),
                    )
                    .on_hover_text("New 3D view from what is on screen");
                if plus.clicked() {
                    action = Some(TabAction::New3d);
                }
            });
        });
    match action {
        Some(TabAction::Activate(id)) => app.activate_view(id),
        Some(TabAction::Close(id)) => app.close_view_tab(id),
        Some(TabAction::New3d) => app.new_3d_view(),
        None => {}
    }
}

/// One tab: type badge, name and (when `closeable`) a × button. Returns
/// the tab's response and whether × was clicked.
fn view_tab(
    ui: &mut egui::Ui,
    kind: &str,
    label: &str,
    selected: bool,
    closeable: bool,
) -> (egui::Response, bool) {
    let font = FontId::proportional(12.5);
    let badge_font = FontId::proportional(10.0);
    let painter = ui.painter();
    let text_w = painter
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
        .min(220.0);
    let badge_w = painter
        .layout_no_wrap(kind.to_string(), badge_font.clone(), Color32::WHITE)
        .size()
        .x
        + 8.0;
    let close_w = if closeable { 18.0 } else { 0.0 };
    let size = Vec2::new(8.0 + badge_w + 6.0 + text_w + 8.0 + close_w, HEIGHT - 3.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 11.0, rect.center().y),
        Vec2::splat(14.0),
    );
    let close_resp = closeable.then(|| {
        ui.interact(close_rect, resp.id.with("close"), Sense::click())
            .on_hover_text("Close this View tab")
    });
    let v = ui.visuals();
    let t = theme::of(ui);
    let radius = CornerRadius {
        nw: 4,
        ne: 4,
        sw: 0,
        se: 0,
    };
    if selected {
        ui.painter().rect(
            rect,
            radius,
            v.extreme_bg_color,
            v.widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        ui.painter().rect_filled(
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + 2.0)),
            radius,
            t.primary,
        );
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, radius, v.widgets.hovered.weak_bg_fill);
    }
    let c = if selected {
        v.strong_text_color()
    } else {
        v.text_color()
    };
    let badge = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 8.0, rect.center().y - 7.0),
        Vec2::new(badge_w, 14.0),
    );
    ui.painter().rect(
        badge,
        CornerRadius::same(3),
        Color32::TRANSPARENT,
        Stroke::new(1.0, v.weak_text_color()),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        kind,
        badge_font,
        v.weak_text_color(),
    );
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(badge.right() + 6.0, rect.top()),
        egui::pos2(badge.right() + 6.0 + text_w, rect.bottom()),
    );
    ui.painter().with_clip_rect(text_rect).text(
        egui::pos2(text_rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        c,
    );
    let mut closed = false;
    if let Some(cr) = close_resp {
        if cr.hovered() {
            ui.painter()
                .rect_filled(close_rect, CornerRadius::same(3), v.widgets.hovered.bg_fill);
        }
        if selected || resp.hovered() || cr.hovered() {
            let s = Stroke::new(1.3, c);
            let r = close_rect.shrink(4.0);
            ui.painter()
                .line_segment([r.left_top(), r.right_bottom()], s);
            ui.painter()
                .line_segment([r.right_top(), r.left_bottom()], s);
        }
        closed = cr.clicked();
    }
    (resp, closed)
}

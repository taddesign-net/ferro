//! The Ferro logo, drawn with egui shapes (ADR 0010 §1).
//!
//! Placeholder: an iron-orange rounded square with a white "F". The logo
//! task (M7-2.1) replaces the drawing; callers only use [`paint_logo`].

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Vec2};

/// Brand colour of the placeholder (iron oxide).
pub const BRAND: Color32 = Color32::from_rgb(196, 84, 40);

/// Allocate a `size` × `size` point square in `ui` and draw the logo in it.
///
/// The response senses clicks (the ribbon uses it as the Home button).
pub fn paint_logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_logo_in(ui.painter(), rect);
    resp
}

/// Draw the logo into `rect` (any painter: viewport overlays, About).
pub fn paint_logo_in(painter: &egui::Painter, rect: Rect) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    painter.rect_filled(r, CornerRadius::same((s * 0.22) as u8), BRAND);
    let at = |x: f32, y: f32| Pos2::new(r.min.x + x * s, r.min.y + y * s);
    let white = Color32::WHITE;
    // The F: stem, top bar, middle bar.
    painter.rect_filled(
        Rect::from_min_max(at(0.30, 0.22), at(0.44, 0.78)),
        1.0,
        white,
    );
    painter.rect_filled(
        Rect::from_min_max(at(0.30, 0.22), at(0.72, 0.35)),
        1.0,
        white,
    );
    painter.rect_filled(
        Rect::from_min_max(at(0.30, 0.45), at(0.64, 0.57)),
        1.0,
        white,
    );
}

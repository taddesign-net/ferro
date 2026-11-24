//! Edit handles (glossary, ADR 0010 §7): the handle button and radial menu
//! next to a selected element, and drag grips that run one command on
//! release (`set_wall`, `set_floor`, `move_elements`, `scale_elements`).
//!
//! Stub for M7-4: draws nothing, consumes nothing.

use crate::app::FerroApp;
use eframe::egui;

/// Draw the edit handles of the selection in `viewport_rect` and handle
/// their input. Returns `true` when a handle took the pointer this frame
/// (hover-press, click or drag): the viewport then ignores clicks, drags
/// and double clicks for tools and picking.
///
/// Called after camera navigation and before snapping / tools; what it
/// paints lands above the rendered model (the image is placed in a shape
/// slot reserved before this call). Project points with
/// `app.frame_camera(viewport_rect)`.
pub fn edit_handles(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: egui::Rect) -> bool {
    let _ = (app, ui, viewport_rect);
    false
}

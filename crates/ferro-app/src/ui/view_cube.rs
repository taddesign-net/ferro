//! The View Cube (glossary, ADR 0010 §6), top right of the viewport, and
//! its orbit settings (`app.settings.orbit_style`, saved with
//! `app.settings.save()`).
//!
//! Stub for M7-3: draws nothing yet.

use crate::app::FerroApp;
use eframe::egui;

/// Draw the View Cube in the top-right corner of `viewport_rect` and
/// handle its clicks (turning `app.camera`). Called last in the viewport,
/// so it paints over the model and overlays; its widgets, created after
/// the viewport's, get the pointer first.
pub fn view_cube(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: egui::Rect) {
    let _ = (app, ui, viewport_rect);
}

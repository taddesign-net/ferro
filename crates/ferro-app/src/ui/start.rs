//! The Start screen (glossary, ADR 0010 §2): shown instead of the
//! workspace while `app.show_start` (on launch without a file, and after
//! *File → Home*).
//!
//! Stub for M7-2.2, which adds project templates and recent projects
//! (`app.settings.recent_projects`). Leaving it: `new_document` and a
//! successful `open_path` set `show_start = false`.

use crate::app::FerroApp;
use eframe::egui::{self, RichText, Vec2};

/// Draw the Start screen filling `ui`.
pub fn start_screen(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).max(24.0));
        crate::logo::paint_logo(ui, 72.0);
        ui.add_space(8.0);
        ui.label(RichText::new("Ferro").size(28.0).strong());
        ui.add_space(16.0);
        let size = Vec2::new(200.0, 32.0);
        if ui
            .add(egui::Button::new("New project").min_size(size))
            .clicked()
        {
            app.new_document();
        }
        if ui.add(egui::Button::new("Open…").min_size(size)).clicked() {
            app.open_dialog();
        }
    });
}

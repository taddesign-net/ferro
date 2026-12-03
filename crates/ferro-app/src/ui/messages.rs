//! The Messages panel: every status message of the session (command
//! results, warnings, failures), newest at the bottom, with the session
//! time it was said.

use crate::app::FerroApp;
use crate::theme::{spacing, typography};
use eframe::egui::{self, Color32, RichText};

/// Draw the Messages panel into `ui` (the Messages dock tab).
pub fn messages_panel(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(typography::caption_text(format!(
            "{} message(s)",
            app.messages.len()
        )));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!app.messages.is_empty(), egui::Button::new("Clear"))
                .clicked()
            {
                app.messages.clear();
            }
        });
    });
    ui.separator();
    let err = Color32::from_rgb(214, 64, 56);
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .min_scrolled_height(spacing::ROW)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = spacing::GAP_Y + 2.0;
            for m in &app.messages {
                let t = m.at.saturating_duration_since(app.started).as_secs();
                let stamp = format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60);
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(stamp).font(typography::mono()).weak());
                    let text = RichText::new(&m.text);
                    let text = if m.error { text.color(err) } else { text };
                    ui.add(egui::Label::new(text).wrap());
                });
            }
        });
}

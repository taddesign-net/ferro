//! The Messages panel: every status message of the session (command
//! results, warnings, failures), newest at the bottom, with the session
//! time it was said.

use crate::app::FerroApp;
use eframe::egui::{self, Color32, RichText};

/// Draw the Messages panel into `ui` (the Messages dock tab).
pub fn messages_panel(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} message(s)", app.messages.len())).weak());
        if ui
            .add_enabled(!app.messages.is_empty(), egui::Button::new("Clear").small())
            .clicked()
        {
            app.messages.clear();
        }
    });
    ui.separator();
    let err = Color32::from_rgb(214, 64, 56);
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for m in &app.messages {
                let t = m.at.saturating_duration_since(app.started).as_secs();
                let stamp = format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(stamp).monospace().weak());
                    let text = RichText::new(&m.text).monospace();
                    ui.label(if m.error { text.color(err) } else { text });
                });
            }
        });
}

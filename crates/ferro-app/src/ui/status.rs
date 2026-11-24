//! The status bar (messages, value box, snap) and the AI proposal bar.

use crate::app::{python, FerroApp};
use eframe::egui::{self, Color32, Key, RichText};
use std::time::Duration;

impl FerroApp {
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            self.script_status(ui);
            let current = self.status.as_ref().filter(|s| {
                let keep = if s.action.is_some() { 12 } else { 6 };
                s.at.elapsed() < Duration::from_secs(keep)
            });
            let action = current.and_then(|s| s.action);
            let hint = match current {
                Some(s) if s.error => RichText::new(&s.text).color(Color32::from_rgb(200, 40, 40)),
                Some(s) => RichText::new(&s.text),
                None => RichText::new(self.tool.hint()).weak(),
            };
            ui.label(hint);
            if let Some(a) = action {
                ui.label("—");
                if ui.link(a.label()).clicked() {
                    self.status = None;
                    self.run_status_action(a);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.vcb)
                        .desired_width(160.0)
                        .hint_text("type a value"),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.apply_vcb();
                }
                ui.label(self.tool.value_label());
                self.option_status(ui);
                if let Some(s) = self.last_snap {
                    ui.label(RichText::new(s.kind.label()).weak());
                }
            });
        });
    }

    pub(crate) fn proposal_bar(&mut self, ui: &mut egui::Ui) {
        let Some(p) = &self.proposal else { return };
        let text = format!(
            "{} proposes {} change(s). Review them in the viewport.",
            p.agent, p.steps
        );
        let doc = self.session.doc();
        let target = python::target_label(&p.targets, |o| {
            doc.get(o)
                .map(|e| e.label())
                .unwrap_or_else(|| format!("#{}", o.0))
        });
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("AI")
                    .strong()
                    .color(Color32::from_rgb(120, 60, 200)),
            );
            ui.label(text);
            ui.label(
                RichText::new(target)
                    .strong()
                    .color(Color32::from_rgb(200, 120, 0)),
            );
            if ui.button("Accept").clicked() {
                self.accept_proposal();
            }
            if ui.button("Reject").clicked() {
                self.reject_proposal();
            }
        });
    }
}

//! The status bar (messages, value box, snap) and the AI proposal bar.

use crate::app::{python, FerroApp};
use crate::theme::{spacing, typography};
use eframe::egui::{self, Color32, Key, RichText};
use std::time::Duration;

/// Points kept free after a status message for its "— <action>" link.
const ACTION_W: f32 = 120.0;

impl FerroApp {
    pub(crate) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            self.script_status(ui);
            self.command_line(ui);
            let current = self.status.as_ref().filter(|s| {
                let keep = if s.action.is_some() { 12 } else { 6 };
                s.at.elapsed() < Duration::from_secs(keep)
            });
            let action = current.and_then(|s| s.action);
            let hint = match current {
                Some(s) if s.error => RichText::new(&s.text).color(Color32::from_rgb(200, 40, 40)),
                Some(s) => RichText::new(&s.text),
                None => RichText::new(self.interaction.tool().hint()).weak(),
            };
            // The value box and snap first, from the right; the message gets
            // what is left and is cut short there (a long path must not run
            // under them on a narrow window).
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.vcb)
                        .desired_width(160.0)
                        .hint_text("Type a value"),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.apply_vcb();
                }
                ui.label(typography::caption_text(
                    self.interaction.tool().value_label(),
                ));
                self.option_status(ui);
                if let Some(s) = self.last_snap {
                    ui.label(RichText::new(s.kind.label()).weak());
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    // Room for "— <action>" after the message.
                    let reserve = if action.is_some() { ACTION_W } else { 0.0 };
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - reserve).max(0.0));
                        ui.add(egui::Label::new(hint).truncate());
                    });
                    if let Some(a) = action {
                        ui.label("—");
                        if ui.link(a.label()).clicked() {
                            self.status = None;
                            self.run_status_action(a);
                        }
                    }
                });
            });
        });
    }

    /// The command line (AutoCAD): what is typed into type-to-search.
    fn command_line(&mut self, ui: &mut egui::Ui) {
        let theme = crate::theme::of(ui);
        egui::Frame::new()
            .fill(ui.visuals().extreme_bg_color)
            .stroke(egui::Stroke::new(
                1.0,
                if self.search.is_open() {
                    theme.accent
                } else {
                    theme.line
                },
            ))
            .corner_radius(egui::CornerRadius::same(spacing::RADIUS))
            .inner_margin(egui::Margin::symmetric(6, 1))
            .show(ui, |ui| {
                ui.set_width(200.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(">")
                            .font(typography::mono())
                            .color(theme.accent),
                    );
                    if self.search.is_open() {
                        ui.label(
                            RichText::new(format!("{}_", self.search.query))
                                .font(typography::mono()),
                        );
                    } else {
                        ui.label(typography::caption_text("Type a command"));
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

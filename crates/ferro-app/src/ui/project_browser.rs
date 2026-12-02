//! The Project Browser (glossary): project name, levels, views, phases,
//! design options, worksets and tags, as collapsible sections.

use crate::app::FerroApp;
use crate::units;
use eframe::egui::{self, RichText};
use ferro_core::ops::commands::*;
use ferro_core::{ElementId, Length};

impl FerroApp {
    pub(crate) fn tags_ui(&mut self, ui: &mut egui::Ui) {
        let mut all: Vec<String> = self
            .session
            .doc()
            .elements()
            .flat_map(|e| Self::tags_of(e).iter().cloned())
            .collect();
        all.sort();
        all.dedup();
        if all.is_empty() {
            ui.label(RichText::new("No tags yet.").weak());
        }
        for t in &all {
            ui.horizontal(|ui| {
                let mut shown = !self.hidden_tags.contains(t);
                if ui.checkbox(&mut shown, t).changed() {
                    self.set_tag_hidden(t, !shown);
                }
                if ui
                    .small_button("Select")
                    .on_hover_text("Select the elements with this tag")
                    .clicked()
                {
                    self.selection = self
                        .session
                        .doc()
                        .elements()
                        .filter(|e| Self::tags_of(e).contains(t))
                        .map(|e| e.id)
                        .collect();
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_tag)
                    .hint_text("tag")
                    .desired_width(90.0),
            );
            let tag = self.new_tag.trim().to_string();
            let ok = !tag.is_empty() && !self.selection.is_empty();
            if ui
                .add_enabled(ok, egui::Button::new("Tag selection"))
                .clicked()
            {
                self.tag_selection(&tag, true);
                self.new_tag.clear();
            }
            if ui.add_enabled(ok, egui::Button::new("Untag")).clicked() {
                self.tag_selection(&tag, false);
            }
        });
        if !self.hidden.is_empty()
            && ui
                .button(format!("Unhide all ({})", self.hidden.len()))
                .clicked()
        {
            self.unhide_all_in_view();
        }
    }

    pub(crate) fn levels_ui(&mut self, ui: &mut egui::Ui) {
        let levels: Vec<(ElementId, String, f64)> = self
            .session
            .doc()
            .levels()
            .iter()
            .map(|e| {
                (
                    e.id,
                    e.label(),
                    e.as_level().map(|l| l.elevation.mm()).unwrap_or(0.0),
                )
            })
            .collect();
        let u = self.doc().project().settings.units.clone();
        // Drawing on no level (z = 0). Named "Ground" only while the model
        // has no levels: beside a level called Ground it read as a second one.
        let ground = if levels.is_empty() {
            format!("Ground ({})", units::length(&u, 0.0))
        } else {
            format!("No level ({})", units::length(&u, 0.0))
        };
        if ui.radio(self.active_level.is_none(), ground).clicked() {
            self.active_level = None;
        }
        let mut commit = None;
        for (id, name, elev) in levels.iter().rev() {
            ui.horizontal(|ui| {
                if ui
                    .radio(self.active_level == Some(*id), name.as_str())
                    .clicked()
                {
                    self.active_level = Some(*id);
                }
                let v = self.level_edits.entry(*id).or_insert(*elev);
                let r = units::length_drag(ui, &u, v);
                if (r.drag_stopped() || r.lost_focus()) && (*v - elev).abs() > 1e-9 {
                    commit = Some((*id, *v));
                }
                if !r.dragged() && !r.has_focus() && (*v - elev).abs() > 1e-9 && commit.is_none() {
                    *v = *elev;
                }
            });
        }
        if let Some((level, mm)) = commit {
            self.run(
                SetLevelElevation {
                    level,
                    elevation: Length::from_mm(mm),
                }
                .into(),
            );
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_level_name)
                    .hint_text("new level")
                    .desired_width(60.0),
            );
            units::length_drag(ui, &u, &mut self.new_level_elev);
            if ui.button("+ Level").clicked() {
                let cmd = CreateLevel {
                    name: self.new_level_name.clone(),
                    elevation: Length::from_mm(self.new_level_elev),
                    is_building_storey: true,
                };
                if self.run(cmd.into()) {
                    self.suggest_level_name();
                    self.selection.clear();
                }
            }
        });
    }
}

impl FerroApp {
    /// The Project Browser panel: one collapsible section per part of the
    /// project, then the workspace roadmap note.
    pub(crate) fn project_browser(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new(RichText::new("Project").strong())
            .default_open(true)
            .show(ui, |ui| {
                let mut name = self.doc().project().name.clone();
                if ui.text_edit_singleline(&mut name).lost_focus()
                    && name != self.doc().project().name
                {
                    self.run(
                        SetProjectName {
                            name: Some(name),
                            auto_pin_datums: None,
                        }
                        .into(),
                    );
                }
            });
        egui::CollapsingHeader::new(RichText::new("Levels").strong())
            .default_open(true)
            .show(ui, |ui| self.levels_ui(ui));
        egui::CollapsingHeader::new(RichText::new("Views").strong())
            .default_open(true)
            .show(ui, |ui| self.views_ui(ui));
        egui::CollapsingHeader::new(RichText::new("Phases").strong())
            .default_open(false)
            .show(ui, |ui| self.phases_ui(ui));
        egui::CollapsingHeader::new(RichText::new("Design options").strong())
            .default_open(false)
            .show(ui, |ui| self.design_options_ui(ui));
        egui::CollapsingHeader::new(RichText::new("Worksets").strong())
            .default_open(false)
            .show(ui, |ui| self.worksets_ui(ui));
        egui::CollapsingHeader::new(RichText::new("Tags").strong())
            .default_open(false)
            .show(ui, |ui| self.tags_ui(ui));
        if let Some(note) = self.workspace.roadmap() {
            ui.separator();
            ui.label(RichText::new(self.workspace.label()).strong());
            ui.label(RichText::new(note).italics().weak());
        }
    }
}

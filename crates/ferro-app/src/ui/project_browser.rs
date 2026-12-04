//! The Project Browser (glossary): project name, levels, views, phases,
//! design options, worksets and tags, as collapsible sections.

use crate::app::FerroApp;
use crate::ui::panel;
use crate::units;
use eframe::egui;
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
            panel::empty(ui, "No tags yet.", Some("Tag the selection below."));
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
                    let ids = self
                        .session
                        .doc()
                        .elements()
                        .filter(|e| Self::tags_of(e).contains(t))
                        .map(|e| e.id)
                        .collect();
                    self.select_by_id(ids);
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
            let ok = !tag.is_empty() && !self.interaction.selection().is_empty();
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
        // A row per level, highest first, then "No level" (Revit lists
        // levels top down); the elevation edits in place on the right.
        let mut commit = None;
        for (id, name, elev) in levels.iter().rev() {
            let on = self.active_level == Some(*id);
            let mut edit = None;
            let r = panel::list_row(
                ui,
                ("level", *id),
                panel::ListRow {
                    label: name,
                    selected: on,
                    ..Default::default()
                },
                |ui| {
                    let v = self.level_edits.entry(*id).or_insert(*elev);
                    let r = units::length_drag(ui, &u, v);
                    if (r.drag_stopped() || r.lost_focus()) && (*v - elev).abs() > 1e-9 {
                        edit = Some((*id, *v));
                    }
                    if !r.dragged() && !r.has_focus() && (*v - elev).abs() > 1e-9 && edit.is_none()
                    {
                        *v = *elev;
                    }
                },
            );
            if r.on_hover_text("Draw on this level").clicked() {
                self.active_level = Some(*id);
            }
            commit = commit.or(edit);
        }
        let none = panel::list_row(
            ui,
            "level_none",
            panel::ListRow {
                label: &ground,
                selected: self.active_level.is_none(),
                ..Default::default()
            },
            |_| {},
        );
        if none.clicked() {
            self.active_level = None;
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
        panel::toolbar(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_level_name)
                    .hint_text("New level")
                    .desired_width(80.0),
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
                    self.interaction.selection_mut().clear();
                }
            }
        });
    }
}

impl FerroApp {
    /// The Project Browser panel: the project's name, then one section
    /// bar per part of the project (the panel template), then the
    /// workspace roadmap note.
    pub(crate) fn project_browser(&mut self, ui: &mut egui::Ui) {
        let mut name = self.doc().project().name.clone();
        panel::table(ui, "project", |ui| {
            panel::label(ui, "Project");
            if ui.text_edit_singleline(&mut name).lost_focus() && name != self.doc().project().name
            {
                self.run(
                    SetProjectName {
                        name: Some(name),
                        auto_pin_datums: None,
                    }
                    .into(),
                );
            }
            ui.end_row();
        });
        ui.add_space(crate::theme::spacing::GAP_Y + 2.0);
        let levels = self.doc().levels().len().to_string();
        let views = self.doc().views().len().to_string();
        panel::section(ui, "levels", "Levels", Some(&levels), true, |ui| {
            self.levels_ui(ui)
        });
        panel::section(ui, "views", "Views", Some(&views), true, |ui| {
            self.views_ui(ui)
        });
        panel::section(ui, "phases", "Phases", None, false, |ui| self.phases_ui(ui));
        panel::section(ui, "options", "Design options", None, false, |ui| {
            self.design_options_ui(ui)
        });
        panel::section(ui, "worksets", "Worksets", None, false, |ui| {
            self.worksets_ui(ui)
        });
        panel::section(ui, "tags", "Tags", None, false, |ui| self.tags_ui(ui));
        if let Some(note) = self.workspace.roadmap() {
            panel::empty(ui, self.workspace.label(), Some(note));
        }
    }
}

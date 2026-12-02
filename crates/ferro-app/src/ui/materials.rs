//! The Materials panel: the project's materials (click one to paint with
//! it), a new material row and the material editor.

use crate::app::FerroApp;
use crate::material_editor::{DraftAction, MaterialDraft};
use crate::tools::ToolKind;
use eframe::egui::{self, Color32, Sense, Vec2};
use ferro_core::model::ElementBody;
use ferro_core::ops::commands::*;
use ferro_core::ElementId;

impl FerroApp {
    pub(crate) fn materials_ui(&mut self, ui: &mut egui::Ui) {
        let mats: Vec<(ElementId, String, [f32; 3])> = self
            .session
            .doc()
            .elements()
            .filter_map(|e| match &e.body {
                ElementBody::Material(m) => Some((e.id, e.label(), m.color)),
                _ => None,
            })
            .collect();
        for (id, name, [r, g, b]) in &mats {
            ui.horizontal(|ui| {
                let c = Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::hover());
                ui.painter().rect_filled(rect, 3.0, c);
                if ui
                    .selectable_label(self.material == Some(*id), name)
                    .clicked()
                {
                    self.material = Some(*id);
                    self.set_tool(ToolKind::Paint);
                }
                if ui
                    .small_button("Edit")
                    .on_hover_text("Edit material")
                    .clicked()
                {
                    self.open_material_editor(*id);
                }
            });
        }
        self.material_editor_ui(ui);
        ui.horizontal(|ui| {
            ui.color_edit_button_rgb(&mut self.new_material_color);
            ui.add(egui::TextEdit::singleline(&mut self.new_material_name).desired_width(110.0));
            if ui.button("+ Add").clicked() {
                let [r, g, b] = self.new_material_color.map(|c| (c * 255.0).round() as u8);
                let name = self.new_material_name.trim().to_string();
                if !name.is_empty()
                    && self.run(
                        ferro_core::ops::bim_commands::CreateMaterial {
                            name,
                            color: format!("#{r:02x}{g:02x}{b:02x}"),
                            ..Default::default()
                        }
                        .into(),
                    )
                {
                    self.material = self.selection.iter().next().copied();
                    self.selection.clear();
                    self.set_tool(ToolKind::Paint);
                    self.new_material_name = format!("Material {}", mats.len() + 2);
                }
            }
        });
    }

    pub(crate) fn open_material_editor(&mut self, id: ElementId) {
        let doc = self.doc();
        self.material_draft = doc.get(id).and_then(|e| match &e.body {
            ElementBody::Material(m) => Some(MaterialDraft::from_material(id, e.label(), m)),
            _ => None,
        });
    }

    pub(crate) fn material_editor_ui(&mut self, ui: &mut egui::Ui) {
        let Some(mut draft) = self.material_draft.take() else {
            return;
        };
        if !self.doc().contains(draft.material) {
            return; // deleted (or undone) meanwhile
        }
        ui.separator();
        match draft.ui(ui) {
            DraftAction::Close => return,
            DraftAction::Apply => match draft.to_command() {
                Ok(cmd) => {
                    let id = draft.material;
                    let current = self.doc().get(id).map(|e| e.label());
                    let name = draft.name.trim().to_string();
                    if !name.is_empty() && current.as_deref() != Some(name.as_str()) {
                        self.run(
                            SetName {
                                element: id,
                                name: Some(name),
                            }
                            .into(),
                        );
                    }
                    if self.run(cmd.into()) {
                        // Show the stored (validated) values.
                        self.open_material_editor(id);
                        return;
                    }
                }
                Err(msg) => self.say(msg, true),
            },
            DraftAction::None => {}
        }
        self.material_draft = Some(draft);
    }
}

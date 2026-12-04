//! The Properties panel (Revit's Properties palette, ADR 0029): the Type
//! Selector, the filter and *Edit Type*, and the selection's rows grouped
//! as [`palette::entries`] lists them.

use crate::app::FerroApp;
use crate::ui::panel;
use crate::ui::property_grid::palette::{self, RowControl};
use crate::units;
use eframe::egui::{self, Color32, RichText};
use ferro_core::model::{keys, Category, ElementBody};
use ferro_core::ops::commands::*;
use ferro_core::{ElementId, ParamValue};

impl FerroApp {
    /// The Properties palette (ADR 0029): Type Selector, filter and *Edit
    /// Type*, then the element's rows in Revit's groups, each a framed,
    /// collapsible section; the type's own rows follow.
    pub(crate) fn properties_ui(&mut self, ui: &mut egui::Ui) {
        let u = self.doc().project().settings.units.clone();
        if self.interaction.selection().is_empty() && self.section_grip.selected {
            if let Some(p) = self.section {
                self.section_plane_properties(ui, p);
                return;
            }
        }
        if self.interaction.selection().is_empty() {
            panel::empty(
                ui,
                "Nothing selected.",
                Some("Select an element in the viewport to see its properties."),
            );
            return;
        }
        if self.interaction.selection().len() > 1 {
            let mut ids: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
            ids.sort();
            let categories: Vec<Category> = ids
                .iter()
                .filter_map(|i| self.doc().get(*i))
                .map(|e| e.category)
                .collect();
            panel::header(ui, "Multi-Select", None);
            self.filter_row_ui(ui, &palette::filter_label(&categories), None);
            panel::toolbar(ui, |ui| {
                if ui.button("Delete").clicked() {
                    self.delete_selection();
                }
            });
            return;
        }
        let Some(&id) = self.interaction.selection().iter().next() else {
            return;
        };
        let Some(e) = self.doc().get(id).cloned() else {
            self.interaction.selection_mut().clear();
            return;
        };
        self.type_selector_ui(ui, &e);
        self.filter_row_ui(ui, &palette::filter_label(&[e.category]), Some(&e));
        let rows = crate::ui::property_grid::rows(self.doc(), &e);
        let entries = palette::entries(self.doc(), &u, &e, &rows);
        let split = ui.make_persistent_id("ferro_properties_split");
        let mut start = 0;
        while start < entries.len() {
            let group = entries[start].group;
            let end = entries[start..]
                .iter()
                .position(|x| x.group != group)
                .map_or(entries.len(), |n| start + n);
            let title = group.label();
            panel::section(ui, ("ferro_prop_group", title), title, None, true, |ui| {
                ui.horizontal_top(|ui| {
                    ui.add_space(panel::INDENT);
                    ui.vertical(|ui| {
                        panel::split_table(ui, ("ferro_prop_rows", title), Some(split), |ui| {
                            for entry in &entries[start..end] {
                                self.palette_row(ui, &e, &rows, entry, &u);
                            }
                        });
                    });
                });
            });
            start = end;
        }
        // Revit's Type Properties: the type of the selection, or Duplicate
        // for a type selected in the Project Browser.
        self.type_properties_ui(ui, &e);
        if crate::ui::property_grid::is_edited_type(&e)
            && ui
                .button("Duplicate…")
                .on_hover_text("Copy this type under a new name")
                .clicked()
        {
            self.duplicate_type_for(&e, None);
        }
    }

    /// Revit's Type Selector: the element's category, a swatch and a combo
    /// of the types it can switch to (`set_element_type`).
    fn type_selector_ui(&mut self, ui: &mut egui::Ui, e: &ferro_core::Element) {
        let Some(choices) = palette::type_choices(self.doc(), e) else {
            panel::header(ui, &crate::ui::category_label(e.category), None);
            return;
        };
        let current = e
            .type_id
            .and_then(|t| self.doc().get(t))
            .map(|t| t.label())
            .unwrap_or_else(|| "—".into());
        let swatch = type_swatch(self.doc(), e);
        let mut chosen = e.type_id;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 3.0, swatch);
            ui.vertical(|ui| {
                ui.label(crate::theme::typography::caption_text(
                    crate::ui::category_label(e.category),
                ));
                let resp = egui::ComboBox::from_id_salt("ferro_type_selector")
                    .width(ui.available_width() - 4.0)
                    .selected_text(crate::theme::typography::strong_text(current))
                    .show_ui(ui, |ui| {
                        for (tid, name) in &choices {
                            ui.selectable_value(&mut chosen, Some(*tid), name);
                        }
                    });
                crate::ui::drawn::note(
                    ui,
                    "prop:type_selector",
                    "Type Selector",
                    resp.response.rect,
                );
            });
        });
        if let (Some(t), true) = (chosen, chosen != e.type_id) {
            self.run(
                ferro_core::ops::bim_commands::SetElementType {
                    element: e.id,
                    element_type: t,
                }
                .into(),
            );
        }
    }

    /// The filter combo ("Walls (1)", "Common (3)") and *Edit Type*: the
    /// Type panel for a wall or floor type, the type's own properties for
    /// another type (and the Type panel's routing preferences for an MEP
    /// curve type).
    fn filter_row_ui(&mut self, ui: &mut egui::Ui, filter: &str, e: Option<&ferro_core::Element>) {
        let target = e.and_then(|e| {
            let t = self.doc().get(e.type_id?)?;
            let layered = match t.body {
                ElementBody::WallType(_) => Some(Category::Walls),
                ElementBody::FloorType(_) => Some(Category::Floors),
                _ => None,
            };
            Some((t.id, layered))
        });
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 96.0).max(60.0);
            egui::ComboBox::from_id_salt("ferro_props_filter")
                .width(w)
                .selected_text(filter)
                .show_ui(ui, |ui| {
                    let _ = ui.selectable_label(true, filter);
                });
            let r = ui
                .add_enabled(target.is_some(), egui::Button::new("Edit Type"))
                .on_hover_text("Edit the type: every element of the type follows")
                .on_disabled_hover_text("This element has no type");
            crate::ui::drawn::note(ui, "prop:edit_type", "Edit Type", r.rect);
            if r.clicked() {
                match target {
                    Some((t, Some(category))) => {
                        crate::ui::type_edit::enter_type(self, category, t)
                    }
                    Some((t, None)) => {
                        *self.interaction.selection_mut() = [t].into_iter().collect();
                        // An MEP curve type's routing preferences are in the Type panel.
                        if crate::ui::routing_editor::target(self.doc(), &[t]).is_some() {
                            crate::ui::dock::open_panel(self, crate::ui::dock::DockPanel::Type);
                        }
                    }
                    None => {}
                }
            }
        });
        ui.add_space(2.0);
    }

    /// One palette row of `e`: name cell and value cell.
    fn palette_row(
        &mut self,
        ui: &mut egui::Ui,
        e: &ferro_core::Element,
        rows: &[crate::ui::property_grid::Row],
        entry: &palette::Entry,
        u: &ferro_core::model::project_settings::ProjectUnits,
    ) {
        let id = e.id;
        let name = |ui: &mut egui::Ui| {
            let r = panel::label(ui, &entry.label);
            if !entry.tip.is_empty() {
                r.on_hover_text(&entry.tip);
            }
        };
        match &entry.item {
            palette::RowContent::Grid(i) => {
                if let Some(r) = rows.get(*i) {
                    self.property_grid_ui(ui, std::slice::from_ref(r), "element", false);
                }
            }
            palette::RowContent::Info(v) => {
                name(ui);
                let weak = ui.visuals().weak_text_color();
                ui.label(RichText::new(v).color(weak));
                ui.end_row();
            }
            palette::RowContent::Control(w) => match w {
                RowControl::Name => {
                    name(ui);
                    let buf = match &mut self.name_edit {
                        Some((i, s)) if *i == id => s,
                        _ => {
                            &mut self
                                .name_edit
                                .insert((id, e.name.clone().unwrap_or_default()))
                                .1
                        }
                    };
                    let r = ui.text_edit_singleline(buf);
                    if r.lost_focus() {
                        let new = buf.trim().to_string();
                        let new = (!new.is_empty()).then_some(new);
                        if new != e.name {
                            self.run(
                                SetName {
                                    element: id,
                                    name: new,
                                }
                                .into(),
                            );
                        }
                    }
                    ui.end_row();
                }
                RowControl::Category => {
                    name(ui);
                    let mut cat = e.category;
                    egui::ComboBox::from_id_salt("cat")
                        .selected_text(crate::ui::category_label(cat))
                        .show_ui(ui, |ui| {
                            for c in Category::ALL.iter().filter(|c| c.classifiable_form()) {
                                ui.selectable_value(&mut cat, *c, crate::ui::category_label(*c));
                            }
                        });
                    if cat != e.category {
                        self.run(
                            SetCategory {
                                element: id,
                                category: cat,
                            }
                            .into(),
                        );
                    }
                    ui.end_row();
                }
                RowControl::Geometry => {
                    use ferro_core::model::GeometrySource;
                    let Some(src) = e.geometry_source() else {
                        return;
                    };
                    name(ui);
                    {
                        let (label, other, button, tip) = match src {
                            GeometrySource::Parametric => (
                                "Parametric",
                                GeometrySource::Direct,
                                "Edit freely",
                                "Freeze the shape so it can be edited like a SketchUp group; category, type and data stay",
                            ),
                            GeometrySource::Direct => (
                                "Direct",
                                GeometrySource::Parametric,
                                "Make parametric",
                                "Turn a plain wall or slab shape back into a parametric wall / floor",
                            ),
                        };
                        ui.label(label);
                        ui.end_row();
                        // The switch gets its own grid row: wrapped next to
                        // the value it overlapped the row below.
                        ui.label("");
                        let state = match src {
                            GeometrySource::Parametric => {
                                crate::ui::type_edit::edit_free_state(self.doc(), id)
                            }
                            GeometrySource::Direct => Ok(()),
                        };
                        let r = ui
                            .add_enabled(state.is_ok(), egui::Button::new(button).small())
                            .on_hover_text(tip)
                            .on_disabled_hover_text(state.err().unwrap_or_default());
                        crate::ui::drawn::note(ui, "prop:geometry_source", button, r.rect);
                        if r.clicked() {
                            self.run(
                                ferro_core::ops::geometry_source::SetGeometrySource {
                                    element: id,
                                    source: other,
                                }
                                .into(),
                            );
                        }
                    }
                    ui.end_row();
                }
                RowControl::Workset => self.workset_row(ui, e),
                RowControl::Layers => self.layer_rows(ui, e, u),
                RowControl::TypeQuantities => self.type_quantities_ui(ui, id),
                RowControl::View => {
                    if let ElementBody::View(v) = &e.body {
                        self.view_rows(ui, v);
                    }
                }
                RowControl::Annotation => {
                    let doc = self.doc().clone();
                    crate::ui::annotation_overlay::property_rows(ui, &doc, e);
                }
                RowControl::Phases => self.element_phase_rows(ui, e),
                RowControl::Pinned => self.pinned_row(ui, e),
                RowControl::Comments => {
                    name(ui);
                    let current = match e.param(keys::COMMENTS) {
                        Some(ParamValue::Text(t)) => t.clone(),
                        _ => String::new(),
                    };
                    let buf = match &mut self.comment_edit {
                        Some((i, s)) if *i == id => s,
                        _ => &mut self.comment_edit.insert((id, current.clone())).1,
                    };
                    if ui.text_edit_singleline(buf).lost_focus() && *buf != current {
                        let value = ParamValue::Text(buf.clone());
                        self.run(
                            SetParameter {
                                element: id,
                                key: keys::COMMENTS.into(),
                                value,
                            }
                            .into(),
                        );
                    }
                    ui.end_row();
                }
            },
        }
    }

    /// The layers of a wall or floor type: function, thickness (editable)
    /// and material, one row each.
    fn layer_rows(
        &mut self,
        ui: &mut egui::Ui,
        e: &ferro_core::Element,
        u: &ferro_core::model::project_settings::ProjectUnits,
    ) {
        let (structure, category) = match &e.body {
            ElementBody::WallType(t) => (&t.structure, Category::Walls),
            ElementBody::FloorType(t) => (&t.structure, Category::Floors),
            _ => return,
        };
        let mut edited = None;
        for (i, l) in structure.layers.iter().enumerate() {
            ui.label(format!("{:?}", l.function));
            let mat = l
                .material
                .and_then(|m| self.doc().get(m))
                .map(|m| m.label())
                .unwrap_or_else(|| "—".into());
            ui.horizontal(|ui| {
                if let Some(mm) = layer_thickness_edit(ui, u, e.id, i, l.thickness.mm()) {
                    let mut layers = structure.layers.clone();
                    layers[i].thickness = ferro_core::Length::from_mm(mm);
                    edited = Some(layers);
                }
                ui.label(mat);
            });
            ui.end_row();
        }
        if let Some(layers) = edited {
            self.run(crate::ui::type_edit::set_type_cmd(
                category,
                e.id,
                None,
                Some(layers),
            ));
        }
    }

    /// Read-only quantities of a wall / floor type from its layer materials
    /// (U-value, mass, GWP, cost per m²); "—" with the layers that lack data.
    /// The selected section plane: where it is, the side it cuts away,
    /// and Flip / Clear / Hide.
    fn section_plane_properties(&mut self, ui: &mut egui::Ui, p: crate::tools::SectionPlane) {
        let u = self.doc().project().settings.units.clone();
        panel::header(ui, "Section plane", Some(&self.active_view_label()));
        ui.add_space(crate::theme::spacing::GAP_Y);
        panel::table(ui, "section_props", |ui| {
            ui.label("View");
            ui.label(self.active_view_label());
            ui.end_row();
            ui.label("Point");
            ui.label(format!(
                "{}, {}, {}",
                units::length(&u, p.point.x),
                units::length(&u, p.point.y),
                units::length(&u, p.point.z)
            ));
            ui.end_row();
            ui.label("Cuts away");
            let n = p.normal.as_vec();
            ui.label(format!("towards ({:.2}, {:.2}, {:.2})", n.x, n.y, n.z));
            ui.end_row();
        });
        ui.horizontal(|ui| {
            if ui
                .button("Flip")
                .on_hover_text("Cut away the other side")
                .clicked()
            {
                self.set_section(Some(crate::tools::SectionPlane {
                    point: p.point,
                    normal: -p.normal,
                }));
            }
            if ui
                .button("Clear")
                .on_hover_text("Remove the section (Undo restores it)")
                .clicked()
            {
                if self.set_view_section(None) {
                    self.say("Section plane cleared (Undo restores it)", false);
                }
                self.section_grip.selected = false;
            }
            if ui
                .button("Hide")
                .on_hover_text("Draw the view uncut (Show it again from the section indicator)")
                .clicked()
            {
                self.set_section_shown(false);
                self.section_grip.selected = false;
            }
        });
    }

    pub(crate) fn type_quantities_ui(&self, ui: &mut egui::Ui, id: ElementId) {
        use ferro_core::model::structure_quantities::{StructureQuantities, StructureQuantity};
        let Some(q) = StructureQuantities::from_type(self.doc(), id) else {
            return;
        };
        let lacking = |what: StructureQuantity| -> String {
            let layers: Vec<String> = q
                .gaps
                .iter()
                .filter(|g| g.quantity == what)
                .map(|g| format!("layer {}", g.layer + 1))
                .collect();
            format!("— (no data: {})", layers.join(", "))
        };
        let rows = [
            (
                "U-value",
                StructureQuantity::UValue,
                q.u_value_w_m2k.map(|v| {
                    units::quantity(
                        &self.doc().project().settings.units,
                        ferro_core::math::QuantitySpec::UValue,
                        v,
                    )
                }),
            ),
            (
                "Mass",
                StructureQuantity::Mass,
                q.mass_kg_m2.map(|v| format!("{v:.1} kg/m²")),
            ),
            (
                "GWP A1–A3",
                StructureQuantity::Gwp,
                q.gwp_a1_a3_kgco2e_m2.map(|v| format!("{v:.1} kg CO₂e/m²")),
            ),
            (
                "Cost",
                StructureQuantity::Cost,
                q.cost_per_m2.map(|v| {
                    units::cost_per_m2(
                        v,
                        q.currency.as_deref(),
                        self.doc().project().settings.currency.as_deref(),
                    )
                }),
            ),
        ];
        let mismatch = units::currency_mismatch(
            q.currency.as_deref(),
            self.doc().project().settings.currency.as_deref(),
        );
        for (label, what, value) in rows {
            ui.label(label);
            match value {
                Some(v) if mismatch && what == StructureQuantity::Cost => ui
                    .colored_label(Color32::from_rgb(200, 120, 0), v)
                    .on_hover_text("The materials are priced in another currency than the project's; costs are not converted."),
                Some(v) => ui.label(v),
                None => ui.label(RichText::new(lacking(what)).weak()),
            };
            ui.end_row();
        }
    }
}

/// Thickness field of layer `i` of type `type_id` (mm). Returns the new
/// value once the edit is finished (drag released or value typed), so a
/// drag is one `set_*_type` and one undo step.
fn layer_thickness_edit(
    ui: &mut egui::Ui,
    u: &ferro_core::model::project_settings::ProjectUnits,
    type_id: ElementId,
    i: usize,
    current: f64,
) -> Option<f64> {
    let key = egui::Id::unique(("ferro_prop_layer_thickness", type_id, i));
    let mut mm: f64 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(current);
    let r = units::length_drag(ui, u, &mut mm);
    let mm = mm.max(0.0);
    if r.dragged() {
        ui.ctx().data_mut(|d| d.insert_temp(key, mm));
        return None;
    }
    if !(r.drag_stopped() || r.changed()) {
        return None;
    }
    ui.ctx().data_mut(|d| d.remove::<f64>(key));
    ((mm - current).abs() > ferro_core::math::tol::VERTEX_TOL).then_some(mm)
}

/// The Type Selector's swatch: the colour of the type's first material,
/// or a neutral grey.
fn type_swatch(doc: &ferro_core::model::Document, e: &ferro_core::Element) -> Color32 {
    let t = e.type_id.and_then(|t| doc.get(t));
    let material = t.and_then(|t| match &t.body {
        ElementBody::WallType(w) => w.structure.layers.iter().find_map(|l| l.material),
        ElementBody::FloorType(f) => f.structure.layers.iter().find_map(|l| l.material),
        ElementBody::ColumnType(c) => c.material,
        ElementBody::BeamType(b) => b.material,
        _ => None,
    });
    match material.and_then(|m| doc.get(m)).map(|m| &m.body) {
        Some(ElementBody::Material(m)) => {
            let [r, g, b] = m.color.map(|c| (c * 255.0).round() as u8);
            Color32::from_rgb(r, g, b)
        }
        _ => Color32::from_gray(150),
    }
}

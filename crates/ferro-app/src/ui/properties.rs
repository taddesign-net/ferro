//! The Properties panel: what the selection is and its editable
//! parameters (name, category, type, comments, phases, pin).

use crate::app::FerroApp;
use crate::ui::panel;
use crate::units;
use eframe::egui::{self, Color32, RichText};
use ferro_core::model::{keys, Category, ElementBody};
use ferro_core::ops::commands::*;
use ferro_core::{ElementId, ParamValue};

impl FerroApp {
    pub(crate) fn properties_ui(&mut self, ui: &mut egui::Ui) {
        let u = self.doc().project().settings.units.clone();
        if self.selection.is_empty() && self.section_grip.selected {
            if let Some(p) = self.section {
                self.section_plane_properties(ui, p);
                return;
            }
        }
        if self.selection.is_empty() {
            panel::empty(
                ui,
                "Nothing selected.",
                Some("Select an element in the viewport to see its properties."),
            );
            return;
        }
        if self.selection.len() > 1 {
            panel::header(
                ui,
                "Multi-Select",
                Some(&format!("{} elements", self.selection.len())),
            );
            panel::toolbar(ui, |ui| {
                if ui.button("Delete").clicked() {
                    self.delete_selection();
                }
            });
            return;
        }
        let Some(&id) = self.selection.iter().next() else {
            return;
        };
        let Some(e) = self.doc().get(id).cloned() else {
            self.selection.clear();
            return;
        };
        // Revit's palette: one section bar naming the element's category
        // and id, then its rows; its type's rows follow as a second section.
        let title = match &e.name {
            Some(n) => format!("{}: {n}", crate::ui::category_label(e.category)),
            None => crate::ui::category_label(e.category).to_string(),
        };
        let id_text = format!("#{}", e.id.0);
        panel::section(ui, "instance", &title, Some(&id_text), true, |ui| {
            panel::table(ui, "props", |ui| {
                ui.label("Id");
                ui.label(format!("{}  ·  {}", e.id, &e.uid.to_string()[..8]));
                ui.end_row();

                // The grid's own name row renames grids, worksets, types…
                // through their command (unique names checked there).
                if !crate::ui::property_grid::edits_name(&e) {
                    ui.label("Name");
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

                ui.label("Category");
                if e.as_form().is_some() {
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
                } else {
                    ui.label(crate::ui::category_label(e.category));
                }
                ui.end_row();

                if let Some(src) = e.geometry_source() {
                    use ferro_core::model::GeometrySource;
                    ui.label("Geometry");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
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
                    });
                    ui.end_row();
                }

                if let Some(l) = e.level_id.and_then(|l| self.doc().get(l)) {
                    ui.label("Level");
                    ui.label(l.label());
                    ui.end_row();
                }
                // Type: parametric walls / floors, and direct ones of that category.
                let type_of = match (&e.body, e.category) {
                    (ElementBody::Wall(_), _) | (ElementBody::Form(_), Category::Walls) => {
                        Some(true)
                    }
                    (ElementBody::Floor(_), _) | (ElementBody::Form(_), Category::Floors) => {
                        Some(false)
                    }
                    _ => None,
                };
                if let Some(is_wall) = type_of {
                    let types: Vec<(ElementId, String)> = self
                        .session
                        .doc()
                        .elements()
                        .filter(|t| {
                            if is_wall {
                                matches!(t.body, ElementBody::WallType(_))
                            } else {
                                matches!(t.body, ElementBody::FloorType(_))
                            }
                        })
                        .map(|t| (t.id, t.label()))
                        .collect();
                    let mut chosen = e.type_id;
                    ui.label("Type");
                    let current = chosen
                        .and_then(|t| self.doc().get(t))
                        .map(|t| t.label())
                        .unwrap_or_default();
                    egui::ComboBox::from_id_salt("type")
                        .selected_text(current)
                        .show_ui(ui, |ui| {
                            for (tid, name) in &types {
                                ui.selectable_value(&mut chosen, Some(*tid), name);
                            }
                        });
                    ui.end_row();
                    if let (Some(t), true) = (chosen, chosen != e.type_id) {
                        self.run(
                            ferro_core::ops::bim_commands::SetElementType {
                                element: id,
                                element_type: t,
                            }
                            .into(),
                        );
                    }
                }
                self.workset_row(ui, &e);
                match &e.body {
                    // Edited by the property grid below.
                    ElementBody::Workset(_) => {}
                    ElementBody::Form(f) => {
                        ui.label("Faces");
                        ui.label(format!(
                            "{}{}",
                            f.body.face_count(),
                            if f.body.is_closed() { "  (solid)" } else { "" }
                        ));
                        ui.end_row();
                        if let Some(bb) = f.body.bounding_box() {
                            let s = bb.size();
                            ui.label("Size");
                            ui.label(units::lengths(&u, &[s.x, s.y, s.z]));
                            ui.end_row();
                        }
                    }
                    ElementBody::Level(l) => {
                        ui.label("Elevation");
                        ui.label(units::length(&u, l.elevation.mm()));
                        ui.end_row();
                    }
                    ElementBody::Wall(_) | ElementBody::Floor(_) => {
                        for (k, label) in [
                            (keys::LENGTH, "Length"),
                            (keys::HEIGHT, "Height"),
                            (keys::THICKNESS, "Thickness"),
                        ] {
                            // The grid's Unconnected height row edits it.
                            let unconnected = matches!(
                                &e.body,
                                ElementBody::Wall(w)
                                    if matches!(w.top, ferro_core::model::bim::WallTop::Unconnected { .. })
                            );
                            if k == keys::HEIGHT && unconnected {
                                continue;
                            }
                            if let Some(ParamValue::Length(l)) = e.param(k) {
                                ui.label(label);
                                ui.label(units::length(&u, l.mm()));
                                ui.end_row();
                            }
                        }
                        if let Some(ParamValue::Area(a)) = e.param(keys::AREA) {
                            ui.label("Area");
                            ui.label(units::area(&u, *a));
                            ui.end_row();
                        }
                        if let Some(ParamValue::Volume(v)) = e.param(keys::VOLUME) {
                            ui.label("Volume");
                            ui.label(units::volume(&u, *v));
                            ui.end_row();
                        }
                    }
                    ElementBody::Opening(_) => {
                        if let Some(h) = e.host_id.and_then(|h| self.doc().get(h)) {
                            ui.label("Host");
                            ui.label(crate::ui::element_label(h));
                            ui.end_row();
                        }
                    }
                    ElementBody::WallType(ferro_core::model::bim::WallType { structure })
                    | ElementBody::FloorType(ferro_core::model::bim::FloorType { structure }) => {
                        let category = if matches!(e.body, ElementBody::FloorType(_)) {
                            Category::Floors
                        } else {
                            Category::Walls
                        };
                        ui.label("Thickness");
                        ui.label(units::length(&u, structure.thickness()));
                        ui.end_row();
                        let mut edited = None;
                        for (i, l) in structure.layers.iter().enumerate() {
                            ui.label(format!("{:?}", l.function));
                            let mat = l
                                .material
                                .and_then(|m| self.doc().get(m))
                                .map(|m| m.label())
                                .unwrap_or_else(|| "—".into());
                            ui.horizontal(|ui| {
                                if let Some(mm) =
                                    layer_thickness_edit(ui, &u, id, i, l.thickness.mm())
                                {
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
                                id,
                                None,
                                Some(layers),
                            ));
                        }
                        ui.label("");
                        if ui
                            .button("Edit type…")
                            .on_hover_text("Open the Type panel: layers, materials, name; every instance follows")
                            .clicked()
                        {
                            crate::ui::type_edit::enter_type(self, category, id);
                        }
                        ui.end_row();
                        self.type_quantities_ui(ui, id);
                    }
                    ElementBody::Material(m) => {
                        ui.label("Colour");
                        let [r, g, b] = m.color.map(|c| (c * 255.0).round() as u8);
                        ui.colored_label(Color32::from_rgb(r, g, b), "■■■");
                        ui.end_row();
                    }
                    ElementBody::View(v) => self.view_rows(ui, v),
                    ElementBody::Phase(p) => {
                        for (label, d) in [("Start", &p.start_date), ("End", &p.end_date)] {
                            ui.label(label);
                            ui.label(d.as_deref().unwrap_or("—"));
                            ui.end_row();
                        }
                    }
                    ElementBody::OptionSet(_) => {}
                    ElementBody::DesignOption(o) => {
                        ui.label("Status");
                        ui.label(o.status.as_str());
                        ui.end_row();
                        ui.label("Changes");
                        ui.label(o.changes.len().to_string());
                        ui.end_row();
                    }
                    ElementBody::Family(f) => {
                        ui.label("Host");
                        ui.label(f.family.host.name());
                        ui.end_row();
                        ui.label("Version");
                        ui.label(f.family.version.to_string());
                        ui.end_row();
                        ui.label("Types");
                        ui.label(
                            ferro_core::model::family_type::types_of(self.doc(), id)
                                .len()
                                .to_string(),
                        );
                        ui.end_row();
                    }
                    ElementBody::FamilyType(t) => {
                        ui.label("Family");
                        ui.label(
                            self.doc()
                                .get(t.family)
                                .map(|f| f.label())
                                .unwrap_or_default(),
                        );
                        ui.end_row();
                    }
                    ElementBody::FamilyInstance(i) => {
                        ui.label("Type");
                        ui.label(
                            e.type_id
                                .and_then(|t| self.doc().get(t))
                                .map(|t| t.label())
                                .unwrap_or_default(),
                        );
                        ui.end_row();
                        ui.label("Host");
                        ui.label(
                            i.host
                                .as_ref()
                                .and_then(|h| self.doc().get(h.element))
                                .map(crate::ui::element_label)
                                .unwrap_or_else(|| "—".into()),
                        );
                        ui.end_row();
                    }
                    ElementBody::ColumnType(_)
                    | ElementBody::Column(_)
                    | ElementBody::FoundationType(_)
                    | ElementBody::Foundation(_)
                    | ElementBody::BeamType(_)
                    | ElementBody::Beam(_)
                    | ElementBody::Grid(_)
                    | ElementBody::ReferencePlane(_) => self.structure_rows(ui, &u, &e),
                    ElementBody::ReferenceLine(_) | ElementBody::ReferencePoint(_) => {}
                    ElementBody::Roof(_) | ElementBody::Ceiling(_) => {
                        for (k, label) in [(keys::HEIGHT, "Height"), (keys::THICKNESS, "Thickness")]
                        {
                            if let Some(ParamValue::Length(l)) = e.param(k) {
                                ui.label(label);
                                ui.label(units::length(&u, l.mm()));
                                ui.end_row();
                            }
                        }
                        if let Some(ParamValue::Area(a)) = e.param(keys::AREA) {
                            ui.label("Area");
                            ui.label(units::area(&u, *a));
                            ui.end_row();
                        }
                        if let Some(ParamValue::Volume(v)) = e.param(keys::VOLUME) {
                            ui.label("Volume");
                            ui.label(units::volume(&u, *v));
                            ui.end_row();
                        }
                    }
                    ElementBody::RoofType(ferro_core::model::RoofType { structure })
                    | ElementBody::CeilingType(ferro_core::model::CeilingType { structure }) => {
                        ui.label("Thickness");
                        ui.label(units::length(&u, structure.thickness()));
                        ui.end_row();
                    }
                    ElementBody::Stair(_)
                    | ElementBody::Railing(_)
                    | ElementBody::Room(_)
                    | ElementBody::RoomSeparationLine(_) => {
                        if let ElementBody::Stair(st) = &e.body {
                            if let Ok(l) =
                                ferro_core::model::stair::stair_layout(self.doc(), &e, st)
                            {
                                ui.label("Risers");
                                ui.label(format!(
                                    "{} × {}",
                                    l.riser_count,
                                    units::length(&u, l.riser_height)
                                ));
                                ui.end_row();
                            }
                        }
                        for (k, label) in [(keys::LENGTH, "Length"), (keys::HEIGHT, "Height")] {
                            if let Some(ParamValue::Length(l)) = e.param(k) {
                                ui.label(label);
                                ui.label(units::length(&u, l.mm()));
                                ui.end_row();
                            }
                        }
                        if let Some(ParamValue::Area(a)) = e.param(keys::AREA) {
                            ui.label("Area");
                            ui.label(units::area(&u, *a));
                            ui.end_row();
                        }
                        if let Some(ParamValue::Volume(v)) = e.param(keys::VOLUME) {
                            ui.label("Volume");
                            ui.label(units::volume(&u, *v));
                            ui.end_row();
                        }
                    }
                    ElementBody::StairType(_) | ElementBody::RailingType(_) => {}
                    ElementBody::TextNote(_)
                    | ElementBody::TextNoteType(_)
                    | ElementBody::Dimension(_)
                    | ElementBody::DimensionType(_)
                    | ElementBody::AnnotationTag(_)
                    | ElementBody::AnnotationTagType(_) => {
                        let doc = self.doc().clone();
                        crate::ui::annotation_overlay::property_rows(ui, &doc, &e);
                    }
                    ElementBody::ModelCurve(m) => {
                        ui.label("Length");
                        ui.label(units::length(&u, m.length()));
                        ui.end_row();
                        ui.label("Curves");
                        ui.label(m.curves().len().to_string());
                        ui.end_row();
                        ui.label("Closed");
                        ui.label(if m.is_closed() { "yes" } else { "no" });
                        ui.end_row();
                    }
                    ElementBody::MepCurve(c) => {
                        let doc = self.doc().clone();
                        let (ends, _) = ferro_core::model::mep::curve::effective_ends(&doc, &e, c);
                        ui.label("Size");
                        ui.label(c.size.label());
                        ui.end_row();
                        ui.label("Length");
                        ui.label(units::length(&u, ends[0].distance_to(ends[1])));
                        ui.end_row();
                        // Revit's Reference Level, Start / End Middle
                        // Elevation and Slope (read only: moved by grips
                        // and Move, not typed here yet).
                        let level = e.level_id.and_then(|l| doc.get(l));
                        let base = level
                            .and_then(|l| l.as_level())
                            .map(|l| l.elevation.mm())
                            .unwrap_or(0.0);
                        if let Some(l) = level {
                            ui.label("Reference level");
                            ui.label(l.name.clone().unwrap_or_default());
                            ui.end_row();
                        }
                        let [a, b] = ends;
                        ui.label("Start middle elevation");
                        ui.label(units::length(&u, a.z - base));
                        ui.end_row();
                        ui.label("End middle elevation");
                        ui.label(units::length(&u, b.z - base));
                        ui.end_row();
                        let run = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
                        if run > ferro_core::math::tol::VERTEX_TOL {
                            ui.label("Slope");
                            ui.label(format!("{:.2} %", (b.z - a.z).abs() / run * 100.0));
                            ui.end_row();
                        }
                    }
                    ElementBody::MepCurveType(_)
                    | ElementBody::MepSystem(_)
                    | ElementBody::MepSystemType(_) => {}
                }
                // Editable rows generated from the body (ADR 0022
                // amendment 2): each edit is one set_<noun> command.
                let grid_rows = crate::ui::property_grid::rows(self.doc(), &e);
                self.property_grid_ui(ui, &grid_rows, "element", false);
                if let Some(ParamValue::Area(a)) = e.param(keys::FORM_AREA) {
                    ui.label("Surface area");
                    ui.label(units::area(&u, *a));
                    ui.end_row();
                }
                if let Some(ParamValue::Volume(v)) = e.param(keys::FORM_VOLUME) {
                    ui.label("Volume");
                    ui.label(units::volume(&u, *v));
                    ui.end_row();
                }
                // Quantity parameters in display units (ADR 0004 §2), e.g.
                // "0.8 W/(m·K)"; built-in ones are shown above, and so are
                // the family's own parameters (a tee's "Branch diameter"
                // row, not its key `family.branch_diameter` again).
                let family_keys: Vec<String> =
                    ferro_core::model::family_type::definition_of(self.doc(), &e)
                        .map(|d| d.parameters.iter().map(|p| p.key.clone()).collect())
                        .unwrap_or_default();
                for (k, p) in e.params.iter().filter(|(k, p)| {
                    !k.starts_with("ferro.")
                        && p.spec().is_some()
                        && !family_keys.iter().any(|f| f == k.as_str())
                }) {
                    ui.label(k.as_str());
                    ui.label(match p.as_quantity() {
                        Some((spec, v)) => units::quantity(&u, spec, v),
                        None => p.display(),
                    });
                    ui.end_row();
                }

                self.element_phase_rows(ui, &e);
                self.pinned_row(ui, &e);

                ui.label("Comments");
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
            });
        });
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

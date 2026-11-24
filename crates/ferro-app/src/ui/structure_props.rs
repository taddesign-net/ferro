//! Properties rows of columns, beams, their types, grids and reference
//! planes (ADR 0015 §5): read-only sizes in display units, and the type of
//! a column or beam (a type swap is one `set_element_type`).

use crate::app::FerroApp;
use crate::units;
use eframe::egui;
use ferro_core::model::bim::WallTop;
use ferro_core::model::project_settings::ProjectUnits;
use ferro_core::model::ElementBody;
use ferro_core::{Element, ElementId};

impl FerroApp {
    /// Rows for one structure or datum element inside the Properties grid.
    pub(crate) fn structure_rows(&mut self, ui: &mut egui::Ui, u: &ProjectUnits, e: &Element) {
        let row = |ui: &mut egui::Ui, label: &str, value: String| {
            ui.label(label);
            ui.label(value);
            ui.end_row();
        };
        match &e.body {
            ElementBody::ColumnType(ferro_core::model::ColumnType { profile, material })
            | ElementBody::BeamType(ferro_core::model::BeamType { profile, material }) => {
                let (w, d) = profile.extent();
                row(ui, "Profile", profile.name().to_string());
                row(ui, "Size", units::lengths(u, &[w, d]));
                let mat = material
                    .and_then(|m| self.doc().get(m))
                    .map(|m| m.label())
                    .unwrap_or_else(|| "—".into());
                row(ui, "Material", mat);
            }
            ElementBody::Column(c) => {
                self.profile_type_row(ui, e);
                if let Ok((a, b)) = ferro_core::model::column::column_axis(self.doc(), e, c) {
                    row(ui, "Length", units::length(u, a.distance_to(b)));
                }
                row(ui, "Base offset", units::length(u, c.base_offset.mm()));
                let top = match &c.top {
                    WallTop::Unconnected { height } => {
                        format!("Unconnected {}", units::length(u, height.mm()))
                    }
                    WallTop::Level { level, offset } => format!(
                        "{} + {}",
                        self.doc()
                            .get(*level)
                            .map(|l| l.label())
                            .unwrap_or_default(),
                        units::length(u, offset.mm())
                    ),
                };
                row(ui, "Top", top);
                row(ui, "Rotation", units::angle(u, c.rotation.rad()));
                if c.slant.is_some() {
                    row(ui, "Slanted", "yes".into());
                }
            }
            ElementBody::Beam(b) => {
                self.profile_type_row(ui, e);
                row(ui, "Length", units::length(u, b.curve.length()));
                row(ui, "z-justification", format!("{:?}", b.z_justification));
                row(ui, "y-justification", format!("{:?}", b.y_justification));
                row(ui, "Rotation", units::angle(u, b.rotation.rad()));
            }
            ElementBody::Grid(g) => {
                row(ui, "Length", units::length(u, g.length()));
                row(ui, "Segments", g.curves.len().to_string());
                if let Some(x) = g.extent {
                    row(
                        ui,
                        "Extent",
                        units::lengths(u, &[x.bottom.mm(), x.top.mm()]),
                    );
                }
            }
            ElementBody::ReferencePlane(r) => {
                row(
                    ui,
                    "Size",
                    units::lengths(u, &[2.0 * r.half_size.u.mm(), 2.0 * r.half_size.v.mm()]),
                );
                row(
                    ui,
                    "Normal",
                    format!("{:.3}, {:.3}, {:.3}", r.normal.x, r.normal.y, r.normal.z),
                );
            }
            _ => {}
        }
    }

    /// Type combo of a column (types of its category) or beam.
    fn profile_type_row(&mut self, ui: &mut egui::Ui, e: &Element) {
        let is_column = matches!(e.body, ElementBody::Column(_));
        let types: Vec<(ElementId, String)> = self
            .doc()
            .elements()
            .filter(|t| match t.body {
                ElementBody::ColumnType(_) => is_column && t.category == e.category,
                ElementBody::BeamType(_) => !is_column,
                _ => false,
            })
            .map(|t| (t.id, t.label()))
            .collect();
        let mut chosen = e.type_id;
        let current = chosen
            .and_then(|t| self.doc().get(t))
            .map(|t| t.label())
            .unwrap_or_default();
        ui.label("Type");
        egui::ComboBox::from_id_salt("profile_type")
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
                    element: e.id,
                    element_type: t,
                }
                .into(),
            );
        }
    }
}

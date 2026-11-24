//! Properties rows of columns, beams, foundations, their types, grids and
//! reference planes (ADR 0015 §5): read-only sizes in display units, and
//! the type of a column, beam or foundation (a type swap is one
//! `set_element_type`).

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
            ElementBody::FoundationType(t) => {
                row(ui, "Kind", t.kind.name().to_string());
                if let Some(p) = &t.profile {
                    let (w, d) = p.extent();
                    row(ui, "Pad", units::lengths(u, &[w, d]));
                }
                row(ui, "Thickness", units::length(u, t.depth()));
                if t.kind == ferro_core::model::FoundationKind::Wall {
                    match t.width {
                        Some(w) => row(ui, "Width", units::length(u, w.mm())),
                        None => row(
                            ui,
                            "Heel / toe",
                            units::lengths(u, &[t.heel.mm(), t.toe.mm()]),
                        ),
                    }
                }
            }
            ElementBody::Foundation(f) => {
                self.profile_type_row(ui, e);
                row(ui, "Kind", f.kind.name().to_string());
                row(ui, "Offset", units::length(u, f.offset.mm()));
                match f.kind {
                    ferro_core::model::FoundationKind::Isolated => {
                        row(ui, "Rotation", units::angle(u, f.rotation.rad()));
                    }
                    ferro_core::model::FoundationKind::Wall => {
                        let host = e
                            .host_id
                            .and_then(|h| self.doc().get(h))
                            .map(|h| h.label())
                            .unwrap_or_else(|| "—".into());
                        row(ui, "Wall", host);
                    }
                    ferro_core::model::FoundationKind::Slab => {
                        row(ui, "Outline", format!("{} points", f.outline.len()));
                    }
                }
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

    /// Type combo of a column (types of its category), beam or foundation
    /// (types of its kind).
    fn profile_type_row(&mut self, ui: &mut egui::Ui, e: &Element) {
        let is_column = matches!(e.body, ElementBody::Column(_));
        let foundation_kind = match &e.body {
            ElementBody::Foundation(f) => Some(f.kind),
            _ => None,
        };
        let types: Vec<(ElementId, String)> = self
            .doc()
            .elements()
            .filter(|t| match t.body {
                ElementBody::ColumnType(_) => is_column && t.category == e.category,
                ElementBody::BeamType(_) => matches!(e.body, ElementBody::Beam(_)),
                ElementBody::FoundationType(ref ft) => Some(ft.kind) == foundation_kind,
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

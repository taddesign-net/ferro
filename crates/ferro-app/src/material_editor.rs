//! The material editor of the Materials panel in Revit's Material Browser
//! tabs (ADR 0029 §5): Identity · Graphics · Appearance · Physical ·
//! Thermal · Cost · Environmental, each a grouped grid. The panel edits a
//! draft; Apply turns it into one `set_material` command (and `set_name`
//! if the name changed). Values are typed in the units shown and converted
//! to the stored SI units here, at the UI edge.

use eframe::egui;
use ferro_core::model::material::Material;
use ferro_core::ops::material_commands::{MaterialAsset, SetMaterial};
use ferro_core::ElementId;
use serde_json::{Map, Value};

/// One numeric field: label, unit shown, stored key, factor display → SI.
struct Field {
    label: &'static str,
    unit: &'static str,
    key: &'static str,
    to_si: f64,
}

const fn field(label: &'static str, unit: &'static str, key: &'static str, to_si: f64) -> Field {
    Field {
        label,
        unit,
        key,
        to_si,
    }
}

const THERMAL: [Field; 6] = [
    field("Conductivity λ", "W/(m·K)", "conductivity_w_mk", 1.0),
    field("Specific heat", "J/(kg·K)", "specific_heat_j_kgk", 1.0),
    field("Density", "kg/m³", "density_kg_m3", 1.0),
    field("Emissivity", "0–1", "emissivity", 1.0),
    field("Solar absorptance", "0–1", "solar_absorptance", 1.0),
    field("Vapour resistance μ", "", "vapour_resistance_factor", 1.0),
];

const PHYSICAL: [Field; 6] = [
    field("Density", "kg/m³", "density_kg_m3", 1.0),
    field("Young's modulus", "GPa", "youngs_modulus_pa", 1e9),
    field("Poisson ratio", "", "poisson_ratio", 1.0),
    field(
        "Compressive strength",
        "MPa",
        "compressive_strength_pa",
        1e6,
    ),
    field("Tensile strength", "MPa", "tensile_strength_pa", 1e6),
    field("Thermal expansion", "1/K", "thermal_expansion_per_k", 1.0),
];

/// One OpenPBR appearance number: label, unit shown, stored key, default.
struct AppearanceField {
    label: &'static str,
    unit: &'static str,
    key: &'static str,
    default: f64,
}

const APPEARANCE: [AppearanceField; 6] = [
    AppearanceField {
        label: "Metalness",
        unit: "0–1",
        key: "base_metalness",
        default: 0.0,
    },
    AppearanceField {
        label: "Index of refraction",
        unit: "",
        key: "specular_ior",
        default: 1.5,
    },
    AppearanceField {
        label: "Transmission",
        unit: "0–1",
        key: "transmission_weight",
        default: 0.0,
    },
    AppearanceField {
        label: "Luminance",
        unit: "cd/m²",
        key: "emission_luminance",
        default: 0.0,
    },
    AppearanceField {
        label: "Opacity",
        unit: "0–1",
        key: "geometry_opacity",
        default: 1.0,
    },
    AppearanceField {
        label: "Coat",
        unit: "0–1",
        key: "coat_weight",
        default: 0.0,
    },
];

/// A tab of the material editor (Revit's Material Browser).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialTab {
    #[default]
    Identity,
    Graphics,
    Appearance,
    Physical,
    Thermal,
    Cost,
    Environmental,
}

impl MaterialTab {
    /// Every tab, in Revit's order (Cost and Environmental are Ferro's).
    pub const ALL: [MaterialTab; 7] = [
        MaterialTab::Identity,
        MaterialTab::Graphics,
        MaterialTab::Appearance,
        MaterialTab::Physical,
        MaterialTab::Thermal,
        MaterialTab::Cost,
        MaterialTab::Environmental,
    ];

    /// Tab title.
    pub fn label(self) -> &'static str {
        match self {
            MaterialTab::Identity => "Identity",
            MaterialTab::Graphics => "Graphics",
            MaterialTab::Appearance => "Appearance",
            MaterialTab::Physical => "Physical",
            MaterialTab::Thermal => "Thermal",
            MaterialTab::Cost => "Cost",
            MaterialTab::Environmental => "Environmental",
        }
    }

    /// The tab's groups, each a title and its rows, in order.
    fn groups(self) -> &'static [(&'static str, &'static [Row])] {
        use Row::*;
        match self {
            MaterialTab::Identity => &[("Identity Data", &[Name, Id])],
            MaterialTab::Graphics => &[("Shading", &[Colour])],
            MaterialTab::Appearance => &[
                ("Generic", &[Roughness, Appearance(0)]),
                (
                    "Transparency",
                    &[Appearance(4), Appearance(2), Appearance(1)],
                ),
                ("Self Illumination", &[EmissionColour, Appearance(3)]),
                ("Coating", &[Appearance(5)]),
            ],
            MaterialTab::Physical => &[
                ("Mechanical", &[Physical(0), Physical(1), Physical(2)]),
                ("Strength", &[Physical(3), Physical(4)]),
                ("Basic Thermal", &[Physical(5)]),
            ],
            MaterialTab::Thermal => &[
                ("Properties", &[Thermal(0), Thermal(1), Thermal(2)]),
                ("Surface", &[Thermal(3), Thermal(4)]),
                ("Moisture", &[Thermal(5)]),
            ],
            MaterialTab::Cost => &[("Cost", &[Price])],
            MaterialTab::Environmental => &[("Embodied Carbon", &[Gwp]), ("Source", &[EpdSource])],
        }
    }
}

/// One row of an editor tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Name,
    Id,
    Colour,
    Roughness,
    Appearance(usize),
    EmissionColour,
    Physical(usize),
    Thermal(usize),
    Price,
    Gwp,
    EpdSource,
}

impl Row {
    /// The row's name in the left column.
    fn label(self) -> &'static str {
        match self {
            Row::Name => "Name",
            Row::Id => "Id",
            Row::Colour => "Colour",
            Row::Roughness => "Roughness",
            Row::Appearance(i) => APPEARANCE[i].label,
            Row::EmissionColour => "Emission colour",
            Row::Physical(i) => PHYSICAL[i].label,
            Row::Thermal(i) => THERMAL[i].label,
            Row::Price => "Unit price",
            Row::Gwp => "GWP A1–A3",
            Row::EpdSource => "EPD source",
        }
    }
}

/// Declared / price units offered in the editor (stable keys).
const UNITS: [(&str, &str); 3] = [("m3", "per m³"), ("kg", "per kg"), ("m2", "per m²")];

/// What the user did in the editor this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftAction {
    None,
    Apply,
    Close,
}

/// Editable copy of a material; numbers are kept as typed text.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialDraft {
    pub material: ElementId,
    pub name: String,
    pub color: [f32; 3],
    pub roughness: f32,
    appearance: [String; 6],
    emission_color: [f32; 3],
    /// The material had an appearance asset when the draft was made.
    had_appearance: bool,
    thermal: [String; 6],
    physical: [String; 6],
    gwp_a1_a3: String,
    gwp_unit: String,
    epd_source: String,
    price: String,
    currency: String,
    price_unit: String,
}

fn text(v: Option<f64>, to_si: f64) -> String {
    v.map(|x| format!("{}", x / to_si)).unwrap_or_default()
}

/// Read an asset (as stored JSON) into the text fields of `fields`.
fn fields_text(asset: Option<Value>, fields: &[Field; 6]) -> [String; 6] {
    std::array::from_fn(|i| {
        let v = asset
            .as_ref()
            .and_then(|a| a.get(fields[i].key))
            .and_then(Value::as_f64);
        text(v, fields[i].to_si)
    })
}

/// Parse a number typed by the user; empty = absent. Accepts a decimal comma.
fn number(label: &str, s: &str) -> Result<Option<f64>, String> {
    let t = s.trim().replace(',', ".");
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .map(Some)
        .ok_or_else(|| format!("{label}: {s:?} is not a number"))
}

impl MaterialDraft {
    /// A draft showing the current values of material `id`.
    pub fn from_material(id: ElementId, name: String, m: &Material) -> Self {
        let env = m.environmental.as_ref();
        let cost = m.cost.as_ref();
        let app = m.appearance.clone().unwrap_or_default();
        let app_value = serde_json::to_value(&app).ok();
        MaterialDraft {
            material: id,
            name,
            color: m.color,
            roughness: m.roughness,
            appearance: std::array::from_fn(|i| {
                let f = &APPEARANCE[i];
                let v = app_value
                    .as_ref()
                    .and_then(|a| a.get(f.key))
                    .and_then(Value::as_f64)
                    .unwrap_or(f.default);
                text(Some(v), 1.0)
            }),
            emission_color: app.emission_color,
            had_appearance: m.appearance.is_some(),
            thermal: fields_text(
                m.thermal
                    .as_ref()
                    .and_then(|a| serde_json::to_value(a).ok()),
                &THERMAL,
            ),
            physical: fields_text(
                m.physical
                    .as_ref()
                    .and_then(|a| serde_json::to_value(a).ok()),
                &PHYSICAL,
            ),
            gwp_a1_a3: text(env.and_then(|e| e.gwp_a1_a3), 1.0),
            gwp_unit: env.map(|e| e.declared_unit.as_str()).unwrap_or("m3").into(),
            epd_source: env.and_then(|e| e.epd_source.clone()).unwrap_or_default(),
            price: cost
                .map(|c| format!("{}", c.unit_price))
                .unwrap_or_default(),
            currency: cost
                .map(|c| c.currency.clone())
                .unwrap_or_else(|| "VND".into()),
            price_unit: cost.map(|c| c.unit.as_str()).unwrap_or("m3").into(),
        }
    }

    /// Patch of an asset from text fields: typed values set, empty ones
    /// cleared (`null`). `None` when every field is empty (asset removed).
    fn patch(texts: &[String; 6], fields: &[Field; 6]) -> Result<Option<Value>, String> {
        let mut obj = Map::new();
        let mut any = false;
        for (t, f) in texts.iter().zip(fields) {
            let v = number(f.label, t)?;
            any |= v.is_some();
            obj.insert(
                f.key.into(),
                v.map(|x| Value::from(x * f.to_si)).unwrap_or(Value::Null),
            );
        }
        Ok(any.then_some(Value::Object(obj)))
    }

    /// Patch of the appearance asset: every number (empty = OpenPBR's
    /// default) and the emission colour. `None` when the material had no
    /// asset and the draft keeps every default.
    fn appearance_patch(&self) -> Result<Option<Value>, String> {
        let mut obj = Map::new();
        let mut changed = false;
        for (t, f) in self.appearance.iter().zip(&APPEARANCE) {
            let v = number(f.label, t)?.unwrap_or(f.default);
            changed |= !ferro_core::math::tol::eq_quantity(v, f.default);
            obj.insert(f.key.into(), Value::from(v));
        }
        changed |= self.emission_color != [1.0, 1.0, 1.0];
        obj.insert(
            "emission_color".into(),
            serde_json::json!(self.emission_color),
        );
        Ok((self.had_appearance || changed).then_some(Value::Object(obj)))
    }

    /// The `set_material` command for this draft. Fails with a message
    /// when a number cannot be read (the kernel checks value ranges).
    pub fn to_command(&self) -> Result<SetMaterial, String> {
        let [r, g, b] = self
            .color
            .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        let mut clear = Vec::new();
        let thermal = Self::patch(&self.thermal, &THERMAL)?;
        if thermal.is_none() {
            clear.push(MaterialAsset::Thermal);
        }
        let physical = Self::patch(&self.physical, &PHYSICAL)?;
        if physical.is_none() {
            clear.push(MaterialAsset::Physical);
        }
        let environmental = match number("GWP A1–A3", &self.gwp_a1_a3)? {
            Some(g) => {
                let epd = self.epd_source.trim();
                Some(serde_json::json!({
                    "declared_unit": self.gwp_unit,
                    "gwp_a1_a3": g,
                    "epd_source": if epd.is_empty() { Value::Null } else { Value::from(epd) },
                }))
            }
            None => {
                clear.push(MaterialAsset::Environmental);
                None
            }
        };
        let cost = match number("Unit price", &self.price)? {
            Some(p) => Some(serde_json::json!({
                "unit_price": p,
                "currency": self.currency.trim().to_uppercase(),
                "unit": self.price_unit,
            })),
            None => {
                clear.push(MaterialAsset::Cost);
                None
            }
        };
        Ok(SetMaterial {
            material: self.material,
            color: Some(format!("#{r:02x}{g:02x}{b:02x}")),
            roughness: Some(self.roughness.clamp(0.0, 1.0)),
            appearance: self.appearance_patch()?,
            physical,
            thermal,
            environmental,
            cost,
            clear,
        })
    }

    /// Draw the editor; returns what the user clicked.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> DraftAction {
        use crate::ui::panel;
        let mut action = DraftAction::None;
        let tab_id = ui.make_persistent_id("ferro_material_editor_tab");
        let mut tab: MaterialTab = ui.ctx().data(|d| d.get_temp(tab_id)).unwrap_or_default();
        let title = format!("Edit material: {}", self.name.trim());
        panel::section(ui, "material_editor", &title, None, true, |ui| {
            ui.horizontal_wrapped(|ui| {
                for t in MaterialTab::ALL {
                    let r = ui.selectable_label(tab == t, t.label());
                    crate::ui::drawn::note(
                        ui,
                        &format!("material_tab:{}", t.label().to_lowercase()),
                        t.label(),
                        r.rect,
                    );
                    if r.clicked() {
                        tab = t;
                    }
                }
            });
            ui.add_space(4.0);
            let split = ui.make_persistent_id("ferro_material_split");
            for (group, rows) in tab.groups() {
                panel::section(
                    ui,
                    ("ferro_material_group", group),
                    group,
                    None,
                    true,
                    |ui| {
                        ui.horizontal_top(|ui| {
                            ui.add_space(panel::INDENT);
                            ui.vertical(|ui| {
                                panel::split_table(
                                    ui,
                                    ("ferro_material_rows", group),
                                    Some(split),
                                    |ui| {
                                        for row in rows.iter() {
                                            panel::label(ui, row.label());
                                            self.row_ui(ui, *row);
                                            ui.end_row();
                                        }
                                    },
                                );
                            });
                        });
                    },
                );
            }
            panel::toolbar(ui, |ui| {
                if ui.button("Apply").clicked() {
                    action = DraftAction::Apply;
                }
                if ui.button("Close").clicked() {
                    action = DraftAction::Close;
                }
            });
        });
        ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));
        action
    }

    /// The value cell of `row`.
    fn row_ui(&mut self, ui: &mut egui::Ui, row: Row) {
        let num = |ui: &mut egui::Ui, s: &mut String, unit: &str| {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(s).desired_width(64.0));
                ui.label(egui::RichText::new(unit).weak());
            });
        };
        let unit_combo = |ui: &mut egui::Ui, salt: &str, unit: &mut String| {
            let shown = UNITS
                .iter()
                .find(|(k, _)| *k == unit.as_str())
                .map(|(_, l)| *l)
                .unwrap_or("");
            egui::ComboBox::from_id_salt(salt)
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (k, l) in UNITS {
                        ui.selectable_value(unit, k.to_string(), l);
                    }
                });
        };
        match row {
            Row::Name => {
                ui.text_edit_singleline(&mut self.name);
            }
            Row::Id => {
                ui.add_enabled(false, egui::Label::new(format!("#{}", self.material.0)));
            }
            Row::Colour => {
                crate::theme::colour_button(ui, &mut self.color);
            }
            Row::Roughness => {
                crate::theme::slider(ui, egui::Slider::new(&mut self.roughness, 0.0..=1.0));
            }
            Row::Appearance(i) => num(ui, &mut self.appearance[i], APPEARANCE[i].unit),
            Row::EmissionColour => {
                crate::theme::colour_button(ui, &mut self.emission_color);
            }
            Row::Physical(i) => num(ui, &mut self.physical[i], PHYSICAL[i].unit),
            Row::Thermal(i) => num(ui, &mut self.thermal[i], THERMAL[i].unit),
            Row::Price => {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.price).desired_width(64.0));
                    ui.add(egui::TextEdit::singleline(&mut self.currency).desired_width(36.0));
                    unit_combo(ui, "price_unit", &mut self.price_unit);
                });
            }
            Row::Gwp => {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.gwp_a1_a3).desired_width(64.0));
                    ui.label(egui::RichText::new("kg CO₂e").weak());
                    unit_combo(ui, "gwp_unit", &mut self.gwp_unit);
                });
            }
            Row::EpdSource => {
                ui.text_edit_singleline(&mut self.epd_source);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::model::material::{CostAsset, MaterialUnit, PhysicalAsset, ThermalAsset};
    use ferro_core::model::ElementBody;

    fn brick() -> Material {
        let mut m = Material::new([1.0, 0.5, 0.0], 0.9);
        m.thermal = Some(ThermalAsset {
            conductivity_w_mk: Some(0.77),
            ..Default::default()
        });
        m.physical = Some(PhysicalAsset {
            youngs_modulus_pa: Some(5e9),
            ..Default::default()
        });
        m.cost = Some(CostAsset {
            unit_price: 1500.0,
            currency: "VND".into(),
            unit: MaterialUnit::CubicMetre,
        });
        m
    }

    #[test]
    fn draft_shows_display_units_and_round_trips() {
        let d = MaterialDraft::from_material(ElementId(3), "Brick".into(), &brick());
        assert_eq!(d.thermal[0], "0.77");
        assert_eq!(d.physical[1], "5", "Young's modulus shown in GPa");
        let c = d.to_command().unwrap();
        assert_eq!(c.color.as_deref(), Some("#ff8000"));
        let e = c.physical.unwrap()["youngs_modulus_pa"].as_f64().unwrap();
        assert!((e - 5e9).abs() < 1e-3);
        let t = c.thermal.unwrap();
        assert!(t["specific_heat_j_kgk"].is_null(), "empty field clears");
        assert_eq!(c.clear, vec![MaterialAsset::Environmental]);
        assert_eq!(c.cost.unwrap()["unit"], "m3");
    }

    #[test]
    fn every_tab_has_named_rows_and_every_field_one_row() {
        let mut seen = Vec::new();
        for t in MaterialTab::ALL {
            let groups = t.groups();
            assert!(!groups.is_empty(), "{} has no group", t.label());
            for (g, rows) in groups {
                assert!(!rows.is_empty(), "{} › {g} is empty", t.label());
                for r in rows.iter() {
                    let l = r.label();
                    assert!(!l.is_empty() && !l.contains('_') && !l.contains('.'), "{l}");
                    assert!(!seen.contains(r), "{l} twice");
                    seen.push(*r);
                }
            }
        }
        let mut all = vec![
            Row::Name,
            Row::Id,
            Row::Colour,
            Row::Roughness,
            Row::EmissionColour,
            Row::Price,
            Row::Gwp,
            Row::EpdSource,
        ];
        all.extend((0..6).map(Row::Appearance));
        all.extend((0..6).map(Row::Physical));
        all.extend((0..6).map(Row::Thermal));
        assert_eq!(seen.len(), all.len());
        assert!(all.iter().all(|r| seen.contains(r)));
    }

    #[test]
    fn appearance_is_sent_only_when_edited_or_present() {
        let mut d = MaterialDraft::from_material(ElementId(3), "Brick".into(), &brick());
        assert_eq!(d.appearance[1], "1.5", "OpenPBR default IOR shown");
        assert!(d.to_command().unwrap().appearance.is_none());
        d.appearance[0] = "1".into();
        let a = d.to_command().unwrap().appearance.unwrap();
        assert_eq!(a["base_metalness"].as_f64(), Some(1.0));
        assert_eq!(a["specular_ior"].as_f64(), Some(1.5));
        d.appearance[0] = "shiny".into();
        assert!(d.to_command().unwrap_err().contains("Metalness"));
    }

    #[test]
    fn editing_conductivity_changes_the_wall_type_u_value() {
        use ferro_core::model::structure_quantities::StructureQuantities;
        use ferro_core::ops::{ExecContext, SequentialIds, Session};
        use ferro_core::{AnyCommand, Document};
        let mut s = Session::new(
            Document::new("Test"),
            Box::new(SequentialIds::new(1_764_000_000_000)),
        );
        let run = |s: &mut Session, tool: &str, args: Value| -> Option<ElementId> {
            let cmd = AnyCommand::from_tool(tool, &args).ok()?;
            let out = s.execute(cmd, &ExecContext::user()).ok()?;
            serde_json::from_value(out.output["element"].clone()).ok()
        };
        let Some(c) = run(
            &mut s,
            "create_material",
            serde_json::json!({"name": "Concrete", "color": "#999999"}),
        ) else {
            panic!("create_material");
        };
        let Some(wt) = run(
            &mut s,
            "create_wall_type",
            serde_json::json!({"name": "W", "layers": [{"function": "structure", "thickness": 200, "material": c}]}),
        ) else {
            panic!("create_wall_type");
        };
        let u =
            |s: &Session| StructureQuantities::from_type(s.doc(), wt).and_then(|q| q.u_value_w_m2k);
        assert!(u(&s).is_none(), "no conductivity yet");
        let Some(ElementBody::Material(m)) = s.doc().get(c).map(|e| e.body.clone()) else {
            panic!("material");
        };
        let mut d = MaterialDraft::from_material(c, "Concrete".into(), &m);
        d.thermal[0] = "2".into();
        let Ok(cmd) = d.to_command() else {
            panic!("draft");
        };
        assert!(s.execute(cmd.into(), &ExecContext::user()).is_ok());
        // 200 mm at λ 2: R = 0.13 + 0.1 + 0.04 = 0.27.
        let Some(v) = u(&s) else {
            panic!("U-value after the edit");
        };
        assert!((v - 1.0 / 0.27).abs() < 1e-9, "{v}");
    }

    #[test]
    fn an_appearance_edit_keeps_the_image_mappings() {
        use ferro_core::model::material::{AppearanceAsset, ImageMapping};
        use ferro_core::ops::{ExecContext, SequentialIds, Session};
        use ferro_core::{AnyCommand, Document};
        let mut s = Session::new(
            Document::new("Test"),
            Box::new(SequentialIds::new(1_764_000_000_000)),
        );
        let args = serde_json::json!({"name": "Oak", "color": "#a0703c"});
        let Some(id) = AnyCommand::from_tool("create_material", &args)
            .ok()
            .and_then(|c| s.execute(c, &ExecContext::user()).ok())
            .and_then(|o| serde_json::from_value::<ElementId>(o.output["element"].clone()).ok())
        else {
            panic!("create_material");
        };
        let image = ImageMapping {
            path: "oak.png".into(),
            width_mm: 600.0,
            height_mm: 300.0,
            rotation_rad: 0.0,
        };
        let seed = SetMaterial {
            material: id,
            color: None,
            roughness: None,
            appearance: serde_json::to_value(AppearanceAsset {
                base_color_image: Some(image.clone()),
                ..Default::default()
            })
            .ok(),
            physical: None,
            thermal: None,
            environmental: None,
            cost: None,
            clear: vec![],
        };
        assert!(s.execute(seed.into(), &ExecContext::user()).is_ok());
        let mat = |s: &Session| match s.doc().get(id).map(|e| e.body.clone()) {
            Some(ElementBody::Material(m)) => m,
            _ => panic!("material"),
        };
        let mut d = MaterialDraft::from_material(id, "Oak".into(), &mat(&s));
        d.appearance[0] = "0.5".into();
        let Ok(cmd) = d.to_command() else {
            panic!("draft");
        };
        assert!(s.execute(cmd.into(), &ExecContext::user()).is_ok());
        let a = mat(&s).appearance.unwrap_or_default();
        assert!((a.base_metalness - 0.5).abs() < 1e-12);
        assert_eq!(a.base_color_image, Some(image), "image mapping kept");
    }

    #[test]
    fn emptied_asset_is_cleared_and_bad_numbers_fail() {
        let mut d = MaterialDraft::from_material(ElementId(3), "Brick".into(), &brick());
        d.thermal[0].clear();
        d.price = " ".into();
        let c = d.to_command().unwrap();
        assert!(c.thermal.is_none() && c.cost.is_none());
        assert!(c.clear.contains(&MaterialAsset::Thermal));
        assert!(c.clear.contains(&MaterialAsset::Cost));
        d.physical[0] = "1,8e3".into();
        let c = d.to_command().unwrap();
        let rho = c.physical.unwrap()["density_kg_m3"].as_f64().unwrap();
        assert!((rho - 1800.0).abs() < 1e-9, "decimal comma accepted");
        d.physical[0] = "heavy".into();
        assert!(d.to_command().unwrap_err().contains("Density"));
    }
}

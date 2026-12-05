//! The System Browser dock panel (ADR 0019 §13): systems by domain and
//! type with their members, unassigned elements, the warnings of each
//! system, and *Create System* from the selection.

use crate::app::FerroApp;
use crate::ui::drawn::note;
use crate::ui::panel;
use eframe::egui::{self, RichText};
use ferro_core::model::mep::{self, system};
use ferro_core::model::{Document, ElementBody};
use ferro_core::{AnyCommand, Category, ElementId};
use std::collections::BTreeSet;

/// One system as the browser lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemRow {
    pub id: ElementId,
    pub name: String,
    pub type_name: String,
    pub members: Vec<(ElementId, String)>,
    pub warnings: Vec<String>,
}

/// The systems of one category (Piping Systems, Duct Systems, …).
#[derive(Debug, Clone, PartialEq)]
pub struct DomainRows {
    pub category: Category,
    pub systems: Vec<SystemRow>,
}

/// What the browser shows: systems by category, then the MEP elements in
/// no system (Revit "Unassigned").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrowserRows {
    pub domains: Vec<DomainRows>,
    pub unassigned: Vec<(ElementId, String)>,
}

/// Indent of a system's members under its row, points.
const MEMBER_INDENT: f32 = 16.0;

const CATEGORIES: [Category; 3] = [
    Category::PipingSystems,
    Category::DuctSystems,
    Category::ElectricalSystems,
];

/// A row label: the element's name, else its family (an instance) or
/// category, and its id ("Basin #4", "Pipes #7").
pub fn label_of(doc: &Document, id: ElementId) -> String {
    let Some(e) = doc.get(id) else {
        return String::new();
    };
    if let Some(n) = &e.name {
        return n.clone();
    }
    let kind = ferro_core::model::family_type::definition_of(doc, e)
        .map(|d| d.name.clone())
        .unwrap_or_else(|| crate::ui::category_label(e.category));
    format!("{kind} {}", e.id)
}

/// The browser rows of `doc`, systems sorted by name.
pub fn rows(doc: &Document) -> BrowserRows {
    let m = system::membership(doc);
    let issues = system::system_issues(doc, &m);
    let mut out = BrowserRows::default();
    for cat in CATEGORIES {
        let mut systems: Vec<SystemRow> = doc
            .elements()
            .filter(|e| e.category == cat && matches!(e.body, ElementBody::MepSystem(_)))
            .map(|e| {
                let members = m.members.get(&e.id).cloned().unwrap_or_default();
                let warnings = issues
                    .iter()
                    .filter(|i| i.element == e.id)
                    .map(|i| i.message.clone())
                    .collect();
                SystemRow {
                    id: e.id,
                    name: label_of(doc, e.id),
                    type_name: e.type_id.map(|t| label_of(doc, t)).unwrap_or_default(),
                    members: members.iter().map(|x| (*x, label_of(doc, *x))).collect(),
                    warnings,
                }
            })
            .collect();
        if systems.is_empty() {
            continue;
        }
        systems.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
        out.domains.push(DomainRows {
            category: cat,
            systems,
        });
    }
    out.unassigned = doc
        .elements()
        .filter(|e| !m.system_of.contains_key(&e.id))
        .filter(|e| {
            matches!(e.body, ElementBody::MepCurve(_))
                || (e.as_family_instance().is_some() && !mep::connectors_of(doc, e).is_empty())
        })
        .map(|e| (e.id, label_of(doc, e.id)))
        .collect();
    out
}

/// The system types `seeds` can go in: one with a connector of the type's
/// domain on every seed, best first (a type whose classification is on a
/// seed connector), then by name.
pub fn system_types_for(doc: &Document, seeds: &[ElementId]) -> Vec<ElementId> {
    let conns: Vec<Vec<mep::connector::Connector>> = seeds
        .iter()
        .filter_map(|s| doc.get(*s))
        .map(|e| mep::connectors_of(doc, e))
        .collect();
    let mut types: Vec<(bool, String, ElementId)> = doc
        .elements()
        .filter_map(|e| match &e.body {
            ElementBody::MepSystemType(t) => Some((e, t.classification)),
            _ => None,
        })
        .filter(|(_, c)| {
            !conns.is_empty()
                && conns
                    .iter()
                    .all(|cs| cs.iter().any(|x| x.domain == c.domain()))
        })
        .map(|(e, c)| {
            let matches = conns.iter().flatten().any(|x| x.classification == Some(c));
            (!matches, e.label(), e.id)
        })
        .collect();
    types.sort();
    types.into_iter().map(|(_, _, id)| id).collect()
}

/// The selected elements a system can start from: family instances with
/// connectors (fixtures, terminals, equipment), in id order.
pub fn seeds_of(doc: &Document, selection: &[ElementId]) -> Vec<ElementId> {
    let set: BTreeSet<ElementId> = selection
        .iter()
        .copied()
        .filter(|id| {
            doc.get(*id).is_some_and(|e| {
                e.as_family_instance().is_some()
                    && !mep::fitting::is_fitting_category(e.category)
                    && !mep::connectors_of(doc, e).is_empty()
            })
        })
        .collect();
    set.into_iter().collect()
}

/// *Create System* from `selection`: one `create_mep_system` on the
/// seeds, in `chosen` when it fits them, else the best system type.
pub fn create_system_command(
    doc: &Document,
    selection: &[ElementId],
    chosen: Option<ElementId>,
) -> Result<AnyCommand, &'static str> {
    let seeds = seeds_of(doc, selection);
    if seeds.is_empty() {
        return Err("Select fixtures, terminals or equipment with connectors first");
    }
    let types = system_types_for(doc, &seeds);
    let t = chosen
        .filter(|c| types.contains(c))
        .or_else(|| types.first().copied())
        .ok_or("No system type fits these connectors: add one in the Type panel")?;
    AnyCommand::from_tool(
        "create_mep_system",
        &serde_json::json!({ "system_type": t, "elements": seeds }),
    )
    .map_err(|_| "Could not build the system")
}

fn chosen_type_id() -> egui::Id {
    egui::Id::unique("ferro_system_browser_type")
}

/// Run *Create System* on the app's selection.
pub fn create_system(app: &mut FerroApp, chosen: Option<ElementId>) {
    let sel: Vec<ElementId> = app.interaction.selection().iter().copied().collect();
    match create_system_command(app.doc(), &sel, chosen) {
        Ok(cmd) => {
            app.run(cmd);
        }
        Err(why) => app.say(why, true),
    }
}

fn selectable(app: &mut FerroApp, ui: &mut egui::Ui, id: ElementId, text: &str, drawn: &str) {
    let r = ui.selectable_label(app.interaction.selection().contains(&id), text);
    note(ui, drawn, text, r.rect);
    if r.clicked() {
        *app.interaction.selection_mut() = [id].into_iter().collect();
    }
}

/// The System Browser panel.
pub fn system_browser(app: &mut FerroApp, ui: &mut egui::Ui) {
    let sel: Vec<ElementId> = app.interaction.selection().iter().copied().collect();
    let seeds = seeds_of(app.doc(), &sel);
    let types = system_types_for(app.doc(), &seeds);
    let mut chosen: Option<ElementId> = ui.ctx().data(|d| d.get_temp(chosen_type_id()));
    if !chosen.is_some_and(|c| types.contains(&c)) {
        chosen = types.first().copied();
    }
    panel::toolbar(ui, |ui| {
        let can = create_system_command(app.doc(), &sel, chosen);
        let r = ui
            .add_enabled(can.is_ok(), egui::Button::new("Create System"))
            .on_hover_text("Put the selected fixtures, terminals or equipment in a new system");
        let r = match &can {
            Err(why) => r.on_disabled_hover_text(*why),
            Ok(_) => r,
        };
        note(ui, "systems:create", "Create System", r.rect);
        if r.clicked() {
            create_system(app, chosen);
        }
        if types.len() > 1 {
            let text = chosen.map(|c| label_of(app.doc(), c)).unwrap_or_default();
            let r = egui::ComboBox::from_id_salt("ferro_system_browser_type_combo")
                .selected_text(&text)
                .show_ui(ui, |ui| {
                    for t in &types {
                        let l = label_of(app.doc(), *t);
                        let r = ui.selectable_label(chosen == Some(*t), &l);
                        note(ui, &format!("systems:type:{l}"), &l, r.rect);
                        if r.clicked() {
                            chosen = Some(*t);
                        }
                    }
                });
            note(ui, "systems:type", &text, r.response.rect);
        }
    });
    ui.ctx().data_mut(|d| match chosen {
        Some(c) => {
            d.insert_temp(chosen_type_id(), c);
        }
        None => d.remove::<ElementId>(chosen_type_id()),
    });
    panel::hairline(ui);
    let rows = rows(app.doc());
    if rows.domains.is_empty() && rows.unassigned.is_empty() {
        panel::empty(
            ui,
            "No systems yet.",
            Some("Select two fixtures and click Create System."),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("ferro_system_browser_scroll")
        .auto_shrink(false)
        .show(ui, |ui| {
            for d in &rows.domains {
                let title = crate::ui::category_label(d.category);
                let n = d.systems.len().to_string();
                panel::section(ui, ("systems", d.category), &title, Some(&n), true, |ui| {
                    for s in &d.systems {
                        let head = format!("{}  ·  {}", s.name, s.type_name);
                        selectable(app, ui, s.id, &head, &format!("systems:system:{}", s.name));
                        for w in &s.warnings {
                            ui.horizontal(|ui| {
                                ui.add_space(MEMBER_INDENT);
                                ui.label(
                                    RichText::new(format!("⚠ {w}"))
                                        .small()
                                        .color(ui.visuals().warn_fg_color),
                                );
                            });
                        }
                        for (m, l) in &s.members {
                            ui.horizontal(|ui| {
                                ui.add_space(MEMBER_INDENT);
                                selectable(app, ui, *m, l, &format!("systems:member:{l}"));
                            });
                        }
                    }
                });
            }
            if !rows.unassigned.is_empty() {
                let n = rows.unassigned.len().to_string();
                panel::section(
                    ui,
                    "systems_unassigned",
                    "Unassigned",
                    Some(&n),
                    false,
                    |ui| {
                        for (m, l) in &rows.unassigned {
                            selectable(app, ui, *m, l, &format!("systems:unassigned:{l}"));
                        }
                    },
                );
            }
        });
}

#[cfg(test)]
mod tests;

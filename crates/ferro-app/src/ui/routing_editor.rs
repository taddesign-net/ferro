//! The routing preferences editor of an MEP curve type in the Type panel
//! (ADR 0019 §7.3): per rule group, the ordered fitting rules with their
//! size ranges. Every edit is one `set_<noun>_type` carrying the whole
//! routing.

use crate::app::FerroApp;
use crate::ui::drawn::note;
use crate::units;
use eframe::egui::{self, RichText};
use ferro_core::model::mep::curve::{fitting_category, JunctionKind, Routing, RoutingRule};
use ferro_core::model::mep::fitting::FittingPartType;
use ferro_core::model::{Document, ElementBody};
use ferro_core::{AnyCommand, Category, ElementId};

/// The rule groups, as stored (`elbow`) and as shown (`Elbows`).
pub const GROUPS: [(&str, &str); 6] = [
    ("elbow", "Elbows"),
    ("junction", "Junctions"),
    ("cross", "Crosses"),
    ("transition", "Transitions"),
    ("union", "Unions"),
    ("cap", "Caps"),
];

/// The rules of group `key`.
pub fn group_mut<'a>(r: &'a mut Routing, key: &str) -> Option<&'a mut Vec<RoutingRule>> {
    Some(match key {
        "elbow" => &mut r.elbow,
        "junction" => &mut r.junction,
        "cross" => &mut r.cross,
        "transition" => &mut r.transition,
        "union" => &mut r.union,
        "cap" => &mut r.cap,
        _ => return None,
    })
}

/// The fitting part type a rule of group `key` places.
pub fn group_part(key: &str, junction: JunctionKind) -> Option<FittingPartType> {
    Some(match key {
        "elbow" => FittingPartType::Elbow,
        "junction" if junction == JunctionKind::Tap => FittingPartType::Tap,
        "junction" => FittingPartType::Tee,
        "cross" => FittingPartType::Cross,
        "transition" => FittingPartType::Transition,
        "union" => FittingPartType::Union,
        "cap" => FittingPartType::Cap,
        _ => return None,
    })
}

/// The MEP curve type the Type panel edits routing for: the one type of
/// the selected MEP curves and curve types, when they share one.
pub fn target(doc: &Document, selection: &[ElementId]) -> Option<ElementId> {
    let mut found: Option<ElementId> = None;
    for id in selection {
        let e = doc.get(*id)?;
        let t = match e.body {
            ElementBody::MepCurveType(_) => e.id,
            ElementBody::MepCurve(_) => {
                let t = doc.get(e.type_id?)?;
                matches!(t.body, ElementBody::MepCurveType(_)).then_some(t.id)?
            }
            _ => return None,
        };
        if found.is_some_and(|f| f != t) {
            return None;
        }
        found = Some(t);
    }
    found
}

/// `"Family : Type"` of a family type element.
pub fn family_type_label(doc: &Document, t: ElementId) -> String {
    let Some(e) = doc.get(t) else {
        return format!("{t}");
    };
    let fam = e
        .as_family_type()
        .and_then(|ft| doc.get(ft.family))
        .and_then(|f| f.as_family())
        .map(|f| f.family.name.clone());
    match fam {
        Some(f) => format!("{f} : {}", e.label()),
        None => e.label(),
    }
}

/// The family types a rule of `part` may name for curves of `curve_cat`:
/// fitting family types of its fitting category with that part type.
pub fn candidates(doc: &Document, curve_cat: Category, part: FittingPartType) -> Vec<ElementId> {
    let cat = fitting_category(curve_cat);
    let mut v: Vec<(String, ElementId)> = doc
        .elements()
        .filter(|e| e.category == cat)
        .filter(|e| {
            e.as_family_type()
                .and_then(|ft| doc.get(ft.family))
                .and_then(|f| f.as_family())
                .and_then(|f| f.family.mep.as_ref())
                .and_then(|m| m.part_type)
                == Some(part)
        })
        .map(|e| (family_type_label(doc, e.id), e.id))
        .collect();
    v.sort();
    v.into_iter().map(|(_, id)| id).collect()
}

/// The `set_<noun>_type` that gives curve type `t` the routing `routing`.
pub fn set_routing_command(doc: &Document, t: ElementId, routing: &Routing) -> Option<AnyCommand> {
    let e = doc.get(t)?;
    let ElementBody::MepCurveType(_) = e.body else {
        return None;
    };
    let noun = ferro_core::ops::mep_commands::noun(e.category);
    AnyCommand::from_tool(
        &format!("set_{noun}_type"),
        &serde_json::json!({ "curve_type": t, "routing": routing }),
    )
    .ok()
}

fn range_text(u: &ferro_core::model::project_settings::ProjectUnits, v: Option<f64>) -> String {
    v.map(|mm| units::length(u, mm)).unwrap_or_default()
}

fn bound_id(t: ElementId, key: &str, i: usize, which: &str) -> egui::Id {
    egui::Id::unique(("ferro_routing_bound", t, key, i, which))
}

/// A size bound cell: empty is "all sizes"; Enter or leaving the cell
/// commits. Returns the new bound when it changed.
fn bound_cell(
    ui: &mut egui::Ui,
    u: &ferro_core::model::project_settings::ProjectUnits,
    id: egui::Id,
    drawn: &str,
    value: Option<f64>,
) -> Option<Option<f64>> {
    let shown = range_text(u, value);
    let mut buf: String = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(shown.clone());
    let r = ui.add(
        egui::TextEdit::singleline(&mut buf)
            .desired_width(72.0)
            .hint_text("all"),
    );
    note(ui, drawn, &shown, r.rect);
    if r.has_focus() || r.changed() {
        ui.ctx().data_mut(|d| d.insert_temp(id, buf.clone()));
    }
    if !r.lost_focus() {
        return None;
    }
    ui.ctx().data_mut(|d| d.remove::<String>(id));
    let t = buf.trim();
    let new = if t.is_empty() {
        None
    } else {
        Some(units::parse_length(u, t)?.max(0.0))
    };
    let same = match (new, value) {
        (None, None) => true,
        (Some(a), Some(b)) => ferro_core::math::tol::eq_len(a, b),
        _ => false,
    };
    (!same).then_some(new)
}

/// The routing preferences of curve type `t`, editable.
pub fn routing_editor(app: &mut FerroApp, ui: &mut egui::Ui, t: ElementId) {
    let Some(e) = app.doc().get(t).cloned() else {
        return;
    };
    let ElementBody::MepCurveType(ct) = &e.body else {
        return;
    };
    let u = app.doc().project().settings.units.clone();
    let mut routing = ct.routing.clone();
    let mut changed = false;
    ui.label(
        RichText::new(format!("Routing Preferences · {}", e.label()))
            .font(crate::theme::typography::strong()),
    );
    if ct.builtin_routing {
        ui.label(crate::theme::typography::caption_text(
            "Built-in fittings until the first run is drawn; adding a rule replaces them.",
        ));
    }
    let r = egui::ComboBox::from_id_salt(("ferro_routing_junction", t))
        .selected_text(match routing.junction_kind {
            JunctionKind::Tee => "Junction: Tee",
            JunctionKind::Tap => "Junction: Tap",
        })
        .show_ui(ui, |ui| {
            for (k, l) in [(JunctionKind::Tee, "Tee"), (JunctionKind::Tap, "Tap")] {
                if ui.selectable_label(routing.junction_kind == k, l).clicked()
                    && routing.junction_kind != k
                {
                    routing.junction_kind = k;
                    changed = true;
                }
            }
        });
    note(ui, "routing:junction_kind", "Junction", r.response.rect);
    for (key, title) in GROUPS {
        let Some(part) = group_part(key, routing.junction_kind) else {
            continue;
        };
        let options = candidates(app.doc(), e.category, part);
        let n = group_mut(&mut routing, key).map_or(0, |g| g.len());
        let detail = n.to_string();
        crate::ui::panel::section(
            ui,
            ("routing", t, key),
            title,
            Some(&detail),
            key == "elbow",
            |ui| {
                let Some(rules) = group_mut(&mut routing, key) else {
                    return;
                };
                let mut remove = None;
                let mut raise = None;
                for (i, rule) in rules.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        let text = family_type_label(app.doc(), rule.family_type);
                        let w = (ui.available_width() - 64.0).max(80.0);
                        let r = egui::ComboBox::from_id_salt(("ferro_routing_fitting", t, key, i))
                            .width(w)
                            .selected_text(&text)
                            .show_ui(ui, |ui| {
                                for o in &options {
                                    let l = family_type_label(app.doc(), *o);
                                    let r = ui.selectable_label(rule.family_type == *o, &l);
                                    note(ui, &format!("routing:{key}:{i}:option:{l}"), &l, r.rect);
                                    if r.clicked() && rule.family_type != *o {
                                        rule.family_type = *o;
                                        changed = true;
                                    }
                                }
                            });
                        note(
                            ui,
                            &format!("routing:{key}:{i}:fitting"),
                            &text,
                            r.response.rect,
                        );
                        let r = ui
                            .add_enabled(i > 0, egui::Button::new("↑").small())
                            .on_hover_text(
                                "Earlier: the first rule whose range holds the size wins",
                            );
                        note(ui, &format!("routing:{key}:{i}:up"), "↑", r.rect);
                        if r.clicked() {
                            raise = Some(i);
                        }
                        let r = ui.small_button("×").on_hover_text("Remove this rule");
                        note(ui, &format!("routing:{key}:{i}:remove"), "×", r.rect);
                        if r.clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Sizes").weak().small());
                        for (n, (which, slot)) in [("min", &mut rule.min), ("max", &mut rule.max)]
                            .into_iter()
                            .enumerate()
                        {
                            if n == 1 {
                                ui.label(RichText::new("to").weak().small());
                            }
                            let id = bound_id(t, key, i, which);
                            let drawn = format!("routing:{key}:{i}:{which}");
                            if let Some(v) = bound_cell(ui, &u, id, &drawn, *slot) {
                                *slot = v;
                                changed = true;
                            }
                        }
                    });
                    ui.add_space(4.0);
                }
                if let Some(i) = raise {
                    rules.swap(i - 1, i);
                    changed = true;
                }
                if let Some(i) = remove {
                    rules.remove(i);
                    changed = true;
                }
                let r = ui
                    .add_enabled(!options.is_empty(), egui::Button::new("+ Rule").small())
                    .on_disabled_hover_text("Load a fitting family of this part type first");
                note(ui, &format!("routing:{key}:add"), "+ Rule", r.rect);
                if r.clicked() {
                    if let Some(first) = options.first() {
                        rules.push(RoutingRule {
                            family_type: *first,
                            min: None,
                            max: None,
                        });
                        changed = true;
                    }
                }
            },
        );
    }
    if changed {
        if let Some(cmd) = set_routing_command(app.doc(), t, &routing) {
            app.run(cmd);
        }
    }
}

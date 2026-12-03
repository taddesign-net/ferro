//! Worksets window (Revit *Worksets…*, ADR 0020 §2): the active workset,
//! one row per workset with its element count, opened state and *Visible
//! in all views*, and New / Rename / Delete (elements moved) / Open /
//! Close / Default. Document changes are one command each; open / closed
//! and the active workset are this user's app state.

use crate::app::FerroApp;
use crate::ui::drawn;
use eframe::egui;
use ferro_core::ops::workset_commands::{CreateWorkset, DeleteWorkset, SetWorkset};
use ferro_core::{AnyCommand, ElementId};

/// Minimum width of the Worksets window (points).
const WINDOW_MIN_WIDTH: f32 = 460.0;

/// The Worksets window's state while it is open.
#[derive(Debug, Default)]
pub struct WorksetsDraft {
    /// The window is shown.
    pub open: bool,
    /// The row picked for Rename / Delete / Open / Close / Default.
    selected: Option<ElementId>,
    /// Name typed for a new workset.
    new_name: Option<String>,
    /// Name typed for the selected workset.
    rename: Option<String>,
    /// Workset being deleted and where its elements go.
    delete: Option<(ElementId, Option<ElementId>)>,
}

/// One workset row as the window shows it.
struct Row {
    id: ElementId,
    name: String,
    elements: usize,
    visible: bool,
    closed: bool,
    swatch: Option<egui::Color32>,
}

/// Side of a workset swatch (points).
const SWATCH: f32 = 12.0;

/// The swatch colour of user workset `ws`: the colour the scene gives its
/// elements under worksharing display *Worksets* (ADR 0020 §2.8).
pub fn swatch_color(doc: &ferro_core::Document, ws: ElementId) -> Option<egui::Color32> {
    ferro_scene::workset::workset_color(doc, ws).map(display_color)
}

/// A scene colour as the viewport shows it: its channels are written to
/// the screen as they are.
pub fn display_color(c: [f32; 4]) -> egui::Color32 {
    let [r, g, b, a] = c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
    egui::Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// What a click in the window asks for, applied after drawing.
enum Act {
    Run(Box<AnyCommand>, &'static str),
    Active(ElementId),
    Opened(ElementId, bool),
    EnableWorksharing,
}

/// Note `r` under drawn id `id` (scripts click it) and pass it on.
fn noted(ui: &egui::Ui, id: &str, r: egui::Response) -> egui::Response {
    drawn::note(ui, id, "", r.rect);
    r
}

impl FerroApp {
    /// Open the Worksets window (the Ribbon's *Worksets* once workshared).
    pub(crate) fn open_worksets_window(&mut self) {
        self.manage.worksets = WorksetsDraft {
            open: true,
            selected: self.active_workset(),
            ..WorksetsDraft::default()
        };
    }

    /// Draw the Worksets window when it is open.
    pub(crate) fn worksets_window(&mut self, ctx: &egui::Context) {
        if !self.manage.worksets.open {
            return;
        }
        let doc = self.session.doc();
        let default = doc.default_workset();
        let rows: Vec<Row> = doc
            .worksets()
            .iter()
            .map(|e| Row {
                id: e.id,
                name: e.label(),
                elements: doc.elements().filter(|x| x.workset == Some(e.id)).count(),
                visible: e.as_workset().is_none_or(|w| w.visible_by_default),
                closed: self.workset_closed(e.id),
                swatch: swatch_color(doc, e.id),
            })
            .collect();
        let workshared = doc.is_workshared();
        let active = self.active_workset();
        let d = &mut self.manage.worksets;
        if d.selected.is_none_or(|s| rows.iter().all(|r| r.id != s)) {
            d.selected = active;
        }
        let mut acts: Vec<Act> = Vec::new();
        let mut open = true;
        let mut done = false;
        crate::ui::windows::centred(egui::Window::new("Worksets"), ctx)
            .open(&mut open)
            .resizable(true)
            .min_width(WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                if !workshared {
                    ui.label("This project is not workshared.");
                    let r = ui
                        .button("Enable worksharing")
                        .on_hover_text("Workset1 for the model, Shared Levels and Grids for datums");
                    if noted(ui, "worksets:enable", r).clicked() {
                        acts.push(Act::EnableWorksharing);
                    }
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label("Active workset:");
                    let name = rows
                        .iter()
                        .find(|r| Some(r.id) == active)
                        .map_or("", |r| r.name.as_str());
                    let c = egui::ComboBox::from_id_salt("worksets_active")
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for r in &rows {
                                let it = ui.selectable_label(Some(r.id) == active, &r.name);
                                if noted(ui, &format!("worksets:active:{}", r.name), it).clicked() {
                                    acts.push(Act::Active(r.id));
                                }
                            }
                        });
                    noted(ui, "worksets:active", c.response)
                        .on_hover_text("New elements go to the active workset (yours only, not saved)");
                });
                ui.separator();
                egui::Grid::new("worksets_rows")
                    .num_columns(4)
                    .striped(true)
                    .spacing([16.0, 4.0])
                    .show(ui, |ui| {
                        ui.strong("Name");
                        ui.strong("Elements");
                        ui.strong("Opened");
                        ui.strong("Visible in all views");
                        ui.end_row();
                        for r in &rows {
                            let mut name = r.name.clone();
                            if default == Some(r.id) {
                                name.push_str(" (default)");
                            }
                            if Some(r.id) == active {
                                name.push_str(" (active)");
                            }
                            let it = ui
                                .horizontal(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(SWATCH, SWATCH),
                                        egui::Sense::hover(),
                                    );
                                    if let Some(c) = r.swatch {
                                        ui.painter().rect_filled(rect, 2.0, c);
                                        drawn::note(ui, &format!("worksets:swatch:{}", r.name), "", rect);
                                    }
                                    ui.selectable_label(d.selected == Some(r.id), name)
                                })
                                .inner;
                            if noted(ui, &format!("worksets:row:{}", r.name), it).clicked() {
                                d.selected = Some(r.id);
                                d.rename = None;
                                d.delete = None;
                            }
                            ui.label(r.elements.to_string());
                            ui.label(if r.closed { "No" } else { "Yes" });
                            let mut v = r.visible;
                            let cb = ui.checkbox(&mut v, "").on_hover_text(
                                "Shown in every view unless a view's Visibility/Graphics overrides it",
                            );
                            if noted(ui, &format!("worksets:visible:{}", r.name), cb).changed() {
                                acts.push(Act::Run(
                                    Box::new(SetWorkset {
                                        workset: r.id,
                                        name: None,
                                        visible_by_default: Some(v),
                                        is_default: None,
                                    }
                                    .into(),
                                    ),
                                    "Workset visibility",
                                ));
                            }
                            ui.end_row();
                        }
                    });
                ui.separator();
                let sel = d.selected.and_then(|s| rows.iter().find(|r| r.id == s));
                let is_default = sel.is_some_and(|r| default == Some(r.id));
                let is_active = sel.is_some_and(|r| active == Some(r.id));
                ui.horizontal_wrapped(|ui| {
                    let b = ui.button("New…");
                    if noted(ui, "worksets:new", b).clicked() {
                        d.new_name = Some(String::new());
                        d.rename = None;
                        d.delete = None;
                    }
                    let b = ui
                        .add_enabled(sel.is_some(), egui::Button::new("Rename…"))
                        .on_disabled_hover_text("Pick a workset first");
                    if noted(ui, "worksets:rename", b).clicked() {
                        d.rename = sel.map(|r| r.name.clone());
                        d.new_name = None;
                        d.delete = None;
                    }
                    let b = ui
                        .add_enabled(sel.is_some() && !is_default, egui::Button::new("Delete…"))
                        .on_disabled_hover_text(if sel.is_none() {
                            "Pick a workset first"
                        } else {
                            "Make another workset the default first"
                        });
                    if noted(ui, "worksets:delete", b).clicked() {
                        if let Some(r) = sel {
                            let to = default.filter(|w| *w != r.id);
                            d.delete = Some((r.id, to));
                            d.new_name = None;
                            d.rename = None;
                        }
                    }
                    let b = ui
                        .add_enabled(sel.is_some_and(|r| r.closed), egui::Button::new("Open"))
                        .on_disabled_hover_text("Already open");
                    if noted(ui, "worksets:open", b).clicked() {
                        if let Some(r) = sel {
                            acts.push(Act::Opened(r.id, true));
                        }
                    }
                    let b = ui
                        .add_enabled(
                            sel.is_some_and(|r| !r.closed) && !is_active,
                            egui::Button::new("Close"),
                        )
                        .on_hover_text("Hide its elements in every view, for you only")
                        .on_disabled_hover_text(if is_active {
                            "The active workset stays open: make another one active first"
                        } else {
                            "Already closed"
                        });
                    if noted(ui, "worksets:close", b).clicked() {
                        if let Some(r) = sel {
                            acts.push(Act::Opened(r.id, false));
                        }
                    }
                    let b = ui
                        .add_enabled(sel.is_some() && !is_default, egui::Button::new("Make default"))
                        .on_hover_text("Elements of deleted worksets and agents' new elements go here")
                        .on_disabled_hover_text("Already the default");
                    if noted(ui, "worksets:default", b).clicked() {
                        if let Some(r) = sel {
                            acts.push(Act::Run(
                                Box::new(SetWorkset {
                                    workset: r.id,
                                    name: None,
                                    visible_by_default: None,
                                    is_default: Some(true),
                                }
                                .into(),
                                ),
                                "Default workset",
                            ));
                        }
                    }
                });
                if let Some(text) = &mut d.new_name {
                    let mut done = None;
                    ui.horizontal(|ui| {
                        ui.label("New workset:");
                        let t = ui.add(egui::TextEdit::singleline(text).desired_width(180.0));
                        if !t.has_focus() && text.is_empty() {
                            t.request_focus();
                        }
                        let t = noted(ui, "worksets:new:name", t);
                        let name = text.trim().to_string();
                        let enter = t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let ok = ui.add_enabled(!name.is_empty(), egui::Button::new("OK"));
                        if (noted(ui, "worksets:new:ok", ok).clicked() || enter) && !name.is_empty() {
                            done = Some(Some(name));
                        }
                        let b = ui.button("Cancel");
                        if noted(ui, "worksets:new:cancel", b).clicked() {
                            done = Some(None);
                        }
                    });
                    if let Some(name) = done {
                        if let Some(name) = name {
                            acts.push(Act::Run(
                                Box::new(CreateWorkset {
                                    name,
                                    visible_by_default: true,
                                }
                                .into(),
                                ),
                                "New workset",
                            ));
                        }
                        d.new_name = None;
                    }
                }
                if let (Some(text), Some(r)) = (&mut d.rename, sel) {
                    let mut done = None;
                    ui.horizontal(|ui| {
                        ui.label(format!("Rename {}:", r.name));
                        let t = ui.add(egui::TextEdit::singleline(text).desired_width(180.0));
                        let t = noted(ui, "worksets:rename:name", t);
                        let name = text.trim().to_string();
                        let enter = t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let changed = !name.is_empty() && name != r.name;
                        let ok = ui.add_enabled(changed, egui::Button::new("OK"));
                        if (noted(ui, "worksets:rename:ok", ok).clicked() || enter) && changed {
                            done = Some(Some(name));
                        }
                        let b = ui.button("Cancel");
                        if noted(ui, "worksets:rename:cancel", b).clicked() {
                            done = Some(None);
                        }
                    });
                    if let Some(name) = done {
                        if let Some(name) = name {
                            acts.push(Act::Run(
                                Box::new(SetWorkset {
                                    workset: r.id,
                                    name: Some(name),
                                    visible_by_default: None,
                                    is_default: None,
                                }
                                .into(),
                                ),
                                "Rename workset",
                            ));
                        }
                        d.rename = None;
                    }
                }
                if let Some((w, to)) = &mut d.delete {
                    let w = *w;
                    let mut done = None;
                    if let Some(r) = rows.iter().find(|r| r.id == w) {
                        ui.horizontal_wrapped(|ui| {
                            if r.elements > 0 {
                                ui.label(format!(
                                    "Delete {}: move its {} element(s) to",
                                    r.name, r.elements
                                ));
                                let to_name = rows
                                    .iter()
                                    .find(|x| Some(x.id) == *to)
                                    .map_or("", |x| x.name.as_str());
                                let c = egui::ComboBox::from_id_salt("worksets_move_to")
                                    .selected_text(to_name)
                                    .show_ui(ui, |ui| {
                                        for x in rows.iter().filter(|x| x.id != w) {
                                            let it = ui.selectable_label(Some(x.id) == *to, &x.name);
                                            let id = format!("worksets:move_to:{}", x.name);
                                            if noted(ui, &id, it).clicked() {
                                                *to = Some(x.id);
                                            }
                                        }
                                    });
                                noted(ui, "worksets:move_to", c.response);
                            } else {
                                ui.label(format!("Delete {}? It holds no elements.", r.name));
                            }
                            let ready = r.elements == 0 || to.is_some();
                            let ok = ui.add_enabled(ready, egui::Button::new("Delete"));
                            if noted(ui, "worksets:delete:ok", ok).clicked() {
                                done = Some(true);
                            }
                            let b = ui.button("Cancel");
                        if noted(ui, "worksets:delete:cancel", b).clicked() {
                                done = Some(false);
                            }
                        });
                    }
                    if let Some(yes) = done {
                        if yes {
                            let move_to = if rows.iter().any(|r| r.id == w && r.elements > 0) {
                                *to
                            } else {
                                None
                            };
                            acts.push(Act::Run(
                                Box::new(DeleteWorkset {
                                    workset: w,
                                    move_to,
                                }
                                .into(),
                                ),
                                "Delete workset",
                            ));
                        }
                        d.delete = None;
                    }
                }
                ui.separator();
                let b = ui.button("Done");
                if noted(ui, "worksets:done", b).clicked() {
                    done = true;
                }
            });
        self.manage.worksets.open &= open && !done;
        for a in acts {
            match a {
                Act::Run(cmd, label) => {
                    self.run_as(*cmd, Some(label));
                }
                Act::Active(w) => self.set_active_workset(w),
                Act::Opened(w, on) => {
                    if self.set_workset_open(w, on) {
                        let name = self
                            .session
                            .doc()
                            .get(w)
                            .map(|e| e.label())
                            .unwrap_or_default();
                        let what = if on {
                            "opened"
                        } else {
                            "closed: its elements are hidden in every view"
                        };
                        self.say(format!("Workset {name} {what}"), false);
                    }
                }
                Act::EnableWorksharing => self.enable_worksharing(),
            }
        }
    }
}

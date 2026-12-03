//! Visibility/Graphics window (Revit `VG`, ADR 0021 §3, ADR 0020 §2.6) for
//! the active view: *Model Categories* (a visibility check per category in
//! the project) and *Worksets* (Use global setting / Show / Hide per
//! workset). Each change is one `set_view`. Graphic overrides (lines,
//! patterns, halftone) wait for category overrides in view state.

use crate::app::FerroApp;
use crate::ui::drawn;
use eframe::egui;
use ferro_core::model::{Category, WorksetVisibility};
use ferro_core::ElementId;
use std::collections::BTreeSet;

/// Minimum width of the Visibility/Graphics window (points).
const WINDOW_MIN_WIDTH: f32 = 420.0;
/// Height of the scrolled list in each tab (points).
const LIST_HEIGHT: f32 = 320.0;

/// The tabs of the Visibility/Graphics window.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum VgTab {
    /// Model Categories: hide or show a category in this view.
    #[default]
    ModelCategories,
    /// Worksets: a workset's visibility in this view.
    Worksets,
}

/// The Visibility/Graphics window's state.
#[derive(Debug, Default)]
pub struct VgDraft {
    /// The window is shown.
    pub open: bool,
    /// The tab shown.
    pub tab: VgTab,
}

/// A workset's setting in one view (Revit's *Visibility Setting*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorksetSetting {
    /// Use the workset's *Visible in all views*.
    Global,
    /// Shown in this view.
    Show,
    /// Hidden in this view.
    Hide,
}

impl WorksetSetting {
    /// The label shown in the combo; `global` is the workset's default.
    fn label(self, global: bool) -> &'static str {
        match (self, global) {
            (Self::Global, true) => "Use global setting (Visible)",
            (Self::Global, false) => "Use global setting (Not visible)",
            (Self::Show, _) => "Show",
            (Self::Hide, _) => "Hide",
        }
    }

    /// The drawn-id slug of the setting.
    fn slug(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Show => "show",
            Self::Hide => "hide",
        }
    }
}

/// The view's workset list with workset `w` set to `s`, sorted by workset
/// (`workset_visibility`, ADR 0020 §2.6: absent = global setting).
pub fn with_workset_setting(
    list: &[WorksetVisibility],
    w: ElementId,
    s: WorksetSetting,
) -> Vec<WorksetVisibility> {
    let mut out: Vec<WorksetVisibility> = list.iter().filter(|o| o.workset != w).cloned().collect();
    match s {
        WorksetSetting::Global => {}
        WorksetSetting::Show | WorksetSetting::Hide => out.push(WorksetVisibility {
            workset: w,
            shown: s == WorksetSetting::Show,
        }),
    }
    out.sort_by_key(|o| o.workset);
    out
}

/// What a click in the window asks for, applied after drawing.
enum Act {
    Category(Category, bool),
    Workset(Vec<WorksetVisibility>),
}

/// Note `r` under drawn id `id` (scripts click it) and pass it on.
fn noted(ui: &egui::Ui, id: &str, r: egui::Response) -> egui::Response {
    drawn::note(ui, id, "", r.rect);
    r
}

impl FerroApp {
    /// Open the Visibility/Graphics window on its first tab.
    pub(crate) fn open_visibility_graphics(&mut self) {
        self.manage.vg = VgDraft {
            open: true,
            tab: VgTab::ModelCategories,
        };
    }

    /// Draw the Visibility/Graphics window when it is open.
    pub(crate) fn visibility_graphics_window(&mut self, ctx: &egui::Context) {
        if !self.manage.vg.open {
            return;
        }
        let doc = self.session.doc();
        let view = self.active_view().and_then(|v| doc.get(v));
        let title = view.map_or_else(|| "3D View".to_string(), |e| e.label());
        let data = view.and_then(|e| e.as_view()).cloned();
        let hidden: BTreeSet<Category> = data
            .as_ref()
            .map(|v| v.hidden_categories.iter().copied().collect())
            .unwrap_or_default();
        let present: BTreeSet<Category> = doc
            .elements()
            .map(|e| e.category)
            .filter(|c| c.is_hideable())
            .chain(hidden.iter().copied())
            .collect();
        let mut categories: Vec<(Category, String)> = present
            .into_iter()
            .map(|c| (c, crate::ui::category_label(c)))
            .collect();
        categories.sort_by(|a, b| a.1.cmp(&b.1));
        let list = data.map(|v| v.workset_visibility).unwrap_or_default();
        let worksets: Vec<(ElementId, String, bool)> = doc
            .worksets()
            .iter()
            .map(|e| {
                let global = e.as_workset().is_none_or(|w| w.visible_by_default);
                (e.id, e.label(), global)
            })
            .collect();
        let workshared = doc.is_workshared();
        let tab = &mut self.manage.vg.tab;
        let mut acts: Vec<Act> = Vec::new();
        let mut open = true;
        let mut done = false;
        crate::ui::windows::centred(egui::Window::new("Visibility/Graphics"), ctx)
            .open(&mut open)
            .resizable(true)
            .min_width(WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                ui.label(format!("Visibility/Graphics overrides for {title}"));
                ui.horizontal(|ui| {
                    for (t, label, id) in [
                        (
                            VgTab::ModelCategories,
                            "Model Categories",
                            "vg:tab:model_categories",
                        ),
                        (VgTab::Worksets, "Worksets", "vg:tab:worksets"),
                    ] {
                        let r = ui.selectable_label(*tab == t, label);
                        if noted(ui, id, r).clicked() {
                            *tab = t;
                        }
                    }
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height(LIST_HEIGHT)
                    .auto_shrink([false, true])
                    .show(ui, |ui| match *tab {
                        VgTab::ModelCategories => {
                            if categories.is_empty() {
                                ui.weak("Nothing drawn in this project yet.");
                            }
                            for (c, label) in &categories {
                                let mut shown = !hidden.contains(c);
                                let r = ui.checkbox(&mut shown, label);
                                if noted(ui, &format!("vg:category:{c}"), r).changed() {
                                    acts.push(Act::Category(*c, shown));
                                }
                            }
                        }
                        VgTab::Worksets => {
                            if !workshared {
                                ui.weak(
                                    "This project is not workshared: Manage › Worksets enables it.",
                                );
                                return;
                            }
                            egui::Grid::new("vg_worksets")
                                .num_columns(2)
                                .striped(true)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    ui.strong("Worksets");
                                    ui.strong("Visibility Setting");
                                    ui.end_row();
                                    for (w, name, global) in &worksets {
                                        let now = match list.iter().find(|o| o.workset == *w) {
                                            None => WorksetSetting::Global,
                                            Some(o) if o.shown => WorksetSetting::Show,
                                            Some(_) => WorksetSetting::Hide,
                                        };
                                        ui.label(name);
                                        let c = egui::ComboBox::from_id_salt(("vg_workset", *w))
                                            .selected_text(now.label(*global))
                                            .width(220.0)
                                            .show_ui(ui, |ui| {
                                                for s in [
                                                    WorksetSetting::Global,
                                                    WorksetSetting::Show,
                                                    WorksetSetting::Hide,
                                                ] {
                                                    let it = ui.selectable_label(
                                                        now == s,
                                                        s.label(*global),
                                                    );
                                                    let id =
                                                        format!("vg:workset:{name}:{}", s.slug());
                                                    if noted(ui, &id, it).clicked() && now != s {
                                                        acts.push(Act::Workset(
                                                            with_workset_setting(&list, *w, s),
                                                        ));
                                                    }
                                                }
                                            });
                                        noted(ui, &format!("vg:workset:{name}"), c.response);
                                        ui.end_row();
                                    }
                                });
                        }
                    });
                ui.separator();
                ui.weak("Line, pattern and halftone overrides are not in Ferro yet.");
                let b = ui.button("Close");
                if noted(ui, "vg:done", b).clicked() {
                    done = true;
                }
            });
        self.manage.vg.open &= open && !done;
        for a in acts {
            match a {
                Act::Category(c, true) => {
                    self.edit_view(|v| v.settings.unhide_categories = vec![c]);
                }
                Act::Category(c, false) => {
                    self.edit_view(|v| v.settings.hide_categories = vec![c]);
                }
                Act::Workset(list) => {
                    self.edit_view(|v| v.settings.workset_visibility = Some(list));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workset_setting_replaces_its_entry_and_global_removes_it() {
        let a = ElementId(4);
        let b = ElementId(2);
        let list = vec![WorksetVisibility {
            workset: a,
            shown: true,
        }];
        let hide_b = with_workset_setting(&list, b, WorksetSetting::Hide);
        assert_eq!(
            hide_b,
            vec![
                WorksetVisibility {
                    workset: b,
                    shown: false
                },
                WorksetVisibility {
                    workset: a,
                    shown: true
                },
            ]
        );
        let hide_a = with_workset_setting(&hide_b, a, WorksetSetting::Hide);
        assert!(hide_a.iter().all(|o| !o.shown) && hide_a.len() == 2);
        let global_a = with_workset_setting(&hide_a, a, WorksetSetting::Global);
        assert_eq!(global_a.len(), 1);
        assert_eq!(global_a[0].workset, b);
    }
}

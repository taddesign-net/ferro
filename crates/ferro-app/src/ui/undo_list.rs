//! The Quick Access undo and redo lists (Revit): a small arrow beside Undo
//! and Redo opens the recent steps by name, most recent first. Pointing at
//! a row marks it and every row above it; a click undoes (or redoes) all
//! of them at once (ADR 0010, 2026-11-25 amendment "Undo and redo").

use crate::app::FerroApp;
use crate::ui::registry::RegistryEntry;
use eframe::egui::{self, Align2, FontId, PopupCloseBehavior, RichText, Sense, Shape, Vec2};

/// Rows shown at most; older steps are reached by undoing further.
pub const MAX_ROWS: usize = 30;

/// Which list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    Undo,
    Redo,
}

/// The arrow beside Undo (entry `undo_list`).
pub fn undo_list_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    list_widget(app, ui, e, Which::Undo);
}

/// The arrow beside Redo (entry `redo_list`).
pub fn redo_list_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    list_widget(app, ui, e, Which::Redo);
}

/// How many steps a click on row `row` (0 = most recent) takes back.
pub fn steps_for_row(row: usize) -> usize {
    row + 1
}

/// The footer under the list: "Undo 3 steps" for `n` marked rows.
pub fn footer(verb: &str, n: usize) -> String {
    match n {
        0 => "Cancel".to_string(),
        1 => format!("{verb} 1 step"),
        _ => format!("{verb} {n} steps"),
    }
}

fn list_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry, which: Which) {
    let names = match which {
        Which::Undo => app.undo_list(),
        Which::Redo => app.redo_list(),
    };
    // Undo stays live while a command runs (like the Undo button); Redo
    // follows the rest of the Quick Access.
    let live = which == Which::Undo || !super::options_bar::dim_now(app);
    let enabled = live && !names.is_empty();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(12.0, 22.0), sense);
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        if resp.hovered() && enabled {
            ui.painter()
                .rect_filled(rect, 3.0, v.widgets.hovered.weak_bg_fill);
        }
        let t = crate::theme::of(ui);
        let colour = if enabled { t.primary } else { t.line };
        let c = rect.center();
        ui.painter().add(Shape::convex_polygon(
            vec![
                c + Vec2::new(-3.5, -1.5),
                c + Vec2::new(3.5, -1.5),
                c + Vec2::new(0.0, 2.5),
            ],
            colour,
            egui::Stroke::NONE,
        ));
    }
    let resp = resp.on_hover_text(e.tip);
    let verb = match which {
        Which::Undo => "Undo",
        Which::Redo => "Redo",
    };
    let mut chosen = None;
    egui::Popup::menu(&resp)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.set_min_width(220.0);
            let marked_id = egui::Id::unique(("ferro_history_marked", which == Which::Undo));
            let marked: usize = ui.data(|d| d.get_temp(marked_id).unwrap_or(0));
            let t = crate::theme::of(ui);
            let mut now = 0;
            for (i, name) in names.iter().take(MAX_ROWS).enumerate() {
                let on = i < marked;
                let text = if on {
                    RichText::new(name).color(t.on_accent)
                } else {
                    RichText::new(name)
                };
                let r = ui.add(
                    egui::Button::new(text)
                        .fill(if on {
                            t.accent
                        } else {
                            egui::Color32::TRANSPARENT
                        })
                        .min_size(Vec2::new(220.0, 0.0)),
                );
                if r.hovered() {
                    now = i + 1;
                }
                if r.clicked() {
                    chosen = Some(steps_for_row(i));
                }
            }
            ui.data_mut(|d| d.insert_temp(marked_id, now));
            ui.separator();
            let (rect, _) = ui.allocate_exact_size(Vec2::new(220.0, 16.0), Sense::hover());
            ui.painter().text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                footer(verb, now),
                FontId::proportional(12.0),
                t.text_weak,
            );
        });
    if let Some(n) = chosen {
        match which {
            Which::Undo => app.undo_steps(n),
            Which::Redo => app.redo_steps(n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_takes_back_itself_and_every_newer_step() {
        assert_eq!(steps_for_row(0), 1);
        assert_eq!(steps_for_row(4), 5);
    }

    #[test]
    fn the_footer_counts_the_marked_steps() {
        assert_eq!(footer("Undo", 0), "Cancel");
        assert_eq!(footer("Undo", 1), "Undo 1 step");
        assert_eq!(footer("Redo", 3), "Redo 3 steps");
    }
}

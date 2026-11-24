//! Double-click editing (ADR 0010 §8): Form editing and Type editing
//! (glossary), the Type panel and the ghosting hook.
//!
//! M7-5 fills in Type editing; for now a double-click on a Form enters
//! Form editing (as before) and the Type panel is a placeholder.

use crate::app::FerroApp;
use eframe::egui::{self, RichText};
use ferro_core::model::Category;
use ferro_core::ElementId;

/// What a double-click is editing (`app.editing`).
#[allow(dead_code)] // `Type` is entered by M7-5
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditState {
    /// A Form is edited in place: faces / edges / corners pick, drawing
    /// tools draw into it (SketchUp group editing).
    Form(ElementId),
    /// A `FamilyType` is edited: its instances highlighted, the rest
    /// ghosted, the Type panel lists the category's types.
    Type {
        /// Category of the edited type's instances (walls, floors, …).
        category: Category,
        /// The edited type element.
        type_id: ElementId,
    },
}

/// The viewport calls this when `element` is double-clicked with the
/// Select tool. A Form enters Form editing; other elements: nothing yet.
pub fn on_double_click(app: &mut FerroApp, element: ElementId) {
    let is_form = app
        .doc()
        .get(element)
        .is_some_and(|e| e.as_form().is_some());
    if is_form {
        app.editing = Some(EditState::Form(element));
        app.sub_sel.clear();
        app.selection.clear();
        app.say(
            "Editing the Form: click faces, edges or corners; Move stretches them; Esc to finish",
            false,
        );
    }
}

/// Draw the Type panel (the Type dock tab).
pub fn type_panel(app: &mut FerroApp, ui: &mut egui::Ui) {
    match app.editing {
        Some(EditState::Type { type_id, .. }) => {
            let name = app
                .doc()
                .get(type_id)
                .map(|e| e.label())
                .unwrap_or_default();
            ui.label(RichText::new(format!("Editing type {name}")).strong());
            if ui.button("Finish").clicked() {
                app.editing = None;
            }
        }
        _ => {
            ui.label(
                RichText::new("Double-click a wall, floor, door or window to edit its type.")
                    .weak(),
            );
        }
    }
}

/// Opacity to draw `element` with while something is edited (`Some(a)`,
/// `a` in 0..1 = ghosted: translucent and desaturated), or `None` to draw
/// it normally. Consulted by the viewport only while `app.editing` is set.
pub fn ghost_alpha(app: &FerroApp, element: ElementId) -> Option<f32> {
    let _ = (app, element);
    None
}

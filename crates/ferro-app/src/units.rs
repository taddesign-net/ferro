//! The project-unit drag box. Showing and reading quantities in the
//! project's display units lives in `ferro_interaction::units` (ADR 0038 §5).

pub use ferro_interaction::units::*;

use eframe::egui;
use ferro_core::math::QuantitySpec;
use ferro_core::model::project_settings::ProjectUnits;

/// A drag box editing a length stored in mm, shown in the project's length
/// unit. Returns the response; `mm` changes while the user drags or types.
pub fn length_drag(ui: &mut egui::Ui, u: &ProjectUnits, mm: &mut f64) -> egui::Response {
    let unit = u.display_unit(QuantitySpec::Length);
    let mut shown = unit.from_storage(*mm);
    // About 50 mm per pixel of drag, whatever the unit.
    let speed = unit.from_storage(50.0) - unit.from_storage(0.0);
    let mut d = egui::DragValue::new(&mut shown)
        .speed(speed)
        .suffix(format!(" {}", unit.symbol))
        // Typed values apply on Enter / focus loss, not per keystroke
        // (one command and one undo step per edit).
        .update_while_editing(false);
    if let Some(n) = decimals(u, QuantitySpec::Length) {
        d = d.fixed_decimals(n as usize);
    }
    let r = ui.add(d);
    if r.changed() && shown.is_finite() {
        *mm = unit.to_storage(shown);
    }
    r
}

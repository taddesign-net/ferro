//! Family freeform editing entry (ADR 0030 amendment 3 §11): editing an
//! instance of a parametric family first warns once, then makes the family
//! Direct and edits the instance; a Direct family edits without asking.

pub use ferro_interaction::tools::family_edit::FamilyEditWarning;

use crate::app::FerroApp;
use crate::ui::type_edit::{self, EditState};
use ferro_core::model::{ElementId, GeometrySource};
use ferro_core::ops::geometry_source::SetGeometrySource;

impl FerroApp {
    /// Editing `element` asks first: `true` when the warning is now up (or
    /// already up) and the caller must not enter editing yet.
    pub(crate) fn family_edit_entry(&mut self, element: ElementId) -> bool {
        if self.family_warning.is_some() {
            return true;
        }
        let Some(w) = FamilyEditWarning::of(self.doc(), element) else {
            return false;
        };
        self.end_command();
        self.say(w.count_text(), false);
        self.family_warning = Some(w);
        true
    }

    /// *Continue*: make the family Direct, then edit the instance. Cancelling
    /// the edit (Esc) undoes the conversion too.
    pub(crate) fn family_edit_continue(&mut self) {
        let Some(w) = self.family_warning.take() else {
            return;
        };
        if self.doc().get(w.instance).is_none() {
            return;
        }
        let editing_it = self.interaction.editing() == Some(EditState::Element(w.instance));
        if !editing_it && self.interaction.editing().is_some() {
            type_edit::finish(self);
        }
        self.begin_edit_history();
        let base = self.edit_base;
        let cmd = SetGeometrySource {
            element: w.instance,
            source: GeometrySource::Direct,
        };
        if !self.run(cmd.into()) {
            return;
        }
        if !editing_it {
            type_edit::on_double_click(self, w.instance);
        }
        if self.interaction.editing() == Some(EditState::Element(w.instance)) {
            self.edit_base = base;
            self.say(
                format!(
                    "{} is Direct: push / pull, move, offset and erase its faces and edges; every instance changes; FE finishes, Esc cancels",
                    w.family_name
                ),
                false,
            );
        }
    }

    /// *Cancel*: close the warning; nothing changes.
    pub(crate) fn family_edit_cancel(&mut self) {
        self.family_warning = None;
    }
}

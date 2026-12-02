//! Family freeform editing entry (ADR 0030 amendment 3 §11): editing an
//! instance of a parametric family first warns once, then makes the family
//! Direct and edits the instance; a Direct family edits without asking.

use crate::app::FerroApp;
use crate::ui::type_edit::{self, EditState};
use ferro_core::model::family_instance::instances_of;
use ferro_core::model::family_type::family_of;
use ferro_core::model::{Document, ElementId, GeometrySource};
use ferro_core::ops::geometry_source::SetGeometrySource;

/// The pending warning before a family becomes Direct: what the dialog shows.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyEditWarning {
    /// The instance double-clicked (edited after *Continue*).
    pub(crate) instance: ElementId,
    /// Its family.
    pub(crate) family: ElementId,
    /// The family's name.
    pub(crate) family_name: String,
    /// Instances of every type of the family, `instance` included.
    pub(crate) count: usize,
}

impl FamilyEditWarning {
    /// The warning for editing `instance`, or `None` when it is not an
    /// instance of a parametric family that can become Direct.
    pub fn of(doc: &Document, instance: ElementId) -> Option<FamilyEditWarning> {
        let e = doc.get(instance)?;
        e.as_family_instance()?;
        let family = family_of(doc, e)?;
        let def = &doc.get(family)?.as_family()?.family;
        if def.is_direct()
            || ferro_core::ops::geometry_source::can_convert_to_direct(doc, instance).is_err()
        {
            return None;
        }
        Some(FamilyEditWarning {
            instance,
            family,
            family_name: def.name.clone(),
            count: instances_of(doc, family).len(),
        })
    }

    /// "3 instances of Basic Door will change" ("1 instance" for one).
    pub fn count_text(&self) -> String {
        let noun = if self.count == 1 {
            "instance"
        } else {
            "instances"
        };
        format!("{} {noun} of {} will change", self.count, self.family_name)
    }
}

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
        let editing_it = self.editing == Some(EditState::Element(w.instance));
        if !editing_it && self.editing.is_some() {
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
        if self.editing == Some(EditState::Element(w.instance)) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::{AnyCommand, ExecContext, Session};
    use serde_json::{json, Value};

    fn exec(s: &mut Session, tool: &str, args: Value) -> Value {
        let cmd = AnyCommand::from_tool(tool, &args).expect("args");
        s.execute(cmd, &ExecContext::user()).expect("runs").output
    }

    #[test]
    fn the_warning_counts_every_instance_until_the_family_is_direct() {
        let mut s = Session::new(
            ferro_core::Document::new("t"),
            Box::new(ferro_core::ops::SequentialIds::new(1)),
        );
        let wall: ElementId = serde_json::from_value(
            exec(
                &mut s,
                "create_wall",
                json!({"start": [0, 0, 0], "end": [9000, 0, 0], "height": 3000}),
            )["element"]
                .clone(),
        )
        .expect("wall");
        let pkg = serde_json::to_value(ferro_core::model::family::basic_door().expect("door"))
            .expect("json");
        let out = exec(&mut s, "load_family", json!({ "family": pkg }));
        let types: Vec<ElementId> = serde_json::from_value(out["types"].clone()).expect("types");
        let mut doors = Vec::new();
        for x in [1500, 4500, 7500] {
            let o = exec(
                &mut s,
                "place_family_instance",
                json!({"type": types[0], "point": [x, 0, 0], "host": {"element": wall}}),
            );
            doors.push(serde_json::from_value::<ElementId>(o["element"].clone()).expect("id"));
        }
        let w = FamilyEditWarning::of(s.doc(), doors[1]).expect("a parametric family warns");
        assert_eq!((w.instance, w.count), (doors[1], 3));
        assert_eq!(w.count_text(), "3 instances of Basic Door will change");
        let one = FamilyEditWarning { count: 1, ..w };
        assert_eq!(one.count_text(), "1 instance of Basic Door will change");
        // Not a family instance: no warning.
        assert_eq!(FamilyEditWarning::of(s.doc(), wall), None);
        exec(
            &mut s,
            "set_geometry_source",
            json!({"element": doors[0], "source": "direct"}),
        );
        // Direct: every instance edits without asking.
        for d in doors {
            assert_eq!(FamilyEditWarning::of(s.doc(), d), None);
        }
    }
}

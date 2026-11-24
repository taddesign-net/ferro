//! Elements the command palette creates with default parameters, for
//! element kinds whose drawing tools (ADR 0012) do not exist yet. Each entry
//! builds one command from the document and the active level; the palette
//! lists entries after the built-in targets (`Target::Create`).

use crate::app::FerroApp;
use ferro_core::{AnyCommand, Document, ElementId};

/// One palette entry: its label and how it builds its command. `build`
/// returns `None` when the document cannot supply the defaults (no level,
/// no host).
pub(crate) struct CreateEntry {
    pub label: &'static str,
    pub build: fn(&Document, Option<ElementId>) -> Option<AnyCommand>,
}

/// Palette entries, in palette order.
pub(crate) const ENTRIES: &[CreateEntry] = &[
    // wave1 WP2 curves
    // wave1 WP3 families
    // wave1 WP4 structure and datums
    // wave1 WP5 envelope
    // wave1 WP6 circulation and rooms
    // wave1 WP7 annotation
    CreateEntry {
        label: "Text note",
        build: text_note,
    },
    CreateEntry {
        label: "Dimension",
        build: dimension,
    },
    CreateEntry {
        label: "Annotation tag",
        build: annotation_tag,
    },
    // wave1 WP8 kernel and model curves
];

/// Elevation of the active level (0 without one), mm.
fn level_z(doc: &Document, level: Option<ElementId>) -> f64 {
    level
        .and_then(|l| doc.get(l))
        .and_then(|l| l.as_level())
        .map_or(0.0, |l| l.elevation.mm())
}

/// A model text note "Text" at the origin of the active level.
fn text_note(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
    let z = level_z(doc, level);
    AnyCommand::from_tool(
        "create_text_note",
        &serde_json::json!({"content": "Text", "scope": "model", "origin": {"x": 0.0, "y": 0.0, "z": z}}),
    )
    .ok()
}

/// A 5 m model dimension along X on the active level.
fn dimension(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
    let z = level_z(doc, level);
    AnyCommand::from_tool(
        "create_dimension",
        &serde_json::json!({"start": {"x": 0.0, "y": -1000.0, "z": z}, "end": {"x": 5000.0, "y": -1000.0, "z": z}, "offset": -500}),
    )
    .ok()
}

/// A model tag on the first taggable element with geometry.
fn annotation_tag(doc: &Document, _level: Option<ElementId>) -> Option<AnyCommand> {
    let e = doc
        .elements()
        .find(|e| ferro_core::model::annotation_tag::is_taggable(e) && e.geometry().is_some())?;
    AnyCommand::from_tool(
        "create_annotation_tag",
        &serde_json::json!({"tagged": e.id, "scope": "model"}),
    )
    .ok()
}

/// Label of entry `i`; empty when there is no such entry.
pub(crate) fn label(i: u16) -> &'static str {
    ENTRIES.get(usize::from(i)).map_or("", |e| e.label)
}

impl FerroApp {
    /// Run palette entry `i` as one command (one undo step).
    pub(crate) fn run_create_entry(&mut self, i: u16) {
        let Some(entry) = ENTRIES.get(usize::from(i)) else {
            return;
        };
        match (entry.build)(self.doc(), self.active_level) {
            Some(cmd) => {
                self.run(cmd);
            }
            None => self.say(
                format!("{}: needs a level (and a host) first", entry.label),
                true,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ENTRIES;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::{AnyCommand, Document, Session};
    use serde_json::json;

    /// A document with level "L1" and a 6 m wall on it.
    fn fixture() -> (Session, ferro_core::ElementId) {
        let mut s = Session::new(Document::default(), Box::new(SequentialIds::new(1)));
        let user = ExecContext::user();
        let run = |s: &mut Session, name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap()
                .output
        };
        let level = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0.0}),
        );
        let level = serde_json::from_value(level["element"].clone()).unwrap();
        run(
            &mut s,
            "create_wall",
            json!({"start": {"x": 0.0, "y": 0.0, "z": 0.0}, "end": {"x": 6000.0, "y": 0.0, "z": 0.0}, "level": level}),
        );
        (s, level)
    }

    #[test]
    fn every_entry_creates_an_element_with_its_defaults() {
        for e in ENTRIES {
            let (mut s, level) = fixture();
            let before = s.doc().len();
            let cmd = (e.build)(s.doc(), Some(level))
                .unwrap_or_else(|| panic!("{}: no command", e.label));
            s.execute(cmd, &ExecContext::user())
                .unwrap_or_else(|f| panic!("{}: {f:?}", e.label));
            assert!(s.doc().len() > before, "{}: nothing created", e.label);
        }
        assert_eq!(super::label(u16::MAX), "");
    }
}

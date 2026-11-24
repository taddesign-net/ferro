//! Elements the command palette creates with default parameters, for
//! element kinds whose drawing tools (ADR 0012) do not exist yet. Each entry
//! builds one command from the document and the active level; the palette
//! lists entries after the built-in targets (`Target::Create`), and each has
//! its Ribbon button through the command registry (ADR 0022).

use crate::app::FerroApp;
use ferro_core::{AnyCommand, Document, ElementId};

mod envelope;

/// One palette entry: its label and how it builds its command. `build`
/// returns `None` when the document cannot supply the defaults (no level,
/// no host).
pub(crate) struct CreateEntry {
    /// Stable id, the same as its command registry entry's id.
    pub id: &'static str,
    pub label: &'static str,
    pub build: fn(&Document, Option<ElementId>) -> Option<AnyCommand>,
}

/// Palette entries, in palette order.
pub(crate) const ENTRIES: &[CreateEntry] = &[
    CreateEntry {
        id: "place_basic_door",
        label: "Basic Door (load the family, then place in a wall)",
        build: |doc, level| ferro_core::ops::family_commands::builtin_placement(doc, level, true),
    },
    CreateEntry {
        id: "place_basic_window",
        label: "Basic Window (load the family, then place in a wall)",
        build: |doc, level| ferro_core::ops::family_commands::builtin_placement(doc, level, false),
    },
    CreateEntry {
        id: "column",
        label: "Column",
        build: structure::column,
    },
    CreateEntry {
        id: "structural_column",
        label: "Structural column",
        build: structure::structural_column,
    },
    CreateEntry {
        id: "beam",
        label: "Beam",
        build: structure::beam,
    },
    CreateEntry {
        id: "foundation_isolated",
        label: "Foundation: isolated footing (1500 x 1500)",
        build: structure::isolated_footing,
    },
    CreateEntry {
        id: "foundation_wall",
        label: "Foundation: under the first wall without one",
        build: structure::wall_foundation,
    },
    CreateEntry {
        id: "foundation_slab",
        label: "Foundation: slab (10 x 8 m)",
        build: structure::foundation_slab,
    },
    CreateEntry {
        id: "grid",
        label: "Grid",
        build: structure::grid,
    },
    CreateEntry {
        id: "reference_plane",
        label: "Reference plane",
        build: structure::reference_plane,
    },
    CreateEntry {
        id: "roof_hip",
        label: "Roof (hip, 30°)",
        build: envelope::hip_roof,
    },
    CreateEntry {
        id: "roof_extrusion",
        label: "Roof by extrusion (gable)",
        build: envelope::extrusion_roof,
    },
    CreateEntry {
        id: "ceiling",
        label: "Ceiling (2700)",
        build: envelope::ceiling,
    },
    CreateEntry {
        id: "stair",
        label: "Stair (straight, to the next level)",
        build: |doc, level| {
            let level = level?;
            let base = doc.get(level)?.as_level()?.elevation.mm();
            let next = doc
                .levels()
                .into_iter()
                .filter_map(|l| Some((l.id, l.as_level()?.elevation.mm())))
                .filter(|(_, z)| *z > base + 1.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(id, _)| id);
            let run = serde_json::json!([{"start": {"x": 0.0, "y": -3000.0, "z": 0.0}, "end": {"x": 4480.0, "y": -3000.0, "z": 0.0}}]);
            let args = match next {
                Some(top) => serde_json::json!({"runs": run, "level": level, "top_level": top}),
                None => serde_json::json!({"runs": run, "level": level, "height": 3000.0}),
            };
            AnyCommand::from_tool("create_stair", &args).ok()
        },
    },
    CreateEntry {
        id: "railing",
        label: "Railing (on the last stair, else a 3 m run)",
        build: |doc, level| {
            let stair = doc
                .by_category(ferro_core::model::Category::Stairs)
                .filter(|e| matches!(e.body, ferro_core::ElementBody::Stair(_)))
                .map(|e| e.id)
                .max();
            let args = match stair {
                Some(s) => serde_json::json!({"host": s, "side": "right"}),
                None => {
                    serde_json::json!({"points": [{"x": 0.0, "y": -1000.0, "z": 0.0}, {"x": 3000.0, "y": -1000.0, "z": 0.0}], "level": level?})
                }
            };
            AnyCommand::from_tool("create_railing", &args).ok()
        },
    },
    CreateEntry {
        id: "room_separation",
        label: "Room separation lines (4 × 3 m rectangle)",
        build: |_, level| {
            let p = |x: f64, y: f64| serde_json::json!({"x": x, "y": y, "z": 0.0});
            let args = serde_json::json!({"points": [p(0.0, 1000.0), p(4000.0, 1000.0), p(4000.0, 4000.0), p(0.0, 4000.0)], "closed": true, "level": level?});
            AnyCommand::from_tool("create_room_separation_lines", &args).ok()
        },
    },
    CreateEntry {
        id: "room",
        label: "Room (at 2 m, 2.5 m on the level)",
        build: |_, level| {
            let args =
                serde_json::json!({"point": {"x": 2000.0, "y": 2500.0, "z": 0.0}, "level": level?});
            AnyCommand::from_tool("create_room", &args).ok()
        },
    },
    CreateEntry {
        id: "text_note",
        label: "Text note",
        build: text_note,
    },
    CreateEntry {
        id: "dimension",
        label: "Dimension",
        build: dimension,
    },
    CreateEntry {
        id: "annotation_tag",
        label: "Annotation tag",
        build: annotation_tag,
    },
    CreateEntry {
        id: "model_line",
        label: "Model line (5 m along X)",
        build: |doc, level| {
            let z = level_z(doc, level);
            let p = |x: f64| serde_json::json!({"x": x, "y": 2000.0, "z": z});
            let args = serde_json::json!({"curves": [{"start": p(0.0), "end": p(5000.0)}], "level": level});
            AnyCommand::from_tool("create_model_curve", &args).ok()
        },
    },
    CreateEntry {
        label: "Pipe (DN 50 run with an elbow, 2.7 m up)",
        build: |doc, level| mep::run(doc, level, "create_pipe", -4000.0, None),
    },
    CreateEntry {
        label: "Duct (400 × 200 run with an elbow, 3 m up)",
        build: |doc, level| mep::run(doc, level, "create_duct", -6000.0, Some(300.0)),
    },
    CreateEntry {
        label: "Cable tray (300 × 100, 3 m up)",
        build: |doc, level| mep::run(doc, level, "create_cable_tray", -8000.0, Some(300.0)),
    },
    CreateEntry {
        label: "Conduit (Ø20 run with an elbow, 2.7 m up)",
        build: |doc, level| mep::run(doc, level, "create_conduit", -10000.0, None),
    },
];

/// Defaults of the MEP entries (ADR 0019 §9): an L-shaped run on the active
/// level, south of the origin, so the automatic elbow shows. Interactive
/// routing tools come with M7-14.14.
mod mep {
    use ferro_core::{AnyCommand, Document, ElementId};
    use serde_json::json;

    pub(super) fn run(
        doc: &Document,
        level: Option<ElementId>,
        tool: &str,
        y: f64,
        lift: Option<f64>,
    ) -> Option<AnyCommand> {
        let level = level?;
        let z = super::level_z(doc, Some(level)) + 2700.0 + lift.unwrap_or(0.0);
        let p = |x: f64, y: f64| json!({"x": x, "y": y, "z": z});
        AnyCommand::from_tool(
            tool,
            &json!({"points": [p(0.0, y), p(4000.0, y), p(4000.0, y - 1500.0)], "level": level}),
        )
        .ok()
    }
}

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

/// Defaults of the structure and datum entries (ADR 0015 §5): a 3 m column
/// and a 6 m beam at the origin of the active level, footings and a
/// foundation slab, a 20 m grid (named by the sequence) and a vertical
/// reference plane.
mod structure {
    use ferro_core::model::ElementBody;
    use ferro_core::{AnyCommand, Document, ElementId};
    use serde_json::{json, Value};

    fn cmd(name: &str, args: Value) -> Option<AnyCommand> {
        AnyCommand::from_tool(name, &args).ok()
    }

    pub(super) fn column(_: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_column",
            json!({"location": {"x": 0, "y": 0, "z": 0}, "level": level?, "height": 3000}),
        )
    }

    pub(super) fn structural_column(_: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_column",
            json!({"location": {"x": 0, "y": 0, "z": 0}, "level": level?, "height": 3000, "category": "structural_columns"}),
        )
    }

    pub(super) fn beam(_: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_beam",
            json!({"start": {"x": 0, "y": 0, "z": 3000}, "end": {"x": 6000, "y": 0, "z": 3000}, "level": level?}),
        )
    }

    pub(super) fn isolated_footing(_: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_foundation",
            json!({"kind": "isolated", "location": {"x": 0, "y": 0, "z": 0}, "level": level?}),
        )
    }

    pub(super) fn wall_foundation(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        let has_one = |w: ElementId| {
            doc.elements()
                .any(|e| e.host_id == Some(w) && matches!(e.body, ElementBody::Foundation(_)))
        };
        let wall = doc
            .elements()
            .filter(|e| e.as_wall().is_some() && (level.is_none() || e.level_id == level))
            .map(|e| e.id)
            .find(|w| !has_one(*w))?;
        cmd("create_foundation", json!({"kind": "wall", "wall": wall}))
    }

    pub(super) fn foundation_slab(_: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_foundation",
            json!({"kind": "slab", "level": level?, "outline": [
                {"x": 0, "y": 0, "z": 0}, {"x": 10000, "y": 0, "z": 0},
                {"x": 10000, "y": 8000, "z": 0}, {"x": 0, "y": 8000, "z": 0}]}),
        )
    }

    pub(super) fn grid(_: &Document, _: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_grid",
            json!({"start": {"x": 0, "y": -2000, "z": 0}, "end": {"x": 0, "y": 18000, "z": 0}}),
        )
    }

    pub(super) fn reference_plane(_: &Document, _: Option<ElementId>) -> Option<AnyCommand> {
        cmd(
            "create_reference_plane",
            json!({"origin": {"x": 0, "y": 0, "z": 0}, "normal": {"x": 1, "y": 0, "z": 0}}),
        )
    }
}

/// Index of the entry with stable id `id`.
pub(crate) fn index_of(id: &str) -> Option<u16> {
    ENTRIES
        .iter()
        .position(|e| e.id == id)
        .and_then(|i| u16::try_from(i).ok())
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

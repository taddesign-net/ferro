//! File format versions and migrations (D-21, M5-21).
//!
//! `format_version` goes up whenever saved data gains a shape an older Ferro
//! cannot read. Opening a file runs every migration step from its version to
//! [`FORMAT_VERSION`]; saving always writes the current version. A file newer
//! than this app is refused with `ferro.io.version`.
//!
//! | Version | Milestone | What changed |
//! |---|---|---|
//! | 1 | M1–M4 | levels, Forms, walls, floors, openings, types, materials (colour, roughness) |
//! | 2 | M5 | quantity-typed parameters (`{"type":"quantity"}`), parameter definitions in the project, material assets (appearance, physical, thermal, environmental, cost), direct geometry of any category |
//! | 3 | M5 | phases (ADR 0006): elements of category `phases` with a `{"kind":"phase"}` body; `phase_created` / `phase_demolished` filled in |
//! | 4 | M5 | the relationship table (M5-5) |
//! | 5 | M5 | views (D-33, M5-22): elements of category `views` with a `{"kind":"view"}` body (camera, cut, display style, hidden elements / tags as uids, phase, phase filter) |
//! | 6 | M5 | design options (ADR 0006): elements of category `design_options` with `{"kind":"option_set"}` / `{"kind":"design_option"}` bodies (layers in the change format); `design_option` stays `null` in files |
//! | 7 | M5 | pins (ADR 0008): `"pinned": true` on pinned elements (omitted when false), `auto_pin_datums: true` in the project settings (omitted when false) |
//! | 8 | M7 | wave 1 (ADRs 0013–0016, one shared bump): categories `structural_columns`, `structural_framing`, `room_separation_lines`, `model_lines`, `text_notes`, `dimensions`, `annotation_tags`, and the bodies, curves and relationship kinds of the wave 1 elements |
//! | 9 | M7 | wave 3 (one shared bump): bodies `foundation` / `foundation_type` (ADR 0015 §5); `mirrored` on columns and beams (ADR 0017 §1.6; omitted when false); MEP (ADR 0019): the 17 MEP categories, bodies `mep_curve`, `mep_curve_type`, `mep_system`, `mep_system_type`, `connectors` on `connect` rows, the `mep` block of family definitions; views and worksets (ADR 0021 §3, ADR 0020 §2): `View` fields `scale`, `detail_level`, `crop_region`, `crop_view`, `show_crop_region`, `section_box_active`, `hidden_categories`, `workset_visibility` (workset uids), `worksharing_display` (each omitted at its default), category `worksets` with `{"kind":"workset"}` bodies, `"workset"` (a uid) on elements of a workshared project |
//! | 10 | M7 | wave 5 (ADR 0013 §8): no `opening` bodies; doors and windows are `family_instance`s of the built-in Basic Door / Basic Window, with the family and one type per size (`W × H`) in the file |
//! | 11 | M7 | curve edges (ADR 0030 amendment 2): `curve_edges` on Form bodies (omitted when empty), runs of facet edges kept with their exact curve |
//! | 12 | M7 | work planes (ADR 0037): category `work_planes` with `{"kind":"work_plane"}` bodies (host as a level / reference plane uid, a face reference or a free plane; offset; resolved plane), `work_plane` (a uid) on views (omitted when none) |
//! | 13 | M7 | shared unreleased step (ADR 0030 amendment 4 §3): the `worksharing` table of a local copy (ADR 0020 §4.3: central, local copy uid, user, last synced seq, closed worksets, sync base as `.fro.json` text); `.fro.json` never carries it; `soft_edges` and `hidden_edges` on bodies (omitted when empty), `soft_edges` written from the edges between two faces of one smooth group; `symbolic_lines` on family definitions (ADR 0013 amendment *symbolic lines*; omitted when empty) |
//!
//! Versions 2 to 7 only add data, so older files need no rewriting; the
//! steps are still listed so every version has one and the chain is tested.
//! Version 3 is needed because a format 2 reader refuses the new `phases`
//! category and `phase` body (unknown enum variants), even though the
//! element fields existed (always `null`) before. Versions 5 and 6 likewise: a
//! format 4 reader refuses the `views` category and `view` body, a format 5 reader the `design_options` category.
//! Version 7 is needed for the opposite reason: a format 6 reader ignores
//! unknown fields, so it would open a file with pins and silently drop
//! them on its next save, a loss of protection; the bump makes it refuse.
//! Version 8 is needed because a format 7 reader refuses the new categories,
//! bodies and curve variants; it also carries the rewrites of wave 1 (doors
//! and windows to family instances, ADR 0013 §8). Version 9 is needed
//! because a format 8 reader refuses the new categories and bodies
//! (foundations, MEP, worksets) and would silently drop `mirrored`, the new
//! view fields and element worksets (unknown fields) on its next save.
//! Version 10 rewrites data: each `opening` becomes a family instance on
//! the same wall (same uid), so a format 9 reader would see doors where
//! it expects openings; the bump keeps the rewrite one-way and tested.
//! Version 11 is additive like 7: a format 10 reader ignores the unknown
//! `curve_edges` key and would silently turn imprinted arcs back into plain
//! segments on its next save; the bump makes it refuse.
//! Version 12 is additive: a format 11 reader refuses the `work_planes`
//! category and `work_plane` body, and would drop a view's `work_plane` on
//! its next save.
//! Version 13 is additive: a format 12 reader would open a local copy as a
//! plain file and drop its `worksharing` table on the next full save,
//! silently detaching it from its central. Later keys of the same
//! unreleased step join this version: `soft_edges` / `hidden_edges` too
//! (a format 12 reader would drop them on save). A file saved at 13 before
//! those keys has the same gap as a format 12 file, so the soft edge step
//! also runs on a version 13 file whose bodies have no `soft_edges`.
//! A family's `symbolic_lines` join it as well (a format 12 reader would
//! drop them on save; a format 12 family has none).

use crate::IoError;
use ferro_core::model::Document;
use serde_json::Value;

/// Current file format version.
pub const FORMAT_VERSION: u32 = 13;

/// One migration: from version `n` to `n + 1`, on the raw JSON of the project
/// and the elements (before they are parsed).
type Step = fn(&mut Value, &mut Vec<Value>) -> Result<(), IoError>;

/// `STEPS[i]` migrates version `i + 1` to `i + 2`.
const STEPS: [Step; (FORMAT_VERSION - 1) as usize] = [
    v1_to_v2, v2_to_v3, v3_to_v4, v4_to_v5, v5_to_v6, v6_to_v7, v7_to_v8, v8_to_v9, v9_to_v10,
    v10_to_v11, v11_to_v12, v12_to_v13,
];

/// 1 → 2: additive (new optional fields and parameter types); nothing to rewrite.
fn v1_to_v2(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 2 → 3: additive (phases); nothing to rewrite.
fn v2_to_v3(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 3 → 4: additive (the relationship table, M5-5); older files have none.
/// The bump makes older readers refuse files they would lose rows from.
fn v3_to_v4(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 4 → 5: additive (views); nothing to rewrite.
fn v4_to_v5(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 5 → 6: additive (design options, ADR 0006); nothing to rewrite.
fn v5_to_v6(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 6 → 7: additive (pins, ADR 0008); older files have nothing pinned.
fn v6_to_v7(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 7 → 8: wave 1 (ADRs 0013–0016). New categories, bodies, curve variants
/// and relationship kinds only add data; rewrites of older data run here in
/// order.
fn v7_to_v8(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    // Bodies `column_type`, `column`, `beam_type`, `beam`, `grid`,
    // `reference_plane` and category `structural_foundation` are new:
    // nothing to rewrite.
    // Model curves (kind `model_curve`, category `model_lines`) and `drive`
    // rows are new in 8; version 7 files have none. Nothing to rewrite.
    Ok(())
}

/// 8 → 9: wave 3, additive only. Foundation bodies, `mirrored`, the MEP
/// categories, bodies, connector indices and family `mep` blocks, the view
/// fields of ADR 0021 §3 and worksets of ADR 0020 §2: a format 8 file has
/// none, and a format 8 view reads with the defaults (scale 1:100, medium,
/// section box active, nothing hidden by category). Nothing to rewrite.
fn v8_to_v9(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 9 → 10: openings become instances of the built-in Basic Door / Basic
/// Window (ADR 0013 §8); see [`crate::migrate_openings`].
fn v9_to_v10(_project: &mut Value, elements: &mut Vec<Value>) -> Result<(), IoError> {
    crate::migrate_openings::openings_to_family_instances(elements)
}

/// 10 → 11: additive (`curve_edges` on bodies, ADR 0030 amendment 2); a
/// format 10 body has none. Nothing to rewrite.
fn v10_to_v11(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 11 → 12: additive (work planes and `View.work_plane`, ADR 0037); a
/// format 11 file has none. Nothing to rewrite.
fn v11_to_v12(_project: &mut Value, _elements: &mut Vec<Value>) -> Result<(), IoError> {
    Ok(())
}

/// 12 → 13: the `worksharing` table of a local copy (ADR 0020 §4.3) and
/// family `symbolic_lines` are additive; bodies get `soft_edges` from their
/// smooth groups (ADR 0030 amendment 4 §3), see [`soften_same_group_edges`].
#[expect(clippy::ptr_arg, reason = "the signature is `Step`")]
fn v12_to_v13(_project: &mut Value, elements: &mut Vec<Value>) -> Result<(), IoError> {
    soften_bodies(elements);
    Ok(())
}

/// [`soften_same_group_edges`] on each element.
fn soften_bodies(elements: &mut [Value]) {
    elements.iter_mut().for_each(soften_same_group_edges);
}

/// Write `soft_edges` on every body in `v` that has none: the edges between
/// two different faces of one smooth group, so a body saved before soft
/// edges were stored draws as it did. Edges with a dangling id are skipped.
fn soften_same_group_edges(v: &mut Value) {
    match v {
        Value::Object(map) => {
            if map.contains_key("half_edges") && map.contains_key("edges") {
                if !map.contains_key("soft_edges") {
                    let soft = same_group_edges(map);
                    if !soft.is_empty() {
                        map.insert("soft_edges".into(), soft.into_iter().collect());
                    }
                }
            } else {
                map.values_mut().for_each(soften_same_group_edges);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(soften_same_group_edges),
        _ => {}
    }
}

/// The edge ids of a raw body whose two half-edges lie on different faces
/// of one smooth group, in id order.
fn same_group_edges(body: &serde_json::Map<String, Value>) -> std::collections::BTreeSet<u64> {
    let get = |table: &str, id: &Value| -> Option<Value> {
        let key = id.as_u64()?.to_string();
        body.get(table)?.get(&key).cloned()
    };
    let face_of = |h: &Value| -> Option<(u64, u64)> {
        let lp = get("loops", get("half_edges", h)?.get("loop_id")?)?;
        let face = lp.get("face")?.as_u64()?;
        let group = get("faces", &Value::from(face))?
            .get("smooth_group")?
            .as_u64()?;
        Some((face, group))
    };
    let Some(Value::Object(edges)) = body.get("edges") else {
        return Default::default();
    };
    edges
        .iter()
        .filter_map(|(id, halves)| {
            let [a, b] = halves.as_array()?.as_slice() else {
                return None;
            };
            let ((fa, ga), (fb, gb)) = (face_of(a)?, face_of(b)?);
            (fa != fb && ga == gb).then(|| id.parse::<u64>().ok())?
        })
        .collect()
}

/// Check a file's version and bring its data up to [`FORMAT_VERSION`].
///
/// Fails with `ferro.io.version` when the version is missing, 0, or newer
/// than this app.
pub fn migrate(
    version: u32,
    project: &mut Value,
    elements: &mut Vec<Value>,
) -> Result<(), IoError> {
    if version == 0 {
        return Err(IoError::new(
            "ferro.io.version",
            "the file has no format version; it was not written by Ferro",
        ));
    }
    if version > FORMAT_VERSION {
        return Err(IoError::new(
            "ferro.io.version",
            format!(
                "this file was saved by a newer Ferro (file format {version}, this app reads up to {FORMAT_VERSION}); please update Ferro"
            ),
        ));
    }
    for step in &STEPS[(version - 1) as usize..] {
        step(project, elements)?;
    }
    if version == 13 {
        soften_bodies(elements);
    }
    Ok(())
}

/// Finish a document once it is assembled from a migrated file.
/// A file older than format 10 gets the placement and bodies of its former
/// openings ([`crate::migrate_openings::place_migrated`]).
pub(crate) fn after_load(version: u32, doc: Document) -> Result<Document, IoError> {
    if version < 10 {
        crate::migrate_openings::place_migrated(doc)
    } else {
        Ok(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_version_has_a_step_and_current_is_a_no_op() {
        assert_eq!(STEPS.len() as u32, FORMAT_VERSION - 1);
        let (mut p, mut e) = (json!({"name": "x"}), vec![json!({"kind": "level"})]);
        migrate(FORMAT_VERSION, &mut p, &mut e).unwrap();
        migrate(1, &mut p, &mut e).unwrap();
        migrate(2, &mut p, &mut e).unwrap();
        migrate(3, &mut p, &mut e).unwrap();
        migrate(4, &mut p, &mut e).unwrap();
        migrate(6, &mut p, &mut e).unwrap();
        migrate(7, &mut p, &mut e).unwrap();
        migrate(8, &mut p, &mut e).unwrap();
        migrate(9, &mut p, &mut e).unwrap();
        migrate(10, &mut p, &mut e).unwrap();
        assert_eq!(p, json!({"name": "x"}));
    }

    /// A raw body: edges 1–5 between faces 10 and 11 (group 7), face 12
    /// (group 8), face 13 (no group); half-edge ids are the edge id × 10 and
    /// × 10 + 1.
    fn raw_body() -> Value {
        let he = |l: u64| json!({"loop_id": l});
        json!({
            "vertices": {}, "next_id": 99,
            "half_edges": {
                "10": he(100), "11": he(110),
                "20": he(100), "21": he(100),
                "30": he(100),
                "40": he(100), "41": he(120),
                "50": he(130), "51": he(110),
                "60": he(100),
            },
            "edges": {
                "1": [10, 11], "2": [20, 21], "3": [30, null],
                "4": [40, 41], "5": [50, 51], "6": [60, 61],
            },
            "loops": {"100": {"face": 10}, "110": {"face": 11}, "120": {"face": 12}, "130": {"face": 13}},
            "faces": {
                "10": {"smooth_group": 7}, "11": {"smooth_group": 7},
                "12": {"smooth_group": 8}, "13": {"smooth_group": null},
            },
        })
    }

    /// Only edge 1 joins two faces of one group: one face on both sides
    /// (2), one side open (3), two groups (4), an ungrouped face (5) and a
    /// dangling half-edge id (6) stay hard, without a failure.
    #[test]
    fn soft_edges_come_from_two_faces_of_one_group_only() {
        let mut v = json!({"kind": "form", "body": raw_body()});
        soften_same_group_edges(&mut v);
        assert_eq!(v["body"]["soft_edges"], json!([1]));
    }

    /// Bodies are found at any depth; a body that already has the key (even
    /// empty), a body with no groups and roof `edges` are left as they are.
    #[test]
    fn soft_edges_step_finds_nested_bodies_and_keeps_present_keys() {
        let mut kept = raw_body();
        kept["soft_edges"] = json!([]);
        let mut plain = raw_body();
        for f in ["10", "11", "12"] {
            plain["faces"][f]["smooth_group"] = Value::Null;
        }
        let roof = json!({"kind": "roof", "edges": [{"slope": 0.5}]});
        let mut v = json!({"family": {"forms": [{"body": raw_body()}, {"body": kept.clone()}, {"body": plain.clone()}]}, "roof": roof.clone()});
        soften_same_group_edges(&mut v);
        assert_eq!(v["family"]["forms"][0]["body"]["soft_edges"], json!([1]));
        assert_eq!(v["family"]["forms"][1]["body"], kept);
        assert_eq!(v["family"]["forms"][2]["body"], plain);
        assert_eq!(v["roof"], roof);
    }

    /// The step runs from format 12 and on a format 13 file saved before the
    /// key, never on a file that has it.
    #[test]
    fn format_12_and_early_13_files_get_soft_edges() {
        for version in [11, 12, 13] {
            let (mut p, mut e) = (json!({}), vec![json!({"body": raw_body()})]);
            migrate(version, &mut p, &mut e).unwrap();
            assert_eq!(e[0]["body"]["soft_edges"], json!([1]), "format {version}");
        }
    }

    #[test]
    fn missing_and_future_versions_are_refused_clearly() {
        let (mut p, mut e) = (json!({}), Vec::new());
        let err = migrate(0, &mut p, &mut e).unwrap_err();
        assert_eq!(err.code, "ferro.io.version");
        let err = migrate(FORMAT_VERSION + 1, &mut p, &mut e).unwrap_err();
        assert!(err.message.contains("newer Ferro"), "{}", err.message);
    }
}

#[cfg(test)]
mod file_tests {
    use crate::{document_from_json, document_to_json, load_fro, save_fro};

    /// A house saved in format 1 (M4): levels, walls with joins, a floor,
    /// a door, a window, wall / floor types, a material, a Form.
    const M4_HOUSE: &str = include_str!("../tests/fixtures/m4-house.v1.fro.json");

    #[test]
    fn m4_json_file_opens_and_saves_as_current_version() {
        let doc = document_from_json(M4_HOUSE).expect("format 1 opens");
        assert!(doc.len() >= 8, "elements kept: {}", doc.len());
        let again = document_to_json(&doc).unwrap();
        assert!(again.contains(&format!("\"format_version\": {}", super::FORMAT_VERSION)));
        assert_eq!(document_from_json(&again).unwrap(), doc, "round trip");
    }

    #[test]
    fn m4_fro_file_opens_and_is_upgraded_on_save() {
        let doc = document_from_json(M4_HOUSE).unwrap();
        let dir = std::env::temp_dir().join(format!("ferro-migrate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("house.fro");
        save_fro(&path, &doc, &[]).unwrap();
        // Make it a format 1 file, as M4 wrote it.
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute(
            "UPDATE meta SET value = '1' WHERE key = 'format_version'",
            [],
        )
        .unwrap();
        drop(conn);
        let (loaded, _) = load_fro(&path).expect("format 1 .fro opens");
        assert_eq!(loaded, doc);
        save_fro(&path, &loaded, &[]).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        let v: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'format_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, super::FORMAT_VERSION.to_string());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A box at `x` mm with one top edge softened and, when `hide`, another
    /// top edge hidden; returns the document and the two edges.
    fn flagged_box(
        x: f64,
        hide: bool,
    ) -> (
        ferro_core::model::Document,
        ferro_core::ElementId,
        ferro_core::topo::EdgeId,
        ferro_core::topo::EdgeId,
    ) {
        use ferro_core::model::Document;
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut s = Session::new(Document::new("s"), Box::new(SequentialIds::new(1)));
        let user = ExecContext::user();
        let run = |s: &mut Session, name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output
        };
        let o = run(
            &mut s,
            "create_box",
            serde_json::json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
        );
        let e: ferro_core::ElementId = serde_json::from_value(o["element"].clone()).unwrap();
        let tops: Vec<_> = s
            .doc()
            .get(e)
            .unwrap()
            .as_form()
            .unwrap()
            .body
            .edges()
            .filter(|(_, a, b)| a.z > 999.0 && b.z > 999.0)
            .map(|(id, _, _)| id)
            .collect();
        run(
            &mut s,
            "soften_edges",
            serde_json::json!({"element": e, "edges": [tops[0]]}),
        );
        if hide {
            run(
                &mut s,
                "hide_edges",
                serde_json::json!({"element": e, "edges": [tops[1]]}),
            );
        }
        (s.doc().clone(), e, tops[0], tops[1])
    }

    /// Drop every `soft_edges` / `hidden_edges` key, as a file written
    /// before them has none.
    fn strip_edge_sets(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                m.remove("soft_edges");
                m.remove("hidden_edges");
                m.values_mut().for_each(strip_edge_sets);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip_edge_sets),
            _ => {}
        }
    }

    /// Format 13: soft and hidden edges survive a save and load, byte for
    /// byte, in `.fro.json` and `.fro`, near the origin and 5 km out.
    #[test]
    fn soft_and_hidden_edges_round_trip() {
        for x in [0.0, 5_000_000.0] {
            let (doc, e, soft, hidden) = flagged_box(x, true);
            let text = document_to_json(&doc).unwrap();
            assert!(text.contains("\"soft_edges\"") && text.contains("\"hidden_edges\""));
            let back = document_from_json(&text).unwrap();
            assert_eq!(document_to_json(&back).unwrap(), text, "x = {x}");
            let body = &back.get(e).unwrap().as_form().unwrap().body;
            assert!(body.is_soft(soft) && !body.is_hidden(soft));
            assert!(body.is_hidden(hidden) && !body.is_soft(hidden));
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("edges.fro");
            save_fro(&path, &doc, &[]).unwrap();
            let loaded = load_fro(&path).unwrap().0;
            assert_eq!(document_to_json(&loaded).unwrap(), text, ".fro, x = {x}");
        }
    }

    /// A format 12 file, and a format 13 file saved before the keys, have
    /// smooth groups but no `soft_edges`: the migration writes the same set
    /// as the soft edges they were drawn with, so they open and save byte
    /// for byte as the file they came from.
    #[test]
    fn format_12_file_migrates_and_draws_unchanged() {
        for x in [0.0, 5_000_000.0] {
            let (doc, e, soft, _) = flagged_box(x, false);
            let text = document_to_json(&doc).unwrap();
            let full: serde_json::Value = serde_json::from_str(&text).unwrap();
            for version in [12, 13] {
                let mut old = full.clone();
                strip_edge_sets(&mut old);
                old["format_version"] = version.into();
                assert!(!old.to_string().contains("soft_edges"));
                let (mut p, mut els) = (
                    old["project"].clone(),
                    old["elements"].as_array().cloned().unwrap(),
                );
                super::migrate(version, &mut p, &mut els).unwrap();
                assert_eq!(
                    els,
                    full["elements"].as_array().cloned().unwrap(),
                    "format {version}, x = {x}"
                );
                let opened = document_from_json(&old.to_string()).unwrap();
                assert_eq!(
                    document_to_json(&opened).unwrap(),
                    text,
                    "format {version}, x = {x}"
                );
                let body = &opened.get(e).unwrap().as_form().unwrap().body;
                assert_eq!(body.soft_edges().collect::<Vec<_>>(), vec![soft]);
            }
        }
    }

    /// Format 13: a loaded family's symbolic lines survive a save and load
    /// byte for byte in `.fro.json` and `.fro`; a format 12 file (none)
    /// opens and saves as the current version.
    #[test]
    fn family_symbolic_lines_round_trip_and_format_12_opens() {
        use ferro_core::model::Document;
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut pkg =
            serde_json::to_value(ferro_core::model::family::basic_door().unwrap()).unwrap();
        pkg["family"]["symbolic_lines"] = serde_json::json!([
            {"name": "swing_leaf", "plane": "plan", "points": [["leaf_left", 0], ["leaf_left", "Width"]]},
            {"name": "swing_arc", "plane": "plan", "points": [["leaf_left", "Width"],
                {"at": ["leaf_right", 0], "through": ["-Width / 2 + Width * cos(45°)", "Width * sin(45°)"]}]}
        ]);
        let mut s = Session::new(Document::new("s"), Box::new(SequentialIds::new(1)));
        s.execute(
            AnyCommand::from_tool("load_family", &serde_json::json!({"family": pkg})).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("load_family: {f:?}"));
        let text = document_to_json(s.doc()).unwrap();
        assert!(text.contains("\"symbolic_lines\"") && text.contains("\"swing_arc\""));
        let back = document_from_json(&text).unwrap();
        assert_eq!(document_to_json(&back).unwrap(), text, "byte-equal");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lines.fro");
        save_fro(&path, s.doc(), &[]).unwrap();
        assert_eq!(document_to_json(&load_fro(&path).unwrap().0).unwrap(), text);
        let doc = document_from_json(M4_HOUSE).unwrap();
        let current = document_to_json(&doc).unwrap();
        let v12 = current.replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 12",
        );
        assert_ne!(v12, current);
        assert_eq!(
            document_to_json(&document_from_json(&v12).unwrap()).unwrap(),
            current
        );
    }

    /// Format 11: a Form with an imprinted circle keeps its curve edge
    /// through a save and load; a format 10 file (no `curve_edges`) opens
    /// and saves as the current version.
    #[test]
    fn curve_edges_round_trip_and_format_10_opens() {
        use ferro_core::model::Document;
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut s = Session::new(Document::new("c"), Box::new(SequentialIds::new(1)));
        let user = ExecContext::user();
        let run = |s: &mut Session, name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output
        };
        let o = run(
            &mut s,
            "create_box",
            serde_json::json!({"origin": {"x":0,"y":0,"z":0}, "width": 4000, "depth": 3000, "height": 1000}),
        );
        let e: ferro_core::ElementId = serde_json::from_value(o["element"].clone()).unwrap();
        let body = |s: &Session| s.doc().get(e).unwrap().as_form().unwrap().body.clone();
        let b = body(&s);
        let top = b
            .face_ids()
            .find(|f| b.face_normal(*f).unwrap().as_vec().z > 0.5)
            .unwrap();
        run(
            &mut s,
            "create_circle",
            serde_json::json!({"center": {"x":2000,"y":1500,"z":1000}, "radius": 600, "segments": 24, "element": e, "face": top}),
        );
        assert_eq!(body(&s).curve_edges().count(), 1);
        let text = document_to_json(s.doc()).unwrap();
        assert!(text.contains("\"curve_edges\""));
        let back = document_from_json(&text).unwrap();
        assert_eq!(back.get(e), s.doc().get(e), "curve edge round trip");
        assert_eq!(document_to_json(&back).unwrap(), text);
        // Format 10: the M4 house as wave 5 wrote it (no curve edges).
        let doc = document_from_json(M4_HOUSE).unwrap();
        let v10 = document_to_json(&doc).unwrap().replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 10",
        );
        assert!(v10.contains("\"format_version\": 10"));
        let old = document_from_json(&v10).expect("format 10 opens");
        assert_eq!(old, doc);
        assert!(document_to_json(&old)
            .unwrap()
            .contains(&format!("\"format_version\": {}", super::FORMAT_VERSION)));
    }

    /// Format 12: work planes of each host kind and a view's work plane
    /// survive a save and load byte for byte (ids become uids in the file); a
    /// format 11 file (none) opens and saves as the current version.
    #[test]
    fn work_planes_round_trip_and_format_11_opens() {
        use ferro_core::model::{Document, ElementBody};
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut s = Session::new(
            document_from_json(M4_HOUSE).unwrap(),
            Box::new(SequentialIds::new(10_000)),
        );
        let user = ExecContext::user();
        let run = |s: &mut Session, name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output
        };
        let id = |o: &serde_json::Value| -> ferro_core::ElementId {
            serde_json::from_value(o["element"].clone()).unwrap()
        };
        let level = s
            .doc()
            .elements()
            .find(|e| e.as_level().is_some())
            .map(|e| e.id)
            .unwrap();
        let rp = id(&run(
            &mut s,
            "create_reference_plane",
            serde_json::json!({"origin": {"x": 0, "y": 0, "z": 0}, "normal": {"x": 0, "y": 1, "z": 0}}),
        ));
        let view = id(&run(
            &mut s,
            "create_view",
            serde_json::json!({"name": "WP plan", "view_type": "plan_view", "level": level}),
        ));
        let on_level = id(&run(
            &mut s,
            "create_work_plane",
            serde_json::json!({"host": {"level": level}, "offset": 1200, "view": view}),
        ));
        run(
            &mut s,
            "create_work_plane",
            serde_json::json!({"host": {"reference_plane": rp}}),
        );
        run(
            &mut s,
            "create_work_plane",
            serde_json::json!({"host": {"points": [{"x": 0, "y": 0, "z": 0}, {"x": 1000, "y": 0, "z": 500}, {"x": 0, "y": 1000, "z": 0}]}}),
        );
        let boxed = id(&run(
            &mut s,
            "create_box",
            serde_json::json!({"origin": {"x": 20000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
        ));
        let top = {
            let g = s.doc().get(boxed).and_then(|e| e.geometry()).unwrap();
            g.face_ids()
                .find(|f| g.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
                .unwrap()
        };
        let on_face = id(&run(
            &mut s,
            "create_work_plane",
            serde_json::json!({"host": {"face": {"element": boxed, "face": top}}, "offset": 50}),
        ));
        let text = document_to_json(s.doc()).unwrap();
        assert!(text.contains("\"work_planes\"") && text.contains("\"work_plane\""));
        let back: Document = document_from_json(&text).unwrap();
        assert_eq!(
            document_to_json(&back).unwrap(),
            text,
            "byte-equal round trip"
        );
        let wps = back
            .elements()
            .filter(|e| matches!(e.body, ElementBody::WorkPlane(_)))
            .count();
        assert_eq!(wps, 4);
        let ElementBody::WorkPlane(face_wp) = &back.get(on_face).unwrap().body else {
            panic!("face work plane")
        };
        assert_eq!(
            Some(face_wp),
            s.doc().get(on_face).and_then(|e| match &e.body {
                ElementBody::WorkPlane(w) => Some(w),
                _ => None,
            }),
            "the face reference and its status survive the round trip"
        );
        let v = back.get(view).unwrap();
        let ElementBody::View(v) = &v.body else {
            panic!("view")
        };
        assert_eq!(v.work_plane, Some(on_level));
        // Format 11: the M4 house as format 11 wrote it (no work planes).
        let doc = document_from_json(M4_HOUSE).unwrap();
        let v11 = document_to_json(&doc).unwrap().replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 11",
        );
        assert!(v11.contains("\"format_version\": 11"));
        let old = document_from_json(&v11).expect("format 11 opens");
        assert_eq!(old, doc);
    }

    /// Format 8: a wave 1 category round-trips, and a format 7 file still
    /// opens and saves as format 8.
    #[test]
    fn wave_one_category_round_trips_and_format_7_opens() {
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let doc = document_from_json(M4_HOUSE).unwrap();
        let v7 = document_to_json(&doc).unwrap().replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 7",
        );
        assert!(v7.contains("\"format_version\": 7"));
        let old = document_from_json(&v7).expect("format 7 opens");
        assert!(document_to_json(&old)
            .unwrap()
            .contains(&format!("\"format_version\": {}", super::FORMAT_VERSION)));
        let mut s = Session::new(doc, Box::new(SequentialIds::new(1_000)));
        let user = ExecContext::user();
        let col = s
            .execute(
                AnyCommand::from_tool(
                    "create_box",
                    &serde_json::json!({"origin": {"x": 0.0, "y": 0.0, "z": 0.0}, "width": 400.0, "depth": 400.0, "height": 3000.0}),
                )
                .unwrap(),
                &user,
            )
            .unwrap()
            .output["element"]
            .clone();
        s.execute(
            AnyCommand::from_tool(
                "set_category",
                &serde_json::json!({"element": col, "category": "structural_columns"}),
            )
            .unwrap(),
            &user,
        )
        .unwrap();
        let text = document_to_json(s.doc()).unwrap();
        assert!(text.contains("\"structural_columns\""));
        let back = document_from_json(&text).unwrap();
        let uid = s
            .doc()
            .get(serde_json::from_value(col).unwrap())
            .unwrap()
            .uid;
        let e = back.elements().find(|e| e.uid == uid).expect("column kept");
        assert_eq!(e.category, ferro_core::model::Category::StructuralColumns);
        assert_eq!(back.len(), s.doc().len());
    }

    /// Format 9: a format 8 file opens with the view defaults; view fields,
    /// worksets and element assignments round-trip (assignments as uids).
    #[test]
    fn view_fields_and_worksets_round_trip_and_format_8_opens() {
        use ferro_core::model::{Category, DetailLevel, WorksharingDisplay};
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let doc = document_from_json(M4_HOUSE).unwrap();
        let v8 = document_to_json(&doc).unwrap().replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 8",
        );
        let old = document_from_json(&v8).expect("format 8 opens");
        assert_eq!(old.len(), doc.len());
        let mut s = Session::new(doc, Box::new(SequentialIds::new(3_000)));
        let user = ExecContext::user();
        let run = |s: &mut Session, tool: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(tool, &args).unwrap(), &user)
                .unwrap()
                .output
        };
        let v = run(
            &mut s,
            "create_view",
            serde_json::json!({"name": "Wave3", "view_type": "view_3d", "scale": 50, "detail_level": "fine"}),
        )["element"]
            .clone();
        let w = run(
            &mut s,
            "create_workset",
            serde_json::json!({"name": "Workset1"}),
        )["element"]
            .clone();
        run(
            &mut s,
            "set_view",
            serde_json::json!({"view": v, "hide_categories": ["walls"], "section_box_active": false,
                "worksharing_display": "worksets", "workset_visibility": [{"workset": w, "shown": false}]}),
        );
        let text = document_to_json(s.doc()).unwrap();
        let back = document_from_json(&text).unwrap();
        let uid = |id: &serde_json::Value| {
            s.doc()
                .get(serde_json::from_value(id.clone()).unwrap())
                .unwrap()
                .uid
        };
        let bv = back.elements().find(|e| e.uid == uid(&v)).unwrap();
        let bv = bv.as_view().unwrap();
        assert_eq!(bv.scale, 50);
        assert_eq!(bv.detail_level, DetailLevel::Fine);
        assert!(!bv.section_box_active);
        assert_eq!(bv.hidden_categories, vec![Category::Walls]);
        assert_eq!(bv.worksharing_display, WorksharingDisplay::Worksets);
        let bw = back.elements().find(|e| e.uid == uid(&w)).unwrap().id;
        assert_eq!(bv.workset_visibility[0].workset, bw);
        assert_eq!(back.default_workset(), Some(bw));
        let walls: Vec<_> = back
            .by_category(Category::Walls)
            .filter(|e| e.as_wall().is_some())
            .collect();
        assert!(!walls.is_empty());
        assert!(walls.iter().all(|e| e.workset == Some(bw)));
        assert_eq!(back.len(), s.doc().len());
    }

    /// Format 8, WP4 (ADR 0015 §5): columns, beams, their types, grids and
    /// reference planes round-trip with their body kind tags; geometry is
    /// regenerated on load.
    #[test]
    fn structure_and_datum_bodies_round_trip() {
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut s = Session::new(
            document_from_json(M4_HOUSE).unwrap(),
            Box::new(SequentialIds::new(2_000)),
        );
        let user = ExecContext::user();
        for (name, args) in [
            (
                "create_column_type",
                serde_json::json!({"name": "HEB 300", "category": "structural_columns",
                    "profile": {"shape": "i", "h": 300, "b": 300, "tw": 11, "tf": 19}}),
            ),
            (
                "create_column",
                serde_json::json!({"location": {"x": 30000, "y": 0, "z": 0}, "height": 3000,
                    "category": "structural_columns", "slant_top": {"x": 30500, "y": 0, "z": 0}}),
            ),
            (
                "create_beam",
                serde_json::json!({"start": {"x": 30000, "y": 0, "z": 3000}, "mid": {"x": 33000, "y": 1000, "z": 3000},
                    "end": {"x": 36000, "y": 0, "z": 3000}, "z_justification": "center"}),
            ),
            (
                "create_grid",
                serde_json::json!({"points": [{"x": 0, "y": -2000, "z": 0}, {"x": 0, "y": 9000, "z": 0}, {"x": 3000, "y": 12000, "z": 0}],
                    "extent": {"bottom": -500, "top": 9000}}),
            ),
            (
                "create_reference_plane",
                serde_json::json!({"points": [{"x": 0, "y": 0, "z": 0}, {"x": 4000, "y": 0, "z": 0}, {"x": 0, "y": 3000, "z": 3000}], "name": "Pitch"}),
            ),
        ] {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        }
        let text = document_to_json(s.doc()).unwrap();
        for tag in [
            "column_type",
            "column",
            "beam_type",
            "beam",
            "grid",
            "reference_plane",
        ] {
            assert!(text.contains(&format!("\"kind\": \"{tag}\"")), "{tag}");
        }
        let back = document_from_json(&text).unwrap();
        assert_eq!(back.len(), s.doc().len());
        for e in s.doc().elements() {
            let b = back.elements().find(|x| x.uid == e.uid).expect("kept");
            assert_eq!(b.body.kind(), e.body.kind());
            if let (Some(g0), Some(g1)) = (e.geometry(), b.geometry()) {
                assert!((g0.volume() - g1.volume()).abs() < 1e-6, "{}", e.label());
            }
        }
    }

    /// Format 9, wave 3: foundations of each kind and a mirrored column
    /// round-trip with their tags and flag; a format 8 file loads with
    /// neither.
    #[test]
    fn foundations_and_mirrored_columns_round_trip() {
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let doc = document_from_json(M4_HOUSE).unwrap();
        assert!(!doc
            .elements()
            .any(|e| matches!(e.body, ferro_core::model::ElementBody::Foundation(_))));
        let wall = doc
            .elements()
            .find(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .expect("a wall");
        let mut s = Session::new(doc, Box::new(SequentialIds::new(3_000)));
        let user = ExecContext::user();
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output
        };
        run(
            "create_foundation",
            serde_json::json!({"kind": "isolated", "location": {"x": 30000, "y": 0, "z": 0}}),
        );
        run(
            "create_foundation",
            serde_json::json!({"kind": "wall", "wall": wall}),
        );
        run(
            "create_foundation",
            serde_json::json!({"kind": "slab", "outline": [{"x": 40000, "y": 0, "z": 0}, {"x": 44000, "y": 0, "z": 0}, {"x": 44000, "y": 3000, "z": 0}]}),
        );
        let col = run(
            "create_column",
            serde_json::json!({"location": {"x": 50000, "y": 0, "z": 0}, "height": 3000}),
        )["element"]
            .clone();
        run(
            "mirror_elements",
            serde_json::json!({"elements": [col], "axis": {"start": {"x": 52000, "y": 0, "z": 0}, "end": {"x": 52000, "y": 1, "z": 0}}}),
        );
        let text = document_to_json(s.doc()).unwrap();
        for tag in ["foundation_type", "foundation"] {
            assert!(text.contains(&format!("\"kind\": \"{tag}\"")), "{tag}");
        }
        assert!(text.contains("\"mirrored\": true"));
        let back = document_from_json(&text).unwrap();
        assert_eq!(back.len(), s.doc().len());
        for e in s.doc().elements() {
            let b = back.elements().find(|x| x.uid == e.uid).expect("kept");
            assert_eq!(b.body, e.body, "{}", e.label());
        }
    }

    /// Format 9, MEP (ADR 0019): a pipe run with its fittings, a duct, a
    /// system and its type round-trip with their kind tags, connection rows
    /// keep their connector indices, and the saved model reopens byte-equal.
    #[test]
    fn mep_model_round_trips_byte_equal() {
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
        let mut s = Session::new(
            document_from_json(M4_HOUSE).unwrap(),
            Box::new(SequentialIds::new(3_000)),
        );
        let user = ExecContext::user();
        for (name, args) in [
            (
                "create_mep_system_type",
                serde_json::json!({"name": "Sanitary", "classification": "sanitary"}),
            ),
            (
                "create_pipe",
                serde_json::json!({"points": [{"x": 0, "y": 20000, "z": 2500}, {"x": 3000, "y": 20000, "z": 2500}, {"x": 3000, "y": 23000, "z": 2500}],
                    "size": {"diameter": 50}}),
            ),
            (
                "create_duct",
                serde_json::json!({"points": [{"x": 0, "y": 25000, "z": 2800}, {"x": 4000, "y": 25000, "z": 2800}]}),
            ),
        ] {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        }
        let text = document_to_json(s.doc()).unwrap();
        for tag in ["mep_curve", "mep_curve_type", "mep_system_type"] {
            assert!(text.contains(&format!("\"kind\": \"{tag}\"")), "{tag}");
        }
        assert!(
            text.contains("\"connectors\""),
            "connection rows keep indices"
        );
        let back = document_from_json(&text).unwrap();
        assert_eq!(document_to_json(&back).unwrap(), text, "byte-equal");
        let rows = back
            .relationships()
            .filter(|r| r.connectors.is_some())
            .count();
        assert_eq!(rows, 2);
        // A version 8 file still opens.
        let v8 = text.replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 8",
        );
        assert!(v8.contains("\"format_version\": 8"));
        assert!(document_from_json(&v8).is_ok());
    }

    /// Pins round-trip in JSON and `.fro`; a format 6 file (written before
    /// pins existed) loads with nothing pinned and auto-pin on.
    #[test]
    fn pinned_elements_round_trip_and_old_files_load_unpinned() {
        let doc = document_from_json(M4_HOUSE).unwrap();
        assert!(
            doc.elements().all(|e| !e.pinned),
            "format 1: nothing pinned"
        );
        assert!(!doc.project().settings.auto_pin_datums);
        use ferro_core::ops::commands::SetProjectName;
        use ferro_core::ops::pin_commands::SetPinned;
        use ferro_core::ops::{ExecContext, SequentialIds, Session};
        let lvl = doc
            .elements()
            .find(|e| e.as_level().is_some())
            .map(|e| e.id)
            .expect("a level");
        let mut s = Session::new(doc.clone(), Box::new(SequentialIds::new(1)));
        let user = ExecContext::user();
        s.execute(
            SetPinned {
                elements: vec![lvl],
                pinned: true,
            }
            .into(),
            &user,
        )
        .unwrap();
        s.execute(
            SetProjectName {
                name: None,
                auto_pin_datums: Some(true),
            }
            .into(),
            &user,
        )
        .unwrap();
        let pinned = s.doc().clone();
        let text = document_to_json(&pinned).unwrap();
        assert_eq!(
            text.matches("\"pinned\": true").count(),
            1,
            "only pinned ones carry it"
        );
        assert!(text.contains("\"auto_pin_datums\": true"));
        assert!(!text.contains("\"pinned\": false"));
        let same = |a: &ferro_core::Document, b: &ferro_core::Document| {
            a.project() == b.project() && a.elements().eq(b.elements())
        };
        assert!(same(&document_from_json(&text).unwrap(), &pinned));
        let dir = std::env::temp_dir().join(format!("ferro-pinned-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pinned.fro");
        save_fro(&path, &pinned, &[]).unwrap();
        let (loaded, _) = load_fro(&path).unwrap();
        assert!(same(&loaded, &pinned));
        assert!(loaded.get(lvl).unwrap().pinned);
        // The same document as a format 6 writer saved it: no pins.
        let v6 = document_to_json(&doc).unwrap().replace(
            &format!("\"format_version\": {}", super::FORMAT_VERSION),
            "\"format_version\": 6",
        );
        assert!(v6.contains("\"format_version\": 6"));
        let old = document_from_json(&v6).expect("format 6 opens");
        assert!(old.elements().all(|e| !e.pinned));
        assert!(!old.project().settings.auto_pin_datums);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod circulation_file_tests {
    use crate::{document_from_json, document_to_json, load_fro, save_fro};
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
    use serde_json::json;

    /// Stairs, railings, rooms and room separation lines (ADR 0015 §4 kind
    /// tags) round-trip in JSON and `.fro`; their derived geometry comes
    /// back equal.
    #[test]
    fn circulation_bodies_round_trip() {
        let doc =
            document_from_json(include_str!("../tests/fixtures/m4-house.v1.fro.json")).unwrap();
        let mut s = Session::new(doc, Box::new(SequentialIds::new(2_000)));
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"))
            .output["element"]
                .clone()
        };
        run(
            "create_stair_type",
            json!({"name": "S", "stringer_width": 50, "stringer_depth": 250}),
        );
        let st = run(
            "create_stair",
            json!({"runs": [{"start": {"x": 20000.0, "y": 0.0, "z": 0.0}, "end": {"x": 24480.0, "y": 0.0, "z": 0.0}}],
                   "height": 3000, "landings": []}),
        );
        run("create_railing_type", json!({"name": "R"}));
        run("create_railing", json!({"host": st, "side": "left"}));
        run(
            "create_room_separation_lines",
            json!({"points": [{"x": 30000.0, "y": 0.0, "z": 0.0}, {"x": 34000.0, "y": 0.0, "z": 0.0}, {"x": 34000.0, "y": 3000.0, "z": 0.0}], "closed": true}),
        );
        run(
            "create_room",
            json!({"point": {"x": 33000.0, "y": 1000.0, "z": 0.0}, "number": "1"}),
        );
        let doc = s.doc().clone();
        let text = document_to_json(&doc).unwrap();
        for kind in [
            "stair",
            "stair_type",
            "railing",
            "railing_type",
            "room",
            "room_separation_line",
        ] {
            assert!(text.contains(&format!("\"kind\": \"{kind}\"")), "{kind}");
        }
        let back = document_from_json(&text).unwrap();
        for e in doc.elements() {
            let b = back.get(e.id).expect("element kept");
            assert_eq!(b, e, "{} round trip", e.body.kind());
        }
        assert_eq!(back.len(), doc.len());
        let dir = std::env::temp_dir().join(format!("ferro-circulation-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("circulation.fro");
        save_fro(&path, &doc, &[]).unwrap();
        let (loaded, _) = load_fro(&path).unwrap();
        assert!(
            doc.elements().all(|e| loaded.get(e.id) == Some(e)),
            ".fro round trip"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

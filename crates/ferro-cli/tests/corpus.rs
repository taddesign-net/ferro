//! The model corpus (M5-17): every script in `tests/corpus/` is rebuilt,
//! checked (`ferro-cli check`) and compared with its blessed fingerprint
//! (`<name>.fingerprint.json`: face ids, counts, areas, volumes, bounding
//! boxes, relationships). A kernel change that renames faces, loses lineage
//! or changes a quantity fails here.
//!
//! After an intended change, re-bless and review the diff:
//! `FERRO_BLESS=1 cargo test -p ferro-cli --test corpus`.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_ferro-cli");

fn corpus() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus")
}

fn cli(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("FERRO_LINK", "off")
        .output()
        .expect("ferro-cli runs")
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn scripts() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(corpus())
        .expect("corpus dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension().is_some_and(|x| x == "json")
                && !p.to_string_lossy().ends_with(".fingerprint.json")
        })
        .collect();
    v.sort();
    v
}

/// Build `script` into a model in a temporary dir; returns the model path.
fn build(script: &Path, dir: &Path) -> PathBuf {
    let stem = script.file_stem().unwrap().to_string_lossy();
    let model = dir.join(format!("{stem}.fro"));
    let o = cli(&[
        "run",
        script.to_str().unwrap(),
        "--out",
        model.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{stem}: run failed\n{}", out(&o));
    let o = cli(&["check", model.to_str().unwrap()]);
    assert!(o.status.success(), "{stem}: check failed\n{}", out(&o));
    model
}

fn tmp(test: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ferro-corpus-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_corpus_model_matches_its_fingerprint() {
    let dir = tmp("all");
    let bless = std::env::var_os("FERRO_BLESS").is_some();
    let list = scripts();
    assert!(list.len() >= 7, "corpus has {} scripts", list.len());
    let mut failures = Vec::new();
    for script in list {
        let model = build(&script, &dir);
        let expected = script.with_extension("fingerprint.json");
        if bless || !expected.exists() {
            let o = cli(&["fingerprint", model.to_str().unwrap()]);
            assert!(o.status.success(), "{}", out(&o));
            std::fs::write(&expected, o.stdout).unwrap();
            if !bless {
                failures.push(format!(
                    "{}: no fingerprint yet, wrote one; review and commit it",
                    expected.display()
                ));
            }
            continue;
        }
        let o = cli(&[
            "fingerprint",
            model.to_str().unwrap(),
            "--expect",
            expected.to_str().unwrap(),
        ]);
        if !o.status.success() {
            failures.push(format!("{}:\n{}", script.display(), out(&o)));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        failures.is_empty(),
        "{}\n(after an intended change: FERRO_BLESS=1 cargo test -p ferro-cli --test corpus)",
        failures.join("\n")
    );
}

fn fingerprint(script: &str, dir: &Path) -> Value {
    let model = build(&corpus().join(script), dir);
    let o = cli(&["fingerprint", model.to_str().unwrap()]);
    serde_json::from_slice(&o.stdout).expect("json")
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

/// Hand-computed oracles, independent of the blessed files.
#[test]
fn oracle_quantities() {
    let dir = tmp("oracle");
    let f = fingerprint("push-pull.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    // 2 m cube minus a 1 × 1 × 0.5 m pocket.
    assert!(close(vol("1"), 7.5e9), "pocket {}", vol("1"));
    // 2 × 1 × 1 m box pulled up 1.5 m (rotation keeps volume).
    assert!(close(vol("2"), 5.0e9), "boss {}", vol("2"));
    // Copies keep the volume and the face ids of the original.
    for c in ["3", "4"] {
        assert!(close(vol(c), 7.5e9));
        assert_eq!(f["elements"][c]["faces"], f["elements"]["1"]["faces"]);
    }
    // The pocket floor is 1 m² facing up, 500 mm below the top.
    let faces = f["elements"]["1"]["faces"].as_array().unwrap();
    let up_1m2 = faces
        .iter()
        .filter(|x| {
            x["normal"] == serde_json::json!([0.0, 0.0, 1.0])
                && close(x["area"].as_f64().unwrap(), 1e6)
        })
        .count();
    assert_eq!(up_1m2, 1, "{faces:?}");
    // The top kept its id (5) through imprint and push: lineage.
    assert!(faces
        .iter()
        .any(|x| x["face"] == 5 && close(x["area"].as_f64().unwrap(), 3e6)));

    let f = fingerprint("relationships.json", &dir);
    // Deleting box 3 removed the aggregate and the connect rows; the join stays.
    assert_eq!(
        f["elements"]["1"]["relationships"],
        serde_json::json!([{"kind": "join", "elements": [1, 2]}])
    );
    assert!(f["elements"].get("3").is_none());

    let f = fingerprint("outer-shell.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    // A 3 m cube hollowed by a 2 m void: the outer shell is the full cube.
    assert!(close(vol("1"), 27.0e9), "hollow {}", vol("1"));
    // A 3 m cup closed by a 3 × 3 × 0.5 m lid: the enclosed cavity is dropped.
    assert!(close(vol("2"), 31.5e9), "cup {}", vol("2"));
    // Two 1 m cubes overlapping 0.5 × 0.5 × 1 m; the other is kept.
    assert!(close(vol("3"), 1.75e9), "pair {}", vol("3"));
    assert!(close(vol("4"), 1.0e9), "kept other {}", vol("4"));

    let f = fingerprint("split-forms.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    // Two 2 × 1 × 1 m boxes overlapping 0.5 m: 1.5 + 0.5 (new Form) + 1.5.
    for (id, v) in [("1", 1.5e9), ("2", 1.5e9), ("3", 0.5e9)] {
        assert!(close(vol(id), v), "pair {id} {}", vol(id));
    }
    // 2 × 2 × 1 m boxes overlapping 1 × 1 × 0.5 m.
    for (id, v) in [("4", 3.5e9), ("5", 3.5e9), ("6", 0.5e9)] {
        assert!(close(vol(id), v), "corner {id} {}", vol(id));
    }
    // A 1 m cube inside the end of a 3 m bar: the cube's side is empty and
    // it is deleted; the bar keeps 2 m, the new Form holds the cube.
    assert!(close(vol("7"), 2.0e9), "bar {}", vol("7"));
    assert!(close(vol("8"), 1.0e9), "cube {}", vol("8"));
    assert_eq!(f["elements"].as_object().map(|m| m.len()), Some(8));

    let f = fingerprint("intersect-faces.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    let faces = |id: &str| f["elements"][id]["faces"].as_array().map_or(0, Vec::len);
    // Imprints keep every volume. Two 1 m cubes overlapping at a corner:
    // the three faces of each inside the other split in two (6 + 3).
    for id in ["1", "2"] {
        assert!(close(vol(id), 1.0e9), "corner {id} {}", vol(id));
        assert_eq!(faces(id), 9, "corner {id}");
    }
    // 5 km out, a 1 × 1.4 × 2 m post through a 2 × 1 × 1 m bar: the bar's
    // top, bottom, front and back split in three (6 + 8); the post's two
    // pierced faces get the bar's section as a face of their own (6 + 2).
    assert!(close(vol("3"), 2.0e9), "bar {}", vol("3"));
    assert_eq!(faces("3"), 14, "bar");
    assert!(close(vol("4"), 2.8e9), "post {}", vol("4"));
    assert_eq!(faces("4"), 8, "post");

    let f = fingerprint("chamfer-edges.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    let faces = |id: &str| f["elements"][id]["faces"].as_array().map_or(0, Vec::len);
    // A 1 m cube less a 100 mm chamfer along one top edge (a 100 × 100 / 2
    // prism 1 m long), one face more.
    assert!(close(vol("1"), 1.0e9 - 5.0e6), "one edge {}", vol("1"));
    assert_eq!(faces("1"), 7, "one edge");
    // Two parallel top edges.
    assert!(close(vol("2"), 1.0e9 - 1.0e7), "two edges {}", vol("2"));
    assert_eq!(faces("2"), 8, "two edges");
    // Rotated 30° 5 km out, 50 mm.
    assert!(close(vol("3"), 1.0e9 - 1.25e6), "far {}", vol("3"));
    assert_eq!(faces("3"), 7, "far");

    let f = fingerprint("fillet-edges.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    let faces = |id: &str| f["elements"][id]["faces"].as_array().map_or(0, Vec::len);
    // A faceted round of radius r along an edge of length L removes at
    // least the exact round, r² (1 − π/4) L, and at most 1 % more (the
    // facet preset); its facets are new faces.
    let removed = |id: &str| 1.0e9 - vol(id);
    let round = |r: f64, edges: f64| r * r * (1.0 - std::f64::consts::FRAC_PI_4) * 1000.0 * edges;
    for (id, r, n) in [("1", 100.0, 1.0), ("2", 100.0, 2.0), ("3", 50.0, 1.0)] {
        let exact = round(r, n);
        assert!(
            removed(id) >= exact - 1.0 && removed(id) <= exact * 1.01,
            "fillet {id}: removed {} not within exact {exact} + 1 %",
            removed(id)
        );
    }
    assert!(
        faces("1") > 7 && faces("3") > 7,
        "{} {}",
        faces("1"),
        faces("3")
    );
    assert!(faces("2") > faces("1"));

    let f = fingerprint("thicken-faces.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    let faces = |id: &str| f["elements"][id]["faces"].as_array().map_or(0, Vec::len);
    // A 1 m cube with its top moved out 200 mm: 1 × 1 × 1.2 m, still six
    // faces (the sides extend, ids kept).
    assert!(close(vol("1"), 1.2e9), "top out {}", vol("1"));
    // Top and front moved in 100 mm together: 1 × 0.9 × 0.9 m.
    assert!(close(vol("2"), 0.81e9), "top and front in {}", vol("2"));
    // Rotated 30° 5 km out, top and +x side out 250 mm: 1.25 × 1 × 1.25 m.
    assert!(close(vol("3"), 1.5625e9), "far {}", vol("3"));
    for id in ["1", "2", "3"] {
        assert_eq!(faces(id), 6, "thicken {id}");
    }

    let f = fingerprint("follow-me.json", &dir);
    let vol = |id: &str| f["elements"][id]["volume"].as_f64().unwrap_or(f64::NAN);
    // The 1 m front face carried 2 m out and 2 m along, mitred: a square
    // profile centred on its path sweeps area × centre line, 1e6 × 4000,
    // united with the 1 m cube it starts on (ids 2 and 5 are the paths).
    assert!(close(vol("1"), 5.0e9), "L path {}", vol("1"));
    // Its own edge back along the cube: the sweep is the cube again.
    assert!(close(vol("3"), 1.0e9), "own edge {}", vol("3"));
    assert!(close(vol("4"), 5.0e9), "far {}", vol("4"));
    // The same L drawn from its far end is followed from the face.
    assert!(close(vol("6"), 5.0e9), "reversed curve {}", vol("6"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `worksets.json` by hand (ADR 0020): enable (Workset1 first, so default;
/// levels on Shared Levels and Grids), assign the walls to Façade, hide
/// Façade in one view, delete Temporary moving its floor to Workset1.
#[test]
fn oracle_worksets() {
    let dir = tmp("oracle-worksets");
    let f = fingerprint("worksets.json", &dir);
    let els = f["elements"].as_object().expect("elements");
    let is_type = |e: &Value| e["body"].as_str().is_some_and(|b| b.ends_with("_type"));
    let of = |cat: &str| -> Vec<(&String, &Value)> {
        els.iter().filter(|(_, e)| e["category"] == cat).collect()
    };
    let id_of = |name: &str| -> Value {
        let (k, _) = of("worksets")
            .into_iter()
            .find(|(_, e)| e["name"] == name)
            .unwrap_or_else(|| panic!("workset {name}"));
        serde_json::json!(k.parse::<u64>().expect("id"))
    };
    let names: Vec<&str> = of("worksets")
        .iter()
        .map(|(_, e)| e["name"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(names.len(), 3, "Temporary is deleted: {names:?}");
    let (ws1, shared, facade) = (
        id_of("Workset1"),
        id_of("Shared Levels and Grids"),
        id_of("Façade"),
    );
    let settings = |id: &Value| els[&id.to_string()]["workset_settings"].clone();
    assert_eq!(settings(&ws1)["is_default"], true);
    assert_eq!(settings(&shared)["visible_by_default"], false);
    assert_eq!(settings(&facade)["visible_by_default"], true);
    let placed = |cat: &str| -> Vec<Value> {
        of(cat)
            .into_iter()
            .filter(|(_, e)| !is_type(e))
            .map(|(_, e)| e["workset"].clone())
            .collect()
    };
    assert_eq!(placed("levels"), [shared.clone(), shared.clone()]);
    assert_eq!(placed("walls"), [facade.clone(), facade.clone()]);
    assert_eq!(placed("floors"), [ws1], "moved off the deleted workset");
    for (_, t) in els.iter().filter(|(_, e)| is_type(e)) {
        assert!(t.get("workset").is_none(), "types take a derived workset");
    }
    let views = of("views");
    assert_eq!(views.len(), 1);
    assert_eq!(
        views[0].1["workset_visibility"],
        serde_json::json!([{"workset": facade, "shown": false}]),
        "the deleted workset's entry is gone"
    );

    let f = fingerprint("work_plane.json", &dir);
    let named = |n: &str| {
        f["elements"]
            .as_object()
            .and_then(|m| m.values().find(|e| e["name"] == n))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let wp = |n: &str| named(n)["work_plane"].clone();
    let at = |v: &Value, i: usize| v[i].as_f64().unwrap_or(f64::NAN);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let id = |n: &str| {
        f["elements"]
            .as_object()
            .and_then(|m| m.iter().find(|(_, e)| e["name"] == n))
            .and_then(|(k, _)| k.parse::<u64>().ok())
    };
    // On L1 at 1200, then L1 raised to 3000 and the offset set to 600:
    // z = 3600, still hosted by the level.
    let l = wp("On level");
    assert_eq!(l["host"]["kind"], "level");
    assert!(near(at(&l["origin"], 2), 3600.0), "{l}");
    // 300 off a y-normal reference plane moved 500 north, which is then
    // deleted: free, kept at y = 800.
    let r = wp("On RP");
    assert_eq!(r["host"]["kind"], "free");
    assert!(
        near(at(&r["origin"], 1), 800.0) && near(at(&r["normal"], 1), 1.0),
        "{r}"
    );
    // On the top of a 1 m box raised 200, which is then deleted: free at
    // z = 1200.
    let t = wp("On box top");
    assert_eq!(t["host"]["kind"], "free");
    assert!(
        near(at(&t["origin"], 2), 1200.0) && near(at(&t["normal"], 2), 1.0),
        "{t}"
    );
    // Through (0,0,0), (1000,0,500), (0,1000,0): x along the first edge,
    // normal x × (0,1,0) = (-1, 0, 2) / √5.
    let p = wp("Free tilted");
    let s5 = 5f64.sqrt();
    assert!(
        near(at(&p["x_axis"], 0), 2.0 / s5) && near(at(&p["x_axis"], 2), 1.0 / s5),
        "{p}"
    );
    assert!(
        near(at(&p["normal"], 0), -1.0 / s5) && near(at(&p["normal"], 2), 2.0 / s5),
        "{p}"
    );
    // 100 off the +x side of a box that stays and moves 500 east: still
    // face-hosted (exact), x = 10000 + 100 + 500.
    let k = wp("On kept box side");
    assert_eq!(k["host"]["kind"], "face");
    assert_eq!(k["host"]["element"].as_u64(), id("Kept box"));
    assert_eq!(k["host"]["status"], "exact", "{k}");
    assert!(
        near(at(&k["origin"], 0), 10600.0) && near(at(&k["normal"], 0), 1.0),
        "{k}"
    );
    // L1, two views, five work planes and the kept box (RP and box gone).
    assert_eq!(f["elements"].as_object().map(|m| m.len()), Some(9));
    // Each view keeps its own work plane.
    assert_eq!(named("WP plan")["work_plane"].as_u64(), id("On level"));
    assert_eq!(named("WP free")["work_plane"].as_u64(), id("Free tilted"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Edge cleanup (ADR 0010, M7-24.12): a split box merged back to a box with
/// soft and hidden edges, and an open box given its face again.
#[test]
fn edge_cleanup_oracles() {
    let dir = tmp("oracle-edge-cleanup");
    let f = fingerprint("edge-cleanup.json", &dir);
    let el = |id: &str| f["elements"][id].clone();
    // A 2 × 1 × 1 m box, its top split by a line and a rectangle drawn on
    // its front, cleaned up: a box again, top (5) and front (29) kept.
    let s = el("1");
    assert_eq!(
        s["counts"],
        serde_json::json!({"faces": 6, "edges": 12, "vertices": 8})
    );
    assert!(
        close(s["volume"].as_f64().unwrap_or(f64::NAN), 2.0e9),
        "{s}"
    );
    for face in [5, 29] {
        assert!(
            s["faces"]
                .as_array()
                .is_some_and(|v| v.iter().any(|x| x["face"] == face
                    && close(x["area"].as_f64().unwrap_or(0.0), 2.0e6)
                    && x["vertices"] == 4)),
            "{face}: {s}"
        );
    }
    // Front verticals 49 / 50 softened, top edges 99 / 54 hidden; hiding
    // soft 50 makes it hard, softening hidden 54 shows it.
    assert_eq!(
        (s["soft_edges"].clone(), s["hidden_edges"].clone()),
        (2.into(), 2.into()),
        "{s}"
    );
    // The fingerprint keeps counts; the saved body names the edges.
    let saved = dir.join("edge-cleanup.fro.json");
    let o = cli(&[
        "run",
        corpus().join("edge-cleanup.json").to_str().unwrap(),
        "--out",
        saved.to_str().unwrap(),
    ]);
    assert!(o.status.success(), "{}", out(&o));
    let model: Value = serde_json::from_slice(&std::fs::read(&saved).unwrap()).unwrap();
    let body = model["elements"]
        .as_array()
        .and_then(|v| v.iter().find(|e| e["name"] == "Split box"))
        .map(|e| e["body"]["body"].clone())
        .unwrap_or(Value::Null);
    let ids = |key: &str| -> Vec<u64> {
        let mut v: Vec<u64> = body[key]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        v.sort_unstable();
        v
    };
    assert_eq!(ids("soft_edges"), [49, 54], "{body}");
    assert_eq!(ids("hidden_edges"), [50, 99], "{body}");
    // The same box without its bottom, given a face again: closed, 2 m³,
    // the new face 2 m² facing down.
    let o = el("2");
    assert_eq!(o["closed"], true);
    assert!(
        close(o["volume"].as_f64().unwrap_or(f64::NAN), 2.0e9),
        "{o}"
    );
    assert!(
        o["faces"]
            .as_array()
            .is_some_and(|v| v.iter().any(|x| x["face"] != 23
                && x["normal"] == serde_json::json!([0.0, 0.0, -1.0])
                && close(x["area"].as_f64().unwrap_or(0.0), 2.0e6))),
        "{o}"
    );
    assert_eq!(f["elements"].as_object().map(|m| m.len()), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Annotation (M7-7.13.11): what text notes, dimensions and tags show
/// after edits, a moved wall, deleted references and a deleted view.
#[test]
fn annotation_oracles() {
    let dir = tmp("annotation");
    let f = fingerprint("annotation.json", &dir);
    let els = f["elements"].as_object().expect("elements");
    // In id order (the map's keys sort as strings).
    let annotations = |cat: &str| -> Vec<&Value> {
        let mut v: Vec<(u64, &Value)> = els
            .iter()
            .filter(|(_, e)| e["category"] == cat && e.get("annotation").is_some())
            .filter_map(|(k, e)| Some((k.parse().ok()?, &e["annotation"])))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v.into_iter().map(|(_, a)| a).collect()
    };
    let id = |name: &str| {
        els.iter()
            .find(|(_, e)| e["name"] == name)
            .and_then(|(k, _)| k.parse::<u64>().ok())
            .unwrap_or_else(|| panic!("no element named {name}"))
    };
    let view = id("Annotation plan");

    let notes = annotations("text_notes");
    let shown: Vec<&str> = notes.iter().filter_map(|n| n["shown"].as_str()).collect();
    // The view note's type shows upper case (Vietnamese too); the edit added
    // a line; the 5 km note shows title case; the Scratch view's note went
    // with its view.
    assert_eq!(
        shown,
        [
            "LOBBY\nMAIN ENTRY\nLEVEL 0",
            "NORTH",
            "Site Corner 5 Km Out",
            "ĐƯỜNG VÀO"
        ]
    );
    assert_eq!(notes[0]["content"], "Lobby\nmain entry\nlevel 0");
    assert_eq!(notes[0]["scope"]["view"].as_u64(), Some(view));
    assert_eq!(notes[0]["leaders"], 1);
    assert_eq!(notes[1]["facing"]["kind"], "plane");
    assert!(els.values().all(|e| e["name"] != "Scratch plan"));

    let dims = annotations("dimensions");
    let values = |d: &Value| -> Vec<f64> {
        d["values"]
            .as_array()
            .map(|v| v.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default()
    };
    // North wall moved 500 north: the associative depth reads 4500.
    let depth = &els[&id("Room depth").to_string()]["annotation"];
    assert_eq!(depth["labels"], serde_json::json!(["Depth 4500 mm"]));
    assert_eq!(
        depth["references"][1]["element"].as_u64(),
        Some(id("North"))
    );
    // Chain 2500 + 3500 along x; 30° and 45°; 3-4-5 at 5 km out.
    assert!(dims.iter().any(|d| values(d) == [2500.0, 3500.0]));
    let angles: Vec<f64> = dims
        .iter()
        .filter(|d| d["kind"] == "angular")
        .flat_map(|d| values(d))
        .collect();
    assert_eq!(angles.len(), 2);
    assert!(close(angles[0], std::f64::consts::FRAC_PI_6), "{angles:?}");
    assert!(close(angles[1], std::f64::consts::FRAC_PI_4), "{angles:?}");
    assert!(dims
        .iter()
        .any(|d| d["labels"] == serde_json::json!(["5000 mm (5 km)"])));
    // The wall the 3000 dimension measured is gone: both ends stay as points.
    let lost = dims
        .iter()
        .find(|d| values(d) == [3000.0])
        .expect("3000 dimension");
    assert!(lost["references"]
        .as_array()
        .is_some_and(|r| r.iter().all(|x| x.get("point").is_some())));
    assert!(dims
        .iter()
        .any(|d| d["labels"] == serde_json::json!(["EQ"])));

    let tags = annotations("annotation_tags");
    let door = els
        .iter()
        .find(|(_, e)| e["category"] == "doors" && e["body"] == "family_instance")
        .and_then(|(k, _)| k.parse::<u64>().ok());
    // The second door and its Tag All tag were deleted; the first door keeps
    // its leader tag and the custom tag; the wall has no Type Mark ("?").
    let labels: Vec<&str> = tags.iter().filter_map(|t| t["label"].as_str()).collect();
    assert_eq!(labels, ["D01", "?", "#D01 (900 × 2100)"]);
    assert_eq!(tags[0]["tagged"].as_u64(), door);
    assert_eq!(tags[0]["leader"], true);
    assert_eq!(tags[1]["tagged"].as_u64(), Some(id("South")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// MEP (M7-14.18): fittings at every node, systems by their seeds, slope,
/// 30° / 45° turns and a run 5 km out.
#[test]
fn mep_oracles() {
    let dir = tmp("mep");
    let f = fingerprint("mep.json", &dir);
    let els = f["elements"].as_object().expect("elements");
    let get = |id: u64| &els[&id.to_string()];
    let named = |name: &str| -> Vec<u64> {
        let mut v: Vec<u64> = els
            .iter()
            .filter(|(_, e)| e["name"] == name)
            .filter_map(|(k, _)| k.parse().ok())
            .collect();
        v.sort_unstable();
        v
    };
    let one = |name: &str| named(name)[0];
    let part = |p: &str| -> Vec<u64> {
        let mut v: Vec<u64> = els
            .iter()
            .filter(|(_, e)| e["part_type"] == p)
            .filter_map(|(k, _)| k.parse().ok())
            .collect();
        v.sort_unstable();
        v
    };
    let neighbours = |id: u64| -> Vec<u64> {
        get(id)["relationships"]
            .as_array()
            .map(|r| {
                r.iter()
                    .filter(|x| x["connectors"].is_array())
                    .filter_map(|x| x["elements"].as_array())
                    .flatten()
                    .filter_map(Value::as_u64)
                    .filter(|e| *e != id)
                    .collect()
            })
            .unwrap_or_default()
    };
    let connector = |id: u64, i: usize, key: &str, k: usize| {
        get(id)["connectors"][i][key][k]
            .as_f64()
            .unwrap_or(f64::NAN)
    };

    // Elbows: 2 sanitary, 2 duct, 1 tray, 2 on the 30° / 45° run, 1 at 5 km.
    assert_eq!(part("elbow").len(), 8);
    // Tees where a branch ends on a body: pipe, duct and tray, three curves each.
    let tees = part("tee");
    assert_eq!(tees.len(), 3);
    for t in &tees {
        assert_eq!(neighbours(*t).len(), 3, "tee {t}");
    }
    // Transitions DN 50 → DN 32 and Ø200 → Ø315, in line.
    let sizes = |t: u64| -> Vec<f64> {
        let mut v: Vec<f64> = (0..2)
            .map(|i| {
                get(t)["connectors"][i]["shape"]["diameter"]
                    .as_f64()
                    .unwrap_or(0.0)
            })
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let transitions = part("transition");
    assert_eq!(transitions.len(), 2);
    assert_eq!(sizes(transitions[0]), [32.0, 50.0]);
    assert_eq!(sizes(transitions[1]), [200.0, 315.0]);
    // Caps on the DN 32 end and the tray end.
    assert_eq!(part("cap").len(), 2);

    // Systems: the seeds, every connected curve and fitting, nothing else.
    let members = |name: &str| -> Vec<u64> {
        get(one(name))["members"]
            .as_array()
            .map(|m| m.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default()
    };
    let san = members("SAN 1");
    for e in [
        one("Sink"),
        one("WC"),
        one("Branch"),
        one("Reduced"),
        transitions[0],
    ] {
        assert!(san.contains(&e), "{e} not in SAN 1 {san:?}");
    }
    assert!(named("Turns 30 and 45").iter().all(|e| !san.contains(e)));
    assert!(!san.contains(&one("Sloped")));
    let sa = members("Supply 1");
    for e in [
        one("Terminal 1"),
        one("Terminal 2"),
        one("Main upsized"),
        transitions[1],
    ] {
        assert!(sa.contains(&e), "{e} not in Supply 1 {sa:?}");
    }
    assert!(named("5 km duct").iter().all(|e| !sa.contains(e)));
    assert_eq!(san.len(), 13, "{san:?}");
    assert_eq!(sa.len(), 12, "{sa:?}");

    // Turns of 30° then 45° between the run's three curves.
    let turns = named("Turns 30 and 45");
    let along = |id: u64| -> [f64; 3] {
        let a = [0, 1, 2].map(|k| connector(id, 0, "origin", k));
        let b = [0, 1, 2].map(|k| connector(id, 1, "origin", k));
        [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
    };
    let angle = |u: [f64; 3], v: [f64; 3]| {
        let dot = u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
        let n = |w: [f64; 3]| (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
        (dot / (n(u) * n(v))).clamp(-1.0, 1.0).acos().to_degrees()
    };
    assert_eq!(turns.len(), 3);
    let (a1, a2) = (
        angle(along(turns[0]), along(turns[1])),
        angle(along(turns[1]), along(turns[2])),
    );
    // Ends are rounded to 0.001 mm in the fingerprint: about 1e-5° here.
    assert!(
        (a1 - 30.0).abs() < 1e-3 && (a2 - 45.0).abs() < 1e-3,
        "{a1} {a2}"
    );

    // DN 47 rounded up to DN 50; 1 % down over 4 m: the far end is 40 mm lower.
    let sloped = one("Sloped");
    assert_eq!(get(sloped)["size"]["diameter"], 50.0);
    let drop = connector(sloped, 0, "origin", 2) - connector(sloped, 1, "origin", 2);
    assert!(close(drop, 40.0), "drop {drop}");

    // 5 km out: the elbow's connectors sit at the corner.
    let far = named("5 km duct");
    assert_eq!(far.len(), 2);
    let elbow = neighbours(far[0])[0];
    assert_eq!(get(elbow)["part_type"], "elbow");
    // Both curves are trimmed back from the corner (5003000, 5000000) by
    // the same elbow length, one on each leg.
    let a = [0, 1, 2].map(|k| connector(far[0], 1, "origin", k));
    let b = [0, 1, 2].map(|k| connector(far[1], 0, "origin", k));
    assert!(
        close(a[1], 5_000_000.0) && close(b[0], 5_003_000.0),
        "{a:?} {b:?}"
    );
    let (ta, tb) = (5_003_000.0 - a[0], b[1] - 5_000_000.0);
    assert!(ta > 0.0 && close(ta, tb), "{ta} {tb}");

    // Cross-domain refusals (M7-14.30 / .31): a pipe stub ends on the open
    // end of the duct "Main upsized", a conduit stub on the open start of
    // the tray; connecting them, or starting a pipe on the duct end, is
    // refused with ferro.mep.cannot_connect and changes nothing (the run
    // fails otherwise): the stubs stay unconnected, the duct keeps only
    // its transition.
    let at = |id: u64, i: usize| [0, 1, 2].map(|k| connector(id, i, "origin", k));
    let same = |a: [f64; 3], b: [f64; 3]| (0..3).all(|k| close(a[k], b[k]));
    let (pipe, duct) = (one("Pipe stub at a duct end"), one("Main upsized"));
    assert!(
        same(at(pipe, 1), at(duct, 1)),
        "coincident pipe and duct ends"
    );
    assert!(neighbours(pipe).is_empty() && neighbours(duct).len() == 1);
    let conduit = one("Conduit stub at a tray end");
    let tray_start = [0.0, 20000.0, 3000.0];
    assert!(same(at(conduit, 1), tray_start));
    assert!(neighbours(conduit).is_empty());
    let tray = named("Tray")
        .into_iter()
        .find(|t| same(at(*t, 0), tray_start))
        .expect("the tray's open start");
    assert!(neighbours(tray).iter().all(|n| *n != conduit));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Projection as view state (M7-22.6, ADR 0028 §4): each view keeps the
/// projection it was given, a `set_view` toggles it both ways, plan views
/// are parallel.
#[test]
fn view_projection_oracles() {
    let dir = tmp("view-projection");
    let f = fingerprint("view-projection.json", &dir);
    let els = f["elements"].as_object().expect("elements");
    let projection = |name: &str| {
        els.values()
            .find(|e| e["name"] == name)
            .map(|e| e["projection"].clone())
            .unwrap_or_else(|| panic!("no view {name}"))
    };
    for (name, p) in [
        ("Ground plan", "parallel"),
        ("Orthographic 30", "parallel"),
        ("Front 0", "parallel"),
        ("5 km orthographic", "parallel"),
        // Toggled by set_view after creation, each way.
        ("Perspective 45", "parallel"),
        ("Back to perspective", "perspective"),
    ] {
        assert_eq!(projection(name), p, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Symbolic lines in a plan (M7-7.12.25, ADR 0013 amendment *symbolic
/// lines*): a Basic Door and a Casement Window in a box of walls, and the
/// same turned 45° and 5 km out, list their lines at the plan's detail
/// level: the door its swing leaf and arc in the plan frame at level
/// height, the window its dashed sash marks in its front frame.
#[test]
fn plan_symbolic_lines_oracles() {
    use ferro_core::model::family::{self, FamilyCache, SymbolicEdge, SymbolicPlane};
    use ferro_core::model::family_instance::instance_symbolic_lines_at;
    use ferro_core::model::Category;
    let dir = tmp("plan-symbolic");
    let model = build(&corpus().join("plan-symbolic.json"), &dir);
    let (doc, _) = ferro_io::load_fro(&model).expect("the saved plan");
    let plan = doc
        .elements()
        .find_map(|e| {
            e.as_view()
                .filter(|_| e.name.as_deref() == Some("Plan Ground"))
        })
        .expect("the plan view");
    let detail: family::DetailLevel =
        serde_json::from_value(serde_json::to_value(plan.detail_level).unwrap()).unwrap();
    let cache = FamilyCache::new();
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let mut seen = Vec::new();
    for e in doc.elements() {
        let Some(fi) = e.as_family_instance() else {
            continue;
        };
        let name = e.name.clone().unwrap_or_default();
        let (lines, issues) = instance_symbolic_lines_at(&doc, e, detail, None, &cache);
        let lines = lines.unwrap_or_else(|| panic!("{}: {issues:?}", name));
        let mut names: Vec<&str> = lines.iter().map(|l| l.name.as_str()).collect();
        names.sort_unstable();
        let points: Vec<_> = lines
            .iter()
            .flat_map(|l| &l.edges)
            .flat_map(|x| match x {
                SymbolicEdge::Line { start, end } => vec![*start, *end],
                SymbolicEdge::Arc {
                    start,
                    through,
                    end,
                } => vec![*start, *through, *end],
            })
            .collect();
        assert!(!points.is_empty(), "{}", name);
        let local: Vec<_> = points.iter().map(|p| fi.to_family_point(*p)).collect();
        match e.category {
            Category::Doors => {
                assert_eq!(names, ["swing_arc", "swing_leaf"], "{}", name);
                assert!(lines
                    .iter()
                    .all(|l| l.plane == SymbolicPlane::Plan && !l.dashed));
                // At the level (z = 0), within a door width of the door.
                assert!(
                    points.iter().all(|p| near(p.z, 0.0)),
                    "{}: {points:?}",
                    name
                );
                assert!(
                    local
                        .iter()
                        .all(|p| p.x.abs() <= 1000.0 && p.y.abs() <= 1000.0),
                    "{}: {local:?}",
                    name
                );
            }
            Category::Windows => {
                assert_eq!(names, ["sash_left", "sash_right"], "{}", name);
                assert!(lines
                    .iter()
                    .all(|l| l.plane == SymbolicPlane::Front && l.dashed));
                // One vertical plane through the window, turned with it.
                assert!(
                    local.iter().all(|p| near(p.y, local[0].y)),
                    "{}: {local:?}",
                    name
                );
                let b = e
                    .geometry()
                    .and_then(|g| g.bounding_box())
                    .expect("window body");
                assert!(
                    points.iter().all(|p| {
                        (b.min.x - 1e-3..=b.max.x + 1e-3).contains(&p.x)
                            && (b.min.y - 1e-3..=b.max.y + 1e-3).contains(&p.y)
                            && (b.min.z - 1e-3..=b.max.z + 1e-3).contains(&p.z)
                    }),
                    "{}: {points:?} outside {b:?}",
                    name
                );
            }
            _ => continue,
        }
        seen.push(name);
    }
    seen.sort();
    assert_eq!(seen, ["Door A", "Door B", "Window A", "Window B"]);
    let _ = std::fs::remove_dir_all(&dir);
}

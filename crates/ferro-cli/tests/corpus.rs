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

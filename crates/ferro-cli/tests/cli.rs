//! Runs the `ferro-cli` binary on the scripts in `tests/scripts/`.

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_ferro-cli");

fn script(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/scripts")
        .join(name)
}

/// A fresh temporary directory per test.
fn tmp(test: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ferro-cli-{}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn cli(args: &[&str]) -> Output {
    Command::new(BIN)
        .args(args)
        .env("FERRO_LINK", "off")
        .output()
        .unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap_or(-1)
}

fn lines(o: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

fn json(o: &Output) -> Value {
    serde_json::from_slice(&o.stdout).unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// Build the house into `dir/house.fro`.
fn house(dir: &Path) -> PathBuf {
    let fro = dir.join("house.fro");
    let o = cli(&["run", s(&script("house.json")), "--out", s(&fro)]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    fro
}

#[test]
fn house_script_writes_fro_and_ifc_and_passes_check() {
    let d = tmp("house");
    let fro = d.join("house.fro");
    let ifc = d.join("house.ifc");
    let o = cli(&[
        "run",
        s(&script("house.json")),
        "--out",
        s(&fro),
        "--ifc",
        s(&ifc),
        "--obj",
        s(&d.join("house.obj")),
        "--glb",
        s(&d.join("house.glb")),
    ]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let l = lines(&o);
    // 5 calls + 4 outputs + summary.
    assert_eq!(l.len(), 10);
    assert!(l[..9].iter().all(|x| x["ok"] == true));
    assert_eq!(l[0]["tool"], "create_level");
    assert_eq!(l[3]["step"], 3);
    assert_eq!(l[9]["summary"]["ok"], true);
    assert_eq!(l[9]["summary"]["elements"], 14);
    let ifc_text = std::fs::read_to_string(&ifc).unwrap();
    for class in [
        "IFCWALL",
        "IFCSLAB",
        "IFCDOOR",
        "IFCWINDOW",
        "IFCBUILDINGSTOREY",
    ] {
        assert!(ifc_text.contains(class), "IFC has no {class}");
    }

    let o = cli(&["check", s(&fro)]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let r = json(&o);
    assert_eq!(r["ok"], true);
    let names: Vec<_> = r["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["check"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "open",
            "regenerate",
            "bodies",
            "roundtrip_json",
            "roundtrip_fro",
            "deterministic_export"
        ]
    );
    assert_eq!(r["checks"][2]["validated"], 7);

    // The same check passes on the JSON interchange file.
    let j = d.join("house.fro.json");
    let o = cli(&["call", "list_elements", "--in", s(&fro), "--out", s(&j)]);
    assert_eq!(code(&o), 0);
    assert_eq!(code(&cli(&["check", s(&j)])), 0);
}

#[test]
fn failing_script_exits_nonzero_with_the_failure_code() {
    let o = cli(&["run", s(&script("failing.json"))]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    // Stops at the first failure: walls, window, summary.
    assert_eq!(l.len(), 3);
    assert_eq!(l[1]["ok"], false);
    assert_eq!(l[1]["failures"][0]["code"], "ferro.opening.outside_host");
    assert_eq!(l[2]["summary"]["failed"], 1);

    let o = cli(&["run", s(&script("failing.json")), "--keep-going"]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    assert_eq!(l.len(), 4);
    assert_eq!(l[2]["ok"], true, "keeps going after the failure");

    // Bad units are a tool error with a code too.
    let o = cli(&[
        "call",
        "create_box",
        r#"{"origin":[0,0,0],"width":"abc","depth":1,"height":1}"#,
    ]);
    assert_eq!(code(&o), 1);
    assert_eq!(lines(&o)[0]["failures"][0]["code"], "ferro.cli.tool_error");
}

#[test]
fn atomic_leaves_nothing_behind_on_failure() {
    let d = tmp("atomic");
    let fro = house(&d);
    let before = json(&cli(&["info", s(&fro)]));

    let after = d.join("after.fro");
    let o = cli(&[
        "run",
        s(&script("failing.json")),
        "--in",
        s(&fro),
        "--atomic",
        "--keep-going",
        "--out",
        s(&after),
    ]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    let summary = &l[l.len() - 1]["summary"];
    assert_eq!(summary["rolled_back"], true);
    assert_eq!(summary["elements"], 14);
    assert_eq!(json(&cli(&["info", s(&after)])), before);

    // Without --atomic the successful calls stay.
    let o = cli(&[
        "run",
        s(&script("failing.json")),
        "--in",
        s(&fro),
        "--keep-going",
    ]);
    let l = lines(&o);
    assert_eq!(l[l.len() - 1]["summary"]["elements"], 14 + 4 + 1);

    // A clean atomic run commits.
    let o = cli(&["run", s(&script("house.json")), "--atomic"]);
    assert_eq!(code(&o), 0);
    assert_eq!(lines(&o)[5]["summary"]["elements"], 14);
}

#[test]
fn refused_annotation_calls_report_their_code_and_atomic_rolls_back() {
    let d = tmp("annotation-refused");
    let fro = d.join("kept.fro");
    let o = cli(&[
        "run",
        s(&script("annotation-refused.json")),
        "--keep-going",
        "--out",
        s(&fro),
    ]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    let codes: Vec<&str> = l
        .iter()
        .filter(|x| x["ok"] == false && x.get("step").is_some())
        .map(|x| x["failures"][0]["code"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        codes,
        [
            "ferro.annotation.empty_text",
            "ferro.annotation.invalid_dimension",
            "ferro.annotation.invalid_dimension",
            "ferro.annotation.leader_too_short",
            "ferro.annotation.not_taggable",
            "ferro.model.out_of_extent",
        ]
    );
    // The note, the dimension and the tag with a leader 0.02 mm long stay
    // (0.005 mm is refused: the limit is 0.01 mm).
    let info = json(&cli(&["info", s(&fro)]));
    for c in ["text_notes", "dimensions", "annotation_tags"] {
        assert_eq!(info["categories"][c], 1, "{c}: {info}");
    }
    assert_eq!(json(&cli(&["check", s(&fro)]))["ok"], true);

    let o = cli(&[
        "run",
        s(&script("annotation-refused.json")),
        "--keep-going",
        "--atomic",
    ]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    let summary = &l[l.len() - 1]["summary"];
    assert_eq!(summary["rolled_back"], true);
    assert_eq!(summary["failed"], 6);
    assert_eq!(summary["elements"], 0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn refused_mep_calls_report_their_code_and_atomic_rolls_back() {
    let d = tmp("mep-refused");
    let fro = d.join("kept.fro");
    let o = cli(&[
        "run",
        s(&script("mep-refused.json")),
        "--keep-going",
        "--out",
        s(&fro),
    ]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    let codes: Vec<&str> = l
        .iter()
        .filter(|x| x["ok"] == false && x.get("step").is_some())
        .map(|x| x["failures"][0]["code"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(
        codes,
        [
            "ferro.mep.curve_too_short",
            "ferro.mep.size_out_of_range",
            "ferro.mep.domain_mismatch",
            "ferro.mep.domain_mismatch",
            "ferro.model.out_of_extent",
        ]
    );
    // The pipe 0.6 mm long stays (0.4 mm is refused: the limit is 0.5 mm).
    let info = json(&cli(&["info", s(&fro)]));
    assert_eq!(info["categories"]["pipe_curves"], 2, "{info}");
    assert_eq!(info["categories"]["duct_curves"], 1, "{info}");
    assert_eq!(json(&cli(&["check", s(&fro)]))["ok"], true);

    let o = cli(&[
        "run",
        s(&script("mep-refused.json")),
        "--keep-going",
        "--atomic",
    ]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    let summary = &l[l.len() - 1]["summary"];
    assert_eq!(summary["rolled_back"], true);
    assert_eq!(summary["failed"], 5);
    assert_eq!(summary["elements"], 0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn bad_input_gives_a_clean_error_never_a_panic() {
    let d = tmp("bad");
    let bad = d.join("bad.json");
    let cases: Vec<(Vec<String>, &str)> = {
        std::fs::write(&bad, "[{\"tool\": ").unwrap();
        let shape = d.join("shape.json");
        std::fs::write(&shape, r#"{"tool": "undo"}"#).unwrap();
        let notdoc = d.join("x.fro.json");
        std::fs::write(&notdoc, "not json").unwrap();
        let v = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        vec![
            (v(&["run", s(&bad)]), "ferro.cli.script"),
            (v(&["run", s(&shape)]), "ferro.cli.script"),
            (v(&["run", s(&d.join("missing.json"))]), "ferro.io.file"),
            (v(&["call", "list_elements", "{"]), "ferro.cli.script"),
            (v(&["call", "list_elements", "[]"]), "ferro.cli.script"),
            (v(&["info", s(&d.join("missing.fro"))]), "ferro.io.file"),
            (v(&["info", s(&notdoc)]), "ferro.io.json"),
            (
                v(&["run", s(&script("house.json")), "--in", s(&notdoc)]),
                "ferro.io.json",
            ),
            (v(&["frobnicate"]), "ferro.cli.usage"),
            (v(&[]), "ferro.cli.usage"),
            (v(&["run", s(&bad), "--wat"]), "ferro.cli.usage"),
            (v(&["run"]), "ferro.cli.usage"),
            (v(&["bench", s(&bad), "--repeat", "x"]), "ferro.cli.usage"),
            (v(&["info", "a.fro", "--out", "b.fro"]), "ferro.cli.usage"),
        ]
    };
    for (args, expected) in cases {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let o = cli(&args);
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(!err.contains("panicked"), "{args:?}: {err}");
        assert_eq!(
            code(&o),
            2,
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stdout)
        );
        let v = lines(&o);
        assert_eq!(v[0]["ok"], false);
        assert_eq!(v[0]["error"]["code"], expected, "{args:?}");
    }

    // check reports an unreadable file as a failed check (exit 1).
    let o = cli(&["check", s(&d.join("missing.fro"))]);
    assert_eq!(code(&o), 1);
    assert_eq!(
        json(&o)["checks"][0]["problems"][0]["code"],
        "ferro.io.file"
    );
}

#[test]
fn check_finds_a_broken_body() {
    let d = tmp("broken");
    let j = d.join("box.fro.json");
    let o = cli(&[
        "call",
        "create_box",
        r#"{"origin":[0,0,0],"width":"1m","depth":"1m","height":"1m"}"#,
        "--out",
        s(&j),
    ]);
    assert_eq!(code(&o), 0);
    assert_eq!(code(&cli(&["check", s(&j)])), 0);
    // Move one vertex down: its faces are no longer planar.
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(&j).unwrap()).unwrap();
    let vertices = doc["elements"][0]["body"]["body"]["vertices"]
        .as_object_mut()
        .unwrap();
    let first = vertices.keys().next().unwrap().clone();
    vertices[&first]["point"]["z"] = serde_json::json!(-500.0);
    std::fs::write(&j, doc.to_string()).unwrap();
    let o = cli(&["check", s(&j)]);
    assert_eq!(code(&o), 1);
    let r = json(&o);
    assert_eq!(r["checks"][2]["check"], "bodies");
    assert_eq!(
        r["checks"][2]["problems"][0]["code"],
        "ferro.topo.non_planar_face"
    );
    let info = json(&cli(&["info", s(&j)]));
    assert_eq!(info["problems"][0]["code"], "ferro.topo.non_planar_face");
}

#[test]
fn info_output_is_stable() {
    let d = tmp("info");
    let fro = house(&d);
    let o = cli(&["info", s(&fro)]);
    assert_eq!(code(&o), 0);
    let expected = std::fs::read_to_string(script("house.info.json"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim_end(),
        expected.trim_end()
    );
    // Byte-identical when run again on a model built again.
    let d2 = tmp("info2");
    let o2 = cli(&["info", s(&house(&d2))]);
    assert_eq!(o.stdout, o2.stdout);
}

#[test]
fn tools_lists_the_mcp_tools() {
    let o = cli(&["tools", "--names"]);
    assert_eq!(code(&o), 0);
    let text = String::from_utf8_lossy(&o.stdout);
    let names: Vec<&str> = text.lines().collect();
    for t in [
        "create_walls",
        "create_opening",
        "save_document",
        "export_ifc",
    ] {
        assert!(names.contains(&t), "{t}");
    }
    let full = json(&cli(&["tools"]));
    assert_eq!(full["tools"].as_array().unwrap().len(), names.len());
}

#[test]
fn script_from_stdin_and_bench() {
    let mut child = Command::new(BIN)
        .args(["run", "-"])
        .env("FERRO_LINK", "off")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"[{"tool":"create_level","args":{"name":"L","elevation":"3m"}}]"#)
        .unwrap();
    let o = child.wait_with_output().unwrap();
    assert_eq!(code(&o), 0);
    assert_eq!(lines(&o)[0]["ok"], true);

    let o = cli(&["bench", s(&script("house.json")), "--repeat", "3"]);
    assert_eq!(code(&o), 0);
    let r = json(&o);
    assert_eq!(r["repeat"], 3);
    let calls = r["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 5);
    assert!(calls.iter().all(|c| c["median_ms"].as_f64().unwrap() >= 0.0
        && c["max_ms"].as_f64().unwrap() >= c["median_ms"].as_f64().unwrap()));

    let o = cli(&["bench", s(&script("failing.json")), "--repeat", "2"]);
    assert_eq!(code(&o), 1);
}

#[test]
fn run_python_builds_headless_and_rolls_back_on_failure() {
    let has_python = Command::new("python3")
        .args([
            "-I",
            "-c",
            "import sys; sys.exit(sys.version_info < (3, 9))",
        ])
        .status()
        .is_ok_and(|s| s.success());
    if !has_python {
        eprintln!("skipped: no python3 (3.9+) on PATH");
        return;
    }
    let d = tmp("python");
    let fro = d.join("py.fro");
    let src = "walls = doc.create_walls([(0, 0), ('8m', 0), ('8m', '6m'), (0, '6m')], closed=True, height='3m')\nwalls[0].add_door(position='2m')\nresult = [w.id for w in walls]\n";
    let args = serde_json::json!({ "code": src }).to_string();
    let o = cli(&["call", "run_python", &args, "--out", s(&fro)]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    assert_eq!(
        lines(&o)[0]["result"]["result"].as_array().unwrap().len(),
        4
    );
    assert_eq!(code(&cli(&["check", s(&fro)])), 0);

    // A failing script leaves nothing behind; the next call still works.
    let steps = serde_json::json!([
        {"tool": "run_python", "args": {"code": "doc.create_walls([(0, 0), ('8m', 0)])\n1 / 0\n"}},
        {"tool": "list_elements", "args": {"category": "walls"}}
    ]);
    let file = d.join("steps.json");
    std::fs::write(&file, steps.to_string()).unwrap();
    let o = cli(&["run", s(&file), "--keep-going"]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    assert_eq!(l[0]["failures"][0]["code"], "ferro.python.failed");
    assert_eq!(l[1]["result"]["elements"], serde_json::json!([]));
}

/// `subtract_forms` through the headless CLI (M5-16.4): the kernel is
/// attached, the wall gets a through opening with an exact volume, its
/// faces keep their ids, and `check` passes on the saved file.
#[test]
fn subtract_script_cuts_an_opening_and_passes_check() {
    let d = tmp("subtract");
    let fro = d.join("subtract.fro");
    let o = cli(&["run", s(&script("subtract.json")), "--out", s(&fro)]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let l = lines(&o);
    let cut = &l[2];
    assert_eq!(cut["tool"], "subtract_forms");
    assert_eq!(cut["ok"], true, "{cut}");
    assert_eq!(cut["result"]["result"]["cutter_deleted"], true);
    assert_eq!(
        cut["result"]["result"]["lineage"]["kept"]
            .as_array()
            .unwrap()
            .len(),
        6
    );
    assert_eq!(
        cut["result"]["result"]["lineage"]["created"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert!(cut["result"]["result"]["lineage"]["deleted"]
        .as_array()
        .unwrap()
        .is_empty());

    let (doc, _) = ferro_io::load_fro(&fro).unwrap();
    assert_eq!(doc.len(), 1, "the cutter is gone");
    let wall = doc.elements().next().unwrap();
    let body = &wall.as_form().unwrap().body;
    let expected = 2000.0 * 200.0 * 1000.0 - 500.0 * 200.0 * 500.0;
    assert!((body.volume() - expected).abs() < 1e-3, "{}", body.volume());
    assert_eq!(body.face_count(), 10);

    let o = cli(&["check", s(&fro)]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    assert_eq!(json(&o)["ok"], true);
}

#[test]
fn expect_error_passes_only_a_refusal_with_that_code() {
    let d = tmp("expect-error");
    let run = |name: &str, steps: &str| {
        let p = d.join(name);
        std::fs::write(&p, steps).unwrap();
        cli(&["run", s(&p)])
    };
    let level = r#"{"id": "l1", "tool": "create_level", "args": {"name": "L1", "elevation": 0}}"#;
    let pipe = |len: f64, expect: &str| {
        format!(
            r#"{{"tool": "create_pipe", "args": {{"level": {{"$ref": "l1.result.element"}}, "points": [[0, 0, 0], [{len}, 0, 0]], "size": {{"diameter": 50}}}}, "expect_error": "{expect}"}}"#
        )
    };
    // Refused with that code, nothing changed: the run passes.
    let o = run(
        "refused.json",
        &format!("[{level}, {}]", pipe(0.4, "ferro.mep.curve_too_short")),
    );
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let l = lines(&o);
    assert_eq!(l[1]["ok"], false);
    assert_eq!(l[1]["as_expected"], true);
    assert_eq!(l[1]["expected_error"], "ferro.mep.curve_too_short");
    assert!(l[1].get("unexpected").is_none(), "{}", l[1]);
    let summary = &l[l.len() - 1]["summary"];
    assert_eq!(
        (summary["failed"].clone(), summary["elements"].clone()),
        (0.into(), 1.into())
    );
    // Refused with another code, or not refused at all: the run fails.
    for (name, len, expect) in [
        ("other-code.json", 0.4, "ferro.mep.size_out_of_range"),
        ("not-refused.json", 3000.0, "ferro.mep.curve_too_short"),
    ] {
        let o = run(name, &format!("[{level}, {}]", pipe(len, expect)));
        assert_eq!(code(&o), 1, "{name}");
        let l = lines(&o);
        assert_eq!(l[1]["as_expected"], false, "{name}");
        assert_eq!(l[l.len() - 1]["summary"]["failed"], 1, "{name}");
        let wrong = l[1]["unexpected"].to_string();
        assert!(
            wrong.contains(&format!("not refused with {expect}")),
            "{name}: {wrong}"
        );
    }
    // A call that went through also changed the document: both are named.
    let o = run(
        "changed.json",
        &format!("[{level}, {}]", pipe(3000.0, "ferro.mep.curve_too_short")),
    );
    let wrong = lines(&o)[1]["unexpected"].to_string();
    assert!(
        wrong.contains("undo depth: 1 → 2") && wrong.contains("/elements/"),
        "{wrong}"
    );
    // `bench` checks the same: the refusal passes, the call that went
    // through stops it with the same line.
    let o = cli(&["bench", s(&d.join("refused.json")), "--repeat", "2"]);
    assert_eq!(code(&o), 0, "{}", String::from_utf8_lossy(&o.stdout));
    let o = cli(&["bench", s(&d.join("not-refused.json")), "--repeat", "2"]);
    assert_eq!(code(&o), 1);
    let l = lines(&o);
    assert_eq!(l[0]["as_expected"], false, "{}", l[0]);
    assert!(
        l[0]["unexpected"].to_string().contains("undo depth"),
        "{}",
        l[0]
    );
    // Only a code string is accepted.
    let o = run(
        "bad.json",
        r#"[{"tool": "list_elements", "expect_error": 3}]"#,
    );
    assert_eq!(code(&o), 2);
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("ferro.cli.script")
            || String::from_utf8_lossy(&o.stdout).contains("ferro.cli.script")
    );
    let _ = std::fs::remove_dir_all(&d);
}

//! ferro-mcp: lets any MCP client (Claude Desktop, Claude Code, Cursor, ...)
//! model in Ferro. Transport: newline-delimited JSON-RPC 2.0 over stdio.
//!
//!   cargo run -p ferro-mcp
//!   cargo run -p ferro-mcp -- --tools-json   # print the tool list and exit
//!
//! Every kernel command is a tool (D-17). Logs go to stderr.
//!
//! Requests are read on their own thread, so `cancel_python` (and the MCP
//! `notifications/cancelled` of a waiting `run_python`) is acted on while
//! the main thread waits for a script.

use ferro_core::ops::Actor;
use ferro_mcp::python::{RunControl, CANCEL_TOOL, TOOL as RUN_TOOL};
use ferro_mcp::tools;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::sync::{mpsc, Arc, Mutex};
use tools::Server;

/// The `tools/call` result for a tool's answer.
fn tool_result(r: Result<Value, Value>) -> Value {
    let (body, is_error) = match r {
        Ok(v) => (v, false),
        Err(v) => (v, true),
    };
    json!({ "content": [{ "type": "text", "text": body.to_string() }], "isError": is_error })
}

/// The `tools/call` the main thread is answering now: its JSON-RPC id and
/// tool name.
type InFlight = Arc<Mutex<Option<(Value, String)>>>;

/// What the stdin thread does with one request.
#[derive(Debug, PartialEq)]
enum Route {
    /// Hand it to the main thread.
    Main,
    /// Answered here (`None`: a notification, no reply).
    Done(Option<Value>),
}

/// Requests that must not wait for the main thread: `cancel_python`, and
/// `notifications/cancelled` naming the `run_python` call in flight (an MCP
/// client cancelling it, e.g. its user pressed Esc). Both cancel through the
/// linked app or the headless run, as `actor`.
fn route(
    req: &Value,
    actor: &Actor,
    runs: &RunControl,
    use_link: bool,
    in_flight: &InFlight,
) -> Route {
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "tools/call" if params.get("name").and_then(Value::as_str) == Some(CANCEL_TOOL) => {
            let Some(id) = req.get("id").cloned() else {
                return Route::Done(None);
            };
            let r = tools::cancel_python(runs, use_link, actor);
            Route::Done(Some(
                json!({ "jsonrpc": "2.0", "id": id, "result": tool_result(r) }),
            ))
        }
        "notifications/cancelled" => {
            let running = in_flight.lock().ok().and_then(|f| f.clone());
            if let Some((id, tool)) = running {
                if tool == RUN_TOOL && params.get("requestId") == Some(&id) {
                    let _ = tools::cancel_python(runs, use_link, actor);
                }
            }
            Route::Done(None)
        }
        _ => Route::Main,
    }
}

const PROTOCOL_VERSION: &str = "2025-06-18";

fn handle(server: &mut Server, req: &Value) -> Option<Value> {
    let id = req.get("id").cloned()?; // notifications get no reply
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);

    let result = match method {
        "initialize" => {
            if let Some(name) = params["clientInfo"]["name"].as_str() {
                server.agent = ferro_core::ops::Actor::agent(
                    name,
                    params["clientInfo"]["version"]
                        .as_str()
                        .unwrap_or("unknown"),
                );
            }
            Ok(json!({
                "protocolVersion": params.get("protocolVersion").cloned().unwrap_or_else(|| json!(PROTOCOL_VERSION)),
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "ferro", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Ferro is an open-source, AI-native 3D design tool for architects. \
                    Units: millimetres unless a unit is given (\"3m\"); angles in degrees; Z is up. \
                    Typical flow: create_level -> create_walls (closed, clockwise) -> create_opening \
                    -> create_floor; or massing with create_box + push_pull_face. Inspect with \
                    list_elements / get_element. If link_status says linked, you are editing the \
                    model open in the Ferro app and the user reviews your changes. Every change is one undo step and \
                    is recorded with your client name. Save with save_document (.fro)."
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools::list() })),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            Ok(tool_result(server.call(name, &args)))
        }
        _ => Err(json!({ "code": -32601, "message": format!("method not found: {method}") })),
    };

    Some(match result {
        Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
        Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
    })
}

/// The tool list as pretty JSON, `{"tools": [...]}` exactly as MCP
/// `tools/list` returns it. Generators (the Python SDK, ADR 0005) read it.
/// Keys are sorted, so the output is deterministic.
fn tools_json() -> String {
    tools::tools_json()
}

fn main() {
    if std::env::args().skip(1).any(|a| a == "--tools-json") {
        println!("{}", tools_json());
        return;
    }
    let mut server = Server::new();
    eprintln!("ferro-mcp {} ready on stdio", env!("CARGO_PKG_VERSION"));
    let write = |r: &Value| {
        let mut out = io::stdout().lock();
        let _ = writeln!(out, "{r}");
        let _ = out.flush();
    };
    let in_flight: InFlight = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel::<Value>();
    {
        let (runs, use_link, in_flight) =
            (server.runs.clone(), server.use_link, Arc::clone(&in_flight));
        std::thread::spawn(move || {
            let mut actor = server_actor_default();
            for line in io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                let req = match serde_json::from_str::<Value>(&line) {
                    Ok(req) => req,
                    Err(e) => {
                        write(
                            &json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":format!("parse error: {e}")}}),
                        );
                        continue;
                    }
                };
                if req.get("method").and_then(Value::as_str) == Some("initialize") {
                    if let Some(name) = req["params"]["clientInfo"]["name"].as_str() {
                        let version = req["params"]["clientInfo"]["version"]
                            .as_str()
                            .unwrap_or("unknown");
                        actor = Actor::agent(name, version);
                    }
                }
                match route(&req, &actor, &runs, use_link, &in_flight) {
                    Route::Done(Some(r)) => write(&r),
                    Route::Done(None) => {}
                    Route::Main => {
                        if tx.send(req).is_err() {
                            break;
                        }
                    }
                }
            }
        });
    }
    for req in rx {
        let call = (req.get("method").and_then(Value::as_str) == Some("tools/call"))
            .then(|| req.get("id").cloned())
            .flatten()
            .map(|id| (id, req["params"]["name"].as_str().unwrap_or("").to_string()));
        if let Ok(mut f) = in_flight.lock() {
            *f = call;
        }
        let reply = handle(&mut server, &req);
        if let Ok(mut f) = in_flight.lock() {
            *f = None;
        }
        if let Some(r) = reply {
            write(&r);
        }
    }
}

/// The actor before `initialize` names the client (as `Server::new`).
fn server_actor_default() -> Actor {
    Actor::agent("mcp-client", "unknown")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        let mut s = Server::new();
        s.use_link = false;
        s
    }

    fn call(s: &mut Server, name: &str, args: Value) -> Value {
        let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":args}});
        let r = handle(s, &req).unwrap()["result"].clone();
        let text = r["content"][0]["text"].as_str().unwrap().to_string();
        json!({"is_error": r["isError"], "body": serde_json::from_str::<Value>(&text).unwrap()})
    }

    #[test]
    fn every_command_has_a_tool_with_the_same_name() {
        let names: Vec<String> = tools::list()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        for c in ferro_core::AnyCommand::NAMES {
            assert!(names.iter().any(|n| n == c), "missing tool for {c}");
        }
    }

    #[test]
    fn agent_lists_library_families_and_loads_one_by_id() {
        // A scratch library: never the machine's ~/.ferro/families.
        let bundled = tempfile::tempdir().unwrap();
        let user = tempfile::tempdir().unwrap();
        let mut s = server();
        s.library = vec![
            ferro_io::LibraryRoot {
                path: bundled.path().into(),
                source: ferro_io::LibrarySource::Bundled,
            },
            ferro_io::LibraryRoot {
                path: user.path().into(),
                source: ferro_io::LibrarySource::User,
            },
        ];
        let r = call(
            &mut s,
            "list_library_families",
            json!({"query": "basic door"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let fams = r["body"]["families"].as_array().unwrap().clone();
        let door = fams
            .iter()
            .find(|f| f["uid"] == "f5c239c6-02ae-861f-ba90-564075bb4bd4")
            .expect("the Basic Door is listed");
        assert_eq!(door["category"], "doors");
        assert_eq!(door["update_available"], false);
        let id = door["id"].as_str().unwrap().to_string();
        let r = call(&mut s, "load_family", json!({"library": &id}));
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(
            &mut s,
            "list_library_families",
            json!({"query": "basic door"}),
        );
        let door = r["body"]["families"]
            .as_array()
            .and_then(|a| a.iter().find(|f| f["id"] == id.as_str()))
            .expect("still listed");
        assert_eq!(door["project_version"], door["version"]);
        let r = call(&mut s, "list_library_families", json!({"category": 7}));
        assert_eq!(r["is_error"], true, "{r}");

        // A user family with the same uid overrides the bundled one and is
        // what load_family {library} reads.
        let mut mine: Value =
            serde_json::from_str(ferro_core::model::family::BASIC_DOOR_FFA).unwrap();
        mine["family"]["name"] = json!("My Door");
        mine["family"]["version"] = json!(
            mine["family"]["version"]
                .as_u64()
                .expect("bundled door version")
                + 1
        );
        std::fs::write(user.path().join("my_door.ffa"), mine.to_string()).unwrap();
        let r = call(&mut s, "list_library_families", json!({"query": "door"}));
        let fams = r["body"]["families"].as_array().unwrap();
        let door = fams
            .iter()
            .find(|f| f["id"] == "my_door")
            .expect("the user door is listed");
        assert_eq!(
            (&door["source"], &door["update_available"]),
            (&json!("user"), &json!(true))
        );
        assert!(
            !fams.iter().any(|f| f["id"] == id.as_str()),
            "the user door overrides the bundled one"
        );
        assert!(user.path().join(ferro_io::LIBRARY_CACHE).is_file());
        assert!(!bundled.path().join(ferro_io::LIBRARY_CACHE).exists());
    }

    #[test]
    fn agent_sets_material_data_and_reads_type_u_value() {
        let mut s = server();
        let r = call(
            &mut s,
            "create_material",
            json!({"name":"Brick","color":"#b5533c","thermal":{"conductivity_w_mk":0.77},"physical":{"density_kg_m3":1800}}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let brick = r["body"]["result"]["element"].as_u64().unwrap();
        let r = call(
            &mut s,
            "create_material",
            json!({"name":"Wool","color":"#eeee88"}),
        );
        let wool = r["body"]["result"]["element"].as_u64().unwrap();
        let r = call(
            &mut s,
            "create_wall_type",
            json!({"name":"Brick + wool","layers":[
                {"function":"structure","thickness":"200mm","material":brick},
                {"function":"insulation","thickness":"10cm","material":wool}]}),
        );
        let wt = r["body"]["result"]["element"].as_u64().unwrap();

        // Wool lacks data: U-value is null and the layer is named.
        let d = call(&mut s, "get_element", json!({"element": wt}))["body"].clone();
        let q = &d["quantities"];
        assert!(q["u_value_w_m2k"].is_null(), "{d}");
        assert!(q["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["layer"] == 1 && g["reason"] == "no_conductivity"));

        let r = call(
            &mut s,
            "set_material",
            json!({"material": wool, "thermal": {"conductivity_w_mk": 0.035, "density_kg_m3": 30}}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let d = call(&mut s, "get_element", json!({"element": wt}))["body"].clone();
        // R = 0.13 + 0.2/0.77 + 0.1/0.035 + 0.04 = 3.2869 → U = 0.3042
        let u = d["quantities"]["u_value_w_m2k"].as_f64().unwrap();
        assert!((u - 0.3042).abs() < 1e-4, "{d}");
        let m = d["quantities"]["mass_kg_m2"].as_f64().unwrap();
        assert!((m - 363.0).abs() < 1e-6, "{d}");

        // Material detail shows its assets.
        let d = call(&mut s, "get_element", json!({"element": wool}))["body"].clone();
        assert!((d["thermal"]["conductivity_w_mk"].as_f64().unwrap() - 0.035).abs() < 1e-12);

        // A typo is an error, not silently ignored.
        let r = call(
            &mut s,
            "set_material",
            json!({"material": wool, "thermal": {"lambda": 0.04}}),
        );
        assert_eq!(r["is_error"], true, "{r}");

        // Edit the type in place (ADR 0018): same id, units at the edge.
        let r = call(
            &mut s,
            "set_wall_type",
            json!({"wall_type": wt, "name": "Brick + thick wool", "layers":[
                {"function":"structure","thickness":"20cm","material":brick},
                {"function":"insulation","thickness":"0.15m","material":wool}]}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        assert_eq!(r["body"]["result"]["element"].as_u64(), Some(wt));
        let d = call(&mut s, "get_element", json!({"element": wt}))["body"].clone();
        let m = d["quantities"]["mass_kg_m2"].as_f64().unwrap();
        assert!((m - 364.5).abs() < 1e-6, "{d}");
        let r = call(
            &mut s,
            "set_wall_type",
            json!({"wall_type": wt, "layers": []}),
        );
        assert_eq!(r["is_error"], true, "{r}");
    }

    #[test]
    fn agent_models_a_house_with_units_and_undo() {
        let mut s = server();
        let r = call(
            &mut s,
            "create_level",
            json!({"name":"L2","elevation":"3.3m"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(
            &mut s,
            "create_box",
            json!({"origin":[0,0,0],"width":"4m","depth":"16m","height":"3300mm","level":1,"name":"Tầng 2"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let id = r["body"]["result"]["element"].as_u64().unwrap();
        let d = call(&mut s, "get_element", json!({"element": id}));
        let faces = d["body"]["faces"].as_array().unwrap();
        assert_eq!(faces.len(), 6);
        let top = faces.iter().find(|f| f["normal"][2] == 1.0).unwrap()["face"]
            .as_u64()
            .unwrap();
        let r = call(
            &mut s,
            "push_pull_face",
            json!({"element": id, "face": top, "distance": "50cm"}),
        );
        assert_eq!(r["body"]["result"]["mode"], "stretch", "{r}");
        let l = call(&mut s, "list_elements", json!({"category":"forms"}));
        assert_eq!(l["body"]["elements"][0]["volume_m3"], 4.0 * 16.0 * 3.8);
        call(&mut s, "undo", json!({}));
        let l = call(&mut s, "list_elements", json!({"category":"forms"}));
        assert_eq!(l["body"]["elements"][0]["volume_m3"], 4.0 * 16.0 * 3.3);
        let r = call(
            &mut s,
            "rotate_elements",
            json!({"elements":[id],"center":[0,0,0],"angle":90}),
        );
        assert_eq!(r["is_error"], false);
        let j = call(&mut s, "get_journal", json!({}));
        assert_eq!(j["body"][0]["actor"]["kind"], "agent");
    }

    #[test]
    fn agent_builds_walls_doors_and_a_floor_in_metres() {
        let mut s = server();
        let r = call(
            &mut s,
            "create_walls",
            json!({"points": [[0,0,0],["8m",0,0],["8m","6m",0],[0,"6m",0]], "closed": true, "height": "3m"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let walls = r["body"]["result"]["elements"].as_array().unwrap().clone();
        let r = call(
            &mut s,
            "create_opening",
            json!({"wall": walls[0], "kind": "door", "position": "2m"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(
            &mut s,
            "create_floor",
            json!({"points": [[0,0],["8m",0],["8m","6m"],[0,"6m"]]}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(
            &mut s,
            "create_wall_type",
            json!({"name": "Brick", "layers": [{"function": "structure", "thickness": "22cm"}]}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let l = call(&mut s, "list_elements", json!({"category": "walls"}));
        let first = l["body"]["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["id"] == walls[0])
            .unwrap()
            .clone();
        assert_eq!(first["length_m"], 8.0);
        assert_eq!(first["height_m"], 3.0);
        let d = call(&mut s, "get_element", json!({"element": walls[0]}));
        assert!(d["body"]["faces"].as_array().unwrap().len() > 6);
        let r = call(
            &mut s,
            "create_opening",
            json!({"wall": walls[0], "kind": "window", "position": "7.9m"}),
        );
        assert_eq!(r["is_error"], true);
        assert_eq!(
            r["body"]["failures"][0]["code"],
            "ferro.opening.outside_host"
        );
        let st = call(&mut s, "link_status", json!({}));
        assert_eq!(st["body"]["linked"], false);
    }

    #[test]
    fn failures_are_reported_and_change_nothing() {
        let mut s = server();
        let r = call(
            &mut s,
            "create_box",
            json!({"origin":[0,0,0],"width":"abc","depth":1,"height":1}),
        );
        assert_eq!(r["is_error"], true);
        let r = call(
            &mut s,
            "push_pull_face",
            json!({"element": 99, "face": 1, "distance": 100}),
        );
        assert_eq!(r["body"]["failures"][0]["code"], "ferro.model.not_found");
        assert_eq!(s.session.doc().len(), 0);
    }

    #[test]
    fn save_and_open_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ferro-mcp-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.fro");
        let mut s = server();
        call(
            &mut s,
            "create_box",
            json!({"origin":[0,0,0],"width":1000,"depth":1000,"height":1000}),
        );
        let r = call(&mut s, "save_document", json!({"path": path}));
        assert_eq!(r["is_error"], false, "{r}");
        let mut s2 = server();
        let r = call(&mut s2, "open_document", json!({"path": path}));
        assert_eq!(r["body"]["elements"].as_array().unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn tools_json_matches_tools_list() {
        let printed: Value = serde_json::from_str(&tools_json()).unwrap();
        let mut s = server();
        let listed = handle(
            &mut s,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        )
        .unwrap()["result"]
            .clone();
        assert_eq!(printed, listed);
        assert_eq!(tools_json(), tools_json(), "deterministic");
        assert!(printed["tools"].as_array().unwrap().len() > 40);
    }

    #[test]
    fn python_sdk_snapshot_is_current() {
        // python/ferro/tools.json feeds scripts/gen_python.py (ADR 0005).
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../python/ferro/tools.json");
        // Git may check the file out with CRLF line ends (Windows).
        let snapshot = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert_eq!(
            snapshot.trim_end(),
            tools_json(),
            "python/ferro/tools.json is stale: run `python3 scripts/gen_python.py --refresh`"
        );
    }

    #[test]
    fn cancel_requests_do_not_wait_for_the_main_thread() {
        let runs = RunControl::new();
        let actor = Actor::agent("a", "1");
        let flight: InFlight = Arc::new(Mutex::new(None));
        let cancel = json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"cancel_python","arguments":{}}});
        let Route::Done(Some(r)) = route(&cancel, &actor, &runs, false, &flight) else {
            panic!("cancel_python is answered on the stdin thread");
        };
        assert_eq!(r["id"], 7);
        let body: Value =
            serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(body["cancelled"], false, "no script is running");
        let other = json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"create_box","arguments":{}}});
        assert_eq!(route(&other, &actor, &runs, false, &flight), Route::Main);
        *flight.lock().unwrap() = Some((json!(8), RUN_TOOL.to_string()));
        let note =
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":8}});
        assert_eq!(
            route(&note, &actor, &runs, false, &flight),
            Route::Done(None)
        );
        assert!(tools::list().iter().any(|t| t["name"] == CANCEL_TOOL));
    }

    /// A local copy opened, edited and saved through the server keeps its
    /// central (ADR 0020): the ownership check is attached on open, a save
    /// writes in place, a save elsewhere is refused.
    #[test]
    fn a_local_copy_opens_with_its_ownership_and_saves_in_place() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let central = dir.join("P.ferro-central");
        let mut an = server();
        let w = call(
            &mut an,
            "create_wall",
            json!({"start": [0, 0, 0], "end": [4000, 0, 0]}),
        );
        let wall = w["body"]["result"]["element"].clone();
        let r = call(
            &mut an,
            "create_central",
            json!({"central": central, "path": dir.join("an.fro"), "user": "An"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(&mut an, "set_name", json!({"element": wall, "name": "N"}));
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(&mut an, "save_document", json!({}));
        assert_eq!(r["is_error"], false, "{r}");
        let r = call(
            &mut an,
            "save_document",
            json!({"path": dir.join("other.fro")}),
        );
        assert_eq!(r["is_error"], true, "{r}");
        assert!(!dir.join("other.fro").exists());

        let mut binh = server();
        let r = call(
            &mut binh,
            "create_local",
            json!({"central": central, "path": dir.join("binh.fro"), "user": "Binh"}),
        );
        assert_eq!(r["is_error"], false, "{r}");
        call(&mut binh, "new_document", json!({}));
        let r = call(
            &mut binh,
            "open_document",
            json!({"path": dir.join("binh.fro")}),
        );
        assert_eq!(r["body"]["worksharing"]["user"], "Binh", "{r}");
        let r = call(&mut binh, "set_name", json!({"element": wall, "name": "B"}));
        assert_eq!(r["is_error"], true, "{r}");
        assert_eq!(
            r["body"]["failures"][0]["code"],
            "ferro.worksharing.owned_by_other"
        );
        let mut again = server();
        let r = call(
            &mut again,
            "open_document",
            json!({"path": dir.join("an.fro")}),
        );
        assert_eq!(
            r["body"]["worksharing"]["user"], "An",
            "saved in place keeps the table: {r}"
        );
        let r = call(
            &mut again,
            "get_element_ownership",
            json!({"element": wall}),
        );
        assert_eq!(r["body"]["mine"], true, "{r}");
    }

    #[test]
    fn export_ifc_writes_view_annotation_only_when_asked() {
        let mut s = server();
        let id = |v: &Value| v["body"]["result"]["element"].clone();
        let level = id(&call(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ));
        let made = call(
            &mut s,
            "create_view",
            json!({"name": "Plan", "view_type": "plan_view", "level": level}),
        );
        assert_eq!(made["is_error"], false, "{made}");
        let view = id(&made);
        let p = |x: f64, y: f64| json!({"x": x, "y": y, "z": 0.0});
        let made = call(
            &mut s,
            "create_text_note",
            json!({"content": "Plan note", "scope": {"view": view}, "origin": p(0.0, 0.0)}),
        );
        assert_eq!(made["is_error"], false, "{made}");
        call(
            &mut s,
            "create_text_note",
            json!({"content": "Model note", "scope": "model", "origin": p(0.0, 2000.0),
                   "facing": {"kind": "plane", "x_dir": p(1.0, 0.0), "up": p(0.0, 1.0)}}),
        );
        let dir = std::env::temp_dir().join(format!("ferro-mcp-ifc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let count = |s: &mut Server, file: &str, args: Value| {
            let path = dir.join(file);
            let mut a = args;
            a["path"] = json!(path);
            let r = call(s, "export_ifc", a);
            assert_eq!(r["is_error"], false, "{r}");
            let ifc = std::fs::read_to_string(&path).unwrap();
            ifc.matches("=IFCANNOTATION(").count()
        };
        assert_eq!(count(&mut s, "default.ifc", json!({})), 1);
        assert_eq!(
            count(&mut s, "off.ifc", json!({"view_annotation": false})),
            1
        );
        assert_eq!(count(&mut s, "on.ifc", json!({"view_annotation": true})), 2);
        let bad = dir.join("bad.ifc");
        let r = call(
            &mut s,
            "export_ifc",
            json!({"path": bad, "view_annotation": "yes"}),
        );
        assert_eq!(r["is_error"], true);
        assert!(!bad.exists());
        let _ = std::fs::remove_dir_all(&dir);
        let schema = tools::list()
            .into_iter()
            .find(|t| t["name"] == "export_ifc")
            .unwrap();
        let prop = &schema["inputSchema"]["properties"]["view_annotation"];
        assert_eq!(prop["type"], "boolean");
        assert_eq!(prop["default"], false);
        assert_eq!(schema["inputSchema"]["required"], json!(["path"]));
    }

    /// A cut Form: `faces` is the body as cut, `edges` the drawn body's,
    /// with face ids of the drawn body (M7-24.12.18).
    #[test]
    fn get_element_of_a_cut_form_lists_the_drawn_edges() {
        let mut s = server();
        let make = |s: &mut Server, origin: Value, size: &str| {
            let r = call(
                s,
                "create_box",
                json!({"origin": origin, "width": size, "depth": size, "height": size}),
            );
            assert_eq!(r["is_error"], json!(false), "{r}");
            r["body"]["result"]["element"].clone()
        };
        let target = make(&mut s, json!([0, 0, 0]), "2m");
        let cutter = make(&mut s, json!(["1m", "1m", "1m"]), "2m");
        let before = call(&mut s, "get_element", json!({"element": target}))["body"].clone();
        let r = call(
            &mut s,
            "create_relationship",
            json!({"kind": "cut", "elements": [cutter, target]}),
        );
        assert_eq!(r["is_error"], json!(false), "{r}");
        let d = call(&mut s, "get_element", json!({"element": target}))["body"].clone();
        let ids = |v: &Value, key: &str| -> Vec<Value> {
            v[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r[key.trim_end_matches('s')].clone())
                .collect()
        };
        let drawn_faces = ids(&before, "faces");
        let cut_faces = ids(&d, "faces");
        assert_eq!(drawn_faces.len(), 6, "{before}");
        assert!(cut_faces.len() > 6, "the corner is cut away: {d}");
        assert_eq!(d["edges"], before["edges"], "edges stay the drawn body's");
        let edges = d["edges"].as_array().unwrap();
        assert_eq!(edges.len(), 12, "{d}");
        for e in edges {
            for f in e["faces"].as_array().unwrap() {
                assert!(drawn_faces.contains(f), "{e}");
            }
        }
        assert!(
            cut_faces.iter().any(|f| edges
                .iter()
                .all(|e| !e["faces"].as_array().unwrap().contains(f))),
            "a cut face no edge names: {d}"
        );
    }

    #[test]
    fn notifications_get_no_reply() {
        let mut s = server();
        assert!(handle(
            &mut s,
            &json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .is_none());
    }
}

//! MCP tool host. Tool schemas, unit conversion and command dispatch live in
//! `ferro-tools` (shared with the app's Ferro Link server). When the Ferro app
//! is open, calls are forwarded to it over Ferro Link so the agent edits the
//! model the user is looking at (D-65); otherwise ferro-mcp keeps its own
//! headless session with file tools.

use ferro_core::ops::{Actor, ExecContext};
use ferro_core::{Document, Session};
use ferro_kernel::SolidcoreKernel;
use ferro_tools::link::{self, AgentInfo, LinkRequest};
use ferro_tools::worksharing::{self, Worksharing};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// All tools offered over MCP.
pub fn list() -> Vec<Value> {
    let mut v = ferro_tools::list();
    v.extend(ferro_tools::file_tools());
    v.extend(worksharing::tools());
    v.push(crate::python::tool());
    v.push(crate::python::cancel_tool());
    v.push(json!({"name": "link_status", "description": "Whether the Ferro app is open and linked. When linked, every tool acts on the model open in the app; changes appear there as a proposal the user accepts or rejects.", "inputSchema": {"type": "object", "properties": {}, "required": []}}));
    v
}

/// The tool list as pretty JSON, `{"tools": [...]}` exactly as MCP
/// `tools/list` returns it. Keys are sorted, so the output is deterministic.
pub fn tools_json() -> String {
    let v = json!({ "tools": list() });
    serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string())
}

/// Server state: one session (the open project) plus its file path.
pub struct Server {
    /// The open project, its undo history and journal.
    pub session: Session,
    /// File the project was opened from or last saved to.
    pub path: Option<PathBuf>,
    /// The open project's local copy when it is workshared (ADR 0020); its
    /// ownership check is attached to `session`.
    pub worksharing: Option<Worksharing>,
    /// Actor recorded in the journal for every call.
    pub agent: Actor,
    /// Forward to a running app when one is linked (off in tests or with
    /// `FERRO_LINK=off`).
    pub use_link: bool,
    /// Interpreter and SDK for `run_python`.
    pub python: crate::python::PythonConfig,
    /// The headless run, for `cancel_python` from another thread (clone it
    /// before a call that runs a script).
    pub runs: crate::python::RunControl,
    /// Family library folders for `list_library_families` and
    /// `load_family {library}` (default `ferro_io::library_sources()`).
    pub library: Vec<ferro_io::LibraryRoot>,
}

impl Server {
    /// A server with an empty "Untitled" project. Forwards to a linked app
    /// unless `FERRO_LINK=off`.
    pub fn new() -> Server {
        Server {
            session: Session::new(Document::new("Untitled"), Box::new(ferro_io::SystemIds))
                .with_kernel(Arc::new(SolidcoreKernel::new())),
            path: None,
            worksharing: None,
            agent: Actor::agent("mcp-client", "unknown"),
            use_link: std::env::var("FERRO_LINK")
                .map(|v| v != "off")
                .unwrap_or(true),
            python: crate::python::PythonConfig::from_env(),
            runs: crate::python::RunControl::new(),
            library: ferro_io::library_sources(),
        }
    }

    /// A headless server that never forwards to the app (scripts, CI).
    pub fn headless(agent: Actor) -> Server {
        Server {
            agent,
            use_link: false,
            ..Server::new()
        }
    }

    /// The [`Server::library`] folders in `load_family` lookup order: user first.
    fn library_roots(&self) -> Vec<PathBuf> {
        let mut roots = self.library.clone();
        roots.sort_by_key(|r| r.source != ferro_io::LibrarySource::User);
        roots.into_iter().map(|r| r.path).collect()
    }

    /// Execution context for the next call: this server's actor, now.
    pub fn ctx(&self) -> ExecContext {
        ExecContext {
            actor: self.agent.clone(),
            prompt: None,
            timestamp_ms: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
        }
    }

    /// Forward to the linked app. `None` when no app is reachable.
    fn forward(&self, name: &str, args: &Value) -> Option<Result<Value, Value>> {
        if !self.use_link {
            return None;
        }
        forward_as(&self.agent, name, args)
    }

    /// Run a tool. Ok = JSON result, Err = (message, failures JSON).
    pub fn call(&mut self, name: &str, args: &Value) -> Result<Value, Value> {
        let err = |m: String| Err(json!({"error": m}));
        if name == "link_status" {
            let linked = self.use_link
                && link::read_info().is_some_and(|i| {
                    std::net::TcpStream::connect_timeout(
                        &std::net::SocketAddr::from(([127, 0, 0, 1], i.port)),
                        Duration::from_millis(300),
                    )
                    .is_ok()
                });
            let project = link::read_info().map(|i| i.project);
            return Ok(json!({"linked": linked, "project": if linked { project } else { None }}));
        }
        if let Some(r) = self.forward(name, args) {
            return r;
        }
        let ctx = self.ctx();
        if name == crate::python::TOOL {
            // Headless: no Proposals here, agents edit this session directly.
            return crate::python::run_blocking(
                &mut self.session,
                &self.python,
                args,
                ctx,
                false,
                &self.runs,
            );
        }
        if name == crate::python::CANCEL_TOOL {
            return self.runs.cancel(&self.agent);
        }
        if name == "list_library_families" {
            return ferro_tools::list_library_families(self.session.doc(), args, &self.library)
                .or_else(err);
        }
        let read;
        let args = if name == "load_family" {
            match ferro_io::resolve_load_family(args, &self.library_roots()) {
                Ok(v) => {
                    read = v;
                    &read
                }
                Err(e) => return Err(io_failure(&e)),
            }
        } else {
            args
        };
        if let Some(r) =
            worksharing::call(&mut self.worksharing, &mut self.session, &ctx, name, args)
        {
            if let (Ok(_), Some(w)) = (&r, &self.worksharing) {
                self.path = Some(w.path().to_path_buf());
            }
            return r;
        }
        if let Some(r) = ferro_tools::call(&mut self.session, &ctx, name, args) {
            return r;
        }
        let path_arg = || args.get("path").and_then(Value::as_str).map(PathBuf::from);
        let io_err = |e: ferro_io::IoError| Err(io_failure(&e));
        let write =
            |p: &PathBuf, bytes: &[u8]| std::fs::write(p, bytes).map_err(ferro_io::IoError::from);
        match name {
            "new_document" => {
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Untitled");
                self.session.replace_document(Document::new(name));
                self.session.set_ownership(None);
                self.path = None;
                self.worksharing = None;
                Ok(json!({"ok": true}))
            }
            "open_document" => {
                let Some(p) = path_arg() else {
                    return err("missing path".into());
                };
                let json = p.to_string_lossy().ends_with(".json");
                let doc = if json {
                    std::fs::read_to_string(&p)
                        .map_err(ferro_io::IoError::from)
                        .and_then(|t| ferro_io::document_from_json(&t))
                } else {
                    ferro_io::load_fro(&p).map(|(d, _)| d)
                };
                let d = match doc {
                    Ok(d) => d,
                    Err(e) => return io_err(e),
                };
                let ws = if json {
                    None
                } else {
                    match Worksharing::open(&p) {
                        Ok(w) => w,
                        Err(f) => {
                            return Err(
                                json!({"error": f.message.clone(), "failures": ferro_tools::failures_json(&[f])}),
                            )
                        }
                    }
                };
                self.session.replace_document(d);
                self.session
                    .set_ownership(ws.as_ref().map(Worksharing::check));
                self.worksharing = ws;
                self.path = Some(p);
                let mut out = ferro_tools::summary(self.session.doc(), None);
                if let Some(w) = &self.worksharing {
                    out["worksharing"] = json!({"central": w.local().central, "user": w.local().user, "synced_seq": w.local().synced_seq});
                }
                Ok(out)
            }
            "save_document" => {
                let Some(p) = path_arg().or_else(|| self.path.clone()) else {
                    return err("no path: give one, or open a file first".into());
                };
                let json = p.to_string_lossy().ends_with(".json");
                if let Some(w) = self.worksharing.as_ref().filter(|_| !json) {
                    if !same_file(&p, w.path()) {
                        return err(format!(
                            "a local copy is saved in place ({}); use create_local for another copy",
                            w.path().display()
                        ));
                    }
                    return match w.save(&self.session) {
                        Ok(()) => Ok(json!({"saved": w.path()})),
                        Err(f) => Err(
                            json!({"error": f.message.clone(), "failures": ferro_tools::failures_json(&[f])}),
                        ),
                    };
                }
                let r = if json {
                    ferro_io::document_to_json(self.session.doc())
                        .and_then(|t| write(&p, t.as_bytes()))
                } else {
                    ferro_io::save_fro(&p, self.session.doc(), self.session.journal())
                };
                match r {
                    Ok(()) => {
                        self.path = Some(p.clone());
                        Ok(json!({"saved": p}))
                    }
                    Err(e) => io_err(e),
                }
            }
            "export_ifc" | "export_obj" | "export_glb" => {
                let Some(p) = path_arg() else {
                    return err("missing path".into());
                };
                let view_annotation = match args.get("view_annotation") {
                    None | Some(Value::Null) => false,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return err("view_annotation must be true or false".into()),
                };
                let doc = self.session.doc();
                let bytes = match name {
                    "export_ifc" => {
                        let options = ferro_io::IfcOptions { view_annotation };
                        ferro_io::export_ifc_with(doc, None, &options, self.session.kernel())
                            .map(String::into_bytes)
                    }
                    "export_obj" => ferro_io::export_obj(doc).map(String::into_bytes),
                    _ => ferro_io::export_glb(doc),
                };
                match bytes.and_then(|b| write(&p, &b)) {
                    Ok(()) => Ok(json!({"exported": p})),
                    Err(e) => io_err(e),
                }
            }
            other => err(format!("unknown tool: {other}")),
        }
    }
}

/// Whether `a` and `b` name the same file (as written, or once resolved).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(x), Ok(y)) if x == y
        )
}

/// The Ferro Link identity of `actor` (agents send their model as version).
fn agent_info(actor: &Actor) -> AgentInfo {
    let version = match &actor.kind {
        ferro_core::ops::ActorKind::Agent { model } => model.clone(),
        _ => String::new(),
    };
    AgentInfo {
        name: actor.name.clone(),
        version,
    }
}

/// Send one tool call to the linked app as `actor`. `None` when no app is
/// reachable (no link file, or a stale one). Used by [`Server`] and by
/// `ferro-mcp`'s stdin thread, which forwards `cancel_python` while the main
/// thread waits for a script.
pub fn forward_as(actor: &Actor, name: &str, args: &Value) -> Option<Result<Value, Value>> {
    let info = link::read_info()?;
    let req = LinkRequest {
        token: info.token.clone(),
        tool: name.into(),
        args: args.clone(),
        agent: Some(agent_info(actor)),
        prompt: None,
    };
    let timeout = crate::python::answer_timeout(name, args);
    match link::send(&info, &req, timeout) {
        Ok(r) if r.ok => Some(Ok(r.body)),
        Ok(r) => Some(Err(r.body)),
        Err(_) => None, // stale link file: fall back to the local session
    }
}

/// `cancel_python` from `actor` without the [`Server`] (it may be busy
/// running the script): to the linked app when `use_link` and one answers,
/// else to the headless run behind `runs`.
pub fn cancel_python(
    runs: &crate::python::RunControl,
    use_link: bool,
    actor: &Actor,
) -> Result<Value, Value> {
    if use_link {
        if let Some(r) = forward_as(actor, crate::python::CANCEL_TOOL, &json!({})) {
            return r;
        }
    }
    runs.cancel(actor)
}

/// A file error as a tool error: `{"error", "failures": [{code: "ferro.io.*"}]}`.
pub fn io_failure(e: &ferro_io::IoError) -> Value {
    json!({
        "error": e.message,
        "failures": [{"severity": "error", "code": e.code, "message": e.message, "elements": []}],
    })
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

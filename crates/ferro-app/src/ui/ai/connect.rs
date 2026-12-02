//! *Connect your AI*: register Ferro's MCP server (`ferro-mcp`) in an agent
//! app the user already pays for (Claude Code, Claude Desktop, Codex CLI).
//! The user then chats in that app with their own subscription and it
//! drives the open Ferro through Ferro Link. Ferro never signs in to
//! claude.ai or ChatGPT itself and never runs those apps as its own chat
//! backend: the command builders here only add, check or remove an MCP
//! server (ADR 0010, fourth AI amendment).
//!
//! One click does the whole job ([`register`]): find the CLI (apps started
//! from the Finder or Start menu do not get the shell's `PATH`, so the
//! login shell's `PATH` and the usual install folders are searched too),
//! replace any old `ferro` entry, add the server with the absolute
//! `ferro-mcp` path (and `FERRO_HOME` when Ferro runs with one), ask the
//! agent app whether the server starts, and finally run that same server
//! once to check it reaches this Ferro window through Ferro Link.

use serde_json::{json, Value};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Name of the MCP server entry Ferro adds.
pub const SERVER_NAME: &str = "ferro";

/// Client name of Ferro's own link check; it is not listed as an agent.
pub const CHECK_CLIENT: &str = "ferro-setup-check";

/// What to tell the user to type once connected.
pub const FIRST_PROMPT: &str = "list Ferro levels";

/// An agent app Ferro can be registered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentApp {
    /// Anthropic's `claude` CLI.
    ClaudeCode,
    /// Anthropic's desktop app (`claude_desktop_config.json`).
    ClaudeDesktop,
    /// OpenAI's `codex` CLI.
    Codex,
}

impl AgentApp {
    /// Name shown in the panel.
    pub fn label(self) -> &'static str {
        match self {
            AgentApp::ClaudeCode => "Claude Code",
            AgentApp::ClaudeDesktop => "Claude Desktop",
            AgentApp::Codex => "Codex CLI",
        }
    }

    /// Whether an MCP client called `name` (its `clientInfo.name`) is this app.
    pub fn is_client(self, name: &str) -> bool {
        let n = name.to_ascii_lowercase();
        match self {
            AgentApp::ClaudeCode => n.starts_with("claude-code"),
            AgentApp::ClaudeDesktop => n.starts_with("claude") && !n.starts_with("claude-code"),
            AgentApp::Codex => n.contains("codex"),
        }
    }

    /// The official page that explains how to install it.
    pub fn install_page(self) -> &'static str {
        match self {
            AgentApp::ClaudeCode => "https://docs.claude.com/en/docs/claude-code/setup",
            AgentApp::ClaudeDesktop => "https://claude.ai/download",
            AgentApp::Codex => "https://github.com/openai/codex",
        }
    }

    /// The official one-line install command for this OS (`None` for
    /// Claude Desktop, which is a normal app download).
    pub fn install_command(self) -> Option<&'static str> {
        match self {
            AgentApp::ClaudeCode if cfg!(windows) => {
                Some("irm https://claude.ai/install.ps1 | iex")
            }
            AgentApp::ClaudeCode => Some("curl -fsSL https://claude.ai/install.sh | bash"),
            AgentApp::Codex => Some("npm install -g @openai/codex"),
            AgentApp::ClaudeDesktop => None,
        }
    }
}

/// A process to run: program, arguments and extra environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessCall {
    /// The executable.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
}

impl ProcessCall {
    fn new(program: &Path, args: &[&str]) -> ProcessCall {
        ProcessCall {
            program: program.to_path_buf(),
            args: args.iter().map(OsString::from).collect(),
        }
    }

    /// The call as one shell-like line for the panel (paths with spaces quoted).
    pub fn display(&self) -> String {
        std::iter::once(self.program.as_os_str())
            .chain(self.args.iter().map(OsString::as_os_str))
            .map(|a| {
                let s = a.to_string_lossy();
                if s.contains(' ') {
                    format!("\"{s}\"")
                } else {
                    s.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Environment the registered server needs: `FERRO_HOME` when this Ferro
/// runs with one, so `ferro-mcp` finds this window's `link.json`.
pub fn server_env() -> Vec<(String, String)> {
    std::env::var("FERRO_HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| vec![("FERRO_HOME".to_string(), h)])
        .unwrap_or_default()
}

/// `--env K=V` pairs, then `-- <ferro-mcp>`. The flag goes after the
/// server name: `claude mcp add -e` takes several values and would eat it.
fn add_tail(args: &mut Vec<OsString>, mcp: &Path, env: &[(String, String)]) {
    for (k, v) in env {
        args.push("--env".into());
        args.push(format!("{k}={v}").into());
    }
    args.push("--".into());
    args.push(mcp.as_os_str().to_os_string());
}

/// `claude mcp add --scope user ferro [--env K=V…] -- <ferro-mcp>`.
pub fn claude_code_add(cli: &Path, mcp: &Path, env: &[(String, String)]) -> ProcessCall {
    let mut c = ProcessCall::new(cli, &["mcp", "add", "--scope", "user", SERVER_NAME]);
    add_tail(&mut c.args, mcp, env);
    c
}

/// `claude mcp remove --scope user ferro` (an old entry may point at a
/// moved or deleted Ferro).
pub fn claude_code_remove(cli: &Path) -> ProcessCall {
    ProcessCall::new(cli, &["mcp", "remove", "--scope", "user", SERVER_NAME])
}

/// `claude mcp get ferro`: Claude Code starts the server and reports
/// whether it connects.
pub fn claude_code_get(cli: &Path) -> ProcessCall {
    ProcessCall::new(cli, &["mcp", "get", SERVER_NAME])
}

/// `codex mcp add ferro [--env K=V…] -- <ferro-mcp>`.
pub fn codex_add(cli: &Path, mcp: &Path, env: &[(String, String)]) -> ProcessCall {
    let mut c = ProcessCall::new(cli, &["mcp", "add", SERVER_NAME]);
    add_tail(&mut c.args, mcp, env);
    c
}

/// `codex mcp remove ferro`.
pub fn codex_remove(cli: &Path) -> ProcessCall {
    ProcessCall::new(cli, &["mcp", "remove", SERVER_NAME])
}

/// `codex mcp get ferro`.
pub fn codex_get(cli: &Path) -> ProcessCall {
    ProcessCall::new(cli, &["mcp", "get", SERVER_NAME])
}

/// Read the output of `claude mcp get ferro` (or `codex mcp get ferro`):
/// `Ok` when the entry exists and did not fail to start, `Err` with the
/// agent app's reason when it failed, or when there is no entry.
pub fn check_get_output(success: bool, text: &str) -> Result<(), String> {
    let lower = text.to_lowercase();
    if lower.contains("failed to connect") || text.contains('✘') {
        let issue = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("Issue:"))
            .map(str::trim)
            .unwrap_or("the server did not start");
        return Err(format!("it could not start ferro-mcp: {issue}"));
    }
    if !success || lower.contains("no mcp server named") {
        return Err(if text.trim().is_empty() {
            "the server entry was not found after adding it".into()
        } else {
            text.trim().to_string()
        });
    }
    Ok(())
}

/// The Claude Desktop config with Ferro's server added: `existing` is the
/// file's text (`None` when there is no file yet). Other servers and keys
/// stay; an existing `ferro` entry is replaced. Fails on a file that is not
/// a JSON object, so nothing is overwritten by mistake.
pub fn desktop_config_with_ferro(
    existing: Option<&str>,
    mcp: &Path,
    env: &[(String, String)],
) -> Result<String, String> {
    let mut root: Value = match existing.map(str::trim) {
        None | Some("") => json!({}),
        Some(t) => serde_json::from_str(t).map_err(|e| {
            format!("claude_desktop_config.json is not valid JSON ({e}); fix or remove it first")
        })?,
    };
    let Some(obj) = root.as_object_mut() else {
        return Err("claude_desktop_config.json is not a JSON object".into());
    };
    let servers = obj.entry("mcpServers").or_insert_with(|| json!({}));
    let Some(servers) = servers.as_object_mut() else {
        return Err("\"mcpServers\" in claude_desktop_config.json is not an object".into());
    };
    let mut entry = json!({"command": mcp.to_string_lossy()});
    if !env.is_empty() {
        entry["env"] = env
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect::<serde_json::Map<_, _>>()
            .into();
    }
    servers.insert(SERVER_NAME.to_string(), entry);
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
}

/// Whether the config text has Ferro's server pointing at `mcp`.
pub fn desktop_config_has_ferro(text: &str, mcp: &Path) -> bool {
    serde_json::from_str::<Value>(text).is_ok_and(|v| {
        v["mcpServers"][SERVER_NAME]["command"].as_str() == Some(&*mcp.to_string_lossy())
    })
}

/// Where Claude Desktop keeps its config for `home` on this OS (`appdata`
/// is `%APPDATA%` on Windows).
pub fn desktop_config_path(home: &Path, appdata: Option<&Path>) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Claude/claude_desktop_config.json")
    } else if cfg!(windows) {
        appdata
            .map(Path::to_path_buf)
            .unwrap_or_else(|| home.join("AppData/Roaming"))
            .join("Claude/claude_desktop_config.json")
    } else {
        home.join(".config/Claude/claude_desktop_config.json")
    }
}

/// Where the Claude Desktop app itself may be installed.
pub fn desktop_app_candidates(home: &Path, local_appdata: Option<&Path>) -> Vec<PathBuf> {
    if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/Applications/Claude.app"),
            home.join("Applications/Claude.app"),
        ]
    } else if cfg!(windows) {
        let base = local_appdata
            .map(Path::to_path_buf)
            .unwrap_or_else(|| home.join("AppData/Local"));
        vec![base.join("AnthropicClaude/claude.exe")]
    } else {
        Vec::new()
    }
}

/// Folders searched for agent CLIs besides `PATH` (apps started from the
/// Finder or Start menu get a short `PATH`).
pub fn extra_bin_dirs(home: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = [
        ".claude/local",
        ".local/bin",
        ".npm-global/bin",
        ".bun/bin",
        ".volta/bin",
        ".cargo/bin",
        "Library/pnpm",
        ".local/share/pnpm",
        "AppData/Roaming/npm",
    ]
    .iter()
    .map(|d| home.join(d))
    .collect();
    v.extend(nvm_bin_dirs(home));
    v.push(PathBuf::from("/opt/homebrew/bin"));
    v.push(PathBuf::from("/usr/local/bin"));
    v
}

/// `~/.nvm/versions/node/*/bin`, newest version first.
pub fn nvm_bin_dirs(home: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(home.join(".nvm/versions/node")) else {
        return Vec::new();
    };
    let mut v: Vec<(Vec<u64>, PathBuf)> = rd
        .flatten()
        .map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let key = name
                .trim_start_matches('v')
                .split('.')
                .map(|p| p.parse().unwrap_or(0))
                .collect();
            (key, e.path().join("bin"))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, p)| p).collect()
}

/// The first `name` executable in `dirs` (with `.exe` / `.cmd` on Windows).
pub fn find_in(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            name.to_string(),
        ]
    } else {
        vec![name.to_string()]
    };
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// Marker printed before the login shell's `PATH`, so greetings and other
/// output of the user's shell start files are skipped.
const PATH_MARK: &str = "__FERRO_PATH__=";

/// The `PATH` in the output of `$SHELL -lic 'echo __FERRO_PATH__=$PATH'`.
pub fn parse_marked_path(out: &str) -> Option<String> {
    out.lines()
        .rev()
        .find_map(|l| l.split_once(PATH_MARK).map(|(_, p)| p.trim().to_string()))
        .filter(|p| !p.is_empty())
}

/// Run `shell` as a login, interactive shell and read its `PATH` (blocking,
/// at most `timeout`; a shell that hangs is killed). Unix only.
pub fn login_shell_path(shell: &Path, timeout: Duration) -> Option<String> {
    if cfg!(windows) {
        return None;
    }
    let mut child = Command::new(shell)
        .args(["-l", "-i", "-c", &format!("echo {PATH_MARK}$PATH")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    let mut stdout = child.stdout.take()?;
    std::io::Read::read_to_string(&mut stdout, &mut out).ok()?;
    parse_marked_path(&out)
}

/// The login shell's `PATH`, read once per run (`$SHELL`, 4 s at most).
fn shell_path() -> Option<&'static str> {
    static CACHE: OnceLock<Option<String>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let shell = std::env::var_os("SHELL").map(PathBuf::from)?;
            login_shell_path(&shell, Duration::from_secs(4))
        })
        .as_deref()
}

/// `PATH`, the login shell's `PATH` and [`extra_bin_dirs`], without
/// duplicates, for finding and running agent CLIs (blocking the first time:
/// call off the UI thread).
pub fn search_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for p in [std::env::var_os("PATH"), shell_path().map(OsString::from)]
        .into_iter()
        .flatten()
    {
        dirs.extend(std::env::split_paths(&p));
    }
    if let Some(h) = home {
        dirs.extend(extra_bin_dirs(h));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| !d.as_os_str().is_empty() && seen.insert(d.clone()));
    dirs
}

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// The `ferro-mcp` binary next to the running app, else the bare name.
pub fn mcp_server_path() -> PathBuf {
    let exe = if cfg!(windows) {
        "ferro-mcp.exe"
    } else {
        "ferro-mcp"
    };
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exe)))
        .unwrap_or_else(|| PathBuf::from(exe))
}

/// What was found on this computer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detected {
    /// The `claude` CLI.
    pub claude_cli: Option<PathBuf>,
    /// Claude Desktop's config file (`Some` when the app or its folder exists).
    pub desktop_config: Option<PathBuf>,
    /// The Claude Desktop app (`None` when not found; restart needs it).
    pub desktop_app: Option<PathBuf>,
    /// The `codex` CLI.
    pub codex_cli: Option<PathBuf>,
}

/// Look for the agent apps (blocking: reads the login shell's `PATH` once;
/// call off the UI thread).
pub fn detect() -> Detected {
    let home = home_dir();
    let dirs = search_dirs(home.as_deref());
    let env_path = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let desktop_app = home.as_deref().and_then(|h| {
        desktop_app_candidates(h, env_path("LOCALAPPDATA").as_deref())
            .into_iter()
            .find(|p| p.exists())
    });
    let desktop_config = home
        .as_deref()
        .map(|h| desktop_config_path(h, env_path("APPDATA").as_deref()))
        .filter(|p| desktop_app.is_some() || p.parent().is_some_and(Path::is_dir));
    Detected {
        claude_cli: find_in("claude", &dirs),
        desktop_config,
        desktop_app,
        codex_cli: find_in("codex", &dirs),
    }
}

/// Run `call` with `PATH` set to its folder plus [`search_dirs`] (so npm
/// CLIs find `node`) and give up after `timeout`. Returns whether it
/// succeeded and its output (blocking: call off the UI thread).
pub fn run_raw(call: &ProcessCall, timeout: Duration) -> Result<(bool, String), String> {
    let mut dirs: Vec<PathBuf> = call
        .program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    dirs.extend(search_dirs(home_dir().as_deref()));
    let path = std::env::join_paths(dirs).map_err(|e| e.to_string())?;
    let mut child = Command::new(&call.program)
        .args(&call.args)
        .env("PATH", path)
        .current_dir(home_dir().unwrap_or_else(std::env::temp_dir))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not run {}: {e}", call.program.display()))?;
    fn drain<R: std::io::Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<String> {
        std::thread::spawn(move || {
            let mut s = String::new();
            if let Some(mut r) = r {
                let _ = r.read_to_string(&mut s);
            }
            s
        })
    }
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} did not answer within {} s",
                    call.program.display(),
                    timeout.as_secs()
                ));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let text = format!(
        "{}\n{}",
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default()
    )
    .trim()
    .to_string();
    Ok((status.success(), text))
}

/// Run `call` (30 s at most): its output, or why it failed.
pub fn run(call: &ProcessCall) -> Result<String, String> {
    let (ok, text) = run_raw(call, Duration::from_secs(30))?;
    if ok {
        Ok(text)
    } else {
        Err(if text.is_empty() {
            "it exited with an error".into()
        } else {
            text
        })
    }
}

/// Start `mcp` (with `env`) the way an agent app would, say hello as
/// [`CHECK_CLIENT`] and call `link_status`: `Ok` with the open project's
/// name when the server reaches this Ferro window through Ferro Link
/// (blocking, at most `timeout`).
pub fn link_check(
    mcp: &Path,
    env: &[(String, String)],
    timeout: Duration,
) -> Result<String, String> {
    let mut child = Command::new(mcp)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", mcp.display()))?;
    let requests = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": CHECK_CLIENT, "version": env!("CARGO_PKG_VERSION")}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "link_status", "arguments": {}}}),
    ];
    if let Some(mut stdin) = child.stdin.take() {
        for r in &requests {
            let _ = writeln!(stdin, "{r}");
        }
        // stdin is dropped here: the server exits after answering.
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    }
    let deadline = Instant::now() + timeout;
    let answer = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(left) {
            Ok(line) => {
                let v: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                if v["id"] == 2 {
                    break Some(v);
                }
            }
            Err(_) => break None,
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    let Some(v) = answer else {
        return Err("ferro-mcp did not answer".into());
    };
    let text = v["result"]["content"][0]["text"].as_str().unwrap_or("{}");
    let body: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    if body["linked"] == true {
        Ok(body["project"].as_str().unwrap_or("").to_string())
    } else {
        Err("ferro-mcp starts but cannot reach this Ferro window (Ferro Link)".into())
    }
}

/// What a finished one-click connection reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registered {
    /// The app Ferro was added to.
    pub app: AgentApp,
    /// What was checked, for the panel.
    pub note: String,
}

/// Add Ferro to `app` and check it end to end (blocking, up to about a
/// minute; call off the UI thread): an old entry is replaced, the agent app
/// must start the server, and the server must reach this window. A test or
/// development run is refused unless `HOME` is a scratch home.
pub fn register(app: AgentApp, det: &Detected, mcp: &Path) -> Result<Registered, String> {
    if let Some(m) = registration_refusal(&run_facts()) {
        return Err(m);
    }
    add_and_check(app, det, mcp)
}

/// [`register`] without the test-run guard.
fn add_and_check(app: AgentApp, det: &Detected, mcp: &Path) -> Result<Registered, String> {
    if !mcp.is_file() {
        return Err(format!(
            "ferro-mcp is missing next to Ferro ({}). Reinstall Ferro, then try again.",
            mcp.display()
        ));
    }
    let env = server_env();
    let mut checks = Vec::new();
    match app {
        AgentApp::ClaudeCode | AgentApp::Codex => {
            let cli = match app {
                AgentApp::Codex => det.codex_cli.as_deref(),
                _ => det.claude_cli.as_deref(),
            }
            .ok_or_else(|| format!("{} was not found", app.label()))?;
            let (remove, add, get) = match app {
                AgentApp::Codex => (codex_remove(cli), codex_add(cli, mcp, &env), codex_get(cli)),
                _ => (
                    claude_code_remove(cli),
                    claude_code_add(cli, mcp, &env),
                    claude_code_get(cli),
                ),
            };
            // No entry yet is fine; only the add below must succeed.
            let _ = run_raw(&remove, Duration::from_secs(30));
            run(&add)?;
            let (ok, text) = run_raw(&get, Duration::from_secs(60))?;
            check_get_output(ok, &text)
                .map_err(|m| format!("{} added Ferro, but {m}", app.label()))?;
            checks.push(format!("{} lists Ferro", app.label()));
        }
        AgentApp::ClaudeDesktop => {
            let path = det
                .desktop_config
                .as_deref()
                .ok_or("Claude Desktop was not found")?;
            let old = std::fs::read_to_string(path).ok();
            let text = desktop_config_with_ferro(old.as_deref(), mcp, &env)?;
            write_with_backup(path, &text)
                .map_err(|m| format!("could not write {}: {m}", path.display()))?;
            let back = std::fs::read_to_string(path).unwrap_or_default();
            if !desktop_config_has_ferro(&back, mcp) {
                return Err(format!("{} did not keep Ferro's entry", path.display()));
            }
            checks.push("Claude Desktop's config has Ferro".to_string());
        }
    }
    let project = link_check(mcp, &env, Duration::from_secs(15))?;
    checks.push(if project.is_empty() {
        "Ferro Link answers".to_string()
    } else {
        format!("Ferro Link answers ({project})")
    });
    Ok(Registered {
        app,
        note: format!("Checked: {}.", checks.join(", ")),
    })
}

/// Quit Claude Desktop and open it again so it loads the new config
/// (blocking, up to about 20 s).
pub fn restart_desktop(app: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        let _ = Command::new("osascript")
            .args(["-e", "tell application \"Claude\" to quit"])
            .status();
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline
            && Command::new("pgrep")
                .args(["-x", "Claude"])
                .stdout(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        {
            std::thread::sleep(Duration::from_millis(300));
        }
        let s = Command::new("open")
            .arg("-a")
            .arg(app)
            .status()
            .map_err(|e| e.to_string())?;
        s.success()
            .then_some(())
            .ok_or_else(|| "Claude Desktop did not open".into())
    } else if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/IM", "claude.exe"])
            .stdout(Stdio::null())
            .status();
        std::thread::sleep(Duration::from_secs(2));
        Command::new(app)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open Claude Desktop: {e}"))
    } else {
        Err("restart Claude Desktop yourself on this system".into())
    }
}

/// What decides whether this Ferro run may write an agent app's config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunFacts {
    /// A UI script drives this run (`FERRO_UI_SCRIPT`).
    pub ui_script: bool,
    /// `FERRO_HOME`, when set.
    pub ferro_home: Option<PathBuf>,
    /// The running executable.
    pub exe: Option<PathBuf>,
    /// The executable sits in a Cargo build folder.
    pub exe_in_cargo_target: bool,
    /// `HOME` (or `USERPROFILE`).
    pub home: Option<PathBuf>,
    /// The account's own home folder, from the user database.
    pub account_home: Option<PathBuf>,
    /// The system temporary folders.
    pub temp_roots: Vec<PathBuf>,
}

/// Whether `p` lies inside one of `roots` (also after resolving links).
pub fn under_any(p: &Path, roots: &[PathBuf]) -> bool {
    let real = p.canonicalize().ok();
    roots
        .iter()
        .any(|r| p.starts_with(r) || real.as_deref().is_some_and(|q| q.starts_with(r)))
}

/// Whether `p` looks like a development build (inside a `target` folder or
/// a temporary folder).
pub fn is_dev_build(p: &Path, temp_roots: &[PathBuf]) -> bool {
    p.components().any(|c| c.as_os_str() == "target") || under_any(p, temp_roots)
}

/// Why this run is not the user's own Ferro (a UI script, a temporary
/// `FERRO_HOME`, a development build), or `None`.
pub fn test_run_reason(f: &RunFacts) -> Option<&'static str> {
    if f.ui_script {
        return Some("a UI script is running");
    }
    if f.ferro_home
        .as_deref()
        .is_some_and(|h| under_any(h, &f.temp_roots))
    {
        return Some("Ferro runs with a temporary FERRO_HOME");
    }
    if f.exe_in_cargo_target
        || f.exe
            .as_deref()
            .is_some_and(|e| is_dev_build(e, &f.temp_roots))
    {
        return Some("this is a development build");
    }
    None
}

/// Why this run must not write agent configs, or `None`: a test or
/// development run may only write into a scratch `HOME` (a temporary
/// folder, or not the account's own home).
pub fn registration_refusal(f: &RunFacts) -> Option<String> {
    let why = test_run_reason(f)?;
    let scratch = f.home.as_deref().is_some_and(|h| {
        under_any(h, &f.temp_roots) || f.account_home.as_deref().is_some_and(|a| a != h)
    });
    (!scratch).then(|| {
        format!(
            "Test build: registration disabled ({why}). Your Claude and Codex settings were not changed; to connect this build, run the commands under Advanced yourself."
        )
    })
}

/// The system temporary folders (with and without resolved links).
pub fn temp_roots() -> Vec<PathBuf> {
    let mut v = vec![std::env::temp_dir()];
    if cfg!(unix) {
        v.push(PathBuf::from("/tmp"));
        v.push(PathBuf::from("/private/tmp"));
        v.push(PathBuf::from("/private/var/folders"));
        v.push(PathBuf::from("/var/folders"));
    }
    let real: Vec<PathBuf> = v.iter().filter_map(|p| p.canonicalize().ok()).collect();
    v.extend(real);
    v.sort();
    v.dedup();
    v
}

/// The account's home folder from the user database (Unix), whatever
/// `HOME` says.
fn account_home() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::ffi::CStr;
        use std::os::unix::ffi::OsStrExt;
        let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut buf = vec![0 as libc::c_char; 4096];
        let mut out: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: getpwuid_r writes into `pwd` and `buf`, which outlive the call.
        let rc = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut pwd,
                buf.as_mut_ptr(),
                buf.len(),
                &mut out,
            )
        };
        if rc != 0 || out.is_null() || pwd.pw_dir.is_null() {
            return None;
        }
        // SAFETY: pw_dir points into `buf`, a NUL-terminated string.
        let dir = unsafe { CStr::from_ptr(pwd.pw_dir) };
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(dir.to_bytes())))
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// The facts of this run, read from the environment.
pub fn run_facts() -> RunFacts {
    let exe = std::env::current_exe().ok();
    let exe_in_cargo_target = exe
        .as_deref()
        .and_then(Path::parent)
        .is_some_and(|d| d.join(".fingerprint").is_dir() || d.ends_with("deps"));
    RunFacts {
        ui_script: std::env::var_os("FERRO_UI_SCRIPT").is_some_and(|v| !v.is_empty()),
        ferro_home: std::env::var_os("FERRO_HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from),
        exe,
        exe_in_cargo_target,
        home: home_dir(),
        account_home: account_home(),
        temp_roots: temp_roots(),
    }
}

/// Ferro's server entry as an agent app has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The command it starts.
    pub command: PathBuf,
    /// Its `FERRO_HOME`, when set.
    pub ferro_home: Option<PathBuf>,
}

/// The state of Ferro's entry in one agent app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Health {
    /// There is no `ferro` entry.
    NotAdded,
    /// The entry starts this Ferro's server and finds its window.
    Ok,
    /// The entry is broken; the text says why.
    NeedsRepair(String),
}

/// Ferro's entry in Claude Desktop's config text, if any.
pub fn desktop_entry(text: &str) -> Option<Entry> {
    let v: Value = serde_json::from_str(text).ok()?;
    let e = &v["mcpServers"][SERVER_NAME];
    Some(Entry {
        command: PathBuf::from(e["command"].as_str()?),
        ferro_home: e["env"]["FERRO_HOME"].as_str().map(PathBuf::from),
    })
}

/// Ferro's entry in the output of `claude mcp get ferro` (or `codex mcp
/// get ferro`), if it names a command.
pub fn get_output_entry(text: &str) -> Option<Entry> {
    let value = |key: &str| {
        text.lines().find_map(|l| {
            let l = l.trim();
            let (k, v) = l.split_once([':', '='])?;
            k.trim()
                .eq_ignore_ascii_case(key)
                .then(|| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
    };
    Some(Entry {
        command: PathBuf::from(value("command")?),
        ferro_home: value("FERRO_HOME").map(PathBuf::from),
    })
}

/// Check `entry` against this Ferro: its server exists, its `FERRO_HOME`
/// exists and is not temporary, and (when `own` is this app's own
/// `ferro-mcp`, `None` in a test run) it starts that server with the
/// folder this window writes `link.json` to (`link_dir`).
pub fn entry_health(
    entry: Option<&Entry>,
    own: Option<&Path>,
    link_dir: Option<&Path>,
    temp_roots: &[PathBuf],
) -> Health {
    let Some(e) = entry else {
        return Health::NotAdded;
    };
    let bad = |m: String| Health::NeedsRepair(m);
    let same = |a: &Path, b: &Path| {
        a == b
            || a.canonicalize()
                .ok()
                .is_some_and(|x| b.canonicalize().ok() == Some(x))
    };
    if !e.command.is_file() {
        return bad(format!(
            "its ferro-mcp is missing ({})",
            e.command.display()
        ));
    }
    if let Some(h) = &e.ferro_home {
        if !h.is_dir() {
            return bad(format!(
                "its Ferro folder no longer exists ({})",
                h.display()
            ));
        }
        // This window's own folder is fine even when temporary (a test run).
        let ours = link_dir.is_some_and(|d| same(h, d));
        if !ours && under_any(h, temp_roots) {
            return bad(format!(
                "it uses a temporary Ferro folder ({})",
                h.display()
            ));
        }
    }
    let Some(own) = own else {
        return Health::Ok;
    };
    if !same(&e.command, own) {
        return bad(if is_dev_build(&e.command, temp_roots) {
            format!("it starts a development build ({})", e.command.display())
        } else {
            format!("it starts another Ferro ({})", e.command.display())
        });
    }
    if let (Some(h), Some(d)) = (&e.ferro_home, link_dir) {
        if !same(h, d) {
            return bad(format!("it uses another Ferro folder ({})", h.display()));
        }
    }
    Health::Ok
}

/// Read Ferro's entry in every agent app found in `det` and check it
/// (blocking: `claude mcp get` starts the server; call off the UI thread).
pub fn check_health(det: &Detected) -> Vec<(AgentApp, Health)> {
    let facts = run_facts();
    let own_mcp = mcp_server_path();
    let own = test_run_reason(&facts)
        .is_none()
        .then_some(own_mcp.as_path());
    let link_dir = ferro_tools::link::ferro_dir();
    let health = |e: Option<&Entry>| entry_health(e, own, link_dir.as_deref(), &facts.temp_roots);
    let mut out = Vec::new();
    for (app, cli, get) in [
        (
            AgentApp::ClaudeCode,
            det.claude_cli.as_deref(),
            claude_code_get as fn(&Path) -> ProcessCall,
        ),
        (AgentApp::Codex, det.codex_cli.as_deref(), codex_get),
    ] {
        let Some(cli) = cli else { continue };
        let h = match run_raw(&get(cli), Duration::from_secs(60)) {
            Ok((ok, text)) if ok && !text.to_lowercase().contains("no mcp server") => {
                match (
                    health(get_output_entry(&text).as_ref()),
                    check_get_output(ok, &text),
                ) {
                    (Health::NotAdded, Err(m)) => Health::NeedsRepair(m),
                    (Health::NotAdded, Ok(())) => Health::Ok,
                    (Health::Ok, Err(m)) => Health::NeedsRepair(m),
                    (h, _) => h,
                }
            }
            Ok(_) => Health::NotAdded,
            Err(m) => Health::NeedsRepair(m),
        };
        out.push((app, h));
    }
    if let Some(path) = &det.desktop_config {
        let entry = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| desktop_entry(&t));
        out.push((AgentApp::ClaudeDesktop, health(entry.as_ref())));
    }
    out
}

/// Write `text` to `path`, keeping the old file as `<name>.bak`.
pub fn write_with_backup(path: &Path, text: &str) -> Result<(), String> {
    if path.is_file() {
        let mut bak = path.as_os_str().to_os_string();
        bak.push(".bak");
        std::fs::copy(path, PathBuf::from(bak)).map_err(|e| format!("backup failed: {e}"))?;
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(c: &ProcessCall) -> Vec<String> {
        c.args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect()
    }

    #[test]
    fn claude_code_command_adds_a_user_scoped_server() {
        let c = claude_code_add(
            Path::new("/usr/bin/claude"),
            Path::new("/Apps/Ferro App/ferro-mcp"),
            &[],
        );
        assert_eq!(c.program, PathBuf::from("/usr/bin/claude"));
        assert_eq!(
            args(&c),
            [
                "mcp",
                "add",
                "--scope",
                "user",
                "ferro",
                "--",
                "/Apps/Ferro App/ferro-mcp"
            ]
        );
        assert_eq!(
            c.display(),
            "/usr/bin/claude mcp add --scope user ferro -- \"/Apps/Ferro App/ferro-mcp\""
        );
        let rm = claude_code_remove(Path::new("claude"));
        assert_eq!(rm.display(), "claude mcp remove --scope user ferro");
        assert_eq!(
            claude_code_get(Path::new("claude")).display(),
            "claude mcp get ferro"
        );
    }

    #[test]
    fn ferro_home_goes_after_the_server_name() {
        let env = [("FERRO_HOME".to_string(), "/s/fh".to_string())];
        let c = claude_code_add(Path::new("claude"), Path::new("/x/ferro-mcp"), &env);
        assert_eq!(
            c.display(),
            "claude mcp add --scope user ferro --env FERRO_HOME=/s/fh -- /x/ferro-mcp"
        );
        let c = codex_add(Path::new("codex"), Path::new("/x/ferro-mcp"), &env);
        assert_eq!(
            c.display(),
            "codex mcp add ferro --env FERRO_HOME=/s/fh -- /x/ferro-mcp"
        );
    }

    #[test]
    fn codex_commands() {
        let c = codex_add(Path::new("codex"), Path::new("/x/ferro-mcp"), &[]);
        assert_eq!(c.display(), "codex mcp add ferro -- /x/ferro-mcp");
        assert_eq!(
            codex_remove(Path::new("codex")).display(),
            "codex mcp remove ferro"
        );
        assert_eq!(
            codex_get(Path::new("codex")).display(),
            "codex mcp get ferro"
        );
    }

    #[test]
    fn get_output_is_read() {
        // Claude Code 2.x output, as seen on a real machine.
        let ok = "ferro:\n  Scope: User config\n  Status: ✔ Connected\n  Type: stdio\n";
        assert_eq!(check_get_output(true, ok), Ok(()));
        let bad = "ferro:\n  Status: ✘ Failed to connect\n  Issue: ENOENT: no such file or directory, posix_spawn '/x'\n";
        let e = check_get_output(true, bad).unwrap_err();
        assert!(e.contains("ENOENT"), "{e}");
        let none = "No MCP server named \"ferro\". Run `claude mcp add` to add one.";
        assert!(check_get_output(false, none).is_err());
        assert!(check_get_output(false, "").is_err());
        // Codex has no health check: an entry that exists is enough.
        assert_eq!(check_get_output(true, "ferro\n  command: /x"), Ok(()));
    }

    #[test]
    fn desktop_config_keeps_other_servers() {
        let old = r#"{"mcpServers": {"fs": {"command": "npx"}}, "theme": "dark"}"#;
        let new = desktop_config_with_ferro(Some(old), Path::new("/x/ferro-mcp"), &[]).unwrap();
        let v: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(v["mcpServers"]["fs"]["command"], "npx");
        assert_eq!(v["mcpServers"]["ferro"]["command"], "/x/ferro-mcp");
        assert!(v["mcpServers"]["ferro"].get("env").is_none());
        assert_eq!(v["theme"], "dark");
        assert!(desktop_config_has_ferro(&new, Path::new("/x/ferro-mcp")));
        assert!(!desktop_config_has_ferro(&new, Path::new("/y/ferro-mcp")));
        assert!(!desktop_config_has_ferro(old, Path::new("/x/ferro-mcp")));
        // No file, an empty file, no mcpServers key.
        for old in [None, Some(""), Some("{}")] {
            let v: Value =
                serde_json::from_str(&desktop_config_with_ferro(old, Path::new("m"), &[]).unwrap())
                    .unwrap();
            assert_eq!(v["mcpServers"]["ferro"]["command"], "m");
        }
        // A second run replaces the entry, it does not duplicate it.
        let env = [("FERRO_HOME".to_string(), "/h".to_string())];
        let twice = desktop_config_with_ferro(Some(&new), Path::new("/y/ferro-mcp"), &env).unwrap();
        let v: Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(v["mcpServers"].as_object().unwrap().len(), 2);
        assert_eq!(v["mcpServers"]["ferro"]["command"], "/y/ferro-mcp");
        assert_eq!(v["mcpServers"]["ferro"]["env"]["FERRO_HOME"], "/h");
    }

    #[test]
    fn broken_desktop_configs_are_not_overwritten() {
        let m = Path::new("m");
        assert!(desktop_config_with_ferro(Some("{oops"), m, &[]).is_err());
        assert!(desktop_config_with_ferro(Some("[1]"), m, &[]).is_err());
        assert!(desktop_config_with_ferro(Some(r#"{"mcpServers": 3}"#), m, &[]).is_err());
        assert!(!desktop_config_has_ferro("{oops", m));
    }

    #[test]
    fn config_path_and_search_dirs() {
        let p = desktop_config_path(Path::new("/home/u"), None);
        assert!(p.ends_with("Claude/claude_desktop_config.json"));
        let dirs = extra_bin_dirs(Path::new("/home/u"));
        assert!(dirs.contains(&PathBuf::from("/home/u/.claude/local")));
        assert!(dirs.contains(&PathBuf::from("/home/u/.local/bin")));
        assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
        assert_eq!(find_in("surely-not-an-agent-cli", &dirs), None);
    }

    #[test]
    fn nvm_versions_newest_first() {
        let home = std::env::temp_dir().join(format!("ferro-nvm-{}", std::process::id()));
        for v in ["v18.20.1", "v22.3.0", "v9.11.2"] {
            std::fs::create_dir_all(home.join(".nvm/versions/node").join(v).join("bin")).unwrap();
        }
        let d = nvm_bin_dirs(&home);
        let names: Vec<String> = d
            .iter()
            .map(|p| {
                p.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["v22.3.0", "v18.20.1", "v9.11.2"]);
        assert!(nvm_bin_dirs(Path::new("/surely/not/a/home")).is_empty());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn login_shell_path_is_found_behind_greetings() {
        let out = "Welcome!\nlast login\n__FERRO_PATH__=/a/bin:/b/bin\n";
        assert_eq!(parse_marked_path(out).as_deref(), Some("/a/bin:/b/bin"));
        assert_eq!(parse_marked_path("nothing here"), None);
        assert_eq!(parse_marked_path("__FERRO_PATH__=\n"), None);
    }

    #[cfg(unix)]
    #[test]
    fn login_shell_is_read_and_a_hanging_one_is_killed() {
        // /bin/sh accepts -l -i -c; the PATH it prints is not empty.
        let p = login_shell_path(Path::new("/bin/sh"), Duration::from_secs(5));
        assert!(p.is_some_and(|p| !p.is_empty()));
        // A "shell" that never answers is killed at the timeout.
        let dir = std::env::temp_dir().join(format!("ferro-shell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let hang = dir.join("hang.sh");
        std::fs::write(&hang, "#!/bin/sh\nsleep 30\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hang, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = Instant::now();
        assert_eq!(login_shell_path(&hang, Duration::from_millis(300)), None);
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(
            login_shell_path(Path::new("/surely/not/a/shell"), Duration::from_secs(1)),
            None
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn register_refuses_a_missing_server_binary() {
        let e = add_and_check(
            AgentApp::ClaudeCode,
            &Detected::default(),
            Path::new("/surely/not/ferro-mcp"),
        )
        .unwrap_err();
        assert!(e.contains("ferro-mcp is missing"), "{e}");
    }

    #[cfg(unix)]
    #[test]
    fn desktop_registration_writes_a_backup_and_checks_the_link() {
        // A fake ferro-mcp that answers link_status: linked.
        let dir = std::env::temp_dir().join(format!("ferro-desk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mcp = dir.join("ferro-mcp");
        std::fs::write(
            &mcp,
            "#!/bin/sh\nread a; read b; read c\necho '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"{\\\"linked\\\":true,\\\"project\\\":\\\"House\\\"}\"}]}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mcp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cfg = dir.join("Claude/claude_desktop_config.json");
        std::fs::create_dir_all(cfg.parent().unwrap()).unwrap();
        std::fs::write(&cfg, r#"{"mcpServers":{"fs":{"command":"npx"}}}"#).unwrap();
        let det = Detected {
            desktop_config: Some(cfg.clone()),
            ..Detected::default()
        };
        let r = add_and_check(AgentApp::ClaudeDesktop, &det, &mcp).unwrap();
        assert!(r.note.contains("Ferro Link answers (House)"), "{}", r.note);
        let text = std::fs::read_to_string(&cfg).unwrap();
        assert!(desktop_config_has_ferro(&text, &mcp));
        assert!(text.contains("npx"));
        let bak =
            std::fs::read_to_string(dir.join("Claude/claude_desktop_config.json.bak")).unwrap();
        assert!(bak.contains("npx") && !bak.contains("ferro-mcp"));
        // A server that is not linked fails the check, with a clear reason.
        std::fs::write(
            &mcp,
            "#!/bin/sh\nread a; read b; read c\necho '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"{\\\"linked\\\":false}\"}]}}'\n",
        )
        .unwrap();
        let e = add_and_check(AgentApp::ClaudeDesktop, &det, &mcp).unwrap_err();
        assert!(e.contains("Ferro Link"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ferro-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn registration_refused_in_test_runs() {
        let temp = vec![PathBuf::from("/tmp"), PathBuf::from("/var/folders")];
        let user = RunFacts {
            exe: Some("/Applications/Ferro.app/Contents/MacOS/ferro".into()),
            home: Some("/Users/u".into()),
            account_home: Some("/Users/u".into()),
            temp_roots: temp.clone(),
            ..RunFacts::default()
        };
        assert_eq!(test_run_reason(&user), None);
        assert_eq!(registration_refusal(&user), None);
        // scripts/ui-run: a UI script, a temporary FERRO_HOME, the real HOME.
        let ui_run = RunFacts {
            ui_script: true,
            ferro_home: Some("/var/folders/qh/x/T//ferro-ui-home.1vupX8".into()),
            exe: Some("/Users/u/ferro/target/release/ferro".into()),
            ..user.clone()
        };
        let m = registration_refusal(&ui_run).unwrap();
        assert!(m.starts_with("Test build: registration disabled"), "{m}");
        for f in [
            RunFacts {
                ferro_home: Some("/var/folders/qh/x/T/ferro-ui-home.a".into()),
                ..user.clone()
            },
            RunFacts {
                exe: Some("/Users/u/ferro/target/debug/ferro".into()),
                ..user.clone()
            },
            RunFacts {
                exe: Some("/tmp/qa/bin/ferro".into()),
                ..user.clone()
            },
            RunFacts {
                exe_in_cargo_target: true,
                ..user.clone()
            },
        ] {
            assert!(registration_refusal(&f).is_some(), "{f:?}");
        }
        // A test run with a scratch HOME may register there.
        for home in ["/tmp/e2e-home", "/Users/other"] {
            let f = RunFacts {
                home: Some(home.into()),
                ..ui_run.clone()
            };
            assert_eq!(registration_refusal(&f), None, "{home}");
        }
        // This test binary runs from Cargo's target folder with the real
        // HOME: register() refuses and leaves the config untouched.
        let real_home = run_facts().home;
        if real_home.is_some() && real_home == account_home() {
            let dir = scratch("refuse");
            let cfg = dir.join("claude_desktop_config.json");
            std::fs::write(&cfg, r#"{"mcpServers":{}}"#).unwrap();
            let mcp = dir.join("ferro-mcp");
            std::fs::write(&mcp, "").unwrap();
            let det = Detected {
                desktop_config: Some(cfg.clone()),
                ..Detected::default()
            };
            let e = register(AgentApp::ClaudeDesktop, &det, &mcp).unwrap_err();
            assert!(e.starts_with("Test build"), "{e}");
            assert_eq!(
                std::fs::read_to_string(&cfg).unwrap(),
                r#"{"mcpServers":{}}"#
            );
            assert!(!dir.join("claude_desktop_config.json.bak").exists());
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn stale_desktop_entry_is_detected() {
        let dir = scratch("stale");
        let own = dir.join("Ferro.app/Contents/MacOS/ferro-mcp");
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(&own, "").unwrap();
        let dev = dir.join("ferro/target/release/ferro-mcp");
        std::fs::create_dir_all(dev.parent().unwrap()).unwrap();
        std::fs::write(&dev, "").unwrap();
        let link_dir = dir.join(".ferro");
        std::fs::create_dir_all(&link_dir).unwrap();
        let temp = vec![dir.join("T")];
        std::fs::create_dir_all(dir.join("T/ferro-ui-home.live")).unwrap();
        let health = |text: &str| {
            entry_health(
                desktop_entry(text).as_ref(),
                Some(&own),
                Some(&link_dir),
                &temp,
            )
        };
        let entry = |cmd: &Path, home: Option<&Path>| {
            let env = home.map(|h| vec![("FERRO_HOME".to_string(), h.display().to_string())]);
            desktop_config_with_ferro(
                Some(r#"{"mcpServers":{"fs":{"command":"npx"}}}"#),
                cmd,
                &env.unwrap_or_default(),
            )
            .unwrap()
        };
        assert_eq!(health(&entry(&own, None)), Health::Ok);
        assert_eq!(health(&entry(&own, Some(&link_dir))), Health::Ok);
        assert_eq!(
            health(r#"{"mcpServers":{"fs":{"command":"npx"}}}"#),
            Health::NotAdded
        );
        assert_eq!(health("{oops"), Health::NotAdded);
        let needs = |text: String, says: &str| match health(&text) {
            Health::NeedsRepair(m) => assert!(m.contains(says), "{m}"),
            h => panic!("{h:?} for {text}"),
        };
        // The owner's case: a dev build with a deleted ui-run home.
        needs(
            entry(&dev, Some(&dir.join("T/ferro-ui-home.1vupX8"))),
            "no longer exists",
        );
        // Entry with a missing binary.
        needs(
            entry(&dir.join("gone/ferro-mcp"), None),
            "ferro-mcp is missing",
        );
        // A temporary home that still exists.
        needs(
            entry(&own, Some(&dir.join("T/ferro-ui-home.live"))),
            "temporary Ferro folder",
        );
        // ...unless it is this window's own folder (a test run's scratch home).
        let live = dir.join("T/ferro-ui-home.live");
        assert_eq!(
            entry_health(
                desktop_entry(&entry(&own, Some(&live))).as_ref(),
                None,
                Some(&live),
                &temp
            ),
            Health::Ok
        );
        needs(entry(&dev, None), "development build");
        needs(entry(&own, Some(&dir)), "another Ferro folder");
        // In a test run (no own server) only the entry itself is checked.
        assert_eq!(
            entry_health(
                desktop_entry(&entry(&dev, None)).as_ref(),
                None,
                None,
                &temp
            ),
            Health::Ok
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn claude_code_entry_is_read_from_mcp_get() {
        // Claude Code 2.x output for a broken entry, as seen on a real machine.
        let text = "ferro:\n  Scope: User config (available in all your projects)\n  Status: ✘ Failed to connect\n  Issue: ENOENT: no such file or directory, posix_spawn '/nope/ferro-mcp'\n  Type: stdio\n  Command: /nope/ferro-mcp\n  Args:\n  Environment:\n    FERRO_HOME=/nope/fh\n\nTo remove this server, run: claude mcp remove ferro -s user\n";
        assert_eq!(
            get_output_entry(text),
            Some(Entry {
                command: "/nope/ferro-mcp".into(),
                ferro_home: Some("/nope/fh".into()),
            })
        );
        let ok = "ferro:\n  Status: ✔ Connected\n  Command: /Applications/Ferro.app/Contents/MacOS/ferro-mcp\n  Args:\n  Environment:\n";
        let e = get_output_entry(ok).unwrap();
        assert_eq!(e.ferro_home, None);
        assert_eq!(get_output_entry("No MCP server named \"ferro\""), None);
    }

    #[test]
    fn health_without_the_claude_code_cli() {
        let dir = scratch("nocli");
        let cfg = dir.join("claude_desktop_config.json");
        std::fs::write(
            &cfg,
            r#"{"mcpServers":{"ferro":{"command":"/surely/not/ferro-mcp"}}}"#,
        )
        .unwrap();
        let det = Detected {
            desktop_config: Some(cfg),
            ..Detected::default()
        };
        let h = check_health(&det);
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!(h[0].0, AgentApp::ClaudeDesktop);
        assert!(matches!(&h[0].1, Health::NeedsRepair(m) if m.contains("missing")));
        assert!(check_health(&Detected::default()).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn repair_rewrites_and_keeps_bak() {
        let dir = scratch("repair");
        let mcp = dir.join("ferro-mcp");
        std::fs::write(
            &mcp,
            "#!/bin/sh\nread a; read b; read c\necho '{\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"content\":[{\"type\":\"text\",\"text\":\"{\\\"linked\\\":true,\\\"project\\\":\\\"House\\\"}\"}]}}'\n",
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&mcp, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cfg = dir.join("claude_desktop_config.json");
        let stale = r#"{"mcpServers":{"fs":{"command":"npx"},"ferro":{"command":"/x/target/release/ferro-mcp","env":{"FERRO_HOME":"/var/folders/T/ferro-ui-home.gone"}}},"preferences":{"sidebarMode":"chat"}}"#;
        std::fs::write(&cfg, stale).unwrap();
        let det = Detected {
            desktop_config: Some(cfg.clone()),
            ..Detected::default()
        };
        let temp = vec![PathBuf::from("/var/folders")];
        let before = desktop_entry(stale);
        assert!(matches!(
            entry_health(before.as_ref(), Some(&mcp), None, &temp),
            Health::NeedsRepair(_)
        ));
        add_and_check(AgentApp::ClaudeDesktop, &det, &mcp).unwrap();
        let text = std::fs::read_to_string(&cfg).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["mcpServers"]["fs"]["command"], "npx");
        assert_eq!(v["preferences"]["sidebarMode"], "chat");
        // Other tests set FERRO_HOME for this process, so check the command
        // here; the folder rules have their own test.
        let fixed = Entry {
            ferro_home: None,
            ..desktop_entry(&text).unwrap()
        };
        assert_eq!(fixed.command, mcp);
        assert_eq!(
            entry_health(Some(&fixed), Some(&mcp), None, &temp),
            Health::Ok
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("claude_desktop_config.json.bak")).unwrap(),
            stale
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clients_are_told_apart() {
        assert!(AgentApp::ClaudeCode.is_client("claude-code"));
        assert!(!AgentApp::ClaudeDesktop.is_client("claude-code"));
        assert!(AgentApp::ClaudeDesktop.is_client("claude-ai"));
        assert!(!AgentApp::ClaudeCode.is_client("claude-ai"));
        assert!(AgentApp::Codex.is_client("codex-mcp-client"));
        assert!(!AgentApp::Codex.is_client("claude-code"));
    }
}

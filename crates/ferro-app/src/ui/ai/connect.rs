//! *Connect your AI*: register Ferro's MCP server (`ferro-mcp`) in an agent
//! app the user already pays for (Claude Code, Claude Desktop, Codex CLI).
//! The user then chats in that app with their own subscription and it
//! drives the open Ferro through Ferro Link. Ferro never signs in to
//! claude.ai or ChatGPT itself and never runs those apps as its own chat
//! backend: the command builders here only add an MCP server.

use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Name of the MCP server entry Ferro adds.
pub const SERVER_NAME: &str = "ferro";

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
}

/// A process to run: program and arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessCall {
    /// The executable.
    pub program: PathBuf,
    /// Its arguments.
    pub args: Vec<OsString>,
}

impl ProcessCall {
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

/// `claude mcp add --scope user ferro -- <ferro-mcp>`.
pub fn claude_code_add(cli: &Path, mcp: &Path) -> ProcessCall {
    ProcessCall {
        program: cli.to_path_buf(),
        args: ["mcp", "add", "--scope", "user", SERVER_NAME, "--"]
            .iter()
            .map(OsString::from)
            .chain(std::iter::once(mcp.as_os_str().to_os_string()))
            .collect(),
    }
}

/// `codex mcp add ferro -- <ferro-mcp>`.
pub fn codex_add(cli: &Path, mcp: &Path) -> ProcessCall {
    ProcessCall {
        program: cli.to_path_buf(),
        args: ["mcp", "add", SERVER_NAME, "--"]
            .iter()
            .map(OsString::from)
            .chain(std::iter::once(mcp.as_os_str().to_os_string()))
            .collect(),
    }
}

/// The Claude Desktop config with Ferro's server added: `existing` is the
/// file's text (`None` when there is no file yet). Other servers and keys
/// stay; an existing `ferro` entry is replaced. Fails on a file that is not
/// a JSON object, so nothing is overwritten by mistake.
pub fn desktop_config_with_ferro(existing: Option<&str>, mcp: &Path) -> Result<String, String> {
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
    servers.insert(
        SERVER_NAME.to_string(),
        json!({"command": mcp.to_string_lossy()}),
    );
    serde_json::to_string_pretty(&root).map_err(|e| e.to_string())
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
        "AppData/Roaming/npm",
    ]
    .iter()
    .map(|d| home.join(d))
    .collect();
    v.push(PathBuf::from("/opt/homebrew/bin"));
    v.push(PathBuf::from("/usr/local/bin"));
    v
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

/// `PATH` plus [`extra_bin_dirs`], for finding and running agent CLIs.
pub fn search_dirs(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(h) = home {
        dirs.extend(extra_bin_dirs(h));
    }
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
    /// Claude Desktop's config file (`Some` when its folder exists).
    pub desktop_config: Option<PathBuf>,
    /// The `codex` CLI.
    pub codex_cli: Option<PathBuf>,
}

/// Look for the agent apps (file-system checks only; runs nothing).
pub fn detect() -> Detected {
    let home = home_dir();
    let dirs = search_dirs(home.as_deref());
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let desktop_config = home
        .as_deref()
        .map(|h| desktop_config_path(h, appdata.as_deref()))
        .filter(|p| p.parent().is_some_and(Path::is_dir));
    Detected {
        claude_cli: find_in("claude", &dirs),
        desktop_config,
        codex_cli: find_in("codex", &dirs),
    }
}

/// Run `call` and describe the outcome (blocking: call off the UI thread).
/// `PATH` gets the CLI's folder and [`extra_bin_dirs`] so npm CLIs find `node`.
pub fn run(call: &ProcessCall) -> Result<String, String> {
    let mut dirs: Vec<PathBuf> = call
        .program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    dirs.extend(search_dirs(home_dir().as_deref()));
    let path = std::env::join_paths(dirs).map_err(|e| e.to_string())?;
    let out = std::process::Command::new(&call.program)
        .args(&call.args)
        .env("PATH", path)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("could not run {}: {e}", call.program.display()))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(text)
    } else if text.contains("already exists") {
        Ok(format!("Ferro was already added. {text}"))
    } else {
        Err(if text.is_empty() {
            format!("exited with {}", out.status)
        } else {
            text
        })
    }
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

    #[test]
    fn claude_code_command_adds_a_user_scoped_server() {
        let c = claude_code_add(
            Path::new("/usr/bin/claude"),
            Path::new("/Apps/Ferro App/ferro-mcp"),
        );
        assert_eq!(c.program, PathBuf::from("/usr/bin/claude"));
        let args: Vec<String> = c
            .args
            .iter()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        assert_eq!(
            args,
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
    }

    #[test]
    fn codex_command() {
        let c = codex_add(Path::new("codex"), Path::new("/x/ferro-mcp"));
        assert_eq!(c.display(), "codex mcp add ferro -- /x/ferro-mcp");
    }

    #[test]
    fn desktop_config_keeps_other_servers() {
        let old = r#"{"mcpServers": {"fs": {"command": "npx"}}, "theme": "dark"}"#;
        let new = desktop_config_with_ferro(Some(old), Path::new("/x/ferro-mcp")).unwrap();
        let v: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(v["mcpServers"]["fs"]["command"], "npx");
        assert_eq!(v["mcpServers"]["ferro"]["command"], "/x/ferro-mcp");
        assert_eq!(v["theme"], "dark");
        // No file, an empty file, no mcpServers key.
        for old in [None, Some(""), Some("{}")] {
            let v: Value =
                serde_json::from_str(&desktop_config_with_ferro(old, Path::new("m")).unwrap())
                    .unwrap();
            assert_eq!(v["mcpServers"]["ferro"]["command"], "m");
        }
        // A second run replaces the entry, it does not duplicate it.
        let twice = desktop_config_with_ferro(Some(&new), Path::new("/y/ferro-mcp")).unwrap();
        let v: Value = serde_json::from_str(&twice).unwrap();
        assert_eq!(v["mcpServers"].as_object().unwrap().len(), 2);
        assert_eq!(v["mcpServers"]["ferro"]["command"], "/y/ferro-mcp");
    }

    #[test]
    fn broken_desktop_configs_are_not_overwritten() {
        assert!(desktop_config_with_ferro(Some("{oops"), Path::new("m")).is_err());
        assert!(desktop_config_with_ferro(Some("[1]"), Path::new("m")).is_err());
        assert!(desktop_config_with_ferro(Some(r#"{"mcpServers": 3}"#), Path::new("m")).is_err());
    }

    #[test]
    fn config_path_and_search_dirs() {
        let p = desktop_config_path(Path::new("/home/u"), None);
        assert!(p.ends_with("Claude/claude_desktop_config.json"));
        let dirs = extra_bin_dirs(Path::new("/home/u"));
        assert!(dirs.contains(&PathBuf::from("/home/u/.claude/local")));
        assert_eq!(find_in("surely-not-an-agent-cli", &dirs), None);
    }
}

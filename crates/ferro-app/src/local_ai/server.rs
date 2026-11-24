//! The local model server: llama.cpp's `llama-server` run as a child
//! process on 127.0.0.1, spoken to through its OpenAI-compatible API. A
//! crash there cannot take Ferro down; the process ends with the app.
//! Also finds a user's own Ollama, offered as an alternative.

use super::manifest::{Archive, RuntimeEntry};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Model name the server answers to (`--alias`).
pub const ALIAS: &str = "ferro-local";
/// Context length, tokens.
pub const CONTEXT: u32 = 16_384;
/// Ollama's default address.
pub const OLLAMA_URL: &str = "http://127.0.0.1:11434";

/// The server's executable name on this OS.
pub fn binary_name() -> &'static str {
    if cfg!(windows) {
        "llama-server.exe"
    } else {
        "llama-server"
    }
}

/// Arguments for serving `model` on 127.0.0.1:`port` with the chat
/// template's own tool-call format (`--jinja`).
pub fn server_args(model: &Path, port: u16) -> Vec<OsString> {
    let mut v: Vec<OsString> = vec!["-m".into(), model.as_os_str().to_os_string()];
    for a in [
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--jinja",
        "-c",
        &CONTEXT.to_string(),
        "--alias",
        ALIAS,
    ] {
        v.push(a.into());
    }
    v
}

/// The first file named `name` under `dir` (depth-first, at most 4 levels).
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    fn walk(d: &Path, name: &str, depth: usize) -> Option<PathBuf> {
        let direct = d.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if depth == 0 {
            return None;
        }
        let mut subs: Vec<PathBuf> = std::fs::read_dir(d)
            .ok()?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        subs.sort();
        subs.iter().find_map(|s| walk(s, name, depth - 1))
    }
    walk(dir, name, 4)
}

/// Unpack a verified runtime archive into `dest` with the system `tar`
/// (bsdtar on macOS and Windows reads zip too; it refuses `..` and
/// absolute member paths).
pub fn extract(archive: &Path, kind: Archive, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let flag = match kind {
        Archive::TarGz => "-xzf",
        Archive::Zip => "-xf",
    };
    let out = Command::new("tar")
        .arg(flag)
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("could not run tar: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "could not unpack {}: {}",
            archive.display(),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Where the runtime of `rt` is unpacked under `models_dir`.
pub fn runtime_dir(models_dir: &Path, rt: &RuntimeEntry) -> PathBuf {
    models_dir
        .join("runtime")
        .join(super::manifest::RUNTIME_BUILD)
        .join(format!("{}-{}", rt.os, rt.arch))
}

/// The installed `llama-server` under `models_dir`, if any.
pub fn installed_binary(models_dir: &Path, rt: &RuntimeEntry) -> Option<PathBuf> {
    find_file(&runtime_dir(models_dir, rt), binary_name())
}

/// A free TCP port on 127.0.0.1.
pub fn free_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    l.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

/// A running `llama-server`; dropping it stops the process.
pub struct LocalServer {
    child: Child,
    /// Its port on 127.0.0.1.
    pub port: u16,
    /// The model id it serves.
    pub model_id: String,
}

impl LocalServer {
    /// The OpenAI-compatible base URL.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}/v1", self.port)
    }

    /// Whether the process is still running.
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl std::fmt::Debug for LocalServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LocalServer(127.0.0.1:{}, {})", self.port, self.model_id)
    }
}

/// Start `binary` serving `model` and wait until `/health` says it is
/// loaded (blocking, up to `timeout`; call off the UI thread). Its output
/// goes to `log`.
pub fn start(
    binary: &Path,
    model: &Path,
    model_id: &str,
    log: &Path,
    timeout: Duration,
) -> Result<LocalServer, String> {
    let port = free_port()?;
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let child = Command::new(binary)
        .args(server_args(model, port))
        .current_dir(binary.parent().unwrap_or(Path::new(".")))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", binary.display()))?;
    let mut server = LocalServer {
        child,
        port,
        model_id: model_id.to_string(),
    };
    let deadline = Instant::now() + timeout;
    let url = format!("http://127.0.0.1:{port}/health");
    while Instant::now() < deadline {
        if !server.alive() {
            let tail = std::fs::read_to_string(log).unwrap_or_default();
            let tail: String = tail.lines().rev().take(4).collect::<Vec<_>>().join(" / ");
            return Err(format!("the local model stopped while loading ({tail})"));
        }
        if get_json(&url, Duration::from_secs(2)).is_ok_and(|(s, _)| s == 200) {
            return Ok(server);
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    Err("the local model took too long to load".into())
}

/// GET `url`: status and JSON body (`Null` when not JSON).
pub fn get_json(url: &str, timeout: Duration) -> Result<(u16, Value), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    let v = r.body_mut().read_json::<Value>().unwrap_or(Value::Null);
    Ok((status, v))
}

/// Model names in an Ollama `/api/tags` answer.
pub fn ollama_models(tags: &Value) -> Vec<String> {
    tags["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["name"].as_str().or(m["model"].as_str()))
        .map(str::to_string)
        .collect()
}

/// The Ollama model to chat with: a Qwen 3.x model first, then other
/// models known to call tools, never an embedding model.
pub fn pick_ollama_model(names: &[String]) -> Option<String> {
    let usable: Vec<&String> = names
        .iter()
        .filter(|n| !n.contains("embed") && !n.contains("bge") && !n.contains("minilm"))
        .collect();
    let rank = |n: &str| -> usize {
        let n = n.to_ascii_lowercase();
        [
            "qwen3.6", "qwen3.5", "qwen3", "gemma4", "qwen2.5", "mistral", "llama3", "gemma3",
        ]
        .iter()
        .position(|k| n.starts_with(k))
        .unwrap_or(usize::MAX)
    };
    usable
        .iter()
        .min_by_key(|n| rank(n))
        .filter(|n| rank(n) != usize::MAX)
        .map(|n| n.to_string())
}

/// The models of a running Ollama (`None` when none answers; blocking).
pub fn detect_ollama() -> Option<Vec<String>> {
    let (s, v) = get_json(&format!("{OLLAMA_URL}/api/tags"), Duration::from_secs(2)).ok()?;
    (s == 200).then(|| ollama_models(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn server_args_bind_loopback_with_jinja() {
        let a: Vec<String> = server_args(Path::new("/m/x.gguf"), 4242)
            .iter()
            .map(|s| s.to_string_lossy().to_string())
            .collect();
        assert_eq!(&a[..2], ["-m", "/m/x.gguf"]);
        let pos = |k: &str| a.iter().position(|x| x == k).unwrap();
        assert_eq!(a[pos("--host") + 1], "127.0.0.1");
        assert_eq!(a[pos("--port") + 1], "4242");
        assert_eq!(a[pos("--alias") + 1], ALIAS);
        assert!(a.contains(&"--jinja".to_string()));
    }

    #[test]
    fn finds_the_binary_in_a_nested_folder() {
        let d = std::env::temp_dir().join(format!("ferro-find-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let nested = d.join("llama-b1/bin");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join(binary_name()), b"x").unwrap();
        assert_eq!(
            find_file(&d, binary_name()),
            Some(nested.join(binary_name()))
        );
        assert_eq!(find_file(&d, "nothing"), None);
        assert_eq!(find_file(&d.join("missing"), binary_name()), None);
    }

    #[test]
    fn extract_unpacks_a_tar_gz() {
        let d = std::env::temp_dir().join(format!("ferro-untar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let src = d.join("src/llama-b1");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join(binary_name()), b"bin").unwrap();
        let archive = d.join("rt.tar.gz");
        let ok = Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(d.join("src"))
            .arg("llama-b1")
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        let out = d.join("out");
        extract(&archive, Archive::TarGz, &out).unwrap();
        assert!(find_file(&out, binary_name()).is_some());
        assert!(extract(&d.join("missing.tar.gz"), Archive::TarGz, &out).is_err());
    }

    #[test]
    fn ollama_model_choice() {
        let tags = json!({"models": [
            {"name": "nomic-embed-text:latest"},
            {"name": "llama3.1:8b"},
            {"name": "qwen3.5:9b"},
        ]});
        let names = ollama_models(&tags);
        assert_eq!(names.len(), 3);
        assert_eq!(pick_ollama_model(&names).as_deref(), Some("qwen3.5:9b"));
        assert_eq!(
            pick_ollama_model(&["phi3:mini".into(), "nomic-embed-text".into()]),
            None
        );
        assert!(ollama_models(&json!({})).is_empty());
    }

    #[test]
    fn a_missing_binary_fails_cleanly() {
        let d = std::env::temp_dir();
        let r = start(
            &d.join("surely-no-llama-server"),
            &d.join("m.gguf"),
            "x",
            &d.join(format!("ferro-llama-{}.log", std::process::id())),
            Duration::from_millis(10),
        );
        assert!(r.is_err());
    }
}

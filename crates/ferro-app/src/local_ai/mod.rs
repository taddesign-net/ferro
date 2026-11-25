//! Local AI (ADR 0010, third AI amendment): a small open model that runs
//! on this computer, offline and free. Nothing ships with the app: the
//! guided setup in the AI Console downloads the recommended model and the
//! pinned `llama-server` into `~/.ferro/models`, checks both against the
//! manifest's sha256, and runs the server as a child process. The chat
//! then talks to it like any OpenAI-compatible endpoint.

pub mod download;
pub mod manifest;
pub mod probe;
pub mod server;

use download::{DownloadError, Progress, Target};
use manifest::{ModelEntry, RuntimeEntry};
use std::path::{Path, PathBuf};

/// Where models and the runtime are stored: `~/.ferro/models` (or
/// `$FERRO_HOME/models`).
pub fn models_dir() -> Option<PathBuf> {
    ferro_tools::link::ferro_dir().map(|d| d.join("models"))
}

/// The path of `m`'s weights under `dir`.
pub fn model_path(dir: &Path, m: &ModelEntry) -> PathBuf {
    dir.join(m.file)
}

/// What an install is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallEvent {
    /// Downloading `what`: bytes done of total.
    Bytes {
        /// "model" or "runtime".
        what: &'static str,
        /// Bytes on disk.
        done: u64,
        /// File size.
        total: u64,
    },
    /// Checking a finished file's sha256.
    Verifying(&'static str),
    /// Unpacking the runtime.
    Unpacking,
}

/// Paths of an installed local AI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The GGUF weights.
    pub model: PathBuf,
    /// The `llama-server` executable.
    pub binary: PathBuf,
}

/// Whether `m` and `rt` are already installed under `dir`.
pub fn installed(dir: &Path, m: &ModelEntry, rt: &RuntimeEntry) -> Option<Installed> {
    let model = model_path(dir, m);
    if !download::is_installed(&model, m.size_bytes, m.sha256) {
        return None;
    }
    let binary = server::installed_binary(dir, rt)?;
    Some(Installed { model, binary })
}

/// Download (or resume) the runtime, then the model, into `dir`, verify
/// both and unpack the runtime (blocking; call off the UI thread). `on`
/// gets progress and returns false to pause.
pub fn install(
    dir: &Path,
    m: &ModelEntry,
    rt: &RuntimeEntry,
    free: Option<u64>,
    on: &mut dyn FnMut(InstallEvent) -> bool,
) -> Result<Installed, DownloadError> {
    let rt_dir = server::runtime_dir(dir, rt);
    let binary = match server::installed_binary(dir, rt) {
        Some(b) => b,
        None => {
            let ext = match rt.archive {
                manifest::Archive::TarGz => "tar.gz",
                manifest::Archive::Zip => "zip",
            };
            let archive = dir.join(format!("llama-{}.{ext}", manifest::RUNTIME_BUILD));
            let t = Target {
                url: rt.url,
                size: rt.size_bytes,
                sha256: rt.sha256,
                dest: &archive,
            };
            let room = free.map(|f| f.saturating_sub(m.size_bytes));
            download::download(download::fetch_for(rt.url).as_ref(), &t, room, &mut |p| {
                on(match p {
                    Progress::Bytes { done, total } => InstallEvent::Bytes {
                        what: "runtime",
                        done,
                        total,
                    },
                    Progress::Verifying => InstallEvent::Verifying("runtime"),
                })
            })?;
            on(InstallEvent::Unpacking);
            server::extract(&archive, rt.archive, &rt_dir).map_err(DownloadError::Io)?;
            download::remove(&archive);
            server::installed_binary(dir, rt).ok_or_else(|| {
                DownloadError::Io(format!(
                    "{} is missing from the runtime",
                    server::binary_name()
                ))
            })?
        }
    };
    let model = model_path(dir, m);
    let t = Target {
        url: m.url,
        size: m.size_bytes,
        sha256: m.sha256,
        dest: &model,
    };
    download::download(download::fetch_for(m.url).as_ref(), &t, free, &mut |p| {
        on(match p {
            Progress::Bytes { done, total } => InstallEvent::Bytes {
                what: "model",
                done,
                total,
            },
            Progress::Verifying => InstallEvent::Verifying("model"),
        })
    })?;
    Ok(Installed { model, binary })
}

#[cfg(test)]
mod tests {
    use super::*;
    use manifest::Archive;

    /// The whole install from `file://` sources: a runtime archive made
    /// here and a fake model, with their real sha256 in a test manifest.
    #[test]
    fn install_from_file_sources() {
        let d = std::env::temp_dir().join(format!("ferro-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let src = d.join("src/llama-b0");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join(server::binary_name()), b"#!/bin/sh\n").unwrap();
        let archive = d.join("rt.tar.gz");
        let tar_ok = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(d.join("src"))
            .arg("llama-b0")
            .status()
            .is_ok_and(|s| s.success());
        if !tar_ok {
            return;
        }
        let weights = d.join("w.gguf");
        std::fs::write(&weights, vec![7u8; 4096]).unwrap();
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        let rt = RuntimeEntry {
            os: "any",
            arch: "any",
            url: leak(format!("file://{}", archive.display())),
            size_bytes: archive.metadata().unwrap().len(),
            sha256: leak(download::sha256_file(&archive).unwrap()),
            archive: Archive::TarGz,
        };
        let m = ModelEntry {
            id: "test",
            label: "Test",
            file: "test.gguf",
            url: leak(format!("file://{}", weights.display())),
            size_bytes: 4096,
            sha256: leak(download::sha256_file(&weights).unwrap()),
            licence: "MIT",
            min_memory: 0,
        };
        let dir = d.join("models");
        assert_eq!(installed(&dir, &m, &rt), None);
        let mut events = Vec::new();
        let got = install(&dir, &m, &rt, None, &mut |e| {
            events.push(e);
            true
        })
        .unwrap();
        assert!(got.binary.ends_with(server::binary_name()));
        assert_eq!(got.model, dir.join("test.gguf"));
        assert!(events.contains(&InstallEvent::Unpacking));
        assert!(events.contains(&InstallEvent::Verifying("model")));
        assert_eq!(installed(&dir, &m, &rt), Some(got));
        // The archive is removed after unpacking.
        assert!(!dir
            .join(format!("llama-{}.tar.gz", manifest::RUNTIME_BUILD))
            .exists());
    }

    /// The whole local AI route on this computer, with real downloads:
    /// pinned runtime and model (sha256 checked) into `$FERRO_HOME/models`,
    /// `llama-server` started, then one chat turn whose tool calls run on a
    /// Ferro session through the same `ferro_tools::call` the app uses.
    /// Needs the network and `FERRO_E2E_LOCAL` (a manifest id; the 2B is
    /// 1.3 GB) with `FERRO_HOME` pointing at a scratch folder:
    /// `FERRO_HOME=/tmp/x FERRO_E2E_LOCAL=qwen3.5-2b-q4km cargo test -p ferro-app local_ai_end_to_end -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn local_ai_end_to_end() {
        use crate::ai::{AiSettings, ChatEvent, UserTurn};
        use ferro_core::ops::{ExecContext, SequentialIds};
        use ferro_core::{Document, Session};
        use serde_json::Value;
        let (Some(id), Some(_)) = (
            std::env::var("FERRO_E2E_LOCAL").ok(),
            std::env::var_os("FERRO_HOME"),
        ) else {
            eprintln!("FERRO_E2E_LOCAL / FERRO_HOME not set: skipped");
            return;
        };
        let m = manifest::model(&id).expect("a manifest id");
        let rt = manifest::this_runtime().expect("a runtime for this computer");
        let dir = models_dir().unwrap();
        let t = std::time::Instant::now();
        let mut last = String::new();
        let got = install(
            &dir,
            m,
            rt,
            dir.parent().and_then(probe::free_space),
            &mut |e| {
                let s = match &e {
                    InstallEvent::Bytes { what, total, .. } => {
                        format!("download {what} ({total} bytes)")
                    }
                    other => format!("{other:?}"),
                };
                if s != last {
                    eprintln!("[{:>5.1}s] {s}", t.elapsed().as_secs_f32());
                    last = s;
                }
                true
            },
        )
        .expect("install");
        eprintln!("[{:>5.1}s] installed {:?}", t.elapsed().as_secs_f32(), got);
        let server = server::start(
            &got.binary,
            &got.model,
            m.id,
            &dir.join("llama-server.log"),
            std::time::Duration::from_secs(300),
        )
        .expect("llama-server starts");
        eprintln!(
            "[{:>5.1}s] llama-server up at {}",
            t.elapsed().as_secs_f32(),
            server.base_url()
        );
        let mut cfg = AiSettings::local(m.id);
        cfg.base_url = server.base_url();
        let pong = crate::ai::ping(&cfg, &crate::ai::http_post).expect("ping");
        eprintln!("ping -> {pong:?}");
        let session = std::cell::RefCell::new(Session::new(
            Document::new("E2E"),
            Box::new(SequentialIds::new(1)),
        ));
        let exec = |name: &str, args: &Value| -> Result<Value, Value> {
            let ctx = ExecContext {
                actor: ferro_core::ops::Actor::agent(crate::ui::ai::CHAT_AGENT, m.id),
                prompt: None,
                timestamp_ms: 0,
            };
            ferro_tools::call(&mut session.borrow_mut(), &ctx, name, args).unwrap_or_else(|| {
                Err(serde_json::json!({"error": format!("unknown tool: {name}")}))
            })
        };
        let prompt = "Create a level at elevation 3000 mm.";
        eprintln!("user: {prompt}");
        let mut history = Vec::new();
        let mut tools_ok = Vec::new();
        crate::ai::run_turn(
            &cfg,
            &mut history,
            &UserTurn::text(prompt),
            &crate::ai::http_post,
            &exec,
            &mut |e| match e {
                ChatEvent::ToolStart { name, args } => eprintln!("tool call: {name} {args}"),
                ChatEvent::Tool {
                    name, ok, result, ..
                } => {
                    eprintln!("tool result: {name} ok={ok} {result}");
                    if ok {
                        tools_ok.push(name);
                    }
                }
                ChatEvent::Assistant(t) => eprintln!("assistant: {t}"),
                _ => {}
            },
        )
        .expect("the turn finishes");
        eprintln!("[{:>5.1}s] done", t.elapsed().as_secs_f32());
        assert!(
            tools_ok.iter().any(|n| n == "create_level"),
            "a create_level call ran: {tools_ok:?}"
        );
        let levels = session
            .borrow()
            .doc()
            .elements()
            .filter(|e| e.category == ferro_core::model::Category::Levels)
            .count();
        assert!(levels >= 1, "the session has the new level");
        // The owner's first request: a wall, in English and in Vietnamese,
        // each a new conversation (as after "New chat") on the fixture the
        // UI scripts open (one level, "Ground").
        // Opening a .fro writes to it: open a copy.
        let fixture = dir.join("e2e-empty.fro");
        std::fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../qa/ui/fixtures/empty.fro"),
            &fixture,
        )
        .expect("copy qa/ui/fixtures/empty.fro");
        let walls = |s: &Session| {
            s.doc()
                .elements()
                .filter(|e| matches!(e.body, ferro_core::model::ElementBody::Wall(_)))
                .count()
        };
        // `FERRO_E2E_TRIES` repeats each request (sampling varies).
        let tries: usize = std::env::var("FERRO_E2E_TRIES")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let mut failed = Vec::new();
        for prompt in ["create a 5 m wall", "Tạo tường 5 m"] {
            for _ in 0..tries {
                let (doc, _) = ferro_io::load_fro(&fixture).expect("qa/ui/fixtures/empty.fro");
                *session.borrow_mut() = Session::new(doc, Box::new(SequentialIds::new(100)));
                eprintln!("user: {prompt}");
                let mut history = Vec::new();
                let r = crate::ai::run_turn(
                    &cfg,
                    &mut history,
                    &UserTurn::text(prompt),
                    &crate::ai::http_post,
                    &exec,
                    &mut |e| match e {
                        ChatEvent::ToolStart { name, args } => {
                            eprintln!("tool call: {name} {args}")
                        }
                        ChatEvent::Tool {
                            name, ok, result, ..
                        } => eprintln!("tool result: {name} ok={ok} {result}"),
                        ChatEvent::Assistant(t) => eprintln!("assistant: {t}"),
                        _ => {}
                    },
                );
                let n = walls(&session.borrow());
                eprintln!("[{:>5.1}s] {r:?}, {n} wall(s)", t.elapsed().as_secs_f32());
                if n != 1 {
                    failed.push(prompt);
                }
            }
        }
        assert!(failed.is_empty(), "no single wall for {failed:?}");
    }
}

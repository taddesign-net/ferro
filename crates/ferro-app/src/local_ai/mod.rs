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
}

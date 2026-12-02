//! The local AI manifest: the models and the `llama-server` builds Ferro
//! offers to download, each pinned to one immutable URL with its size and
//! sha256 (ADR 0010, third AI amendment). A file that does not match is
//! never loaded.

/// One downloadable model (GGUF weights).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelEntry {
    /// Stable id, stored in settings (never renamed once released).
    pub id: &'static str,
    /// Name shown to the user.
    pub label: &'static str,
    /// File name under the models folder.
    pub file: &'static str,
    /// Download URL, pinned to a repository commit.
    pub url: &'static str,
    /// Exact size, bytes.
    pub size_bytes: u64,
    /// Lower-case hex sha256 of the file.
    pub sha256: &'static str,
    /// Licence (SPDX).
    pub licence: &'static str,
    /// Memory it needs to run well (GPU, unified or RAM), bytes.
    pub min_memory: u64,
}

/// One gigabyte (10^9 bytes, as download sizes are shown).
pub const GB: u64 = 1_000_000_000;

/// Qwen3.5 9B instruct, Q4_K_M: the default on machines with a GPU or
/// unified memory of at least 7 GB.
pub const QWEN35_9B: ModelEntry = ModelEntry {
    id: "qwen3.5-9b-q4km",
    label: "Qwen3.5 9B",
    file: "Qwen3.5-9B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5/Qwen3.5-9B-Q4_K_M.gguf",
    size_bytes: 5_680_522_464,
    sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
    licence: "Apache-2.0",
    min_memory: 7 * GB,
};

/// Qwen3.5 4B instruct, Q4_K_M: CPU-only machines and less memory.
pub const QWEN35_4B: ModelEntry = ModelEntry {
    id: "qwen3.5-4b-q4km",
    label: "Qwen3.5 4B",
    file: "Qwen3.5-4B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf",
    size_bytes: 2_740_937_888,
    sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
    licence: "Apache-2.0",
    min_memory: 4 * GB,
};

/// Qwen3.5 2B instruct, Q4_K_M: the emergency tier (weak at tool use).
pub const QWEN35_2B: ModelEntry = ModelEntry {
    id: "qwen3.5-2b-q4km",
    label: "Qwen3.5 2B",
    file: "Qwen3.5-2B-Q4_K_M.gguf",
    url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/f6d5376be1edb4d416d56da11e5397a961aca8ae/Qwen3.5-2B-Q4_K_M.gguf",
    size_bytes: 1_280_835_840,
    sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
    licence: "Apache-2.0",
    min_memory: 3 * GB,
};

/// Every model, strongest first.
pub const MODELS: [ModelEntry; 3] = [QWEN35_9B, QWEN35_4B, QWEN35_2B];

/// The model with `id`.
pub fn model(id: &str) -> Option<&'static ModelEntry> {
    MODELS.iter().find(|m| m.id == id)
}

/// How a runtime archive is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    /// `.tar.gz` (macOS, Linux).
    TarGz,
    /// `.zip` (Windows).
    Zip,
}

/// One prebuilt `llama-server` (llama.cpp, MIT) for an OS and CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeEntry {
    /// `std::env::consts::OS` value it runs on.
    pub os: &'static str,
    /// `std::env::consts::ARCH` value it runs on.
    pub arch: &'static str,
    /// Download URL (a GitHub release asset of one pinned build).
    pub url: &'static str,
    /// Exact size, bytes.
    pub size_bytes: u64,
    /// Lower-case hex sha256 of the archive.
    pub sha256: &'static str,
    /// How it is packed.
    pub archive: Archive,
}

/// The pinned llama.cpp build.
pub const RUNTIME_BUILD: &str = "b12676";

/// The `llama-server` builds, one per supported OS and CPU.
pub const RUNTIMES: [RuntimeEntry; 6] = [
    RuntimeEntry {
        os: "macos",
        arch: "aarch64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-macos-arm64.tar.gz",
        size_bytes: 16_820_228,
        sha256: "a222d1ba06a3f0215fa7d22f372af6ba74c5b4cfca5f6b2aa6974c7b63017b59",
        archive: Archive::TarGz,
    },
    RuntimeEntry {
        os: "macos",
        arch: "x86_64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-macos-x64.tar.gz",
        size_bytes: 12_540_396,
        sha256: "10f36c786606e874f7440a87b48716dbd19f4bc6670e7dcd005e43c61977e6ef",
        archive: Archive::TarGz,
    },
    RuntimeEntry {
        os: "linux",
        arch: "x86_64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-ubuntu-vulkan-x64.tar.gz",
        size_bytes: 37_066_771,
        sha256: "cd355471644b3e905f7fc678a230ec60f93cb0c39b3947dc696c9a449bbc007e",
        archive: Archive::TarGz,
    },
    RuntimeEntry {
        os: "linux",
        arch: "aarch64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-ubuntu-vulkan-arm64.tar.gz",
        size_bytes: 30_053_891,
        sha256: "8deadf4b99e84fc302d4cf16b20a9080d7b779deb4e543b7bc0e1d7f933b97d1",
        archive: Archive::TarGz,
    },
    RuntimeEntry {
        os: "windows",
        arch: "x86_64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-win-vulkan-x64.zip",
        size_bytes: 39_065_358,
        sha256: "4a0732dd3b68ea1d7346fde885253a315c0c5eb7279da897d936892e0f709108",
        archive: Archive::Zip,
    },
    RuntimeEntry {
        os: "windows",
        arch: "aarch64",
        url: "https://github.com/ggml-org/llama.cpp/releases/download/b12676/llama-b12676-bin-win-cpu-arm64.zip",
        size_bytes: 13_284_591,
        sha256: "272cce4ec53aff079cc32d0362932684b444b08d9f9e34924b9f7ebcae680b9d",
        archive: Archive::Zip,
    },
];

/// The runtime for `os` / `arch` (`std::env::consts` values).
pub fn runtime_for(os: &str, arch: &str) -> Option<&'static RuntimeEntry> {
    RUNTIMES.iter().find(|r| r.os == os && r.arch == arch)
}

/// The runtime for this computer.
pub fn this_runtime() -> Option<&'static RuntimeEntry> {
    runtime_for(std::env::consts::OS, std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_entries_are_pinned_and_well_formed() {
        let mut ids = std::collections::HashSet::new();
        for m in MODELS {
            assert!(ids.insert(m.id), "duplicate id {}", m.id);
            assert_eq!(m.sha256.len(), 64);
            assert!(m
                .sha256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(m.url.starts_with("https://huggingface.co/"));
            assert!(!m.url.contains("/resolve/main/"), "{} is not pinned", m.id);
            assert!(m.url.ends_with(m.file));
        }
        for r in RUNTIMES {
            assert_eq!(r.sha256.len(), 64);
            assert!(r.url.contains(RUNTIME_BUILD));
            assert_eq!(r.url.ends_with(".zip"), r.archive == Archive::Zip);
        }
        assert_eq!(model("qwen3.5-4b-q4km"), Some(&QWEN35_4B));
        assert_eq!(model("nope"), None);
        assert!(runtime_for("macos", "aarch64").is_some());
        assert!(runtime_for("plan9", "mips").is_none());
    }
}

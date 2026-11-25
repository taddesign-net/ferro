//! What this computer can run: memory, GPU memory, free disk space, and
//! the model to recommend for it. The probes read the system; the choice
//! ([`recommend`]) is a pure function of what they found.

use super::manifest::{ModelEntry, GB, QWEN35_2B, QWEN35_4B, QWEN35_9B};
use std::path::Path;

/// What the probes found. `None` means unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Hardware {
    /// Total RAM, bytes.
    pub ram: Option<u64>,
    /// Memory a GPU can use for the model, bytes: dedicated VRAM, or the
    /// share of unified memory on Apple Silicon.
    pub gpu: Option<u64>,
    /// Free space where models are stored, bytes.
    pub disk_free: Option<u64>,
}

/// The model to offer, or why none fits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recommendation {
    /// Download this model; `warning` explains a weak fit.
    Model {
        /// The model.
        model: &'static ModelEntry,
        /// Shown under the download button when the fit is weak.
        warning: Option<String>,
    },
    /// No model runs acceptably here; the message says what to use instead.
    TooWeak(String),
}

/// Share of unified memory a model may use on Apple Silicon.
const UNIFIED_SHARE: f64 = 0.70;

/// RAM from which the 9B is the default even without a GPU, bytes.
pub const CPU_9B_RAM: u64 = 16 * GB;

/// The model for `hw`: the 9B is the default, with at least 7 GB of GPU or
/// unified memory, or [`CPU_9B_RAM`] of RAM (then with a "slow on the
/// processor" note); else 4B with 4 GB of GPU memory or 8 GB of RAM, else
/// 2B (6 GB of RAM) with a warning, else none. Unknown memory picks 4B.
pub fn recommend(hw: &Hardware) -> Recommendation {
    let gpu = hw.gpu.unwrap_or(0);
    if gpu >= QWEN35_9B.min_memory {
        return Recommendation::Model {
            model: &QWEN35_9B,
            warning: None,
        };
    }
    if hw.ram.is_some_and(|r| r >= CPU_9B_RAM) {
        return Recommendation::Model {
            model: &QWEN35_9B,
            warning: Some(
                "No GPU was found, so answers come from the processor and may take a while. Pick Qwen3.5 4B under Advanced for faster answers."
                    .into(),
            ),
        };
    }
    let mem = gpu.max(hw.ram.unwrap_or(QWEN35_4B.min_memory * 2));
    if mem >= QWEN35_4B.min_memory * 2 || gpu >= QWEN35_4B.min_memory {
        let warning = (gpu < QWEN35_4B.min_memory).then(|| {
            "No GPU was found, so answers come from the processor and may take a while.".to_string()
        });
        return Recommendation::Model {
            model: &QWEN35_4B,
            warning,
        };
    }
    if mem >= QWEN35_2B.min_memory * 2 {
        return Recommendation::Model {
            model: &QWEN35_2B,
            warning: Some(
                "This computer has little memory, so Ferro offers its smallest model. It answers questions but often gets modelling commands wrong."
                    .into(),
            ),
        };
    }
    Recommendation::TooWeak(format!(
        "This computer has {} of memory; a local model needs at least {}. Use Claude, ChatGPT or an API key instead: they run in the cloud.",
        size_text(mem),
        size_text(QWEN35_2B.min_memory * 2)
    ))
}

/// Whether `need` bytes fit in `free` with a 1 GB margin (unknown fits).
pub fn fits_on_disk(free: Option<u64>, need: u64) -> bool {
    free.is_none_or(|f| f >= need.saturating_add(GB))
}

/// Bytes as "5.7 GB" / "320 MB".
pub fn size_text(bytes: u64) -> String {
    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else {
        format!("{} MB", bytes / 1_000_000)
    }
}

/// Probe this computer (blocking: runs `nvidia-smi` when present; call
/// off the UI thread). `models_dir` is where downloads would go.
pub fn probe(models_dir: &Path) -> Hardware {
    let ram = total_ram();
    let gpu = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        ram.map(|r| (r as f64 * UNIFIED_SHARE) as u64)
    } else {
        nvidia_vram()
    };
    let mut dir = models_dir.to_path_buf();
    while !dir.exists() {
        if !dir.pop() {
            break;
        }
    }
    Hardware {
        ram,
        gpu,
        disk_free: free_space(&dir),
    }
}

#[cfg(target_os = "macos")]
fn total_ram() -> Option<u64> {
    let mut v: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    let name = c"hw.memsize";
    // SAFETY: `name` is NUL-terminated, `v` and `len` describe a valid u64 buffer.
    let r = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&mut v as *mut u64).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    (r == 0 && v > 0).then_some(v)
}

#[cfg(target_os = "linux")]
fn total_ram() -> Option<u64> {
    let t = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_meminfo_total(&t)
}

#[cfg(windows)]
fn total_ram() -> Option<u64> {
    let out = std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_windows_ram(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn total_ram() -> Option<u64> {
    None
}

/// Bytes printed by `(Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory`.
#[cfg(any(windows, test))]
pub fn parse_windows_ram(out: &str) -> Option<u64> {
    out.lines()
        .find_map(|l| l.trim().parse::<u64>().ok())
        .filter(|&b| b > 0)
}

/// `MemTotal` of a `/proc/meminfo` text, bytes.
#[cfg(any(target_os = "linux", test))]
pub fn parse_meminfo_total(t: &str) -> Option<u64> {
    let line = t.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

/// The largest GPU's memory from `nvidia-smi` output in MiB, bytes.
pub fn parse_nvidia_smi(out: &str) -> Option<u64> {
    out.lines()
        .filter_map(|l| l.trim().parse::<u64>().ok())
        .max()
        .map(|mib| mib * 1024 * 1024)
}

fn nvidia_vram() -> Option<u64> {
    let out = std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    parse_nvidia_smi(&String::from_utf8_lossy(&out.stdout))
}

/// Free space on the volume holding `dir`, bytes (`None` when unknown).
#[cfg(unix)]
pub fn free_space(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: an all-zero statvfs is a valid out-parameter for statvfs.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is NUL-terminated and `s` is a valid statvfs to fill.
    let r = unsafe { libc::statvfs(c.as_ptr(), &mut s) };
    #[allow(clippy::unnecessary_cast)]
    (r == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
}

/// Free space on the volume holding `dir`, bytes (`None` when unknown).
#[cfg(not(unix))]
pub fn free_space(_dir: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hw(ram_gb: Option<u64>, gpu_gb: Option<u64>) -> Hardware {
        Hardware {
            ram: ram_gb.map(|g| g * GB),
            gpu: gpu_gb.map(|g| g * GB),
            disk_free: None,
        }
    }

    fn pick(h: Hardware) -> &'static str {
        match recommend(&h) {
            Recommendation::Model { model, .. } => model.id,
            Recommendation::TooWeak(_) => "none",
        }
    }

    #[test]
    fn recommendation_follows_memory() {
        // 16 GB Apple Silicon (11 GB usable), 8 GB NVIDIA: the 9B.
        assert_eq!(pick(hw(Some(16), Some(11))), QWEN35_9B.id);
        assert_eq!(pick(hw(Some(16), Some(8))), QWEN35_9B.id);
        // Tolerance edge: exactly 7 GB is enough, just under is not.
        assert_eq!(pick(hw(Some(16), Some(7))), QWEN35_9B.id);
        let just_under = Hardware {
            gpu: Some(7 * GB - 1),
            ..hw(Some(15), None)
        };
        assert_eq!(pick(just_under), QWEN35_4B.id);
        // CPU-only 16 GB: still the 9B (the default), with a warning.
        assert!(matches!(
            recommend(&hw(Some(16), None)),
            Recommendation::Model { model, warning: Some(_) } if model.id == QWEN35_9B.id
        ));
        // Tolerance edge: just under 16 GB of RAM falls back to the 4B.
        let ram_under = Hardware {
            ram: Some(CPU_9B_RAM - 1),
            ..hw(None, None)
        };
        assert!(matches!(
            recommend(&ram_under),
            Recommendation::Model { model, warning: Some(_) } if model.id == QWEN35_4B.id
        ));
        // A 4 GB GPU runs the 4B without the CPU warning.
        assert!(matches!(
            recommend(&hw(Some(8), Some(4))),
            Recommendation::Model { model, warning: None } if model.id == QWEN35_4B.id
        ));
        // 6 GB RAM: the 2B with a warning; 4 GB: too weak.
        assert_eq!(pick(hw(Some(6), None)), QWEN35_2B.id);
        assert_eq!(pick(hw(Some(4), None)), "none");
        assert_eq!(pick(hw(Some(0), None)), "none");
        // Unknown memory: the 4B.
        assert_eq!(pick(hw(None, None)), QWEN35_4B.id);
    }

    #[test]
    fn parsers_and_sizes() {
        assert_eq!(
            parse_meminfo_total("MemTotal:       16314508 kB\nMemFree: 1 kB\n"),
            Some(16314508 * 1024)
        );
        assert_eq!(parse_meminfo_total("garbage"), None);
        assert_eq!(parse_nvidia_smi("8192\n24576\n"), Some(24576 * 1024 * 1024));
        assert_eq!(parse_nvidia_smi("No devices were found"), None);
        assert_eq!(parse_windows_ram("17179869184\r\n"), Some(17_179_869_184));
        assert_eq!(parse_windows_ram("\r\n"), None);
        assert_eq!(parse_windows_ram("0"), None);
        assert_eq!(size_text(5_680_522_464), "5.7 GB");
        assert_eq!(size_text(16_820_228), "16 MB");
        assert!(fits_on_disk(None, 10 * GB));
        assert!(fits_on_disk(Some(7 * GB), 6 * GB));
        assert!(!fits_on_disk(Some(7 * GB - 1), 6 * GB));
    }

    #[test]
    fn probe_runs_on_this_machine() {
        let h = probe(&std::env::temp_dir().join("ferro-probe-missing/models"));
        if cfg!(unix) {
            assert!(h.disk_free.is_some());
        }
    }
}

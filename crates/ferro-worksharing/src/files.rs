use crate::unreachable;
use ferro_core::ops::Failure;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Seconds since the Unix epoch on this machine's clock.
pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Prefix of temp files; readers skip names that start with it.
pub(crate) const TEMP_PREFIX: &str = ".tmp-";

/// A unique temp path in `dir`, ending in `ext`.
pub(crate) fn temp_path(dir: &Path, ext: &str) -> PathBuf {
    dir.join(format!("{TEMP_PREFIX}{}.{ext}", uuid::Uuid::now_v7()))
}

fn write_synced(path: &Path, bytes: &[u8], exclusive: bool) -> std::io::Result<()> {
    let mut opts = OpenOptions::new();
    opts.write(true);
    if exclusive {
        opts.create_new(true);
    } else {
        opts.create(true).truncate(true);
    }
    let mut f = opts.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Replace `path` with `bytes`: write a temp file next to it, then rename.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let tmp = temp_path(dir, "part");
    let res = write_synced(&tmp, bytes, true).and_then(|()| fs::rename(&tmp, path));
    if let Err(e) = res {
        let _ = fs::remove_file(&tmp);
        return Err(unreachable(path, e));
    }
    sync_dir(dir);
    Ok(())
}

/// Create `path` with `bytes` only if it does not exist: `Ok(false)` when it does.
pub(crate) fn create_exclusive(path: &Path, bytes: &[u8]) -> Result<bool, Failure> {
    match write_synced(path, bytes, true) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => {
            let _ = fs::remove_file(path);
            Err(unreachable(path, e))
        }
    }
}

/// Read a file; `Ok(None)` when it does not exist.
pub(crate) fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, Failure> {
    match fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(unreachable(path, e)),
    }
}

/// Names of the entries of `dir` ending in `.{ext}`, temp files left out.
pub(crate) fn list(dir: &Path, ext: &str) -> Result<Vec<String>, Failure> {
    let suffix = format!(".{ext}");
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| unreachable(dir, e))? {
        let entry = entry.map_err(|e| unreachable(dir, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with(TEMP_PREFIX) && name.ends_with(&suffix) {
            out.push(name[..name.len() - suffix.len()].to_string());
        }
    }
    out.sort();
    Ok(out)
}

// A rename is only durable once its folder is synced; Windows cannot open folders.
fn sync_dir(dir: &Path) {
    if cfg!(unix) {
        if let Ok(d) = File::open(dir) {
            let _ = d.sync_all();
        }
    }
}

use crate::files::{create_exclusive, read_optional, unix_now};
use crate::ownership::Owner;
use crate::{failure, unreachable, CENTRAL_BUSY, INVALID_CENTRAL};
use ferro_core::ops::Failure;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Age after which a `sync.lock` is taken to be left by a killed sync, in seconds.
pub const SYNC_LOCK_STALE: u64 = 600;

const POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SyncLockFile {
    owner: Owner,
    token: String,
    since: u64,
}

/// Holding `sync.lock` of a central; dropping it releases the file.
#[derive(Debug)]
pub struct SyncGuard {
    path: PathBuf,
    token: String,
    owner: Owner,
}

impl SyncGuard {
    /// Take `sync.lock` in `root`, waiting up to `wait`, else `central_busy`.
    pub(crate) fn acquire(
        root: &Path,
        owner: &Owner,
        wait: Duration,
    ) -> Result<SyncGuard, Failure> {
        let path = root.join("sync.lock");
        let token = uuid::Uuid::now_v7().to_string();
        let deadline = Instant::now() + wait;
        loop {
            let file = SyncLockFile {
                owner: owner.clone(),
                token: token.clone(),
                since: unix_now(),
            };
            let bytes =
                serde_json::to_vec(&file).map_err(|e| failure(INVALID_CENTRAL, e.to_string()))?;
            if create_exclusive(&path, &bytes)? {
                return Ok(SyncGuard {
                    path,
                    token,
                    owner: owner.clone(),
                });
            }
            let held = read_optional(&path)?;
            let holder = held
                .as_deref()
                .and_then(|b| serde_json::from_slice::<SyncLockFile>(b).ok());
            let since = match &holder {
                Some(h) => Some(h.since),
                None => modified_secs(&path),
            };
            if since.is_some_and(|t| unix_now().saturating_sub(t) > SYNC_LOCK_STALE) {
                break_stale(&path, holder.as_ref().map(|h| h.token.as_str()))?;
                continue;
            }
            if Instant::now() >= deadline {
                let who = holder.map_or("another sync".to_string(), |h| h.owner.to_string());
                return Err(failure(
                    CENTRAL_BUSY,
                    format!("{} is held by {who}; try again shortly", path.display()),
                ));
            }
            std::thread::sleep(POLL);
        }
    }

    /// The owner holding the lock.
    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// Whether this guard still holds `sync.lock` (it can be broken once stale).
    pub fn is_held(&self) -> bool {
        self.holder_token().as_deref() == Some(self.token.as_str())
    }

    fn holder_token(&self) -> Option<String> {
        let bytes = fs::read(&self.path).ok()?;
        serde_json::from_slice::<SyncLockFile>(&bytes)
            .ok()
            .map(|h| h.token)
    }

    pub(crate) fn root(&self) -> &Path {
        self.path.parent().unwrap_or(Path::new("."))
    }
}

impl Drop for SyncGuard {
    fn drop(&mut self) {
        if self.is_held() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn modified_secs(path: &Path) -> Option<u64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    t.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

// Move the stale file aside under a unique name, so only one breaker removes it.
fn break_stale(path: &Path, token: Option<&str>) -> Result<(), Failure> {
    let current = read_optional(path)?
        .and_then(|b| serde_json::from_slice::<SyncLockFile>(&b).ok())
        .map(|h| h.token);
    if current.as_deref() != token {
        return Ok(());
    }
    let aside = path.with_file_name(format!("sync.lock.stale-{}", uuid::Uuid::now_v7()));
    match fs::rename(path, &aside) {
        Ok(()) => {
            let _ = fs::remove_file(&aside);
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(unreachable(path, e)),
    }
}

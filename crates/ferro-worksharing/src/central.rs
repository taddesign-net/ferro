use crate::change_set::ChangeSet;
use crate::files::{create_exclusive, list, read_optional, temp_path, unix_now, write_atomic};
use crate::ownership::{Owner, OwnershipKey, OwnershipRecord};
use crate::share::check_share;
use crate::sync_lock::{SyncGuard, SYNC_LOCK_STALE};
use crate::{failure, unreachable, CENTRAL_BUSY, INVALID_CENTRAL, OWNED_BY_OTHER};
use ferro_core::model::{Document, Uid};
use ferro_core::ops::Failure;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `format` key of `central.json`.
pub const CENTRAL_FORMAT: &str = "ferro-central";
/// Central folder format this crate writes; version 1 is still read.
pub const CENTRAL_FORMAT_VERSION: u32 = 2;
/// `retain_compactions` of a new central (ADR 0020 §13.1).
pub const DEFAULT_RETAIN_COMPACTIONS: u32 = 10;

const FOLDERS: [&str; 4] = ["base", "changes", "locks", "requests"];

/// How edits are guarded (ADR 0020 §3.8); a folder central is always strict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnershipMode {
    Strict,
}

/// The contents of `central.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CentralInfo {
    pub format: String,
    pub format_version: u32,
    pub project: Uid,
    pub ownership_mode: OwnershipMode,
    /// Seq of the newest base snapshot, `base/<base_seq>.fro`.
    pub base_seq: u64,
    /// Archive generations `compact_central` keeps; `None` keeps all.
    #[serde(default)]
    pub retain_compactions: Option<u32>,
    /// Newest change set seq whose file was deleted from the archive.
    #[serde(default)]
    pub removed_through: Option<u64>,
}

/// A central folder `<project>.ferro-central/` on a file share (ADR 0020 §4.1).
#[derive(Debug, Clone)]
pub struct Central {
    root: PathBuf,
}

/// What [`Central::compact`] archived.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Compacted {
    /// The base the central builds on; everything before it is archived.
    pub base_seq: u64,
    /// Seqs of the change sets moved to `archive/changes/`.
    pub change_sets: Vec<u64>,
    /// Seqs of the bases moved to `archive/base/`.
    pub bases: Vec<u64>,
    /// What was deleted from `archive/` beyond `retain_compactions`.
    pub removed: Removed,
}

/// Seqs of the archived change sets and bases a compaction deleted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Removed {
    /// Deleted `archive/changes/<seq>.json`.
    pub change_sets: Vec<u64>,
    /// Deleted `archive/base/<seq>.fro`.
    pub bases: Vec<u64>,
}

/// What [`Central::read_after`] read.
#[derive(Debug, Clone)]
pub struct ReadSets {
    /// The change sets in order, up to `blocked`.
    pub sets: Vec<ChangeSet>,
    /// The seq of a fresh claim the reading stopped at: a sync still
    /// writing, or one that died less than a stale period ago.
    pub blocked: Option<u64>,
}

impl Central {
    /// Make a new central at `root` (absent or empty) with `base` as
    /// `base/0.fro`, keeping [`DEFAULT_RETAIN_COMPACTIONS`] generations.
    pub fn create(root: &Path, project: Uid, base: &Document) -> Result<Central, Failure> {
        Self::create_retaining(root, project, base, Some(DEFAULT_RETAIN_COMPACTIONS))
    }

    /// [`Central::create`] keeping `retain_compactions` archive generations
    /// (`None`: all).
    pub fn create_retaining(
        root: &Path,
        project: Uid,
        base: &Document,
        retain_compactions: Option<u32>,
    ) -> Result<Central, Failure> {
        if let Ok(mut entries) = fs::read_dir(root) {
            if entries.next().is_some() {
                return Err(failure(
                    INVALID_CENTRAL,
                    format!("{} exists and is not empty", root.display()),
                ));
            }
        }
        fs::create_dir_all(root).map_err(|e| unreachable(root, e))?;
        check_share(root)?;
        for f in FOLDERS {
            let dir = root.join(f);
            fs::create_dir_all(&dir).map_err(|e| unreachable(&dir, e))?;
        }
        let central = Central {
            root: root.to_path_buf(),
        };
        central.save_base(0, base)?;
        let info = CentralInfo {
            format: CENTRAL_FORMAT.into(),
            format_version: CENTRAL_FORMAT_VERSION,
            project,
            ownership_mode: OwnershipMode::Strict,
            base_seq: 0,
            retain_compactions,
            removed_through: None,
        };
        central.save_info(&info)?;
        Ok(central)
    }

    /// Open the central at `root`, checking the share and `central.json`.
    pub fn open(root: &Path) -> Result<Central, Failure> {
        if !root.is_dir() {
            return Err(unreachable(root, std::io::ErrorKind::NotFound.into()));
        }
        check_share(root)?;
        let central = Central {
            root: root.to_path_buf(),
        };
        central.info()?;
        for f in FOLDERS {
            if !root.join(f).is_dir() {
                return Err(failure(
                    INVALID_CENTRAL,
                    format!("{} has no {f}/", root.display()),
                ));
            }
        }
        Ok(central)
    }

    /// The central's folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Read and check `central.json`.
    pub fn info(&self) -> Result<CentralInfo, Failure> {
        let path = self.root.join("central.json");
        let Some(bytes) = read_optional(&path)? else {
            if !self.root.is_dir() {
                return Err(unreachable(&self.root, std::io::ErrorKind::NotFound.into()));
            }
            return Err(failure(
                INVALID_CENTRAL,
                format!("{} is missing", path.display()),
            ));
        };
        let bad = |why: String| failure(INVALID_CENTRAL, format!("{}: {why}", path.display()));
        let v: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|e| bad(e.to_string()))?;
        if v.get("format").and_then(|f| f.as_str()) != Some(CENTRAL_FORMAT) {
            return Err(bad("not a ferro-central".into()));
        }
        let version = v.get("format_version").and_then(|f| f.as_u64());
        if !version.is_some_and(|n| (1..=u64::from(CENTRAL_FORMAT_VERSION)).contains(&n)) {
            return Err(bad(format!(
                "format_version is not 1 to {CENTRAL_FORMAT_VERSION}"
            )));
        }
        serde_json::from_value(v).map_err(|e| bad(e.to_string()))
    }

    /// Replace `central.json` (under `sync.lock`).
    pub fn write_info(&self, guard: &SyncGuard, info: &CentralInfo) -> Result<(), Failure> {
        self.check_guard(guard)?;
        self.save_info(info)
    }

    /// Write `central.json`, always as the current format version.
    fn save_info(&self, info: &CentralInfo) -> Result<(), Failure> {
        let info = CentralInfo {
            format_version: CENTRAL_FORMAT_VERSION,
            ..info.clone()
        };
        let mut bytes = serde_json::to_vec_pretty(&info)
            .map_err(|e| failure(INVALID_CENTRAL, e.to_string()))?;
        bytes.push(b'\n');
        write_atomic(&self.root.join("central.json"), &bytes)
    }

    /// Take `sync.lock`, waiting up to `wait` before `central_busy`.
    pub fn lock_sync(&self, owner: &Owner, wait: Duration) -> Result<SyncGuard, Failure> {
        SyncGuard::acquire(&self.root, owner, wait)
    }

    fn check_guard(&self, guard: &SyncGuard) -> Result<(), Failure> {
        if guard.root() != self.root || !guard.is_held() {
            return Err(failure(
                CENTRAL_BUSY,
                format!(
                    "sync.lock of {} is not held by this sync",
                    self.root.display()
                ),
            ));
        }
        Ok(())
    }

    /// Path of the base snapshot `base/<seq>.fro`.
    pub fn base_path(&self, seq: u64) -> PathBuf {
        self.root.join("base").join(format!("{seq}.fro"))
    }

    /// Read the base snapshot `base/<seq>.fro`.
    pub fn read_base(&self, seq: u64) -> Result<Document, Failure> {
        let path = self.or_archived(self.base_path(seq));
        if !path.is_file() {
            return Err(failure(
                INVALID_CENTRAL,
                format!("{} is missing", path.display()),
            ));
        }
        ferro_io::load_fro(&path)
            .map(|(doc, _)| doc)
            .map_err(|e| failure(INVALID_CENTRAL, format!("{}: {e}", path.display())))
    }

    /// Write the base snapshot `base/<seq>.fro` (under `sync.lock`); never replaces one.
    pub fn write_base(&self, guard: &SyncGuard, seq: u64, doc: &Document) -> Result<(), Failure> {
        self.check_guard(guard)?;
        self.save_base(seq, doc)
    }

    fn save_base(&self, seq: u64, doc: &Document) -> Result<(), Failure> {
        let path = self.base_path(seq);
        if path.exists() {
            return Err(failure(
                INVALID_CENTRAL,
                format!("{} already exists", path.display()),
            ));
        }
        let dir = self.root.join("base");
        let tmp = temp_path(&dir, "fro");
        let res = ferro_io::save_fro(&tmp, doc, &[])
            .map_err(|e| failure(e.code, e.message))
            .and_then(|()| fs::rename(&tmp, &path).map_err(|e| unreachable(&path, e)));
        if res.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        res
    }

    /// The seqs of `changes/*.{ext}`, archived ones included.
    fn seqs(&self, ext: &str) -> Result<Vec<u64>, Failure> {
        let mut out: Vec<u64> = list(&self.root.join("changes"), ext)?
            .iter()
            .filter_map(|s| s.parse().ok())
            .collect();
        let archived = self.archive("changes");
        if archived.is_dir() {
            out.extend(
                list(&archived, ext)?
                    .iter()
                    .filter_map(|s| s.parse::<u64>().ok()),
            );
        }
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    /// `archive/<folder>`.
    fn archive(&self, folder: &str) -> PathBuf {
        self.root.join("archive").join(folder)
    }

    /// `path` (under `base/` or `changes/`), or its archived copy when only
    /// that exists.
    fn or_archived(&self, path: PathBuf) -> PathBuf {
        if path.exists() {
            return path;
        }
        let folder = path
            .parent()
            .and_then(Path::file_name)
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        match path.file_name() {
            Some(name) => {
                let archived = self.archive(&folder).join(name);
                if archived.exists() {
                    archived
                } else {
                    path
                }
            }
            None => path,
        }
    }

    /// Move change sets, claims and bases older than `base_seq` into
    /// `archive/` (`compact_central`, ADR 0020 §4.8; under `sync.lock`),
    /// then delete the archive generations beyond `retain_compactions`
    /// (§13.3). Refused with `central_busy` while a fresh claim has no
    /// change set.
    pub fn compact(&self, guard: &SyncGuard) -> Result<Compacted, Failure> {
        self.check_guard(guard)?;
        let base_seq = self.info()?.base_seq;
        let changes = self.root.join("changes");
        let written: Vec<u64> = list(&changes, "json")?
            .iter()
            .filter_map(|s| s.parse().ok())
            .collect();
        for claim in list(&changes, "claim")?
            .iter()
            .filter_map(|s| s.parse::<u64>().ok())
        {
            if !written.contains(&claim) && !is_stale(&self.claim_path(claim)) {
                return Err(failure(
                    CENTRAL_BUSY,
                    format!("change set {claim} is still being written; nothing was archived"),
                ));
            }
        }
        let mut out = Compacted {
            base_seq,
            change_sets: Vec::new(),
            bases: Vec::new(),
            removed: Removed::default(),
        };
        for (folder, ext, keep) in [
            ("changes", "json", base_seq + 1),
            ("changes", "claim", base_seq + 1),
            ("base", "fro", base_seq),
        ] {
            let dir = self.root.join(folder);
            let to = self.archive(folder);
            for seq in list(&dir, ext)?
                .iter()
                .filter_map(|s| s.parse::<u64>().ok())
            {
                if seq >= keep {
                    continue;
                }
                fs::create_dir_all(&to).map_err(|e| unreachable(&to, e))?;
                let name = format!("{seq}.{ext}");
                fs::rename(dir.join(&name), to.join(&name)).map_err(|e| unreachable(&dir, e))?;
                match ext {
                    "json" => out.change_sets.push(seq),
                    "fro" => out.bases.push(seq),
                    _ => {}
                }
            }
        }
        out.change_sets.sort_unstable();
        out.bases.sort_unstable();
        out.removed = self.remove_beyond_retention()?;
        Ok(out)
    }

    /// Mark the archive generations beyond `retain_compactions` removed in
    /// `central.json`, then delete every archived file marked removed (the
    /// rest of a deletion a crash stopped included). One generation is an
    /// archived base and the change sets up to the next base.
    fn remove_beyond_retention(&self) -> Result<Removed, Failure> {
        let mut info = self.info()?;
        let bases_dir = self.archive("base");
        let mut kept: Vec<u64> = if bases_dir.is_dir() {
            list(&bases_dir, "fro")?
                .iter()
                .filter_map(|s| s.parse().ok())
                .filter(|&b| info.removed_through.is_none_or(|r| b >= r))
                .collect()
        } else {
            Vec::new()
        };
        kept.sort_unstable();
        if let Some(n) = info.retain_compactions.map(|n| n as usize) {
            if kept.len() > n {
                let through = match n {
                    0 => info.base_seq,
                    _ => kept[kept.len() - n],
                };
                if info.removed_through.is_none_or(|r| through > r) {
                    info.removed_through = Some(through);
                    self.save_info(&info)?;
                }
            }
        }
        let mut out = Removed::default();
        let Some(through) = info.removed_through else {
            return Ok(out);
        };
        for (folder, ext, gone) in [
            ("changes", "json", through + 1),
            ("changes", "claim", through + 1),
            ("base", "fro", through),
        ] {
            let dir = self.archive(folder);
            if !dir.is_dir() {
                continue;
            }
            for seq in list(&dir, ext)?
                .iter()
                .filter_map(|s| s.parse::<u64>().ok())
            {
                if seq >= gone {
                    continue;
                }
                let path = dir.join(format!("{seq}.{ext}"));
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(unreachable(&path, e)),
                }
                match ext {
                    "json" => out.change_sets.push(seq),
                    "fro" => out.bases.push(seq),
                    _ => {}
                }
            }
        }
        out.change_sets.sort_unstable();
        out.bases.sort_unstable();
        Ok(out)
    }

    /// The change sets after `seq`, oldest first; stops at a sync still writing.
    pub fn change_sets_after(&self, seq: u64) -> Result<Vec<ChangeSet>, Failure> {
        Ok(self.read_after(seq)?.sets)
    }

    /// The change sets after `seq` up to a fresh claim, and that claim.
    /// Refused with `invalid_central` when sets after `seq` were removed
    /// (`seq` before `removed_through`).
    pub fn read_after(&self, seq: u64) -> Result<ReadSets, Failure> {
        if let Some(r) = self.info()?.removed_through.filter(|&r| seq < r) {
            return Err(failure(
                INVALID_CENTRAL,
                format!(
                    "change sets after {seq} through {r} were removed from {}",
                    self.root.display()
                ),
            ));
        }
        let written = self.seqs("json")?;
        let claims: BTreeMap<u64, PathBuf> = self
            .seqs("claim")?
            .into_iter()
            .map(|s| (s, self.or_archived(self.claim_path(s))))
            .collect();
        let mut out = Vec::new();
        let mut want = seq + 1;
        let last = written
            .last()
            .copied()
            .max(claims.keys().last().copied())
            .unwrap_or(0);
        while want <= last {
            if written.binary_search(&want).is_ok() {
                out.push(self.read_change_set(want)?);
            } else if let Some(claim) = claims.get(&want) {
                if !is_stale(claim) {
                    return Ok(ReadSets {
                        sets: out,
                        blocked: Some(want),
                    });
                }
            } else {
                return Err(failure(
                    INVALID_CENTRAL,
                    format!("change set {want} is missing from {}", self.root.display()),
                ));
            }
            want += 1;
        }
        Ok(ReadSets {
            sets: out,
            blocked: None,
        })
    }

    fn read_change_set(&self, seq: u64) -> Result<ChangeSet, Failure> {
        let path = self.or_archived(self.change_set_path(seq));
        let bytes = read_optional(&path)?
            .ok_or_else(|| failure(INVALID_CENTRAL, format!("{} vanished", path.display())))?;
        ChangeSet::from_bytes(&bytes, seq)
    }

    /// Highest seq claimed or written, or the base seq when there is none.
    pub fn last_seq(&self) -> Result<u64, Failure> {
        let base = self.info()?.base_seq;
        let w = self.seqs("json")?.last().copied().unwrap_or(0);
        let c = self.seqs("claim")?.last().copied().unwrap_or(0);
        Ok(base.max(w).max(c))
    }

    fn change_set_path(&self, seq: u64) -> PathBuf {
        self.root.join("changes").join(format!("{seq}.json"))
    }

    fn claim_path(&self, seq: u64) -> PathBuf {
        self.root.join("changes").join(format!("{seq}.claim"))
    }

    /// Write `set` as the next change set (under `sync.lock`): claim the seq, then publish.
    pub fn write_change_set(
        &self,
        guard: &SyncGuard,
        mut set: ChangeSet,
    ) -> Result<ChangeSet, Failure> {
        self.check_guard(guard)?;
        let seq = self.last_seq()? + 1;
        if set.base_seq >= seq {
            return Err(failure(
                INVALID_CENTRAL,
                format!("base_seq {} is not before seq {seq}", set.base_seq),
            ));
        }
        set.seq = seq;
        let claim = serde_json::json!({ "owner": guard.owner(), "since": unix_now() });
        if !create_exclusive(&self.claim_path(seq), claim.to_string().as_bytes())? {
            return Err(failure(
                CENTRAL_BUSY,
                format!("seq {seq} was claimed by another sync"),
            ));
        }
        write_atomic(&self.change_set_path(seq), &set.to_bytes()?)?;
        Ok(set)
    }

    fn lock_path(&self, key: OwnershipKey) -> PathBuf {
        self.root
            .join("locks")
            .join(format!("{}.json", key.file_stem()))
    }

    /// Who owns `key`, if anyone.
    pub fn owner_of(&self, key: OwnershipKey) -> Result<Option<OwnershipRecord>, Failure> {
        let path = self.lock_path(key);
        // A record is filled right after its exclusive create; give a writer a moment.
        for _ in 0..5 {
            match read_optional(&path)? {
                None => return Ok(None),
                Some(b) => {
                    if let Some(r) = OwnershipRecord::from_bytes(&b, key) {
                        return Ok(Some(r));
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(failure(
            INVALID_CENTRAL,
            format!("{} is unreadable", path.display()),
        ))
    }

    /// Take ownership of `key` for `owner`: granted when free or already theirs.
    pub fn claim_ownership(
        &self,
        key: OwnershipKey,
        owner: &Owner,
    ) -> Result<OwnershipRecord, Failure> {
        let record = OwnershipRecord {
            key,
            owner: owner.clone(),
            since: unix_now(),
        };
        let bytes = record.to_bytes()?;
        // Retried when the holder released between our create and our read.
        for _ in 0..3 {
            if create_exclusive(&self.lock_path(key), &bytes)? {
                return Ok(record);
            }
            match self.owner_of(key)? {
                Some(r) if r.owner == *owner => return Ok(r),
                Some(r) => {
                    return Err(failure(
                        OWNED_BY_OTHER,
                        format!("{key} is owned by {}", r.owner),
                    ))
                }
                None => {}
            }
        }
        Err(failure(
            CENTRAL_BUSY,
            format!("{key} keeps changing owner; try again"),
        ))
    }

    /// Give back `key` if `owner` holds it; `Ok(false)` when they did not.
    pub fn release_ownership(&self, key: OwnershipKey, owner: &Owner) -> Result<bool, Failure> {
        match self.owner_of(key)? {
            Some(r) if r.owner == *owner => {
                let path = self.lock_path(key);
                match fs::remove_file(&path) {
                    Ok(()) => Ok(true),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                    Err(e) => Err(unreachable(&path, e)),
                }
            }
            _ => Ok(false),
        }
    }

    /// Hand `key` from `from`, who must hold it, to `to` (a granted request).
    pub fn transfer_ownership(
        &self,
        key: OwnershipKey,
        from: &Owner,
        to: &Owner,
    ) -> Result<OwnershipRecord, Failure> {
        match self.owner_of(key)? {
            Some(r) if r.owner == *from => {
                let record = OwnershipRecord {
                    key,
                    owner: to.clone(),
                    since: unix_now(),
                };
                write_atomic(&self.lock_path(key), &record.to_bytes()?)?;
                Ok(record)
            }
            Some(r) => Err(failure(
                OWNED_BY_OTHER,
                format!("{key} is owned by {}", r.owner),
            )),
            None => Err(failure(
                OWNED_BY_OTHER,
                format!("{key} is not owned by {from}"),
            )),
        }
    }

    fn request_path(&self, uid: Uid) -> PathBuf {
        self.root.join("requests").join(format!("{uid}.json"))
    }

    /// Write `requests/<uid>.json` (create or answer).
    pub(crate) fn write_request(&self, uid: Uid, bytes: &[u8]) -> Result<(), Failure> {
        write_atomic(&self.request_path(uid), bytes)
    }

    /// Read `requests/<uid>.json`, if it exists.
    pub(crate) fn read_request(&self, uid: Uid) -> Result<Option<Vec<u8>>, Failure> {
        read_optional(&self.request_path(uid))
    }

    /// The uids of every file under `requests/`.
    pub(crate) fn request_uids(&self) -> Result<Vec<Uid>, Failure> {
        Ok(list(&self.root.join("requests"), "json")?
            .iter()
            .filter_map(|s| s.parse().ok())
            .collect())
    }

    /// Every ownership record in the central, sorted by key.
    pub fn ownership(&self) -> Result<Vec<OwnershipRecord>, Failure> {
        let mut out = Vec::new();
        for stem in list(&self.root.join("locks"), "json")? {
            let Ok(key) = OwnershipKey::from_file_stem(&stem) else {
                return Err(failure(
                    INVALID_CENTRAL,
                    format!("locks/{stem}.json is not an ownership key"),
                ));
            };
            if let Some(r) = self.owner_of(key)? {
                out.push(r);
            }
        }
        out.sort_by_key(|r| r.key);
        Ok(out)
    }
}

fn is_stale(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|d| unix_now().saturating_sub(d.as_secs()) > SYNC_LOCK_STALE)
}

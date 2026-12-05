//! Synchronize with Central and Reload Latest (ADR 0020 §4.4, §4.5) and
//! compaction (§4.8).
//!
//! The pulled change sets and my local changes are merged in memory; the
//! central gets one exclusive write (my change set), then the local copy one
//! atomic save. A failure before the change set is written leaves both as
//! they were. A sync stopped after it is recovered by the next one: a
//! pulled change set written by this local copy is already in the model.

use crate::central::Central;
use crate::change_set::{Author, ChangeSet};
use crate::ownership::{Owner, OwnershipKey};
use crate::{failure, CENTRAL_BUSY, INVALID_CENTRAL, SYNC_CONFLICT};
use ferro_core::algo::Kernel;
use ferro_core::model::change::{
    conflicts, diff_results, escape, unescape_segment, visit_element_refs, Change, REF_FIELDS,
};
use ferro_core::model::{Document, Uid};
use ferro_core::ops::{AnyCommand, ExecContext, Failure, JournalEntry, SequentialIds, Session};
use ferro_io::LocalCopy;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// Which side wins a conflicting path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Keep this local copy's edit.
    Mine,
    /// Take the central's.
    Theirs,
}

/// One path both sides changed differently, with each side's changes there.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    pub path: String,
    pub mine: Vec<Change>,
    pub theirs: Vec<Change>,
}

/// What a sync gives back (Revit's checkboxes; all on by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relinquish {
    pub borrowed: bool,
    pub user_worksets: bool,
    pub standards: bool,
    pub view_worksets: bool,
    pub family_worksets: bool,
}

impl Default for Relinquish {
    fn default() -> Self {
        Relinquish {
            borrowed: true,
            user_worksets: true,
            standards: true,
            view_worksets: true,
            family_worksets: true,
        }
    }
}

impl Relinquish {
    fn covers(&self, key: &OwnershipKey) -> bool {
        match key {
            OwnershipKey::Uid(_) => self.borrowed,
            OwnershipKey::Workset(_) => self.user_worksets,
            OwnershipKey::Standards | OwnershipKey::ProjectSettings => self.standards,
            OwnershipKey::ViewWorkset(_) => self.view_worksets,
            OwnershipKey::FamilyWorkset(_) => self.family_worksets,
        }
    }
}

/// Options of `synchronize_central` (ADR 0020 §4.4).
#[derive(Debug, Clone)]
pub struct SyncOptions {
    pub comment: Option<String>,
    pub relinquish: Relinquish,
    /// How long to wait for `sync.lock`.
    pub lock_wait: Duration,
    /// How each conflicting path is resolved; unresolved paths stop the sync.
    pub resolutions: BTreeMap<String, Side>,
    /// Write a new base when this many change sets follow the current one.
    pub compact_after: u64,
    /// The agent acting for the user, named in the change set.
    pub agent: Option<String>,
}

/// Default of [`SyncOptions::compact_after`].
pub const COMPACT_AFTER: u64 = 100;

impl Default for SyncOptions {
    fn default() -> Self {
        SyncOptions {
            comment: None,
            relinquish: Relinquish::default(),
            lock_wait: Duration::from_secs(30),
            resolutions: BTreeMap::new(),
            compact_after: COMPACT_AFTER,
            agent: None,
        }
    }
}

/// A finished sync or reload.
#[derive(Debug, Clone)]
pub struct Synced {
    /// The merged model, regenerated; the caller's session starts again
    /// from it (undo is cleared, the journal is kept).
    pub document: Document,
    /// The local copy as saved.
    pub local: LocalCopy,
    /// Seqs of the change sets pulled.
    pub pulled: Vec<u64>,
    /// Seq of the change set written, if this copy had changes.
    pub written: Option<u64>,
    /// Seq of the base written by compaction.
    pub compacted: Option<u64>,
    /// Warnings of applying the pulled changes (e.g.
    /// `ferro.model.option_layer_stale`).
    pub warnings: Vec<Failure>,
}

/// A sync or reload that stopped: its failure, and the conflict list when
/// it is `ferro.worksharing.sync_conflict`.
#[derive(Debug, Clone)]
pub struct SyncError {
    pub failure: Failure,
    pub conflicts: Vec<Conflict>,
}

impl From<Failure> for SyncError {
    fn from(failure: Failure) -> Self {
        SyncError {
            failure,
            conflicts: Vec::new(),
        }
    }
}

#[cfg(test)]
thread_local! {
    static STOP_AT: std::cell::Cell<Option<Step>> = const { std::cell::Cell::new(None) };
}

/// Points a test can stop a sync at (a killed process).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Pulled,
    Merged,
    Written,
}

#[cfg(test)]
pub(crate) fn stop_at(step: Option<Step>) {
    STOP_AT.with(|s| s.set(step));
}

#[allow(unused_variables)]
fn checkpoint(step: &str) -> Result<(), Failure> {
    #[cfg(test)]
    {
        let hit = STOP_AT
            .with(|s| s.get())
            .is_some_and(|s| format!("{s:?}") == step);
        if hit {
            return Err(failure("test.killed", format!("stopped at {step}")));
        }
    }
    Ok(())
}

fn io(e: ferro_io::IoError) -> Failure {
    failure(e.code, e.message)
}

/// Apply `changes` to `doc` as one `apply_changes` transaction regenerated
/// with `kernel`; the result and its warnings.
fn apply(
    doc: &Document,
    changes: &[Change],
    kernel: Option<&Arc<dyn Kernel>>,
    what: &str,
) -> Result<(Document, Vec<Failure>), Failure> {
    if changes.is_empty() {
        return Ok((doc.clone(), Vec::new()));
    }
    let mut session = Session::new(doc.clone(), Box::new(SequentialIds::new(0)));
    session.set_kernel(kernel.cloned());
    let args = serde_json::json!({ "changes": changes });
    let cmd = AnyCommand::from_tool("apply_changes", &args)
        .map_err(|m| failure(INVALID_CENTRAL, format!("{what}: {m}")))?;
    let out = session.execute(cmd, &ExecContext::user()).map_err(|f| {
        let first = f.into_iter().next();
        match first {
            Some(x) => failure(&x.code, format!("{what} does not apply: {}", x.message)),
            None => failure(INVALID_CENTRAL, format!("{what} does not apply")),
        }
    })?;
    Ok((session.doc().clone(), out.warnings))
}

/// Pulled state: the central now, the base with my own interrupted sets,
/// the others' changes, and the seqs read.
struct Pulled {
    central_now: Document,
    my_base: Document,
    theirs: Vec<Change>,
    seqs: Vec<u64>,
    last: u64,
    /// A fresh claim the pull stopped at: sets after it are not read yet.
    blocked: Option<u64>,
}

fn pull(
    central: &Central,
    local: &LocalCopy,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<Pulled, Failure> {
    let read = central.read_after(local.synced_seq)?;
    let sets = &read.sets;
    let mut central_now = local.sync_base.clone();
    let mut my_base = local.sync_base.clone();
    let mut theirs = Vec::new();
    let mut seqs = Vec::new();
    for set in sets {
        let what = format!("change set {}", set.seq);
        central_now = apply(&central_now, &set.changes, kernel, &what)?.0;
        if set.author.local_copy == local.local_copy {
            my_base = apply(&my_base, &set.changes, kernel, &what)?.0;
        } else {
            theirs.extend(set.changes.iter().cloned());
        }
        seqs.push(set.seq);
    }
    let last = sets.last().map_or(local.synced_seq, |s| s.seq);
    Ok(Pulled {
        central_now,
        my_base,
        theirs,
        seqs,
        last,
        blocked: read.blocked,
    })
}

/// References in `refs` to an element `removes` deletes: each reference
/// path (`/elements/<uid>/<field>` or a relationship row) with the path of
/// the deleted element. An `element_ref` parameter may name a deleted
/// element and is no conflict.
fn dangling_references(refs: &[Change], removes: &[Change]) -> BTreeMap<String, String> {
    let deleted: BTreeMap<String, String> = removes
        .iter()
        .filter_map(|c| match c {
            Change::Remove { path } => {
                let uid = path.strip_prefix("/elements/")?;
                (!uid.contains('/')).then(|| (unescape_segment(uid), path.clone()))
            }
            Change::Set { .. } => None,
        })
        .collect();
    let mut out = BTreeMap::new();
    if deleted.is_empty() {
        return out;
    }
    for c in refs {
        let Change::Set { path, value } = c else {
            continue;
        };
        for (at, uid) in references(path, value) {
            if let Some(d) = deleted.get(&uid) {
                out.insert(at, d.clone());
            }
        }
    }
    out
}

/// The element uids a `Set` at `path` writes as references, with the path
/// of each: one top-level field per referenced element for a whole element,
/// the path itself for an edit inside one, any uid string for a
/// relationship row.
fn references(path: &str, value: &Value) -> Vec<(String, String)> {
    let found = |obj: &mut serde_json::Map<String, Value>| {
        let mut uids = Vec::new();
        let _ = visit_element_refs::<()>(obj, &mut |v, may_dangle| {
            if let (false, Some(u)) = (may_dangle, v.as_str()) {
                uids.push(u.to_string());
            }
            Ok(())
        });
        uids
    };
    if path.starts_with("/relationships/") {
        let mut uids = Vec::new();
        strings(value, &mut uids);
        return uids.into_iter().map(|u| (path.to_string(), u)).collect();
    }
    let Some(rest) = path.strip_prefix("/elements/") else {
        return Vec::new();
    };
    let segs: Vec<String> = rest.split('/').map(unescape_segment).collect();
    if segs.len() == 1 {
        let Value::Object(obj) = value else {
            return Vec::new();
        };
        // One path per referenced element: a reference field such as
        // `host_id` before the body.
        let mut best: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in obj {
            let mut one = serde_json::Map::new();
            one.insert(k.clone(), v.clone());
            for u in found(&mut one) {
                let at = format!("{path}/{}", escape(k));
                let field = REF_FIELDS.contains(&k.as_str());
                match best.get(&u) {
                    Some(_) if !field => {}
                    _ => {
                        best.insert(u, at);
                    }
                }
            }
        }
        return best.into_iter().map(|(u, at)| (at, u)).collect();
    }
    // Rebuild the element around the edited value so the visit sees it.
    let mut v = value.clone();
    for seg in segs[1..].iter().rev() {
        let mut m = serde_json::Map::new();
        m.insert(seg.clone(), v);
        v = Value::Object(m);
    }
    match v {
        Value::Object(mut obj) => found(&mut obj)
            .into_iter()
            .map(|u| (path.to_string(), u))
            .collect(),
        _ => Vec::new(),
    }
}

fn strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        Value::Object(m) => m.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn related(p: &str, q: &str) -> bool {
    p == q || q.starts_with(&format!("{p}/")) || p.starts_with(&format!("{q}/"))
}

/// Merge: their changes on top of my current model, except where a
/// conflict is resolved for mine. Fails with `sync_conflict` and the list
/// when a conflict has no resolution.
fn merge(
    pulled: &Pulled,
    current: &Document,
    resolutions: &BTreeMap<String, Side>,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<(Document, Vec<Failure>), SyncError> {
    let mine = diff_results(&pulled.my_base, current).map_err(|e| failure(e.code, e.message))?;
    // A reference on one side to an element the other side deletes is a
    // conflict at the reference path that also covers the deleted element.
    let mut linked: BTreeMap<String, String> = dangling_references(&mine, &pulled.theirs);
    linked.extend(dangling_references(&pulled.theirs, &mine));
    let mut paths = conflicts(&mine, &pulled.theirs);
    paths.extend(linked.keys().cloned());
    paths.sort();
    paths.dedup();
    let rel = |c: &Change, p: &String| {
        related(c.path(), p) || linked.get(p).is_some_and(|d| related(c.path(), d))
    };
    let unresolved: Vec<Conflict> = paths
        .iter()
        .filter(|p| !resolutions.contains_key(*p))
        .map(|p| Conflict {
            path: p.clone(),
            mine: mine.iter().filter(|c| rel(c, p)).cloned().collect(),
            theirs: pulled
                .theirs
                .iter()
                .filter(|c| rel(c, p))
                .cloned()
                .collect(),
        })
        .collect();
    if !unresolved.is_empty() {
        let list = unresolved
            .iter()
            .map(|c| c.path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(SyncError {
            failure: failure(
                SYNC_CONFLICT,
                format!(
                    "{} conflicting change(s) need mine or theirs: {list}",
                    unresolved.len()
                ),
            ),
            conflicts: unresolved,
        });
    }
    let side = |p: &String, want: Side| resolutions.get(p) == Some(&want);
    let keep_mine: Vec<&String> = paths.iter().filter(|p| side(p, Side::Mine)).collect();
    let take_theirs: Vec<&String> = paths.iter().filter(|p| side(p, Side::Theirs)).collect();
    // Where theirs wins, my side first goes back to the base (an element I
    // deleted comes back for their edit); where mine wins, theirs is dropped.
    let mut changes: Vec<Change> = diff_results(current, &pulled.my_base)
        .map_err(|e| failure(e.code, e.message))?
        .into_iter()
        .filter(|c| take_theirs.iter().any(|p| rel(c, p)))
        .collect();
    // An edit both sides made (the same element deleted twice) is already in
    // mine.
    changes.extend(
        pulled
            .theirs
            .iter()
            .filter(|c| !keep_mine.iter().any(|p| rel(c, p)))
            .filter(|c| !mine.contains(c))
            .cloned(),
    );
    let (merged, warnings) = apply(current, &changes, kernel, "the pulled changes")?;
    Ok((merged, warnings))
}

/// RFC 3339 UTC time of `secs` since the Unix epoch.
fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days (H. Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn open(local_path: &Path) -> Result<(LocalCopy, Central), Failure> {
    let local = ferro_io::load_local_copy(local_path)
        .map_err(io)?
        .ok_or_else(|| {
            failure(
                INVALID_CENTRAL,
                format!("{} is not a local copy", local_path.display()),
            )
        })?;
    let central = Central::open(Path::new(&local.central))?;
    Ok((local, central))
}

/// Synchronize with Central (`synchronize_central`, ADR 0020 §4.4): pull,
/// merge my changes (conflicts resolved by `options.resolutions`),
/// regenerate with `kernel`, write my change set, compact when due,
/// relinquish, and save the local copy at `local_path` with `current`'s
/// merge and `journal`.
pub fn synchronize_central(
    local_path: &Path,
    current: &Document,
    journal: &[JournalEntry],
    options: &SyncOptions,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<Synced, SyncError> {
    let (local, central) = open(local_path)?;
    let owner = Owner {
        user: local.user.clone(),
        local_copy: local.local_copy,
    };
    let guard = central.lock_sync(&owner, options.lock_wait)?;
    let pulled = pull(&central, &local, kernel)?;
    checkpoint("Pulled")?;
    let (merged, warnings) = merge(&pulled, current, &options.resolutions, kernel)?;
    let mine =
        diff_results(&pulled.central_now, &merged).map_err(|e| failure(e.code, e.message))?;
    checkpoint("Merged")?;
    // Sets after a fresh claim are not read yet: writing past them would
    // skip merging them (ADR 0020 §4.4), so a sync with changes waits.
    if let (Some(claim), false) = (pulled.blocked, mine.is_empty()) {
        return Err(failure(
            CENTRAL_BUSY,
            format!(
                "change set {claim} is still being written by another sync (or that sync stopped less than 10 minutes ago); nothing was written, try again"
            ),
        )
        .into());
    }
    let written = if mine.is_empty() {
        None
    } else {
        let set = ChangeSet::new(
            Uid(uuid::Uuid::now_v7().as_u128()),
            pulled.last,
            Author {
                user: local.user.clone(),
                local_copy: local.local_copy,
                agent: options.agent.clone(),
            },
            rfc3339(crate::files::unix_now()),
            options.comment.clone(),
            mine,
        );
        Some(central.write_change_set(&guard, set)?.seq)
    };
    let synced_seq = written.unwrap_or(pulled.last);
    checkpoint("Written")?;
    // Compaction is an optimisation: a failure leaves the old base in use.
    let mut compacted = None;
    if let Ok(mut info) = central.info() {
        if synced_seq.saturating_sub(info.base_seq) >= options.compact_after.max(1)
            && central.write_base(&guard, synced_seq, &merged).is_ok()
        {
            info.base_seq = synced_seq;
            if central.write_info(&guard, &info).is_ok() {
                compacted = Some(synced_seq);
            }
        }
    }
    for record in central.ownership()? {
        if record.owner == owner && options.relinquish.covers(&record.key) {
            central.release_ownership(record.key, &owner)?;
        }
    }
    drop(guard);
    let local = LocalCopy {
        synced_seq,
        sync_base: merged.clone(),
        ..local
    };
    ferro_io::save_local_copy(local_path, &merged, journal, &local).map_err(io)?;
    Ok(Synced {
        document: merged,
        local,
        pulled: pulled.seqs,
        written,
        compacted,
        warnings,
    })
}

/// Compact Central (`compact_central`, ADR 0020 §4.8) from the local copy
/// at `local_path`: under `sync.lock` (waiting up to `wait`), move change
/// sets and bases older than the central's base into `archive/`. Nothing
/// is deleted; syncs, history and blame still read archived sets. Calling
/// it again with nothing new to archive changes nothing.
///
/// # Errors
/// `central_busy` (another sync holds the lock, or a fresh claim has no
/// change set), and the codes of opening the local copy and the central.
pub fn compact_central(
    local_path: &Path,
    wait: std::time::Duration,
) -> Result<crate::central::Compacted, Failure> {
    let (local, central) = open(local_path)?;
    let owner = Owner {
        user: local.user.clone(),
        local_copy: local.local_copy,
    };
    let guard = central.lock_sync(&owner, wait)?;
    central.compact(&guard)
}

/// Reload Latest (`reload_central`, ADR 0020 §4.5): pull and merge as a
/// sync does, write nothing to the central, and save the local copy; my
/// changes stay unsynchronised.
pub fn reload_central(
    local_path: &Path,
    current: &Document,
    journal: &[JournalEntry],
    resolutions: &BTreeMap<String, Side>,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<Synced, SyncError> {
    let (local, central) = open(local_path)?;
    let pulled = pull(&central, &local, kernel)?;
    let (merged, warnings) = merge(&pulled, current, resolutions, kernel)?;
    let local = LocalCopy {
        synced_seq: pulled.last,
        sync_base: pulled.central_now.clone(),
        ..local
    };
    ferro_io::save_local_copy(local_path, &merged, journal, &local).map_err(io)?;
    Ok(Synced {
        document: merged,
        local,
        pulled: pulled.seqs,
        written: None,
        compacted: None,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::{get_blame, get_element_history};
    use crate::local::{central_state, create_central, create_local};
    use ferro_core::model::change::diff;
    use ferro_core::model::{Combination, ElementId};
    use serde_json::{json, Value};
    use std::path::PathBuf;

    fn run(s: &mut Session, name: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    }

    fn id(v: &Value) -> ElementId {
        serde_json::from_value(v["element"].clone()).unwrap()
    }

    /// A user editing one local copy.
    struct Desk {
        path: PathBuf,
        s: Session,
    }

    impl Desk {
        fn open(path: PathBuf) -> Desk {
            let (doc, journal) = ferro_io::load_fro(&path).unwrap();
            let mut s = Session::new(doc, Box::new(SequentialIds::new(10_000)));
            let _ = journal;
            s.set_kernel(None);
            Desk { path, s }
        }

        fn sync(&mut self, options: &SyncOptions) -> Result<Synced, SyncError> {
            let r = synchronize_central(&self.path, self.s.doc(), &[], options, None)?;
            self.s = Session::new(r.document.clone(), Box::new(SequentialIds::new(20_000)));
            Ok(r)
        }

        fn wall(&self, n: usize) -> ElementId {
            let mut walls: Vec<_> = self
                .s
                .doc()
                .elements()
                .filter(|e| e.as_wall().is_some())
                .map(|e| (e.uid, e.id))
                .collect();
            walls.sort();
            walls[n].1
        }

        fn name_of(&self, e: ElementId) -> Option<String> {
            self.s.doc().get(e).and_then(|e| e.name.clone())
        }

        fn stored(&self) -> (u64, String) {
            let l = ferro_io::load_local_copy(&self.path).unwrap().unwrap();
            let (doc, _) = ferro_io::load_fro(&self.path).unwrap();
            (
                l.synced_seq,
                ferro_io::document_to_json(&l.sync_base).unwrap()
                    + &ferro_io::document_to_json(&doc).unwrap(),
            )
        }
    }

    struct Office {
        _tmp: tempfile::TempDir,
        central: Central,
        a: Desk,
        b: Desk,
    }

    fn office(with_option: bool) -> Office {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Session::new(Document::new("Office"), Box::new(SequentialIds::new(1)));
        let l1 = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ));
        run(
            &mut s,
            "create_walls",
            json!({"points": [{"x":0,"y":0,"z":0},{"x":6000,"y":0,"z":0},{"x":6000,"y":4000,"z":0}],
                "closed": false, "level": l1, "height": 3000}),
        );
        if with_option {
            let wall = s
                .doc()
                .elements()
                .filter(|e| e.as_wall().is_some())
                .map(|e| (e.uid, e.id))
                .min()
                .unwrap()
                .1;
            let o = run(&mut s, "create_option_set", json!({"name": "Facade"}));
            let option: ElementId = serde_json::from_value(o["option"].clone()).unwrap();
            s.execute_in_option(
                option,
                &Combination::primary(),
                AnyCommand::from_tool("set_wall_height", &json!({"wall": wall, "height": 3600}))
                    .unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        let root = tmp.path().join("office.ferro-central");
        let a_path = tmp.path().join("an.fro");
        let (central, _) = create_central(&root, s.doc(), s.journal(), &a_path, "an").unwrap();
        let b_path = tmp.path().join("binh.fro");
        create_local(&central, &b_path, "binh", None).unwrap();
        Office {
            central,
            a: Desk::open(a_path),
            b: Desk::open(b_path),
            _tmp: tmp,
        }
    }

    fn same(a: &Document, b: &Document) {
        let d = diff(a, b).unwrap();
        assert!(d.is_empty(), "{d:?}");
    }

    #[test]
    fn two_copies_edit_different_walls_and_sync_to_the_same_state() {
        let mut o = office(false);
        let (w0, w1) = (o.a.wall(0), o.b.wall(1));
        run(
            &mut o.a.s,
            "set_name",
            json!({"element": w0, "name": "North"}),
        );
        run(
            &mut o.b.s,
            "set_wall_height",
            json!({"wall": w1, "height": 3300}),
        );
        let a1 = o.a.sync(&SyncOptions::default()).unwrap();
        assert_eq!((a1.pulled.clone(), a1.written), (vec![], Some(1)));
        let b1 = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!((b1.pulled.clone(), b1.written), (vec![1], Some(2)));
        let a2 = o.a.sync(&SyncOptions::default()).unwrap();
        assert_eq!((a2.pulled.clone(), a2.written), (vec![2], None));
        same(o.a.s.doc(), o.b.s.doc());
        assert_eq!(o.b.name_of(o.b.wall(0)).as_deref(), Some("North"));
        let (central_now, seq) = central_state(&o.central, None).unwrap();
        assert_eq!(seq, 2);
        same(&central_now, o.a.s.doc());
        // Only source fields travel: the height edit, no wall geometry.
        let sets = o.central.change_sets_after(0).unwrap();
        assert!(sets
            .iter()
            .flat_map(|s| &s.changes)
            .all(|c| !ferro_core::model::change::is_derived_path(c.path())));
        assert_eq!(sets[1].author.user, "binh");
        // A sync with nothing new writes nothing.
        let again = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!((again.pulled.len(), again.written), (0, None));
    }

    #[test]
    fn the_same_property_on_both_sides_is_a_conflict_until_resolved() {
        let mut o = office(false);
        let w = o.a.wall(0);
        run(
            &mut o.a.s,
            "set_name",
            json!({"element": w, "name": "From An"}),
        );
        let wb = o.b.wall(0);
        run(
            &mut o.b.s,
            "set_name",
            json!({"element": wb, "name": "From Binh"}),
        );
        let other = o.b.wall(1);
        run(
            &mut o.b.s,
            "set_name",
            json!({"element": other, "name": "Clean"}),
        );
        o.a.sync(&SyncOptions::default()).unwrap();

        let before = o.b.stored();
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.failure.code, SYNC_CONFLICT);
        assert_eq!(e.conflicts.len(), 1, "{:?}", e.conflicts);
        let path = e.conflicts[0].path.clone();
        assert!(path.ends_with("/name"), "{path}");
        assert_eq!(e.conflicts[0].mine.len(), 1);
        assert_eq!(e.conflicts[0].theirs.len(), 1);
        assert_eq!(o.central.last_seq().unwrap(), 1, "nothing written");
        assert_eq!(o.b.stored(), before, "local copy unchanged");
        assert_eq!(
            o.b.name_of(wb).as_deref(),
            Some("From Binh"),
            "nothing merged"
        );
        let e2 = reload_central(&o.b.path, o.b.s.doc(), &[], &BTreeMap::new(), None).unwrap_err();
        assert_eq!(e2.failure.code, SYNC_CONFLICT);

        let mut keep_mine = SyncOptions::default();
        keep_mine.resolutions.insert(path.clone(), Side::Mine);
        let r = o.b.sync(&keep_mine).unwrap();
        assert_eq!(r.written, Some(2));
        let wb = o.b.wall(0);
        assert_eq!(o.b.name_of(wb).as_deref(), Some("From Binh"));
        assert_eq!(o.b.name_of(o.b.wall(1)).as_deref(), Some("Clean"));
        o.a.sync(&SyncOptions::default()).unwrap();
        same(o.a.s.doc(), o.b.s.doc());
    }

    #[test]
    fn theirs_wins_and_brings_back_an_element_i_deleted() {
        let mut o = office(false);
        let w = o.a.wall(0);
        run(
            &mut o.a.s,
            "set_name",
            json!({"element": w, "name": "Kept"}),
        );
        o.a.sync(&SyncOptions::default()).unwrap();
        let wb = o.b.wall(0);
        run(&mut o.b.s, "delete_elements", json!({"elements": [wb]}));
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.conflicts.len(), 1);
        let mut theirs = SyncOptions::default();
        theirs
            .resolutions
            .insert(e.conflicts[0].path.clone(), Side::Theirs);
        let r = o.b.sync(&theirs).unwrap();
        assert_eq!(r.written, None, "nothing of mine is left");
        assert_eq!(o.b.name_of(o.b.wall(0)).as_deref(), Some("Kept"));
        same(o.a.s.doc(), o.b.s.doc());
    }

    #[test]
    fn a_sync_stopped_before_writing_leaves_central_and_local_as_they_were() {
        for step in [Step::Pulled, Step::Merged] {
            let mut o = office(false);
            let w = o.b.wall(1);
            let wa = o.a.wall(0);
            run(&mut o.a.s, "set_name", json!({"element": wa, "name": "A"}));
            o.a.sync(&SyncOptions::default()).unwrap();
            run(&mut o.b.s, "set_name", json!({"element": w, "name": "B"}));
            let before = o.b.stored();
            let files = std::fs::read_dir(o.central.root().join("changes"))
                .unwrap()
                .count();
            stop_at(Some(step));
            let e = o.b.sync(&SyncOptions::default()).unwrap_err();
            stop_at(None);
            assert_eq!(e.failure.code, "test.killed");
            assert_eq!(o.central.last_seq().unwrap(), 1, "{step:?}");
            assert_eq!(
                std::fs::read_dir(o.central.root().join("changes"))
                    .unwrap()
                    .count(),
                files
            );
            assert_eq!(o.b.stored(), before, "{step:?}");
            assert!(
                !o.central.root().join("sync.lock").exists(),
                "lock released"
            );
            // The next sync goes through as if nothing happened.
            let r = o.b.sync(&SyncOptions::default()).unwrap();
            assert_eq!((r.pulled.clone(), r.written), (vec![1], Some(2)));
        }
    }

    #[test]
    fn a_sync_stopped_after_writing_is_recovered_by_the_next_one() {
        let mut o = office(false);
        let w = o.b.wall(1);
        run(&mut o.b.s, "set_name", json!({"element": w, "name": "B"}));
        let before = o.b.stored();
        stop_at(Some(Step::Written));
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        stop_at(None);
        assert_eq!(e.failure.code, "test.killed");
        assert_eq!(o.central.last_seq().unwrap(), 1, "the change set is in");
        assert_eq!(o.b.stored(), before, "the local copy never saw it");
        // Binh keeps editing, then syncs: the written set is not his conflict.
        run(&mut o.b.s, "set_name", json!({"element": w, "name": "B2"}));
        let r = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!(r.pulled, vec![1]);
        assert_eq!(r.written, Some(2));
        o.a.sync(&SyncOptions::default()).unwrap();
        assert_eq!(o.a.name_of(o.a.wall(1)).as_deref(), Some("B2"));
        same(o.a.s.doc(), o.b.s.doc());
    }

    #[test]
    fn a_pulled_delete_that_breaks_an_option_layer_warns_option_layer_stale() {
        let mut o = office(true);
        let w = o.a.wall(0);
        run(&mut o.a.s, "delete_elements", json!({"elements": [w]}));
        let a = o.a.sync(&SyncOptions::default());
        // An's own delete warns in An's session; the sync carries the delete.
        let a = a.unwrap();
        assert_eq!(a.written, Some(1));
        let b = o.b.sync(&SyncOptions::default()).unwrap();
        let codes: Vec<&str> = b.warnings.iter().map(|w| w.code.as_str()).collect();
        assert_eq!(
            codes,
            ["ferro.model.option_layer_stale"],
            "{:?}",
            b.warnings
        );
    }

    #[test]
    fn reload_pulls_without_writing_and_keeps_my_changes_unsynchronised() {
        let mut o = office(false);
        let wa = o.a.wall(0);
        run(&mut o.a.s, "set_name", json!({"element": wa, "name": "A"}));
        o.a.sync(&SyncOptions::default()).unwrap();
        let w = o.b.wall(1);
        run(&mut o.b.s, "set_name", json!({"element": w, "name": "B"}));
        let r = reload_central(&o.b.path, o.b.s.doc(), &[], &BTreeMap::new(), None).unwrap();
        assert_eq!((r.pulled.clone(), r.written), (vec![1], None));
        assert_eq!(o.central.last_seq().unwrap(), 1);
        assert_eq!(r.local.synced_seq, 1);
        let mine = crate::local::local_changes(&r.local, &r.document).unwrap();
        assert_eq!(mine.len(), 1, "{mine:?}");
        assert!(r
            .document
            .elements()
            .any(|e| e.name.as_deref() == Some("A")));
    }

    /// Both copies delete one wall offline: the second sync finds the delete
    /// already made and writes nothing.
    #[test]
    fn both_copies_delete_the_same_wall() {
        let mut o = office(false);
        let wa = o.a.wall(0);
        run(&mut o.a.s, "delete_elements", json!({"elements": [wa]}));
        o.a.sync(&SyncOptions::default()).unwrap();
        let wb = o.b.wall(0);
        run(&mut o.b.s, "delete_elements", json!({"elements": [wb]}));
        let r = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!((r.pulled, r.written), (vec![1], None));
        same(o.a.s.doc(), o.b.s.doc());
    }

    /// A dead sync's claim on seq 1, fresh; returns its path.
    fn dead_claim(o: &Office) -> PathBuf {
        dead_claim_at(o, 1)
    }

    /// A dead sync's claim on `seq`, fresh; returns its path.
    fn dead_claim_at(o: &Office, seq: u64) -> PathBuf {
        let claim = o
            .central
            .root()
            .join("changes")
            .join(format!("{seq}.claim"));
        std::fs::write(
            &claim,
            r#"{"owner":{"user":"dead","local_copy":"0"},"since":0}"#,
        )
        .unwrap();
        claim
    }

    /// Age a claim past the stale period.
    fn make_stale(claim: &std::path::Path) {
        std::fs::File::options()
            .write(true)
            .open(claim)
            .and_then(|f| f.set_modified(std::time::UNIX_EPOCH))
            .unwrap();
    }

    /// A fresh claim stops every pull: a sync with changes is refused with
    /// `central_busy` and changes neither the central nor its local copy;
    /// a sync with nothing to write goes through; once the claim is stale
    /// both copies sync on.
    #[test]
    fn a_sync_with_changes_waits_while_a_fresh_claim_blocks_the_pull() {
        let mut o = office(false);
        let claim = dead_claim(&o);
        let wa = o.a.wall(0);
        run(&mut o.a.s, "set_name", json!({"element": wa, "name": "A"}));
        let before = o.a.stored();
        let files = || {
            std::fs::read_dir(o.central.root().join("changes"))
                .unwrap()
                .count()
        };
        let n = files();
        let e = o.a.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.failure.code, CENTRAL_BUSY, "{:?}", e.failure);
        assert_eq!(files(), n, "nothing written");
        assert_eq!(o.a.stored(), before, "local copy unchanged");
        assert!(
            !o.central.root().join("sync.lock").exists(),
            "lock released"
        );
        let r = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!((r.pulled, r.written), (vec![], None));
        make_stale(&claim);
        let r = o.a.sync(&SyncOptions::default()).unwrap();
        assert_eq!((r.pulled, r.written), (vec![], Some(2)));
        let r = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!((r.pulled, r.written), (vec![2], None));
        same(o.a.s.doc(), o.b.s.doc());
    }

    /// qa-release's probe: A deletes a wall and B renames it while a fresh
    /// claim blocks the pull. Neither writes; once the claim is stale, B
    /// gets the delete-versus-edit conflict and the central stays usable.
    #[test]
    fn a_delete_and_a_rename_behind_a_fresh_claim_end_in_a_conflict() {
        let mut o = office(false);
        let claim = dead_claim(&o);
        let wa = o.a.wall(0);
        run(&mut o.a.s, "delete_elements", json!({"elements": [wa]}));
        let wb = o.b.wall(0);
        run(&mut o.b.s, "set_name", json!({"element": wb, "name": "B"}));
        for desk in [&mut o.a, &mut o.b] {
            let e = desk.sync(&SyncOptions::default()).unwrap_err();
            assert_eq!(e.failure.code, CENTRAL_BUSY);
        }
        assert_eq!(o.central.last_seq().unwrap(), 1, "only the claim");
        make_stale(&claim);
        o.a.sync(&SyncOptions::default()).unwrap();
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.failure.code, SYNC_CONFLICT);
        let mut theirs = SyncOptions::default();
        theirs
            .resolutions
            .insert(e.conflicts[0].path.clone(), Side::Theirs);
        o.b.sync(&theirs).unwrap();
        o.a.sync(&SyncOptions::default()).unwrap();
        same(o.a.s.doc(), o.b.s.doc());
        assert_eq!(
            o.b.s
                .doc()
                .elements()
                .filter(|e| e.as_wall().is_some())
                .count(),
            1
        );
    }

    /// qa-release's probe: two renames of one wall behind a fresh claim are
    /// not a silent last-writer-wins: the second copy gets the conflict.
    #[test]
    fn two_renames_behind_a_fresh_claim_are_a_conflict() {
        let mut o = office(false);
        let claim = dead_claim(&o);
        let (wa, wb) = (o.a.wall(0), o.b.wall(0));
        run(&mut o.a.s, "set_name", json!({"element": wa, "name": "A"}));
        run(&mut o.b.s, "set_name", json!({"element": wb, "name": "B"}));
        assert_eq!(
            o.a.sync(&SyncOptions::default()).unwrap_err().failure.code,
            CENTRAL_BUSY
        );
        make_stale(&claim);
        assert_eq!(o.a.sync(&SyncOptions::default()).unwrap().written, Some(2));
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.failure.code, SYNC_CONFLICT);
        assert_eq!(e.conflicts.len(), 1);
    }

    fn archived(o: &Office, folder: &str) -> Vec<String> {
        let dir = o.central.root().join("archive").join(folder);
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// An explicit compaction archives the sets and bases before the base;
    /// a copy synced before it still pulls them from `archive/`, history
    /// and blame are unchanged, a new copy opens, and a second call archives
    /// nothing.
    #[test]
    fn compact_central_archives_and_an_old_copy_still_pulls() {
        let mut o = office(false);
        let c_path = o.central.root().parent().unwrap().join("chi.fro");
        create_local(&o.central, &c_path, "chi", None).unwrap();
        let mut c = Desk::open(c_path);
        let options = SyncOptions {
            compact_after: 3,
            ..SyncOptions::default()
        };
        for (i, h) in [3100.0, 3200.0, 3300.0].into_iter().enumerate() {
            let w = o.a.wall(i % 2);
            run(
                &mut o.a.s,
                "set_wall_height",
                json!({"wall": w, "height": h}),
            );
            o.a.sync(&options).unwrap();
        }
        assert_eq!(o.central.info().unwrap().base_seq, 3);
        let wall = o.a.s.doc().get(o.a.wall(0)).unwrap().uid;
        let history = get_element_history(&o.central, wall).unwrap();
        let blame = get_blame(&o.central, wall).unwrap();
        assert!(!history.is_empty());
        let wait = std::time::Duration::from_millis(200);
        let done = compact_central(&o.a.path, wait).unwrap();
        assert_eq!(
            (done.base_seq, done.change_sets.clone(), done.bases.clone()),
            (3, vec![1, 2, 3], vec![0])
        );
        assert_eq!(
            archived(&o, "changes"),
            ["1.claim", "1.json", "2.claim", "2.json", "3.claim", "3.json"]
        );
        assert_eq!(archived(&o, "base"), ["0.fro"]);
        assert!(o.central.base_path(3).exists(), "the current base stays");
        assert_eq!(get_element_history(&o.central, wall).unwrap(), history);
        assert_eq!(get_blame(&o.central, wall).unwrap(), blame);
        // Chi synced at 0, before the base: pulls 1–3 from the archive.
        let wc = c.wall(1);
        run(&mut c.s, "set_name", json!({"element": wc, "name": "C"}));
        let r = c.sync(&SyncOptions::default()).unwrap();
        assert_eq!((r.pulled, r.written), (vec![1, 2, 3], Some(4)));
        let r = o.b.sync(&SyncOptions::default()).unwrap();
        assert_eq!(r.pulled, vec![1, 2, 3, 4]);
        o.a.sync(&SyncOptions::default()).unwrap();
        same(o.a.s.doc(), c.s.doc());
        same(o.b.s.doc(), c.s.doc());
        let fresh = o.central.root().parent().unwrap().join("dung.fro");
        create_local(&o.central, &fresh, "dung", None).unwrap();
        same(Desk::open(fresh).s.doc(), o.a.s.doc());
        // Nothing new before the base: nothing moves.
        let again = compact_central(&o.a.path, wait).unwrap();
        assert_eq!((again.change_sets.len(), again.bases.len()), (0, 0));
        assert_eq!(
            archived(&o, "changes"),
            ["1.claim", "1.json", "2.claim", "2.json", "3.claim", "3.json"]
        );
    }

    /// Compaction waits for the lock and for a sync still writing: both
    /// refuse with `central_busy` and move nothing.
    #[test]
    fn compact_central_refuses_while_busy() {
        let mut o = office(false);
        let w = o.a.wall(0);
        run(&mut o.a.s, "set_name", json!({"element": w, "name": "A"}));
        let options = SyncOptions {
            compact_after: 1,
            ..SyncOptions::default()
        };
        o.a.sync(&options).unwrap();
        assert_eq!(o.central.info().unwrap().base_seq, 1);
        let wait = std::time::Duration::from_millis(100);
        let other = Owner {
            user: "other".into(),
            local_copy: Uid(7),
        };
        let guard = o.central.lock_sync(&other, wait).unwrap();
        let e = compact_central(&o.b.path, wait).unwrap_err();
        assert_eq!(e.code, CENTRAL_BUSY);
        drop(guard);
        let claim = dead_claim_at(&o, 2);
        let e = compact_central(&o.b.path, wait).unwrap_err();
        assert_eq!(e.code, CENTRAL_BUSY);
        assert!(archived(&o, "changes").is_empty(), "nothing moved");
        make_stale(&claim);
        let done = compact_central(&o.b.path, wait).unwrap();
        assert_eq!(done.change_sets, vec![1]);
    }

    fn door_in(desk: &mut Desk, wall: ElementId) -> ElementId {
        id(&run(
            &mut desk.s,
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 1500}),
        ))
    }

    fn has(desk: &Desk, uid: Uid) -> bool {
        desk.s.doc().elements().any(|e| e.uid == uid)
    }

    fn resolve(e: &SyncError, side: Side) -> SyncOptions {
        let mut o = SyncOptions::default();
        for c in &e.conflicts {
            o.resolutions.insert(c.path.clone(), side);
        }
        o
    }

    /// Rule A (ADR 0020 §4.4, director 2026-12-05): An deletes a wall while
    /// Binh, offline, puts a door in it. Binh's sync stops at the door's
    /// `host_id`; `mine` brings the wall back with the door, `theirs` drops
    /// the door; either way both copies end equal and valid.
    #[test]
    fn a_reference_to_an_element_the_other_copy_deleted_is_a_conflict() {
        for side in [Side::Mine, Side::Theirs] {
            let mut o = office(false);
            let wa = o.a.wall(0);
            let wall = o.a.s.doc().get(wa).unwrap().uid;
            run(&mut o.a.s, "delete_elements", json!({"elements": [wa]}));
            o.a.sync(&SyncOptions::default()).unwrap();
            let wb = o.b.wall(0);
            let door = door_in(&mut o.b, wb);
            let door = o.b.s.doc().get(door).unwrap().uid;
            let e = o.b.sync(&SyncOptions::default()).unwrap_err();
            assert_eq!(e.failure.code, SYNC_CONFLICT, "{:?}", e.failure);
            let paths: Vec<&str> = e.conflicts.iter().map(|c| c.path.as_str()).collect();
            assert_eq!(paths, [format!("/elements/{door}/host_id")], "{side:?}");
            assert!(e.conflicts[0]
                .theirs
                .iter()
                .any(|c| c.path() == format!("/elements/{wall}")));
            o.b.sync(&resolve(&e, side)).unwrap();
            o.a.sync(&SyncOptions::default()).unwrap();
            same(o.a.s.doc(), o.b.s.doc());
            let kept = side == Side::Mine;
            assert_eq!((has(&o.a, wall), has(&o.a, door)), (kept, kept), "{side:?}");
        }
    }

    /// The other order: Binh's door is in the central first, then An, who
    /// deleted its wall offline, syncs: the same conflict on An's side;
    /// `mine` keeps An's delete and drops the door, `theirs` brings the wall
    /// back.
    #[test]
    fn a_delete_against_a_reference_already_in_the_central_is_a_conflict() {
        for side in [Side::Mine, Side::Theirs] {
            let mut o = office(false);
            let wb = o.b.wall(0);
            let door = door_in(&mut o.b, wb);
            let door = o.b.s.doc().get(door).unwrap().uid;
            o.b.sync(&SyncOptions::default()).unwrap();
            let wa = o.a.wall(0);
            let wall = o.a.s.doc().get(wa).unwrap().uid;
            run(&mut o.a.s, "delete_elements", json!({"elements": [wa]}));
            let e = o.a.sync(&SyncOptions::default()).unwrap_err();
            assert_eq!(e.failure.code, SYNC_CONFLICT, "{:?}", e.failure);
            assert!(
                e.conflicts
                    .iter()
                    .any(|c| c.path == format!("/elements/{door}/host_id")),
                "{:?}",
                e.conflicts
            );
            o.a.sync(&resolve(&e, side)).unwrap();
            o.b.sync(&SyncOptions::default()).unwrap();
            same(o.a.s.doc(), o.b.s.doc());
            let kept = side == Side::Theirs;
            assert_eq!((has(&o.b, wall), has(&o.b, door)), (kept, kept), "{side:?}");
        }
    }

    /// A relationship row naming the deleted wall is a conflict at the row;
    /// a door in a wall nobody deleted is none.
    #[test]
    fn a_relationship_row_to_a_deleted_wall_is_a_conflict_and_other_references_are_none() {
        let mut o = office(false);
        let wa = o.a.wall(0);
        run(&mut o.a.s, "delete_elements", json!({"elements": [wa]}));
        o.a.sync(&SyncOptions::default()).unwrap();
        let (w0, w1) = (o.b.wall(0), o.b.wall(1));
        let boxed = id(&run(
            &mut o.b.s,
            "create_box",
            json!({"origin": [9000, 9000, 0], "width": 500, "depth": 500, "height": 500}),
        ));
        run(
            &mut o.b.s,
            "create_relationship",
            json!({"kind": "cut", "elements": [w0, boxed]}),
        );
        door_in(&mut o.b, w1);
        let e = o.b.sync(&SyncOptions::default()).unwrap_err();
        assert_eq!(e.failure.code, SYNC_CONFLICT);
        let paths: Vec<&str> = e.conflicts.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths.len(), 1, "{paths:?}");
        assert!(paths[0].starts_with("/relationships/"), "{paths:?}");
        o.b.sync(&resolve(&e, Side::Theirs)).unwrap();
        o.a.sync(&SyncOptions::default()).unwrap();
        same(o.a.s.doc(), o.b.s.doc());
        assert_eq!(
            o.a.s
                .doc()
                .elements()
                .filter(|e| e.as_family_instance().is_some())
                .count(),
            1,
            "the door in wall 1 merged"
        );
    }

    #[test]
    fn compaction_writes_a_base_that_gives_the_same_document() {
        let mut o = office(false);
        let options = SyncOptions {
            compact_after: 3,
            ..SyncOptions::default()
        };
        let mut compacted = None;
        for (i, h) in [3100.0, 3200.0, 3300.0].into_iter().enumerate() {
            let w = o.a.wall(i % 2);
            run(
                &mut o.a.s,
                "set_wall_height",
                json!({"wall": w, "height": h}),
            );
            let r = o.a.sync(&options).unwrap();
            compacted = compacted.or(r.compacted);
        }
        assert_eq!(compacted, Some(3));
        assert_eq!(o.central.info().unwrap().base_seq, 3);
        assert!(o.central.base_path(0).exists(), "old base kept");
        assert_eq!(
            o.central.change_sets_after(0).unwrap().len(),
            3,
            "old sets kept"
        );
        let (now, seq) = central_state(&o.central, None).unwrap();
        assert_eq!(seq, 3);
        same(&now, o.a.s.doc());
        let r = o.b.sync(&options).unwrap();
        assert_eq!(r.pulled, vec![1, 2, 3]);
        same(o.a.s.doc(), o.b.s.doc());
    }

    #[test]
    fn rfc3339_times() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_796_256_000), "2026-12-03T00:00:00Z");
        assert_eq!(rfc3339(951_782_400 + 86_399), "2000-02-29T23:59:59Z");
    }

    #[test]
    fn a_plain_file_is_not_a_local_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("plain.fro");
        ferro_io::save_fro(&path, &Document::new("P"), &[]).unwrap();
        let e = synchronize_central(
            &path,
            &Document::new("P"),
            &[],
            &SyncOptions::default(),
            None,
        )
        .unwrap_err();
        assert_eq!(e.failure.code, INVALID_CENTRAL);
    }
}

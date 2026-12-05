//! Save as central, local copies and detach (ADR 0020 §4.2, §4.3, §4.9).
//!
//! The caller enables worksharing first (the app's *Enable worksharing*);
//! a document without worksets still makes a central, with per-element
//! ownership only.

use crate::central::{Central, DEFAULT_RETAIN_COMPACTIONS};
use crate::{failure, INVALID_CENTRAL};
use ferro_core::algo::Kernel;
use ferro_core::model::change::{diff_results, Change};
use ferro_core::model::{Document, Uid};
use ferro_core::ops::{AnyCommand, ExecContext, JournalEntry, SequentialIds, Session};
use ferro_io::LocalCopy;
use std::path::Path;
use std::sync::Arc;

fn io(e: ferro_io::IoError) -> ferro_core::ops::Failure {
    failure(e.code, e.message)
}

fn new_uid() -> Uid {
    Uid(uuid::Uuid::now_v7().as_u128())
}

fn absolute(root: &Path) -> String {
    std::path::absolute(root)
        .unwrap_or_else(|_| root.to_path_buf())
        .display()
        .to_string()
}

/// The central's state now: the newest base with every change set after it
/// applied (one `apply_changes` per set) and regenerated with `kernel`, and
/// the seq it is at.
pub fn central_state(
    central: &Central,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<(Document, u64), ferro_core::ops::Failure> {
    let info = central.info()?;
    let base = central.read_base(info.base_seq)?;
    let sets = central.change_sets_after(info.base_seq)?;
    let seq = sets.last().map_or(info.base_seq, |s| s.seq);
    let mut session = Session::new(base, Box::new(SequentialIds::new(0)));
    session.set_kernel(kernel.cloned());
    for set in sets {
        let args = serde_json::json!({ "changes": set.changes });
        let cmd = AnyCommand::from_tool("apply_changes", &args)
            .map_err(|m| failure(INVALID_CENTRAL, format!("change set {}: {m}", set.seq)))?;
        session.execute(cmd, &ExecContext::user()).map_err(|f| {
            let why = f.first().map(|x| x.to_string()).unwrap_or_default();
            failure(
                INVALID_CENTRAL,
                format!("change set {} does not apply: {why}", set.seq),
            )
        })?;
    }
    Ok((session.doc().clone(), seq))
}

/// Save as central (`create_central`): `doc` becomes `base/0.fro` of a new
/// central at `root`, and the file at `local_path` (with `journal`) its
/// first local copy; the central keeps [`DEFAULT_RETAIN_COMPACTIONS`]
/// archive generations.
pub fn create_central(
    root: &Path,
    doc: &Document,
    journal: &[JournalEntry],
    local_path: &Path,
    user: &str,
) -> Result<(Central, LocalCopy), ferro_core::ops::Failure> {
    create_central_retaining(
        root,
        doc,
        journal,
        local_path,
        user,
        Some(DEFAULT_RETAIN_COMPACTIONS),
    )
}

/// [`create_central`] keeping `retain_compactions` archive generations
/// (`None`: all; `Some(0)`: each `compact_central` deletes every archived
/// generation, ADR 0020 §13.1).
pub fn create_central_retaining(
    root: &Path,
    doc: &Document,
    journal: &[JournalEntry],
    local_path: &Path,
    user: &str,
    retain_compactions: Option<u32>,
) -> Result<(Central, LocalCopy), ferro_core::ops::Failure> {
    let central = Central::create_retaining(root, new_uid(), doc, retain_compactions)?;
    let local = LocalCopy {
        central: absolute(root),
        local_copy: new_uid(),
        user: user.into(),
        synced_seq: 0,
        closed_worksets: Vec::new(),
        sync_base: doc.clone(),
    };
    ferro_io::save_local_copy(local_path, doc, journal, &local).map_err(io)?;
    Ok((central, local))
}

/// A new local copy of `central` at `local_path` (`create_local`): the
/// central's state, a fresh local copy uid and an empty journal.
pub fn create_local(
    central: &Central,
    local_path: &Path,
    user: &str,
    kernel: Option<&Arc<dyn Kernel>>,
) -> Result<(Document, LocalCopy), ferro_core::ops::Failure> {
    let (doc, seq) = central_state(central, kernel)?;
    let local = LocalCopy {
        central: absolute(central.root()),
        local_copy: new_uid(),
        user: user.into(),
        synced_seq: seq,
        closed_worksets: Vec::new(),
        sync_base: doc.clone(),
    };
    ferro_io::save_local_copy(local_path, &doc, &[], &local).map_err(io)?;
    Ok((doc, local))
}

/// This copy's unsynchronised changes: `diff_results(sync base, current)`
/// (derived data left out, ADR 0020 §5).
pub fn local_changes(
    local: &LocalCopy,
    current: &Document,
) -> Result<Vec<Change>, ferro_core::ops::Failure> {
    diff_results(&local.sync_base, current).map_err(|e| failure(e.code, e.message))
}

/// Detach the local copy at `local_path` from its central; its elements and
/// worksets stay.
pub fn detach(local_path: &Path) -> Result<(), ferro_core::ops::Failure> {
    ferro_io::detach_local_copy(local_path).map_err(io)
}

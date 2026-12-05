//! Worksharing for Ferro (ADR 0020 §4, §5): the central folder on a file
//! share, change sets, ownership records, local copies and synchronize /
//! reload. Core stays pure; all IO of
//! worksharing lives here.
//!
//! Every write is a temp file plus atomic rename; claiming a seq, an
//! ownership record or `sync.lock` is an exclusive create (ADR 0020 §4.1).

mod borrow;
mod central;
mod change_set;
mod files;
mod history;
mod local;
mod ownership;
mod request;
mod share;
mod sync;
mod sync_lock;

pub use borrow::{element_ownership, relinquish_elements, CentralOwnership, Relinquished};
pub use central::{
    Central, CentralInfo, Compacted, OwnershipMode, ReadSets, Removed, CENTRAL_FORMAT,
    CENTRAL_FORMAT_VERSION, DEFAULT_RETAIN_COMPACTIONS,
};
pub use change_set::{Author, ChangeSet, CHANGE_SET_FORMAT, CHANGE_SET_FORMAT_VERSION};
pub use history::{
    element_blame, element_history, get_blame, get_element_history, ArchivedAndRemoved,
    ArchivedPath, BlameLine, ElementBlame, ElementHistory, HistoryEntry,
};
pub use local::{
    central_state, create_central, create_central_retaining, create_local, detach, local_changes,
};
pub use ownership::{Owner, OwnershipKey, OwnershipRecord};
pub use request::{
    list_editing_requests, request_elements, set_editing_request, EditingRequest, RequestStatus,
    REQUEST_EXPIRES_AFTER,
};
pub use share::{check_share, cloud_drive_marker};
pub use sync::{
    compact_central, reload_central, synchronize_central, Conflict, Relinquish, Side, SyncError,
    SyncOptions, Synced, COMPACT_AFTER,
};
pub use sync_lock::{SyncGuard, SYNC_LOCK_STALE};

use ferro_core::ops::Failure;

/// `ferro.worksharing.central_unreachable`: the central folder cannot be read or written.
pub const CENTRAL_UNREACHABLE: &str = "ferro.worksharing.central_unreachable";
/// `ferro.worksharing.central_busy`: another sync held `sync.lock` past the wait.
pub const CENTRAL_BUSY: &str = "ferro.worksharing.central_busy";
/// `ferro.worksharing.unsupported_share`: the folder cannot give exclusive create across machines.
pub const UNSUPPORTED_SHARE: &str = "ferro.worksharing.unsupported_share";
/// `ferro.worksharing.invalid_central`: unknown format or a broken file in the central.
pub const INVALID_CENTRAL: &str = "ferro.worksharing.invalid_central";
/// `ferro.worksharing.owned_by_other`: the key is owned by someone else.
pub const OWNED_BY_OTHER: &str = "ferro.worksharing.owned_by_other";
/// `ferro.worksharing.out_of_date`: the key changed in the central after this copy's last sync.
pub const OUT_OF_DATE: &str = "ferro.worksharing.out_of_date";
/// `ferro.worksharing.unsynced_changes`: the key has changes not yet synchronised.
pub const UNSYNCED_CHANGES: &str = "ferro.worksharing.unsynced_changes";
/// `ferro.worksharing.request_expired`: the editing request expired or was already answered.
pub const REQUEST_EXPIRED: &str = "ferro.worksharing.request_expired";
/// `ferro.worksharing.sync_conflict`: a sync stopped with an unresolved conflict list.
pub const SYNC_CONFLICT: &str = "ferro.worksharing.sync_conflict";

pub(crate) fn failure(code: &str, message: impl Into<String>) -> Failure {
    Failure::error(code, message, Vec::new())
}

pub(crate) fn unreachable(what: &std::path::Path, e: std::io::Error) -> Failure {
    failure(CENTRAL_UNREACHABLE, format!("{}: {e}", what.display()))
}

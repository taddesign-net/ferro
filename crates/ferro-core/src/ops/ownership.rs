//! The worksharing seam of a commit (ADR 0020 §3.4–§3.6): a `Transaction`
//! asks an injected [`OwnershipCheck`] whether the uids it touches may be
//! edited. Core only lists them; who owns what lives in the central.

use super::Failure;
use crate::model::workset::{workset_of, WorksetKind, WorksetRef};
use crate::model::{Category, Document, Element, Uid};
use std::collections::BTreeMap;

/// How a commit touches a uid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum UidChange {
    /// New in this commit.
    Added,
    /// Changed, or needed by a changed relationship row or a delete.
    Modified,
    /// Removed in this commit.
    Deleted,
}

/// The ownership key of document-level settings (ADR 0020 §12): project
/// units and information, the phases table, the worksets table.
pub const PROJECT_SETTINGS_KEY: &str = "project_settings";

/// What a [`TouchedUid`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TouchedKind {
    /// An element, by its uid.
    Element,
    /// A relationship row, by its uid.
    Relationship,
    /// The document-level settings, one key ([`PROJECT_SETTINGS_KEY`]).
    ProjectSettings,
}

/// One uid a commit touches, for an [`OwnershipCheck`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TouchedUid {
    /// What the entry names.
    pub kind: TouchedKind,
    /// The element or relationship row (`None` for the project settings).
    pub uid: Option<Uid>,
    /// How the commit touches it.
    pub change: UidChange,
    /// The element's workset kind (`None` otherwise).
    pub workset_kind: Option<WorksetKind>,
    /// The uid of the element's user workset, view or family (`None` for
    /// Project Standards, a document without worksets, or not an element).
    pub workset: Option<Uid>,
}

/// Whether a commit may edit what it touches (ADR 0020 §3.4); injected
/// like `Kernel`. Without one (single user, phase 1, tests) everything is
/// granted.
pub trait OwnershipCheck: Send + Sync {
    /// `Ok` with the uids committed offline as *unconfirmed* (§3.6, empty
    /// when online); `Err` with the refusal (`ferro.worksharing.*`), which
    /// rolls the transaction back.
    fn check(&self, touched: &[TouchedUid]) -> Result<Vec<Uid>, Failure>;
}

/// What going from `base` to `work` touches: changed elements with their
/// workset, changed relationship rows with every element they link, for a
/// deleted element the elements it hosted (§3.5), and the project settings
/// when the project or its phases or worksets changed (§12). Elements
/// first, then rows, by uid; the project settings last.
pub(crate) fn touched_uids(base: &Document, work: &Document) -> Vec<TouchedUid> {
    let mut out: BTreeMap<(bool, Uid), UidChange> = BTreeMap::new();
    let mut put = |row: bool, uid: Uid, c: UidChange| {
        let slot = out.entry((row, uid)).or_insert(c);
        if c != UidChange::Modified {
            *slot = c;
        }
    };
    for e in work.elements() {
        match base.get(e.id) {
            None => put(false, e.uid, UidChange::Added),
            Some(b) if !base.same_element(work, e.id) && b != e => {
                put(false, e.uid, UidChange::Modified)
            }
            _ => {}
        }
    }
    for e in base.elements().filter(|e| !work.contains(e.id)) {
        put(false, e.uid, UidChange::Deleted);
        for h in base.elements().filter(|h| h.host_id == Some(e.id)) {
            put(false, h.uid, UidChange::Modified);
        }
    }
    let uid_of = |id| work.get(id).or_else(|| base.get(id)).map(|e| e.uid);
    let mut rows = Vec::new();
    for r in work.relationships() {
        match base.relationship(r.uid) {
            None => rows.push((r, UidChange::Added)),
            Some(b) if b != r => rows.push((r, UidChange::Modified)),
            _ => {}
        }
    }
    for r in base.relationships() {
        if work.relationship(r.uid).is_none() {
            rows.push((r, UidChange::Deleted));
        }
    }
    for (r, c) in rows {
        put(true, r.uid, c);
        for u in r.elements.iter().filter_map(|id| uid_of(*id)) {
            put(false, u, UidChange::Modified);
        }
    }
    let by_uid: BTreeMap<Uid, &Element> = work
        .elements()
        .chain(base.elements().filter(|e| !work.contains(e.id)))
        .map(|e| (e.uid, e))
        .collect();
    let settings = base.project() != work.project()
        || out.keys().any(|(row, uid)| {
            !row && by_uid
                .get(uid)
                .is_some_and(|e| matches!(e.category, Category::Phases | Category::Worksets))
        });
    let mut list: Vec<TouchedUid> = out
        .into_iter()
        .map(|((row, uid), change)| {
            let (workset_kind, workset) = match by_uid.get(&uid).filter(|_| !row) {
                Some(e) => workset_key(e, &uid_of),
                None => (None, None),
            };
            TouchedUid {
                kind: if row {
                    TouchedKind::Relationship
                } else {
                    TouchedKind::Element
                },
                uid: Some(uid),
                change,
                workset_kind,
                workset,
            }
        })
        .collect();
    if settings {
        list.push(TouchedUid {
            kind: TouchedKind::ProjectSettings,
            uid: None,
            change: UidChange::Modified,
            workset_kind: None,
            workset: None,
        });
    }
    list
}

fn workset_key(
    e: &Element,
    uid_of: &dyn Fn(crate::model::ElementId) -> Option<Uid>,
) -> (Option<WorksetKind>, Option<Uid>) {
    match workset_of(e) {
        WorksetRef::User(None) => (None, None),
        WorksetRef::User(Some(w)) => (Some(WorksetKind::User), uid_of(w)),
        WorksetRef::View(v) => (Some(WorksetKind::View), uid_of(v)),
        WorksetRef::Family(f) => (Some(WorksetKind::Family), uid_of(f)),
        WorksetRef::Standards => (Some(WorksetKind::Standards), None),
    }
}

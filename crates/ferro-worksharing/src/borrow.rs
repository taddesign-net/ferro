//! Strict ownership at commit (ADR 0020 §3.5), workset claims and
//! relinquish (§4.6): the `OwnershipCheck` of a local copy.

use crate::central::Central;
use crate::ownership::{Owner, OwnershipKey, OwnershipRecord};
use crate::{failure, OUT_OF_DATE, OWNED_BY_OTHER, UNSYNCED_CHANGES};
use ferro_core::model::change::diff_results;
use ferro_core::model::workset::workset_of;
use ferro_core::model::{Category, Document, Element, Uid, WorksetKind, WorksetRef};
use ferro_core::ops::{Failure, OwnershipCheck, TouchedKind, TouchedUid, UidChange};
use ferro_io::LocalCopy;
use std::collections::BTreeSet;
use std::path::Path;

/// `ferro.model.invalid_workset` (ADR 0020 §9): the key does not name a workset.
const INVALID_WORKSET: &str = "ferro.model.invalid_workset";

/// The ownership check of one local copy against its central (strict mode):
/// owned by me or new here is granted, free and up to date is borrowed,
/// owned by someone else is `owned_by_other`, changed in the central since
/// my last sync is `out_of_date`. Made again after every sync or reload.
#[derive(Debug, Clone)]
pub struct CentralOwnership {
    central: Central,
    owner: Owner,
    synced_seq: u64,
    sync_base: Document,
    known: BTreeSet<Uid>,
}

impl CentralOwnership {
    /// The check of `local`, talking to `central`.
    pub fn new(central: Central, local: &LocalCopy) -> CentralOwnership {
        let base = &local.sync_base;
        let known = base
            .elements()
            .map(|e| e.uid)
            .chain(base.relationships().map(|r| r.uid))
            .collect();
        CentralOwnership {
            central,
            owner: Owner {
                user: local.user.clone(),
                local_copy: local.local_copy,
            },
            synced_seq: local.synced_seq,
            sync_base: base.clone(),
            known,
        }
    }

    /// The check of `local`, opening its central.
    pub fn open(local: &LocalCopy) -> Result<CentralOwnership, Failure> {
        Ok(Self::new(Central::open(Path::new(&local.central))?, local))
    }

    /// The owner this local copy edits as.
    pub fn owner(&self) -> &Owner {
        &self.owner
    }

    /// The central the check asks.
    pub fn central(&self) -> &Central {
        &self.central
    }

    /// Keys changed in the central by other local copies after my last sync.
    fn changed_by_others(&self) -> Result<BTreeSet<OwnershipKey>, Failure> {
        let mut out = BTreeSet::new();
        for set in self.central.change_sets_after(self.synced_seq)? {
            if set.author.local_copy == self.owner.local_copy {
                continue;
            }
            out.extend(set.changes.iter().filter_map(|c| key_of_path(c.path())));
        }
        Ok(out)
    }

    /// Keys this copy changed since its last sync: elements and rows, the
    /// worksets of changed elements, and the project settings.
    pub(crate) fn unsynced(&self, current: &Document) -> Result<BTreeSet<OwnershipKey>, Failure> {
        let changes =
            diff_results(&self.sync_base, current).map_err(|e| failure(e.code, e.message))?;
        let mut out = BTreeSet::new();
        for key in changes.iter().filter_map(|c| key_of_path(c.path())) {
            if let OwnershipKey::Uid(u) = key {
                for doc in [current, &self.sync_base] {
                    if let Some(e) = doc.find_uid(u) {
                        out.extend(workset_key(doc, e));
                        if matches!(e.category, Category::Phases | Category::Worksets) {
                            out.insert(OwnershipKey::ProjectSettings);
                        }
                    }
                }
            }
            out.insert(key);
        }
        Ok(out)
    }

    /// Make a workset editable (Revit *Editable*): claim its key when no
    /// other owner holds it or an element in it, and no element in it
    /// changed in the central since my last sync.
    pub fn claim_workset(
        &self,
        key: OwnershipKey,
        doc: &Document,
    ) -> Result<OwnershipRecord, Failure> {
        if matches!(key, OwnershipKey::Uid(_) | OwnershipKey::ProjectSettings) {
            return Err(failure(INVALID_WORKSET, format!("{key} is not a workset")));
        }
        let members: BTreeSet<OwnershipKey> = doc
            .elements()
            .filter(|e| workset_key(doc, e) == Some(key))
            .map(|e| OwnershipKey::Uid(e.uid))
            .collect();
        let stale = self.changed_by_others()?;
        if let Some(k) = members.iter().find(|k| stale.contains(k)) {
            return Err(out_of_date(*k, self.synced_seq));
        }
        for r in self.central.ownership()? {
            if r.owner != self.owner && members.contains(&r.key) {
                return Err(owned_by_other(key, &r.owner, Some(r.key)));
            }
        }
        self.central.claim_ownership(key, &self.owner)
    }

    fn grant(
        &self,
        touched: &[TouchedUid],
        stale: &BTreeSet<OwnershipKey>,
        claimed: &mut Vec<OwnershipKey>,
    ) -> Result<(), Failure> {
        for t in touched {
            let (key, workset) = match (t.kind, t.uid) {
                (TouchedKind::ProjectSettings, _) => (OwnershipKey::ProjectSettings, None),
                (_, None) => continue,
                (_, Some(u)) if t.change == UidChange::Added || !self.known.contains(&u) => {
                    continue
                }
                (_, Some(u)) => (OwnershipKey::Uid(u), touched_workset(t)),
            };
            if stale.contains(&key) {
                return Err(out_of_date(key, self.synced_seq));
            }
            match self.central.owner_of(key)? {
                Some(r) if r.owner == self.owner => continue,
                Some(r) => return Err(owned_by_other(key, &r.owner, None)),
                None => {}
            }
            if let Some(w) = workset {
                match self.central.owner_of(w)? {
                    Some(r) if r.owner == self.owner => continue,
                    Some(r) => return Err(owned_by_other(key, &r.owner, Some(w))),
                    None => {}
                }
            }
            self.central.claim_ownership(key, &self.owner)?;
            claimed.push(key);
        }
        Ok(())
    }
}

impl OwnershipCheck for CentralOwnership {
    fn check(&self, touched: &[TouchedUid]) -> Result<Vec<Uid>, Failure> {
        let stale = self.changed_by_others()?;
        let mut claimed = Vec::new();
        let res = self.grant(touched, &stale, &mut claimed);
        if res.is_err() {
            // A refused commit borrows nothing.
            for key in claimed {
                let _ = self.central.release_ownership(key, &self.owner);
            }
        }
        res.map(|()| Vec::new())
    }
}

fn owned_by_other(key: OwnershipKey, owner: &Owner, via: Option<OwnershipKey>) -> Failure {
    let via = via.map(|v| format!(" through {v}")).unwrap_or_default();
    failure(
        OWNED_BY_OTHER,
        format!("{key} is owned by {owner}{via}; ask them with request_elements"),
    )
}

fn out_of_date(key: OwnershipKey, seq: u64) -> Failure {
    failure(
        OUT_OF_DATE,
        format!("{key} changed in the central after seq {seq}; reload latest first"),
    )
}

/// The ownership key a change path is under: `/elements/<uid>…` and
/// `/relationships/<uid>…` give the uid, `/project…` the project settings.
pub(crate) fn key_of_path(path: &str) -> Option<OwnershipKey> {
    let mut parts = path.trim_start_matches('/').split('/');
    match parts.next()? {
        "elements" | "relationships" => parts.next()?.parse().ok().map(OwnershipKey::Uid),
        "project" => Some(OwnershipKey::ProjectSettings),
        _ => None,
    }
}

/// The workset key an element is under in `doc`, if the document has worksets.
pub(crate) fn workset_key(doc: &Document, e: &Element) -> Option<OwnershipKey> {
    let uid = |id| doc.get(id).map(|w| w.uid);
    match workset_of(e) {
        WorksetRef::User(w) => w.and_then(uid).map(OwnershipKey::Workset),
        WorksetRef::View(v) => uid(v).map(OwnershipKey::ViewWorkset),
        WorksetRef::Family(f) => uid(f).map(OwnershipKey::FamilyWorkset),
        WorksetRef::Standards => Some(OwnershipKey::Standards),
    }
}

fn touched_workset(t: &TouchedUid) -> Option<OwnershipKey> {
    match (t.workset_kind?, t.workset) {
        (WorksetKind::User, Some(w)) => Some(OwnershipKey::Workset(w)),
        (WorksetKind::View, Some(v)) => Some(OwnershipKey::ViewWorkset(v)),
        (WorksetKind::Family, Some(f)) => Some(OwnershipKey::FamilyWorkset(f)),
        (WorksetKind::Standards, _) => Some(OwnershipKey::Standards),
        _ => None,
    }
}

/// Who owns the element `uid` of `doc`: its own record, else its workset's
/// (`get_element_ownership`).
pub fn element_ownership(
    central: &Central,
    doc: &Document,
    uid: Uid,
) -> Result<Option<OwnershipRecord>, Failure> {
    if let Some(r) = central.owner_of(OwnershipKey::Uid(uid))? {
        return Ok(Some(r));
    }
    match doc.find_uid(uid).and_then(|e| workset_key(doc, e)) {
        Some(w) => central.owner_of(w),
        None => Ok(None),
    }
}

/// What `relinquish_elements` gave back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Relinquished {
    /// The keys released.
    pub released: Vec<OwnershipKey>,
    /// Asked-for elements I hold only through a workset: kept, since
    /// giving them back means relinquishing that workset.
    pub through_workset: Vec<Uid>,
}

/// Give back my ownership (`relinquish_elements`): of `elements`, or of
/// every key I hold when `None`. Refused with `unsynced_changes`, releasing
/// nothing, when one of them has changes not yet synchronised in `current`.
pub fn relinquish_elements(
    ownership: &CentralOwnership,
    current: &Document,
    elements: Option<&[Uid]>,
) -> Result<Relinquished, Failure> {
    let me = ownership.owner();
    let central = ownership.central();
    let mut through_workset = Vec::new();
    let mine: Vec<OwnershipKey> = match elements {
        None => central
            .ownership()?
            .into_iter()
            .filter(|r| r.owner == *me)
            .map(|r| r.key)
            .collect(),
        Some(uids) => {
            let mut keys = Vec::new();
            for u in uids {
                let key = OwnershipKey::Uid(*u);
                match central.owner_of(key)? {
                    Some(r) if r.owner == *me => keys.push(key),
                    Some(_) => {}
                    None => {
                        if element_ownership(central, current, *u)?.is_some_and(|r| r.owner == *me)
                        {
                            through_workset.push(*u);
                        }
                    }
                }
            }
            keys
        }
    };
    let unsynced = ownership.unsynced(current)?;
    let blocked: Vec<String> = mine
        .iter()
        .filter(|k| unsynced.contains(k))
        .map(|k| k.to_string())
        .collect();
    if !blocked.is_empty() {
        return Err(failure(
            UNSYNCED_CHANGES,
            format!(
                "synchronise or discard the changes first: {}",
                blocked.join(", ")
            ),
        ));
    }
    let mut released = Vec::new();
    for key in mine {
        if central.release_ownership(key, me)? {
            released.push(key);
        }
    }
    Ok(Relinquished {
        released,
        through_workset,
    })
}

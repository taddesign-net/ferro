//! Editing requests (ADR 0020 §4.7): `requests/<uid>.json` names the owner;
//! the owner grants (ownership moves to the requester) or denies; a
//! pending request expires.

use crate::borrow::{element_ownership, workset_key, CentralOwnership};
use crate::central::Central;
use crate::files::unix_now;
use crate::ownership::{Owner, OwnershipKey};
use crate::{failure, INVALID_CENTRAL, OWNED_BY_OTHER, REQUEST_EXPIRED, UNSYNCED_CHANGES};
use ferro_core::model::{Document, Uid};
use ferro_core::ops::Failure;
use serde::{Deserialize, Serialize};

/// Default life of an editing request, in seconds (24 h).
pub const REQUEST_EXPIRES_AFTER: u64 = 86_400;

/// Where an editing request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestStatus {
    /// Waiting for the owner.
    Pending,
    /// The owner gave the elements to the requester.
    Granted,
    /// The owner kept them.
    Denied,
}

/// One `requests/<uid>.json`: who asks whom for which elements.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditingRequest {
    /// The request's uid, also its file name under `requests/`.
    pub uid: Uid,
    /// The requester.
    pub from: Owner,
    /// The owner asked.
    pub to: Owner,
    /// The elements asked for, by uid.
    pub elements: Vec<Uid>,
    /// The requester's note to the owner.
    pub message: Option<String>,
    /// Unix time in seconds when the request was made.
    pub since: u64,
    /// Unix time in seconds from which a pending request is expired.
    pub expires: u64,
    pub status: RequestStatus,
}

impl EditingRequest {
    /// `true` when still pending at `now` (Unix seconds) but past its expiry.
    pub fn is_expired(&self, now: u64) -> bool {
        self.status == RequestStatus::Pending && now >= self.expires
    }

    fn to_bytes(&self) -> Result<Vec<u8>, Failure> {
        serde_json::to_vec_pretty(self).map_err(|e| failure(INVALID_CENTRAL, e.to_string()))
    }
}

fn read(central: &Central, uid: Uid) -> Result<EditingRequest, Failure> {
    let bytes = central
        .read_request(uid)?
        .ok_or_else(|| failure(REQUEST_EXPIRED, format!("request {uid} does not exist")))?;
    let r: EditingRequest = serde_json::from_slice(&bytes)
        .map_err(|e| failure(INVALID_CENTRAL, format!("requests/{uid}.json: {e}")))?;
    if r.uid != uid {
        return Err(failure(
            INVALID_CENTRAL,
            format!("requests/{uid}.json names request {}", r.uid),
        ));
    }
    Ok(r)
}

/// Ask the owners of `elements` for them (`request_elements`): one pending
/// request per owner, expiring `expires_after` seconds from now. Elements
/// that are free or already mine need no request.
pub fn request_elements(
    ownership: &CentralOwnership,
    doc: &Document,
    elements: &[Uid],
    message: Option<&str>,
    expires_after: u64,
) -> Result<Vec<EditingRequest>, Failure> {
    let me = ownership.owner();
    let central = ownership.central();
    let mut by_owner: Vec<(Owner, Vec<Uid>)> = Vec::new();
    for &u in elements {
        let Some(r) = element_ownership(central, doc, u)? else {
            continue;
        };
        if r.owner == *me {
            continue;
        }
        match by_owner.iter_mut().find(|(o, _)| *o == r.owner) {
            Some((_, list)) => list.push(u),
            None => by_owner.push((r.owner, vec![u])),
        }
    }
    let now = unix_now();
    let mut out = Vec::new();
    for (to, elements) in by_owner {
        let request = EditingRequest {
            uid: Uid(uuid::Uuid::now_v7().as_u128()),
            from: me.clone(),
            to,
            elements,
            message: message.map(str::to_string),
            since: now,
            expires: now.saturating_add(expires_after),
            status: RequestStatus::Pending,
        };
        central.write_request(request.uid, &request.to_bytes()?)?;
        out.push(request);
    }
    Ok(out)
}

/// Answer a request made to me (`set_editing_request`). Granting needs the
/// elements synchronised in `current` (`unsynced_changes` otherwise) and
/// moves their ownership to the requester: my element records are handed
/// over, elements I own through a workset get their own record. A request
/// already answered or expired is `request_expired`.
pub fn set_editing_request(
    ownership: &CentralOwnership,
    current: &Document,
    request: Uid,
    granted: bool,
) -> Result<EditingRequest, Failure> {
    let me = ownership.owner();
    let central = ownership.central();
    let mut r = read(central, request)?;
    if r.to != *me {
        return Err(failure(
            OWNED_BY_OTHER,
            format!("request {request} is addressed to {}", r.to),
        ));
    }
    if r.status != RequestStatus::Pending {
        return Err(failure(
            REQUEST_EXPIRED,
            format!("request {request} was already answered"),
        ));
    }
    if r.is_expired(unix_now()) {
        return Err(failure(
            REQUEST_EXPIRED,
            format!("request {request} has expired"),
        ));
    }
    if granted {
        let unsynced = ownership.unsynced(current)?;
        let changed: Vec<String> = r
            .elements
            .iter()
            .filter(|u| unsynced.contains(&OwnershipKey::Uid(**u)))
            .map(|u| u.to_string())
            .collect();
        if !changed.is_empty() {
            return Err(failure(
                UNSYNCED_CHANGES,
                format!("synchronise these before granting: {}", changed.join(", ")),
            ));
        }
        // Check every element before moving any.
        let mut hand_over = Vec::new();
        let mut claim = Vec::new();
        for &u in &r.elements {
            let key = OwnershipKey::Uid(u);
            match central.owner_of(key)? {
                Some(o) if o.owner == *me => hand_over.push(key),
                Some(o) => {
                    return Err(failure(
                        OWNED_BY_OTHER,
                        format!("{key} is owned by {}", o.owner),
                    ))
                }
                None => {
                    let via = current.find_uid(u).and_then(|e| workset_key(current, e));
                    if let Some(w) = via {
                        if central.owner_of(w)?.is_some_and(|o| o.owner == *me) {
                            claim.push(key);
                        }
                    }
                }
            }
        }
        r.status = RequestStatus::Granted;
        let mut moved = Vec::new();
        let mut claimed = Vec::new();
        let res = grant(
            central,
            &r,
            me,
            &hand_over,
            &claim,
            &mut moved,
            &mut claimed,
        );
        if res.is_err() {
            // All or nothing: give back what moved before the failure.
            for key in moved {
                let _ = central.transfer_ownership(key, &r.from, me);
            }
            for key in claimed {
                let _ = central.release_ownership(key, &r.from);
            }
        }
        res?;
        return Ok(r);
    }
    r.status = RequestStatus::Denied;
    central.write_request(r.uid, &r.to_bytes()?)?;
    Ok(r)
}

/// Move the keys to the requester, then mark the request granted; what
/// moved is recorded for the rollback.
fn grant(
    central: &Central,
    r: &EditingRequest,
    me: &Owner,
    hand_over: &[OwnershipKey],
    claim: &[OwnershipKey],
    moved: &mut Vec<OwnershipKey>,
    claimed: &mut Vec<OwnershipKey>,
) -> Result<(), Failure> {
    for &key in hand_over {
        central.transfer_ownership(key, me, &r.from)?;
        moved.push(key);
    }
    for &key in claim {
        central.claim_ownership(key, &r.from)?;
        claimed.push(key);
    }
    central.write_request(r.uid, &r.to_bytes()?)
}

/// Every editing request in the central, oldest first (`list_editing_requests`).
pub fn list_editing_requests(central: &Central) -> Result<Vec<EditingRequest>, Failure> {
    let mut out = Vec::new();
    for uid in central.request_uids()? {
        out.push(read(central, uid)?);
    }
    out.sort_by_key(|r| (r.since, r.uid));
    Ok(out)
}

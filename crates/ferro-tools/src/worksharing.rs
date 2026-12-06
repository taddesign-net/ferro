//! Worksharing tools and queries (ADR 0020 §8) over `ferro-worksharing`:
//! Save as central, Create local, Synchronize with Central, Reload Latest,
//! relinquish, editing requests, ownership, history and blame. An agent
//! edits with the user's ownership (§3.7): the owner is the local copy's
//! user, the journal and the change set still name the agent. An agent
//! proposal is checked at accept, not when proposed ([`ProposalOwnership`]).

use crate::failures_json;
use ferro_core::model::{Document, ElementId, Uid};
use ferro_core::ops::{ActorKind, ExecContext, Failure, OwnershipCheck, TouchedUid};
use ferro_core::Session;
use ferro_io::LocalCopy;
use ferro_worksharing::{
    Central, CentralOwnership, Conflict, EditingRequest, OwnershipRecord, Relinquish, Side,
    SyncError, SyncOptions, Synced, REQUEST_EXPIRES_AFTER,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// How long `compact_central` waits for the sync lock by default.
const COMPACT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// The worksharing tool and query names, in [`tools`] order.
pub const NAMES: &[&str] = &[
    "create_central",
    "create_local",
    "synchronize_central",
    "reload_central",
    "compact_central",
    "relinquish_elements",
    "request_elements",
    "set_editing_request",
    "get_element_ownership",
    "list_editing_requests",
    "get_element_history",
    "get_blame",
];

/// The open document's local copy, with the ownership check its commits ask.
///
/// Holds the `.fro` path, its `worksharing` table and the check.
#[derive(Debug, Clone)]
pub struct Worksharing {
    path: PathBuf,
    local: LocalCopy,
    check: Arc<CentralOwnership>,
}

impl Worksharing {
    /// The local copy at `path`; `None` when the file is not one.
    pub fn open(path: &Path) -> Result<Option<Worksharing>, Failure> {
        let local = ferro_io::load_local_copy(path).map_err(io)?;
        local.map(|l| Worksharing::new(path, l)).transpose()
    }

    /// The local copy `local` saved at `path`, opening its central.
    fn new(path: &Path, local: LocalCopy) -> Result<Worksharing, Failure> {
        let check = Arc::new(CentralOwnership::open(&local)?);
        Ok(Worksharing {
            path: path.to_path_buf(),
            local,
            check,
        })
    }

    /// The local copy's `.fro` file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The local copy's `worksharing` table.
    pub fn local(&self) -> &LocalCopy {
        &self.local
    }

    /// The ownership check of this local copy, for [`Session::set_ownership`].
    pub fn check(&self) -> Arc<dyn OwnershipCheck> {
        self.check.clone()
    }

    /// Save `session`'s document and journal in place, keeping the `worksharing` table.
    pub fn save(&self, session: &Session) -> Result<(), Failure> {
        ferro_io::save_local_copy(&self.path, session.doc(), session.journal(), &self.local)
            .map_err(io)
    }

    /// Take a finished sync or reload: its document (history cleared, ADR
    /// 0020 §4.4) and table, with a fresh check.
    fn take(&mut self, session: &mut Session, synced: &Synced) -> Result<(), Failure> {
        *self = Worksharing::new(&self.path, synced.local.clone())?;
        session.replace_document(synced.document.clone());
        session.set_ownership(Some(self.check()));
        Ok(())
    }
}

/// The ownership check while an agent proposal is open (ADR 0020 §3.7).
///
/// Every commit is granted and what it touches is recorded; [`accept`]
/// asks the local copy's check once for all of it.
///
/// [`accept`]: ProposalOwnership::accept
pub struct ProposalOwnership {
    inner: Arc<dyn OwnershipCheck>,
    touched: Mutex<Vec<TouchedUid>>,
}

impl ProposalOwnership {
    /// A proposal check that defers to `inner` at accept.
    pub fn new(inner: Arc<dyn OwnershipCheck>) -> ProposalOwnership {
        ProposalOwnership {
            inner,
            touched: Mutex::new(Vec::new()),
        }
    }

    /// Ask the deferred check once for everything the proposal touched.
    ///
    /// `Ok` borrows what is free; `Err` is the refusal (`owned_by_other`…).
    pub fn accept(&self) -> Result<Vec<Uid>, Failure> {
        let touched = self.touched.lock().map(|t| t.clone()).unwrap_or_default();
        if touched.is_empty() {
            return Ok(Vec::new());
        }
        self.inner.check(&touched)
    }
}

impl OwnershipCheck for ProposalOwnership {
    fn check(&self, touched: &[TouchedUid]) -> Result<Vec<Uid>, Failure> {
        if let Ok(mut all) = self.touched.lock() {
            for t in touched {
                if !all.contains(t) {
                    all.push(t.clone());
                }
            }
        }
        Ok(Vec::new())
    }
}

/// Open an agent proposal whose commits are recorded, not checked, until accept.
///
/// The group is named `name`. Returns the check to pass to
/// [`accept_proposal`]; `None` when the document is not a local copy.
pub fn begin_proposal(
    session: &mut Session,
    ws: Option<&Worksharing>,
    name: impl Into<String>,
    ctx: ExecContext,
) -> Option<Arc<ProposalOwnership>> {
    let proposal = ws.map(|w| Arc::new(ProposalOwnership::new(w.check())));
    if let Some(p) = &proposal {
        let check: Arc<dyn OwnershipCheck> = p.clone();
        session.set_ownership(Some(check));
    }
    session.begin_group(name, ctx);
    proposal
}

/// Accept the open proposal, checking everything it touched once.
///
/// Granted, the group becomes one undo step; refused, the whole proposal
/// is rolled back and the refusal returned. The local copy's check is
/// attached again either way.
pub fn accept_proposal(
    session: &mut Session,
    ws: Option<&Worksharing>,
    proposal: Option<&ProposalOwnership>,
) -> Result<(), Failure> {
    let verdict = proposal.map_or(Ok(Vec::new()), ProposalOwnership::accept);
    session.set_ownership(ws.map(Worksharing::check));
    match verdict {
        Ok(_) => {
            session.end_group();
            Ok(())
        }
        Err(f) => {
            session.cancel_group();
            Err(f)
        }
    }
}

/// Reject the open proposal: roll it back and attach the local copy's check again.
pub fn reject_proposal(session: &mut Session, ws: Option<&Worksharing>) {
    session.cancel_group();
    session.set_ownership(ws.map(Worksharing::check));
}

/// Tool definitions (name, description, JSON schema) of [`NAMES`].
pub fn tools() -> Vec<Value> {
    let element = json!({"type": ["integer", "string"], "description": "Element id, or its uid (a deleted element has only its uid)"});
    let elements =
        json!({"type": "array", "items": {"type": "integer"}, "description": "Element ids"});
    let resolutions = json!({"type": "object", "additionalProperties": {"type": "string", "enum": ["mine", "theirs"]}, "description": "How each conflicting path is resolved, from a previous sync_conflict's conflicts: {\"/elements/<uid>/name\": \"mine\"}"});
    vec![
        crate::tool("create_central", "Save the open model as a central (Revit Save as Central, ADR 0020): `central` becomes the central folder and `path` the first local copy, which stays open. The open model is then workshared: edits borrow elements, and other users work in their own local copies (create_local). The central keeps the archived data of its newest `retain_compactions` compactions (default 10; null keeps everything); compact_central deletes older archived change sets and bases. Refused while a proposal is open or when the model already is a local copy. Returns central, path, user, local_copy, synced_seq, retain_compactions.",
            json!({"central": {"type": "string", "description": "Central folder to create on a shared drive"}, "path": {"type": "string", "description": "Local copy .fro file to write"}, "user": {"type": "string", "description": "User name owning edits (default: FERRO_USER, else the OS user)"}, "retain_compactions": {"type": ["integer", "null"], "minimum": 0, "default": ferro_worksharing::DEFAULT_RETAIN_COMPACTIONS, "description": "How many past compactions keep their archived change sets and base (default 10; 0 keeps no archive; null keeps everything and never deletes). Cannot be changed later"}}),
            &["central", "path"]),
        crate::tool("create_local", "Make a local copy of a central and open it (Revit Create Local): the central's latest state, a fresh local copy, empty undo. Unsaved changes of the open model are dropped.",
            json!({"central": {"type": "string", "description": "Central folder"}, "path": {"type": "string", "description": "Local copy .fro file to write"}, "user": {"type": "string", "description": "User name owning edits (default: FERRO_USER, else the OS user)"}}),
            &["central", "path"]),
        crate::tool("synchronize_central", "Synchronize with Central (ADR 0020 §4.4): pull the others' changes, merge, write this copy's changes as one change set, give back ownership as `relinquish` says (all by default), and save the local copy. Undo is cleared. A path both sides changed stops it with ferro.worksharing.sync_conflict and `conflicts`; call again with `resolutions`. Returns pulled (seqs), written (seq or null), compacted, synced_seq, warnings.",
            json!({"comment": {"type": "string"}, "relinquish": {"type": "object", "description": "What to give back (each default true)", "properties": {"borrowed": {"type": "boolean"}, "user_worksets": {"type": "boolean"}, "standards": {"type": "boolean"}, "view_worksets": {"type": "boolean"}, "family_worksets": {"type": "boolean"}}}, "resolutions": resolutions.clone()}),
            &[]),
        crate::tool("reload_central", "Reload Latest (ADR 0020 §4.5): pull and merge the others' changes as a sync does, write nothing to the central, and save the local copy; this copy's changes stay unsynchronised. Undo is cleared. Conflicts as synchronize_central.",
            json!({"resolutions": resolutions}),
            &[]),
        crate::tool("compact_central", "Compact Central (ADR 0020 §4.8, §13): under the central's sync lock, move the change sets and bases older than the central's current base into its archive/ folder, then DELETE the oldest archived compactions beyond the central's retain_compactions (set by create_central; a central with null, or one made before retention, never deletes). Deleted data is gone for good: get_element_history and get_blame show an archived_and_removed row (through_seq) in its place, and a copy synced before it syncs from its own sync base. Only this tool deletes; the automatic compaction during a sync only archives. The open model and its undo are unchanged. Calling it again with nothing new before the base moves nothing (and finishes a deletion an earlier call left unfinished). Refused with ferro.worksharing.central_busy, moving and deleting nothing, while another sync holds the lock past `wait_s` or is still writing a change set. Returns base_seq, change_sets (archived seqs), bases (archived seqs), removed {change_sets, bases} (deleted seqs).",
            json!({"wait_s": {"type": "number", "minimum": 0, "description": "Seconds to wait for another sync to finish (default 30)"}}),
            &[]),
        crate::tool("relinquish_elements", "Give back ownership of `elements`, or of everything this copy holds when omitted. Refused with ferro.worksharing.unsynced_changes, releasing nothing, when one has changes not yet synchronised. Returns released (ownership keys) and through_workset (elements held only through an editable workset, kept).",
            json!({"elements": elements.clone()}),
            &[]),
        crate::tool("request_elements", "Ask the owners of `elements` for them (Revit editing request): one pending request per owner. Elements that are free or already this copy's need none. Returns the requests made.",
            json!({"elements": elements, "message": {"type": "string"}, "expires_after_s": {"type": "integer", "minimum": 1, "description": "Seconds until the request expires (default 86400)"}}),
            &["elements"]),
        crate::tool("set_editing_request", "Grant or deny an editing request made to this copy. Granting needs the elements synchronised (ferro.worksharing.unsynced_changes otherwise) and moves their ownership to the requester; an answered or expired request is ferro.worksharing.request_expired. Returns the request.",
            json!({"request": {"type": "string", "description": "Request uid (from list_editing_requests)"}, "granted": {"type": "boolean"}}),
            &["request", "granted"]),
        crate::tool("get_element_ownership", "Who owns an element in the central: its own record, else its workset's. Returns owner {user, local_copy} or null, key, since (Unix s) and mine.",
            json!({"element": element.clone()}),
            &["element"]),
        crate::tool("list_editing_requests", "Every editing request in the central, oldest first, with to_me / from_me flags.",
            json!({}),
            &[]),
        crate::tool("get_element_history", "The change sets that touched an element, newest first: seq, change_set, author {user, local_copy, agent}, time, comment, paths. When older change sets were deleted by compact_central, the last row is {archived_and_removed: {through_seq}} (the history before that seq is gone).",
            json!({"element": element.clone()}),
            &["element"]),
        crate::tool("get_blame", "For each property path of an element, sorted by path, the change set that last set it: path, seq, author, time, comment, removed. A path whose last setter was deleted by compact_central is {path, archived_and_removed: {through_seq}}. Paths no change set touched have no line.",
            json!({"element": element}),
            &["element"]),
    ]
}

/// Run a worksharing tool; `None` when `name` is not one.
///
/// `ws` is the open document's local copy, set by `create_central` /
/// `create_local`; the session's ownership check follows it.
pub fn call(
    ws: &mut Option<Worksharing>,
    session: &mut Session,
    ctx: &ExecContext,
    name: &str,
    args: &Value,
) -> Option<Result<Value, Value>> {
    if !NAMES.contains(&name) {
        return None;
    }
    if session.in_group() && !name.starts_with("get_") && !name.starts_with("list_") {
        return Some(err(format!(
            "{name} is not available while a proposal or group is open; accept or reject it first"
        )));
    }
    Some(match name {
        "create_central" | "create_local" => create(ws, session, name, args),
        _ => match ws {
            None => err(format!(
                "{name} needs a workshared model: open a local copy, or use create_central / create_local"
            )),
            Some(w) => on_local(w, session, ctx, name, args),
        },
    })
}

fn create(
    ws: &mut Option<Worksharing>,
    session: &mut Session,
    name: &str,
    args: &Value,
) -> Result<Value, Value> {
    let central = path_arg(args, "central")?;
    let path = path_arg(args, "path")?;
    let user = match args.get("user").and_then(Value::as_str) {
        Some(u) if !u.trim().is_empty() => u.trim().to_string(),
        Some(_) => return err("user must not be empty".into()),
        None => default_user()?,
    };
    let local = if name == "create_central" {
        if ws.is_some() {
            return err("the model is already a local copy of a central".into());
        }
        let retain = retain_compactions(args)?;
        let (_, local) = ferro_worksharing::create_central_retaining(
            &central,
            session.doc(),
            session.journal(),
            &path,
            &user,
            retain,
        )
        .map_err(|f| refused(&f))?;
        local
    } else {
        let c = Central::open(&central).map_err(|f| refused(&f))?;
        let (doc, local) = ferro_worksharing::create_local(&c, &path, &user, session.kernel())
            .map_err(|f| refused(&f))?;
        session.replace_document(doc);
        local
    };
    let w = Worksharing::new(&path, local).map_err(|f| refused(&f))?;
    session.set_ownership(Some(w.check()));
    let retain = w
        .check
        .central()
        .info()
        .map(|i| i.retain_compactions)
        .map_err(|f| refused(&f))?;
    let out = json!({
        "central": central,
        "path": path,
        "user": w.local.user,
        "local_copy": w.local.local_copy,
        "synced_seq": w.local.synced_seq,
        "retain_compactions": retain,
    });
    *ws = Some(w);
    Ok(out)
}

fn on_local(
    w: &mut Worksharing,
    session: &mut Session,
    ctx: &ExecContext,
    name: &str,
    args: &Value,
) -> Result<Value, Value> {
    let central = w.check.central().clone();
    let me = w.check.owner().clone();
    match name {
        "synchronize_central" | "reload_central" => {
            let resolutions = resolutions(args)?;
            let r = if name == "synchronize_central" {
                let options = SyncOptions {
                    comment: str_arg(args, "comment"),
                    relinquish: relinquish(args)?,
                    resolutions,
                    agent: match &ctx.actor.kind {
                        ActorKind::Agent { .. } => Some(ctx.actor.name.clone()),
                        _ => None,
                    },
                    ..SyncOptions::default()
                };
                ferro_worksharing::synchronize_central(
                    &w.path,
                    session.doc(),
                    session.journal(),
                    &options,
                    session.kernel(),
                )
            } else {
                ferro_worksharing::reload_central(
                    &w.path,
                    session.doc(),
                    session.journal(),
                    &resolutions,
                    session.kernel(),
                )
            };
            let synced = r.map_err(|e| sync_refused(&e))?;
            w.take(session, &synced).map_err(|f| refused(&f))?;
            Ok(json!({
                "pulled": synced.pulled,
                "written": synced.written,
                "compacted": synced.compacted,
                "synced_seq": synced.local.synced_seq,
                "warnings": failures_json(&synced.warnings),
            }))
        }
        "compact_central" => {
            let wait = match args.get("wait_s") {
                None | Some(Value::Null) => COMPACT_WAIT,
                Some(v) => match v.as_f64().map(std::time::Duration::try_from_secs_f64) {
                    Some(Ok(d)) => d,
                    _ => return err("wait_s must be a number of seconds, 0 or more".into()),
                },
            };
            let done =
                ferro_worksharing::compact_central(&w.path, wait).map_err(|f| refused(&f))?;
            Ok(json!({
                "base_seq": done.base_seq,
                "change_sets": done.change_sets,
                "bases": done.bases,
                "removed": done.removed,
            }))
        }
        "relinquish_elements" => {
            let uids = match args.get("elements") {
                None | Some(Value::Null) => None,
                Some(_) => Some(element_uids(session.doc(), args)?),
            };
            let r =
                ferro_worksharing::relinquish_elements(&w.check, session.doc(), uids.as_deref())
                    .map_err(|f| refused(&f))?;
            Ok(json!({
                "released": r.released.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "through_workset": ids_of(session.doc(), &r.through_workset),
            }))
        }
        "request_elements" => {
            let uids = element_uids(session.doc(), args)?;
            let expires = match args.get("expires_after_s") {
                None | Some(Value::Null) => REQUEST_EXPIRES_AFTER,
                Some(v) => match v.as_u64() {
                    Some(n) if n > 0 => n,
                    _ => {
                        return err(
                            "expires_after_s must be a whole number of seconds above 0".into()
                        )
                    }
                },
            };
            let made = ferro_worksharing::request_elements(
                &w.check,
                session.doc(),
                &uids,
                str_arg(args, "message").as_deref(),
                expires,
            )
            .map_err(|f| refused(&f))?;
            let requests: Vec<Value> = made
                .iter()
                .map(|r| request_json(session.doc(), r, &me))
                .collect();
            Ok(json!({ "requests": requests }))
        }
        "set_editing_request" => {
            let uid = uid_arg(args, "request")?;
            let Some(granted) = args.get("granted").and_then(Value::as_bool) else {
                return err("granted must be true or false".into());
            };
            let r = ferro_worksharing::set_editing_request(&w.check, session.doc(), uid, granted)
                .map_err(|f| refused(&f))?;
            Ok(request_json(session.doc(), &r, &me))
        }
        "get_element_ownership" => {
            let (uid, id) = element_arg(session.doc(), args)?;
            let r = ferro_worksharing::element_ownership(&central, session.doc(), uid)
                .map_err(|f| refused(&f))?;
            Ok(ownership_json(uid, id, r.as_ref(), &me))
        }
        "list_editing_requests" => {
            let all =
                ferro_worksharing::list_editing_requests(&central).map_err(|f| refused(&f))?;
            let requests: Vec<Value> = all
                .iter()
                .map(|r| request_json(session.doc(), r, &me))
                .collect();
            Ok(json!({ "requests": requests }))
        }
        "get_element_history" => {
            let (uid, id) = element_arg(session.doc(), args)?;
            let h = ferro_worksharing::element_history(&central, uid).map_err(|f| refused(&f))?;
            Ok(json!({"element": id, "uid": uid, "history": h.to_rows()}))
        }
        "get_blame" => {
            let (uid, id) = element_arg(session.doc(), args)?;
            let b = ferro_worksharing::element_blame(&central, uid).map_err(|f| refused(&f))?;
            Ok(json!({"element": id, "uid": uid, "blame": b.to_rows()}))
        }
        other => err(format!("unknown tool: {other}")),
    }
}

fn err<T>(m: String) -> Result<T, Value> {
    Err(json!({ "error": m }))
}

fn refused(f: &Failure) -> Value {
    json!({"error": f.message.clone(), "failures": failures_json(std::slice::from_ref(f))})
}

fn sync_refused(e: &SyncError) -> Value {
    let mut v = refused(&e.failure);
    if !e.conflicts.is_empty() {
        v["conflicts"] = e.conflicts.iter().map(conflict_json).collect();
    }
    v
}

fn io(e: ferro_io::IoError) -> Failure {
    Failure::error(e.code, e.message, Vec::new())
}

/// The user who owns edits when none is given: `FERRO_USER`, else the OS user.
fn default_user() -> Result<String, Value> {
    ["FERRO_USER", "USER", "USERNAME"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
        .map(|v| v.trim().to_string())
        .ok_or_else(|| json!({"error": "no user name: pass user"}))
}

fn path_arg(args: &Value, key: &str) -> Result<PathBuf, Value> {
    match args.get(key).and_then(Value::as_str) {
        Some(p) if !p.trim().is_empty() => Ok(PathBuf::from(p)),
        _ => Err(json!({ "error": format!("missing {key}") })),
    }
}

fn str_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_string)
}

fn uid_arg(args: &Value, key: &str) -> Result<Uid, Value> {
    args.get(key)
        .and_then(Value::as_str)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| json!({ "error": format!("{key} must be a uid (8-4-4-4-12)") }))
}

fn not_found(what: &str) -> Value {
    let m = format!("no element {what}");
    json!({"error": m, "failures": [{"severity": "error", "code": "ferro.model.not_found", "message": m, "elements": []}]})
}

/// `element` as an id in `doc` or a uid (kept for deleted elements): its
/// uid, and its id when it is in `doc`.
fn element_arg(doc: &Document, args: &Value) -> Result<(Uid, Option<ElementId>), Value> {
    match args.get("element") {
        Some(Value::String(s)) => match s.parse::<Uid>() {
            Ok(u) => Ok((u, doc.find_uid(u).map(|e| e.id))),
            Err(_) => match s.parse::<u64>() {
                Ok(n) => id_uid(doc, ElementId(n)).map(|u| (u, Some(ElementId(n)))),
                Err(_) => Err(not_found(s)),
            },
        },
        Some(v) => match v.as_u64() {
            Some(n) => id_uid(doc, ElementId(n)).map(|u| (u, Some(ElementId(n)))),
            None => Err(json!({"error": "element must be an id or a uid"})),
        },
        None => Err(json!({"error": "missing element"})),
    }
}

fn id_uid(doc: &Document, id: ElementId) -> Result<Uid, Value> {
    doc.get(id)
        .map(|e| e.uid)
        .ok_or_else(|| not_found(&id.0.to_string()))
}

fn element_uids(doc: &Document, args: &Value) -> Result<Vec<Uid>, Value> {
    let ids: Vec<ElementId> = args
        .get("elements")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .ok_or_else(|| json!({"error": "elements must be a list of element ids"}))?;
    ids.into_iter().map(|id| id_uid(doc, id)).collect()
}

/// The ids in `doc` of `uids`, or the uid of one no longer there.
fn ids_of(doc: &Document, uids: &[Uid]) -> Vec<Value> {
    uids.iter()
        .map(|u| doc.find_uid(*u).map_or_else(|| json!(u), |e| json!(e.id)))
        .collect()
}

fn resolutions(args: &Value) -> Result<BTreeMap<String, Side>, Value> {
    let mut out = BTreeMap::new();
    match args.get("resolutions") {
        None | Some(Value::Null) => {}
        Some(Value::Object(m)) => {
            for (path, side) in m {
                let side = match side.as_str() {
                    Some("mine") => Side::Mine,
                    Some("theirs") => Side::Theirs,
                    _ => {
                        return err(format!(
                            "resolution of {path} must be \"mine\" or \"theirs\""
                        ))
                    }
                };
                out.insert(path.clone(), side);
            }
        }
        Some(_) => {
            return err("resolutions must be an object of path: \"mine\" | \"theirs\"".into())
        }
    }
    Ok(out)
}

fn relinquish(args: &Value) -> Result<Relinquish, Value> {
    let mut r = Relinquish::default();
    let Some(v) = args.get("relinquish").filter(|v| !v.is_null()) else {
        return Ok(r);
    };
    let Some(m) = v.as_object() else {
        return err("relinquish must be an object of booleans".into());
    };
    for (k, v) in m {
        let Some(b) = v.as_bool() else {
            return err(format!("relinquish.{k} must be true or false"));
        };
        match k.as_str() {
            "borrowed" => r.borrowed = b,
            "user_worksets" => r.user_worksets = b,
            "standards" => r.standards = b,
            "view_worksets" => r.view_worksets = b,
            "family_worksets" => r.family_worksets = b,
            other => return err(format!("unknown relinquish option {other}")),
        }
    }
    Ok(r)
}

fn ownership_json(
    uid: Uid,
    id: Option<ElementId>,
    r: Option<&OwnershipRecord>,
    me: &ferro_worksharing::Owner,
) -> Value {
    match r {
        None => json!({"element": id, "uid": uid, "owner": null, "mine": false}),
        Some(r) => json!({
            "element": id,
            "uid": uid,
            "owner": r.owner,
            "key": r.key.to_string(),
            "since": r.since,
            "mine": r.owner == *me,
        }),
    }
}

fn request_json(doc: &Document, r: &EditingRequest, me: &ferro_worksharing::Owner) -> Value {
    json!({
        "request": r.uid,
        "from": r.from,
        "to": r.to,
        "elements": ids_of(doc, &r.elements),
        "message": r.message,
        "since": r.since,
        "expires": r.expires,
        "status": r.status,
        "to_me": r.to == *me,
        "from_me": r.from == *me,
    })
}

/// `create_central`'s `retain_compactions`: absent is the default (10),
/// null keeps everything, otherwise an integer 0 or more.
fn retain_compactions(args: &Value) -> Result<Option<u32>, Value> {
    match args.get("retain_compactions") {
        None => Ok(Some(ferro_worksharing::DEFAULT_RETAIN_COMPACTIONS)),
        Some(Value::Null) => Ok(None),
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(n) => Ok(Some(n)),
            None => err("retain_compactions must be an integer 0 or more, or null".into()),
        },
    }
}

fn conflict_json(c: &Conflict) -> Value {
    json!({"path": c.path, "mine": c.mine, "theirs": c.theirs})
}

#[cfg(test)]
#[path = "worksharing_tests.rs"]
mod tests;

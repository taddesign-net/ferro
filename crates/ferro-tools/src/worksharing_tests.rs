use super::*;
use ferro_core::ops::{Actor, SequentialIds};
use ferro_worksharing::{OWNED_BY_OTHER, UNSYNCED_CHANGES};
use std::path::Path;

/// One user at one local copy, calling tools as the MCP server does.
struct Desk {
    s: Session,
    ws: Option<Worksharing>,
}

impl Desk {
    fn new(first_id: u64) -> Desk {
        Desk {
            s: Session::new(
                Document::new("Shared"),
                Box::new(SequentialIds::new(first_id)),
            ),
            ws: None,
        }
    }

    fn call(&mut self, ctx: &ExecContext, name: &str, args: Value) -> Result<Value, Value> {
        call(&mut self.ws, &mut self.s, ctx, name, &args)
            .or_else(|| crate::call(&mut self.s, ctx, name, &args))
            .expect("a tool")
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(&ExecContext::user(), name, args)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    fn fail(&mut self, name: &str, args: Value) -> Value {
        let before = self.s.doc().clone();
        let e = self
            .call(&ExecContext::user(), name, args)
            .expect_err("refused");
        assert_eq!(self.s.doc(), &before, "{name} refused, nothing changed");
        e
    }

    /// The id here of the element with `uid`.
    fn id(&self, uid: Uid) -> ElementId {
        self.s.doc().find_uid(uid).map(|e| e.id).expect("element")
    }

    fn name(&self, uid: Uid) -> String {
        self.s
            .doc()
            .find_uid(uid)
            .and_then(|e| e.name.clone())
            .unwrap_or_default()
    }

    /// An agent proposal of `set_name`, then accept.
    fn propose_rename(&mut self, uid: Uid, name: &str) -> Result<(), Failure> {
        let ctx = agent();
        let id = self.id(uid);
        let p = begin_proposal(
            &mut self.s,
            self.ws.as_ref(),
            "AI proposal (Claude)",
            ctx.clone(),
        );
        let r = crate::call(
            &mut self.s,
            &ctx,
            "set_name",
            &json!({"element": id, "name": name}),
        )
        .expect("a tool");
        assert!(r.is_ok(), "not checked when proposed: {r:?}");
        assert_eq!(self.name(uid), name, "the proposal shows the change");
        accept_proposal(&mut self.s, self.ws.as_ref(), p.as_deref())
    }
}

fn agent() -> ExecContext {
    ExecContext {
        actor: Actor::agent("Claude", "claude-opus-5-5"),
        ..ExecContext::user()
    }
}

fn code(e: &Value) -> &str {
    e["failures"][0]["code"].as_str().unwrap_or("")
}

fn wall(d: &mut Desk, x: f64) -> Uid {
    let r = d.ok(
        "create_wall",
        json!({"start": [x, 0, 0], "end": [x + 4000.0, 0, 0], "height": "3m"}),
    );
    let id: ElementId = serde_json::from_value(r["result"]["element"].clone()).unwrap();
    d.s.doc().get(id).unwrap().uid
}

/// A central with two walls made by An, and Binh's local copy of it.
fn shared(dir: &Path) -> (Desk, Desk, Uid, Uid, PathBuf) {
    let mut an = Desk::new(1);
    let w1 = wall(&mut an, 0.0);
    let w2 = wall(&mut an, 10_000.0);
    let central = dir.join("Shared.ferro-central");
    let r = an.ok(
        "create_central",
        json!({"central": central, "path": dir.join("an.fro"), "user": "An"}),
    );
    assert_eq!(r["user"], "An");
    assert_eq!(r["synced_seq"], 0);
    assert_eq!(r["retain_compactions"], 10, "the default: {r}");
    let mut binh = Desk::new(50_000);
    let r = binh.ok(
        "create_local",
        json!({"central": central, "path": dir.join("binh.fro"), "user": "Binh"}),
    );
    assert_eq!(r["user"], "Binh");
    assert!(
        binh.s.doc().find_uid(w1).is_some(),
        "the local copy has the walls"
    );
    (an, binh, w1, w2, central)
}

/// ADR 0020 §3.7, §8: An borrows a wall by editing it; Binh's agent
/// proposal on it is not checked when proposed but fails at accept with
/// `owned_by_other` naming An, and is rolled back whole.
#[test]
fn worksharing_agent_proposal_on_a_wall_owned_by_another_user_fails_at_accept() {
    let dir = tempfile::tempdir().unwrap();
    let (mut an, mut binh, w1, w2, _) = shared(dir.path());
    let id = an.id(w1);
    an.ok("set_name", json!({"element": id, "name": "North"}));

    let o = binh.ok("get_element_ownership", json!({"element": binh.id(w1)}));
    assert_eq!(o["owner"]["user"], "An", "{o}");
    assert_eq!(o["mine"], false);
    let e = binh.fail("set_name", json!({"element": binh.id(w1), "name": "Mine"}));
    assert_eq!(code(&e), OWNED_BY_OTHER, "{e}");

    let depth = binh.s.undo_depth();
    let f = binh
        .propose_rename(w1, "Proposed")
        .expect_err("refused at accept");
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("An"), "{}", f.message);
    assert!(!binh.s.in_group(), "the proposal is closed");
    assert_eq!(binh.s.undo_depth(), depth, "no undo step");
    assert_ne!(binh.name(w1), "Proposed", "rolled back");

    // A free, up-to-date wall: the agent's proposal borrows it at accept,
    // as the user (the journal still names the agent).
    binh.propose_rename(w2, "East").expect("granted");
    assert_eq!(binh.name(w2), "East");
    assert_eq!(binh.s.undo_depth(), depth + 1);
    let o = binh.ok("get_element_ownership", json!({"element": binh.id(w2)}));
    assert_eq!(o["owner"]["user"], "Binh", "the user's ownership: {o}");
    assert_eq!(o["mine"], true);
    let last = binh.s.journal().last().unwrap();
    assert_eq!(last.actor.name, "Claude");
}

/// Request, sync, grant, reload, then history and blame: every tool and
/// query of ADR 0020 §8 through the tool layer.
#[test]
fn worksharing_request_grant_sync_and_history() {
    let dir = tempfile::tempdir().unwrap();
    let (mut an, mut binh, w1, _, _) = shared(dir.path());
    let id = an.id(w1);
    an.ok("set_name", json!({"element": id, "name": "North"}));

    let r = binh.ok(
        "request_elements",
        json!({"elements": [binh.id(w1)], "message": "May I?", "expires_after_s": 600}),
    );
    let req = r["requests"][0].clone();
    assert_eq!(req["to"]["user"], "An", "{r}");
    assert_eq!(req["from_me"], true);
    assert_eq!(req["status"], "pending");

    let l = an.ok("list_editing_requests", json!({}));
    assert_eq!(l["requests"][0]["to_me"], true, "{l}");
    let e = an.fail(
        "set_editing_request",
        json!({"request": req["request"], "granted": true}),
    );
    assert_eq!(
        code(&e),
        UNSYNCED_CHANGES,
        "grant needs the wall synced: {e}"
    );

    let s = an.ok(
        "synchronize_central",
        json!({"comment": "rename", "relinquish": {"borrowed": false}}),
    );
    assert_eq!(s["written"], 1, "{s}");
    assert_eq!(s["synced_seq"], 1);
    assert_eq!(an.s.undo_depth(), 0, "undo cleared by a sync");
    let g = an.ok(
        "set_editing_request",
        json!({"request": req["request"], "granted": true}),
    );
    assert_eq!(g["status"], "granted", "{g}");

    let r = binh.ok("reload_central", json!({}));
    assert_eq!(r["pulled"], json!([1]), "{r}");
    assert_eq!(binh.name(w1), "North");
    binh.propose_rename(w1, "North wall")
        .expect("granted to Binh");
    let s = binh
        .call(
            &agent(),
            "synchronize_central",
            json!({"comment": "by agent"}),
        )
        .expect("synced");
    assert_eq!(s["written"], 2, "{s}");

    let h = binh.ok("get_element_history", json!({"element": binh.id(w1)}));
    let entries = h["history"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{h}");
    assert_eq!(entries[0]["seq"], 2, "newest first");
    assert_eq!(entries[0]["author"]["user"], "Binh");
    assert_eq!(entries[0]["author"]["agent"], "Claude");
    assert_eq!(entries[1]["author"]["user"], "An");
    let b = an.ok("get_blame", json!({"element": w1.to_string()}));
    let name = b["blame"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["path"].as_str().is_some_and(|p| p.ends_with("/name")))
        .cloned()
        .unwrap();
    assert_eq!(name["seq"], 2, "{b}");
    assert_eq!(name["comment"], "by agent");

    let r = binh.ok("relinquish_elements", json!({}));
    assert!(
        r["released"].as_array().unwrap().is_empty(),
        "the sync gave everything back: {r}"
    );
}

/// Refusals change nothing and say why: no local copy, a second central,
/// an open proposal, bad ids, uids, booleans and options.
#[test]
fn worksharing_refusals() {
    let mut lone = Desk::new(1);
    let w = wall(&mut lone, 0.0);
    let e = lone.fail("get_element_ownership", json!({"element": lone.id(w)}));
    assert!(
        e["error"].as_str().unwrap().contains("create_central"),
        "{e}"
    );
    let e = lone.fail("create_central", json!({"path": "x.fro"}));
    assert_eq!(e["error"], "missing central");

    let dir = tempfile::tempdir().unwrap();
    let (mut an, mut binh, w1, _, central) = shared(dir.path());
    let e = an.fail(
        "create_central",
        json!({"central": dir.path().join("again"), "path": dir.path().join("x.fro"), "user": "An"}),
    );
    assert!(e["error"].as_str().unwrap().contains("already"), "{e}");
    let e = binh.fail(
        "create_local",
        json!({"central": central, "path": dir.path().join("y.fro"), "user": " "}),
    );
    assert_eq!(e["error"], "user must not be empty");

    an.s.begin_group("AI proposal", agent());
    let e = an.call(&ExecContext::user(), "synchronize_central", json!({}));
    assert!(e.unwrap_err()["error"]
        .as_str()
        .unwrap()
        .contains("proposal"));
    assert!(
        an.call(
            &ExecContext::user(),
            "get_element_ownership",
            json!({"element": an.id(w1)})
        )
        .is_ok(),
        "queries work inside a proposal"
    );
    an.s.cancel_group();

    let e = binh.fail("get_element_ownership", json!({"element": 999_999}));
    assert_eq!(code(&e), "ferro.model.not_found", "{e}");
    let e = binh.fail("get_element_history", json!({"element": "not-a-uid"}));
    assert_eq!(code(&e), "ferro.model.not_found", "{e}");
    let e = binh.fail(
        "set_editing_request",
        json!({"request": "nope", "granted": true}),
    );
    assert!(e["error"].as_str().unwrap().contains("uid"), "{e}");
    let e = binh.fail(
        "set_editing_request",
        json!({"request": w1.to_string(), "granted": "yes"}),
    );
    assert_eq!(e["error"], "granted must be true or false");
    let e = binh.fail(
        "request_elements",
        json!({"elements": [binh.id(w1)], "expires_after_s": 0}),
    );
    assert!(
        e["error"].as_str().unwrap().contains("expires_after_s"),
        "{e}"
    );
    let e = binh.fail(
        "synchronize_central",
        json!({"resolutions": {"/elements": "both"}}),
    );
    assert!(e["error"].as_str().unwrap().contains("mine"), "{e}");
    let e = binh.fail(
        "synchronize_central",
        json!({"relinquish": {"borrowed": 1}}),
    );
    assert_eq!(e["error"], "relinquish.borrowed must be true or false");
    let e = binh.fail("synchronize_central", json!({"relinquish": {"all": true}}));
    assert_eq!(e["error"], "unknown relinquish option all");
    // A deleted element's history is asked by uid.
    let h = binh.ok(
        "get_element_history",
        json!({"element": Uid(7).to_string()}),
    );
    assert_eq!(h["history"], json!([]));
    assert_eq!(h["element"], Value::Null);
}

/// Without a local copy a proposal is a plain group: accept commits it.
#[test]
fn worksharing_proposal_without_a_central_commits() {
    let mut d = Desk::new(1);
    let w = wall(&mut d, 0.0);
    d.propose_rename(w, "Free").expect("nothing to check");
    assert_eq!(d.name(w), "Free");
    assert!(!d.s.in_group());
    let p = begin_proposal(&mut d.s, None, "AI proposal", agent());
    assert!(p.is_none());
    let id = d.id(w);
    crate::call(
        &mut d.s,
        &agent(),
        "set_name",
        &json!({"element": id, "name": "Gone"}),
    )
    .unwrap()
    .unwrap();
    reject_proposal(&mut d.s, None);
    assert_eq!(d.name(w), "Free", "rejected");
}

fn files(dir: &Path) -> Vec<String> {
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

/// ADR 0020 §4.8, §8: `compact_central` archives the change sets and bases
/// before the base and never deletes; a copy synced before it still pulls;
/// a second call moves nothing; a busy central refuses and moves nothing.
#[test]
fn worksharing_compact_central_archives_and_never_deletes() {
    use ferro_worksharing::{Owner, CENTRAL_BUSY};
    let dir = tempfile::tempdir().unwrap();
    let (mut an, mut binh, w1, w2, central) = shared(dir.path());
    let names = tools();
    let t = names
        .iter()
        .find(|t| t["name"] == "compact_central")
        .expect("compact_central is listed");
    let d = t["description"].as_str().unwrap_or_default();
    assert!(d.contains("DELETE") && d.contains("retain_compactions") && d.contains(CENTRAL_BUSY));

    // An writes set 1, and the sync moves the base to 1 (as auto-compaction does).
    let id = an.id(w1);
    an.ok("set_name", json!({"element": id, "name": "A"}));
    let path = an.ws.as_ref().unwrap().path().to_path_buf();
    let options = SyncOptions {
        compact_after: 1,
        ..SyncOptions::default()
    };
    let r = ferro_worksharing::synchronize_central(
        &path,
        an.s.doc(),
        an.s.journal(),
        &options,
        an.s.kernel(),
    )
    .unwrap();
    assert_eq!((r.written, r.compacted), (Some(1), Some(1)));
    let c = Central::open(&central).unwrap();
    let live = files(&c.root().join("changes"));
    assert!(live.contains(&"1.json".to_string()), "{live:?}");

    // Binh, synced at 0, compacts: set 1 and base 0 move to archive/.
    let id2 = binh.id(w2);
    binh.ok("set_name", json!({"element": id2, "name": "B"}));
    let (doc, depth) = (binh.s.doc().clone(), binh.s.undo_depth());
    let r = binh.ok("compact_central", json!({"wait_s": 0.2}));
    assert_eq!(
        r,
        json!({"base_seq": 1, "change_sets": [1], "bases": [0], "removed": {"change_sets": [], "bases": []}}),
        "ten generations kept: nothing deleted"
    );
    assert_eq!(
        files(&c.root().join("archive").join("changes")),
        ["1.claim", "1.json"]
    );
    assert_eq!(files(&c.root().join("archive").join("base")), ["0.fro"]);
    assert!(!files(&c.root().join("changes")).contains(&"1.json".to_string()));
    assert!(c.base_path(1).exists(), "the current base stays");
    assert_eq!(
        (binh.s.doc(), binh.s.undo_depth()),
        (&doc, depth),
        "the model is unchanged"
    );

    // History still reads the archived set; Binh still pulls it.
    let h = binh.ok("get_element_history", json!({"element": w1.to_string()}));
    assert_eq!(h["history"].as_array().map(Vec::len), Some(1), "{h}");
    let r = binh.ok("synchronize_central", json!({"comment": "after compact"}));
    assert_eq!((&r["pulled"], &r["written"]), (&json!([1]), &json!(2)));
    assert_eq!(binh.name(w1), "A");

    // Nothing new before the base: nothing moves.
    let r = binh.ok("compact_central", json!({}));
    assert_eq!((&r["change_sets"], &r["bases"]), (&json!([]), &json!([])));

    // Another sync holds the lock: refused, nothing moves.
    let other = Owner {
        user: "other".into(),
        local_copy: Uid(7),
    };
    let guard = c
        .lock_sync(&other, std::time::Duration::from_millis(100))
        .unwrap();
    let before = files(&c.root().join("archive").join("changes"));
    let e = binh.fail("compact_central", json!({"wait_s": 0.1}));
    assert_eq!(code(&e), CENTRAL_BUSY, "{e}");
    assert_eq!(files(&c.root().join("archive").join("changes")), before);
    drop(guard);

    // Bad waits and a model that is not workshared.
    for wait in [json!(-1), json!("soon"), json!(1e300)] {
        let e = binh.fail("compact_central", json!({"wait_s": wait}));
        assert!(e.to_string().contains("wait_s"), "{e}");
    }
    let e = Desk::new(1).fail("compact_central", json!({}));
    assert!(e.to_string().contains("needs a workshared model"), "{e}");
}

/// A compacting sync of one rename by `d` (the base moves to its set).
fn compacting_rename(d: &mut Desk, uid: Uid, name: &str) -> Option<u64> {
    let id = d.id(uid);
    d.ok("set_name", json!({"element": id, "name": name}));
    let path = d.ws.as_ref().unwrap().path().to_path_buf();
    let options = SyncOptions {
        compact_after: 1,
        ..SyncOptions::default()
    };
    let r = ferro_worksharing::synchronize_central(
        &path,
        d.s.doc(),
        d.s.journal(),
        &options,
        d.s.kernel(),
    )
    .unwrap();
    assert_eq!(r.written, r.compacted, "the base moved to the new set");
    r.written
}

/// ADR 0020 §13: `create_central` takes `retain_compactions` (absent 10,
/// null keeps all, 0 keeps no archive) and refuses anything else, creating
/// nothing; with 0, `compact_central` reports what it deleted and history
/// and blame end with the `archived_and_removed` marker; with null it
/// never deletes. The schema and descriptions say so.
#[test]
fn worksharing_retain_compactions_deletes_only_beyond_the_count() {
    let names = tools();
    let tool = |n: &str| names.iter().find(|t| t["name"] == n).cloned().unwrap();
    let p = &tool("create_central")["inputSchema"]["properties"]["retain_compactions"];
    assert_eq!(
        (&p["type"], &p["minimum"]),
        (&json!(["integer", "null"]), &json!(0)),
        "{p}"
    );
    assert!(
        p["description"].as_str().unwrap().contains("default 10"),
        "{p}"
    );
    assert_eq!(
        p["default"], 10,
        "the Python stub sends 10 unless given; None sends null"
    );
    for n in ["compact_central", "get_element_history", "get_blame"] {
        let d = tool(n)["description"].as_str().unwrap().to_string();
        assert!(
            d.contains("archived_and_removed") && d.contains("through_seq"),
            "{n}: {d}"
        );
    }

    // Refused values create nothing.
    let dir = tempfile::tempdir().unwrap();
    let central = dir.path().join("Bad.ferro-central");
    for bad in [
        json!(-1),
        json!(1.5),
        json!("10"),
        json!(4_294_967_296u64),
        json!(true),
    ] {
        let mut d = Desk::new(1);
        let e = d.fail(
            "create_central",
            json!({"central": central, "path": dir.path().join("a.fro"), "user": "An", "retain_compactions": bad}),
        );
        assert!(e.to_string().contains("retain_compactions"), "{bad}: {e}");
        assert!(
            d.ws.is_none() && !central.exists(),
            "{bad}: nothing created"
        );
    }

    // 0: the compaction deletes the archived set 1 and base 0.
    let dir = tempfile::tempdir().unwrap();
    let central = dir.path().join("Zero.ferro-central");
    let mut an = Desk::new(1);
    let w1 = wall(&mut an, 0.0);
    let r = an.ok(
        "create_central",
        json!({"central": central, "path": dir.path().join("an.fro"), "user": "An", "retain_compactions": 0}),
    );
    assert_eq!(r["retain_compactions"], 0, "{r}");
    let c = Central::open(&central).unwrap();
    assert_eq!(c.info().unwrap().retain_compactions, Some(0));
    assert_eq!(compacting_rename(&mut an, w1, "A"), Some(1));
    let r = an.ok("compact_central", json!({}));
    assert_eq!(
        r,
        json!({"base_seq": 1, "change_sets": [1], "bases": [0], "removed": {"change_sets": [1], "bases": [0]}})
    );
    assert_eq!(c.info().unwrap().removed_through, Some(1));
    let marker = json!({"archived_and_removed": {"through_seq": 1}});
    let h = an.ok("get_element_history", json!({"element": w1.to_string()}));
    let rows = h["history"].as_array().unwrap();
    assert_eq!(rows.last(), Some(&marker), "{h}");
    let b = an.ok("get_blame", json!({"element": an.id(w1)}));
    let rows = b["blame"].as_array().unwrap();
    let gone = rows
        .iter()
        .find(|r| r["path"].as_str().is_some_and(|p| p.ends_with("/name")))
        .unwrap_or_else(|| panic!("the name path: {b}"));
    assert_eq!(gone["archived_and_removed"], marker["archived_and_removed"]);
    assert!(gone.get("seq").is_none(), "{gone}");
    let paths: Vec<&str> = rows.iter().filter_map(|r| r["path"].as_str()).collect();
    assert!(paths.windows(2).all(|p| p[0] <= p[1]), "by path: {b}");
    // Nothing new: nothing more deleted.
    let r = an.ok("compact_central", json!({}));
    assert_eq!(r["removed"], json!({"change_sets": [], "bases": []}), "{r}");

    // null: keeps everything, and history has no marker.
    let dir = tempfile::tempdir().unwrap();
    let central = dir.path().join("All.ferro-central");
    let mut an = Desk::new(1);
    let w1 = wall(&mut an, 0.0);
    let r = an.ok(
        "create_central",
        json!({"central": central, "path": dir.path().join("an.fro"), "user": "An", "retain_compactions": null}),
    );
    assert_eq!(r["retain_compactions"], Value::Null, "{r}");
    assert_eq!(
        Central::open(&central)
            .unwrap()
            .info()
            .unwrap()
            .retain_compactions,
        None
    );
    compacting_rename(&mut an, w1, "A");
    let r = an.ok("compact_central", json!({}));
    assert_eq!(
        (&r["change_sets"], &r["removed"]),
        (&json!([1]), &json!({"change_sets": [], "bases": []})),
        "{r}"
    );
    let h = an.ok("get_element_history", json!({"element": w1.to_string()}));
    let rows = h["history"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{h}");
    assert_eq!(rows[0]["seq"], 1, "{h}");
}

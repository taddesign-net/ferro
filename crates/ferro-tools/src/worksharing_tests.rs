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

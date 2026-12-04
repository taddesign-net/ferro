//! The ownership seam of a commit (M7-15.2.1, ADR 0020 §3.4–§3.6) with a
//! stand-in check: what a commit asks for, refusals rolling back, derived
//! data exempt, pins checked on their own, offline *unconfirmed* uids.

use super::family_tests::{door, fixture};
use super::scenario_common_tests::*;
use super::*;
use crate::model::workset::WorksetKind;
use crate::model::{ElementId, Uid};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

/// Records every request; refuses any touching `refuse`; when `offline`,
/// grants and reports every touched uid as unconfirmed.
#[derive(Default)]
struct StandIn {
    asked: Mutex<Vec<Vec<TouchedUid>>>,
    refuse: Mutex<BTreeSet<Uid>>,
    refuse_settings: Mutex<bool>,
    offline: Mutex<bool>,
}

impl OwnershipCheck for StandIn {
    fn check(&self, touched: &[TouchedUid]) -> Result<Vec<Uid>, Failure> {
        if let Ok(mut a) = self.asked.lock() {
            a.push(touched.to_vec());
        }
        let refuse = self.refuse.lock().map(|r| r.clone()).unwrap_or_default();
        let settings = self.refuse_settings.lock().map(|r| *r).unwrap_or(false);
        if touched.iter().any(|t| {
            t.uid.is_some_and(|u| refuse.contains(&u))
                || (settings && t.kind == TouchedKind::ProjectSettings)
        }) {
            return Err(Failure::error(
                "ferro.worksharing.owned_by_other",
                "owned by someone else",
                Vec::new(),
            ));
        }
        Ok(if self.offline.lock().map(|o| *o).unwrap_or(false) {
            touched.iter().filter_map(|t| t.uid).collect()
        } else {
            Vec::new()
        })
    }
}

fn uid(s: &Session, e: ElementId) -> Uid {
    s.doc().get(e).expect("element").uid
}

fn last(c: &StandIn) -> Vec<TouchedUid> {
    c.asked
        .lock()
        .ok()
        .and_then(|a| a.last().cloned())
        .unwrap_or_default()
}

fn asks(c: &StandIn) -> usize {
    c.asked.lock().map(|a| a.len()).unwrap_or_default()
}

fn with_check() -> (Session, Arc<StandIn>, ElementId, ElementId) {
    let (mut s, l, wall) = fixture();
    let c = Arc::new(StandIn::default());
    s.set_ownership(Some(c.clone()));
    (s, c, l, wall)
}

#[test]
fn no_check_grants_everything() {
    let (mut s, _, wall) = fixture();
    let o = run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    );
    assert!(o.unconfirmed.is_empty());
}

#[test]
fn a_refusal_rolls_back_with_the_checks_code() {
    let (mut s, c, _, wall) = with_check();
    if let Ok(mut r) = c.refuse.lock() {
        r.insert(uid(&s, wall));
    }
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let e = try_run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    )
    .expect_err("refused");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0].code, "ferro.worksharing.owned_by_other");
    assert_eq!(snapshot(&s), before);
    assert_eq!(s.undo_depth(), depth);
}

#[test]
fn regenerated_neighbours_are_not_asked_and_a_delete_needs_what_it_hosts() {
    let (mut s, c, _, wall) = with_check();
    let (_, t) = door(&mut s);
    let d = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(1500.0, 0.0, 0.0), "host": {"element": wall}}),
    ));
    let door_geometry = s.doc().get(d).and_then(|e| e.geometry().cloned());
    run(
        &mut s,
        "set_wall_height",
        json!({"wall": wall, "height": 4000}),
    );
    let asked = last(&c);
    assert_eq!(
        asked.iter().map(|t| t.uid).collect::<Vec<_>>(),
        vec![Some(uid(&s, wall))],
        "only the wall, not its regenerated door: {asked:?}"
    );
    assert_eq!(asked[0].change, UidChange::Modified);
    assert_eq!(asked[0].kind, TouchedKind::Element);
    assert_eq!(
        s.doc().get(d).and_then(|e| e.geometry().cloned()),
        door_geometry,
        "the door itself is untouched by a height change"
    );
    let (wu, du) = (uid(&s, wall), uid(&s, d));
    run(&mut s, "delete_elements", json!({"elements": [wall]}));
    let asked = last(&c);
    assert!(asked
        .iter()
        .any(|t| t.uid == Some(wu) && t.change == UidChange::Deleted));
    assert!(
        asked.iter().any(|t| t.uid == Some(du)),
        "the hosted door: {asked:?}"
    );
}

#[test]
fn a_relationship_row_needs_every_element_it_links() {
    let (mut s, c, l, wall) = with_check();
    let other = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 5000.0, 0.0), "end": p(6000.0, 5000.0, 0.0), "level": l, "height": 3000}),
    ));
    let o = run(
        &mut s,
        "create_relationship",
        json!({"kind": "connect", "elements": [wall, other]}),
    );
    let asked = last(&c);
    let rows: Vec<_> = asked
        .iter()
        .filter(|t| t.kind == TouchedKind::Relationship)
        .collect();
    assert_eq!(rows.len(), 1, "{asked:?}");
    assert_eq!(rows[0].change, UidChange::Added);
    assert!(rows[0].workset_kind.is_none());
    for e in [wall, other] {
        assert!(
            asked.iter().any(|t| t.kind == TouchedKind::Element
                && t.uid == Some(uid(&s, e))
                && t.change == UidChange::Modified),
            "{asked:?}"
        );
    }
    if let Ok(mut r) = c.refuse.lock() {
        r.insert(uid(&s, other));
    }
    let before = snapshot(&s);
    let row = o.output["relationship"].clone();
    let e = try_run(
        &mut s,
        "delete_relationship",
        json!({ "relationship": row }),
    )
    .expect_err("needs the other wall too");
    assert_eq!(e[0].code, "ferro.worksharing.owned_by_other");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn elements_carry_their_workset() {
    let (mut s, c, l, _) = with_check();
    run(&mut s, "create_workset", json!({"name": "Shell"}));
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 9000.0, 0.0), "end": p(3000.0, 9000.0, 0.0), "level": l, "height": 3000}),
    ));
    let asked = last(&c);
    let t = asked
        .iter()
        .find(|t| t.uid == Some(uid(&s, w)))
        .expect("asked");
    assert_eq!(t.change, UidChange::Added);
    assert_eq!(t.workset_kind, Some(WorksetKind::User));
    let in_ws = s
        .doc()
        .get(w)
        .and_then(|e| e.workset)
        .expect("in a workset");
    assert_eq!(t.workset, Some(uid(&s, in_ws)));
    let lu = uid(&s, l);
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l, "elevation": 100}),
    );
    let t = last(&c)
        .into_iter()
        .find(|t| t.uid == Some(lu))
        .expect("level asked");
    assert!(t.workset_kind.is_some());
}

#[test]
fn pins_and_ownership_are_checked_independently() {
    let (mut s, c, _, wall) = with_check();
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [wall], "pinned": true}),
    );
    let n = asks(&c);
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    )
    .expect_err("pinned");
    assert_eq!(
        e[0].code, "ferro.model.pinned",
        "owning it does not unpin it"
    );
    assert_eq!(asks(&c), n, "a pin refusal does not ask the check");
    if let Ok(mut r) = c.refuse.lock() {
        r.insert(uid(&s, wall));
    }
    let e = try_run(
        &mut s,
        "set_pinned",
        json!({"elements": [wall], "pinned": false}),
    )
    .expect_err("unpinning is an edit");
    assert_eq!(e[0].code, "ferro.worksharing.owned_by_other");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn offline_edits_come_back_unconfirmed() {
    let (mut s, c, _, wall) = with_check();
    if let Ok(mut o) = c.offline.lock() {
        *o = true;
    }
    let o = run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    );
    assert_eq!(o.unconfirmed, vec![uid(&s, wall)]);
}

#[test]
fn mep_follow_and_fitting_edits_need_ownership_like_any_edit() {
    let (mut s, c, l, _) = with_check();
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 2000.0, 0.0), p(3000.0, 2000.0, 0.0), p(3000.0, 0.0, 0.0)]}),
    );
    let ids = |v: &serde_json::Value| -> Vec<ElementId> {
        serde_json::from_value(v.clone()).expect("ids")
    };
    let (curves, fittings) = (ids(&o.output["curves"]), ids(&o.output["fittings"]));
    run(
        &mut s,
        "move_elements",
        json!({"elements": [curves[1]], "vector": p(0.0, 500.0, 0.0)}),
    );
    let asked: BTreeSet<Uid> = last(&c).into_iter().filter_map(|t| t.uid).collect();
    for e in curves.iter().chain(&fittings) {
        assert!(asked.contains(&uid(&s, *e)), "{e} followed, so it is asked");
    }
    if let Ok(mut r) = c.refuse.lock() {
        r.insert(uid(&s, curves[2]));
    }
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "move_elements",
        json!({"elements": [curves[1]], "vector": p(0.0, 500.0, 0.0)}),
    )
    .expect_err("a followed pipe owned by someone else");
    assert_eq!(e[0].code, "ferro.worksharing.owned_by_other");
    assert_eq!(snapshot(&s), before);
}

fn asks_settings(c: &StandIn) -> bool {
    last(c)
        .iter()
        .any(|t| t.kind == TouchedKind::ProjectSettings && t.uid.is_none())
}

#[test]
fn project_settings_edits_ask_the_project_settings_key() {
    let (mut s, c, _, wall) = with_check();
    assert_eq!(PROJECT_SETTINGS_KEY, "project_settings");
    run(&mut s, "set_project_name", json!({"name": "Clinic"}));
    assert!(asks_settings(&c), "project information");
    run(&mut s, "create_phase", json!({"name": "Demolition"}));
    assert!(asks_settings(&c), "the phases table");
    run(&mut s, "create_workset", json!({"name": "Shell"}));
    assert!(asks_settings(&c), "the worksets table");
    run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    );
    assert!(!asks_settings(&c), "an element-only edit: {:?}", last(&c));
}

#[test]
fn a_project_settings_edit_not_granted_changes_nothing() {
    let (mut s, c, _, _) = with_check();
    if let Ok(mut r) = c.refuse_settings.lock() {
        *r = true;
    }
    let before = snapshot(&s);
    let depth = s.undo_depth();
    for (tool, args) in [
        ("set_project_name", json!({"name": "Clinic"})),
        ("create_phase", json!({"name": "Demolition"})),
    ] {
        let e = try_run(&mut s, tool, args).expect_err("not granted");
        assert_eq!(e[0].code, "ferro.worksharing.owned_by_other", "{tool}");
        assert_eq!(snapshot(&s), before, "{tool}");
        assert_eq!(s.undo_depth(), depth, "{tool}");
    }
}

#[test]
fn undo_and_redo_ask_nothing() {
    let (mut s, c, _, wall) = with_check();
    run(
        &mut s,
        "move_elements",
        json!({"elements": [wall], "vector": p(0.0, 100.0, 0.0)}),
    );
    run(&mut s, "set_project_name", json!({"name": "Clinic"}));
    let n = asks(&c);
    if let Ok(mut r) = c.refuse_settings.lock() {
        *r = true;
    }
    if let Ok(mut r) = c.refuse.lock() {
        r.insert(uid(&s, wall));
    }
    s.undo().expect("undo");
    s.undo().expect("undo");
    s.redo().expect("redo");
    assert_eq!(asks(&c), n, "granted at the original commit");
}

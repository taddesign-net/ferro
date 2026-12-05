use crate::borrow::{element_ownership, relinquish_elements, CentralOwnership};
use crate::central::Central;
use crate::local::{create_central, create_local};
use crate::ownership::OwnershipKey;
use crate::request::{list_editing_requests, request_elements, set_editing_request, RequestStatus};
use crate::sync::{reload_central, synchronize_central, Relinquish, SyncOptions, Synced};
use crate::{OUT_OF_DATE, OWNED_BY_OTHER, REQUEST_EXPIRED, UNSYNCED_CHANGES};
use ferro_core::model::{Document, ElementId, Uid};
use ferro_core::ops::{
    AnyCommand, ExecContext, Failure, OwnershipCheck, SequentialIds, Session, TouchedKind,
    TouchedUid, UidChange,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).unwrap()
}

fn run(s: &mut Session, name: &str, args: Value) -> Value {
    s.execute(
        AnyCommand::from_tool(name, &args).unwrap(),
        &ExecContext::user(),
    )
    .unwrap_or_else(|f| panic!("{name}: {f:?}"))
    .output
}

const KEEP: Relinquish = Relinquish {
    borrowed: false,
    user_worksets: false,
    standards: false,
    view_worksets: false,
    family_worksets: false,
};

/// A user editing one local copy, with its ownership check attached.
struct Desk {
    path: PathBuf,
    s: Session,
    check: Arc<CentralOwnership>,
}

impl Desk {
    fn open(path: PathBuf) -> Desk {
        let (doc, _) = ferro_io::load_fro(&path).unwrap();
        let local = ferro_io::load_local_copy(&path).unwrap().unwrap();
        let mut d = Desk {
            path,
            s: Session::new(Document::new("x"), Box::new(SequentialIds::new(10_000))),
            check: Arc::new(CentralOwnership::open(&local).unwrap()),
        };
        d.restart(doc, &local);
        d
    }

    fn restart(&mut self, doc: Document, local: &ferro_io::LocalCopy) {
        self.check = Arc::new(CentralOwnership::open(local).unwrap());
        let check: Arc<dyn OwnershipCheck> = self.check.clone();
        self.s = Session::new(doc, Box::new(SequentialIds::new(20_000))).with_ownership(check);
    }

    fn edit(&mut self, name: &str, args: Value) -> Result<Value, Failure> {
        self.s
            .execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .map(|o| o.output)
            .map_err(|f| f.into_iter().next().unwrap())
    }

    fn rename(&mut self, n: usize, name: &str) -> Result<Value, Failure> {
        let w = self.wall(n);
        self.edit("set_name", json!({"element": w, "name": name}))
    }

    fn sync(&mut self, relinquish: Relinquish) -> Synced {
        let options = SyncOptions {
            relinquish,
            ..SyncOptions::default()
        };
        let r = synchronize_central(&self.path, self.s.doc(), &[], &options, None).unwrap();
        self.restart(r.document.clone(), &r.local);
        r
    }

    fn reload(&mut self) {
        let r = reload_central(&self.path, self.s.doc(), &[], &BTreeMap::new(), None).unwrap();
        self.restart(r.document.clone(), &r.local);
    }

    fn walls(&self) -> Vec<(Uid, ElementId)> {
        let mut walls: Vec<_> = self
            .s
            .doc()
            .elements()
            .filter(|e| e.as_wall().is_some())
            .map(|e| (e.uid, e.id))
            .collect();
        walls.sort();
        walls
    }

    fn wall(&self, n: usize) -> ElementId {
        self.walls()[n].1
    }

    fn wall_uid(&self, n: usize) -> Uid {
        self.walls()[n].0
    }

    fn name_of(&self, n: usize) -> Option<String> {
        self.s.doc().get(self.wall(n)).and_then(|e| e.name.clone())
    }
}

struct Office {
    tmp: tempfile::TempDir,
    central: Central,
    core: Uid,
    a: Desk,
    b: Desk,
}

impl Office {
    fn owner_of(&self, key: OwnershipKey) -> Option<String> {
        self.central.owner_of(key).unwrap().map(|r| r.owner.user)
    }

    /// A second local copy of the central for `user`.
    fn desk(&self, file: &str, user: &str) -> Desk {
        let path = self.tmp.path().join(file);
        create_local(&self.central, &path, user, None).unwrap();
        Desk::open(path)
    }
}

/// Three walls; walls 0 and 1 in workset "Shell", wall 2 in "Core". An and
/// Binh each have a local copy.
fn office() -> Office {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = Session::new(Document::new("Office"), Box::new(SequentialIds::new(1)));
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    run(&mut s, "create_workset", json!({"name": "Shell"}));
    let core = id(&run(&mut s, "create_workset", json!({"name": "Core"})));
    run(
        &mut s,
        "create_walls",
        json!({"points": [{"x":0,"y":0,"z":0},{"x":6000,"y":0,"z":0},{"x":6000,"y":4000,"z":0},{"x":0,"y":4000,"z":0}],
            "closed": false, "level": l1, "height": 3000}),
    );
    let mut walls: Vec<_> = s
        .doc()
        .elements()
        .filter(|e| e.as_wall().is_some())
        .map(|e| (e.uid, e.id))
        .collect();
    walls.sort();
    run(
        &mut s,
        "set_element_workset",
        json!({"elements": [walls[2].1], "workset": core}),
    );
    let core = s.doc().get(core).unwrap().uid;
    let root = tmp.path().join("office.ferro-central");
    let a_path = tmp.path().join("an.fro");
    let (central, _) = create_central(&root, s.doc(), s.journal(), &a_path, "an").unwrap();
    let b_path = tmp.path().join("binh.fro");
    create_local(&central, &b_path, "binh", None).unwrap();
    Office {
        central,
        core,
        a: Desk::open(a_path),
        b: Desk::open(b_path),
        tmp,
    }
}

#[test]
fn a_borrows_a_wall_and_binh_is_refused_with_owned_by_other_naming_an() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    let w0 = OwnershipKey::Uid(o.a.wall_uid(0));
    assert_eq!(o.owner_of(w0).as_deref(), Some("an"));
    let before = o.b.s.doc().version();
    let f = o.b.rename(0, "Mine").unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("an ("), "{}", f.message);
    // Rolled back: nothing changed, nothing borrowed by Binh.
    assert_eq!(o.b.s.doc().version(), before);
    assert_eq!(o.b.name_of(0), None);
    assert_eq!(o.owner_of(w0).as_deref(), Some("an"));
    // Another wall is free and up to date: Binh borrows it.
    o.b.rename(1, "East").unwrap();
    assert_eq!(
        o.owner_of(OwnershipKey::Uid(o.b.wall_uid(1))).as_deref(),
        Some("binh")
    );
}

#[test]
fn binh_requests_an_grants_and_binh_edits() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    let w0 = o.a.wall_uid(0);
    assert_eq!(o.b.rename(0, "Mine").unwrap_err().code, OWNED_BY_OTHER);
    let asked = request_elements(&o.b.check, o.b.s.doc(), &[w0], Some("door"), 3600).unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].to.user, "an");
    assert_eq!(asked[0].from.user, "binh");
    assert_eq!(asked[0].message.as_deref(), Some("door"));
    let listed = list_editing_requests(&o.central).unwrap();
    assert_eq!(listed, asked);
    let req = asked[0].uid;
    // Binh cannot answer a request made to An.
    let f = set_editing_request(&o.b.check, o.b.s.doc(), req, true).unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    // An changed the wall: granting needs a sync first.
    let f = set_editing_request(&o.a.check, o.a.s.doc(), req, true).unwrap_err();
    assert_eq!(f.code, UNSYNCED_CHANGES);
    o.a.sync(KEEP);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    let r = set_editing_request(&o.a.check, o.a.s.doc(), req, true).unwrap();
    assert_eq!(r.status, RequestStatus::Granted);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("binh"));
    // Binh owns it now but has An's old version of it.
    assert_eq!(o.b.rename(0, "Mine").unwrap_err().code, OUT_OF_DATE);
    o.b.reload();
    assert_eq!(o.b.name_of(0).as_deref(), Some("North"));
    o.b.rename(0, "Mine").unwrap();
    assert_eq!(o.b.name_of(0).as_deref(), Some("Mine"));
    // And An is refused now, naming Binh.
    let f = o.a.rename(0, "Back").unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("binh ("), "{}", f.message);
    // Answered requests are closed.
    let f = set_editing_request(&o.a.check, o.a.s.doc(), req, false).unwrap_err();
    assert_eq!(f.code, REQUEST_EXPIRED);
}

#[test]
fn a_denied_request_keeps_ownership_and_an_expired_one_cannot_be_answered() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    o.a.sync(KEEP);
    let w0 = o.a.wall_uid(0);
    let asked = request_elements(&o.b.check, o.b.s.doc(), &[w0], None, 3600).unwrap();
    let r = set_editing_request(&o.a.check, o.a.s.doc(), asked[0].uid, false).unwrap();
    assert_eq!(r.status, RequestStatus::Denied);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    let late = request_elements(&o.b.check, o.b.s.doc(), &[w0], None, 0).unwrap();
    assert!(late[0].is_expired(late[0].since));
    let f = set_editing_request(&o.a.check, o.a.s.doc(), late[0].uid, true).unwrap_err();
    assert_eq!(f.code, REQUEST_EXPIRED);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    // Free or already mine: nothing to request.
    let w1 = o.b.wall_uid(1);
    assert!(request_elements(&o.b.check, o.b.s.doc(), &[w1], None, 60)
        .unwrap()
        .is_empty());
    let f = set_editing_request(&o.a.check, o.a.s.doc(), Uid(7), true).unwrap_err();
    assert_eq!(f.code, REQUEST_EXPIRED);
}

#[test]
fn the_same_user_on_two_local_copies_is_two_owners() {
    let mut o = office();
    let mut laptop = o.desk("an-laptop.fro", "an");
    assert_ne!(laptop.check.owner(), o.a.check.owner());
    o.a.rename(0, "North").unwrap();
    let f = laptop.rename(0, "Laptop").unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    let desk_copy = o.a.check.owner().local_copy.to_string();
    assert!(f.message.contains(&desk_copy), "{}", f.message);
    // Relinquish from one copy does not touch the other's records.
    laptop.rename(1, "Laptop").unwrap();
    o.a.sync(Relinquish::default());
    assert_eq!(
        o.owner_of(OwnershipKey::Uid(laptop.wall_uid(1))).as_deref(),
        Some("an")
    );
    let held = o.central.ownership().unwrap();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].owner, *laptop.check.owner());
}

#[test]
fn relinquish_with_unsynced_changes_is_refused() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    let w0 = o.a.wall_uid(0);
    let f = relinquish_elements(&o.a.check, o.a.s.doc(), Some(&[w0])).unwrap_err();
    assert_eq!(f.code, UNSYNCED_CHANGES);
    assert!(f.message.contains(&w0.to_string()));
    let f = relinquish_elements(&o.a.check, o.a.s.doc(), None).unwrap_err();
    assert_eq!(f.code, UNSYNCED_CHANGES);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    o.a.sync(KEEP);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    // A uid An does not hold is not An's to give back.
    let r = relinquish_elements(&o.a.check, o.a.s.doc(), Some(&[w0, Uid(9)])).unwrap();
    assert_eq!(r.released, vec![OwnershipKey::Uid(w0)]);
    assert!(r.through_workset.is_empty());
    assert!(o.central.ownership().unwrap().is_empty());
    // Free again; Binh must reload to edit it.
    assert_eq!(o.b.rename(0, "Mine").unwrap_err().code, OUT_OF_DATE);
    o.b.reload();
    o.b.rename(0, "Mine").unwrap();
}

#[test]
fn relinquish_all_mine_gives_back_every_key_of_this_copy() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    o.a.rename(1, "East").unwrap();
    o.a.edit("set_project_name", json!({"name": "Clinic"}))
        .unwrap();
    o.b.rename(2, "Core wall").unwrap();
    o.a.sync(KEEP);
    assert_eq!(
        o.owner_of(OwnershipKey::ProjectSettings).as_deref(),
        Some("an")
    );
    let mut released = relinquish_elements(&o.a.check, o.a.s.doc(), None)
        .unwrap()
        .released;
    released.sort();
    assert_eq!(released.len(), 3);
    assert!(released.contains(&OwnershipKey::ProjectSettings));
    let left = o.central.ownership().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].owner.user, "binh");
}

#[test]
fn a_free_element_changed_in_the_central_is_out_of_date_until_reloaded() {
    let mut o = office();
    o.a.rename(0, "North").unwrap();
    o.a.sync(Relinquish::default());
    assert!(o.central.ownership().unwrap().is_empty());
    let f = o.b.rename(0, "Mine").unwrap_err();
    assert_eq!(f.code, OUT_OF_DATE);
    assert!(f.message.contains("reload"), "{}", f.message);
    assert!(o.central.ownership().unwrap().is_empty());
    // An unrelated wall is still up to date.
    o.b.rename(1, "East").unwrap();
    o.b.reload();
    o.b.rename(0, "Mine").unwrap();
    // Binh's synced change makes An out of date in turn; a copy's own
    // synced change never does.
    o.b.sync(Relinquish::default());
    assert_eq!(o.b.rename(0, "Mine again").map(|_| ()), Ok(()));
    assert_eq!(o.a.rename(0, "North again").unwrap_err().code, OUT_OF_DATE);
    o.a.reload();
    assert_eq!(
        o.a.rename(0, "North again").unwrap_err().code,
        OWNED_BY_OTHER
    );
}

#[test]
fn a_refused_commit_borrows_nothing() {
    let mut o = office();
    o.a.rename(1, "East").unwrap();
    let (w0, w1) = (o.b.wall(0), o.b.wall(1));
    let f =
        o.b.edit(
            "move_elements",
            json!({"elements": [w0, w1], "vector": {"x": 0, "y": 100, "z": 0}}),
        )
        .unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    let held = o.central.ownership().unwrap();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].owner.user, "an");
}

#[test]
fn elements_new_in_this_copy_need_no_ownership() {
    let mut o = office();
    let level =
        o.b.s
            .doc()
            .elements()
            .find(|e| e.name.as_deref() == Some("L1"))
            .unwrap()
            .id;
    let w = id(&o
        .b
        .edit(
            "create_wall",
            json!({"start": {"x":0,"y":9000,"z":0}, "end": {"x":3000,"y":9000,"z":0}, "level": level, "height": 3000}),
        )
        .unwrap());
    o.b.edit("set_name", json!({"element": w, "name": "Shed"}))
        .unwrap();
    let held = o.central.ownership().unwrap();
    assert!(held.is_empty(), "{held:?}");
}

#[test]
fn an_editable_workset_owns_its_elements() {
    let mut o = office();
    let core = OwnershipKey::Workset(o.core);
    o.a.check.claim_workset(core, o.a.s.doc()).unwrap();
    assert_eq!(o.owner_of(core).as_deref(), Some("an"));
    // An edits wall 2 under the workset: no element record needed.
    o.a.rename(2, "Core").unwrap();
    assert_eq!(o.owner_of(OwnershipKey::Uid(o.a.wall_uid(2))), None);
    let f = o.b.rename(2, "Mine").unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("through workset/"), "{}", f.message);
    assert_eq!(
        element_ownership(&o.central, o.b.s.doc(), o.b.wall_uid(2))
            .unwrap()
            .map(|r| r.owner.user)
            .as_deref(),
        Some("an")
    );
    // Binh cannot take the workset while An holds it.
    let f = o.b.check.claim_workset(core, o.b.s.doc()).unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    // Granting one element of a workset gives it its own record.
    o.a.sync(KEEP);
    let w2 = o.b.wall_uid(2);
    let asked = request_elements(&o.b.check, o.b.s.doc(), &[w2], None, 3600).unwrap();
    set_editing_request(&o.a.check, o.a.s.doc(), asked[0].uid, true).unwrap();
    assert_eq!(o.owner_of(OwnershipKey::Uid(w2)).as_deref(), Some("binh"));
    o.b.reload();
    o.b.rename(2, "Mine").unwrap();
}

#[test]
fn a_workset_with_an_element_borrowed_by_another_cannot_be_claimed() {
    let mut o = office();
    o.b.rename(2, "Core wall").unwrap();
    let core = OwnershipKey::Workset(o.core);
    let f = o.a.check.claim_workset(core, o.a.s.doc()).unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("binh ("), "{}", f.message);
    assert_eq!(o.owner_of(core), None);
    let f =
        o.a.check
            .claim_workset(OwnershipKey::Uid(o.core), o.a.s.doc())
            .unwrap_err();
    assert_eq!(f.code, "ferro.model.invalid_workset");
    // Changed in the central since An's sync: out of date.
    o.b.sync(Relinquish::default());
    let f = o.a.check.claim_workset(core, o.a.s.doc()).unwrap_err();
    assert_eq!(f.code, OUT_OF_DATE);
}

#[test]
fn project_settings_are_one_key() {
    let mut o = office();
    o.a.edit("set_project_name", json!({"name": "Clinic"}))
        .unwrap();
    assert_eq!(
        o.owner_of(OwnershipKey::ProjectSettings).as_deref(),
        Some("an")
    );
    let f =
        o.b.edit("create_workset", json!({"name": "Site"}))
            .unwrap_err();
    assert_eq!(f.code, OWNED_BY_OTHER);
    assert!(f.message.contains("project_settings"), "{}", f.message);
    // Relinquished with the standards on sync.
    o.a.sync(Relinquish {
        standards: true,
        ..KEEP
    });
    assert_eq!(o.owner_of(OwnershipKey::ProjectSettings), None);
    assert_eq!(
        o.b.edit("create_workset", json!({"name": "Site"}))
            .unwrap_err()
            .code,
        OUT_OF_DATE
    );
    o.b.reload();
    o.b.edit("create_workset", json!({"name": "Site"})).unwrap();
}

#[test]
fn ownership_keys_round_trip_and_empty_commits_ask_nothing() {
    for key in [
        OwnershipKey::ProjectSettings,
        OwnershipKey::Standards,
        OwnershipKey::Uid(Uid(5)),
        OwnershipKey::Workset(Uid(6)),
    ] {
        assert_eq!(key.to_string().parse::<OwnershipKey>(), Ok(key));
        assert_eq!(OwnershipKey::from_file_stem(&key.file_stem()), Ok(key));
    }
    assert_eq!(
        OwnershipKey::ProjectSettings.to_string(),
        "project_settings"
    );
    let o = office();
    assert_eq!(o.a.check.check(&[]), Ok(Vec::new()));
    // A uid with no element (a touched row id) that the base never had.
    let t = TouchedUid {
        kind: TouchedKind::Relationship,
        uid: Some(Uid(42)),
        change: UidChange::Deleted,
        workset_kind: None,
        workset: None,
    };
    assert_eq!(o.a.check.check(&[t]), Ok(Vec::new()));
    assert!(o.central.ownership().unwrap().is_empty());
}

#[test]
fn an_unreachable_central_refuses_without_a_panic() {
    let mut o = office();
    std::fs::remove_dir_all(o.central.root()).unwrap();
    let f = o.a.rename(0, "North").unwrap_err();
    assert_eq!(f.code, crate::CENTRAL_UNREACHABLE);
    assert_eq!(o.a.name_of(0), None);
}

#[test]
fn relinquish_reports_elements_held_only_through_a_workset() {
    let mut o = office();
    let core = OwnershipKey::Workset(o.core);
    o.a.check.claim_workset(core, o.a.s.doc()).unwrap();
    let (w1, w2) = (o.a.wall_uid(1), o.a.wall_uid(2));
    o.a.rename(1, "East").unwrap();
    o.a.sync(KEEP);
    let r = relinquish_elements(&o.a.check, o.a.s.doc(), Some(&[w1, w2])).unwrap();
    assert_eq!(r.released, vec![OwnershipKey::Uid(w1)]);
    assert_eq!(r.through_workset, vec![w2]);
    assert_eq!(o.owner_of(core).as_deref(), Some("an"));
}

#[cfg(unix)]
#[test]
fn a_grant_that_fails_part_way_moves_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let mut o = office();
    let core = OwnershipKey::Workset(o.core);
    o.a.rename(0, "North").unwrap();
    o.a.check.claim_workset(core, o.a.s.doc()).unwrap();
    o.a.sync(KEEP);
    let (w0, w2) = (o.b.wall_uid(0), o.b.wall_uid(2));
    let asked = request_elements(&o.b.check, o.b.s.doc(), &[w0, w2], None, 3600).unwrap();
    assert_eq!(asked.len(), 1);
    // The request cannot be marked granted: the keys already moved go back.
    let requests = o.central.root().join("requests");
    std::fs::set_permissions(&requests, std::fs::Permissions::from_mode(0o555)).unwrap();
    let res = set_editing_request(&o.a.check, o.a.s.doc(), asked[0].uid, true);
    std::fs::set_permissions(&requests, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(res.unwrap_err().code, crate::CENTRAL_UNREACHABLE);
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("an"));
    assert_eq!(o.owner_of(OwnershipKey::Uid(w2)), None);
    assert_eq!(
        list_editing_requests(&o.central).unwrap()[0].status,
        RequestStatus::Pending
    );
    // Retried with a writable folder, it goes through.
    set_editing_request(&o.a.check, o.a.s.doc(), asked[0].uid, true).unwrap();
    assert_eq!(o.owner_of(OwnershipKey::Uid(w0)).as_deref(), Some("binh"));
    assert_eq!(o.owner_of(OwnershipKey::Uid(w2)).as_deref(), Some("binh"));
}

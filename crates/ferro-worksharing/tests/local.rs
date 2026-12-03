use ferro_core::model::change::diff;
use ferro_core::model::{Document, Uid};
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
use ferro_worksharing::*;
use serde_json::{json, Value};
use std::fs;
use std::time::Duration;

fn run(s: &mut Session, name: &str, args: Value) -> Value {
    s.execute(
        AnyCommand::from_tool(name, &args).unwrap(),
        &ExecContext::user(),
    )
    .unwrap_or_else(|f| panic!("{name}: {f:?}"))
    .output
}

fn office() -> Session {
    let mut s = Session::new(Document::new("Office"), Box::new(SequentialIds::new(1)));
    run(&mut s, "create_workset", json!({"name": "Workset1"}));
    run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    );
    run(
        &mut s,
        "create_walls",
        json!({"points": [{"x":0,"y":0,"z":0},{"x":6000,"y":0,"z":0},{"x":6000,"y":4000,"z":0}],
            "closed": false, "level": 2, "height": 3000}),
    );
    s
}

fn json_of(d: &Document) -> String {
    ferro_io::document_to_json(d).unwrap()
}

fn level_named<'a>(d: &'a Document, name: &str) -> Option<&'a ferro_core::model::Element> {
    d.levels()
        .into_iter()
        .find(|l| l.name.as_deref() == Some(name))
}

#[test]
fn save_as_central_makes_the_open_file_the_first_local_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let s = office();
    let root = tmp.path().join("office.ferro-central");
    let local_path = tmp.path().join("office_an.fro");
    let (central, local) = create_central(&root, s.doc(), s.journal(), &local_path, "an").unwrap();

    assert_eq!(central.info().unwrap().base_seq, 0);
    assert_eq!(json_of(&central.read_base(0).unwrap()), json_of(s.doc()));
    assert_eq!(local.synced_seq, 0);
    assert_eq!(local.user, "an");
    assert!(std::path::Path::new(&local.central).is_absolute());
    let stored = ferro_io::load_local_copy(&local_path).unwrap().unwrap();
    assert_eq!(stored.local_copy, local.local_copy);
    assert_eq!(json_of(&stored.sync_base), json_of(s.doc()));
    let (doc, journal) = ferro_io::load_fro(&local_path).unwrap();
    assert_eq!(
        journal.len(),
        s.journal().len(),
        "the open file keeps its journal"
    );
    assert!(local_changes(&stored, &doc).unwrap().is_empty());
}

#[test]
fn a_new_local_copy_is_the_central_state_with_its_own_uid() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = office();
    let root = tmp.path().join("office.ferro-central");
    let (central, first) = create_central(
        &root,
        s.doc(),
        s.journal(),
        &tmp.path().join("an.fro"),
        "an",
    )
    .unwrap();

    // `an` renames L1 and synchronises by hand (M7-15.2.4 automates this).
    let before = s.doc().clone();
    let l1 = level_named(s.doc(), "L1").unwrap().id;
    run(&mut s, "set_name", json!({"element": l1, "name": "Ground"}));
    let changes = diff(&before, s.doc()).unwrap();
    let owner = Owner {
        user: "an".into(),
        local_copy: first.local_copy,
    };
    {
        let g = central.lock_sync(&owner, Duration::ZERO).unwrap();
        let set = ChangeSet::new(
            Uid::from_name("sync 1"),
            0,
            Author {
                user: "an".into(),
                local_copy: first.local_copy,
                agent: None,
            },
            "2026-12-03T10:00:00Z".into(),
            Some("rename L1".into()),
            changes,
        );
        central.write_change_set(&g, set).unwrap();
    }

    let path = tmp.path().join("binh.fro");
    let (doc, local) = create_local(&central, &path, "binh", None).unwrap();
    assert_eq!(local.synced_seq, 1);
    assert_ne!(
        local.local_copy, first.local_copy,
        "each local copy is its own owner"
    );
    assert!(level_named(&doc, "Ground").is_some());
    assert_eq!(doc.worksets().len(), 1, "worksets travel as elements");
    let walls = doc.elements().filter(|e| e.as_wall().is_some()).count();
    assert_eq!(walls, 2);
    assert!(
        doc.elements()
            .filter(|e| e.as_wall().is_some())
            .all(|w| w.geometry().is_some()),
        "regenerated"
    );
    let (opened, journal) = ferro_io::load_fro(&path).unwrap();
    assert!(journal.is_empty());
    assert_eq!(json_of(&opened), json_of(&doc));

    // Local edits are the diff against the sync base, nothing else.
    let mut b = Session::new(opened, Box::new(SequentialIds::new(1000)));
    let ground = level_named(b.doc(), "Ground").unwrap().id;
    run(
        &mut b,
        "set_level_elevation",
        json!({"level": ground, "elevation": 150}),
    );
    let stored = ferro_io::load_local_copy(&path).unwrap().unwrap();
    let mine = local_changes(&stored, b.doc()).unwrap();
    assert!(!mine.is_empty());
    let level_path = format!(
        "/elements/{}/body/elevation",
        b.doc().get(ground).unwrap().uid
    );
    assert!(mine.iter().any(|c| c.path() == level_path), "{level_path}");
}

#[test]
fn a_broken_central_makes_no_local_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let s = office();
    let root = tmp.path().join("office.ferro-central");
    let (central, _) = create_central(
        &root,
        s.doc(),
        s.journal(),
        &tmp.path().join("an.fro"),
        "an",
    )
    .unwrap();
    fs::write(root.join("changes/1.claim"), "{}").unwrap();
    fs::write(
        root.join("changes/1.json"),
        "{\"format\":\"ferro-change-set\"",
    )
    .unwrap();
    let path = tmp.path().join("binh.fro");
    let e = create_local(&central, &path, "binh", None).unwrap_err();
    assert_eq!(e.code, INVALID_CENTRAL);
    assert!(!path.exists());

    // A change set that is well formed but does not apply is refused too.
    let bad = json!({"format": "ferro-change-set", "format_version": 1, "seq": 1,
        "uid": Uid::from_name("x"), "base_seq": 0,
        "author": {"user": "x", "local_copy": Uid::from_name("y"), "agent": null},
        "time": "2026-12-03T10:00:00Z", "comment": null,
        "changes": [{"op": "set", "path": "/elements/nope/name", "value": "Z"}]});
    fs::write(root.join("changes/1.json"), bad.to_string()).unwrap();
    let e = create_local(&central, &path, "binh", None).unwrap_err();
    assert_eq!(e.code, INVALID_CENTRAL);
    assert!(e.message.contains("change set 1"), "{}", e.message);
    assert!(!path.exists());
}

#[test]
fn detaching_keeps_the_model_and_drops_the_link() {
    let tmp = tempfile::tempdir().unwrap();
    let s = office();
    let path = tmp.path().join("an.fro");
    create_central(
        &tmp.path().join("c.ferro-central"),
        s.doc(),
        s.journal(),
        &path,
        "an",
    )
    .unwrap();
    detach(&path).unwrap();
    assert!(ferro_io::load_local_copy(&path).unwrap().is_none());
    let (doc, _) = ferro_io::load_fro(&path).unwrap();
    assert_eq!(json_of(&doc), json_of(s.doc()));
    assert_eq!(doc.worksets().len(), 1, "worksets stay");
}

#[test]
fn a_local_copy_opens_with_its_central_folder_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut s = office();
    let root = tmp.path().join("office.ferro-central");
    let path = tmp.path().join("an.fro");
    create_central(&root, s.doc(), s.journal(), &path, "an").unwrap();
    fs::remove_dir_all(&root).unwrap();

    let (doc, journal) = ferro_io::load_fro(&path).unwrap();
    assert_eq!(json_of(&doc), json_of(s.doc()));
    assert_eq!(journal.len(), s.journal().len());
    let local = ferro_io::load_local_copy(&path)
        .unwrap()
        .expect("the table stays");
    assert_eq!(
        local.central,
        std::path::absolute(&root).unwrap().display().to_string()
    );
    assert!(local_changes(&local, &doc).unwrap().is_empty());

    let l1 = level_named(s.doc(), "L1").unwrap().id;
    run(&mut s, "set_name", json!({"element": l1, "name": "Ground"}));
    assert!(!local_changes(&local, s.doc()).unwrap().is_empty());

    let e = Central::open(&root).unwrap_err();
    assert_eq!(e.code, CENTRAL_UNREACHABLE, "{}", e.message);
}

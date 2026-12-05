// Central retention (ADR 0020 §13): `retain_compactions`, the deletion in
// `compact_central`, copies synced before the removed range, and the
// history and blame markers.

use super::*;
use crate::central::{CentralInfo, Compacted, DEFAULT_RETAIN_COMPACTIONS};
use crate::history::{element_blame, element_history};
use crate::local::create_central_retaining;
use crate::INVALID_CENTRAL;

const WAIT: Duration = Duration::from_millis(200);

fn set_info(o: &Office, edit: impl FnOnce(&mut CentralInfo)) {
    let owner = Owner {
        user: "test".into(),
        local_copy: Uid(99),
    };
    let guard = o.central.lock_sync(&owner, WAIT).unwrap();
    let mut info = o.central.info().unwrap();
    edit(&mut info);
    o.central.write_info(&guard, &info).unwrap();
}

fn retaining(retain: Option<u32>) -> Office {
    let o = office(false);
    set_info(&o, |i| i.retain_compactions = retain);
    o
}

/// Two syncs of `a` (heights, compacting after 2), then `compact_central`.
fn generation(o: &mut Office, h: f64) -> Compacted {
    let options = SyncOptions {
        compact_after: 2,
        ..SyncOptions::default()
    };
    for dh in [0.0, 10.0] {
        let w = o.a.wall(0);
        run(
            &mut o.a.s,
            "set_wall_height",
            json!({"wall": w, "height": h + dh}),
        );
        o.a.sync(&options).unwrap();
    }
    compact_central(&o.a.path, WAIT).unwrap()
}

fn removed(c: &Compacted) -> (Vec<u64>, Vec<u64>) {
    (c.removed.change_sets.clone(), c.removed.bases.clone())
}

#[test]
fn a_new_central_keeps_ten_generations_or_the_count_given() {
    let tmp = tempfile::tempdir().unwrap();
    let doc = Document::new("P");
    let made = |name: &str, retain: Option<Option<u32>>| {
        let root = tmp.path().join(format!("{name}.ferro-central"));
        let local = tmp.path().join(format!("{name}.fro"));
        let (c, _) = match retain {
            None => create_central(&root, &doc, &[], &local, "an").unwrap(),
            Some(r) => create_central_retaining(&root, &doc, &[], &local, "an", r).unwrap(),
        };
        let info = c.info().unwrap();
        let text = std::fs::read_to_string(root.join("central.json")).unwrap();
        (info, text)
    };
    let (info, text) = made("default", None);
    assert_eq!(info.retain_compactions, Some(DEFAULT_RETAIN_COMPACTIONS));
    assert_eq!((info.format_version, info.removed_through), (2, None));
    assert!(text.contains("\"removed_through\": null"), "{text}");
    assert_eq!(made("three", Some(Some(3))).0.retain_compactions, Some(3));
    let (all, text) = made("all", Some(None));
    assert_eq!(all.retain_compactions, None);
    assert!(text.contains("\"retain_compactions\": null"), "{text}");
}

/// Three generations under each count: 0 keeps no archive, 1 the newest
/// generation, `null` everything; a new copy still opens to the same model.
#[test]
fn retain_counts_zero_one_and_null() {
    for (retain, want) in [
        (
            Some(0),
            [
                (vec![1, 2], vec![0]),
                (vec![3, 4], vec![2]),
                (vec![5, 6], vec![4]),
            ],
        ),
        (
            Some(1),
            [
                (vec![], vec![]),
                (vec![1, 2], vec![0]),
                (vec![3, 4], vec![2]),
            ],
        ),
        (None, [(vec![], vec![]), (vec![], vec![]), (vec![], vec![])]),
    ] {
        let mut o = retaining(retain);
        let got: Vec<_> = [3100.0, 3200.0, 3300.0]
            .into_iter()
            .map(|h| removed(&generation(&mut o, h)))
            .collect();
        assert_eq!(got, want, "retain {retain:?}");
        let info = o.central.info().unwrap();
        let (through, changes, bases): (_, &[&str], &[&str]) = match retain {
            Some(0) => (Some(6), &[], &[]),
            Some(1) => (Some(4), &["5.claim", "5.json", "6.claim", "6.json"], &["4.fro"]),
            _ => (None, &[], &["0.fro", "2.fro", "4.fro"]),
        };
        assert_eq!(info.removed_through, through, "retain {retain:?}");
        assert_eq!(archived(&o, "base"), bases, "retain {retain:?}");
        if retain.is_some() {
            assert_eq!(archived(&o, "changes"), changes, "retain {retain:?}");
        } else {
            assert_eq!(archived(&o, "changes").len(), 12);
        }
        assert!(o.central.base_path(6).exists(), "the live base stays");
        let fresh = o.central.root().parent().unwrap().join("dung.fro");
        create_local(&o.central, &fresh, "dung", None).unwrap();
        same(Desk::open(fresh).s.doc(), o.a.s.doc());
        // Nothing new to archive: nothing more is deleted.
        let again = compact_central(&o.a.path, WAIT).unwrap();
        assert_eq!(removed(&again), (vec![], vec![]), "retain {retain:?}");
    }
}

/// A sync's auto-compaction writes bases but never deletes (§13.3).
#[test]
fn auto_compaction_never_deletes() {
    let mut o = retaining(Some(0));
    let options = SyncOptions {
        compact_after: 1,
        ..SyncOptions::default()
    };
    for h in [3100.0, 3200.0, 3300.0] {
        let w = o.a.wall(0);
        run(&mut o.a.s, "set_wall_height", json!({"wall": w, "height": h}));
        o.a.sync(&options).unwrap();
    }
    let info = o.central.info().unwrap();
    assert_eq!((info.base_seq, info.removed_through), (3, None));
    assert!(o.central.base_path(0).exists() && o.central.base_path(2).exists());
}

/// A version 1 central opens as "keep all" and its next write is version 2
/// with both keys; an unknown later version is refused.
#[test]
fn a_v1_central_opens_and_is_written_as_v2() {
    let mut o = office(false);
    let path = o.central.root().join("central.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let m = v.as_object_mut().unwrap();
    m.remove("retain_compactions");
    m.remove("removed_through");
    m.insert("format_version".into(), json!(1));
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let central = Central::open(o.central.root()).unwrap();
    let info = central.info().unwrap();
    assert_eq!(
        (
            info.format_version,
            info.retain_compactions,
            info.removed_through
        ),
        (1, None, None)
    );
    let done = generation(&mut o, 3100.0);
    assert_eq!(removed(&done), (vec![], vec![]), "keep all");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(v["format_version"], 2);
    assert_eq!((v["base_seq"].clone(), v["retain_compactions"].clone(), v["removed_through"].clone()), (json!(2), Value::Null, Value::Null));
    assert!(v.as_object().unwrap().contains_key("retain_compactions"));
    assert!(v.as_object().unwrap().contains_key("removed_through"));
    let mut v = v;
    v["format_version"] = json!(3);
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    assert_eq!(Central::open(o.central.root()).unwrap_err().code, INVALID_CENTRAL);
}

/// A compaction killed after marking `removed_through` leaves files that
/// nothing reads; the next compaction deletes them.
#[test]
fn a_killed_delete_is_finished_by_the_next_compaction() {
    let mut o = retaining(None);
    generation(&mut o, 3100.0);
    assert_eq!(archived(&o, "base"), ["0.fro"]);
    // The crash: marked, not deleted.
    set_info(&o, |i| i.removed_through = Some(2));
    let wall = o.a.s.doc().get(o.a.wall(0)).unwrap().uid;
    assert!(element_history(&o.central, wall).unwrap().entries.is_empty());
    let r = o.b.sync(&SyncOptions::default()).unwrap();
    assert!(r.pulled.is_empty(), "b synced at 0 rebuilds from the base");
    same(o.b.s.doc(), o.a.s.doc());
    let done = compact_central(&o.a.path, WAIT).unwrap();
    assert_eq!(removed(&done), (vec![1, 2], vec![0]));
    assert!(archived(&o, "base").is_empty() && archived(&o, "changes").is_empty());
    assert_eq!(o.central.info().unwrap().removed_through, Some(2));
}

/// A copy last synced before the removed range keeps its unsynced edits:
/// theirs is built from its sync base, a different property merges and the
/// same property is a conflict, never a silent loss.
#[test]
fn a_copy_synced_before_the_removed_range_syncs_with_no_lost_edit() {
    let mut o = retaining(Some(0));
    let c_path = o.central.root().parent().unwrap().join("chi.fro");
    create_local(&o.central, &c_path, "chi", None).unwrap();
    let mut c = Desk::open(c_path);
    let wb = o.b.wall(0);
    run(&mut o.b.s, "set_wall_height", json!({"wall": wb, "height": 2500}));
    let wc = c.wall(1);
    run(&mut c.s, "set_name", json!({"element": wc, "name": "C"}));
    let done = generation(&mut o, 3100.0);
    assert_eq!(removed(&done), (vec![1, 2], vec![0]));
    let w0 = o.a.wall(0);
    run(&mut o.a.s, "set_name", json!({"element": w0, "name": "A"}));
    o.a.sync(&SyncOptions::default()).unwrap();

    // Chi: another wall, merges.
    let r = c.sync(&SyncOptions::default()).unwrap();
    assert_eq!((r.pulled, r.written), (vec![3], Some(4)));
    assert_eq!(c.name_of(c.wall(1)).as_deref(), Some("C"));
    assert_eq!(c.name_of(c.wall(0)).as_deref(), Some("A"));
    let h = |d: &Desk| d.s.doc().get(d.wall(0)).unwrap().as_wall().unwrap().clone();
    assert_eq!(h(&c), h(&o.a));

    // Binh: the wall a set the height of, a conflict until resolved.
    let e = o.b.sync(&SyncOptions::default()).unwrap_err();
    assert_eq!(e.failure.code, SYNC_CONFLICT);
    assert!(!e.conflicts.is_empty());
    assert!(e.conflicts.iter().all(|x| !x.mine.is_empty() && !x.theirs.is_empty()));
    let r = o.b.sync(&resolve(&e, Side::Mine)).unwrap();
    assert_eq!(r.written, Some(5));
    o.a.sync(&SyncOptions::default()).unwrap();
    same(o.a.s.doc(), o.b.s.doc());
    assert_eq!(o.a.name_of(o.a.wall(1)).as_deref(), Some("C"));
}

/// History ends with the marker and blame names the paths last set before
/// `removed_through`, for an element that existed then; an element made
/// after the removal has neither.
#[test]
fn history_and_blame_show_the_marker() {
    let mut o = retaining(Some(1));
    generation(&mut o, 3100.0);
    generation(&mut o, 3200.0);
    let wall = o.a.s.doc().get(o.a.wall(0)).unwrap().uid;
    let marker = json!({"archived_and_removed": {"through_seq": 2}});

    let history = element_history(&o.central, wall).unwrap();
    assert_eq!(history.entries.iter().map(|h| h.seq).collect::<Vec<_>>(), [4, 3]);
    let rows = history.to_rows();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2], marker);
    assert_eq!(rows[0]["seq"], 4);
    assert!(rows[0]["paths"].is_array() && rows[0]["change_set"].is_string());

    let blame = element_blame(&o.central, wall).unwrap();
    assert!(!blame.lines.is_empty() && !blame.archived_and_removed.is_empty());
    for a in &blame.archived_and_removed {
        assert!(blame.lines.iter().all(|l| l.path != a.path));
    }
    let rows = blame.to_rows();
    assert_eq!(rows.len(), blame.lines.len() + blame.archived_and_removed.len());
    let a = &blame.archived_and_removed[0];
    let row = rows.iter().find(|r| r["path"] == json!(a.path)).unwrap();
    assert_eq!(row, &json!({"path": a.path, "archived_and_removed": {"through_seq": 2}}));
    let paths: Vec<&str> = rows.iter().filter_map(|r| r["path"].as_str()).collect();
    assert!(paths.windows(2).all(|p| p[0] <= p[1]), "by path");

    // A level made after the removal: no marker.
    let l = id(&run(&mut o.a.s, "create_level", json!({"name": "L2", "elevation": 3000})));
    o.a.sync(&SyncOptions::default()).unwrap();
    let new = o.a.s.doc().get(l).unwrap().uid;
    let h = element_history(&o.central, new).unwrap();
    assert_eq!((h.entries.len(), h.archived_and_removed), (1, None));
    assert!(element_blame(&o.central, new).unwrap().archived_and_removed.is_empty());

    // Keep all: no marker.
    let mut all = retaining(None);
    generation(&mut all, 3100.0);
    let w = all.a.s.doc().get(all.a.wall(0)).unwrap().uid;
    assert_eq!(element_history(&all.central, w).unwrap().archived_and_removed, None);
}

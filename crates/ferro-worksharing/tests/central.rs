use ferro_core::model::change::Change;
use ferro_core::model::{Document, Uid};
use ferro_worksharing::*;
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

fn owner(user: &str, n: u128) -> Owner {
    Owner {
        user: user.into(),
        local_copy: Uid(0x0190_0000_0000_7000_8000_0000_0000_0000 | n),
    }
}

fn set(base_seq: u64, by: &Owner, path: &str) -> ChangeSet {
    ChangeSet::new(
        Uid::from_name(path),
        base_seq,
        Author {
            user: by.user.clone(),
            local_copy: by.local_copy,
            agent: None,
        },
        "2026-12-03T09:30:00Z".into(),
        Some("walls".into()),
        vec![Change::Set {
            path: path.into(),
            value: json!(3000.0),
        }],
    )
}

fn new_central(dir: &Path) -> Central {
    Central::create(
        &dir.join("p.ferro-central"),
        Uid::from_name("p"),
        &Document::new("P"),
    )
    .unwrap()
}

fn age(path: &Path, secs: u64) {
    let t = SystemTime::now() - Duration::from_secs(secs);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

#[test]
fn create_writes_the_layout_and_open_reads_it() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    for f in ["central.json", "base/0.fro", "changes", "locks", "requests"] {
        assert!(c.root().join(f).exists(), "{f}");
    }
    let opened = Central::open(c.root()).unwrap();
    let info = opened.info().unwrap();
    assert_eq!(info.format, CENTRAL_FORMAT);
    assert_eq!(info.format_version, 2);
    assert_eq!(info.retain_compactions, Some(10));
    assert_eq!(info.removed_through, None);
    assert_eq!(info.project, Uid::from_name("p"));
    assert_eq!(info.ownership_mode, OwnershipMode::Strict);
    assert_eq!(info.base_seq, 0);
    assert_eq!(opened.read_base(0).unwrap().project().name, "P");
    let leftovers: Vec<_> = fs::read_dir(c.root().join("base"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(leftovers.len(), 1, "{leftovers:?}");
    assert!(opened.change_sets_after(0).unwrap().is_empty());
}

#[test]
fn create_refuses_a_folder_with_files_and_open_refuses_a_non_central() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("busy");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("x.txt"), "x").unwrap();
    let e = Central::create(&root, Uid::from_name("p"), &Document::new("P")).unwrap_err();
    assert_eq!(e.code, INVALID_CENTRAL);
    assert_eq!(Central::open(&root).unwrap_err().code, INVALID_CENTRAL);
    let e = Central::open(&tmp.path().join("absent")).unwrap_err();
    assert_eq!(e.code, CENTRAL_UNREACHABLE);

    let c = new_central(tmp.path());
    fs::write(
        c.root().join("central.json"),
        r#"{"format":"ferro-central","format_version":3}"#,
    )
    .unwrap();
    let e = Central::open(c.root()).unwrap_err();
    assert_eq!(e.code, INVALID_CENTRAL);
    assert!(e.message.contains("format_version"), "{}", e.message);
}

#[test]
fn change_sets_take_the_next_seq_and_read_back_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let (a, b) = (owner("an", 1), owner("binh", 2));
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        assert_eq!(
            c.write_change_set(&g, set(0, &a, "/elements/x/name"))
                .unwrap()
                .seq,
            1
        );
    }
    {
        let g = c.lock_sync(&b, Duration::ZERO).unwrap();
        let written = c
            .write_change_set(&g, set(1, &b, "/elements/y/name"))
            .unwrap();
        assert_eq!(written.seq, 2);
        let e = c
            .write_change_set(&g, set(5, &b, "/elements/y/name"))
            .unwrap_err();
        assert_eq!(e.code, INVALID_CENTRAL);
    }
    let all = c.change_sets_after(0).unwrap();
    assert_eq!(all.iter().map(|s| s.seq).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(all[1].author.user, "binh");
    assert_eq!(all[1].changes[0].path(), "/elements/y/name");
    assert_eq!(c.change_sets_after(1).unwrap().len(), 1);
    assert_eq!(c.last_seq().unwrap(), 2);

    let file: serde_json::Value =
        serde_json::from_slice(&fs::read(c.root().join("changes/2.json")).unwrap()).unwrap();
    assert_eq!(file["format"], "ferro-change-set");
    assert_eq!(file["format_version"], 1);
    assert_eq!(file["seq"], 2);
    assert_eq!(file["base_seq"], 1);
    assert_eq!(file["author"]["agent"], serde_json::Value::Null);
    assert_eq!(file["changes"][0]["op"], "set");
    assert!(file.get("journal").is_none());
}

#[test]
fn a_sync_still_writing_hides_later_seqs_until_it_is_stale() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let a = owner("an", 1);
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        c.write_change_set(&g, set(0, &a, "/elements/x/name"))
            .unwrap();
    }
    let claim = c.root().join("changes/2.claim");
    fs::write(&claim, "{}").unwrap();
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        assert_eq!(
            c.write_change_set(&g, set(1, &a, "/elements/z/name"))
                .unwrap()
                .seq,
            3
        );
    }
    assert_eq!(
        c.change_sets_after(0).unwrap().len(),
        1,
        "seq 2 is still being written"
    );
    age(&claim, SYNC_LOCK_STALE + 60);
    let seqs: Vec<u64> = c
        .change_sets_after(0)
        .unwrap()
        .iter()
        .map(|s| s.seq)
        .collect();
    assert_eq!(seqs, vec![1, 3], "a killed sync's seq is skipped");
}

#[test]
fn broken_or_foreign_change_sets_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let a = owner("an", 1);
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        c.write_change_set(&g, set(0, &a, "/elements/x/name"))
            .unwrap();
    }
    let path = c.root().join("changes/1.json");
    let good = fs::read_to_string(&path).unwrap();
    for (bad, why) in [
        ("{\"format\":\"ferro-chan", "EOF"),
        (
            good.replace("\"format_version\": 1", "\"format_version\": 2")
                .as_str(),
            "format_version 2",
        ),
        (
            good.replace("ferro-change-set", "other").as_str(),
            "not a ferro-change-set",
        ),
        (
            good.replace("\"seq\": 1", "\"seq\": 7").as_str(),
            "file says seq 7",
        ),
    ] {
        fs::write(&path, bad).unwrap();
        let e = c.change_sets_after(0).unwrap_err();
        assert_eq!(e.code, INVALID_CENTRAL);
        assert!(e.message.contains(why), "{why}: {}", e.message);
    }
    fs::remove_file(&path).unwrap();
    fs::remove_file(c.root().join("changes/1.claim")).unwrap();
    fs::write(c.root().join("changes/2.json"), good).unwrap();
    assert_eq!(
        c.change_sets_after(0).unwrap_err().code,
        INVALID_CENTRAL,
        "seq 1 has neither file nor claim"
    );
}

#[test]
fn sync_lock_is_exclusive_released_on_drop_and_broken_when_stale() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let (a, b) = (owner("an", 1), owner("binh", 2));
    let ga = c.lock_sync(&a, Duration::ZERO).unwrap();
    let e = c.lock_sync(&b, Duration::from_millis(250)).unwrap_err();
    assert_eq!(e.code, CENTRAL_BUSY);
    assert!(e.message.contains("an ("), "{}", e.message);
    drop(ga);
    assert!(!c.root().join("sync.lock").exists());
    let gb = c.lock_sync(&b, Duration::ZERO).unwrap();
    assert_eq!(gb.owner(), &b);
    drop(gb);

    let lock = c.root().join("sync.lock");
    let old = json!({ "owner": a, "token": "dead", "since": 1 });
    fs::write(&lock, old.to_string()).unwrap();
    let g = c.lock_sync(&b, Duration::ZERO).unwrap();
    assert!(g.is_held());
    drop(g);

    fs::write(&lock, "{\"own").unwrap();
    assert_eq!(
        c.lock_sync(&b, Duration::ZERO).unwrap_err().code,
        CENTRAL_BUSY
    );
    age(&lock, SYNC_LOCK_STALE + 60);
    assert!(
        c.lock_sync(&b, Duration::ZERO).unwrap().is_held(),
        "an unreadable old lock is broken by its age"
    );
    let names: Vec<String> = fs::read_dir(c.root())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names
            .iter()
            .any(|n| n.starts_with("sync.lock.stale") || n.starts_with(".tmp-")),
        "{names:?}"
    );
}

#[test]
fn writes_need_this_central_s_held_sync_lock() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let other = Central::create(
        &tmp.path().join("q.ferro-central"),
        Uid::from_name("q"),
        &Document::new("Q"),
    )
    .unwrap();
    let a = owner("an", 1);
    let g = other.lock_sync(&a, Duration::ZERO).unwrap();
    assert_eq!(
        c.write_change_set(&g, set(0, &a, "/x")).unwrap_err().code,
        CENTRAL_BUSY
    );
    fs::remove_file(other.root().join("sync.lock")).unwrap();
    assert!(!g.is_held());
    assert_eq!(
        other
            .write_change_set(&g, set(0, &a, "/x"))
            .unwrap_err()
            .code,
        CENTRAL_BUSY
    );

    let g = c.lock_sync(&a, Duration::ZERO).unwrap();
    c.write_base(&g, 1, &Document::new("P1")).unwrap();
    assert_eq!(
        c.write_base(&g, 1, &Document::new("P1")).unwrap_err().code,
        INVALID_CENTRAL
    );
    let mut info = c.info().unwrap();
    info.base_seq = 1;
    c.write_info(&g, &info).unwrap();
    assert_eq!(c.info().unwrap().base_seq, 1);
    assert_eq!(c.read_base(1).unwrap().project().name, "P1");
}

#[test]
fn ownership_is_claimed_once_and_released_only_by_its_owner() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let (a, b) = (owner("an", 1), owner("binh", 2));
    let a_laptop = owner("an", 3);
    let wall = OwnershipKey::Uid(Uid::from_name("wall"));
    let ws = OwnershipKey::Workset(Uid::from_name("ws"));

    assert!(c.owner_of(wall).unwrap().is_none());
    assert_eq!(c.claim_ownership(wall, &a).unwrap().owner, a);
    assert_eq!(
        c.claim_ownership(wall, &a).unwrap().owner,
        a,
        "claiming again is granted"
    );
    let e = c.claim_ownership(wall, &a_laptop).unwrap_err();
    assert_eq!(
        e.code, OWNED_BY_OTHER,
        "the same user on another local copy is another owner"
    );
    assert!(e.message.contains("an ("), "{}", e.message);
    assert!(!c.release_ownership(wall, &b).unwrap());
    c.claim_ownership(ws, &b).unwrap();
    c.claim_ownership(OwnershipKey::Standards, &b).unwrap();

    let keys: Vec<OwnershipKey> = c.ownership().unwrap().iter().map(|r| r.key).collect();
    assert_eq!(keys.len(), 3);
    assert!(c.root().join("locks/workset+standards.json").exists());

    assert!(c.release_ownership(wall, &a).unwrap());
    assert!(c.owner_of(wall).unwrap().is_none());
    assert_eq!(c.claim_ownership(wall, &b).unwrap().owner, b);
}

#[test]
fn ownership_keys_round_trip_through_strings_and_file_stems() {
    let u = Uid::from_name("k");
    for key in [
        OwnershipKey::Uid(u),
        OwnershipKey::Workset(u),
        OwnershipKey::Standards,
        OwnershipKey::ViewWorkset(u),
        OwnershipKey::FamilyWorkset(u),
    ] {
        assert_eq!(key.to_string().parse::<OwnershipKey>().unwrap(), key);
        assert!(!key.file_stem().contains('/'));
        assert_eq!(OwnershipKey::from_file_stem(&key.file_stem()).unwrap(), key);
    }
    assert_eq!(
        OwnershipKey::ViewWorkset(u).to_string(),
        format!("workset/view/{u}")
    );
    assert!("workset/nope".parse::<OwnershipKey>().is_err());
    assert!("".parse::<OwnershipKey>().is_err());
}

#[test]
fn cloud_drive_folders_are_refused() {
    for p in [
        "/Users/an/Dropbox/office/p.ferro-central",
        "/Users/an/Dropbox (Studio)/p.ferro-central",
        "/Users/an/Library/CloudStorage/OneDrive-Personal/p.ferro-central",
        "C:\\Users\\an\\OneDrive - Studio\\p.ferro-central",
        "/Volumes/GoogleDrive/My Drive/p.ferro-central",
        "/Users/an/Library/Mobile Documents/com~apple~CloudDocs/p.ferro-central",
    ] {
        assert!(cloud_drive_marker(Path::new(p)).is_some(), "{p}");
    }
    for p in [
        "/Volumes/office/projects/p.ferro-central",
        "/mnt/nas/dropboxes-old2/p",
        "\\\\server\\share\\p",
    ] {
        assert!(cloud_drive_marker(Path::new(p)).is_none(), "{p}");
    }

    let tmp = tempfile::tempdir().unwrap();
    check_share(tmp.path()).unwrap();
    assert!(
        fs::read_dir(tmp.path()).unwrap().next().is_none(),
        "the probe is removed"
    );
    fs::write(tmp.path().join(".dropbox"), "").unwrap();
    let root = tmp.path().join("p.ferro-central");
    let e = Central::create(&root, Uid::from_name("p"), &Document::new("P")).unwrap_err();
    assert_eq!(e.code, UNSUPPORTED_SHARE);
}

#[test]
fn racing_writers_publish_each_seq_exactly_once() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let root = c.root().to_path_buf();
    let writers = 8;
    let start = std::sync::Barrier::new(writers);
    let results: Vec<Result<u64, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..writers)
            .map(|i| {
                let root = root.clone();
                let start = &start;
                scope.spawn(move || {
                    let me = owner(&format!("user{i}"), i as u128 + 1);
                    let central = Central::open(&root).unwrap();
                    start.wait();
                    let guard = central
                        .lock_sync(&me, Duration::from_secs(20))
                        .map_err(|f| f.code.clone())?;
                    let base = central.last_seq().unwrap();
                    central
                        .write_change_set(&guard, set(base, &me, &format!("/elements/w{i}/name")))
                        .map(|s| s.seq)
                        .map_err(|f| f.code)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for r in &results {
        assert!(
            r.is_ok() || r.as_ref().err().map(String::as_str) == Some(CENTRAL_BUSY),
            "{r:?}"
        );
    }
    let mut won: Vec<u64> = results
        .iter()
        .filter_map(|r| r.as_ref().ok().copied())
        .collect();
    won.sort_unstable();
    let expected: Vec<u64> = (1..=won.len() as u64).collect();
    assert_eq!(won, expected, "seqs 1..k, no duplicates");
    assert_eq!(
        won.len(),
        writers,
        "with sync.lock every writer gets its turn"
    );
    let read: Vec<u64> = c
        .change_sets_after(0)
        .unwrap()
        .iter()
        .map(|s| s.seq)
        .collect();
    assert_eq!(read, expected);
}

#[test]
fn a_writer_whose_lock_was_broken_cannot_take_a_seq() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let (a, b) = (owner("an", 1), owner("binh", 2));
    let ga = c.lock_sync(&a, Duration::ZERO).unwrap();
    // `an` stalls; its lock is broken as stale and `binh` takes it.
    fs::remove_file(c.root().join("sync.lock")).unwrap();
    let gb = c.lock_sync(&b, Duration::ZERO).unwrap();
    let e = c
        .write_change_set(&ga, set(0, &a, "/elements/x/name"))
        .unwrap_err();
    assert_eq!(e.code, CENTRAL_BUSY);
    assert_eq!(
        c.write_change_set(&gb, set(0, &b, "/elements/x/name"))
            .unwrap()
            .seq,
        1
    );

    // A seq someone else claimed is skipped, never shared.
    fs::write(
        c.root().join("changes/2.claim"),
        json!({ "owner": a, "since": 1 }).to_string(),
    )
    .unwrap();
    assert_eq!(
        c.write_change_set(&gb, set(1, &b, "/elements/y/name"))
            .unwrap()
            .seq,
        3
    );
    assert!(!c.root().join("changes/2.json").exists());
    drop(ga);
    assert!(
        gb.is_held(),
        "dropping the broken guard leaves the new lock alone"
    );
}

#[test]
fn a_killed_write_leaves_nothing_a_reader_takes_for_a_change_set() {
    let tmp = tempfile::tempdir().unwrap();
    let c = new_central(tmp.path());
    let a = owner("an", 1);
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        c.write_change_set(&g, set(0, &a, "/elements/x/name"))
            .unwrap();
    }
    let good = fs::read_to_string(c.root().join("changes/1.json")).unwrap();
    // Killed after the temp file was half written: never renamed into place.
    fs::write(
        c.root().join("changes/.tmp-0190-killed.part"),
        &good[..good.len() / 2],
    )
    .unwrap();
    fs::write(
        c.root().join(".tmp-0190-killed.part"),
        "{\"format\":\"ferro-cen",
    )
    .unwrap();
    assert_eq!(c.last_seq().unwrap(), 1, "temp files take no seq");
    assert_eq!(c.change_sets_after(0).unwrap().len(), 1);
    assert_eq!(
        c.info().unwrap().base_seq,
        0,
        "central.json is untouched by its temp"
    );
    assert!(Central::open(c.root()).is_ok());

    // Killed after claiming seq 2, while writing the claim itself.
    let claim = c.root().join("changes/2.claim");
    fs::write(&claim, "{\"own").unwrap();
    assert_eq!(
        c.last_seq().unwrap(),
        2,
        "a claim, even truncated, keeps its seq"
    );
    assert_eq!(
        c.change_sets_after(0).unwrap().len(),
        1,
        "readers wait at a fresh claim"
    );
    age(&claim, SYNC_LOCK_STALE + 60);
    {
        let g = c.lock_sync(&a, Duration::ZERO).unwrap();
        assert_eq!(
            c.write_change_set(&g, set(1, &a, "/elements/z/name"))
                .unwrap()
                .seq,
            3
        );
    }
    let seqs: Vec<u64> = c
        .change_sets_after(0)
        .unwrap()
        .iter()
        .map(|s| s.seq)
        .collect();
    assert_eq!(
        seqs,
        vec![1, 3],
        "the killed sync's seq is skipped once stale"
    );
}

//! Multi-client worksharing harness (M7-15.2.9, ADR 0020 §4, §5): two
//! local copies of one central on a temporary folder, edited and
//! synchronised at random, with concurrent syncs, a sync process killed
//! mid-way and a broken change set. Every session ends with one central
//! state equal to both local copies, in memory and reopened from disk.
//!
//! `FERRO_WS_SESSIONS` (default 12) sets the number of random sessions,
//! `FERRO_WS_SEED` the first seed; CI runs 100.

use ferro_core::algo::Kernel;
use ferro_core::model::change::diff;
use ferro_core::model::{Document, ElementId, Uid};
use ferro_core::ops::{AnyCommand, ExecContext, Failure, OwnershipCheck, SequentialIds, Session};
use ferro_worksharing::{
    central_state, compact_central, create_central, create_local, synchronize_central, Central,
    CentralOwnership, Relinquish, Side, SyncError, SyncOptions, Synced, CENTRAL_BUSY,
    INVALID_CENTRAL, OWNED_BY_OTHER, SYNC_CONFLICT,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

/// Environment variable naming the local copy a child process syncs.
const CHILD: &str = "FERRO_WS_CHILD";

fn kernel() -> Arc<dyn Kernel> {
    Arc::new(ferro_kernel::SolidcoreKernel::new())
}

/// Print a step when `FERRO_WS_TRACE` is set.
fn trace(line: impl FnOnce() -> String) {
    if std::env::var_os("FERRO_WS_TRACE").is_some() {
        eprintln!("  {}", line());
    }
}

/// xorshift64*: a seeded generator, so a failing session can be replayed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// A fresh temporary folder, removed on drop.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let p = std::env::temp_dir().join(format!("ferro-ws-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("temp folder");
        Folder(p)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).expect("element id")
}

/// The office every session starts from: a level, four walls, a door.
fn office_doc() -> Document {
    let mut s = Session::new(Document::new("Office"), Box::new(SequentialIds::new(1)));
    s.set_kernel(Some(kernel()));
    let mut run = |name: &str, args: Value| {
        s.execute(
            AnyCommand::from_tool(name, &args).expect("tool"),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    };
    let l1 = id(&run("create_level", json!({"name": "L1", "elevation": 0})));
    let walls = run(
        "create_walls",
        json!({"points": [[0, 0, 0], [6000, 0, 0], [6000, 4000, 0], [0, 4000, 0], [0, 2000, 0]], "closed": false,
               "level": l1, "height": 3000}),
    );
    let first = walls["elements"][0].clone();
    run(
        "create_opening",
        json!({"wall": first, "kind": "door", "position": 2000}),
    );
    s.doc().clone()
}

/// One user's open local copy.
struct Desk {
    path: PathBuf,
    s: Session,
    /// Whether commits ask the central for ownership (else offline edits).
    owned: bool,
}

impl Desk {
    fn open(path: PathBuf, owned: bool) -> Desk {
        let (doc, _) = ferro_io::load_fro(&path).expect("local copy opens");
        let local = ferro_io::load_local_copy(&path)
            .expect("local copy reads")
            .expect("is a local copy");
        let mut d = Desk {
            path,
            s: Session::new(Document::new("x"), Box::new(ferro_io::SystemIds)),
            owned,
        };
        d.restart(doc, &local);
        d
    }

    fn restart(&mut self, doc: Document, local: &ferro_io::LocalCopy) {
        let mut s = Session::new(doc, Box::new(ferro_io::SystemIds));
        s.set_kernel(Some(kernel()));
        if self.owned {
            let check: Arc<dyn OwnershipCheck> =
                Arc::new(CentralOwnership::open(local).expect("central reachable"));
            s = s.with_ownership(check);
        }
        self.s = s;
    }

    fn edit(&mut self, name: &str, args: Value) -> Result<Value, Failure> {
        let cmd = AnyCommand::from_tool(name, &args).expect("tool");
        let r = self
            .s
            .execute(cmd, &ExecContext::user())
            .map(|o| o.output)
            .map_err(|f| f.into_iter().next().expect("a failure"));
        trace(|| format!("{} {name} {args} -> {}", self.who(), r.is_ok()));
        r
    }

    fn who(&self) -> String {
        self.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Walls by uid order (local ids differ between copies).
    fn walls(&self) -> Vec<(Uid, ElementId)> {
        let mut v: Vec<_> = self
            .s
            .doc()
            .elements()
            .filter(|e| e.as_wall().is_some())
            .map(|e| (e.uid, e.id))
            .collect();
        v.sort();
        v
    }

    fn element_by_uid(&self, uid: Uid) -> Option<ElementId> {
        self.s.doc().elements().find(|e| e.uid == uid).map(|e| e.id)
    }

    fn level(&self) -> ElementId {
        self.s
            .doc()
            .elements()
            .find(|e| e.as_level().is_some())
            .map(|e| e.id)
            .expect("a level")
    }

    /// One random edit; a refusal by ownership leaves the model unchanged.
    fn random_edit(&mut self, rng: &mut Rng, n: u64) -> Result<(), Failure> {
        let walls = self.walls();
        let pick = walls[rng.below(walls.len())].1;
        match rng.below(6) {
            0 => self.edit(
                "set_name",
                json!({"element": pick, "name": format!("w{n}")}),
            ),
            1 => {
                let h = 2500 + 100 * rng.below(16);
                self.edit("set_wall_height", json!({"wall": pick, "height": h}))
            }
            2 => {
                let v = [
                    100.0 * rng.below(5) as f64,
                    100.0 * rng.below(5) as f64,
                    0.0,
                ];
                self.edit("move_elements", json!({"elements": [pick], "vector": v}))
            }
            3 => {
                // A new wall: near the office or 5 km out, at 0°, 30° or 45°.
                let far = rng.chance(30);
                let o = if far { 5_000_000.0 } else { 0.0 };
                let x = o + 1000.0 * rng.below(20) as f64;
                let y = o + 10_000.0 + 1000.0 * rng.below(20) as f64;
                let a = [0.0f64, 30.0, 45.0][rng.below(3)].to_radians();
                let end = [x + 3000.0 * a.cos(), y + 3000.0 * a.sin(), 0.0];
                let level = self.level();
                self.edit(
                    "create_wall",
                    json!({"start": [x, y, 0.0], "end": end, "level": level, "height": 3000}),
                )
            }
            4 if walls.len() > 4 => self.edit("delete_elements", json!({"elements": [pick]})),
            _ => self.edit(
                "set_name",
                json!({"element": pick, "name": format!("x{n}")}),
            ),
        }
        .map(|_| ())
    }

    /// Synchronize, resolving conflicts at random and retrying a busy central.
    fn sync(&mut self, rng: &mut Rng) -> Synced {
        self.sync_with(rng, SyncOptions::default())
    }

    /// Sync with `options`, resolving conflicts and waiting out a busy central.
    fn sync_with(&mut self, rng: &mut Rng, mut options: SyncOptions) -> Synced {
        for _ in 0..8 {
            let r = synchronize_central(&self.path, self.s.doc(), &[], &options, Some(&kernel()));
            trace(|| match &r {
                Ok(r) => format!(
                    "{} sync pulled {:?} wrote {:?}",
                    self.who(),
                    r.pulled,
                    r.written
                ),
                Err(e) => format!(
                    "{} sync {} {:?}",
                    self.who(),
                    e.failure.code,
                    e.conflicts.iter().map(|c| &c.path).collect::<Vec<_>>()
                ),
            });
            match r {
                Ok(r) => {
                    self.restart(r.document.clone(), &r.local);
                    return r;
                }
                Err(e) => resolve(&mut options, e, rng),
            }
        }
        panic!("{}: sync did not finish", self.path.display());
    }
}

/// Turn a stopped sync into its retry: a side for each conflict, or a wait.
fn resolve(options: &mut SyncOptions, e: SyncError, rng: &mut Rng) {
    if e.failure.code == SYNC_CONFLICT {
        for c in e.conflicts {
            let side = if rng.chance(50) {
                Side::Mine
            } else {
                Side::Theirs
            };
            options.resolutions.insert(c.path, side);
        }
    } else if e.failure.code == CENTRAL_BUSY {
        std::thread::sleep(Duration::from_millis(50));
    } else {
        panic!("sync failed: {:?}", e.failure);
    }
}

struct Office {
    folder: Folder,
    central: Central,
    a: Desk,
    b: Desk,
}

fn office(name: &str, owned: bool) -> Office {
    let folder = Folder::new(name);
    let root = folder.0.join("office.ferro-central");
    let a_path = folder.0.join("an.fro");
    let (central, _) =
        create_central(&root, &office_doc(), &[], &a_path, "an").expect("create central");
    let b_path = folder.0.join("binh.fro");
    create_local(&central, &b_path, "binh", Some(&kernel())).expect("create local");
    Office {
        a: Desk::open(a_path, owned),
        b: Desk::open(b_path, owned),
        central,
        folder,
    }
}

/// Both copies sync until neither pulls anything, then: one central state,
/// equal to both copies in memory and reopened from disk.
fn converge(o: &mut Office, rng: &mut Rng, what: &str) {
    for _ in 0..4 {
        let a = o.a.sync(rng);
        let b = o.b.sync(rng);
        let a2 = o.a.sync(rng);
        if b.written.is_none() && a2.pulled.is_empty() && a.written.is_none() {
            break;
        }
    }
    let same = |x: &Document, y: &Document, which: &str| {
        let d = diff(x, y).expect("diff");
        assert!(d.is_empty(), "{what}: {which} differ: {d:?}");
    };
    same(o.a.s.doc(), o.b.s.doc(), "the two copies");
    let (now, seq) = central_state(&o.central, Some(&kernel())).expect("central state");
    same(&now, o.a.s.doc(), "central and copy");
    for d in [&o.a, &o.b] {
        let (doc, _) = ferro_io::load_fro(&d.path).expect("reopen");
        same(&doc, d.s.doc(), "copy on disk and in memory");
        let local = ferro_io::load_local_copy(&d.path)
            .ok()
            .flatten()
            .expect("local");
        assert_eq!(local.synced_seq, seq, "{what}: synced to the last seq");
    }
}

/// One random session: `rounds` steps of edits, syncs, reloads and
/// concurrent syncs by both copies.
fn random_session(seed: u64) {
    eprintln!("session seed {seed}");
    let mut rng = Rng::new(seed);
    let owned = rng.chance(50);
    let mut o = office(&format!("s{seed}"), owned);
    let rounds = 4 + rng.below(8);
    let mut n = 0;
    for _ in 0..rounds {
        for _ in 0..1 + rng.below(3) {
            n += 1;
            let desk = if rng.chance(50) { &mut o.a } else { &mut o.b };
            if let Err(f) = desk.random_edit(&mut rng, n) {
                // Ownership refusals are expected; nothing else is.
                assert!(
                    f.code.starts_with("ferro.worksharing.") && owned,
                    "seed {seed}: edit failed: {f:?}"
                );
            }
        }
        match rng.below(5) {
            0 => {
                o.a.sync(&mut rng);
            }
            1 => {
                o.b.sync(&mut rng);
            }
            2 => concurrent_sync(&mut o, &mut rng),
            3 => {
                // Write a base at the newest set, then archive what is before it:
                // the other copy pulls through `archive/`.
                let options = SyncOptions {
                    compact_after: 1,
                    ..SyncOptions::default()
                };
                o.a.sync_with(&mut rng, options);
                compact_central(&o.a.path, Duration::from_secs(5))
                    .unwrap_or_else(|f| panic!("seed {seed}: compact_central: {f:?}"));
            }
            _ => {}
        }
    }
    converge(&mut o, &mut rng, &format!("seed {seed} (owned {owned})"));
}

/// Both copies sync at once from two threads; `sync.lock` orders them.
fn concurrent_sync(o: &mut Office, rng: &mut Rng) {
    let (pa, pb) = (o.a.path.clone(), o.b.path.clone());
    let (da, db) = (o.a.s.doc().clone(), o.b.s.doc().clone());
    let (ra, rb) = std::thread::scope(|sc| {
        let ta = sc
            .spawn(|| synchronize_central(&pa, &da, &[], &SyncOptions::default(), Some(&kernel())));
        let tb = sc
            .spawn(|| synchronize_central(&pb, &db, &[], &SyncOptions::default(), Some(&kernel())));
        (ta.join(), tb.join())
    });
    for (desk, r) in [(&mut o.a, ra), (&mut o.b, rb)] {
        let r = r.expect("sync thread");
        trace(|| match &r {
            Ok(r) => format!(
                "{} concurrent sync pulled {:?} wrote {:?}",
                desk.who(),
                r.pulled,
                r.written
            ),
            Err(e) => format!(
                "{} concurrent sync {}: {}",
                desk.who(),
                e.failure.code,
                e.failure.message
            ),
        });
        match r {
            Ok(r) => desk.restart(r.document.clone(), &r.local),
            // The second one may meet the first one's changes.
            Err(e) if e.failure.code == SYNC_CONFLICT || e.failure.code == CENTRAL_BUSY => {
                desk.sync(rng);
            }
            Err(e) => panic!("concurrent sync: {:?}", e.failure),
        }
    }
}

fn sessions() -> u64 {
    std::env::var("FERRO_WS_SESSIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(12)
}

#[test]
fn random_two_client_sessions_end_in_one_document() {
    let first: u64 = std::env::var("FERRO_WS_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    for seed in first..first + sessions() {
        random_session(seed);
    }
}

#[test]
fn two_copies_with_no_edits_sync_to_nothing() {
    let mut rng = Rng::new(7);
    let mut o = office("empty", true);
    let a = o.a.sync(&mut rng);
    let b = o.b.sync(&mut rng);
    assert_eq!((a.written, b.written), (None, None));
    assert_eq!(o.central.last_seq().ok(), Some(0));
    converge(&mut o, &mut rng, "empty");
}

/// Child process: edit and sync the local copy named by `FERRO_WS_CHILD`
/// until killed. Does nothing in a normal run.
#[test]
fn child_syncs_until_killed() {
    let Ok(path) = std::env::var(CHILD) else {
        return;
    };
    let mut desk = Desk::open(PathBuf::from(path), false);
    let mut rng = Rng::new(u64::from(std::process::id()));
    for n in 0.. {
        let _ = desk.random_edit(&mut rng, n);
        desk.sync(&mut rng);
    }
}

/// Make `sync.lock` and claims look older than `SYNC_LOCK_STALE`, as after
/// the wait a user would see.
fn age_leftovers(root: &Path) {
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1);
    let lock = root.join("sync.lock");
    if let Ok(bytes) = std::fs::read(&lock) {
        if let Ok(mut v) = serde_json::from_slice::<Value>(&bytes) {
            v["since"] = json!(0);
            let _ = std::fs::write(&lock, v.to_string());
        }
        set_old(&lock, old);
    }
    let changes = std::fs::read_dir(root.join("changes"))
        .into_iter()
        .flatten();
    for p in changes.flatten().map(|e| e.path()) {
        if p.extension().is_some_and(|x| x == "claim") {
            set_old(&p, old);
        }
    }
}

fn set_old(p: &Path, t: std::time::SystemTime) {
    if let Ok(f) = std::fs::File::options().write(true).open(p) {
        let _ = f.set_modified(t);
    }
}

#[test]
fn a_sync_process_killed_at_a_random_moment_is_recovered() {
    let mut rng = Rng::new(42);
    let mut o = office("killed", false);
    let child_path = o.folder.0.join("child.fro");
    create_local(&o.central, &child_path, "chau", Some(&kernel())).expect("third copy");
    let exe = std::env::current_exe().expect("test binary");
    let mut busy_seen = 0;
    for round in 0..6 {
        let mut child = Command::new(&exe)
            .args(["child_syncs_until_killed", "--exact", "--test-threads=1"])
            .env(CHILD, &child_path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("child starts");
        std::thread::sleep(Duration::from_millis(300 + 150 * rng.below(8) as u64));
        let root = o.central.root().to_path_buf();
        // Odd rounds wait for the child to hold `sync.lock`, so a slow runner
        // still kills inside a sync.
        if round % 2 == 1 {
            let until = std::time::Instant::now() + Duration::from_secs(10);
            while !root.join("sync.lock").exists() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        child.kill().expect("kill");
        let _ = child.wait();
        if root.join("sync.lock").exists() {
            // A dead holder blocks others until its lock is stale.
            let options = SyncOptions {
                lock_wait: Duration::from_millis(200),
                ..SyncOptions::default()
            };
            let e = synchronize_central(&o.a.path, o.a.s.doc(), &[], &options, None)
                .expect_err("lock held by the killed sync");
            assert_eq!(e.failure.code, CENTRAL_BUSY, "round {round}");
            busy_seen += 1;
        }
        age_leftovers(&root);
        let _ = o.a.random_edit(&mut rng, 1000 + round);
        o.a.sync(&mut rng);
        // The killed copy reopens from disk and syncs on.
        let mut c = Desk::open(child_path.clone(), false);
        c.sync(&mut rng);
    }
    let mut c = Desk::open(child_path, false);
    c.sync(&mut rng);
    converge(&mut o, &mut rng, "after kills");
    let mut c2 = Desk::open(o.folder.0.join("child.fro"), false);
    c2.sync(&mut rng);
    let d = diff(c2.s.doc(), o.a.s.doc()).expect("diff");
    assert!(d.is_empty(), "the killed copy converges too: {d:?}");
    eprintln!("killed syncs that left sync.lock: {busy_seen} of 6");
    assert!(busy_seen >= 1, "no kill landed inside a sync");
}

#[test]
fn a_sync_killed_between_claim_and_write_does_not_lose_changes() {
    let mut rng = Rng::new(5);
    let mut o = office("claim", false);
    // A dead sync claimed seq 1 and never wrote it.
    let claim = o.central.root().join("changes").join("1.claim");
    std::fs::write(
        &claim,
        r#"{"owner":{"user":"dead","local_copy":"0"},"since":0}"#,
    )
    .expect("claim");
    let walls = o.a.walls();
    o.a.edit("set_name", json!({"element": walls[0].1, "name": "A"}))
        .expect("edit");
    let walls = o.b.walls();
    o.b.edit("set_name", json!({"element": walls[1].1, "name": "B"}))
        .expect("edit");
    // While the claim is fresh, a sync with changes writes nothing.
    for desk in [&o.a, &o.b] {
        let e = synchronize_central(&desk.path, desk.s.doc(), &[], &SyncOptions::default(), None)
            .expect_err("a fresh claim blocks the pull");
        assert_eq!(e.failure.code, CENTRAL_BUSY);
    }
    assert_eq!(o.central.last_seq().ok(), Some(1), "only the claim");
    // Later the claim is stale and every set is read.
    age_leftovers(o.central.root());
    converge(&mut o, &mut rng, "fresh claim");
    let names: Vec<_> =
        o.a.s
            .doc()
            .elements()
            .filter_map(|e| e.name.clone())
            .collect();
    assert!(
        names.iter().any(|n| n == "A") && names.iter().any(|n| n == "B"),
        "{names:?}"
    );
}

#[test]
fn both_copies_delete_the_same_wall_offline() {
    let mut rng = Rng::new(23);
    let mut o = office("double-delete", false);
    let uid = o.a.walls()[3].0;
    let wa = o.a.element_by_uid(uid).expect("wall");
    o.a.edit("delete_elements", json!({"elements": [wa]}))
        .expect("delete");
    o.a.sync(&mut rng);
    let wb = o.b.element_by_uid(uid).expect("wall");
    o.b.edit("delete_elements", json!({"elements": [wb]}))
        .expect("delete");
    o.b.sync(&mut rng);
    converge(&mut o, &mut rng, "double delete");
    assert!(o.b.element_by_uid(uid).is_none());
}

/// M7-15.2.18: the random sessions that once left a door hosted in a
/// deleted wall (the wall and its door resolved apart).
#[test]
fn random_sessions_12364_and_777810_end_in_one_document() {
    for seed in [12364, 777810] {
        random_session(seed);
    }
}

/// M7-15.2.18, rule A: An deletes a wall while Binh puts a door in it; the
/// second sync stops with a conflict at the door's reference, and either
/// side resolves to one document with no dangling reference.
#[test]
fn a_delete_against_a_new_door_in_that_wall_is_a_conflict() {
    for seed in [31, 32] {
        let mut rng = Rng::new(seed);
        let mut o = office("delete-vs-door", false);
        let uid = o.a.walls()[3].0;
        let wa = o.a.element_by_uid(uid).expect("wall");
        o.a.edit("delete_elements", json!({"elements": [wa]}))
            .expect("delete");
        o.a.sync(&mut rng);
        let wb = o.b.element_by_uid(uid).expect("wall");
        o.b.edit(
            "create_opening",
            json!({"wall": wb, "kind": "door", "position": 1000}),
        )
        .expect("door");
        let e = synchronize_central(&o.b.path, o.b.s.doc(), &[], &SyncOptions::default(), None)
            .expect_err("a conflict");
        assert_eq!(e.failure.code, SYNC_CONFLICT, "{:?}", e.failure);
        assert!(
            e.conflicts.iter().any(|c| c.path.ends_with("/host_id")),
            "{:?}",
            e.conflicts.iter().map(|c| &c.path).collect::<Vec<_>>()
        );
        o.b.sync(&mut rng);
        converge(&mut o, &mut rng, "delete vs door");
    }
}

#[test]
fn a_broken_change_set_refuses_every_sync_until_repaired() {
    let mut rng = Rng::new(9);
    let mut o = office("broken", false);
    let walls = o.a.walls();
    o.a.edit("set_name", json!({"element": walls[0].1, "name": "A"}))
        .expect("edit");
    o.a.sync(&mut rng);
    let set = o.central.root().join("changes").join("1.json");
    let good = std::fs::read(&set).expect("set 1");
    let walls = o.b.walls();
    o.b.edit("set_name", json!({"element": walls[1].1, "name": "B"}))
        .expect("edit");
    let snapshot = |p: &Path| std::fs::read(p).expect("file");
    for broken in [
        good[..good.len() / 2].to_vec(),
        br#"{"format":"ferro.change-set","version":1,"changes":"x"}"#.to_vec(),
    ] {
        std::fs::write(&set, &broken).expect("break");
        let before = snapshot(&o.b.path);
        let e = synchronize_central(&o.b.path, o.b.s.doc(), &[], &SyncOptions::default(), None)
            .expect_err("a broken set refuses");
        assert_eq!(e.failure.code, INVALID_CENTRAL, "{:?}", e.failure);
        assert_eq!(snapshot(&o.b.path), before, "local copy unchanged");
        assert_eq!(o.central.last_seq().ok(), Some(1), "nothing written");
        assert!(
            !o.central.root().join("sync.lock").exists(),
            "lock released"
        );
        let e = create_local(&o.central, &o.folder.0.join("new.fro"), "dung", None)
            .expect_err("no new copy from a broken central");
        assert_eq!(e.code, INVALID_CENTRAL);
    }
    std::fs::write(&set, &good).expect("repair");
    converge(&mut o, &mut rng, "repaired");
}

const KEEP: Relinquish = Relinquish {
    borrowed: false,
    user_worksets: false,
    standards: false,
    view_worksets: false,
    family_worksets: false,
};

#[test]
fn relationship_rows_and_hosted_elements_need_the_other_copys_borrows() {
    let mut rng = Rng::new(3);
    let mut o = office("hosted", true);
    // An borrows wall 1 and the door, and keeps them over a sync.
    let walls = o.a.walls();
    let door =
        o.a.s
            .doc()
            .elements()
            .find(|e| e.as_family_instance().is_some())
            .map(|e| (e.uid, e.id))
            .expect("door");
    o.a.edit(
        "set_name",
        json!({"element": walls[1].1, "name": "An's wall"}),
    )
    .expect("borrow wall");
    o.a.edit("set_name", json!({"element": door.1, "name": "An's door"}))
        .expect("borrow door");
    let keep = SyncOptions {
        relinquish: KEEP,
        ..SyncOptions::default()
    };
    let r = synchronize_central(&o.a.path, o.a.s.doc(), &[], &keep, Some(&kernel()))
        .expect("sync keeping borrows");
    o.a.restart(r.document.clone(), &r.local);
    o.b.sync(&mut rng);

    let snapshot = |d: &Desk| ferro_io::document_to_json(d.s.doc()).expect("json");
    let host =
        o.b.s
            .doc()
            .get(o.b.element_by_uid(door.0).expect("door in Binh's copy"))
            .and_then(|e| e.host_id)
            .expect("door has a host");
    let wb = o.b.walls();
    let free = wb
        .iter()
        .map(|w| w.1)
        .find(|w| *w != host && Some(*w) != o.b.element_by_uid(walls[1].0))
        .expect("a free wall");
    let borrowed = o.b.element_by_uid(walls[1].0).expect("An's wall");

    // A row linking a free wall and An's wall needs both.
    let before = snapshot(&o.b);
    let e =
        o.b.edit(
            "create_relationship",
            json!({"kind": "connect", "elements": [free, borrowed]}),
        )
        .expect_err("needs An's wall");
    assert_eq!(e.code, OWNED_BY_OTHER, "{e:?}");
    assert_eq!(snapshot(&o.b), before, "nothing changed");
    // Deleting the host needs the door it hosts, borrowed by An.
    let e =
        o.b.edit("delete_elements", json!({"elements": [host]}))
            .expect_err("needs An's door");
    assert_eq!(e.code, OWNED_BY_OTHER, "{e:?}");
    assert_eq!(snapshot(&o.b), before, "nothing changed");
    // A row between two free walls is fine.
    let other_free = wb
        .iter()
        .map(|w| w.1)
        .find(|w| *w != host && *w != free && *w != borrowed)
        .expect("a second free wall");
    o.b.edit(
        "create_relationship",
        json!({"kind": "connect", "elements": [free, other_free]}),
    )
    .expect("free walls connect");

    // An gives everything back; Binh's delete now goes through.
    let r = synchronize_central(&o.a.path, o.a.s.doc(), &[], &SyncOptions::default(), None)
        .expect("relinquish");
    o.a.restart(r.document.clone(), &r.local);
    o.b.sync(&mut rng);
    let host =
        o.b.s
            .doc()
            .get(o.b.element_by_uid(door.0).expect("door"))
            .and_then(|e| e.host_id)
            .expect("host");
    o.b.edit("delete_elements", json!({"elements": [host]}))
        .expect("free now");
    converge(&mut o, &mut rng, "hosted");
    assert!(
        o.a.element_by_uid(door.0).is_none(),
        "the door went with its host"
    );
}

//! History and blame of an element (ADR 0020 §6), read from the central's
//! change sets.

use crate::central::Central;
use crate::change_set::{Author, ChangeSet};
use ferro_core::model::change::{escape, Change};
use ferro_core::model::Uid;
use ferro_core::ops::Failure;
use serde_json::Value;
use std::collections::BTreeMap;

/// One change set that touched an element (`get_element_history`).
#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    /// The change set's seq in the central.
    pub seq: u64,
    /// The change set's uid.
    pub uid: Uid,
    /// Who wrote the change set.
    pub author: Author,
    /// UTC time, RFC 3339.
    pub time: String,
    /// The comment given at Synchronize with Central.
    pub comment: Option<String>,
    /// The element's paths the set changed, in set order.
    pub paths: Vec<String>,
}

/// The change set that last set one path of an element (`get_blame`).
#[derive(Debug, Clone, PartialEq)]
pub struct BlameLine {
    /// A property path (`/elements/<uid>/name`); the element path itself
    /// when the element was removed.
    pub path: String,
    /// The change set's seq in the central.
    pub seq: u64,
    /// Who wrote the change set.
    pub author: Author,
    /// UTC time, RFC 3339.
    pub time: String,
    /// The comment given at Synchronize with Central.
    pub comment: Option<String>,
    /// `true` when the set removed this path.
    pub removed: bool,
}

fn element_path(element: Uid) -> String {
    format!("/elements/{element}")
}

fn under(path: &str, prefix: &str) -> bool {
    path == prefix
        || path
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Every change set of the central, oldest first.
fn change_sets(central: &Central) -> Result<Vec<ChangeSet>, Failure> {
    central.change_sets_after(0)
}

/// The change sets that touched `element`, newest first, with the paths
/// each one changed (`get_element_history`). Only the element's own paths
/// count: a relationship row linking it (join, cut, host) is not in its
/// history.
pub fn get_element_history(central: &Central, element: Uid) -> Result<Vec<HistoryEntry>, Failure> {
    let prefix = element_path(element);
    let mut out: Vec<HistoryEntry> = change_sets(central)?
        .into_iter()
        .filter_map(|set| {
            let paths: Vec<String> = set
                .changes
                .iter()
                .map(|c| c.path())
                .filter(|p| under(p, &prefix))
                .map(str::to_string)
                .collect();
            (!paths.is_empty()).then_some(HistoryEntry {
                seq: set.seq,
                uid: set.uid,
                author: set.author,
                time: set.time,
                comment: set.comment,
                paths,
            })
        })
        .collect();
    out.reverse();
    Ok(out)
}

/// The leaf paths of `value` at `path`: objects are walked, anything else
/// (arrays included, as the change format replaces them whole) is a leaf.
fn leaves(path: &str, value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (k, v) in map {
                leaves(&format!("{path}/{}", escape(k)), v, out);
            }
        }
        _ => out.push(path.to_string()),
    }
}

/// For each path of `element`, the change set that last set it, by path
/// (`get_blame`). A whole element written by a set (added, or brought
/// back) blames each of its properties on that set; paths no change set
/// touched (the state of base 0) have no line.
pub fn get_blame(central: &Central, element: Uid) -> Result<Vec<BlameLine>, Failure> {
    Ok(blame(&change_sets(central)?, element))
}

fn blame(sets: &[ChangeSet], element: Uid) -> Vec<BlameLine> {
    let prefix = element_path(element);
    let mut lines: BTreeMap<String, BlameLine> = BTreeMap::new();
    for set in sets {
        for change in &set.changes {
            let path = change.path();
            if !under(path, &prefix) {
                continue;
            }
            // The set replaces what is at or below `path`, and a former
            // leaf above it (an empty object or null) is no longer a leaf.
            lines.retain(|p, _| !under(p, path) && !under(path, p));
            let mut paths = Vec::new();
            let removed = match change {
                Change::Set { value, .. } => {
                    leaves(path, value, &mut paths);
                    false
                }
                Change::Remove { .. } => {
                    paths.push(path.to_string());
                    true
                }
            };
            for p in paths {
                lines.insert(
                    p.clone(),
                    BlameLine {
                        path: p,
                        seq: set.seq,
                        author: set.author.clone(),
                        time: set.time.clone(),
                        comment: set.comment.clone(),
                        removed,
                    },
                );
            }
        }
    }
    lines.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::{create_central, create_local};
    use crate::sync::{synchronize_central, SyncOptions};
    use ferro_core::model::{Document, ElementId};
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
    use serde_json::json;
    use std::path::PathBuf;

    fn run(s: &mut Session, name: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    }

    struct Desk {
        path: PathBuf,
        s: Session,
    }

    impl Desk {
        fn open(path: PathBuf) -> Desk {
            let (doc, _) = ferro_io::load_fro(&path).unwrap();
            let s = Session::new(doc, Box::new(SequentialIds::new(10_000)));
            Desk { path, s }
        }

        fn sync(&mut self, comment: &str) -> Option<u64> {
            let options = SyncOptions {
                comment: Some(comment.into()),
                ..SyncOptions::default()
            };
            let r = synchronize_central(&self.path, self.s.doc(), &[], &options, None).unwrap();
            self.s = Session::new(r.document, Box::new(SequentialIds::new(20_000)));
            r.written
        }

        fn by_uid(&self, uid: Uid) -> ElementId {
            self.s.doc().find_uid(uid).unwrap().id
        }

        fn level(&self) -> ElementId {
            self.s
                .doc()
                .elements()
                .find(|e| e.name.as_deref() == Some("L1"))
                .unwrap()
                .id
        }
    }

    /// One wall; An and Binh each have a local copy.
    fn office() -> (tempfile::TempDir, crate::Central, Desk, Desk, Uid) {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Session::new(Document::new("Office"), Box::new(SequentialIds::new(1)));
        let out = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        let l1: ElementId = serde_json::from_value(out["element"].clone()).unwrap();
        let out = run(
            &mut s,
            "create_wall",
            json!({"start": {"x":0,"y":0,"z":0}, "end": {"x":6000,"y":0,"z":0}, "level": l1, "height": 3000}),
        );
        let w: ElementId = serde_json::from_value(out["element"].clone()).unwrap();
        let wall = s.doc().get(w).unwrap().uid;
        let root = tmp.path().join("office.ferro-central");
        let a = tmp.path().join("an.fro");
        let (central, _) = create_central(&root, s.doc(), s.journal(), &a, "an").unwrap();
        let b = tmp.path().join("binh.fro");
        create_local(&central, &b, "binh", None).unwrap();
        (tmp, central, Desk::open(a), Desk::open(b), wall)
    }

    fn line<'a>(blame: &'a [BlameLine], path: &str) -> &'a BlameLine {
        blame
            .iter()
            .find(|l| l.path == path)
            .unwrap_or_else(|| panic!("no line for {path}: {blame:?}"))
    }

    #[test]
    fn history_and_blame_after_three_syncs_by_two_users() {
        let (_tmp, central, mut a, mut b, wall) = office();
        let w = a.by_uid(wall);
        run(&mut a.s, "set_name", json!({"element": w, "name": "North"}));
        assert_eq!(a.sync("name"), Some(1));
        assert_eq!(b.sync("pull"), None);
        let w = b.by_uid(wall);
        run(
            &mut b.s,
            "set_wall_height",
            json!({"wall": w, "height": 3300}),
        );
        assert_eq!(b.sync("height"), Some(2));
        assert_eq!(a.sync("pull"), None);
        let w = a.by_uid(wall);
        run(
            &mut a.s,
            "set_name",
            json!({"element": w, "name": "North 2"}),
        );
        assert_eq!(a.sync("rename"), Some(3));

        let history = get_element_history(&central, wall).unwrap();
        let seqs: Vec<u64> = history.iter().map(|h| h.seq).collect();
        assert_eq!(seqs, vec![3, 2, 1]);
        assert_eq!(history[1].author.user, "binh");
        assert_eq!(history[1].comment.as_deref(), Some("height"));
        let p = element_path(wall);
        assert_eq!(history[0].paths, vec![format!("{p}/name")]);
        assert!(history[1].paths.iter().all(|x| under(x, &p)));

        let blame = get_blame(&central, wall).unwrap();
        let name = line(&blame, &format!("{p}/name"));
        assert_eq!((name.seq, name.author.user.as_str()), (3, "an"));
        let height: Vec<&BlameLine> = blame.iter().filter(|l| l.seq == 2).collect();
        assert!(!height.is_empty(), "{blame:?}");
        assert!(height.iter().all(|l| l.author.user == "binh" && !l.removed));
        assert!(
            height.iter().any(|l| l.path.ends_with("height")),
            "{height:?}"
        );
        assert!(blame.iter().all(|l| l.seq != 1), "{blame:?}");
        // An element nobody changed has no history.
        assert!(get_element_history(&central, Uid(3)).unwrap().is_empty());
        assert!(get_blame(&central, Uid(3)).unwrap().is_empty());
    }

    #[test]
    fn history_blames_each_property_of_an_added_element_then_its_removal() {
        let (_tmp, central, mut a, mut b, _) = office();
        let level = b.level();
        let out = run(
            &mut b.s,
            "create_wall",
            json!({"start": {"x":0,"y":5000,"z":0}, "end": {"x":3000,"y":5000,"z":0}, "level": level, "height": 2800}),
        );
        let id: ElementId = serde_json::from_value(out["element"].clone()).unwrap();
        let shed = b.s.doc().get(id).unwrap().uid;
        assert_eq!(b.sync("shed"), Some(1));
        let blame = get_blame(&central, shed).unwrap();
        assert!(blame.len() > 1, "{blame:?}");
        assert!(blame.iter().all(|l| l.seq == 1 && l.author.user == "binh"));
        let p = element_path(shed);
        assert!(blame.iter().all(|l| l.path.starts_with(&format!("{p}/"))));

        assert_eq!(a.sync("pull"), None);
        let id = a.by_uid(shed);
        run(&mut a.s, "set_name", json!({"element": id, "name": "Shed"}));
        assert_eq!(a.sync("name"), Some(2));
        let blame = get_blame(&central, shed).unwrap();
        assert_eq!(line(&blame, &format!("{p}/name")).seq, 2);
        assert!(blame.iter().filter(|l| l.seq == 1).count() > 0);

        run(&mut a.s, "delete_elements", json!({"elements": [id]}));
        assert_eq!(a.sync("gone"), Some(3));
        let blame = get_blame(&central, shed).unwrap();
        assert_eq!(blame.len(), 1, "{blame:?}");
        assert_eq!(blame[0].path, p);
        assert!(blame[0].removed);
        assert_eq!(blame[0].seq, 3);
        let seqs: Vec<u64> = get_element_history(&central, shed)
            .unwrap()
            .iter()
            .map(|h| h.seq)
            .collect();
        assert_eq!(seqs, vec![3, 2, 1]);
    }

    #[test]
    fn history_blame_drops_a_former_leaf_above_a_later_set() {
        let author = Author {
            user: "an".into(),
            local_copy: Uid(1),
            agent: None,
        };
        let e = Uid(9);
        let p = element_path(e);
        let set = |seq: u64, changes: Vec<Change>| {
            let mut s = ChangeSet::new(
                Uid(seq.into()),
                seq - 1,
                author.clone(),
                "t".into(),
                None,
                changes,
            );
            s.seq = seq;
            s
        };
        let sets = vec![
            set(
                1,
                vec![Change::Set {
                    path: p.clone(),
                    value: json!({"name": "A", "params": {}, "mark": null}),
                }],
            ),
            set(
                2,
                vec![Change::Set {
                    path: format!("{p}/params/fire"),
                    value: json!("EI 60"),
                }],
            ),
            set(
                3,
                vec![Change::Set {
                    path: format!("{p}/mark/text"),
                    value: json!("D1"),
                }],
            ),
        ];
        let lines: Vec<(String, u64)> = blame(&sets, e)
            .into_iter()
            .map(|l| (l.path, l.seq))
            .collect();
        assert_eq!(
            lines,
            vec![
                (format!("{p}/mark/text"), 3),
                (format!("{p}/name"), 1),
                (format!("{p}/params/fire"), 2),
            ]
        );
    }

    #[test]
    fn history_paths_match_only_the_element_and_not_a_longer_uid() {
        assert!(under("/elements/a", "/elements/a"));
        assert!(under("/elements/a/name", "/elements/a"));
        assert!(!under("/elements/ab/name", "/elements/a"));
        let mut out = Vec::new();
        leaves(
            "/e",
            &json!({"a": {"b": 1, "c": []}, "d~/x": {}, "n": null}),
            &mut out,
        );
        out.sort();
        assert_eq!(out, vec!["/e/a/b", "/e/a/c", "/e/d~0~1x", "/e/n"]);
    }
}

//! User worksets to a workshared Revit document (ADR 0020 §10): created by
//! name (`Workset.Create`) and set on each element (`ELEM_PARTITION_PARAM`).
//! Revit worksets are not elements, so neither op is tagged or deleted.

use crate::plan::RevitOp;
use ferro_core::model::Document;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Uid of the single [`OpWorksetAssignments`] op.
pub const WORKSET_ASSIGNMENTS_UID: &str = "ferro:workset_assignments";

/// A user workset, found by its Ferro uid (or name) or created.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpWorkset {
    pub uid: String,
    pub signature: String,
    pub name: String,
    /// Revit *Visible in all views*.
    pub visible_by_default: bool,
}

/// One element's workset: both by Ferro uid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpAssignment {
    pub element: String,
    pub workset: String,
}

/// The workset of every sent element that has one, sent after all elements.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpWorksetAssignments {
    pub uid: String,
    pub signature: String,
    pub assignments: Vec<OpAssignment>,
}

/// The workset ops of `doc`, none when it is not workshared.
pub(crate) fn workset_ops(doc: &Document) -> Vec<RevitOp> {
    doc.worksets()
        .into_iter()
        .filter_map(|e| {
            let ws = e.as_workset()?;
            Some(RevitOp::Workset(OpWorkset {
                uid: e.uid.to_string(),
                signature: String::new(),
                name: e.label(),
                visible_by_default: ws.visible_by_default,
            }))
        })
        .collect()
}

/// The assignments of the elements whose uids are in `sent`, if any.
pub(crate) fn assignment_op(doc: &Document, sent: &HashSet<String>) -> Option<RevitOp> {
    let assignments: Vec<OpAssignment> = doc
        .elements()
        .filter_map(|e| {
            let ws = doc.get(e.workset?)?;
            let element = e.uid.to_string();
            sent.contains(&element).then(|| OpAssignment {
                element,
                workset: ws.uid.to_string(),
            })
        })
        .collect();
    (!assignments.is_empty()).then(|| {
        RevitOp::WorksetAssignments(OpWorksetAssignments {
            uid: WORKSET_ASSIGNMENTS_UID.into(),
            signature: String::new(),
            assignments,
        })
    })
}

#[cfg(test)]
mod tests {
    use crate::import::{import, RevitSnapshot, RevitWorkset};
    use crate::plan::tests_support::house;
    use crate::plan::{plan, RevitOp, RevitState};
    use ferro_core::model::ElementId;
    use ferro_core::ops::{AnyCommand, ExecContext};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, name: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    }

    fn id(v: &Value) -> ElementId {
        serde_json::from_value(v["element"].clone()).unwrap()
    }

    #[test]
    fn a_document_without_worksets_sends_no_workset_ops() {
        let s = house();
        let ops = plan(s.doc(), &RevitState::default(), None);
        assert!(!ops
            .iter()
            .any(|o| matches!(o, RevitOp::Workset(_) | RevitOp::WorksetAssignments(_))));
    }

    #[test]
    fn worksets_go_before_the_elements_and_assignments_after_them() {
        let mut s = house();
        let first = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
        let facade = id(&run(
            &mut s,
            "create_workset",
            json!({"name": "Facade", "visible_by_default": false}),
        ));
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .unwrap()
            .id;
        run(
            &mut s,
            "set_element_workset",
            json!({"elements": [wall], "workset": facade}),
        );
        let doc = s.doc();
        let ops = plan(doc, &RevitState::default(), None);

        let worksets: Vec<&super::OpWorkset> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::Workset(w) => Some(w),
                _ => None,
            })
            .collect();
        let names: Vec<(&str, bool)> = worksets
            .iter()
            .map(|w| (w.name.as_str(), w.visible_by_default))
            .collect();
        assert_eq!(names, [("Workset1", true), ("Facade", false)]);
        assert_eq!(worksets[1].uid, doc.get(facade).unwrap().uid.to_string());
        assert!(worksets.iter().all(|w| !w.signature.is_empty()));

        let pos = |f: &dyn Fn(&RevitOp) -> bool| ops.iter().position(f).unwrap();
        let last_workset = ops
            .iter()
            .rposition(|o| matches!(o, RevitOp::Workset(_)))
            .unwrap();
        assert!(last_workset < pos(&|o| matches!(o, RevitOp::Wall { .. })));
        assert!(last_workset < pos(&|o| matches!(o, RevitOp::Level { .. })));
        let Some(RevitOp::WorksetAssignments(a)) = ops.last() else {
            panic!("assignments last: {:?}", ops.last());
        };
        assert_eq!(a.uid, super::WORKSET_ASSIGNMENTS_UID);

        let ws_of = |uid: String| {
            a.assignments
                .iter()
                .find(|x| x.element == uid)
                .map(|x| x.workset.clone())
        };
        let uid = |i: ElementId| doc.get(i).unwrap().uid.to_string();
        assert_eq!(ws_of(uid(wall)), Some(uid(facade)));
        let walls: Vec<ElementId> = doc
            .elements()
            .filter(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .collect();
        assert_eq!(ws_of(uid(walls[1])), Some(uid(first)));
        let level = doc.levels()[0].id;
        assert_eq!(
            ws_of(uid(level)),
            Some(uid(first)),
            "levels have a user workset"
        );
        let sent: std::collections::HashSet<&str> = ops.iter().map(|o| o.uid()).collect();
        assert!(a
            .assignments
            .iter()
            .all(|x| sent.contains(x.element.as_str())));
        assert!(
            !a.assignments.iter().any(|x| x.element == uid(first)),
            "worksets themselves are not assigned"
        );
    }

    #[test]
    fn revit_worksets_and_assignments_import_by_name() {
        let mut snap: RevitSnapshot = crate::import::tests::revit_house();
        snap.worksets = vec![
            RevitWorkset {
                name: "Workset1".into(),
                visible_by_default: true,
            },
            RevitWorkset {
                name: "Facade".into(),
                visible_by_default: false,
            },
        ];
        for w in &mut snap.walls {
            w.workset = Some("Workset1".into());
        }
        snap.walls[0].workset = Some("Facade".into());
        snap.floors[0].workset = Some("Basement".into());

        let mut s = Session::new(
            ferro_core::model::Document::new("From Revit"),
            Box::new(ferro_core::ops::SequentialIds::new(7)),
        );
        let r = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.warnings[0].contains("Basement"));
        let doc = s.doc();
        let ws: Vec<(String, bool)> = doc
            .worksets()
            .iter()
            .map(|e| (e.label(), e.as_workset().unwrap().visible_by_default))
            .collect();
        assert_eq!(ws, [("Workset1".into(), true), ("Facade".into(), false)]);
        let facade = doc.worksets()[1].id;
        let walls: Vec<_> = doc.elements().filter(|e| e.as_wall().is_some()).collect();
        assert_eq!(
            walls.iter().filter(|e| e.workset == Some(facade)).count(),
            1
        );
        assert_eq!(walls.len(), snap.walls.len());

        // The add-in tags what the import created before the next one.
        let tag: std::collections::HashMap<String, String> = r.created.into_iter().collect();
        let uid = |u: &String| tag.get(u).cloned();
        for l in &mut snap.levels {
            l.ferro_uid = uid(&l.unique_id);
        }
        for t in snap.wall_types.iter_mut().chain(&mut snap.floor_types) {
            t.ferro_uid = uid(&t.unique_id);
        }
        for w in &mut snap.walls {
            w.ferro_uid = uid(&w.unique_id);
        }
        for f in &mut snap.floors {
            f.ferro_uid = uid(&f.unique_id);
        }
        for o in &mut snap.openings {
            o.ferro_uid = uid(&o.unique_id);
        }
        snap.known_ferro_uids = tag.values().cloned().collect();
        let again = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(again.updated, 0, "{again:?}");
        assert_eq!(s.doc().worksets().len(), 2);

        snap.walls[1].workset = Some("Facade".into());
        let moved = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(moved.updated, 1, "{moved:?}");
        let doc = s.doc();
        let on_facade = doc
            .elements()
            .filter(|e| e.as_wall().is_some() && e.workset == Some(facade))
            .count();
        assert_eq!(on_facade, 2);
    }
}

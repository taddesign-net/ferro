//! `push_pull_face` with `new_start_face` (ADR 0030 amendment 1 §10) through
//! the tool path: Forms only, journal round trip and replay, old journals,
//! the change format. The every-command checks run its `scenario_tests` entry.

use super::scenario_common_tests::*;
use super::*;
use crate::math::Vec3;
use crate::model::change::{apply, diff};
use serde_json::json;

fn replay(journal: &[JournalEntry]) -> Session {
    let mut s = session();
    for entry in journal {
        for cmd in &entry.commands {
            s.execute(cmd.clone(), &ExecContext::user())
                .unwrap_or_else(|f| panic!("replay {}: {f:?}", entry.transaction));
        }
    }
    s
}

fn journal_round_trip(s: &Session) -> (String, Vec<JournalEntry>) {
    let text = serde_json::to_string(s.journal()).expect("journal serialises");
    let back: Vec<JournalEntry> = serde_json::from_str(&text).expect("journal reads");
    (text, back)
}

#[test]
fn new_start_face_adds_a_segment_where_a_plain_pull_stretches() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), Vec3::Z);
    let faces = geometry(&s, bx).face_ids().count();

    let mut plain = session();
    let pb = boxed(&mut plain, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let o = run(
        &mut plain,
        "push_pull_face",
        json!({"element": pb, "face": top, "distance": 500}),
    );
    assert_eq!(o.output["mode"], "stretch");
    assert_eq!(geometry(&plain, pb).face_ids().count(), faces);

    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": bx, "face": top, "distance": 500, "new_start_face": true}),
    );
    assert_eq!(o.output["mode"], "prism");
    let b = geometry(&s, bx);
    assert_eq!(b.face_ids().count(), faces + 4, "four new side faces");
    assert!(b.face_points(top).is_ok(), "the pushed face keeps its id");
    let created = o.output["lineage"]["created"].as_array().expect("created");
    assert_eq!(created.len(), 4);
}

#[test]
fn new_start_face_is_refused_on_a_parametric_wall() {
    let mut s = session();
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(4000.0, 0.0, 0.0)}),
    ));
    let top = face_towards(&geometry(&s, w), Vec3::Z);
    let before = snapshot(&s);
    expect_code(
        &mut s,
        "push_pull_face",
        json!({"element": w, "face": top, "distance": 500, "new_start_face": true}),
        "ferro.model.wrong_type",
    );
    assert_eq!(snapshot(&s), before);
    // Without the flag the semantic path still edits the height.
    let o = run(
        &mut s,
        "push_pull_face",
        json!({"element": w, "face": top, "distance": 500, "new_start_face": false}),
    );
    assert_eq!(o.output["parameter"], "height");
}

#[test]
fn journal_carries_the_flag_and_replays_exactly() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), Vec3::Z);
    run(
        &mut s,
        "push_pull_face",
        json!({"element": bx, "face": top, "distance": 300, "new_start_face": true}),
    );
    let (text, back) = journal_round_trip(&s);
    assert!(text.contains(r#""new_start_face":true"#), "{text}");
    assert_eq!(back, s.journal());
    assert_eq!(snapshot(&replay(&back)), snapshot(&s));
    s.undo().expect("undo");
    s.redo().expect("redo");
    assert_eq!(snapshot(&replay(&back)), snapshot(&s));
}

#[test]
fn a_journal_without_the_field_replays_as_a_plain_pull() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), Vec3::Z);
    run(
        &mut s,
        "push_pull_face",
        json!({"element": bx, "face": top, "distance": 300}),
    );
    let (text, back) = journal_round_trip(&s);
    assert!(!text.contains("new_start_face"), "false is not written");
    assert_eq!(snapshot(&replay(&back)), snapshot(&s));
}

#[test]
fn the_change_format_carries_a_new_start_result() {
    let mut s = session();
    let bx = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let top = face_towards(&geometry(&s, bx), Vec3::Z);
    let before = s.doc().clone();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": bx, "face": top, "distance": 300, "new_start_face": true}),
    );
    let changes = diff(&before, s.doc()).expect("diff");
    assert!(!changes.is_empty());
    let applied = apply(&before, &changes).expect("apply");
    assert_eq!(applied.project(), s.doc().project());
    let a: Vec<_> = applied.elements().collect();
    let b: Vec<_> = s.doc().elements().collect();
    assert_eq!(a, b, "the pushed body arrives whole");
}

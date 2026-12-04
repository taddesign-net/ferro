//! The in-place text editor commits one `set_text_note`, changes nothing
//! on Esc or unchanged text, and an empty commit is refused with
//! `ferro.annotation.empty_text` (M7-7.13.9.2).

use super::*;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;
use serde_json::{json, Value};

fn exec(s: &mut Session, tool: &str, args: Value) -> Value {
    s.execute(
        AnyCommand::from_tool(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}")),
        &ExecContext::user(),
    )
    .unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
    .output
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).expect("element id")
}

/// A plan view with one text note "Note".
fn note() -> (Session, ElementId) {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let l = id(&exec(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let view = id(&exec(
        &mut s,
        "create_view",
        json!({"name": "Plan", "view_type": "plan_view", "level": l}),
    ));
    let n = id(&exec(
        &mut s,
        "create_text_note",
        json!({"content": "Note", "scope": {"view": view}, "origin": [0.0, 0.0, 0.0]}),
    ));
    (s, n)
}

#[test]
fn text_edit_in_place_commit_is_one_set_text_note_and_one_undo_step() {
    let (mut s, n) = note();
    let depth = s.undo_depth();
    let cmd = commit_command(s.doc(), n, "First line\nSecond line").expect("changed");
    assert_eq!(cmd.name(), "set_text_note");
    s.execute(cmd, &ExecContext::user()).expect("commit");
    assert_eq!(s.undo_depth(), depth + 1, "one undo step");
    assert_eq!(
        content_of(s.doc(), n).as_deref(),
        Some("First line\nSecond line")
    );
    s.undo();
    assert_eq!(
        content_of(s.doc(), n).as_deref(),
        Some("Note"),
        "Ctrl+Z restores"
    );
}

#[test]
fn text_edit_in_place_unchanged_text_or_esc_commits_nothing() {
    let (s, n) = note();
    assert!(commit_command(s.doc(), n, "Note").is_none());
    assert!(content_of(s.doc(), ElementId(9999)).is_none());
    assert!(commit_command(s.doc(), ElementId(9999), "x").is_none());
}

#[test]
fn text_edit_in_place_empty_commit_is_refused_with_empty_text() {
    let (s, n) = note();
    let depth = s.undo_depth();
    for empty in ["", "  \n\t "] {
        let cmd = commit_command(s.doc(), n, empty).expect("changed");
        let f = s.preview_on(s.doc(), &cmd).expect_err("refused");
        assert_eq!(f[0].code, "ferro.annotation.empty_text");
        assert!(refusal(&f).contains("ferro.annotation.empty_text"));
    }
    assert_eq!(s.undo_depth(), depth, "a refusal adds no step");
    assert_eq!(content_of(s.doc(), n).as_deref(), Some("Note"));
}

/// The app's editor: open on double-click, refuse an empty commit and stay
/// open, Esc-cancel changes nothing, commit is one undo step.
#[test]
#[ignore = "starts Ferro Link and sets FERRO_HOME; run with --ignored"]
fn text_edit_in_place_app_open_refuse_cancel_commit() {
    let home = std::env::temp_dir().join(format!("ferro-ux-text-edit-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let ctx = egui::Context::default();
    let mut app = FerroApp::with_context(&ctx, None);
    app.new_document();
    let cmd = |tool: &str, args: Value| AnyCommand::from_tool(tool, &args).expect(tool);
    assert!(app.run(cmd("create_level", json!({"name": "L1", "elevation": 0}))));
    let l = app
        .doc()
        .elements()
        .find(|e| e.as_level().is_some())
        .map(|e| e.id)
        .expect("level");
    assert!(app.run(cmd(
        "create_view",
        json!({"name": "Plan", "view_type": "plan_view", "level": l})
    )));
    let view = app
        .doc()
        .elements()
        .filter(|e| matches!(e.body, ElementBody::View(_)))
        .map(|e| e.id)
        .max()
        .expect("view");
    assert!(app.run(cmd(
        "create_text_note",
        json!({"content": "Note", "scope": {"view": view}, "origin": [0.0, 0.0, 0.0]})
    )));
    let n = app
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::TextNote(_)))
        .map(|e| e.id)
        .expect("note");
    let depth = app.session.undo_depth();
    crate::ui::type_edit::on_double_click(&mut app, n);
    assert_eq!(app.text_edit.as_ref().map(|e| e.note), Some(n));
    app.text_edit.as_mut().expect("open").buffer = " ".into();
    assert!(!app.commit_text_edit(), "empty is refused");
    let st = app.text_edit.as_ref().expect("stays open");
    assert!(st
        .error
        .as_deref()
        .is_some_and(|e| e.contains("ferro.annotation.empty_text")));
    app.cancel_text_edit();
    assert!(app.text_edit.is_none());
    assert_eq!(app.session.undo_depth(), depth, "Esc changes nothing");
    assert!(app.open_text_edit(n));
    app.text_edit.as_mut().expect("open").buffer = "Edited\nin place".into();
    assert!(app.commit_text_edit());
    assert_eq!(app.session.undo_depth(), depth + 1);
    assert_eq!(app.session.undo_name(), Some("set_text_note"));
    assert_eq!(
        content_of(app.session.doc(), n).as_deref(),
        Some("Edited\nin place")
    );
}

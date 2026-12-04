//! Set Work Plane in the app (ADR 0037 §5, HQ 2026-12-03): in a document
//! without a 3D view element the first Set creates "3D View" with its work
//! plane in one undo step. Ignored by default (they start Ferro Link and
//! set `FERRO_HOME`); run with
//! `cargo test -p ferro-app work_plane_ux -- --ignored --test-threads=1`.

use super::work_plane;
use crate::app::FerroApp;
use eframe::egui;
use ferro_core::model::ElementBody;
use ferro_core::ops::work_plane_commands::WorkPlaneHostArgs;
use ferro_core::{AnyCommand, ElementId};
use serde_json::json;

fn app(tag: &str) -> FerroApp {
    let home = std::env::temp_dir().join(format!("ferro-wp-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let mut app = FerroApp::with_context(&egui::Context::default(), None);
    app.new_document();
    app
}

fn count(app: &FerroApp, f: impl Fn(&ElementBody) -> bool) -> usize {
    app.session.doc().elements().filter(|e| f(&e.body)).count()
}

fn views(app: &FerroApp) -> usize {
    app.session.doc().views().len()
}

fn work_planes(app: &FerroApp) -> usize {
    count(app, |b| matches!(b, ElementBody::WorkPlane(_)))
}

#[test]
#[ignore]
fn work_plane_ux_first_set_creates_the_3d_view_in_one_step() {
    let mut app = app("first");
    let level = app.session.doc().levels().first().map(|e| e.id);
    let level: ElementId = match level {
        Some(l) => l,
        None => {
            let c = AnyCommand::from_tool("create_level", &json!({"name": "L", "elevation": 0}))
                .expect("args");
            assert!(app.run(c));
            app.session.doc().levels()[0].id
        }
    };
    assert_eq!(views(&app), 0, "a new document has only the in-memory view");
    let steps = app.undo_list().len();
    assert!(app.set_work_plane_host(WorkPlaneHostArgs::Level(level)));
    assert_eq!(app.undo_list().len(), steps + 1, "one undo step");
    assert_eq!((views(&app), work_planes(&app)), (1, 1));
    let view = app.active_view().expect("the new 3D view is active");
    let (wp, _) = work_plane::active(app.session.doc(), Some(view)).expect("work plane");
    assert!(app.has_work_plane());
    assert!(
        app.interaction.selection().is_empty(),
        "the work plane is not left selected"
    );
    // Undo and redo are plain.
    app.undo();
    assert_eq!((views(&app), work_planes(&app)), (0, 0));
    app.redo();
    assert_eq!((views(&app), work_planes(&app)), (1, 1));
    // A second Set with the same host reuses the work plane.
    assert!(app.set_work_plane_host(WorkPlaneHostArgs::Level(level)));
    assert_eq!(work_planes(&app), 1);
    // Clear: one step, the view draws on its level again.
    let steps = app.undo_list().len();
    app.clear_work_plane();
    assert_eq!(app.undo_list().len(), steps + 1);
    assert!(!app.has_work_plane());
    assert!(app.session.doc().get(wp).is_some(), "the work plane stays");
}

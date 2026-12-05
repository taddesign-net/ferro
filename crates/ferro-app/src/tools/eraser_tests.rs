//! Eraser (ADR 0030 amendment 4 §5): each modifier sends one command, and
//! a stroke is one undo step; real snaps on a box Form.

use super::eraser::{EraseMode, Stroke};
use super::*;
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::topo::EdgeId;
use ferro_core::{AnyCommand, Point3, Session, UnitVec3};
use ferro_snap::{snap, Projector, Ray, SnapScene, SnapSettings};
use std::collections::HashSet;

/// Plan view, 1 px = 10 mm.
struct Top;
impl Projector for Top {
    fn project(&self, p: Point3) -> Option<[f32; 2]> {
        Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
    }
}

/// A session with a 4000 × 2000 × 1500 box Form.
fn session() -> (Session, ElementId) {
    let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 4000, "depth": 2000, "height": 1500});
    let o = s
        .execute(
            AnyCommand::from_tool("create_box", &args).expect("args"),
            &ExecContext::user(),
        )
        .expect("box");
    let id = serde_json::from_value(o.output["element"].clone()).expect("id");
    (s, id)
}

/// The top edge through `(x, y)` at z = 1500.
fn top_edge(s: &Session, e: ElementId, x: f64, y: f64) -> EdgeId {
    let body = s.doc().get(e).and_then(|b| b.geometry()).expect("body");
    body.edges()
        .find(|(_, a, b)| {
            let on = |v: f64, lo: f64, hi: f64| v >= lo.min(hi) - 1e-6 && v <= lo.max(hi) + 1e-6;
            (a.z - 1500.0).abs() < 1e-6
                && (b.z - 1500.0).abs() < 1e-6
                && on(x, a.x, b.x)
                && on(y, a.y, b.y)
                && ((a.x - b.x).abs() < 1e-6 || (a.y - b.y).abs() < 1e-6)
        })
        .map(|(id, _, _)| id)
        .expect("a top edge")
}

/// One Eraser driven by real snaps on the session's document.
struct Rig {
    s: Session,
    form: ElementId,
    tool: ToolState,
    sel: HashSet<ElementId>,
    editing: Option<ElementId>,
}

impl Rig {
    fn new() -> Rig {
        let (s, form) = session();
        Rig {
            s,
            form,
            tool: ToolState::new(ToolKind::Eraser),
            sel: HashSet::new(),
            editing: None,
        }
    }

    fn snap_at(&self, x: f64, y: f64) -> Option<ferro_snap::SnapResult> {
        let sc = SnapScene::from_document_editing(self.s.doc(), &[], self.editing);
        let ray = Ray {
            origin: Point3::new(x, y, 100_000.0),
            dir: -UnitVec3::Z,
        };
        let c = Top.project(Point3::new(x, y, 1500.0))?;
        snap(&sc, &ray, c, &Top, None, &SnapSettings::default())
    }

    fn with_ctx<T>(
        &mut self,
        x: f64,
        y: f64,
        ctrl: bool,
        f: impl FnOnce(&mut ToolState, &ToolCtx) -> T,
    ) -> T {
        let snap = self.snap_at(x, y);
        let ctx = ToolCtx {
            doc: self.s.doc(),
            snap,
            ray: Ray {
                origin: Point3::new(x, y, 100_000.0),
                dir: -UnitVec3::Z,
            },
            selection: &self.sel,
            level: None,
            copy: ctrl,
            near_first_px: None,
            material: None,
            editing: self.editing,
            sub: &[],
            connector: None,
            frame: None,
        };
        f(&mut self.tool, &ctx)
    }

    /// A click (no drag) at `(x, y)` with Ctrl / Shift.
    fn click(&mut self, x: f64, y: f64, ctrl: bool, shift: bool) -> ToolEvent {
        self.with_ctx(x, y, ctrl, |t, c| t.click(c, shift))
    }

    /// A stroke through the points, modifiers held at the press.
    fn stroke(&mut self, pts: &[(f64, f64)], ctrl: bool, shift: bool) -> ToolEvent {
        let (first, rest) = pts.split_first().expect("points");
        self.tool.set_held(true);
        self.with_ctx(first.0, first.1, ctrl, |t, c| t.click(c, shift));
        let (last, mid) = rest.split_last().expect("two points");
        for p in mid {
            self.with_ctx(p.0, p.1, ctrl, |t, c| t.track(c));
        }
        self.with_ctx(last.0, last.1, ctrl, |t, c| t.track(c));
        self.tool.set_held(false);
        self.with_ctx(last.0, last.1, ctrl, |t, c| t.click(c, shift))
    }

    /// Run the event's command; the undo steps it made.
    fn run(&mut self, ev: ToolEvent) -> usize {
        let before = self.s.undo_depth();
        if let ToolEvent::Commit(c) = ev {
            self.s.execute(c, &ExecContext::user()).expect("runs");
        }
        self.s.undo_depth() - before
    }

    fn body(&self) -> ferro_core::topo::Body {
        self.s
            .doc()
            .get(self.form)
            .and_then(|x| x.geometry())
            .cloned()
            .expect("body")
    }
}

fn command(ev: &ToolEvent) -> serde_json::Value {
    match ev {
        ToolEvent::Commit(c) => serde_json::to_value(c).expect("json"),
        _ => panic!("no command"),
    }
}

#[test]
fn eraser_mode_follows_ctrl_and_shift() {
    assert_eq!(EraseMode::of(false, false), EraseMode::Delete);
    assert_eq!(EraseMode::of(true, false), EraseMode::Soften);
    assert_eq!(EraseMode::of(true, true), EraseMode::Unsoften);
    assert_eq!(EraseMode::of(false, true), EraseMode::Hide);
    assert!(
        Stroke::new(EraseMode::Soften).command().is_none(),
        "nothing picked"
    );
}

#[test]
fn eraser_ctrl_click_softens_one_edge_in_one_step() {
    let mut r = Rig::new();
    let front = top_edge(&r.s, r.form, 1000.0, 0.0);
    let ev = r.click(1000.0, 0.0, true, false);
    let c = command(&ev);
    assert_eq!(c["command"], "soften_edges");
    assert_eq!(c["edges"], serde_json::json!([front.0]));
    assert_eq!(r.run(ev), 1);
    assert!(r.body().is_soft(front));
    // Ctrl + Shift makes it hard again.
    let ev = r.click(1000.0, 0.0, true, true);
    assert_eq!(command(&ev)["soft"], false);
    assert_eq!(r.run(ev), 1);
    assert!(!r.body().is_soft(front));
}

#[test]
fn eraser_shift_hides_and_a_hidden_edge_shows_again_only_while_editing() {
    let mut r = Rig::new();
    let front = top_edge(&r.s, r.form, 1000.0, 0.0);
    let ev = r.click(1000.0, 0.0, false, true);
    assert_eq!(command(&ev)["command"], "hide_edges");
    assert_eq!(r.run(ev), 1);
    assert!(r.body().is_hidden(front));
    // Not edited: the hidden edge is no target; Shift there picks nothing.
    let ev = r.click(1000.0, 0.0, false, true);
    assert!(
        matches!(ev, ToolEvent::None),
        "the hidden edge is not a target"
    );
    // Edited: Shift on it shows it again.
    r.editing = Some(r.form);
    let ev = r.click(1000.0, 0.0, false, true);
    let c = command(&ev);
    assert_eq!(
        (c["command"].as_str(), c["hidden"].as_bool()),
        (Some("hide_edges"), Some(false))
    );
    assert_eq!(r.run(ev), 1);
    assert!(!r.body().is_hidden(front));
}

#[test]
fn eraser_a_stroke_over_three_edges_is_one_command_and_one_undo_step() {
    let mut r = Rig::new();
    let want: HashSet<EdgeId> = [(1000.0, 0.0), (4000.0, 500.0), (3000.0, 2000.0)]
        .iter()
        .map(|(x, y)| top_edge(&r.s, r.form, *x, *y))
        .collect();
    // The middle points cross the top face: faces add nothing.
    let ev = r.stroke(
        &[
            (1000.0, 0.0),
            (2000.0, 1000.0),
            (4000.0, 500.0),
            (3000.0, 1000.0),
            (3000.0, 2000.0),
        ],
        true,
        false,
    );
    let c = command(&ev);
    let got: HashSet<EdgeId> = serde_json::from_value(c["edges"].clone()).expect("edges");
    assert_eq!(got, want);
    assert_eq!(r.run(ev), 1, "one undo step per stroke");
    assert!(want.iter().all(|e| r.body().is_soft(*e)));
    assert!(!r.tool.is_active());
}

#[test]
fn eraser_a_plain_stroke_deletes_every_element_crossed_in_one_step() {
    let mut r = Rig::new();
    let args =
        serde_json::json!({"origin": [6000, 0, 0], "width": 1000, "depth": 1000, "height": 1500});
    let o =
        r.s.execute(
            AnyCommand::from_tool("create_box", &args).expect("args"),
            &ExecContext::user(),
        )
        .expect("box");
    let other: ElementId = serde_json::from_value(o.output["element"].clone()).expect("id");
    let ev = r.stroke(
        &[(1000.0, 1000.0), (3000.0, 1000.0), (6500.0, 500.0)],
        false,
        false,
    );
    let c = command(&ev);
    let got: Vec<ElementId> = serde_json::from_value(c["elements"].clone()).expect("ids");
    assert_eq!(got, vec![r.form, other]);
    assert_eq!(r.run(ev), 1);
    assert_eq!(r.s.doc().elements().count(), 0);
}

#[test]
fn eraser_esc_while_held_drops_the_stroke() {
    let mut r = Rig::new();
    r.tool.set_held(true);
    r.click(1000.0, 0.0, true, false);
    assert!(r.tool.is_active());
    assert!(r.tool.cancel_held());
    assert!(!r.tool.is_active());
    r.tool.set_held(false);
    // The release then picks only what is under it, as a new click.
    let ev = r.click(1000.0, 1000.0, true, false);
    assert!(matches!(ev, ToolEvent::None), "a face is not an edge");
}

#[test]
fn eraser_hide_strokes_do_not_mix_hidden_and_visible_edges() {
    let mut r = Rig::new();
    let front = top_edge(&r.s, r.form, 1000.0, 0.0);
    let back = top_edge(&r.s, r.form, 1000.0, 2000.0);
    let ev = r.click(1000.0, 0.0, false, true);
    r.run(ev);
    r.editing = Some(r.form);
    // Begins on the hidden edge: shows it, skips the visible back edge.
    let ev = r.stroke(
        &[(1000.0, 0.0), (1000.0, 1000.0), (1000.0, 2000.0)],
        false,
        true,
    );
    let c = command(&ev);
    assert_eq!(c["hidden"], false);
    assert_eq!(c["edges"], serde_json::json!([front.0]));
    r.run(ev);
    assert!(!r.body().is_hidden(front) && !r.body().is_hidden(back));
}

#[test]
fn eraser_edge_modifiers_touch_forms_only_and_one_form_per_stroke() {
    let mut r = Rig::new();
    let wall = serde_json::json!({"start": [0, 5000, 0], "end": [4000, 5000, 0], "height": 1500});
    r.s.execute(
        AnyCommand::from_tool("create_wall", &wall).expect("args"),
        &ExecContext::user(),
    )
    .expect("wall");
    // A wall is not a Form: Ctrl on its edge picks nothing.
    let ev = r.click(1000.0, 5000.0 - 100.0, true, false);
    assert!(matches!(ev, ToolEvent::None));
    let args =
        serde_json::json!({"origin": [6000, 0, 0], "width": 1000, "depth": 1000, "height": 1500});
    r.s.execute(
        AnyCommand::from_tool("create_box", &args).expect("args"),
        &ExecContext::user(),
    )
    .expect("box");
    let ev = r.stroke(&[(1000.0, 0.0), (6500.0, 0.0)], true, false);
    let c = command(&ev);
    assert_eq!(
        serde_json::from_value::<ElementId>(c["element"].clone()).ok(),
        Some(r.form)
    );
    assert_eq!(c["edges"].as_array().map(Vec::len), Some(1));
}

#[test]
fn eraser_snap_rule_agrees_with_the_drawn_pick_rule() {
    let mut r = Rig::new();
    let front = top_edge(&r.s, r.form, 1000.0, 0.0);
    let back = top_edge(&r.s, r.form, 1000.0, 2000.0);
    for ev in [
        r.click(1000.0, 0.0, false, true),
        r.click(1000.0, 2000.0, true, false),
    ] {
        r.run(ev);
    }
    let body = r.body();
    for editing in [false, true] {
        let pickable = ferro_scene::pick_edges(&body, editing);
        let edited = editing.then_some(r.form);
        let sc = SnapScene::from_document_editing(r.s.doc(), &[], edited);
        for (id, a, b) in body.edges() {
            let snaps = sc
                .edges
                .iter()
                .any(|s| s.element == r.form && ((s.a == a && s.b == b) || (s.a == b && s.b == a)));
            assert_eq!(
                snaps,
                pickable.contains(&id),
                "edge {id:?}, editing {editing}"
            );
        }
        assert!(pickable.contains(&back), "a soft edge is a target");
        assert_eq!(pickable.contains(&front), editing);
    }
}

#[test]
#[ignore = "starts Ferro Link and sets FERRO_HOME; run with --ignored --test-threads=1"]
fn edge_actions_ui_clean_up_make_faces_unhide_on_the_edited_form() {
    use crate::ui::type_edit::EditState;
    use ferro_core::ops::edge_commands::HideEdges;
    use ferro_core::ops::form_commands::EraseFaces;
    let home = std::env::temp_dir().join(format!("ferro-edge-actions-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&home);
    std::env::set_var("FERRO_HOME", &home);
    let ctx = eframe::egui::Context::default();
    let mut app = crate::app::FerroApp::with_context(&ctx, None);
    app.new_document();
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 4000, "depth": 2000, "height": 1500});
    assert!(app.run(AnyCommand::from_tool("create_box", &args).expect("args")));
    let id = *app
        .interaction
        .selection()
        .iter()
        .next()
        .expect("the box is selected");
    let body = |app: &crate::app::FerroApp| {
        app.doc()
            .get(id)
            .and_then(|x| x.geometry())
            .cloned()
            .expect("body")
    };
    let top = |app: &crate::app::FerroApp| {
        let b = body(app);
        let f = b
            .face_ids()
            .find(|f| b.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9));
        f.expect("top face")
    };
    let depth = |app: &crate::app::FerroApp| app.session.undo_depth();
    // Not editing: each action says what it needs and changes nothing.
    let d = depth(&app);
    assert!(!app.clean_up() && !app.make_faces() && !app.unhide_edges());
    assert!(app
        .status
        .as_ref()
        .is_some_and(|s| s.error && s.text.contains("Form being edited")));
    assert_eq!(depth(&app), d);
    app.interaction.set_editing(Some(EditState::Form(id)));

    // Clean up: a line across the top splits it; Clean up merges it back.
    let split = serde_json::json!({"element": id, "face": top(&app),
        "points": [[2000, 0, 1500], [2000, 2000, 1500]], "closed": false});
    assert!(app.run(AnyCommand::from_tool("imprint_face", &split).expect("args")));
    assert_eq!(body(&app).face_ids().count(), 7);
    let d = depth(&app);
    assert!(app.clean_up());
    assert_eq!(body(&app).face_ids().count(), 6);
    assert_eq!(depth(&app), d + 1, "one undo step");
    // Nothing left to merge: no undo step (ADR 0030 amendment 4 §6).
    app.clean_up();
    assert_eq!(depth(&app), d + 1);

    // Make Faces: the top's loop of open edges gets its face back.
    let erase = EraseFaces {
        element: id,
        faces: vec![top(&app)],
    };
    assert!(app.run(erase.into()));
    assert_eq!(body(&app).face_ids().count(), 5);
    let d = depth(&app);
    assert!(app.make_faces());
    assert_eq!(body(&app).face_ids().count(), 6);
    assert_eq!(depth(&app), d + 1);
    // Only the picked edges: the same loop, picked.
    let erase = EraseFaces {
        element: id,
        faces: vec![top(&app)],
    };
    assert!(app.run(erase.into()));
    let b = body(&app);
    *app.interaction.sub_selection_mut() = b
        .edges()
        .filter(|(_, a, c)| (a.z - 1500.0).abs() < 1e-6 && (c.z - 1500.0).abs() < 1e-6)
        .map(|(e, _, _)| SubPick::Edge(e))
        .collect();
    assert_eq!(app.interaction.sub_selection().len(), 4);
    assert!(app.make_faces());
    assert_eq!(body(&app).face_ids().count(), 6);
    app.interaction.sub_selection_mut().clear();

    // Unhide edges: every hidden edge of the edited Form, in one step.
    let edges: Vec<EdgeId> = body(&app).edges().map(|(e, _, _)| e).take(2).collect();
    let hide = HideEdges {
        element: id,
        edges: edges.clone(),
        hidden: true,
    };
    assert!(app.run(hide.into()));
    let d = depth(&app);
    assert!(app.unhide_edges());
    assert!(edges.iter().all(|e| !body(&app).is_hidden(*e)));
    assert_eq!(depth(&app), d + 1);
    assert!(!app.unhide_edges(), "none left");
    assert_eq!(depth(&app), d + 1);
    let _ = std::fs::remove_dir_all(&home);
}

//! Test harness (ADR 0038 §8): a `Session` with levels and an
//! `Interaction`, driven as the app drives them. It plays the host: it
//! runs each undo step, merges or undoes an edit's steps when editing
//! ends, and reports undo and redo back as `Undone` / `Redone`.

use crate::interaction::{
    Button, Change, Input, InputKey, Interaction, Modifiers, Output, Pointer,
};
use ferro_core::math::UnitVec3;
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::{AnyCommand, Point3, Session};
use ferro_snap::{ray_triangle, Ray, SnapKind, SnapResult, SnapScene};
use serde_json::Value;

/// Height the harness casts its downward picking rays from (mm).
const EYE: f64 = 50_000.0;

/// A session and an interaction on it, with Level 1 at 0 mm.
pub struct Harness {
    /// The host's session: the document and its undo history.
    pub session: Session,
    /// The interaction under test.
    pub interaction: Interaction,
    /// Level 1, at elevation 0.
    pub level: ElementId,
}

impl Harness {
    /// An empty project with Level 1.
    pub fn new() -> Harness {
        let session = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let mut h = Harness {
            session,
            interaction: Interaction::new(),
            level: ElementId(0),
        };
        let out = h.run(
            "create_level",
            serde_json::json!({"name": "Level 1", "elevation": 0}),
        );
        h.level = id(&out);
        h
    }

    /// Run a command as setup (a panel or an agent would), and let the
    /// interaction notice the step.
    pub fn run(&mut self, tool: &str, args: Value) -> Value {
        let cmd = AnyCommand::from_tool(tool, &args).expect("setup args");
        let out = self
            .session
            .execute(cmd, &ExecContext::user())
            .expect("setup runs")
            .output;
        self.interaction.observe(&self.session);
        out
    }

    /// A box Form from `origin` with `size` (mm).
    pub fn box_at(&mut self, origin: [f64; 3], size: [f64; 3]) -> ElementId {
        id(&self.run(
            "create_box",
            serde_json::json!({"origin": origin, "width": size[0], "depth": size[1], "height": size[2]}),
        ))
    }

    /// Send one input, then do what the host does with its output.
    pub fn send(&mut self, input: Input) -> Output {
        let out = self.interaction.input(self.session.doc(), input);
        for c in &out.changes {
            if let Change::EditingLeft(end) = c {
                if end.keep && end.steps > 0 {
                    self.session.assimilate(end.steps, "Edit");
                } else if !end.keep {
                    for _ in 0..end.steps {
                        self.undo();
                    }
                }
            }
        }
        if let Some(step) = &out.undo_step {
            self.run_step(&step.commands, &step.label);
        }
        self.interaction.observe(&self.session);
        out
    }

    fn run_step(&mut self, commands: &[AnyCommand], label: &str) {
        let ctx = ExecContext::user();
        if let [one] = commands {
            self.session
                .execute(one.clone(), &ctx)
                .expect("the undo step runs");
            return;
        }
        self.session.begin_group(label, ctx.clone());
        for c in commands {
            self.session
                .execute(c.clone(), &ctx)
                .expect("the undo step runs");
        }
        self.session.end_group();
    }

    /// Move the pointer over `p`: the nearest face hit by a ray straight
    /// down through it, else the ground.
    pub fn hover(&mut self, p: Point3, modifiers: Modifiers) -> Output {
        let snap = Some(hit_below(self.session.doc(), p));
        self.pointer(p, snap, modifiers)
    }

    /// Move the pointer over corner `p` of `element` (an endpoint snap).
    pub fn hover_corner(&mut self, element: ElementId, p: Point3) -> Output {
        let snap = SnapResult {
            point: p,
            kind: SnapKind::Endpoint,
            element: Some(element),
            face: None,
            normal: None,
            edge_dir: None,
        };
        self.pointer(p, Some(snap), Modifiers::default())
    }

    fn pointer(&mut self, p: Point3, snap: Option<SnapResult>, modifiers: Modifiers) -> Output {
        self.send(Input::Pointer(Pointer {
            ray: down_through(p),
            snap,
            modifiers,
        }))
    }

    /// Hover over `p` and click with `modifiers`.
    pub fn click_at(&mut self, p: Point3, modifiers: Modifiers) -> Output {
        self.hover(p, modifiers);
        self.send(Input::Click {
            button: Button::Primary,
            modifiers,
        })
    }

    /// Hover over `p` and double-click.
    pub fn double_click_at(&mut self, p: Point3) -> Output {
        self.hover(p, Modifiers::default());
        self.send(Input::DoubleClick {
            button: Button::Primary,
            modifiers: Modifiers::default(),
        })
    }

    /// Press `key` with no modifiers.
    pub fn key(&mut self, key: InputKey) -> Output {
        self.send(Input::Key {
            key,
            modifiers: Modifiers::default(),
        })
    }

    /// Undo one step on the session, as Ctrl+Z does, and tell the
    /// interaction. `None` when there was nothing to undo.
    pub fn undo(&mut self) -> Option<Output> {
        let step = self.session.undo_name()?.to_string();
        self.session.undo()?;
        let depth = self.session.undo_depth();
        Some(self.send(Input::Undone { step, depth }))
    }

    /// Redo one step on the session and tell the interaction.
    pub fn redo(&mut self) -> Option<Output> {
        let step = self.session.redo_name()?.to_string();
        self.session.redo()?;
        let depth = self.session.undo_depth();
        Some(self.send(Input::Redone { step, depth }))
    }

    /// The selection, sorted.
    pub fn selected(&self) -> Vec<ElementId> {
        let mut v: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
        v.sort();
        v
    }
}

impl Default for Harness {
    fn default() -> Self {
        Harness::new()
    }
}

/// The element id a create command returned.
pub fn id(out: &Value) -> ElementId {
    serde_json::from_value(out["element"].clone()).expect("element id")
}

fn down_through(p: Point3) -> Ray {
    Ray {
        origin: Point3::new(p.x, p.y, p.z + EYE),
        dir: -UnitVec3::Z,
    }
}

/// What a plan view's snap gives over `p`: the nearest face below the eye,
/// else the ground at `p`.
fn hit_below(doc: &Document, p: Point3) -> SnapResult {
    let ray = down_through(p);
    let scene = SnapScene::from_document(doc, &[]);
    let hit = scene
        .triangles
        .iter()
        .filter_map(|t| ray_triangle(&ray, &t.tri).map(|d| (d, t)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match hit {
        Some((d, t)) => SnapResult {
            point: ray.at(d),
            kind: SnapKind::OnFace,
            element: Some(t.element),
            face: Some(t.face),
            normal: Some(t.normal),
            edge_dir: None,
        },
        None => SnapResult {
            point: p,
            kind: SnapKind::Ground,
            element: None,
            face: None,
            normal: None,
            edge_dir: None,
        },
    }
}

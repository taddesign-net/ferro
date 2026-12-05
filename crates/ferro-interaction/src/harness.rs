//! Test harness (ADR 0038 §8): a `Session` with levels and an
//! `Interaction`, driven as the app drives them. It plays the host: it
//! runs each undo step, merges or undoes an edit's steps when editing
//! ends, and reports undo and redo back as `Undone` / `Redone`.

use crate::interaction::{
    Button, Change, Input, InputKey, Interaction, Modifiers, Output, Pointer,
};
use crate::projection::Projection;
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::{ExecContext, Failure, SequentialIds};
use ferro_core::{AnyCommand, Point3, Session, Vec3};
use serde_json::Value;

/// The harness view's viewport `[x, y, width, height]` (points).
pub const RECT: [f32; 4] = [0.0, 0.0, 1200.0, 800.0];
/// The harness plan view's scale (mm per point).
pub const MM_PER_POINT: f64 = 2.0;

/// A session and an interaction on it, with Level 1 at 0 mm.
pub struct Harness {
    /// The host's session: the document and its undo history.
    pub session: Session,
    /// The interaction under test.
    pub interaction: Interaction,
    /// Level 1, at elevation 0.
    pub level: ElementId,
    /// Why the last undo step failed and was rolled back, as the host
    /// reports it; `None` when it ran.
    pub failure: Option<Vec<Failure>>,
}

impl Harness {
    /// An empty project with Level 1.
    pub fn new() -> Harness {
        let session = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let mut h = Harness {
            session,
            interaction: Interaction::new(),
            level: ElementId(0),
            failure: None,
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
            self.failure = self.run_step(&step.commands, &step.label).err();
        }
        self.interaction.observe(&self.session);
        out
    }

    /// Run one undo step, all or none, as the host's `run_all` does.
    fn run_step(&mut self, commands: &[AnyCommand], label: &str) -> Result<(), Vec<Failure>> {
        let ctx = ExecContext::user();
        if let [one] = commands {
            return self.session.execute(one.clone(), &ctx).map(|_| ());
        }
        self.session.begin_group(label, ctx.clone());
        for c in commands {
            if let Err(f) = self.session.execute(c.clone(), &ctx) {
                self.session.cancel_group();
                return Err(f);
            }
        }
        self.session.end_group();
        Ok(())
    }

    /// Move the pointer over `p` in a plan view centred on it: it snaps
    /// as the app's does there.
    pub fn hover(&mut self, p: Point3, modifiers: Modifiers) -> Output {
        let view = Projection::plan(p, MM_PER_POINT, RECT).expect("a plan view");
        self.hover_in(view, p, modifiers)
    }

    /// Move the pointer over `p` seen from `eye` (a perspective view).
    pub fn hover_from(&mut self, eye: Point3, p: Point3, modifiers: Modifiers) -> Output {
        let view = Projection::looking(eye, p, Vec3::Z, 0.8, false, RECT).expect("a view");
        self.hover_in(view, p, modifiers)
    }

    /// Move the pointer over `p` in `view`.
    pub fn hover_in(&mut self, view: Projection, p: Point3, modifiers: Modifiers) -> Output {
        let mut pointer = Pointer::at(p, view).expect("in front of the eye");
        pointer.modifiers = modifiers;
        self.send(Input::Pointer(pointer))
    }

    /// Hover over `p` in a plan view at `mm_per_point` and click: a fine
    /// scale keeps edges a pixel's width from snapping.
    pub fn click_at_scale(&mut self, p: Point3, mm_per_point: f64) -> Output {
        let view = Projection::plan(p, mm_per_point, RECT).expect("a plan view");
        self.hover_in(view, p, Modifiers::default());
        self.send(Input::Click {
            button: Button::Primary,
            modifiers: Modifiers::default(),
        })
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

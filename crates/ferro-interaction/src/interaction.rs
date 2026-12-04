//! `Interaction`: the headless state between user input and commands
//! (ADR 0038 §1, §4).

use crate::editing::{self, EditState};
use crate::pointer::{Hover, Locks, SnapInputs, Snapper};
pub use crate::pointer::{Modifiers, Pointer};
use crate::selection::SelectionSteps;
use crate::tools::family_edit::FamilyEditWarning;
use crate::tools::sub::{self, SubOp};
use crate::tools::{
    is_drawing_tool, SelectOp, SubPick, ToolCtx, ToolEvent, ToolKind, ToolOptions, ToolState,
};
use ferro_core::model::{Category, Document, ElementBody, ElementId, GeometrySource};
use ferro_core::ops::geometry_source::SetGeometrySource;
use ferro_core::ops::Failure;
use ferro_core::{AnyCommand, Point3, Session, UnitVec3};
use ferro_snap::{Axis, Ray, SnapResult};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Code of the question asked before a parametric family is edited freely.
pub const ASK_EDIT_FAMILY_FREELY: &str = "ferro.interaction.edit_family_freely";
/// The answer that goes ahead.
pub const ANSWER_CONTINUE: &str = "continue";
/// The answer that changes nothing.
pub const ANSWER_CANCEL: &str = "cancel";

/// Height of the eye typed text looks down from before any pointer (mm).
const TYPED_EYE_MM: f64 = 1.0e6;

/// A pointer button.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    /// The left button: picks.
    #[default]
    Primary,
    /// The right button: context menus.
    Secondary,
    /// The middle button: orbit and pan.
    Middle,
}

/// A key with a meaning for the interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKey {
    /// Next drawing method, or next candidate under the cursor.
    Tab,
    /// Cancel one level: the held pick, the command, the sub-selection,
    /// editing, then the selection (ADR 0030 amendment 1 §2).
    Esc,
    /// Apply the typed value, or finish editing.
    Enter,
    /// Drop the last pick.
    Backspace,
    /// Delete the selection.
    Delete,
    /// Lock drawing to the red axis (press again to release).
    ArrowRight,
    /// Lock drawing to the green axis (press again to release).
    ArrowLeft,
    /// Lock drawing to the blue axis (press again to release).
    ArrowUp,
    /// Lock parallel to the reference edge, then perpendicular, then off.
    ArrowDown,
}

/// How [`Input::Select`] changes the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionOp {
    /// The ids become the selection (none: it empties).
    Set,
    /// Each id is added, or removed when already selected.
    Toggle,
    /// The selection empties; the ids are ignored.
    Clear,
}

/// Where an [`Input::Select`] comes from: it decides whether editing
/// filters its ids.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectFrom {
    /// By id: the Project Browser, search, schedules, the System Browser,
    /// MCP. Kept while editing, as a list pick is not a pick in the view.
    #[default]
    ById,
    /// Picked in the viewport (box select): while editing, only what is
    /// edited is picked.
    Viewport,
}

/// A panel the host shows after an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// The Properties panel (Element editing: its grips and Properties
    /// edit it).
    Properties,
    /// The Type panel (Type editing).
    Type,
}

/// Where editing started: the undo and redo depths then. Undo and redo
/// stay inside the edit (Revit Edit Group).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditBase {
    /// Undo steps that existed when editing started.
    pub undo: usize,
    /// Redo steps from before the edit; the edit's first command clears
    /// them (0).
    pub redo: usize,
}

/// Enter or leave editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditInput {
    /// Edit this element as a double-click does (Form, Type or Element
    /// editing).
    Enter(ElementId),
    /// Leave, keeping the edit's steps as one undo step (FE, Enter).
    Finish,
    /// Leave, undoing the edit's steps (Esc, the banner's Cancel).
    Cancel,
}

/// One abstract user event (ADR 0038 §3). Its serde tags are stable
/// strings (ADR 0038 §7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    /// Start `tool`, on the drawing method or variant with stable key
    /// `method` if given (`wall.chain`).
    StartTool {
        tool: ToolKind,
        #[serde(default)]
        method: Option<String>,
    },
    /// The pointer moved.
    Pointer(Pointer),
    /// A click at the last pointer position.
    Click {
        #[serde(default)]
        button: Button,
        #[serde(default)]
        modifiers: Modifiers,
    },
    /// A double-click at the last pointer position.
    DoubleClick {
        #[serde(default)]
        button: Button,
        #[serde(default)]
        modifiers: Modifiers,
    },
    /// A key press.
    Key {
        key: InputKey,
        #[serde(default)]
        modifiers: Modifiers,
    },
    /// Typed value-box text (`"3000"`, `"1000<30"`, `"5000,3000"`), applied
    /// as Enter applies it; units are converted at the host's edge (mm).
    Text { text: String },
    /// The Options Bar values, given whole; in process only until the MCP
    /// step names their wire form.
    #[serde(skip)]
    SetOptions(Box<ToolOptions>),
    /// Select by id: the Project Browser, schedules, MCP, and box select,
    /// whose hits the host computes.
    Select {
        ids: Vec<ElementId>,
        op: SelectionOp,
        #[serde(default)]
        from: SelectFrom,
    },
    /// Enter or leave editing.
    Edit(EditInput),
    /// The user's answer to the last [`Output::ask`], one of its choices.
    Answer { choice: String },
    /// The host undid the step named `step`; the undo depth is now `depth`.
    Undone { step: String, depth: usize },
    /// The host redid the step named `step`; the undo depth is now `depth`.
    Redone { step: String, depth: usize },
}

/// The commands that finish one step, run by the host as one undo step
/// named `label` (ADR 0038 §4).
#[derive(Debug, Clone, PartialEq)]
pub struct UndoStep {
    /// The commands, in order.
    pub commands: Vec<AnyCommand>,
    /// The undo step's name (a command name when one command runs).
    pub label: String,
}

/// How editing ended: what the host does with the edit's undo steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditEnd {
    /// What was edited.
    pub edit: EditState,
    /// Undo steps made since editing started.
    pub steps: usize,
    /// `true` (Finish): merge the steps into one undo step named for the
    /// edit; `false` (Cancel): undo them.
    pub keep: bool,
}

/// One part of the interaction state that an input changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// The running tool started, ended or was reset.
    Tool,
    /// The selection.
    Selection,
    /// The sub-selection (faces, edges, vertices of the edited element).
    SubSelection,
    /// Editing started or switched to this.
    EditingEntered(EditState),
    /// Editing ended.
    EditingLeft(EditEnd),
}

/// A step that needs the user's confirmation before it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Stable code of the question.
    pub code: String,
    /// The answers [`Input::Answer`] accepts.
    pub choices: Vec<String>,
}

/// What one input produced (ADR 0038 §4). The host applies an
/// [`Change::EditingLeft`] before it runs `undo_step`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Output {
    /// The commands the host runs as one undo step.
    pub undo_step: Option<UndoStep>,
    /// The command the host evaluates on a copy for the ghost (D-72).
    pub preview: Option<AnyCommand>,
    /// What changed in the interaction state.
    pub changes: Vec<Change>,
    /// A message for the status bar.
    pub message: Option<String>,
    /// Why the input was not valid now, with a stable code.
    pub refusal: Option<Failure>,
    /// A question the host shows; it sends the answer as [`Input::Answer`].
    pub ask: Option<Question>,
    /// A panel the host shows.
    pub panel: Option<Panel>,
    /// A text note whose text the host edits in place (ADR 0016 §9).
    pub text_edit: Option<ElementId>,
}

impl Output {
    fn refused(code: &str, message: impl Into<String>) -> Output {
        Output {
            refusal: Some(Failure::error(code, message, Vec::new())),
            ..Output::default()
        }
    }

    fn bad_input(message: impl Into<String>) -> Output {
        Output::refused("ferro.interaction.bad_input", message)
    }

    fn say(&mut self, text: impl Into<String>) {
        self.message = Some(text.into());
    }
}

/// The headless app state: the running tool, the selection and
/// sub-selection with their history, and the editing state.
pub struct Interaction {
    tool: ToolState,
    pointer: Option<Pointer>,
    hover: Option<Hover>,
    snapper: Snapper,
    snap_inputs: SnapInputs,
    selection: HashSet<ElementId>,
    sub_selection: Vec<SubPick>,
    editing: Option<EditState>,
    converted_direct: Option<ElementId>,
    /// Undo and redo depths when editing started: undo and redo stop there.
    edit_base: EditBase,
    /// Redo depth at the last observe.
    redo_seen: usize,
    steps: SelectionSteps,
    asked: Option<FamilyEditWarning>,
    /// Undo depth when the running tool handed out its undo step, until
    /// `observe` sees whether the host ran it.
    tool_step: Option<usize>,
}

impl Default for Interaction {
    fn default() -> Self {
        Interaction {
            tool: ToolState::new(ToolKind::Select),
            pointer: None,
            hover: None,
            snapper: Snapper::default(),
            snap_inputs: SnapInputs::default(),
            selection: HashSet::new(),
            sub_selection: Vec::new(),
            editing: None,
            converted_direct: None,
            edit_base: EditBase::default(),
            redo_seen: 0,
            steps: SelectionSteps::default(),
            asked: None,
            tool_step: None,
        }
    }
}

impl Interaction {
    /// Idle, with the Select tool.
    pub fn new() -> Self {
        Self::default()
    }

    /// The running tool.
    pub fn tool(&self) -> &ToolState {
        &self.tool
    }

    /// The snap under the pointer after the locks, as the last
    /// [`Input::Pointer`] left it.
    pub fn hover(&self) -> Option<&Hover> {
        self.hover.as_ref()
    }

    /// The direction locks that hold.
    pub fn locks(&self) -> Locks {
        self.snapper.locks
    }

    /// Interim host bridge (step 3): the direction locks, for the host's
    /// click and Esc paths not sent as inputs yet; removed by steps 4 and 8+.
    pub fn locks_mut(&mut self) -> &mut Locks {
        &mut self.snapper.locks
    }

    /// The host's level, axis frame and hidden elements for snapping.
    /// Interim until those move into `Interaction` (ADR 0038 §5).
    pub fn set_snap_inputs(&mut self, inputs: SnapInputs) {
        self.snap_inputs = inputs;
    }

    /// The snap of a press at `pointer` (a drag's first pick): no anchor,
    /// the editing filter applied. Interim until drags are inputs.
    pub fn press_snap(&mut self, doc: &Document, pointer: &Pointer) -> Option<SnapResult> {
        self.snapper
            .press(doc, pointer, &self.tool, self.editing, &self.snap_inputs)
    }

    /// The selected elements.
    pub fn selection(&self) -> &HashSet<ElementId> {
        &self.selection
    }

    /// The picked faces, edges and vertices of the edited element.
    pub fn sub_selection(&self) -> &[SubPick] {
        &self.sub_selection
    }

    /// What is being edited, if anything.
    pub fn editing(&self) -> Option<EditState> {
        self.editing
    }

    /// The edited element that *Edit freely* converted to Direct in this
    /// edit (the banner says so).
    pub fn converted_direct(&self) -> Option<ElementId> {
        self.converted_direct
    }

    /// Undo steps made since editing started (0 when not editing).
    pub fn edit_steps(&self) -> usize {
        if self.editing.is_none() {
            return 0;
        }
        self.steps.depth().saturating_sub(self.edit_base.undo)
    }

    /// Where the current edit started; `None` when not editing.
    pub fn edit_base(&self) -> Option<EditBase> {
        self.editing.map(|_| self.edit_base)
    }

    /// The warning waiting for an [`Input::Answer`].
    pub fn asked(&self) -> Option<&FamilyEditWarning> {
        self.asked.as_ref()
    }

    /// Interim host bridge (ADR 0038 §9 step 2): the running tool, for the
    /// host's tool paths not driven through [`Interaction::input`] yet;
    /// removed as steps 3, 4 and 8+ move those paths here.
    pub fn tool_mut(&mut self) -> &mut ToolState {
        &mut self.tool
    }

    /// Interim host bridge (step 2): the running tool with the selection
    /// and sub-selection its `ToolCtx` reads, borrowed together for the
    /// host's tool dispatch; removed by steps 3, 4 and 8+.
    pub fn tool_parts_mut(&mut self) -> (&mut ToolState, &HashSet<ElementId>, &[SubPick]) {
        (&mut self.tool, &self.selection, &self.sub_selection)
    }

    /// Interim host bridge (step 2): the selection, for host paths not
    /// sending [`Input::Select`] yet; removed by steps 3, 4 and 8+.
    pub fn selection_mut(&mut self) -> &mut HashSet<ElementId> {
        &mut self.selection
    }

    /// Interim host bridge (step 2): the sub-selection, for host paths not
    /// driven through [`Interaction::input`] yet; removed by steps 3, 4 and 8+.
    pub fn sub_selection_mut(&mut self) -> &mut Vec<SubPick> {
        &mut self.sub_selection
    }

    /// Interim host bridge (step 2): set the editing state from the host's
    /// own enter / leave paths; removed by steps 4 and 8+. Starting an
    /// edit from none counts its undo steps from here.
    pub fn set_editing(&mut self, editing: Option<EditState>) {
        if self.editing.is_none() && editing.is_some() {
            self.begin_edit();
        }
        self.editing = editing;
    }

    /// Interim host bridge (step 2): note that *Edit freely* converted the
    /// edited element to Direct (`None` clears it); removed by step 8+.
    pub fn set_converted_direct(&mut self, element: Option<ElementId>) {
        self.converted_direct = element;
    }

    /// Notice the undo steps the host ran since the last call, from any
    /// source (tools, panels, agents), so undo restores the selection
    /// around them; also ends editing whose element is gone.
    pub fn observe(&mut self, session: &Session) -> Vec<Change> {
        if session.in_group() {
            return Vec::new();
        }
        let before = self.steps.depth();
        self.steps.observe(&session.undo_names(), &self.selection);
        if self.editing.is_some() && self.steps.depth() > before {
            // The edit's first command clears the redo steps from before it.
            self.edit_base.redo = 0;
        }
        self.redo_seen = session.redo_depth();
        let mut out = Output::default();
        if let Some(handed) = self.tool_step.take() {
            if session.undo_depth() > handed {
                self.tool_step_ran(session.undo_depth(), &mut out);
            }
        }
        self.validate(session.doc(), &mut out);
        out.changes
    }

    /// Apply one input against `doc`. Never mutates `doc`.
    pub fn input(&mut self, doc: &Document, input: Input) -> Output {
        let mut out = Output::default();
        self.validate(doc, &mut out);
        if self.asked.is_some() {
            return self.modal(doc, input, out);
        }
        let rest = match input {
            Input::StartTool { tool, method } => self.start_tool(tool, method),
            Input::Pointer(p) => self.pointer_moved(doc, p),
            Input::Click { button, modifiers } => self.click(doc, button, modifiers),
            Input::DoubleClick { button, modifiers } => self.double_click(doc, button, modifiers),
            Input::Key { key, modifiers } => self.key(doc, key, modifiers),
            Input::Text { text } => self.text(doc, &text),
            Input::SetOptions(o) => self.set_options(*o),
            Input::Select { ids, op, from } => self.select(doc, ids, op, from),
            Input::Edit(e) => self.edit(doc, e),
            Input::Answer { choice } => Output::bad_input(format!(
                "nothing was asked, so the answer {choice:?} has no meaning"
            )),
            Input::Undone { step, depth } => self.history_moved(doc, &step, depth, true),
            Input::Redone { step, depth } => self.history_moved(doc, &step, depth, false),
        };
        merge(&mut out, rest);
        out.preview = self.preview(doc);
        out
    }

    /// Snap at the new pointer position and let the tool track it.
    fn pointer_moved(&mut self, doc: &Document, p: Pointer) -> Output {
        self.pointer = Some(p);
        self.hover = self
            .snapper
            .hover(doc, &p, &mut self.tool, self.editing, &self.snap_inputs);
        let Some(h) = self.hover else {
            return Output::bad_input("the pointer's projection gives no picking ray");
        };
        let ctx = tool_ctx(
            doc,
            p.modifiers.ctrl,
            &h,
            &self.snap_inputs,
            &self.selection,
            self.editing,
            &self.sub_selection,
        );
        self.tool.track(&ctx);
        Output::default()
    }

    /// The ghost of the running tool at the pointer.
    fn preview(&self, doc: &Document) -> Option<AnyCommand> {
        let (p, h) = (self.pointer?, self.hover?);
        let ctx = tool_ctx(
            doc,
            p.modifiers.ctrl,
            &h,
            &self.snap_inputs,
            &self.selection,
            self.editing,
            &self.sub_selection,
        );
        self.tool.preview(&ctx)
    }

    fn start_tool(&mut self, tool: ToolKind, method: Option<String>) -> Output {
        let mut t = ToolState::new(tool);
        if let Some(key) = method {
            if !t.set_method_key(&key) {
                return Output::refused(
                    "ferro.interaction.unknown_method",
                    format!("{tool:?} has no drawing method {key:?}"),
                );
            }
        }
        t.opts = self.tool.opts.clone();
        self.tool = t;
        Output {
            changes: vec![Change::Tool],
            ..Output::default()
        }
    }

    /// The Options Bar values for the running tool and the next ones.
    fn set_options(&mut self, opts: ToolOptions) -> Output {
        self.tool.opts = opts;
        Output {
            changes: vec![Change::Tool],
            ..Output::default()
        }
    }

    /// Typed text, as Enter applies the value box: at the last pointer, or
    /// looking down at the origin before any pointer (typed points).
    fn text(&mut self, doc: &Document, text: &str) -> Output {
        let h = self.hover.unwrap_or(Hover {
            ray: Ray {
                origin: Point3::new(0.0, 0.0, TYPED_EYE_MM),
                dir: -UnitVec3::Z,
            },
            snap: None,
            under: None,
            near_first_px: None,
            connector: None,
        });
        let copy = self.pointer.is_some_and(|p| p.modifiers.ctrl);
        let typed = {
            let ctx = tool_ctx(
                doc,
                copy,
                &h,
                &self.snap_inputs,
                &self.selection,
                self.editing,
                &self.sub_selection,
            );
            self.tool.typed(text, &ctx)
        };
        let mut out = Output::default();
        match typed {
            Ok(event) => self.apply_event(doc, event, &mut out),
            Err(e) => {
                out.refusal = Some(Failure::error("ferro.interaction.bad_input", e, Vec::new()))
            }
        }
        out
    }

    /// The running tool's undo step ran, leaving the undo stack `depth`
    /// deep: the tool ends unless it repeats (Chain, Multiple; Revit).
    fn tool_step_ran(&mut self, depth: usize, out: &mut Output) {
        self.tool.committed(depth);
        if self.tool.kind.repeats(&self.tool.opts) {
            return;
        }
        let opts = self.tool.opts.clone();
        self.tool = ToolState::new(ToolKind::Select);
        self.tool.opts = opts;
        out.changes.push(Change::Tool);
    }

    /// While a question waits, only its answer (or Esc / Enter, as the
    /// dialog's Cancel / Continue) acts.
    fn modal(&mut self, doc: &Document, input: Input, mut out: Output) -> Output {
        let choice = match input {
            Input::Answer { choice } => choice,
            Input::Key {
                key: InputKey::Esc, ..
            } => ANSWER_CANCEL.to_string(),
            Input::Key {
                key: InputKey::Enter,
                ..
            } => ANSWER_CONTINUE.to_string(),
            Input::Pointer(p) => {
                merge(&mut out, self.pointer_moved(doc, p));
                return out;
            }
            _ => {
                merge(
                    &mut out,
                    Output::bad_input("answer the question first (continue or cancel)"),
                );
                return out;
            }
        };
        let rest = match choice.as_str() {
            ANSWER_CANCEL => {
                self.asked = None;
                Output::default()
            }
            ANSWER_CONTINUE => self.edit_family_freely(doc),
            other => Output::bad_input(format!(
                "{other:?} is not an answer here ({ANSWER_CONTINUE} or {ANSWER_CANCEL})"
            )),
        };
        merge(&mut out, rest);
        out
    }

    fn click(&mut self, doc: &Document, button: Button, m: Modifiers) -> Output {
        if button != Button::Primary || m.alt {
            return Output::default();
        }
        let (Some(p), Some(h)) = (self.pointer, self.hover) else {
            return Output::bad_input("a click needs a pointer position first");
        };
        // A click releases the arrow and ↓ locks.
        self.snapper.locks.axis = None;
        self.snapper.locks.edge = None;
        let mut out = Output::default();
        let sub_edit = editing::sub_editing(doc, self.editing);
        if let (ToolKind::Select, Some(e)) = (self.tool.kind, sub_edit) {
            // Click picks, Ctrl adds, Shift toggles, Ctrl+Shift removes
            // (ADR 0030 amendment 1 §3); a plain click off it clears.
            match self.sub_under(doc, e, h.snap) {
                Some(pick) => {
                    let picks = sub::expand(doc, e, &[pick]);
                    sub::apply(
                        &mut self.sub_selection,
                        SubOp::from_mods(m.ctrl, m.shift),
                        &picks,
                    );
                    out.changes.push(Change::SubSelection);
                }
                None if m.ctrl || m.shift => {}
                None => {
                    self.sub_selection.clear();
                    out.changes.push(Change::SubSelection);
                }
            }
            return out;
        }
        let event = {
            let ctx = tool_ctx(
                doc,
                p.modifiers.ctrl,
                &h,
                &self.snap_inputs,
                &self.selection,
                self.editing,
                &self.sub_selection,
            );
            self.tool.track(&ctx);
            self.tool.click(&ctx, m.shift)
        };
        self.apply_event(doc, event, &mut out);
        out
    }

    /// The first candidate under the snap, or the one Tab cycled to.
    fn sub_under(&self, doc: &Document, e: ElementId, snap: Option<SnapResult>) -> Option<SubPick> {
        let c = sub::candidates(doc, e, &snap?);
        let (base, i) = self.tool.sub_tab;
        if c.first().copied() != base {
            return c.first().copied();
        }
        c.get(i % c.len().max(1)).copied()
    }

    fn apply_event(&mut self, doc: &Document, event: ToolEvent, out: &mut Output) {
        match event {
            ToolEvent::None => {}
            ToolEvent::Select(op) => {
                let (ids, op) = match op {
                    SelectOp::Set(v) if v.is_empty() => (v, SelectionOp::Clear),
                    SelectOp::Set(v) => (v, SelectionOp::Set),
                    SelectOp::Toggle(e) => (vec![e], SelectionOp::Toggle),
                    SelectOp::Clear => (Vec::new(), SelectionOp::Clear),
                };
                // A click on a ghosted element while editing picks nothing.
                let editable = ids.iter().any(|e| editing::editable(doc, self.editing, *e));
                if op == SelectionOp::Clear || editable {
                    merge(out, self.select(doc, ids, op, SelectFrom::Viewport));
                }
            }
            ToolEvent::Message(m) => out.say(m),
            ToolEvent::Commit(c) => {
                self.tool_step = Some(self.steps.depth());
                out.undo_step = Some(UndoStep {
                    label: c.name().to_string(),
                    commands: vec![c],
                })
            }
            ToolEvent::CommitAll(cmds) => {
                self.tool_step = Some(self.steps.depth());
                let label = cmds.first().map(|c| c.name()).unwrap_or_default();
                out.undo_step = Some(UndoStep {
                    label: label.to_string(),
                    commands: cmds,
                })
            }
            ToolEvent::Section(_)
            | ToolEvent::SetMaterial(_)
            | ToolEvent::Axes(_)
            | ToolEvent::Amend(_) => {
                out.refusal = Some(Failure::error(
                    "ferro.interaction.bad_input",
                    "this tool step is not driven headless yet",
                    Vec::new(),
                ));
            }
        }
    }

    fn select(
        &mut self,
        doc: &Document,
        ids: Vec<ElementId>,
        op: SelectionOp,
        from: SelectFrom,
    ) -> Output {
        // While editing only the edited element (or the type's instances)
        // can be picked in the view; a list picks by id.
        let ids = ids.into_iter().filter(|e| {
            doc.contains(*e)
                && (from == SelectFrom::ById || editing::editable(doc, self.editing, *e))
        });
        match op {
            SelectionOp::Set => self.selection = ids.collect(),
            SelectionOp::Toggle => {
                for id in ids {
                    if !self.selection.remove(&id) {
                        self.selection.insert(id);
                    }
                }
            }
            SelectionOp::Clear => self.selection.clear(),
        }
        Output {
            changes: vec![Change::Selection],
            ..Output::default()
        }
    }

    fn double_click(&mut self, doc: &Document, button: Button, m: Modifiers) -> Output {
        if button != Button::Primary {
            return Output::default();
        }
        let (Some(p), Some(h)) = (self.pointer, self.hover) else {
            return Output::bad_input("a double-click needs a pointer position first");
        };
        if self.tool.kind != ToolKind::Select {
            let mut out = Output::default();
            let event = {
                let ctx = tool_ctx(
                    doc,
                    p.modifiers.ctrl,
                    &h,
                    &self.snap_inputs,
                    &self.selection,
                    self.editing,
                    &self.sub_selection,
                );
                self.tool.double_click(&ctx)
            };
            self.apply_event(doc, event, &mut out);
            return out;
        }
        // The element under the cursor, before the editing filter: a
        // double-click on a ghosted element says why it does not open.
        let Some(e) = h.under else {
            return Output::default();
        };
        // In editing, a double-click on a face picks it with its edges.
        if editing::sub_editing(doc, self.editing) == Some(e) {
            let picks = match h.snap.and_then(|s| s.face) {
                Some(f) => sub::face_with_edges(doc, e, f),
                None => Vec::new(),
            };
            let mut out = Output::default();
            if !picks.is_empty() {
                let picks = sub::expand(doc, e, &picks);
                sub::apply(
                    &mut self.sub_selection,
                    SubOp::from_mods(m.ctrl, m.shift),
                    &picks,
                );
                out.changes.push(Change::SubSelection);
            }
            return out;
        }
        self.enter(doc, e)
    }

    /// Double-click or *Edit* on `element`: Form, Type or Element editing,
    /// after asking first for a parametric family instance.
    fn enter(&mut self, doc: &Document, element: ElementId) -> Output {
        // A ghosted element cannot be double-clicked into (Revit Edit
        // Group): editing it would carry this edit's steps into the next.
        if self.editing.is_some() && !editing::editable(doc, self.editing, element) {
            let mut out = Output::default();
            out.say("Finish (FE) or cancel (Esc) this edit before editing another element");
            return out;
        }
        if let Some(w) = FamilyEditWarning::of(doc, element) {
            let mut out = self.end_command();
            out.say(w.count_text());
            out.ask = Some(Question {
                code: ASK_EDIT_FAMILY_FREELY.to_string(),
                choices: vec![ANSWER_CONTINUE.to_string(), ANSWER_CANCEL.to_string()],
            });
            self.asked = Some(w);
            return out;
        }
        // A text note edits its text in place (ADR 0016 §9), not its type.
        if self.editing.is_none() && is_text_note(doc, element) {
            self.selection = std::iter::once(element).collect();
            let mut out = Output {
                changes: vec![Change::Selection],
                text_edit: Some(element),
                ..Output::default()
            };
            out.say("Editing text: Enter adds a line, Ctrl+Enter or a click outside commits, Esc cancels");
            return out;
        }
        let Some(target) = editing::edit_target(doc, element) else {
            return Output::default();
        };
        let mut out = self.end_command();
        self.begin_edit();
        let was = self.editing;
        self.editing = Some(target);
        self.sub_selection.clear();
        match target {
            EditState::Form(_) => {
                self.selection.clear();
                out.say("Editing the Form: click faces, edges or corners; Move stretches them; FE or Enter finishes, Esc cancels");
            }
            EditState::Type { type_id, .. } => {
                out.panel = Some(Panel::Type);
                if doc.get(element).is_some_and(|e| e.type_id == Some(type_id)) {
                    self.selection = std::iter::once(element).collect();
                }
                if !matches!(was, Some(EditState::Type { .. })) {
                    let name = doc.get(type_id).map(|e| e.label()).unwrap_or_default();
                    out.say(format!(
                        "Editing type {name}: FE, Enter or Finish keeps the changes, Esc cancels"
                    ));
                }
            }
            EditState::Element(e) => {
                self.selection = std::iter::once(e).collect();
                // Its grips and Properties edit it: show Properties, not a
                // Type panel left open by an earlier type edit.
                out.panel = Some(Panel::Properties);
                let name = edit_label(doc, e, self.converted_direct);
                let opening = doc
                    .get(e)
                    .is_some_and(|x| matches!(x.body, ElementBody::Opening(_)));
                out.say(if opening {
                    format!("Editing {name}: grips and Properties act on it (doors and windows have no types yet); FE or Enter finishes, Esc cancels")
                } else {
                    format!("Editing {name}: grips and Properties act on it; FE or Enter finishes, Esc cancels")
                });
            }
        }
        out.changes.extend([
            Change::EditingEntered(target),
            Change::Selection,
            Change::SubSelection,
        ]);
        out
    }

    /// *Continue* on the family warning: make the family Direct (the undo
    /// step), then edit the instance; cancelling the edit undoes the
    /// conversion too.
    fn edit_family_freely(&mut self, doc: &Document) -> Output {
        let Some(w) = self.asked.take() else {
            return Output::default();
        };
        if !doc.contains(w.instance) {
            return Output::default();
        }
        let mut out = Output::default();
        let editing_it = self.editing == Some(EditState::Element(w.instance));
        let mut base = self.steps.depth();
        if !editing_it && self.editing.is_some() {
            let left = self.leave(true);
            // The host merges the finished edit's steps into one first.
            for c in &left.changes {
                if let Change::EditingLeft(end) = c {
                    base = (base + 1).saturating_sub(end.steps.max(1));
                }
            }
            merge(&mut out, left);
        }
        if self.editing.is_none() {
            self.edit_base = EditBase {
                undo: base,
                redo: self.redo_seen,
            };
        }
        let cmd: AnyCommand = SetGeometrySource {
            element: w.instance,
            source: GeometrySource::Direct,
        }
        .into();
        out.undo_step = Some(UndoStep {
            label: cmd.name().to_string(),
            commands: vec![cmd],
        });
        if !editing_it {
            let target = EditState::Element(w.instance);
            self.editing = Some(target);
            self.sub_selection.clear();
            self.selection = std::iter::once(w.instance).collect();
            out.panel = Some(Panel::Properties);
            out.changes.extend([
                Change::EditingEntered(target),
                Change::Selection,
                Change::SubSelection,
            ]);
        }
        out.say(format!(
            "{} is Direct: push / pull, move, offset and erase its faces and edges; every instance changes; FE finishes, Esc cancels",
            w.family_name
        ));
        out
    }

    fn begin_edit(&mut self) {
        if self.editing.is_none() {
            self.edit_base = EditBase {
                undo: self.steps.depth(),
                redo: self.redo_seen,
            };
        }
    }

    /// Leave editing: Finish (`keep`) or Cancel.
    fn leave(&mut self, keep: bool) -> Output {
        let Some(edit) = self.editing else {
            return Output::default();
        };
        let steps = self.edit_steps();
        if steps > 0 && !keep {
            // Unfinished input first, so undo goes straight to the steps.
            self.tool.cancel();
        }
        self.editing = None;
        self.converted_direct = None;
        self.sub_selection.clear();
        Output {
            changes: vec![
                Change::EditingLeft(EditEnd { edit, steps, keep }),
                Change::SubSelection,
            ],
            ..Output::default()
        }
    }

    fn edit(&mut self, doc: &Document, e: EditInput) -> Output {
        match e {
            EditInput::Enter(element) if doc.contains(element) => self.enter(doc, element),
            EditInput::Enter(element) => Output::bad_input(format!("{element} does not exist")),
            EditInput::Finish | EditInput::Cancel if self.editing.is_none() => {
                Output::bad_input("nothing is being edited")
            }
            EditInput::Finish => self.leave(true),
            EditInput::Cancel => self.leave(false),
        }
    }

    /// End the running command (Esc, Modify): back to Select, dropping a
    /// drawing tool's own selection outside editing; Select itself drops
    /// its unfinished picks.
    fn end_command(&mut self) -> Output {
        let mut out = Output {
            changes: vec![Change::Tool],
            ..Output::default()
        };
        if self.tool.kind == ToolKind::Select {
            self.tool.cancel();
            return out;
        }
        if is_drawing_tool(self.tool.kind) && self.editing.is_none() {
            self.selection.clear();
            out.changes.push(Change::Selection);
        }
        let opts = self.tool.opts.clone();
        self.tool = ToolState::new(ToolKind::Select);
        self.tool.opts = opts;
        out
    }

    fn key(&mut self, doc: &Document, key: InputKey, m: Modifiers) -> Output {
        let drawing = self.tool.kind != ToolKind::Select;
        match key {
            InputKey::Esc => self.escape(doc),
            InputKey::Tab if drawing && self.tool.kind.has_methods() => {
                let mut out = Output::default();
                if self.tool.cycle_method(m.shift).is_some() {
                    out.changes.push(Change::Tool);
                }
                out
            }
            InputKey::Backspace if drawing => {
                self.tool.backspace();
                Output {
                    changes: vec![Change::Tool],
                    ..Output::default()
                }
            }
            InputKey::Enter if self.tool.kind == ToolKind::Select && !self.tool.is_active() => {
                if self.editing.is_some() {
                    let mut out = self.leave(true);
                    out.say("Finished editing");
                    out
                } else {
                    Output::default()
                }
            }
            InputKey::Enter => self.text(doc, ""),
            InputKey::ArrowRight | InputKey::ArrowLeft | InputKey::ArrowUp => {
                let axis = match key {
                    InputKey::ArrowRight => Axis::X,
                    InputKey::ArrowLeft => Axis::Y,
                    _ => Axis::Z,
                };
                self.snapper.toggle_axis(axis);
                self.relock(doc)
            }
            InputKey::ArrowDown => {
                self.snapper.cycle_edge();
                self.relock(doc)
            }
            other => Output::bad_input(format!("{other:?} has no meaning here yet")),
        }
    }

    /// Esc cancels one level: a held pick or a pending confirmation, then
    /// the command, then the sub-selection, then editing (undoing its
    /// steps), then the selection. Grip drags and dialogs are the host's
    /// and take Esc before it is sent.
    fn escape(&mut self, doc: &Document) -> Output {
        self.snapper.locks.axis = None;
        if self.tool.cancel_held() || self.tool.cancel_pending() {
            return Output {
                changes: vec![Change::Tool],
                ..Output::default()
            };
        }
        if self.tool.kind != ToolKind::Select || self.tool.is_active() {
            return self.end_command();
        }
        if self.editing.is_some() {
            if self.sub_selection.is_empty() || editing::sub_editing(doc, self.editing).is_none() {
                let steps = self.edit_steps();
                let mut out = self.leave(false);
                if steps > 0 {
                    out.say(format!(
                        "Editing cancelled: {steps} change{} undone",
                        if steps == 1 { "" } else { "s" }
                    ));
                }
                return out;
            }
            self.sub_selection.clear();
            return Output {
                changes: vec![Change::SubSelection],
                ..Output::default()
            };
        }
        self.select(doc, Vec::new(), SelectionOp::Clear, SelectFrom::Viewport)
    }

    /// Snap again at the pointer after a lock changed.
    fn relock(&mut self, doc: &Document) -> Output {
        match self.pointer {
            Some(p) => self.pointer_moved(doc, p),
            None => Output::default(),
        }
    }

    /// After the host's undo or redo: the running tool is cancelled and
    /// the selection from around that step comes back, minus what no
    /// longer exists.
    fn history_moved(&mut self, doc: &Document, step: &str, depth: usize, undo: bool) -> Output {
        self.tool.cancel();
        self.tool_step = None;
        let restore = if undo {
            self.steps.before(depth, step)
        } else {
            self.steps.after(depth, step)
        };
        let mut out = Output {
            changes: vec![Change::Tool, Change::Selection],
            ..Output::default()
        };
        if let Some(sel) = restore {
            self.selection = sel.iter().copied().collect();
            self.sub_selection.clear();
            out.changes.push(Change::SubSelection);
        }
        self.selection.retain(|id| doc.contains(*id));
        self.steps.moved(depth, &self.selection);
        out
    }

    /// End editing whose type or element is gone (undo, a delete).
    fn validate(&mut self, doc: &Document, out: &mut Output) {
        if let Some(e) = self.editing {
            if !editing::still_there(doc, e) {
                self.editing = None;
                self.converted_direct = None;
                self.sub_selection.clear();
                out.changes.push(Change::EditingLeft(EditEnd {
                    edit: e,
                    steps: 0,
                    keep: true,
                }));
            }
        }
    }
}

/// How the banner, messages and an edit's undo step name `element`:
/// "Form Box" / "Form #12" for a Form (not one converted to Direct while
/// edited), else its name or its category and id ("Walls #6").
pub fn edit_label(
    doc: &Document,
    element: ElementId,
    converted_direct: Option<ElementId>,
) -> String {
    let Some(e) = doc.get(element) else {
        return String::new();
    };
    let form = e.as_form().is_some() && converted_direct != Some(element);
    match &e.name {
        Some(n) if form => format!("Form {n}"),
        None if form => format!("Form {}", e.id),
        Some(n) => n.clone(),
        None => format!("{} {}", category_label(e.category), e.id),
    }
}

/// A category as Title Case words ("Walls", "Flex Ducts"); a curve
/// category is named by its curves. Never the stable key (`walls`).
pub fn category_label(c: Category) -> String {
    let name = c.to_string();
    let name = match name.strip_suffix("_curves") {
        Some(base) => format!("{base}s"),
        None => name,
    };
    name.split('_')
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(f) => f.to_uppercase().chain(cs).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_text_note(doc: &Document, element: ElementId) -> bool {
    doc.get(element)
        .is_some_and(|e| matches!(e.body, ElementBody::TextNote(_)))
}

/// The tool's view of the pointer and the interaction state.
fn tool_ctx<'a>(
    doc: &'a Document,
    copy: bool,
    h: &Hover,
    inputs: &SnapInputs,
    selection: &'a HashSet<ElementId>,
    editing: Option<EditState>,
    sub: &'a [SubPick],
) -> ToolCtx<'a> {
    ToolCtx {
        doc,
        snap: h.snap,
        ray: h.ray,
        selection,
        level: inputs.level,
        copy,
        near_first_px: h.near_first_px,
        material: None,
        editing: match editing {
            Some(EditState::Form(e)) => Some(e),
            _ => None,
        },
        sub,
        connector: h.connector,
        frame: inputs.frame,
    }
}

/// Fold `rest` into `out`: changes append, the rest replaces when set.
fn merge(out: &mut Output, rest: Output) {
    out.changes.extend(rest.changes);
    if rest.undo_step.is_some() {
        out.undo_step = rest.undo_step;
    }
    if rest.message.is_some() {
        out.message = rest.message;
    }
    if rest.refusal.is_some() {
        out.refusal = rest.refusal;
    }
    if rest.ask.is_some() {
        out.ask = rest.ask;
    }
    if rest.panel.is_some() {
        out.panel = rest.panel;
    }
    if rest.text_edit.is_some() {
        out.text_edit = rest.text_edit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(i: &mut Interaction, tool: ToolKind, method: Option<&str>) -> Output {
        i.input(
            &Document::new("T"),
            Input::StartTool {
                tool,
                method: method.map(str::to_string),
            },
        )
    }

    #[test]
    fn start_tool_runs_the_tool_on_the_named_method() {
        let mut i = Interaction::new();
        assert_eq!(i.tool().kind, ToolKind::Select);
        let key = ToolKind::Wall.methods()[1].key;
        let out = start(&mut i, ToolKind::Wall, Some(key));
        assert!(out.refusal.is_none());
        assert_eq!(i.tool().kind, ToolKind::Wall);
        assert_eq!(i.tool().method().map(|m| m.key), Some(key));
        let out = start(&mut i, ToolKind::Line, None);
        assert!(out.refusal.is_none());
        assert_eq!(i.tool().kind, ToolKind::Line);
    }

    #[test]
    fn an_unknown_method_is_refused_and_keeps_the_running_tool() {
        let mut i = Interaction::new();
        start(&mut i, ToolKind::Line, None);
        let out = start(&mut i, ToolKind::Wall, Some("wall.nope"));
        let f = out.refusal.expect("refused");
        assert_eq!(f.code, "ferro.interaction.unknown_method");
        assert_eq!(i.tool().kind, ToolKind::Line);
        let out = start(&mut i, ToolKind::Wall, Some(""));
        assert!(out.refusal.is_some(), "an empty key is no method");
    }
}

//! Undo and redo in the app (ADR 0010, 2026-11-25 amendment "Undo and
//! redo", Revit behaviour).
//!
//! Rules:
//! * Undo is Ctrl+Z, redo Ctrl+Shift+Z or Ctrl+Y; on macOS Cmd takes the
//!   place of Ctrl, and Ctrl works too (people coming from Revit on
//!   Windows). While a text box has the keyboard the keys belong to the
//!   text box: they never undo the model.
//! * One user action is one undo step, named for people: the status bar,
//!   the Undo / Redo tooltips and the Quick Access undo and redo lists show
//!   "Move", not `move_elements` ([`step_label`]).
//! * Undo first takes back what is not committed yet: a handle or section
//!   grip drag is cancelled, a chain tool drops its last point, any other
//!   unfinished input is dropped. Only then does it undo a step.
//! * While editing (Form, Type or element editing) undo stops at the edit's
//!   start; *Finish* merges the edit's steps into one ("Edit Form …"),
//!   *Cancel* undoes them.
//! * Camera moves are never undo steps (Revit): only *Save camera* writes
//!   the camera into the view.
//! * Undo brings back the selection from before the step, redo the one
//!   after it (Revit keeps what was being worked on selected), minus
//!   elements that no longer exist ([`SelectionSteps`]).

use super::{design_options, python, FerroApp};
use crate::tools::ToolKind;
use crate::ui::registry;
use eframe::egui::{self, Event, Key};
use ferro_core::ops::view_commands::ViewTypeName;
use ferro_core::ElementId;
use std::collections::HashSet;

/// What an undo / redo key press asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKey {
    Undo,
    Redo,
}

/// The undo / redo shortcut among `events`, if one was pressed: Z with the
/// command key (Ctrl, or Cmd on macOS; Ctrl also on macOS) undoes, with
/// Shift it redoes, and Y with the command key redoes. Alt combinations
/// are not shortcuts. Key repeats count (holding the keys keeps undoing).
pub fn history_key(events: &[Event]) -> Option<HistoryKey> {
    events.iter().find_map(|e| match e {
        Event::Key {
            key,
            pressed: true,
            modifiers: m,
            ..
        } if (m.command || m.ctrl || m.mac_cmd) && !m.alt => match (key, m.shift) {
            (Key::Z, false) => Some(HistoryKey::Undo),
            (Key::Z, true) | (Key::Y, false) => Some(HistoryKey::Redo),
            _ => None,
        },
        _ => None,
    })
}

/// Take the undo / redo shortcut of this frame out of the input, unless a
/// text box has the keyboard (then the text box undoes its own typing).
pub fn take_history_key(ctx: &egui::Context) -> Option<HistoryKey> {
    if ctx.text_edit_focused() {
        return None;
    }
    ctx.input_mut(|i| {
        let k = history_key(&i.events)?;
        i.events
            .retain(|e| history_key(std::slice::from_ref(e)).is_none());
        Some(k)
    })
}

/// The name of an undo step as people read it: the label of the Ribbon
/// function that runs that command when exactly one does ("Move" for
/// `move_elements`), else the command name in words ("Set view"). Names
/// that are already words ("AI proposal (Wall)", "Edit Form") are kept.
pub fn step_label(name: &str) -> String {
    let is_code = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !is_code {
        return name.to_string();
    }
    // Without its arguments the view type is unknown (agents' steps).
    if name == "create_view" {
        return "New view".to_string();
    }
    let hits: Vec<&str> = registry::ENTRIES
        .iter()
        .filter(|e| {
            // A widget (Wall joins) shows a setting; it does not name a step.
            e.mcp.contains(&name)
                && !matches!(e.run, registry::Run::Pending(_) | registry::Run::Widget(_))
        })
        .map(|e| e.search_label())
        .collect();
    let verb = name.split('_').next().unwrap_or(name);
    let chosen = match hits.as_slice() {
        [one] => Some(*one),
        // Several functions run it (Copy and Paste both run
        // `copy_elements`): the one named for the command's verb.
        many => many.iter().copied().find(|l| l.eq_ignore_ascii_case(verb)),
    };
    if let Some(label) = chosen {
        return label.to_string();
    }
    let words = name
        .split('_')
        .map(|w| if w == "mep" { "MEP" } else { w })
        .collect::<Vec<_>>()
        .join(" ");
    let mut c = words.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => words,
    }
}

/// The step name of a new view of type `kind`: "New 3D view", "New Plan",
/// "New Section".
pub fn create_view_label(kind: ViewTypeName) -> &'static str {
    match kind {
        ViewTypeName::View3D => "New 3D view",
        ViewTypeName::PlanView => "New Plan",
        ViewTypeName::SectionView => "New Section",
    }
}

/// The step name `cmd`'s arguments give when its name alone would mislead
/// (`create_view` names the view type); `None` otherwise.
pub fn command_step_label(cmd: &ferro_core::AnyCommand) -> Option<&'static str> {
    match cmd {
        ferro_core::AnyCommand::CreateView(c) => Some(create_view_label(c.view_type)),
        _ => None,
    }
}

/// The step name for command `name` run by drawing tool `tool` on drawing
/// method `method`, when the command alone does not say what was drawn: the
/// label of the Ribbon function that starts the tool on that method
/// ("Structural Column" for `column.structural` and its variants), else the
/// tool's label when its Ribbon function runs that command (Door and Window
/// both run `create_opening`), or a sketch tool drawing on a face
/// (`imprint_face` from Rectangle reads "Rectangle"). `None` for every other
/// case, which [`step_label`] names.
pub fn tool_step_label(name: &str, tool: ToolKind, method: Option<&str>) -> Option<&'static str> {
    if tool == ToolKind::Select {
        return None;
    }
    if let Some(label) = method.and_then(|m| method_entry_label(name, tool, m)) {
        return Some(label);
    }
    let label = tool.label();
    let sketch = matches!(
        tool,
        ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Arc
            | ToolKind::Polygon
            | ToolKind::Freehand
    );
    if name == "imprint_face" && sketch {
        return Some(label);
    }
    // Guides: the step is named for the tool that placed them.
    let guide = matches!(tool, ToolKind::Tape | ToolKind::Protractor);
    if guide && matches!(name, "create_reference_line" | "create_reference_point") {
        return Some(label);
    }
    let runs_it = registry::ENTRIES.iter().any(|e| {
        e.label == label && e.mcp.contains(&name) && !matches!(e.run, registry::Run::Pending(_))
    });
    let several = registry::ENTRIES
        .iter()
        .filter(|e| e.mcp.contains(&name) && !matches!(e.run, registry::Run::Pending(_)))
        .count()
        > 1;
    (runs_it && several).then_some(label)
}

/// Label of the Ribbon function that starts `tool` on `method`, when that
/// function or the tool's own one runs `name`. A function owns its method
/// key and the keys that extend it (`column.structural` and
/// `column.structural_at_grids`).
fn method_entry_label(name: &str, tool: ToolKind, method: &str) -> Option<&'static str> {
    let tool_runs = registry::ENTRIES.iter().any(|e| {
        e.label == tool.label()
            && e.mcp.contains(&name)
            && !matches!(e.run, registry::Run::Pending(_))
    });
    registry::ENTRIES.iter().find_map(|e| {
        let (k, key) = crate::tools::entry_method(e.id)?;
        let owns = method == key
            || method
                .strip_prefix(key)
                .is_some_and(|rest| rest.starts_with('_'));
        let runs = tool_runs || e.mcp.contains(&name);
        (k == tool && owns && runs).then_some(e.label)
    })
}

/// Undo and redo depths when editing started: undo stops there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditBase {
    /// Undo steps that existed when editing started.
    pub undo: usize,
    /// Redo steps that existed then (they belong to the time before the
    /// edit; the first command of the edit clears them).
    pub redo: usize,
}

/// The selection around one undo step, kept by the app beside the session.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectionStep {
    /// The step's name in the session, to notice a stack changed elsewhere.
    name: String,
    before: Vec<ElementId>,
    after: Vec<ElementId>,
}

/// The selection before and after each undo step, by undo depth, so undo
/// and redo restore it. Steps are noticed by watching the undo depth once
/// per frame, which covers every path that runs a command.
#[derive(Debug, Clone, Default)]
pub struct SelectionSteps {
    /// Entry `i` belongs to the step that made the undo depth `i + 1`.
    steps: Vec<Option<SelectionStep>>,
    seen_depth: usize,
    seen: Vec<ElementId>,
}

fn sorted(sel: &HashSet<ElementId>) -> Vec<ElementId> {
    let mut v: Vec<ElementId> = sel.iter().copied().collect();
    v.sort();
    v
}

impl SelectionSteps {
    /// Record the steps added since the last call (`names` most recent
    /// first, as [`Session::undo_names`]), with the selection then and now.
    ///
    /// [`Session::undo_names`]: ferro_core::Session::undo_names
    pub fn observe(&mut self, names: &[&str], sel: &HashSet<ElementId>) {
        let depth = names.len();
        let now = sorted(sel);
        if depth > self.seen_depth {
            self.steps.truncate(self.seen_depth);
            for d in self.seen_depth..depth {
                self.steps.push(Some(SelectionStep {
                    name: names[depth - 1 - d].to_string(),
                    before: self.seen.clone(),
                    after: now.clone(),
                }));
            }
        } else if depth < self.seen_depth {
            self.steps.truncate(depth);
        }
        self.seen_depth = depth;
        self.seen = now;
    }

    /// Accept the undo depth and selection after an undo or redo without
    /// recording a step (the entries stay for redo).
    pub fn moved(&mut self, depth: usize, sel: &HashSet<ElementId>) {
        self.seen_depth = depth;
        self.seen = sorted(sel);
    }

    /// The selection to show after undoing back to `depth`: the one before
    /// the step that made `depth + 1`, when that step is `name`.
    pub fn before(&self, depth: usize, name: &str) -> Option<&[ElementId]> {
        match self.steps.get(depth) {
            Some(Some(s)) if s.name == name => Some(&s.before),
            _ => None,
        }
    }

    /// The selection to show after redoing up to `depth` (≥ 1): the one
    /// after the step that made it, when that step is `name`.
    pub fn after(&self, depth: usize, name: &str) -> Option<&[ElementId]> {
        match self.steps.get(depth.checked_sub(1)?) {
            Some(Some(s)) if s.name == name => Some(&s.after),
            _ => None,
        }
    }
}

impl FerroApp {
    /// Notice undo steps added since the last frame (see [`SelectionSteps`]).
    pub(crate) fn observe_selection_steps(&mut self) {
        let names = self.session.undo_names();
        if self.session.in_group() {
            return;
        }
        self.sel_steps.observe(&names, &self.selection);
    }

    /// Undo one step (Ctrl+Z, Quick Access Undo, the `undo` tool).
    pub(crate) fn undo(&mut self) {
        self.undo_steps(1);
    }

    /// Redo one step (Ctrl+Shift+Z, Ctrl+Y, Quick Access Redo).
    pub(crate) fn redo(&mut self) {
        self.redo_steps(1);
    }

    /// Start counting the steps of an edit (Form, Type or element editing)
    /// unless one is already being counted.
    pub(crate) fn begin_edit_history(&mut self) {
        if self.editing.is_none() {
            self.edit_base = EditBase {
                undo: self.session.undo_depth(),
                redo: self.session.redo_depth(),
            };
        }
    }

    /// Undo steps made since editing started (0 when not editing).
    pub(crate) fn edit_steps(&self) -> usize {
        if self.editing.is_none() {
            return 0;
        }
        self.session
            .undo_depth()
            .saturating_sub(self.edit_base.undo)
    }

    /// Steps undo can take back now, most recent first (the Quick Access
    /// undo list); while editing only the edit's own steps.
    pub(crate) fn undo_list(&self) -> Vec<String> {
        let names = self.session.undo_names();
        let n = if self.editing.is_some() {
            self.edit_steps()
        } else {
            names.len()
        };
        names.into_iter().take(n).map(step_label).collect()
    }

    /// Steps redo can bring back now, next first (the Quick Access redo
    /// list); while editing not the ones from before the edit.
    pub(crate) fn redo_list(&self) -> Vec<String> {
        let names = self.session.redo_names();
        let n = if self.editing.is_some() {
            names.len().saturating_sub(self.edit_base.redo)
        } else {
            names.len()
        };
        names.into_iter().take(n).map(step_label).collect()
    }

    /// Undo is possible now (Quick Access state).
    pub(crate) fn can_undo_now(&self) -> bool {
        !self.undo_list().is_empty() || self.uncommitted_input()
    }

    /// Redo is possible now (Quick Access state).
    pub(crate) fn can_redo_now(&self) -> bool {
        !self.redo_list().is_empty()
    }

    /// A drag or a tool's unfinished input that undo takes back first.
    fn uncommitted_input(&self) -> bool {
        self.handles.dragging()
            || self.section_grip.drag.is_some()
            || self.section_grip.box_drag.is_some()
            || self.tool.is_active()
    }

    /// Take back what is not committed yet (see the module rules); `true`
    /// when there was something.
    fn undo_uncommitted(&mut self) -> bool {
        let dragging = self.handles.dragging()
            || self.section_grip.drag.is_some()
            || self.section_grip.box_drag.is_some();
        if dragging {
            crate::ui::handles::cancel(self);
            self.section_grip.drag = None;
            self.section_grip.box_drag = None;
            self.say("Undo: drag cancelled", false);
            return true;
        }
        if !self.tool.is_active() {
            return false;
        }
        if self.tool.kind.is_chain() || self.tool.kind.has_methods() {
            self.tool.backspace();
            self.say("Undo: last point removed", false);
        } else {
            self.tool.cancel();
            self.say("Undo: unfinished input dropped", false);
        }
        self.vcb.clear();
        true
    }

    /// Undo `n` steps (the Quick Access undo list undoes to a chosen
    /// step). Everything is redrawn and autosaved once.
    pub(crate) fn undo_steps(&mut self, n: usize) {
        if self.hold_for_script(python::UserAction::Undo) {
            return;
        }
        if self.proposal.is_some() {
            self.reject_proposal();
            return;
        }
        if self.undo_uncommitted() {
            return;
        }
        self.tool.cancel();
        let allowed = self.undo_list().len();
        if allowed == 0 {
            let msg = if self.editing.is_some() && self.session.can_undo() {
                "Nothing more to undo in this edit: Finish or Cancel it first"
            } else {
                "Nothing to undo"
            };
            self.say(msg, false);
            return;
        }
        self.observe_selection_steps();
        let mut names = Vec::new();
        let mut restore = None;
        for _ in 0..n.min(allowed) {
            let Some(raw) = self.session.undo_name().map(str::to_string) else {
                break;
            };
            if self.session.undo().is_none() {
                break;
            }
            let depth = self.session.undo_depth();
            restore = self.sel_steps.before(depth, &raw).map(<[_]>::to_vec);
            names.push(step_label(&raw));
        }
        self.after_history_move("Undo", &names, restore);
    }

    /// Redo `n` steps (the Quick Access redo list).
    pub(crate) fn redo_steps(&mut self, n: usize) {
        if self.hold_for_script(python::UserAction::Redo) {
            return;
        }
        if self.proposal.is_some() {
            return;
        }
        self.tool.cancel();
        let allowed = self.redo_list().len();
        if allowed == 0 {
            self.say("Nothing to redo", false);
            return;
        }
        self.observe_selection_steps();
        let mut names = Vec::new();
        let mut restore = None;
        for _ in 0..n.min(allowed) {
            let Some(raw) = self.session.redo_name().map(str::to_string) else {
                break;
            };
            if self.session.redo().is_none() {
                break;
            }
            let depth = self.session.undo_depth();
            restore = self.sel_steps.after(depth, &raw).map(<[_]>::to_vec);
            names.push(step_label(&raw));
        }
        self.after_history_move("Redo", &names, restore);
    }

    /// Redraw, forget a Move-copy that can no longer be amended, restore
    /// the step's selection (`restore`, else keep what still exists), say
    /// what moved and autosave.
    fn after_history_move(
        &mut self,
        verb: &str,
        names: &[String],
        restore: Option<Vec<ElementId>>,
    ) {
        self.refresh_view();
        self.last_copy = None;
        if let Some(sel) = restore {
            self.selection = sel.into_iter().collect();
            self.sub_sel.clear();
        }
        let doc = design_options::view_doc(&self.session, &self.options);
        self.selection.retain(|id| doc.contains(*id));
        self.sel_steps
            .moved(self.session.undo_depth(), &self.selection);
        match names {
            [] => return,
            [one] => self.say(format!("{verb} {one}"), false),
            _ => self.say(
                format!("{verb} {} steps: {}", names.len(), names.join(", ")),
                false,
            ),
        }
        self.autosave();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers;

    fn create_view_of(kind: ViewTypeName) -> ferro_core::AnyCommand {
        let mut c = ferro_core::ops::view_commands::CreateView::view_3d(
            "V",
            ferro_core::model::ViewCamera::default_3d(),
        );
        c.view_type = kind;
        c.into()
    }

    #[test]
    fn a_new_3d_view_step_says_3d_view() {
        let c = create_view_of(ViewTypeName::View3D);
        assert_eq!(command_step_label(&c), Some("New 3D view"));
    }

    #[test]
    fn a_new_plan_step_says_plan() {
        let c = create_view_of(ViewTypeName::PlanView);
        assert_eq!(command_step_label(&c), Some("New Plan"));
    }

    #[test]
    fn a_new_section_step_says_section() {
        let c = create_view_of(ViewTypeName::SectionView);
        assert_eq!(command_step_label(&c), Some("New Section"));
        let other: ferro_core::AnyCommand =
            ferro_core::ops::view_commands::SetView::new(ElementId(1)).into();
        assert_eq!(command_step_label(&other), None);
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// Cmd on macOS as egui-winit reports it.
    const MAC_CMD: Modifiers = Modifiers {
        alt: false,
        ctrl: false,
        shift: false,
        mac_cmd: true,
        command: true,
    };

    #[test]
    fn ctrl_z_undoes_and_ctrl_shift_z_or_ctrl_y_redoes() {
        let k = |key, m| history_key(&[press(key, m)]);
        assert_eq!(k(Key::Z, Modifiers::COMMAND), Some(HistoryKey::Undo));
        assert_eq!(k(Key::Z, Modifiers::CTRL), Some(HistoryKey::Undo));
        let cs = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(k(Key::Z, cs), Some(HistoryKey::Redo));
        assert_eq!(k(Key::Y, Modifiers::COMMAND), Some(HistoryKey::Redo));
    }

    #[test]
    fn mac_cmd_and_mac_ctrl_both_work() {
        let k = |key, m| history_key(&[press(key, m)]);
        assert_eq!(k(Key::Z, MAC_CMD), Some(HistoryKey::Undo));
        let mut redo = MAC_CMD;
        redo.shift = true;
        assert_eq!(k(Key::Z, redo), Some(HistoryKey::Redo));
        // On macOS egui reports Ctrl as ctrl only (command = Cmd).
        assert_eq!(k(Key::Z, Modifiers::CTRL), Some(HistoryKey::Undo));
        assert_eq!(
            k(Key::Z, Modifiers::CTRL | Modifiers::SHIFT),
            Some(HistoryKey::Redo)
        );
    }

    #[test]
    fn plain_z_alt_z_and_releases_are_not_shortcuts() {
        let k = |key, m| history_key(&[press(key, m)]);
        // Plain Z is Zoom extents / type-to-search, never undo.
        assert_eq!(k(Key::Z, Modifiers::NONE), None);
        assert_eq!(k(Key::Z, Modifiers::SHIFT), None);
        assert_eq!(k(Key::Z, Modifiers::COMMAND | Modifiers::ALT), None);
        assert_eq!(k(Key::Y, Modifiers::COMMAND | Modifiers::SHIFT), None);
        let release = Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        assert_eq!(history_key(&[release]), None);
    }

    #[test]
    fn shortcuts_are_written_with_cmd_on_macos() {
        assert_eq!(
            registry::platform_shortcut("Ctrl+Shift+Z", true),
            "Cmd+Shift+Z"
        );
        assert_eq!(registry::platform_shortcut("Ctrl+Z", false), "Ctrl+Z");
        assert_eq!(registry::platform_shortcut("", true), "");
    }

    fn sel(ids: &[u64]) -> HashSet<ElementId> {
        ids.iter().map(|i| ElementId(*i)).collect()
    }

    #[test]
    fn selection_steps_restore_before_on_undo_and_after_on_redo() {
        let mut s = SelectionSteps::default();
        s.observe(&[], &sel(&[1]));
        // Delete of 1: the selection empties in the same frame.
        s.observe(&["delete_elements"], &sel(&[]));
        assert_eq!(s.before(0, "delete_elements"), Some(&[ElementId(1)][..]));
        assert_eq!(s.after(1, "delete_elements"), Some(&[][..]));
        // A step from elsewhere with the same depth is not trusted.
        assert_eq!(s.before(0, "move_elements"), None);
        // Undo then redo keep the entries; a new step replaces them.
        s.moved(0, &sel(&[1]));
        s.moved(1, &sel(&[]));
        s.moved(0, &sel(&[1]));
        s.observe(&["move_elements"], &sel(&[1]));
        assert_eq!(s.before(0, "delete_elements"), None);
        assert_eq!(s.before(0, "move_elements"), Some(&[ElementId(1)][..]));
    }

    #[test]
    fn selection_steps_degenerate_depths() {
        let mut s = SelectionSteps::default();
        assert_eq!(s.after(0, "x"), None);
        assert_eq!(s.before(5, "x"), None);
        // Two steps in one frame share the frame's selections.
        s.observe(&["b", "a"], &sel(&[2]));
        assert_eq!(s.before(0, "a"), Some(&[][..]));
        assert_eq!(s.after(2, "b"), Some(&[ElementId(2)][..]));
        // Steps merged away (depth drops without undo) are forgotten.
        s.observe(&["merged"], &sel(&[2]));
        assert_eq!(s.after(2, "b"), None);
    }

    #[test]
    fn step_labels_read_like_the_ribbon() {
        assert_eq!(step_label("move_elements"), "Move");
        assert_eq!(step_label("rotate_elements"), "Rotate");
        assert_eq!(step_label("copy_elements"), "Copy");
        assert_eq!(step_label("mirror_elements"), "Mirror");
        assert_eq!(step_label("align_elements"), "Align");
        assert_eq!(step_label("delete_elements"), "Delete");
        assert_eq!(step_label("set_view"), "Set view");
        assert_eq!(step_label("create_view"), "New view");
        assert_eq!(step_label("AI proposal (Wall)"), "AI proposal (Wall)");
        assert_eq!(step_label("Edit Form Box"), "Edit Form Box");
        assert_eq!(step_label(""), "");
        // Wall joins (a widget) also lists set_wall; it does not name it.
        assert_eq!(step_label("set_wall"), "Set wall");
        assert_eq!(
            step_label("create_mep_system_type"),
            "Create MEP system type"
        );
    }

    #[test]
    fn tool_step_labels_name_what_the_tool_drew() {
        assert_eq!(
            tool_step_label("create_opening", ToolKind::Door, None),
            Some("Door")
        );
        assert_eq!(
            tool_step_label("create_opening", ToolKind::Window, None),
            Some("Window")
        );
        assert_eq!(
            tool_step_label("imprint_face", ToolKind::Rectangle, None),
            Some("Rectangle")
        );
        assert_eq!(
            tool_step_label("imprint_face", ToolKind::Line, None),
            Some("Line")
        );
        assert_eq!(
            tool_step_label("create_reference_line", ToolKind::Tape, None),
            Some("Tape Measure")
        );
        assert_eq!(
            tool_step_label("create_reference_point", ToolKind::Tape, None),
            Some("Tape Measure")
        );
        assert_eq!(
            tool_step_label("create_reference_line", ToolKind::Protractor, None),
            Some("Protractor")
        );
        // One function runs it: step_label already names it.
        assert_eq!(tool_step_label("create_walls", ToolKind::Wall, None), None);
        // Not the tool's own command (a system type from the Options Bar).
        assert_eq!(
            tool_step_label("create_mep_system_type", ToolKind::Duct, None),
            None
        );
        assert_eq!(
            tool_step_label("create_opening", ToolKind::Select, None),
            None
        );
    }

    #[test]
    fn a_tool_started_by_a_function_on_its_method_names_the_step_for_it() {
        let col = |m| tool_step_label("create_column", ToolKind::Column, m);
        assert_eq!(col(Some("column.structural")), Some("Structural Column"));
        assert_eq!(
            col(Some("column.structural_at_grids")),
            Some("Structural Column")
        );
        // The architectural Column's own methods keep the tool's label.
        let plain = ToolKind::Column.methods().first().map(|m| m.key);
        assert_eq!(col(plain), Some("Column"));
        assert_eq!(col(None), Some("Column"));
        // A key that only shares the prefix text is not the function's.
        assert_eq!(col(Some("column.structuralx")), Some("Column"));
        assert_eq!(
            tool_step_label(
                "create_roof",
                ToolKind::Roof,
                Some("roof.extrusion_profile")
            ),
            Some("Roof by Extrusion")
        );
        // Not the command of that function: no name from the method.
        assert_eq!(
            tool_step_label("create_level", ToolKind::Column, Some("column.structural")),
            None
        );
    }
}

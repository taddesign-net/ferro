//! The app side of the drawing tools (ADR 0038 §5): the state machines live
//! in `ferro_interaction::tools`; this module applies them to `FerroApp`.

pub use ferro_interaction::tools::*;

use ferro_core::model::ElementId;
use ferro_core::AnyCommand;
use ferro_snap::SnapResult;

mod edge_editing;
pub mod family_edit;

impl crate::app::FerroApp {
    /// Back to the idle selection for a newly opened or created document:
    /// ends the running tool, grip drags and edit mode, keeping nothing.
    pub(crate) fn end_tools_for_new_document(&mut self) {
        self.set_tool(ToolKind::Select);
        self.handles = Default::default();
        crate::ui::type_edit::leave(self);
    }

    /// Amend the last commit with `cmd` (ADR 0012 §5): undo it and run
    /// `cmd` as one step, while that commit is still the last step; if
    /// `cmd` fails the commit comes back.
    pub(crate) fn amend_last(&mut self, cmd: AnyCommand) {
        let last = self.interaction.tool().amend_depth() == Some(self.session.undo_depth())
            && !self.session.can_redo();
        if !last {
            self.say("Nothing to amend: the last step is not this tool's", true);
            return;
        }
        // Undo cancels the tool: keep the base so a next value amends again.
        let base = self.interaction.tool_mut().amend.take();
        self.undo();
        if self.run(cmd) {
            self.interaction.tool_mut().amend = base;
            self.interaction
                .tool_mut()
                .committed(self.session.undo_depth());
        } else {
            self.redo();
        }
    }

    /// The active view's axis frame (M7-24.10.2); `None` = the model axes.
    pub(crate) fn axis_frame(&self) -> Option<ferro_core::geom::Plane> {
        self.axes.get(self.active_view())
    }

    /// Set the active view's axis frame (the Axes tool).
    pub(crate) fn set_axes(&mut self, frame: ferro_core::geom::Plane) {
        let view = self.active_view();
        self.axes.set(view, frame);
    }

    /// *Reset Axes*: the active view back to the model axes.
    pub(crate) fn reset_axes(&mut self) {
        let view = self.active_view();
        if self.axes.reset(view) {
            self.say("Axes reset to the model axes".to_string(), false);
        }
    }

    /// *Clear Work Plane* (ADR 0037 §5): the active view draws on its
    /// level again (one `set_view`).
    pub(crate) fn clear_work_plane(&mut self) {
        if self.has_work_plane() {
            self.edit_view(|c| c.settings.work_plane = Some(None));
        }
    }

    /// Whether the active view has a work plane (*Clear* is available).
    pub(crate) fn has_work_plane(&self) -> bool {
        work_plane::active(self.session.doc(), self.active_view()).is_some()
    }

    /// Set Work Plane in the unsaved default 3D view (HQ 2026-12-03): one
    /// undo step creates the work plane for `host` (or reuses a match),
    /// creates the view "3D View" and sets its `work_plane`.
    pub(crate) fn set_work_plane_host(
        &mut self,
        host: ferro_core::ops::work_plane_commands::WorkPlaneHostArgs,
    ) -> bool {
        let opened = self.session.begin_group("create_work_plane", self.ctx());
        let found = work_plane::matching(self.session.doc(), &host).or_else(|| {
            let args = serde_json::json!({ "host": host });
            let cmd = AnyCommand::from_tool("create_work_plane", &args).ok()?;
            self.run(cmd)
                .then(|| work_plane::matching(self.session.doc(), &host))
                .flatten()
        });
        let ok = found.is_some_and(|id| self.edit_view(|c| c.settings.work_plane = Some(Some(id))));
        if opened {
            if ok {
                self.end_group();
            } else {
                self.session.cancel_group();
            }
        }
        let doc = self.session.doc();
        self.interaction.selection_mut().retain(|id| {
            !doc.get(*id)
                .is_some_and(ferro_core::model::work_plane::is_work_plane)
        });
        ok
    }

    /// A click on the running tool's own button: start it again at its
    /// first pick (options, method and the amendable last step kept).
    pub(crate) fn restart_tool(&mut self) {
        *self.interaction.tool_mut() = self.interaction.tool().fresh();
        self.vcb.clear();
    }

    /// Ending a Tool Strip drawing tool outside editing drops the selection
    /// its commits made, so the drawing buttons are enabled again at once
    /// (they start only with nothing selected).
    pub(crate) fn drop_drawn_selection(&mut self) {
        if crate::ui::tool_strip::is_drawing_tool(self.interaction.tool().kind)
            && self.interaction.editing().is_none()
        {
            self.interaction.selection_mut().clear();
        }
    }

    /// The element whose vertices, edges and faces are picked: a Form in
    /// Form editing or an element with geometry in Element editing (ADR
    /// 0030 §2).
    pub(crate) fn sub_editing(&self) -> Option<ElementId> {
        ferro_interaction::editing::sub_editing(self.doc(), self.interaction.editing())
    }

    /// Select by type in editing (ADR 0030 amendment 3 §10): the faces,
    /// edges or corners of the edited element ([`sub::of_kind`]).
    pub(crate) fn select_sub_kind(&mut self, kind: sub::SubKind) {
        let Some(e) = self.sub_editing() else {
            self.say("Select by type works while editing an element", true);
            return;
        };
        *self.interaction.sub_selection_mut() =
            sub::of_kind(self.doc(), e, self.interaction.sub_selection(), kind);
        let n = self.interaction.sub_selection().len();
        let noun = kind.plural();
        let noun = if n == 1 {
            &noun[..noun.len() - 1]
        } else {
            noun
        };
        self.say(format!("{n} {noun} selected"), false);
    }

    /// The sub-element a click under `snap` picks now: the Tab candidate.
    pub(crate) fn sub_under(&self, snap: Option<SnapResult>) -> Option<SubPick> {
        let e = self.sub_editing()?;
        let c = sub::candidates(self.doc(), e, &snap?);
        let (base, i) = self.interaction.tool().sub_tab;
        if c.first().copied() != base {
            return c.first().copied();
        }
        c.get(i % c.len().max(1)).copied()
    }

    /// Tab in sub-element editing: the next candidate under the cursor
    /// (face → edge → corner → back). `false` when not editing.
    pub(crate) fn cycle_sub(&mut self, back: bool) -> bool {
        let Some(e) = self.sub_editing() else {
            return false;
        };
        let Some(s) = self.last_snap else {
            return true;
        };
        let c = sub::candidates(self.doc(), e, &s);
        let Some(first) = c.first().copied() else {
            return true;
        };
        let n = c.len();
        let (base, i) = self.interaction.tool().sub_tab;
        let i = if base == Some(first) { i } else { 0 };
        let i = if back { (i + n - 1) % n } else { (i + 1) % n };
        self.interaction.tool_mut().sub_tab = (Some(first), i);
        true
    }

    /// Arm the Component tool with family type `t` (the Library panel's
    /// hook): it places `t` until Esc.
    pub(crate) fn place_family_type(&mut self, t: ElementId) {
        self.tool_options.family_type = Some(t);
        self.tool_options.family_width = None;
        self.set_tool(ToolKind::FamilyPlace);
    }

    /// Space while placing a component turns it 90°; `true` when used.
    pub(crate) fn space_rotates(&mut self) -> bool {
        if self.interaction.tool().kind != ToolKind::FamilyPlace {
            return false;
        }
        if family_place::wall_hosted(self.doc(), self.interaction.tool().opts.family_type) {
            self.say(
                "A wall-hosted component follows its wall: Space does not turn it.",
                false,
            );
            return true;
        }
        family_place::rotate_quarter(self.interaction.tool_mut());
        self.tool_options.family_rotation = self.interaction.tool().opts.family_rotation;
        true
    }

    /// Start tool `k` on its method `key`, without changing the method the
    /// tool remembers for its own button.
    pub(crate) fn set_tool_method(&mut self, k: ToolKind, key: &str) {
        self.set_tool(k);
        self.interaction.tool_mut().set_method_key(key);
    }
}

#[cfg(test)]
mod eraser_tests;
#[cfg(test)]
mod push_pull_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod work_plane_ux_tests;

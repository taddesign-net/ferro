# Outer Shell

Purpose: keep only the outer skin of a Form, or of two overlapping Forms
united (SketchUp Outer Shell, ADR 0030; M7-24.11.1.2). Inner voids and
solids inside a void go. Team: drawing-tools. Shortcut: OS. Status: ok.
Code: `ferro-app/src/tools/mod.rs` (`ToolKind::OuterShell`),
`tools/solid.rs` (`outer_shell_command`). Ribbon: Modify › Geometry and
Free 3D › Solid, next to [Subtract / Unite / Intersect](solid-booleans.md).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: the target, then optionally another Form. No Tab.

## Click sequence
- Click the target (the Form whose ids are kept).
- Click another Form: one outer shell of both; the other is deleted.
- Or click the target again, or press Enter: the target alone is cleaned.
- Esc drops the target.

## Typed values (VCB)
None; an empty Enter after the target cleans it alone.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
`outer_shell {target, other?, keep_other: false}`, one undo step.

## Failures surfaced
`ferro.model.not_a_form`, `ferro.ops.same_element`,
`ferro.kernel.unavailable` (with another Form only), the kernel's codes
(`ferro.kernel.not_solid`, `ferro.kernel.invalid_result`).

## Preview / feedback
The hint changes after the first pick; no mark on the target yet (as the
solid booleans).

## Never / pitfalls
- Outer Shell is not Unite: it also drops inner voids and what is inside
  them. Never route it through `unite_forms`.
- A plain solid is its own outer shell: the command changes nothing.

## Lessons
None yet.

## Tests / acceptance
`tools::tests::outer_shell_cleans_one_form_or_unites_two` (two picks,
target again, Enter, Esc); `ux_outer_shell_unites_two_forms_by_clicks`
(`-- --ignored`: real clicks on two overlapping boxes → one shell of
3500 × 2000 × 1000 mm, the other deleted, one undo step);
`qa/ui/outer_shell.json`; core `solid_commands_tests`.

## Gaps vs free-3D principle
Several Forms at once (a selection, SketchUp); highlight the target;
preview the shell before the click.

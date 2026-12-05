# Select (idle)

Purpose: set the selection and enter Form / Type / element editing. It is
not a tool you pick: it is what the viewport does when no command runs
(Revit). Team: drawing-tools. Shortcut: Space, Esc, the Ribbon's *Modify*
(first button of every tab). Status: partial. Code:
`ferro-app/src/ui/viewport.rs` (click, window/crossing, double-click,
`pick_sub`), `ui/type_edit.rs` (`on_double_click`, `editable`), `app.rs`
(`end_command`). Headless (ADR 0038 step 1b, M7-26.2.1):
`ferro-interaction` `interaction.rs` (`Interaction::input`: click, Shift
toggle, `Select { ids, op }` for box hits the host computes, double-click
into editing, the Esc ladder, `Undone` / `Redone`, the family question with
`Answer`), `editing.rs` (`EditState`, `edit_target`, `editable`) and
`selection.rs` (`SelectionSteps`); the app switches to it in step 2
(app-ui). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
Click, window, crossing. In Form or Element editing, Tab cycles the
sub-element under the cursor: face → its nearest edge → that edge's nearest
corner → back (`tools::sub::candidates`); the prompt names it.

## Click sequence
- Click an element → `SelectOp::Set`; Shift+click toggles; click on empty
  clears (Shift+click on empty does nothing).
- Drag left→right = window (fully inside); right→left = crossing (a vertex
  inside or the bbox intersects). Uses projected mesh positions.
- Double-click any element → Form editing (a Form) or Element editing
  (any other element with geometry, ADR 0030 amendment 1 §1); *Edit Type*
  on the banner opens Type editing ([type-editing](type-editing.md)). Read
  from the raw pointer before the edit handles and section grips; never
  starts a window.
- While editing only the edited element (or the type's instances) can be
  picked. In Form and Element editing the hovered sub-element is
  highlighted and named; a click picks it (the Tab candidate), **Ctrl adds,
  Shift toggles, Ctrl+Shift removes**; a click off the element clears the
  sub-selection. A box picks faces and edges (window: wholly inside,
  crossing: touching); Ctrl+A picks every face and edge; a double-click
  picks a face with its edges, a triple-click everything.
- Move on a sub-selection of a parametric wall / floor / roof / ceiling
  converts it to Direct on the first click (M7-19.4) and keeps the
  sub-selection; with nothing sub-selected, Move moves the element as it
  is (no conversion).
- *Edit Type* from Element editing finishes the element edit first (its
  changes stay one undo step), then opens Type editing. Rotate / Scale of a sub-selection are refused with a
  message until `rotate_geometry` / `scale_geometry` (M7-24.7).
- Esc: end the running command; then clear the sub-selection, then leave
  editing, then clear the selection. Esc twice always clears it.
- Ctrl+A selects every element with geometry (outside editing).
- Select by type in editing (ADR 0030 amendment 3 §10): *Faces*, *Edges*,
  *Corners* (Modify tab and contextual tab group *Select by type*, shown while
  editing; also the viewport's right-click menu). With nothing sub-selected:
  every one of that kind; with some of that kind: only those; otherwise
  the ones touching the sub-selection (a face's edges and corners, a
  corner's edges and faces). `tools::sub::of_kind`. Select by material
  waits for per-face materials (M6-3.1).

## Typed values (VCB)
None. A typed letter opens type-to-search.

## Modifiers
Shift adds / toggles. In editing: Ctrl adds, Shift toggles, Ctrl+Shift
removes; arrows lock Move to X / Y / Z, ↓ to the hovered edge's direction.

## Snaps / inference
None (picking, not snapping).

## Commands emitted
None: the selection is app state (§4.8).

## Failures surfaced
None.

## Preview / feedback
Highlight, window / crossing rectangle; edit handles on the selection
([edit-handles](edit-handles.md)); the Options Bar explains selection.

## Never / pitfalls
- Never store the selection in the `Document` or make it a command.
- Backspace / Delete on a selection run `delete_selection`: only when no
  command runs.
- Do not bring back a sticky Select button: ending the command is the way
  back to selecting.

## Lessons
- Window vs crossing by drag direction is learned from Revit and SketchUp
  alike; do not swap it.
- M7-11: double-clicks were swallowed by the grips that appear after the
  first click. The double-click is now read before them.

## Tests / acceptance
`cargo test -p ferro-app ux_double_click_edits_any_element -- --ignored`;
`ux_commands_end_after_one_use_and_esc`; M7-24.4: `ux_tab_cycles_face_edge_vertex`,
`ux_ctrl_click_adds_sub_element`, M7-24.13: `ux_select_by_type_in_editing`, `select_by_type_takes_all_keeps_or_touches`, `qa/ui/select_by_type.json`; `ux_arrow_locks_xyz`,
`ux_move_edge_along_its_own_axis`, `ux_double_click_wall_enters_element_editing`,
`ux_edit_type_button_enters_type_editing`, `ux_wall_corner_by_tab_then_move`;
`tools::sub` unit tests; script `qa/ui/sub_element_wall.json`.
Headless: `cargo test -p ferro-interaction select` (`select_tests.rs`, on
the `harness.rs` host: it runs each undo step, merges or undoes an edit's
steps on `EditingLeft`, and sends `Undone` / `Redone` after undo / redo).

## Gaps vs free-3D principle
1. ~~Ctrl add, Ctrl+Shift subtract~~ (M7-24.4, in editing).
2. ~~Double / triple click~~ (M7-24.4, in editing); outside editing still to do.
3. Tab cycles through overlapping elements under the cursor (Revit).
4. Selection filter by `Category`.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Hover in editing pre-highlights vertex / edge / face | partly: snap glyph and status label only | `extra/x02-hover-vertex` |
| Tab cycles face → edge → vertex | missing | `form/f05-tab-once` |
| Click / Shift+click on sub-elements | works | `form/f07-shift-click-adds` |
| Ctrl+click adds | missing: replaces | `extra/x08-ctrl-click` |
| Box, Ctrl+A, double- and triple-click in editing | missing | `form/f09-box-select` |
| Wall / floor double-click | partly: enters Type editing, not Element editing | `wall/w01-double-click` |

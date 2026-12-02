# Select (idle)

Purpose: set the selection and enter Form / Type / element editing. It is
not a tool you pick: it is what the viewport does when no command runs
(Revit). Team: drawing-tools. Shortcut: Space, Esc, the Ribbon's *Modify*
(first button of every tab). Status: partial. Code:
`ferro-app/src/ui/viewport.rs` (click, window/crossing, double-click,
`pick_sub`), `ui/type_edit.rs` (`on_double_click`, `editable`), `app.rs`
(`end_command`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
Click, window, crossing. No Tab.

## Click sequence
- Click an element → `SelectOp::Set`; Shift+click toggles; click on empty
  clears (Shift+click on empty does nothing).
- Drag left→right = window (fully inside); right→left = crossing (a vertex
  inside or the bbox intersects). Uses projected mesh positions.
- Double-click any element → Form editing (a Form), Type editing (a typed
  wall / floor, the element selected) or element editing (anything else)
  ([type-editing](type-editing.md)). Read from the raw pointer before the
  edit handles and section grips; never starts a window.
- While editing only the edited element (or the type's instances) can be
  picked; in Form editing a click picks a vertex / edge / face
  (`pick_sub`, 0.5 mm), Shift toggles, a click off the Form clears the
  sub-selection.
- Esc: end the running command; then clear the sub-selection, then leave
  editing, then clear the selection. Esc twice always clears it.
- Ctrl+A selects every element with geometry.

## Typed values (VCB)
None. A typed letter opens type-to-search.

## Modifiers
Shift adds / toggles.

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
`ux_commands_end_after_one_use_and_esc`.

## Gaps vs free-3D principle
1. Ctrl add, Ctrl+Shift subtract (SketchUp).
2. Double / triple click: connected faces / everything connected.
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

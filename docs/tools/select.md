# Select

Purpose: set the selection, enter Form editing / type editing. Team: drawing-tools.
Shortcut: Space; ribbon Modify tab. Status: partial. Code:
`ferro-app/src/ui/viewport.rs` (click, window/crossing, `pick_sub`),
`ui/type_edit.rs` (`on_double_click`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
Click, window, crossing. No Tab.

## Click sequence
- Click an element → `SelectOp::Set`; Shift+click toggles; click on empty
  clears (Shift+click on empty does nothing).
- Drag left→right = window (fully inside); right→left = crossing (a vertex
  inside or the bbox intersects). Uses projected mesh positions.
- Double-click → Form editing ([type-editing](type-editing.md)).
- In Form editing: click picks a vertex / edge / face (`pick_sub`, 0.5 mm),
  Shift toggles, click on nothing leaves editing.
- Esc: clear sub-selection, then leave editing, then clear selection.
- Ctrl+A selects every element with geometry.

## Typed values (VCB)
None.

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
([edit-handles](edit-handles.md)).

## Never / pitfalls
- Never store the selection in the `Document` or make it a command.
- Backspace / Delete on a selection run `delete_selection`: keep it behind
  the "no active tool" check.

## Lessons
- Window vs crossing by drag direction is learned from Revit and SketchUp
  alike; do not swap it.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Ctrl add, Ctrl+Shift subtract (SketchUp).
2. Double / triple click: connected faces / everything connected.
3. Tab cycles through overlapping elements under the cursor (Revit).
4. Selection filter by `Category`.

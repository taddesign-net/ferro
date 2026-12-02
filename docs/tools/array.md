# Array (planned)

Purpose: make n copies of elements along a line or around an axis (Revit
Array, SketchUp copy `*n`). Team: drawing-tools. Shortcut: AR (free in the Revit
scheme). Status: planned. Today a linear array exists only as Move-copy
`*n` / `/n` → `copy_elements` `count` ([move](move.md)). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Before coding
Linear array can stay on `copy_elements` (`count`). Radial array and an
associative (editable) array need an ADR and a command named with the
standard verb `array` (e.g. `array_elements`) plus its MCP tool.

## Input methods (Tab cycle, proposed)
1. Linear, "move to 2nd": base, then the next copy's position; `*n`.
2. Linear, "last": base, then the last copy's position; `/n`.
3. Radial: pivot (3D axis), reference, angle; `*n` or `/n`.
4. Along a path: pick an edge / curve, `*n` or spacing.

## Click sequence (proposed)
Targets = selection, else the element under the first click; then the
method's points.

## Typed values (VCB)
Distance or angle, then `*n`, `/n`, `nx`; amendable after commit.

## Modifiers
Shift / arrows lock the direction or axis.

## Snaps / inference
Shared snap, raw 3D (as Move), anchor = base / pivot.

## Commands emitted
`copy_elements` with `count` (linear); radial / path per the ADR.

## Failures surfaced
`ferro.ops.invalid_count`, `ferro.model.pinned`, `ferro.ops.nothing_selected`.

## Preview / feedback
Ghost copies with the count label.

## Never / pitfalls
- One commit = one command: never loop `copy_elements` n times.

## Lessons
- `*n` after a Move-copy undoes and reruns with `count`: keep that one-step
  undo for any array method.

## Tests / acceptance
Linear `*5`, `/5`, radial 6 × 60°, invalid count.

## Gaps vs free-3D principle
Radial about any 3D axis, path array, amend count after commit, Tab cycle.

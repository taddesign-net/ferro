# Wall

Purpose: draw `Wall` chains. Team: drawing-tools. Shortcut: WA (no single key).
Status: partial. Code: `ferro-app/src/tools.rs` (`ToolKind::Wall`), grips
and Flip in `ui/handles.rs`, join handles in `app/joins.rs`. Shared
mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: chain on the active level plane. No Tab.

## Click sequence
- Each click adds a corner (projected onto the level plane).
- Click within 10 px of the first point with ≥ 3 points → commit closed.
- Enter → commit open chain (≥ 2 points). Backspace pops a point.
- Hint: draw clockwise, exterior on the left.
- After the commit the command ends (ADR 0010 amendment §6) unless *Chain*
  is ticked in the Options Bar.

## Options Bar
Type (wall type or Default), Height (off = the type's default), Location
line, Offset (lateral, positive = exterior / left of the drawing direction,
`offset_polyline`, mitred corners), Chain.

## Typed values (VCB)
Segment length along the cursor direction.

## Modifiers
Shift / arrows lock the run direction.

## Snaps / inference
Shared snap; anchor = last point; z flattened to the level.

## Commands emitted
`create_walls` (level = active level, `wall_type` / `height` /
`location_line` from the Options Bar, points moved by its Offset, base and
top offsets 0). Grips → `set_wall`, `move_elements`;
join state → `set_wall` `join_start` / `join_end`.

## Failures surfaced
`ferro.geom.degenerate`, `ferro.wall.too_short`, `ferro.wall.no_height`,
`ferro.model.not_a_level`, `ferro.model.wrong_type`.

## Preview / feedback
`create_walls` open, previewed each frame.

## Never / pitfalls
- Never add a wall-creating path that bypasses `create_walls` /
  `create_wall` / `create_arc_wall`; joins depend on them.
- Curved walls cannot host openings; do not offer Door/Window on them.

## Lessons
- Clicking the top of a box gives a wall at the level, not at that z: users
  read this as a bug.
- `create_arc_wall` and `create_wall` exist in MCP but not in the tool.

## Tests / acceptance
None at tool level; core `bim_tests`, `join_tests`. Needed: chain open,
closed, typed length, Backspace.

## Gaps vs free-3D principle
Target methods: [ADR 0012 §9](../decisions/0012-free-3d-drawing-grammar.md#9-wall-methods-tab-order)
(Tab order and keys), [catalog: Basic wall](../catalog/revit-elements.md#walls-and-wall-hosted).
Tool-specific gaps:
1. Base z is flattened to the level; infer `level` + `base_offset` from the
   clicked z, and a top snapped to a level sets the top constraint (ADR 0012 §8).
2. Only the chain method exists; no Tab, no ✓ / double-click end, no chain
   from an existing wall end (ADR 0012 §6, §7, §9).
3. `create_wall` / `create_arc_wall` are not reachable from the tool.
4. No options bar: type, height, location line, offsets, top level (M6-13).
5. `wall.vertical_sketch` and sloped bases need a wall model change (element
   ADR 0015 or later); refuse with text until then.

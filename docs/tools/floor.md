# Floor

Purpose: draw a `Floor`. Team: drawing-tools. Shortcut: SB. Status:
partial. Code: `ferro-app/src/tools/elements.rs` (`FLOOR` methods), engine
in `tools/method.rs`, grips in `ui/handles.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
The six methods of [ADR 0012 §10](../decisions/0012-free-3d-drawing-grammar.md#10-floor-methods-tab-order):
`floor.points` (default), `floor.sketch`, `floor.pick_walls`,
`floor.rectangle`, `floor.pick_face`, `floor.pick_edges`.

## Click sequence
- `floor.points`: picks keep their z; three points off a line turn on
  Planar mode (the plane is drawn translucent); ✓, double-click, empty Enter
  or a click on the first point finish and auto-close.
- `floor.sketch`: today's tool, picks on the active level.
- `floor.pick_walls`: one click inside walls; the outline is the walls'
  inner faces at the click's level (`algo::bounded_area`).
- `floor.rectangle`: two corners at the first pick's height.
- `floor.pick_face` / `floor.pick_edges`: pick, then finish.

## Options Bar
Method menu, Type, Offset from level (added to the inferred offset).

## Typed values (VCB)
ADR 0012 §5; `width,depth` for the rectangle.

## Snaps / inference
Level and offset from the outline's z (ADR 0012 §8). A tilted planar
outline with a horizontal edge becomes `slope` (`Slope::through`, ADR 0015
§5); without one it is refused with `ferro.floor.slope_edge`.

## Commands emitted
`create_floor` (one per picked face).

## Failures surfaced
Preview refusals: no area, slope without a horizontal edge, edges that do
not close, non-horizontal loop or face, a click outside walls.

## Preview / feedback
From 3 picks (the cursor counts); the closing edge is drawn.

## Never / pitfalls
- Never drop z silently: it maps to `level` + `offset`, or to `slope`.
- Circles and arc edges wait for curved floor outlines (ADR 0014 §4.3).

## Lessons
- In an iso view, a click straight below the last pick infers the blue Z
  axis: the pick goes down, the outline is vertical and is refused.

## Tests / acceptance
`floor_points_on_a_box_top_take_its_height_and_level`,
`floor_points_tilted_with_a_horizontal_edge_gets_a_slope`,
`floor_sketch_and_rectangle_on_the_level`, `floor_pick_walls_takes_the_inner_faces`,
`floor_pick_face_and_edges_on_a_box_top`, `backspace_leaves_planar_mode_and_esc_clears_the_picks`.

## Gaps vs free-3D principle
1. `floor.pick_walls`: Alt for core faces, Shift-click single walls, arc walls.
2. `floor.rectangle` with Ctrl for a rotated rectangle.
3. Holes in sketched outlines; arc edges (ADR 0014).

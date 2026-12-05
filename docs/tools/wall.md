# Wall

Purpose: draw `Wall`s. Team: drawing-tools. Shortcut: WA (no single key).
Status: partial. Code: `ferro-app/src/tools/elements.rs` (`WALL` methods),
the shared engine in `tools/method.rs`, grips and Flip in `ui/handles.rs`,
join handles in `app/joins.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
The nine methods of [ADR 0012 §9](../decisions/0012-free-3d-drawing-grammar.md#9-wall-methods-tab-order),
in that order, keys `wall.chain` … `wall.vertical_sketch`. Tab / Shift+Tab or
the Options Bar menu switch; the last one used is remembered per tool
(`AppSettings::tool_methods`). `wall.vertical_sketch` is listed and refused
with text until the wall profile (ADR 0015 §5, wave C) exists.

## Click sequence
- `wall.chain`: each click adds a corner on the horizontal through the first
  pick; click the first point (≥ 3 picks) to close; ✓, double-click or empty
  Enter finish an open chain.
- `wall.rectangle`, `wall.two_points`, `wall.diagonal`: commit at 2 picks;
  `wall.length_height`, `wall.height_length`: at 3.
- `wall.pick_lines` / `wall.pick_faces`: click edges / faces (again to drop
  one), then finish.
- After the commit the command ends (ADR 0010 amendment §6) unless *Chain*
  is ticked.

## Options Bar
Method menu, Type, Height, Location line, Offset (lateral, `offset_polyline`),
Chain.

## Typed values (VCB)
ADR 0012 §5: a length, `[x,y,z]`, `<dx,dy,dz>`, `3000<30`, `h=` height,
`o=` lateral offset; `length,height` at step 2 of `wall.length_height`,
`width,depth` for `wall.rectangle`.

## Modifiers
Shift / → ← ↑ lock axes; ↓ parallel, then perpendicular to the reference edge.

## Snaps / inference
Shared snap; the plane rule per pick is the method's (`H`, `V`, `I`). Base
level and offset from the lowest base z, top level from the top z
(ADR 0012 §8, `ferro_snap::level_infer`).

## Commands emitted
`create_walls` (chain, rectangle) or one `create_wall` per wall; several
`create_wall` from one pick-lines / pick-faces use are one undo step.

## Failures surfaced
Preview refusals: sloped base, zero height, too short, thin rectangle,
non-horizontal edge, non-vertical face, vertical sketch. Core:
`ferro.wall.too_short`, `ferro.wall.no_height`, `ferro.model.wrong_type`.

## Preview / feedback
The method's command each frame (the cursor is the last pick); a refusal
shows in red at the bottom left; the ✓ sits 24 px from the last pick.

## Never / pitfalls
- Never add a wall-creating path that bypasses `create_walls` /
  `create_wall` / `create_arc_wall`; joins depend on them.
- Never flatten a sloped base silently: refuse with text.
- Arc and NURBS walls join like straight walls (ADR 0001 am. 2), but a curved
  wall end touching a frozen wall stays square (no extension into the Form).

## Lessons
- Clicking the top of a box used to give a wall at the level: base z now
  comes from the pick (ADR 0012 §8).
- egui counts a quick third click after a pick as a triple click; the
  viewport treats it as the double-click finish.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `wall_chain_closes_on_the_first_point_and_keeps_options`,
`wall_base_level_at_the_tolerance_edge`, `wall_rectangle_two_corners_or_typed_size`,
`wall_two_points_refuses_a_sloped_base`, `wall_three_points_length_then_height_snaps_the_top_to_a_level`,
`wall_three_points_height_then_length`, `wall_two_diagonal_points`,
`wall_vertical_sketch_is_listed_and_refused`, `wall_pick_lines_and_faces_on_a_box`;
UX `ux_free3d_tab_finish_button_and_double_click`, `ux_commands_end_after_one_use_and_esc`.

## Gaps vs free-3D principle
1. `wall.vertical_sketch` and sloped bases wait for wall model changes.
2. Pick lines: Shift-click for a connected chain and arc edges
   (`create_arc_wall`) are missing.
3. Pick faces places the wall's location line on the face's bottom edge;
   the face is not yet the finish face.
4. Chains from an existing wall end, polygon / circle loops (ADR 0014).

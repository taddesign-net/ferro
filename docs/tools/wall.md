# Wall

Purpose: draw `Wall` chains. Team: bim. Shortcut: WA (no single key).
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

## Typed values (VCB)
Segment length along the cursor direction.

## Modifiers
Shift / arrows lock the run direction.

## Snaps / inference
Shared snap; anchor = last point; z flattened to the level.

## Commands emitted
`create_walls` (level = active level, `wall_type` None, height None = 3 m,
offsets 0, default `LocationLine`). Grips → `set_wall`, `move_elements`;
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
1. **Base from the clicked z** (`level` + `base_offset` by level inference);
   top snaps to a level → top constraint.
2. Tab methods: **chain (Revit line)** · **free vertical face** on any plane
   · **3 points: length, then height** (or height first; Alt swaps) ·
   **2 diagonal points** of the wall face · rectangle / polygon / circle /
   arc loop · **pick lines / edges** · **pick face** (Form).
3. VCB fields: length, `h=` height, `t=` location offset; Alt flips the
   location-line side; Space flips while drawing.
4. ✓ / double-click ends the chain; first point closes and joins; chain from
   an existing wall end.
5. Options: type picker, height, location line, offsets, top level (M6-13).

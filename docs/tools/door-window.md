# Door / Window

Purpose: place an `Opening` (door or window) in a wall. Team: bim.
Shortcut: DR / WN (no single key). Status: partial. Code:
`ferro-app/src/tools.rs` (`ToolKind::Door`, `Window`, `opening_cmd`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: hover a wall, click. No Tab.

## Click sequence
- Hover a wall: each frame `opening_cmd` builds `create_opening` at the
  cursor's position along the wall (`generate::wall_layout(..).frame()`,
  rounded to mm).
- Click commits.

## Typed values (VCB)
None (typed values ignored, a D-72 violation).

## Modifiers
None.

## Snaps / inference
Wall under the cursor only; no snap to the wall centre or ends.

## Commands emitted
`create_opening`, kind door (900×2100) or window (1200×1200, sill 900).

## Failures surfaced
`ferro.opening.outside_host`, `too_small`, `too_tall`, `overlap`,
`curved_host`, `no_host`, `ferro.model.not_a_wall`.

## Preview / feedback
Live opening preview along the wall.

## Never / pitfalls
- Straight walls only; a curved host fails with `ferro.opening.curved_host`.
- A frozen (direct) wall hosts only when `as_wall` holds.
- Do not invent a family format in the tool: M5-25 / M7-7.3 own it (ADR).

## Lessons
- Fixed defaults make every door look the same; users need sizes before
  anything else (catalog M6-11).

## Tests / acceptance
None at tool level; core `bim_tests`. Needed: hover→preview→commit,
outside-host failure shown.

## Gaps vs free-3D principle
1. **Packaged family library**: pick a door/window family and type from a
   ready palette, place at once (M7-7.3, M5-25, M6-11).
2. Tab methods: click on a wall face (plan, elevation or 3D) · **2 points on
   the wall face** (width × height) · centre between two walls (Ctrl) ·
   window array along the wall (`*n`).
3. Temporary dimensions to the nearest edges; type `500` from a corner;
   `s=900` sill (M6-7).
4. Space flips hand, Alt flips swing / facing.
5. Window also hosted on roofs (needs roof body).

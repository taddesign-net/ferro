# Door / Window

Purpose: place an `Opening` (door or window) in a wall. Team: drawing-tools.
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
Target methods: [catalog: Door, Window](../catalog/revit-elements.md#walls-and-wall-hosted)
and placement UX in [families](../families/README.md#place-and-draw-ux).
Tool-specific gaps:
1. No family or type choice: needs the packaged library (M7-7.3, M5-25, M6-11).
2. No temporary dimensions to nearest edges, no typed offset from a corner,
   no `s=` sill (M6-7).
3. Roof-hosted windows need a roof body.

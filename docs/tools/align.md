# Align

Purpose: move an element so a picked edge / face lines up with a reference
(Revit Align). Team: drawing-tools. Shortcut: AL (Revit and AutoCAD
alias). Status: partial (M7-7.2). Code: `tools/mod.rs` `ToolKind::Align` (`align_ref_at`, `align_cmd`),
Tool Strip, Ribbon (Modify). Command: `align_elements`
([ADR 0017](../decisions/0017-mirror-and-align.md),
[04 §4.10](../foundation/04-operations.md)). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (today)
1. Reference, then target (Revit): click the reference face (any
   orientation) or edge (any, vertical included), then the target face,
   edge or corner; a ghost of the moved element shows; click again or
   press Enter to commit (Esc: pick the target again).
2. Multiple: the Options Bar *Multiple* option (or Ctrl at the target
   click) keeps the reference for the next target.

## Click sequence
Reference → target → confirm (click or Enter). Without Multiple or Ctrl
the reference is dropped and the command ends after the commit (one-use,
Revit). Esc with a target waiting drops the target; Esc again ends.

## Options Bar
Multiple (keep the reference and the command for more targets).

## Typed values (VCB)
After the reference: an offset from it (`50`), Enter; then click the target.
With a target waiting, a typed offset updates the ghost; an empty Enter
confirms.

## Modifiers
Ctrl keeps the reference (multi-target).

## Snaps / inference
On-face snaps give a face (point + normal), on-edge / midpoint snaps an edge
(point + direction), endpoint snaps a point (targets only).

Edge reference direction (Revit, no fixed vector; `align_edge_normal`):
the motion is the perpendicular from the target to the edge's line; a
target edge only moves across itself; in a plan or elevation it stays in
that work plane; in other 3D views a horizontal edge moves the target
horizontally when it can; a target face perpendicular to the edge slides
along its normal. Face references use the face normal.

## Commands emitted
`align_elements {elements: [target element], reference, target_reference,
offset, lock: false}`. An edge reference is sent as `{point, normal}` with
the normal above.

## Failures surfaced
`ferro.ops.not_parallel`, `ferro.ops.invalid_reference`,
`ferro.model.pinned`, `ferro.model.not_movable`.

## Preview / feedback
The face (tint), edge (thick line) or corner (dot) that a click would pick
is highlighted with the accent; the picked reference and target stay
highlighted. A ghost preview of the aligned element (translucent accent)
shows while hovering a target and while it waits, with the original in
place; an orange arrow shows the motion. A failure (not parallel) shows
its text.

## Never / pitfalls
- Revit Align can lock (a constraint). Ferro has no constraints table: the
  app shows no lock and the command refuses `lock: true`.

## Lessons
None yet.

## Tests / acceptance
`ferro-core` `mirror_align_tests` (faces, plan edges, 30°, offset, not
parallel, pins, 0.005 / 0.01 / 0.02 mm, 5 km, a door sliding on its wall);
app `tools::tests::align_*` (edge direction basic / degenerate /
tolerance edge, vertical edge in plan); headless
`ux_align_highlights_references_and_ghosts_the_result`.

## Gaps vs free-3D principle
No datum references (`Level`, `Grid`, `ReferencePlane`, D-60) yet; Alt for
the other face of a wall (finish vs core) not done; Tab to cycle the
candidate under the cursor not done.

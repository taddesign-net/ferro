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
   orientation) or edge (not vertical: the vertical plane through it), then
   the target face, edge or corner; the target's element moves.
2. Multiple: the Options Bar *Multiple* option (or Ctrl at the target
   click) keeps the reference for the next target.

## Click sequence
Reference → target → commit. Without Multiple or Ctrl the reference is
dropped and the command ends after the commit (one-use, Revit); Esc cancels.

## Options Bar
Multiple (keep the reference and the command for more targets).

## Typed values (VCB)
After the reference: an offset from it (`50`), Enter; then click the target.

## Modifiers
Ctrl keeps the reference (multi-target).

## Snaps / inference
On-face snaps give a face (point + normal), on-edge / midpoint snaps an edge
(point + direction), endpoint snaps a point (targets only).

## Commands emitted
`align_elements {elements: [target element], reference, target_reference,
offset, lock: false}`.

## Failures surfaced
`ferro.ops.not_parallel`, `ferro.ops.invalid_reference`,
`ferro.model.pinned`, `ferro.model.not_movable`.

## Preview / feedback
Ghost of the aligned element while hovering a target; a failure (not
parallel) shows its text.

## Never / pitfalls
- Revit Align can lock (a constraint). Ferro has no constraints table: the
  app shows no lock and the command refuses `lock: true`.

## Lessons
None yet.

## Tests / acceptance
`ferro-core` `mirror_align_tests` (faces, plan edges, 30°, offset, not
parallel, pins, 0.005 / 0.01 / 0.02 mm, 5 km, a door sliding on its wall);
app `tools::tests::align_*`.

## Gaps vs free-3D principle
No datum references (`Level`, `Grid`, `ReferencePlane`, D-60) yet; Alt for
the other face of a wall (finish vs core) not done; no reference highlight.

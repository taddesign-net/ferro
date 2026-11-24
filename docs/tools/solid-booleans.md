# Subtract / Unite / Intersect

Purpose: solid booleans between two Forms through the `Kernel` seam (ADR
0007). Team: drawing-tools. Shortcut: SU / UN / IN. Status: ok. Code:
`ferro-app/src/tools/mod.rs` (`ToolKind::Subtract`, `Unite`, `Intersect`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: target, then other. No Tab.

## Click sequence
- Click the target, then the other element.
- Clicking the target again re-picks it as target (no message).

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
`subtract_forms` (keep_cutter=false), `unite_forms` (keep_other=false),
`intersect_forms`.

## Failures surfaced
`ferro.model.not_a_form` (e.g. Subtract on a wall), `ferro.ops.same_element`,
`ferro.kernel.empty_result`, `ferro.kernel.non_manifold_result`,
`ferro.kernel.not_solid`, `ferro.kernel.unavailable`.

## Preview / feedback
No mark on the first pick (`hover_face` returns None for solid tools).

## Never / pitfalls
- `unite` is a boolean union; `join` is a relationship. Never mix the verbs
  (05 §5.5).
- Walls and floors are cut by [cut-geometry](cut-geometry.md), not
  `subtract_forms`.

## Lessons
- Silent re-pick of the target looks like a missed click; show the pick.

## Tests / acceptance
`solid_tools_pick_the_target_then_the_other`; core `kernel_tests`; corpus
`unite.json`, `cuts.json`; boolean-identity fuzz open (M5-17.2).

## Gaps vs free-3D principle
Highlight the first pick; Ctrl multi-pick several others; Alt keeps the
other / cutter; preview the result before the second click.

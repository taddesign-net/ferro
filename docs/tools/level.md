# Level

Purpose: draw a `Level`. Team: drawing-tools. Shortcut: LV. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`LEVEL` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`level.point` (click a height: the level is at the pick's z), `level.pick_face` (horizontal faces, then finish: one level per height).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`3000 *4` (or `+3000 *4`) before any pick adds 4 levels 3000 apart above the top level; `[x,y,z]` picks a height; `s=` spacing with `*n` after a click.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_level` (names `Level n`, the next free number); several are one undo step.

## Failures surfaced
Preview refusals: A level already at that height (within `VERTEX_TOL`), a zero step, a non-horizontal face.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `level_by_click_typed_offset_array_and_face`.

## Gaps vs free-3D principle
Revit draws levels in an elevation view by 2 points: views are not there yet. Level extents and the level head graphics.

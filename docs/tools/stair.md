# Stair

Purpose: draw a `Stair` by component. Team: drawing-tools. Shortcut: ST. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`STAIR` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`stair.run_3d` (bottom, then top in 3D: the rise is the height difference, a top on a level attaches to it), `stair.run` (Revit: a run on the level up to the next level).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`n=` riser count, `w=` run width.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_stair` with one run.

## Failures surfaced
Preview refusals: A run too short in plan.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `stairs_railings_and_rooms`.

## Gaps vs free-3D principle
Several runs with landings, spiral runs, stair by sketch.

# Ceiling

Purpose: draw a `Ceiling`. Team: drawing-tools. Shortcut: CE. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`CEILING` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`ceiling.room` (click inside walls: the inner faces' outline), `ceiling.sketch` (3D points: on the level `h=` sets the height, otherwise the picks' height is used).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`h=` height above the level (default 2700).

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_ceiling`.

## Failures surfaced
Preview refusals: No area, an outline not at one height, a click outside walls.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `roof_and_ceiling_from_walls_or_sketch`.

## Gaps vs free-3D principle
Sloped ceilings (`slope`) from a tilted plane, rooms bounded by columns and separation lines.

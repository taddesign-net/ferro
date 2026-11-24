# Beam

Purpose: draw a `Beam`. Team: drawing-tools. Shortcut: BM. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`BEAM` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`beam.level` (Revit: two points on the active level), `beam.points_3d` (two 3D points: sloped beams), `beam.chain` (3D chain, one beam per segment).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
Points as in ADR 0012 §5.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_beam` (point z relative to the base level of the lowest point).

## Failures surfaced
Preview refusals: Too short, vertical (use a slanted column).

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `beams_on_the_level_in_3d_and_chained`.

## Gaps vs free-3D principle
Arc beams (`mid`), pick lines / grids, z justification in the Options Bar.

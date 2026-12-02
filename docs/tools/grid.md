# Grid

Purpose: draw a `Grid`. Team: drawing-tools. Shortcut: GR. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`GRID` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`grid.line` (two points), `grid.multi` (chain, then finish).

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
`create_grid` (names continue the last grid's sequence).

## Failures surfaced
Preview refusals: A segment shorter than `SHORT_CURVE_TOL`.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `grids_and_reference_planes`.

## Gaps vs free-3D principle
Arc grids (`mid`), grid snapping in `ferro-snap` (grids have no geometry to snap to yet).

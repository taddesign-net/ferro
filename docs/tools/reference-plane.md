# Reference Plane

Purpose: draw a `ReferencePlane`. Team: drawing-tools. Shortcut: RP. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`REFERENCE_PLANE` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`reference_plane.two_points` (Revit: a vertical plane through a line on the level), `reference_plane.three_points` (any plane through 3 points).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
Points as in ADR 0012 §5.

## Snaps / inference
Other tools snap to a reference plane's drawn line (infinite, "On Reference
Line", crossings with edges) and its rectangle's edges (`ferro-snap`
`SnapScene::add_reference_plane`; test
`reference_planes_snap_along_their_line_and_cross_edges`).
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_reference_plane`.

## Failures surfaced
Preview refusals: A line too short, three points on one line.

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
*Set Work Plane* from a reference plane.

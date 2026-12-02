# Railing

Purpose: draw a `Railing`. Team: drawing-tools. Shortcut: RA. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`RAILING` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`railing.path` (Revit: a path on the level), `railing.points_3d` (a 3D path; z relative to the base level of the lowest point).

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
`create_railing` (closed when the last pick is the first).

## Failures surfaced
Preview refusals: A segment too short.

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
Pick a host (stair, floor edge).

# Roof

Purpose: draw a footprint `Roof`. Team: drawing-tools. Shortcut: RF. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`ROOF` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`roof.pick_walls` (click inside walls: the footprint is their location lines, the base their highest top), `roof.sketch` (footprint by 3D points; their height is the roof base).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`o=` overhang, `s=` slope (`s=30°`).

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_roof` (points; slope and overhang from the fields).

## Failures surfaced
Preview refusals: No area, a footprint not at one height, a click outside walls; core `ferro.roof.*` (concave footprints).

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
Tab presets hip / gable (`edges`), roof by extrusion, pick single walls.

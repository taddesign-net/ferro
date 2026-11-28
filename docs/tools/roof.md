# Roof

Purpose: draw a `Roof` by footprint or by extrusion. Team: drawing-tools. Shortcut: RF. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`ROOF` methods), engine in
`tools/method.rs`; Ribbon *Architecture* (Roof by Extrusion starts this tool on `roof.extrusion`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`roof.pick_walls` (click inside walls: the footprint is their location lines, the base their highest top), `roof.sketch` (footprint by 3D points; their height is the roof base), `roof.extrusion` (gable: two eaves, the ridge in the vertical plane through them, then the depth; swept along the profile's normal), `roof.extrusion_profile` (a chain in one vertical plane, finish; depth `d=` or the profile's width). The lowest profile point is the roof base.

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`o=` overhang, `s=` slope (`s=30°`), `d=` extrusion depth (signed: positive on the right of the profile's first → last direction).

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_roof` (points, slope and overhang from the fields; or `profile` with `extrusion_start` / `extrusion_end`).

## Failures surfaced
Preview refusals: No area, a footprint not at one height, a click outside walls, a ridge not above the eaves, a profile with no width or out of its vertical plane, a depth pick on the profile's plane; core `ferro.roof.*` (concave footprints).

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `roof_and_ceiling_from_walls_or_sketch`, `roof_by_extrusion_gable_at_0_30_45_degrees_and_far_away`, `roof_by_extrusion_refuses_a_flat_ridge_no_depth_and_a_bent_profile`, `roof_by_extrusion_profile_sketch_defaults_its_depth_to_its_width`. On screen: `qa/ui/draw_structure_roof_room.json`.

## Gaps vs free-3D principle
Tab presets hip / gable (`edges`), pick single walls, extrusion profile on a reference plane.

# Column

Purpose: place a `Column`. Team: drawing-tools. Shortcut: CL. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`COLUMN` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`column.point` (base level from the pick's z, top at the next level up; `h=` for an unconnected height), `column.at_grids` (a window over the grids: one column per straight grid intersection inside), `column.slanted` (base and top in 3D: a structural column with `slant_top`).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
`h=` height; points as in ADR 0012 §5.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_column` (several from `column.at_grids` are one undo step).

## Failures surfaced
Preview refusals: No grid intersection in the window, a top not above the base.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `column_point_spans_to_the_next_level_and_slanted_takes_two_points`, `columns_at_grid_intersections_inside_a_window`.

## Gaps vs free-3D principle
Rotation by Space, type picker, columns on arc grids.

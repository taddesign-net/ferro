# Foundation

Purpose: place a `Foundation` (isolated footing, wall foundation, foundation
slab; ADR 0015 §5). Team: drawing-tools. Shortcut: FT. Status: partial.
Code: `ferro-app/src/tools/elements/foundations.rs` (`FOUNDATION` methods),
engine in `tools/method.rs`; Ribbon *Structure › Foundation*: the large Foundation
button starts this tool; the Isolated, Wall and Slab rows start it on
`foundation.isolated`, `foundation.wall` and `foundation.slab_sketch`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`foundation.isolated` (one click: the footing's top is at the point, level and
offset from its z), `foundation.isolated_at_grids` (a window over the grids:
one footing per straight grid intersection inside), `foundation.wall` (click
walls, then finish: one wall foundation under each wall without one),
`foundation.slab_sketch` (an outline on the active level),
`foundation.slab_pick_walls` (click inside an area bounded by walls: the
slab follows the walls' inner faces).

## Click sequence
Fixed-count methods commit at their last pick; the wall pick and the slab
sketch finish with ✓, double-click or empty Enter.

## Typed values (VCB)
Points as in ADR 0012 §5.

## Snaps / inference
Shared snap, reference planes included (their drawn line is infinite).
Level and offsets come from the pick's z (ADR 0012 §8) for isolated
footings; slabs stay on the active level.

## Commands emitted
`create_foundation` (several from the grid window or the wall pick are one
undo step). The type is the first foundation type of the kind, created
when there is none.

## Failures surfaced
Preview refusals: No grid intersections in the window, Pick walls only,
These walls already have a foundation, an outline with no area, a point
not inside walls.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.
- A wall already carrying a foundation is skipped, not given a second one.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `isolated_foundations_by_point_and_at_grids`,
`wall_foundations_by_picking_walls`, `foundation_slabs_by_sketch_and_pick_walls`,
`ribbon_entries_start_their_method`. On screen:
`scripts/ui-run qa/ui/foundation_methods.json` (generator `foundation_methods.py`).

## Gaps vs free-3D principle
Type picker; rotation of
isolated footings; foundations on arc grids.

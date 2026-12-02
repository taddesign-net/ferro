# Room

Purpose: place a `Room` or room separation lines. Team: drawing-tools. Shortcut: RM. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`ROOM` methods), engine in
`tools/method.rs`; Ribbon *Architecture* (Room Separator starts this tool on `room.separator`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`room.click` (Revit: click inside on the active level), `room.point_3d` (the level comes from the pick's height), `room.separator` (a chain on the active level; click the first point to close), `room.separator_rectangle` (two corners), `room.separator_3d` (a chain at one height; the level comes from it).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
None.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_room` (an open area gives the warning `ferro.room.not_enclosed`); `create_room_separation_lines` (one line per segment, one undo step).

## Failures surfaced
Preview refusals: a separation line too short, a rectangle too thin, 3D points not at one height; otherwise core warnings.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `stairs_railings_and_rooms`, `room_separators_by_chain_rectangle_and_3d`. On screen: `qa/ui/draw_structure_roof_room.json`.

## Gaps vs free-3D principle
Place rooms in every enclosed area; room tags.

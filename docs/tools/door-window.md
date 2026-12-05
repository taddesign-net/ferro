# Door / Window

Purpose: place an `Opening` (door or window) in a wall. Team: drawing-tools.
Shortcut: DR / WN (no single key). Status: partial. Code:
`ferro-app/src/tools/elements.rs` (`DOOR`, `WINDOW` methods, `openings`),
engine in `tools/method.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`door.click` / `window.click` (click on a straight wall: centred there),
`door.two_points` / `window.two_points` (two corners on the wall face:
width × height; a window's lower corner sets the sill),
`door.centred` / `window.centred` (centre, then one side: twice the
distance is the width).

## Click sequence
Each method commits at its last pick; the first pick must be on a wall.

## Typed values (VCB)
`w=` width, `h=` height, `*n` places n openings `s=` apart along the wall
(default spacing twice the width), in one undo step.

## Modifiers
Shared locks.

## Snaps / inference
The host is the wall under the first pick (ADR 0012 §8 host rule);
positions are measured along its location line from its start.

## Commands emitted
`create_opening` (several for `*n`, one undo step).

## Failures surfaced
Preview refusals: not on a wall, a curved wall, no width or no height.
Core: `ferro.opening.outside_host`, `too_small`, `too_tall`, `overlap`,
`curved_host`, `no_host`, `ferro.model.not_a_wall`.

## Preview / feedback
The opening(s) previewed while moving; the first of an array is shown.

## Never / pitfalls
- Straight, arc and NURBS walls host openings (position = station along the
  curve; ADR 0001 am. 1). `ferro.opening.curved_host` only where the curve is
  too tight for the cut (it bends inside the wall face); that opening is not cut.
- A closed (circular) wall: positions are taken modulo the curve length; an
  opening across the seam (the curve start) is one opening cut on both
  sides of it. No `outside_host` there; an opening as long as the wall (less
  1 mm) meets itself and fails with `ferro.opening.overlap`.
  The stored `position` is not normalised: `get_element` shows the value
  given (e.g. `-300` or `length + 300`); only the cut and the instance use
  it modulo the length.
- Do not invent a family format in the tool: M5-25 / M7-7.3 own it (ADR).

## Lessons
- Fixed defaults make every door look the same; users need sizes before
  anything else (catalog M6-11).

## Tests / acceptance
`doors_by_click_two_points_and_centre`,
`windows_by_two_points_set_the_sill_and_star_n_makes_an_array`.

## Gaps vs free-3D principle
1. No family or type choice: needs the packaged library (M7-7.3, M5-25, M6-11).
2. No temporary dimensions to nearest edges, no typed offset from a corner.
3. The preview shows only the first opening of an array.
4. Roof-hosted windows need a roof body.

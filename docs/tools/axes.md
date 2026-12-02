# Axes

Purpose: set the active view's axis frame (SketchUp *Axes*, ADR 0030 §8,
M7-24.10.2): red / green / blue inference, the arrow-key locks, Shift
locks, parallel / perpendicular inference, Rectangle and other shapes on a
plane, and Flip Along follow the frame's X, Y and normal instead of model
X / Y / Z. Team: drawing-tools. Shortcut: Shift+A (Ferro scheme); Massing ›
Tools, Tool Strip. Status: partial (the viewport still draws the model
axes).
Code: `ferro-snap/src/frame.rs`, `SnapSettings::frame`, `Axis::dir_in`;
`ferro-app/src/tools/axes.rs` (`ViewAxes`, `align_to_face`),
`tools/mod.rs` (`ToolKind::Axes`, `ToolCtx::frame`, `DrawPlane::aligned`).

## Input methods (Tab cycle)
*Origin, red, green* → *Align to face*.

## Click sequence
- Origin, red, green: click the origin, a point on the red axis, a point
  toward green (squared to red; blue = red × green). Green on the red line
  is refused with a message.
- Align to face: one click on a face (origin there, blue its normal, red the
  current red laid into the face) or on one of its edges (red along it).
- The frame is set at once ("Axes set for this view") and the tool ends.
- *Reset Axes* (registry `reset_axes`, Massing › Tools) puts the active view
  back on the model axes; disabled while it is on them.

## State
App state per view (`FerroApp::axes`, keyed by the active view; the
in-memory default 3D view too), never saved, never undone, like the draw
plane. Other views keep their own frame or the model axes.

## Commands emitted
None (view state). The shapes drawn after it emit their usual commands: a
Rectangle on a horizontal plane in a turned frame is `create_polygon` (its
sides along red and green), `create_rectangle` only on the model axes.

## Snapping to reference lines and points (same leaf)
`ReferenceLine`s snap as infinite lines ("On Reference Line", rank of an
edge; the line's direction becomes the parallel reference), `ReferencePoint`s
as points ("Reference Point", rank of an endpoint). Reference lines join the
intersection test with each other and with edges; a true 3D crossing snaps
to its exact point.

## Never / pitfalls
- Never read model X / Y / Z for an inference direction: use
  `Axis::dir_in(ctx.frame)` (snap, method planes, arrow locks, Flip Along).
- The ground (and a level's work plane) stays horizontal at the level's
  height under a tilted frame: a click in empty space lands on that plane,
  not on the frame's XY plane; draw on a face (or *Align to face*) for a
  tilted plane.
- The frame is not drawn yet: the grid and the red / green / blue lines in
  the viewport stay on the model axes (viewport-render follow-up). Reference
  lines are not drawn either (M7-24.10.3).

## Tests / acceptance
`cargo test -p ferro-snap frame` (30° frame inference and 5 km, reset,
picks and face frames, reference line / point snaps and crossings);
`cargo test -p ferro-app tools::` (`gap_tests::ux_axes_rotated_then_rectangle_aligns`,
`axes_align_to_face_and_refusals`, `flip_along_follows_the_axis_frame`,
`tools::axes::tests`); script `qa/ui/axes_frame.json` with
`python3 qa/ui/axes_frame.py --check <out>/empty.fro` (a turned rectangle,
then after Reset Axes an aligned one; the Line cursor "On Reference Line").

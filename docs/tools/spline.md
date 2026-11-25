# Model Line (lines, arcs, circles, curves)

Purpose: draw a `ModelCurve` (category `ModelLines`, ADR 0014 §4) in 3D:
a line or polyline, an arc, a circle, a curve through points or a
control-point curve.
Team: drawing-tools. Shortcut: CV (free code). Status: partial
(M7-7.11.10). Code: `tools/curves.rs` (`MODEL_CURVE`, the `build`
functions), `ToolKind::ModelCurve`, registry entry `model_curve`
(Architecture → Build, Massing → Curves). Command: `create_model_curve`
([ADR 0014 §7](../decisions/0014-curves-nurbs-and-curve-tools.md)).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today),
free 3D grammar [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md).

## Input methods (Tab order, `model_curve.*`)
1. `line` — Line / polyline: click points in 3D, finish (✓, double-click,
   empty Enter); a click on the first point closes it.
2. `arc_three_points` — start, end, a point the arc passes through.
3. `arc_center_ends` — centre, start (radius), end (direction only); the
   arc runs counter-clockwise seen from its plane's up side (+Z, else +Y,
   else +X), so clicking the end clockwise gives the long way round.
4. `arc_tangent` — click the end of a model line, then the arc's end: the
   arc leaves along the line's direction (straight ahead gives a line).
5. `circle_center_radius` — centre (on a face: in that face's plane, else
   horizontal), then a point on the circle.
6. `circle_three_points` — three points on the circle.
7. `interpolated` — curve through the clicked points (Rhino InterpCrv);
   closed by clicking the first point.
8. `control_points` — control-point curve (Rhino Curve).

A circle is stored as two half arcs (one closed chain). Tab keeps the
picks the next method accepts (a chain keeps all; a 3-pick method keeps 2).

## Options Bar
Method (combo), Degree (interpolated / control points, 1–11, default 3;
capped at points − 1), Chain.

## Typed values (VCB)
Lengths and points as every method tool (`3000`, `[x,y,z]`, `<dx,dy,dz>`,
`3000<45`); `d=5` sets the degree of this curve.

## Snaps / inference
Shared snap plus the curve kinds ([curve snaps](curve-snaps.md)); the last
pick is the anchor (tangent and perpendicular feet from it).

## Commands emitted
`create_model_curve {curves | through_points + degree (+ closed) |
control_points + degree (+ closed), level, host}`; `host` is the Form
being edited.

## Failures surfaced
In the preview / by the cursor: collinear arc points, a circle under 1 mm,
a tangent arc not started on a model line end; command failures
`ferro.geom.short_curve`, `ferro.geom.degenerate`,
`ferro.geom.loop_not_connected`.

## Preview / feedback
The command run on a copy: the curve shows as it will be; rubber band
through the picks.

## Tests
`cargo test -p ferro-app curves` (`four_points_in_3d_and_a_double_click_make_one_model_curve`,
`typed_degree_gives_a_degree_five_curve_through_the_points`,
`tab_keeps_the_picked_points`, arcs, circles, degenerate picks).

## Open
- Handle curve (Bezier handles) and helix methods; ellipse.
- Control-point editing on Tab and the Gumball (M7-7.11.12); grips today
  move chain vertices and NURBS control points (`ui/handles.rs`).

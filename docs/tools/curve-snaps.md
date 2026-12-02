# Curve snaps

Purpose: snap to model curves (ADR 0014 §8.6, M7-7.11.9).
Team: drawing-tools. Status: partial. Code: `ferro-snap` `curves.rs`
(`curve_points`, `anchor_points`), `SnapScene::add_curves`,
`screen_intersection` in `lib.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Kinds and rank (D-60: points before edges before directions)

| Rank | Kinds | Where |
|---|---|---|
| 0 | Endpoint, Origin, Intersection, Reference Point | chain ends and joints; where two edges or curves cross on screen |
| 1 | Midpoint, Center, Quadrant, Knot | length midpoint of each curve; arc centre; arc points along its plane's ±X / ±Y (only those on the arc); NURBS inner knots |
| 2 | Tangent, Perpendicular (foot) | from the anchor (the last pick) on the curve under the cursor |
| 3 | On Edge, On Reference Line | the display-preset segments of the curve (within 0.5 mm of it); a `ReferenceLine`, infinite |
| 4 | On Axis, Parallel, Perpendicular (to edge) | directions from the anchor, along the view's axis frame ([axes](axes.md)) |
| 5–6 | On Face, On Ground | |

Same rank: the nearer on screen wins; within 0.5 px the nearer the camera.

- **Intersection** is tested between the edges under the cursor (at most
  48), in screen space: true crossings and apparent ones (curves at
  different depths that cross in the view) both snap, to the point on the
  edge nearer the camera. Consecutive segments of one curve (sharing an
  end) are never an intersection. Form edges take part too.
- **Tangent** needs a planar curve with the anchor on its plane (within
  `VERTEX_TOL`); a line has none. **Perpendicular** foot works on lines,
  arcs and NURBS in 3D. Both pick the root nearest the hovered point; an
  anchor on the curve gives neither.

## Tests
`cargo test -p ferro-snap` (`curves::tests::*`, `tests/curve_scenarios.rs`:
each kind on a line, an arc and a NURBS curve; pixel tolerance edge; 5 km
from the origin). Budget: `benchmark_snap_on_one_thousand_curves`
(release, ignored) — 0.54 ms per query on 1 000 curves (48 000 edges),
target < 2 ms.

## Open
- Intersections of curves with faces; a knot snap on chain joints (they
  are endpoints today).

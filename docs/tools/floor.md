# Floor

Purpose: draw a `Floor` from an outline. Team: bim. Shortcut: SB. Status:
partial. Code: `ferro-app/src/tools.rs` (`ToolKind::Floor`), grips in
`ui/handles.rs`. Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: point chain on the active level plane. No Tab.

## Click sequence
- Each click adds a vertex; points are projected onto the level plane.
- Click within 10 px of the first point with ≥ 3 points → commit.
- Empty Enter → commit. Backspace pops a vertex.

## Typed values (VCB)
Edge length along the cursor direction from the last point.

## Modifiers
Shift / arrows lock the direction from the last point.

## Snaps / inference
Shared snap; anchor = last point. Snap z is discarded.

## Commands emitted
`create_floor`: points → `Point2(x, y)` (z dropped), `level` = active level,
`offset` = 0 always, `floor_type` None, no holes. Grips → `set_floor`.

## Failures surfaced
`ferro.geom.degenerate` (collinear), `ferro.geom.self_intersecting_profile`,
`ferro.geom.invalid_profile`, `ferro.model.not_a_level`, `ferro.model.wrong_type`.

## Preview / feedback
Preview from 3 points (cursor counts as one).

## Never / pitfalls
- Never drop z silently once 3D input lands: map it to `level` + `offset`.
- Do not add slope by hacking `offset`; `Floor` is flat `Point2` + offset.
  A sloped floor needs a model change (ADR).

## Lessons
- Double-click does **not** finish: the first click of the pair adds a
  point, then `double_click()` returns None. Finish logic must swallow it.

## Tests / acceptance
None at tool level; core `bim_tests`, `scenario_tests`. Needed: a test
driving `click`/`typed`/`preview` to a committed `create_floor`.

## Gaps vs free-3D principle
This is the owner's own example. Required:
1. **3D point-to-point**: click any snapped 3D point (a box top, a wall top).
2. **Elevation from points**: all z equal → `level` = highest level at or
   below z, `offset` = z − elevation. Non-coplanar → sloped floor or warn
   (ADR first).
3. Shift axis lock and arrows from the last point; VCB at any time,
   including before the first click and `a,b` for a rectangle.
4. Finish by ✓ next to the cursor, double-click, first point or Enter; the
   outline **closes automatically**.
5. Tab methods: point chain · rectangle (2 points) · polygon / circle ·
   pick walls (click inside a bounded room, Alt core/finish face) · pick a
   face · pick edges. Plus holes, arc edges, type picker.

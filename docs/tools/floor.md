# Floor

Purpose: draw a `Floor` from an outline. Team: drawing-tools. Shortcut: SB. Status:
partial. Code: `ferro-app/src/tools.rs` (`ToolKind::Floor`), grips in
`ui/handles.rs`. Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: point chain on the active level plane. No Tab.

## Click sequence
- Each click adds a vertex; points are projected onto the level plane.
- Click within 10 px of the first point with ≥ 3 points → commit.
- Empty Enter → commit. Backspace pops a vertex.

## Options Bar
Type (floor type or Default), Offset from level → `create_floor`
`floor_type` / `offset`. The command ends after one floor.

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
Target methods: [ADR 0012 §10](../decisions/0012-free-3d-drawing-grammar.md#10-floor-methods-tab-order)
(Tab order and keys), [catalog: Floor](../catalog/revit-elements.md#floors-ceilings-roofs-openings)
(the owner's own example). Tool-specific gaps:
1. Points are projected and z dropped; use the 3D point and infer `level` +
   `offset` from it (ADR 0012 §8). Today's behaviour becomes `floor.sketch`.
2. Planar but tilted points become the floor `slope` of ADR 0015 §5 (wave A,
   ADR 0012 §3); until then, and for non-coplanar points, warn with a
   `Failure`, never flatten silently.
3. No ✓ button, no double-click finish, no Tab (ADR 0012 §6, §7); holes, arc
   edges (ADR 0014) and the type picker are missing.
4. `floor.pick_walls` needs a bounded-area helper in `ferro-core` `algo`
   (core-geometry).

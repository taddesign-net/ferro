# Line

Purpose: draw edges that split a Form face or close into a new face. Team:
drawing-tools. Shortcut: L, LI. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Line`, `face_containing`, `close_chain`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: point chain. No Tab.

## Click sequence
- First click picks the plane. On a Form Endpoint/Midpoint/OnEdge the 2nd
  point decides it (`face_containing`): that face, or horizontal at start z.
- Each click adds a point on the plane (ignored if < 1 mm from the last).
- Within 10 px of the first point with ≥ 3 points → close.
- On a Form face, a point on the face boundary (1 mm) commits
  `imprint_face` (closed=false) at once.
- Empty Enter → `close_chain(false)`. Backspace pops a point.

## Options Bar
Chain: keep Line after a chain is finished (closed, split or Enter);
otherwise the command ends.

## Typed values (VCB)
Length along the cursor direction from the last point; error "move the
cursor to set a direction" when there is none.

## Modifiers
Shift / arrows lock from the last point.

## Snaps / inference
Shared snap, anchor = last point, then projected onto the plane.

## Commands emitted
On a face `imprint_face`; otherwise `create_polygon` (with `level` when the
plane is at the level).

## Failures surfaced
`ferro.geom.degenerate`, `short_curve`, `not_planar`,
`self_intersecting_profile`, `ferro.topo.not_found`, `ferro.model.not_a_form`.

## Preview / feedback
Rubber band only; `preview()` returns None (no live command preview).

## Never / pitfalls
- Off a face, an open chain of ≥ 3 points becomes a closed face on Enter;
  < 3 points creates nothing. Loose edges need wire bodies (M5-8.1/8.2);
  do not fake them with thin faces.

## Lessons
- Users expect SketchUp: lines in space, faces appear when a loop closes.
  Projection onto the first plane breaks that expectation.

## Tests / acceptance
None at tool level; core covers `imprint_face`, `create_polygon`.

## Gaps vs free-3D principle
1. **True 3D polylines**: vertical, sloped, any-direction segments (wire
   bodies, M5-8).
2. Plane inferred from the points; a face is created automatically when a
   coplanar loop closes.
3. Arrow keys pick the plane before the first click; VCB `[x,y,z]`,
   `<dx,dy,dz>`, length+angle at any time.
4. Base of the Rhino-grade curve set: arc segments in the chain, Tab to
   switch line / arc / curve per segment (M5-9).
5. Live preview through `preview()`.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Edge-to-edge line splits a face (Form, wall, floor) | works | `form2/f25b-line-piece-selected` |

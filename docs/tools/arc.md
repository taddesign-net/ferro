# Arc

Purpose: draw a 2-point arc (polyline) that splits a face or closes with its
chord. Team: drawing-tools. Shortcut: A. Status: partial. Code:
`ferro-app/src/tools/mod.rs` (`ToolKind::Arc`, `arc_plane`, `shape_cmd`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: SketchUp 2-point arc. No Tab.

## Click sequence
- Start, end, then bulge point.
- Starting on a Form edge defers the plane to the bulge point (`arc_plane`
  uses `face_containing`).
- Sampled into an even number of steps (≈ 7.5°) so the apex is a sample.

## Typed values (VCB)
**Parsed then silently ignored** (`typed()` falls into `_ => Ok(None)`):
a D-72 violation. Fix: chord length, then bulge, then `12s`.

## Modifiers
None; no anchor, no locks.

## Snaps / inference
Shared snap, projected onto the plane.

## Commands emitted
On a face `imprint_face` closed=false (ends should be on edges). Otherwise
arc + chord → closed face via `create_polygon` / `create_rectangle`.

## Failures surfaced
As [line](line.md).

## Preview / feedback
Live command preview once the bulge point moves.

## Never / pitfalls
- Never ignore typed input silently; show a failure instead.
- Polyline approximation only; do not build a curve type in the app (M5-9
  in core).

## Lessons
- Apex sampling is what keeps the bulge point on the arc; keep it even.

## Tests / acceptance
`arcs_pass_through_the_bulge_point` (geometry only). Needed: click
sequence, typed values, face split.

## Gaps vs free-3D principle
Weakest area versus the Rhino-grade curve goal.
1. Arc in any 3D plane from its points.
2. Tab methods: 2-point + bulge · centre-start-end · 3-point · tangent ·
   pie · arc segment inside Line / Wall / Floor chains.
3. Curve set (M5-9 first): NURBS, interpolated and control-point curves,
   fillet / chamfer, offset, blend, trim / extend, project / intersect.
4. VCB for every step.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Edge-to-edge arc splits a face (Form, wall, floor) | works | `form/f28-arc-piece-selected` |
| Arc stays one curve edge | missing: imprinted as a polyline | `extra/x28-arc-hover` |
| Arc variants by Tab (3-point, pie, centre) | missing: one method | `form/f26-arc-tab` |

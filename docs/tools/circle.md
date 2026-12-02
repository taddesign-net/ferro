# Circle

Purpose: draw a circular face (a polygon of segments) or imprint it. Team:
drawing-tools. Shortcut: C. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Circle`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: centre, radius. No Tab.

## Click sequence
- Click the centre (picks the plane).
- Click the radius point (≥ 1 mm, rounded to mm).

## Typed values (VCB)
Radius.

## Modifiers
None; no anchor, so no locks. Shift held on a face before the first pick freezes that
face's plane until released (ADR 0012 §3 rule 2).

## Snaps / inference
Shared snap, projected onto the plane.

## Commands emitted
`create_circle` with `normal` = plane normal, `element`/`face` on a Form
face (imprint), `level`. Segments always the default 24.

## Failures surfaced
`ferro.geom.short_curve`, `ferro.geom.degenerate`, `ferro.model.not_a_form`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- It is a 24-segment polygon, not a true circle (M5-9). Pulled, it makes a
  "smooth cylinder"; `Cylinder` faces are skipped by the M5-15.8
  self-intersection check: keep that in mind when changing push/pull.

## Lessons
- Segment count matters to users (SketchUp `24s`); add it with the VCB, not
  a settings dialog.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Plane from axis lock or 3D points (vertical circles in space).
2. Tab methods: centre-radius · 2-point (diameter) · 3-point · tangent to
   curves (Rhino).
3. VCB `24s` segments, radius at any time.
4. True circle geometry (M5-9).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Circle in a face | works | `form/f31-circle-top-face` |
| Segment count (`12s`) | missing: `segments: None` | `form/f31a-circle-tab` |

## Segment count (M7-24.10)
`Ns` (3 to 360) sets the segments of the next circles (`create_circle`
`segments`); the default stays 24. Test: `gap_tests::circle_takes_typed_segments`;
script `qa/ui/tool_gaps.json` (05).

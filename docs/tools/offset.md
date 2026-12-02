# Offset

Purpose: copy a Form face's outer loop inward, splitting the face. Team:
drawing-tools. Shortcut: F, OF. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Offset`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Click a **Form** face.
- Move inward: distance = 2D distance from the cursor to the outer loop
  (rounded to mm). Click commits.

## Options Bar
Distance (when on, one click on a face commits `offset_face` with it),
Multiple.

## Typed values (VCB)
Distance.

## Modifiers
None.

## Snaps / inference
Not used for the distance.

## Commands emitted
`offset_face` (inward only).

## Failures surfaced
`ferro.geom.offset_too_large`, `ferro.geom.short_curve`,
`ferro.topo.not_found`, `ferro.model.not_a_form`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- Holes are ignored when measuring the distance.
- Forms only; walls and floors change through parameters.

## Lessons
- Distance to the nearest edge, not to the face centre: see the test below.

## Tests / acceptance
`offset_distance_is_to_the_nearest_edge`; core scenario
(`offset_too_large`).

## Gaps vs free-3D principle
1. Outward offset (sign from the cursor side).
2. Tab methods: face loop · selected edges / chain · curve (Rhino offset
   curve, M5-9) · wall / floor outline (creates parallel walls, edits a
   floor boundary).
3. Distance from snap points; VCB at any time.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Offset a face | works | `form/f33-offset-top-face` |
| Offset edges | not run | — |

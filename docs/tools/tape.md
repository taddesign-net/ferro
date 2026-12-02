# Tape Measure

Purpose: measure the distance between two 3D points. Team: drawing-tools.
Shortcut: T. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Tape`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
Click A, click B → message: distance plus Δx / Δy / Δz in project units.

## Typed values (VCB)
**Parsed then ignored** (D-72 violation).

## Modifiers
None; no anchor, so no Shift or arrow locks.

## Snaps / inference
Shared snap, raw 3D (no plane projection).

## Commands emitted
None; the document does not change.

## Failures surfaced
None.

## Preview / feedback
Live measurement in the value box.

## Never / pitfalls
- Never mutate the document from a measurement except through a command
  (a future guide is `ReferenceLine` / `ReferencePoint`, created by command).

## Lessons
- Users use Tape to place guides more than to measure; without guides
  nothing can snap to offsets.

## Tests / acceptance
None.

## Gaps vs free-3D principle
1. Tab methods: measure · `ReferenceLine` (parallel offset from an edge) ·
   `ReferencePoint` (M6-1, ADR 0003), and snapping to them.
2. Typed length after measuring rescales the model or a Form (SketchUp).
3. `Dimension` placement is a separate tool (M6-2).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Guide lines / points, rescale | missing: measures only | `gaps/g-guide` |

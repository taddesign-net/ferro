# Scale

Purpose: scale Forms uniformly about a fixed point. Team: drawing-tools. Shortcut:
S, RE. Status: partial. Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Scale`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Fixed point (targets: **Forms only**).
- Reference point.
- Move: factor = |cursor − pivot| / |ref − pivot| (min 0.01), uniform.
  The click sets a ghost; a click, Enter or `FE` commits, Esc goes back a
  step; a typed factor commits at once (ADR 0017 amendment 2).
- Or press, drag and release (ADR 0030 §4): the press is the first pick
  (snapped where the button went down), the release the next one (the reference, then the angle or size) and it
  commits at once; only a ghost shows while held. A value typed while held
  is used at the release. Esc while held cancels this use and keeps the
  tool. A drag under egui's click tolerance stays a click.

## Typed values (VCB)
Factor (`2`, `0.5`).

## Modifiers
Shift / arrows lock from the reference.

## Snaps / inference
Shared snap, anchor = reference or pivot.

## Commands emitted
`scale_elements` with `factor`. Non-uniform `factors` only from the box-face
grips ([edit-handles](edit-handles.md)).

## Failures surfaced
`ferro.ops.invalid_scale`, `ferro.ops.not_scalable`, `ferro.model.not_a_form`.

## Preview / feedback
Live command preview; label shows the factor only.

## Never / pitfalls
- Never scale walls or floors: they change through parameters
  (`ferro.ops.not_scalable`).

## Lessons
- Non-uniform scaling exists only through the box-face grips; the tool and
  the grips must share one command path (`scale_elements`).

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Ctrl about centre; Shift non-uniform; typed `x,y,z` factors; typed target
   length (`3000mm` scales to that length).
2. Tab: uniform · one axis · two axes (SketchUp scale handles).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Scale a sub-selection | missing: element scale runs | `form/f19-scale-face-selected` |

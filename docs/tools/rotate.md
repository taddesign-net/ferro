# Rotate

Purpose: rotate elements about a vertical axis. Team: drawing-tools. Shortcut: Q,
RO. Status: partial. Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Rotate`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: pivot, reference, angle. No Tab.

## Click sequence
- Pivot (targets = selection or the element under the cursor, any element
  with geometry).
- Reference direction (≥ 1 mm).
- Angle: plan only (atan2 on XY), snaps to 15° within 1.5°. The click
  sets a ghost; a click, Enter or `FE` commits, Esc goes back a step; a
  typed angle commits at once (ADR 0017 amendment 2).
- Or press, drag and release (ADR 0030 §4): the press is the first pick
  (snapped where the button went down), the release the next one (the reference, then the angle or size) and it
  commits at once; only a ghost shows while held. A value typed while held
  is used at the release. Esc while held cancels this use and keeps the
  tool. A drag under egui's click tolerance stays a click.

## Options Bar
Angle (Enter in the field or *Rotate* applies it, needs a centre), Centre
at selection (on by default: with a selection the centre click is skipped,
`preset_pivot`), Multiple.

## Typed values (VCB)
Angle (`parse_angle`, degrees). Commits about the pivot even before a
reference is picked.

## Modifiers
Shift / arrows lock from the pivot / reference.

## Snaps / inference
Shared snap, anchor = reference or pivot.

## Commands emitted
`rotate_elements`, always about a vertical axis (MCP schema too).

## Failures surfaced
`ferro.model.pinned`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- `preview()` uses `self.pivot.expect("pivot")`: safe by invariant but an
  `expect` on an input path (AGENTS.md); replace with a match.

## Lessons
- Rotation in plan only surprises users rotating a Form on its side.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. 3D axis: protractor aligns to the face under the cursor; arrow keys pick
   the axis (SketchUp). Needs a `rotate_elements` axis parameter (spec).
2. Ctrl copy-rotate and `*n` polar array (see [array](array.md)).
3. Tab: rotate · rotate-copy · 3D axis by 2 points.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Rotate a sub-selection | missing: element rotate runs | `form/f18-rotate-face-selected` |

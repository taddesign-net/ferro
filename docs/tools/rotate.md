# Rotate

Purpose: rotate elements, or Form sub-elements in editing, about a vertical axis. Team: drawing-tools. Shortcut: Q,
RO. Status: partial. Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Rotate`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: pivot, reference, angle. No Tab.

## Click sequence
- Pivot (targets = selection or the element under the cursor, any element
  with geometry).
- In Form editing (or Element editing of a Direct element) the first
  click picks the sub-selection (or the vertex / edge / face under the
  cursor) and is the pivot; the rest is the same and runs
  `rotate_geometry` (M7-24.7.2). Bent faces fold (auto-fold); a fold
  that would cross itself is refused and its failure shown.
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
`rotate_elements`, always about a vertical axis; in editing
`rotate_geometry` (vertices / edges / faces, `axis` +Z).

## Failures surfaced
`ferro.model.pinned`; in editing `ferro.topo.self_intersecting` ("this edit
would make the solid cross itself"), `ferro.geom.degenerate`,
`ferro.ops.nothing_selected`.

## Preview / feedback
Live command preview.

## Never / pitfalls

## Lessons
- Rotation in plan only surprises users rotating a Form on its side.

## Tests / acceptance
`tools::tests::rotate_and_scale_act_on_the_picked_sub_elements_in_editing`;
`ux_rotate_and_scale_a_picked_face_in_editing` (`-- --ignored`: ghost,
typed 30° commits one `rotate_geometry`, a crossing fold is refused with
its message).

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
| Rotate a sub-selection | works (M7-24.7.2): `rotate_geometry` | `form/f18-rotate-face-selected` |

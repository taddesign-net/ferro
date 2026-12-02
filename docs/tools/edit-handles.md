# Edit handles

Purpose: handle button + radial menu and drag grips on a selected element
(ADR 0010 §7). Team: drawing-tools. Shortcut: none. Status: stub at `6c59d8f` (M7-4;
the M7 integration work fills it). Code: `ferro-app/src/ui/handles.rs`
(`edit_handles` returns `true` when a handle took the pointer).

## Input methods (Tab cycle)
Not a drawing tool; no Tab.

## Click sequence
- Handle button at the element's first corner → radial menu: Move, Copy,
  Rotate, Mirror (starts the Mirror tool), Delete, Pin / Unpin, plus category commands:
  floor *Add point on edge*, wall *Flip*, wall join per end, Form *Edit Form*.
- Grips (one selected element), drag and release:
  wall ends → `set_wall`; wall mid → `move_elements`; floor vertices and
  edge midpoints (inserts a vertex) → `set_floor`; Form bbox face arrows →
  `scale_elements` `factors`.

## Typed values (VCB)
A length typed while a grip is held goes to the value box (not
type-to-search): the grip moves that far along the dragged direction, the
ghost shows it, the release applies it. Esc while held drops it (M7-24.5).

## Modifiers
Esc cancels a drag.

## Snaps / inference
Grip points snap like a tool point.

## Commands emitted
One command on release (above).

## Failures surfaced
`ferro.model.pinned`, plus the command's own codes.

## Preview / feedback
Live preview of the command during the drag.

## Never / pitfalls
- Never mutate the document during the drag; preview only, commit once.
- Called after navigation, before snapping/tools; when it returns `true`
  the viewport ignores tool clicks this frame.

## Lessons
None yet.

## Tests / acceptance
`floor_and_form_drags_run_one_command_each`,
`face_scale_keeps_the_opposite_face` (13 tests in the M7 work).

## Gaps vs free-3D principle
Typed distance while dragging (VCB), Shift / arrow axis lock on grips,
grips for every element kind (wall top / base, opening size).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Shape handle on every planar face | missing: six FormFace box grips only | `form/f34-form-selected-handles` |
| Handle drag moves the face | missing: the top grip scales the Form (commits on release) | `form2/f35-handle-drag-top` |

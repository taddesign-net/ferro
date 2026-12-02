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
  edge midpoints (inserts a vertex) → `set_floor`; Form shape handles (one
  triangle per planar face, at its centroid, along its outward normal; only
  faces turned to the eye; not on facets of curved surfaces) →
  `move_geometry { faces: [f] }`, adjacent faces stretch (ADR 0030 §3).

## Typed values (VCB)
A length typed while a grip is held goes to the value box (not
type-to-search): the grip moves that far along the dragged direction, the
ghost shows it, the release applies it. Esc while held drops it (M7-24.5).

## Modifiers
Esc cancels a drag.

## Snaps / inference
Grip points snap like a tool point. A shape handle snaps like Push/Pull
(`tools::distance_along`): a point snap off the face's plane (a corner, edge or
midpoint of this or another element) sets the distance, and the label names it
("+1000 mm · Endpoint"); otherwise the pointer is projected on the normal line.
A typed value is exact. M7-24.8.1.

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
`polygon_centroid_of_square_l_shape_and_degenerate`; ui-run
`qa/ui/shape_handle_30.json` with `shape_handle_30.py --check` (30° face
dragged 200 mm: 6 faces, 19.2 m³). `distance_along_takes_point_snaps_off_the_face_plane`,
`ux_shape_handle_snaps_to_a_corner_of_another_element`, ui-run
`qa/ui/shape_handle_snap.json` with `shape_handle_snap.py --check` (top at 3000 mm).

## Gaps vs free-3D principle
Typed distance while dragging (VCB), Shift / arrow axis lock on grips,
grips for every element kind (wall top / base, opening size).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Shape handle on every planar face | done in M7-24.8 (was: six FormFace box grips only) | `form/f34-form-selected-handles` |
| Handle drag moves the face | done in M7-24.8: `move_geometry` on release (was: scaled the Form) | `form2/f35-handle-drag-top` |

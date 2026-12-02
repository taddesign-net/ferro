# Mirror

Purpose: mirror elements across a plane, optionally keeping the original.
Team: drawing-tools. Shortcut: MM (Revit), MI (AutoCAD alias, type-to-search). Status: partial (M7-7.1). Code:
`tools/mod.rs` `ToolKind::Mirror` (`mirror_axis`, `mirror_cmd`, `edge_at`),
Tool Strip, Ribbon (Modify), radial menu (`ui/handles.rs`). Command:
`mirror_elements` ([ADR 0017](../decisions/0017-mirror-and-align.md),
[04 §4.10](../foundation/04-operations.md)). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (today)
1. Pick axis (Options Bar *Axis: Pick*, the default): with elements
   selected, click an edge (on-edge snap) that is not vertical: mirror about
   the vertical plane through it (Revit MM). A click off an edge starts a
   drawn axis.
2. Draw axis (*Axis: Draw*): click two points; the plane is vertical through
   them (Revit DM). Edges are not picked, they only snap the points.

## Click sequence
Targets = selection; with nothing selected the first click picks the element
under it. Then the axis per method (the edge click or the second point):
the mirrored ghost shows and the original stays; a click anywhere or Enter
commits, Esc drops the axis (pick it again), a second Esc ends. The command
then ends (one-use, Revit); the prompt at the top of the viewport says what
to click next.

## Options Bar
Copy (always keeps the original, `copy: true`), Axis: Pick / Draw
(`ToolOptions::mirror_draw`).

## Typed values (VCB)
After the first axis point: the axis angle in degrees (`45`), Enter sets
the axis; Enter again (or a click) commits.

## Modifiers
Ctrl (or Alt) when the axis is set, or at the confirming click, keeps the
original (`copy: true`).

## Snaps / inference
Shared snap; the first axis point is the anchor (axis locks with Shift).

## Commands emitted
`mirror_elements {elements, axis: {start, end}, copy}`.

## Failures surfaced
`ferro.model.pinned`, `ferro.ops.invalid_mirror_plane`,
`ferro.ops.mirror_plane_not_vertical`, `ferro.model.not_movable`.

## Preview / feedback
A ghost preview of the mirrored result (the command run on a copy,
translucent accent, original in place) while hovering an edge or the
second point and while it waits for confirmation; the edge under the
cursor (*Pick axis*) and the set axis are highlighted with a thick accent
line; rubber band from the first axis point; the angle in the value box.

## Never / pitfalls
- Never emulate with `scale_elements` factor −1: walls must be reversed so
  their exterior stays on the mirrored side, hosted doors get
  `length − position`, joins swap. The command does it; the tool never does.

## Lessons
None yet.

## Tests / acceptance
`ferro-core` `mirror_align_tests` (exterior side, doors, joins, floors, Form
normals and ids, copy, pins, 0.005 / 0.01 / 0.02 mm axis, 30°, 5 km); app
`tools::tests::mirror_*`; headless `ux_mirror_shows_a_ghost_until_confirmed`
(no document change before Enter, Esc goes back to the axis).

## Gaps vs free-3D principle
No 3-point (any 3D plane) method in the app yet (the command takes `plane`);
no Tab cycle between methods; no datum (`Grid`, `ReferencePlane`) pick.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Flip Along red / green / blue | missing: axis edge or two points only | `gaps/g-flip` |

## Flip Along (M7-24.10)
*Flip Along Red / Green / Blue* (Massing › Edit; registry `flip_red`,
`flip_green`, `flip_blue`) mirror the selection about the plane through its
bounding-box centre across X, Y or Z in one `mirror_elements` step (walls
refuse a Z flip as Mirror does). Test: `gap_tests::flip_along_mirrors_about_the_selection_centre`;
script `qa/ui/tool_gaps.json` (06).

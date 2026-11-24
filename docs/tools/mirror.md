# Mirror (planned)

Purpose: mirror elements across a plane, optionally keeping the original.
Team: drawing-tools. Shortcut: MM / DM (free in the Revit scheme). Status:
planned (M7-7.1). Code: only `ui/tool_strip.rs` `MIRROR_PENDING` (disabled
button in Tool Strip, Ribbon and radial menu). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Before coding
ADR + core command `mirror_elements` + MCP tool of the same name (AGENTS.md;
`mirror` is a standard verb). No `ToolKind` until the command exists.

## Input methods (Tab cycle, proposed)
1. Pick axis: click an edge, wall, grid or `ReferencePlane` (Revit MM).
2. Draw axis: 2 points (Revit DM); vertical mirror plane through them.
3. 3 points: any 3D mirror plane.

## Click sequence (proposed)
Targets = selection, else the element under the first click. Then the axis
per method; commit on the last click.

## Typed values (VCB)
Angle of the drawn axis (`<45`).

## Modifiers
Ctrl keeps the original (copy). Shift / arrows lock the axis direction.

## Snaps / inference
Shared snap, anchor = first axis point; midpoint between two points.

## Commands emitted
`mirror_elements` (to be specified).

## Failures surfaced
`ferro.model.pinned`, `ferro.ops.nothing_selected`; new codes in the ADR.

## Preview / feedback
Ghost of the mirrored result, axis line.

## Never / pitfalls
- Mirroring flips handedness: walls must swap exterior side, openings hand
  and facing, faces keep outward normals. Specify in the ADR.
- Never emulate with `scale_elements` factor −1.

## Lessons
None yet.

## Tests / acceptance
Wall exterior side, door hand, Form normals, pinned refusal, copy.

## Gaps vs free-3D principle
All of it: any 3D plane, Tab cycle, VCB, Ctrl copy.

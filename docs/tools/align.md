# Align (planned)

Purpose: move elements so a picked edge / face lines up with a reference
(Revit Align). Team: drawing-tools. Shortcut: AL (free in the Revit scheme).
Status: planned (M7-7.2). Code: only `ui/tool_strip.rs` `ALIGN_PENDING`
(disabled button). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Before coding
ADR + core command `align_elements` + MCP tool of the same name. "Align" is
not yet a standard verb (05 §5.5): the ADR adds it to the glossary, or the
tool emits `move_elements` and no new command is needed. Decide first.

## Input methods (Tab cycle, proposed)
1. Reference, then target (Revit): click the reference edge / face /
   datum, then the target edge / face; the target element moves.
2. Multiple: Ctrl keeps the reference and aligns several targets.
3. Align to a point (centres, ends).

## Click sequence (proposed)
Reference → target → commit. Esc keeps the tool for the next pair.

## Typed values (VCB)
Offset from the reference (`50`).

## Modifiers
Ctrl multi-target; Alt picks the other face of a wall (finish vs core).

## Snaps / inference
Edges, faces, `Level`, `Grid`, `ReferencePlane` (D-60 datums).

## Commands emitted
`align_elements` or `move_elements` (per the ADR).

## Failures surfaced
`ferro.model.pinned`; "not parallel" code to be specified.

## Preview / feedback
Reference highlighted, dashed target line.

## Never / pitfalls
- Revit Align can lock (a constraint). Ferro has no constraints table yet;
  do not add a lock flag in the app.

## Lessons
None yet.

## Tests / acceptance
Parallel faces, non-parallel refusal, pinned refusal, wall face choice.

## Gaps vs free-3D principle
All of it: 3D references (any face orientation), Tab cycle, VCB offset.

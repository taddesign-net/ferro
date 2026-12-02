# Eraser

Purpose: delete the clicked element. Team: drawing-tools. Shortcut: E. Status:
partial. Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Eraser`). Shared
mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
Click an element → delete it.

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
`delete_elements` (one element). Delete / Backspace on a selection uses
`delete_selection` (same command).

## Failures surfaced
`ferro.model.pinned` (also deleting the host of a pinned door); warning
`ferro.model.reference_cleared`.

## Preview / feedback
No command preview (`preview()` returns None).

## Never / pitfalls
- Whole elements only. Do not delete faces by deleting the element.

## Lessons
- `erase_edges` / `erase_faces` exist as commands but no tool uses them,
  even in Form editing.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. In Form editing: erase edges / faces (`erase_edges`, `erase_faces`).
2. Drag to erase several; Shift hide; Ctrl soften / smooth (SketchUp).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Shift hide, Ctrl soften | missing | `gaps/g-soften` |

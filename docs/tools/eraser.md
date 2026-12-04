# Eraser

Purpose: delete what a click or drag passes over; on Form edges soften,
un-soften, hide or show them (ADR 0030 amendment 4 §5). Team: drawing-tools.
Shortcut: E. Status: partial. Code: `ferro-interaction/src/tools/eraser.rs`
(`EraseMode`, `Stroke`), `ferro-interaction/src/tools/mod.rs`
(`ToolKind::Eraser`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
Click, or press and drag (one stroke), over elements or edges. The tool stays
active after each stroke; Esc or Space goes back to Select.

## Typed values (VCB)
None.

## Modifiers
Read at the stroke's first pick.
- none: delete the elements.
- Ctrl (Cmd on macOS): soften the Form edges.
- Ctrl + Shift: un-soften them.
- Shift: hide the Form edges; on a hidden edge (only pickable while its Form
  is edited) show it again. The first edge decides hide or show for the stroke.

Edge modes touch Form edges only, one Form per stroke; other picks are skipped.

## Snaps / inference
The element or edge under the cursor. A hidden edge is a target only while its
Form is edited (`SnapScene::from_document_editing`, `Body::is_hidden`); among
edges within 0.5 mm the pick prefers one that is not hidden. Soft edges are
always targets.

## Commands emitted
One command per stroke, so one undo step: `delete_elements`,
`soften_edges {element, edges, soft}` or `hide_edges {element, edges, hidden}`.
A stroke that picked nothing sends nothing. Delete / Backspace on a selection
uses `delete_selection` (same command).

Edge actions on the edited Form (`ferro-app/src/tools/edge_editing.rs`; app-ui
wires their buttons and keys in M7-24.12.16): *Clean up*
(`merge_coplanar_faces`), *Make Faces* (`create_faces` over the picked edges,
or all), *Unhide edges* (`hide_edges hidden: false` over every hidden edge).

## Failures surfaced
`ferro.model.pinned` (also deleting the host of a pinned door); warning
`ferro.model.reference_cleared`; the edge commands' refusals.

## Preview / feedback
No command preview. Soft edges draw dashed in wireframe and editing, hidden
edges dashed in editing only (M7-24.12.4).

## Never / pitfalls
- Never one command per edge in a stroke: one stroke is one undo step.
- Never make a hidden edge a target outside editing: an invisible edge would
  catch clicks.
- ferro-snap does not depend on ferro-scene (ADR 0038 §2); the drawn pick rule
  (`ferro_scene::pick_edges`) and the snap rule agree by test
  (`eraser_snap_rule_agrees_with_the_drawn_pick_rule`).

## Lessons
- The Eraser must stay active (`stays_active`): otherwise the Esc that ends it
  also leaves editing and undoes the edit (M7-24.12.5, caught by
  `qa/ui/eraser_edges.json`).

## Tests / acceptance
`cargo test -p ferro-app eraser`; `cargo test -p ferro-snap --test edge_sets`;
`qa/ui/eraser_edges.json` (8 shots, one per modifier, the stroke and its
single undo, editing).

## Gaps vs free-3D principle
1. In Form editing: erase edges / faces (`erase_edges`, `erase_faces`).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Shift hide, Ctrl soften | missing | `gaps/g-soften` |

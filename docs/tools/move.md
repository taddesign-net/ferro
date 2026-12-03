# Move

Purpose: move, copy or stretch elements (or Form sub-elements) by a 3D
vector. Team: drawing-tools. Shortcut: M, MV. Status: ok. Code:
`ferro-app/src/tools/mod.rs` (`ToolKind::Move`, `start_paste`), `app.rs`
(copy array VCB). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
Move, copy (Ctrl), stretch (in Form editing), paste (Ctrl+V). No Tab.

## Click sequence
- First click = base (raw 3D snap point) and targets: the selection, else
  the element under the cursor; only elements with geometry.
- Second click = destination (≥ 1 mm): the result waits as a ghost
  preview, the original in place; a click, Enter or `FE` commits (Ctrl /
  Cmd at that click copies); Esc goes back to following the cursor
  (ADR 0017 amendment 2). A typed distance commits at once.
- In Form editing the first click picks the sub-selection (or the vertex /
  edge / face under the cursor) → stretch.
- Ctrl+V starts a Move-copy from a base (`start_paste`, always copies).
- Or press, drag and release (ADR 0030 §4): the press is the first pick
  (snapped where the button went down), the release the next one and it
  commits at once (no confirming click); only a ghost shows while held. A value typed while held
  is used at the release. Esc while held cancels this use and keeps the
  tool. A drag under egui's click tolerance stays a click.


## Options Bar
Copy (always `copy_elements`), Constrain (keep the vector's largest
component: X, Y or Z, `tools::constrained`), Multiple (stay in Move after a
placement; otherwise the command ends).

## Typed values (VCB)
Distance along base→cursor. After a copy: `5x`, `x5`, `*5` (n copies) or
`/5` (divide) undoes and reruns `copy_elements` with `count`.

## Modifiers
Ctrl/Cmd = copy. Shift / arrows lock the direction; ↑ Z works.

## Snaps / inference
Shared snap, raw 3D, anchor = base. Moving elements are excluded.

## Commands emitted
`move_elements`, `copy_elements`, `move_geometry`. Rotate and Scale take
the same editing pick and run `rotate_geometry` / `scale_geometry`
([rotate](rotate.md), [scale](scale.md); M7-24.7.2).

## Failures surfaced
`ferro.model.pinned`, `ferro.ops.invalid_count`, `ferro.ops.nothing_selected`,
`ferro.algo.collapse`, `ferro.geom.degenerate`, `ferro.geom.not_planar`
(faces stay flat), `ferro.topo.not_found`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- `ToolCtx.copy` doc says "Ctrl / Alt": stale. Copy is Ctrl/Cmd; Alt is
  navigation.
- Never move a pinned element by bypassing the transaction.

## Lessons
- Raw 3D points are why Move already feels free; other tools should copy
  this model, not the plane projection.

## Tests / acceptance
None at tool level; core covers the commands.

## Gaps vs free-3D principle
Closest to the principle already. Add: typed vector `[x,y,z]` /
`<dx,dy,dz>`; constrain along an edge or a face; amend the last distance or
array count after commit; Tab: move · copy · stretch.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Move a face / an edge in editing | works | `form/f16-move-top-face-500` |
| Move a vertex (bends a face) | partly: refused, no auto-fold | `form/f13-move-vertex-z-lock-ghost` |
| Arrow locks; ↓ parallel to edge | works | `form/f17-arrow-down-edge-lock` |
| Column sub-element | missing: moves the whole column | `column/c06-move-edge-z-500` |
| Drag commits on release | missing: click-move-click only | `wall/w07-move-element-ghost` |

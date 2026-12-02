# Push/Pull

Purpose: extrude a face, or edit a BIM element's size by its face. Team:
drawing-tools. Shortcut: P. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::PushPull`, `pp_distance`, `last_push`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Click a face of any element with geometry (`hover_face`).
- Move: distance = closest point on the face-normal line to the **cursor
  ray**. Click commits if |d| ≥ 1 mm and stores `last_push`.
- Double-click a face repeats `last_push` (SketchUp).

## Typed values (VCB)
Distance (also sets `last_push`).

## Modifiers
None. Locks have no effect (ray-based).

## Snaps / inference
None: the distance ignores snap points.

## Commands emitted
`push_pull_face` on Forms. On walls / floors / doors / windows it edits
parameters: top → height, end → length, side → moves the wall, opening
edges → size.

## Failures surfaced
`ferro.algo.zero_distance`, `ferro.algo.collapse`,
`ferro.topo.self_intersecting`, `ferro.model.not_movable`,
`ferro.ops.unsupported_push_pull`, `ferro.opening.no_host`,
`ferro.geom.short_curve`, `ferro.model.pinned`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- The draw gate disables it in strip/ribbon when something is selected.
- Two coplanar faces split by an imprinted line stay two faces (M5-15.7).
- A fold through a face sharing a vertex is not caught (M5-15.8).

## Lessons
- Users push "up to that corner": a ray-only distance cannot do it. Read
  the snap point.

## Tests / acceptance
Core `stress_tests` (0°/30°/45°, 5 km, pocket back to flush, pocket deeper
than the box), `fuzz_tests`. None at tool level.

## Gaps vs free-3D principle
1. Distance from the **snap point** projected on the normal: push to a
   vertex height, an edge, a face, a level.
2. Ctrl keeps the start face (new face stacked); Tab: normal · along an
   axis lock · free direction (extrude along a picked edge).
3. Arrow / Shift locks honoured.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Click-move-click, typed distance | works | `form/f22-push-pull-typed-500` |
| First click on a wall / floor converts to Direct (M7-19.4) | works | `wall/w03-push-pull-300` |
| Column | missing: "not supported: element kind" | `column/c03-push-pull-300` |
| Press, drag, release | missing: ignored | `form/f20-push-pull-drag-released` |
| Ctrl new starting face | missing | `form/f24-push-pull-ctrl` |
| Double-click repeats | missing in use: the tool returns to Modify after a commit | `form2/f23-double-click-repeat-tool-active` |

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
- Or press, drag and release (ADR 0030 §4): the press is the first pick
  (snapped where the button went down), the release the next one and it
  commits at once; only a ghost shows while held. A value typed while held
  is used at the release. Esc while held cancels this use and keeps the
  tool. A drag under egui's click tolerance stays a click.
- The tool stays active after a commit; Esc or Space goes back to Select
  (ADR 0030 amendment 1 §2).

## Typed values (VCB)
Distance (also sets `last_push`). It follows the ghost's current direction,
as in SketchUp (M7-24.5.6): `300` while the ghost pushes in pushes in
300 mm, while it pulls out pulls out 300 mm; a leading `-` flips it. With no
ghost yet (the cursor still on the face, or less than 1 mm in) it pulls out,
as before. Typed right after a push, it amends it: undone and pushed again
by that distance as one step (ADR 0012 §5), in the committed push's
direction wherever the cursor is now; not after an undo or another step.

## Modifiers
None. Locks have no effect (ray-based).

## Snaps / inference
A point snap off the face's plane (a corner, edge or point of another
element) sets the distance: push up to it. Points in the face's own plane
are ignored (they would give 0); then the cursor ray decides.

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
than the box), `fuzz_tests`. Tool level: `cargo test -p ferro-app push_pull`
(typed distance vs ghost direction, 0°/30°/45°, 5 km) and
`cargo test -p ferro-interaction push_pull` (harness: inward / outward /
`-` / no ghost / under 1 mm / a push through the box rolls back; the amend
keeps the committed direction).

## Gaps vs free-3D principle
1. ~~Distance from the snap point~~ (M7-24.5); still to come: a face or a
   level as the target.
2. ~~Ctrl keeps the start face~~ (M7-24.5, below); Tab: normal · along an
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

## Ctrl: new starting face (M7-24.5)
- Each Ctrl press (Cmd on macOS) while Push/Pull runs toggles *new starting
  face*; the prompt shows `Ctrl: new starting face (on)` / `(off)`. It holds
  for the tool session (Esc keeps it; choosing the tool again resets it), so
  Ctrl pressed with the drag turns it on for that push and the next ones.
- On, every commit (release, click, typed value, double-click repeat) sends
  `push_pull_face` with `new_start_face: true`: the face's boundary stays as
  a ring and four new sides are added, never a stretch (core M7-24.5.1). On a
  parametric wall the command refuses (`ferro.model.wrong_type`); a side
  running into a coplanar neighbour is spliced into it by core (M7-24.5.4).
- A key pressed while Ctrl is held (a shortcut: Ctrl+Z, Cmd+Z, Cmd+C)
  cancels that press's toggle; Ctrl held through a drag still toggles.
- A value typed while the drag is held moves the ghost to that value
  before the release commits it (ADR 0030 §4).
- Tests: `tools::tests::ctrl_presses_toggle_push_pull_new_start_and_cancel_keeps_it`,
  `ux_ctrl_toggles_a_new_starting_face_for_push_pull` (ignored); script
  `qa/ui/push_pull_new_start.json` (PASS, 57 steps: Ctrl+click on a 3 m
  box top, prompt "(on)", typed 500 adds a ring; Ctrl+click again "(off)",
  typed 300 stretches; `python3 qa/ui/push_pull_new_start.py --check
  <out>/empty.fro` fails unless the saved model has 10 faces and its top at
  2800 mm);
  `qa/ui/push_pull_undo_and_typed_ghost.json` (PASS, 50 steps: drag, type
  100, the ghost follows; Cmd+Z then a plain pull 300 keeps 6 faces, 3 × 3 ×
  2.3 m in the saved model).

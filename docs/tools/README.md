# Tool briefs

One brief per app tool: what it does, what to avoid, what is missing. Read the
brief and the shared mechanics below before touching a tool. Facts are as of
commit `6c59d8f`; update the brief in the same PR as the code.

Rules that bind every tool live elsewhere; a brief links, never repeats:
D-60 (inference) and D-72 (tool contract) in
[`foundation/README.md`](../foundation/README.md), commands in
[`04-operations.md`](../foundation/04-operations.md), terms in
[`05-naming-conventions.md`](../foundation/05-naming-conventions.md), UI in
[ADR 0010](../decisions/0010-workspace-ui.md). Owner teams: [`docs/teams/`](../teams/README.md).

## Index

Status: **ok** works, **partial** works with known gaps, **stub** code
skeleton only, **planned** nothing yet.

| Tool | Brief | Team | Shortcut | Status |
|---|---|---|---|---|
| Select (idle) | [select](select.md) | drawing-tools | Space, Esc | partial |
| Line | [line](line.md) | drawing-tools | L, LI | partial |
| Rectangle | [rectangle](rectangle.md) | drawing-tools | R | partial |
| Circle | [circle](circle.md) | drawing-tools | C | partial |
| Arc | [arc](arc.md) | drawing-tools | A | partial |
| Polygon | [polygon](polygon.md) | drawing-tools | G | partial |
| Push/Pull | [push-pull](push-pull.md) | drawing-tools | P | partial |
| Offset | [offset](offset.md) | drawing-tools | F, OF | partial |
| Move | [move](move.md) | drawing-tools | M, MV | ok |
| Rotate | [rotate](rotate.md) | drawing-tools | Q, RO | partial |
| Scale | [scale](scale.md) | drawing-tools | S, RE | partial |
| Eraser | [eraser](eraser.md) | drawing-tools | E | partial |
| Paint | [paint](paint.md) | drawing-tools | B, PT | partial |
| Tape Measure | [tape](tape.md) | drawing-tools | T | partial |
| Section Plane | [section](section.md) | drawing-tools | J | partial |
| Wall | [wall](wall.md) | drawing-tools | WA | partial |
| Floor | [floor](floor.md) | drawing-tools | SB | partial |
| Door / Window | [door-window](door-window.md) | drawing-tools | DR / WN | partial |
| Subtract / Unite / Intersect | [solid-booleans](solid-booleans.md) | drawing-tools | SU / UN / IN | ok |
| Cut Geometry | [cut-geometry](cut-geometry.md) | drawing-tools | CG | ok |
| Join / Unjoin / Switch Join Order | [join-geometry](join-geometry.md) | drawing-tools | JG / UJ / SJ | ok |
| Mirror | [mirror](mirror.md) | drawing-tools | MM | partial |
| Align | [align](align.md) | drawing-tools | AL | partial |
| Array | [array](array.md) | drawing-tools | AR (free) | planned |
| View Cube | [view-cube](view-cube.md) | viewport-render | — | stub |
| Edit handles | [edit-handles](edit-handles.md) | drawing-tools | — | stub |
| Type editing | [type-editing](type-editing.md) | app-ui | double-click | stub |

## Target: free 3D drawing

The target input grammar (3D points, Shift / arrow locks, VCB at any time, ✓ /
double-click finish, auto-close, Tab methods, level and host inference) has one
spec: [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md) (D-72 amended),
summarised in [catalog § grammar](../catalog/revit-elements.md#free-3d-drawing-grammar).
A tool declares its methods as a `DrawingMethod` table (ADR 0012 §2).
Each element's target methods are its catalog row (walls and floors: ADR 0012 §9 / §10). A brief's last section lists
only that tool's gaps and links the row; it never re-lists the methods.

## Shared mechanics (every tool, today)

- **Code:** `ferro-app/src/tools.rs` (`ToolKind`, `ToolState`: `click`,
  `typed`, `preview`, `hint`, `prompt`; `ToolOption`, `ToolOptions`),
  `ui/viewport.rs` (snap, locks, dispatch, double-click, prompt),
  `app.rs` (`shortcuts()`, `apply_vcb()`, `run()`, `set_tool`,
  `end_command`, `command_finished`), `ui/options_bar.rs`,
  `ui/command_search.rs`, `keymap.rs`, `ui/tool_strip.rs`, `ui/ribbon.rs`,
  `ferro-snap/src/lib.rs`.
- **Command lifecycle** (ADR 0010 amendment §6): no command running = the
  idle selection (`ToolKind::Select`, labelled *Modify*). A command ends
  after one finished use (`command_finished` after a successful commit, a
  section or a tape result) unless its *Chain* / *Multiple* option is
  ticked (`ToolKind::repeats`). Esc, right-click → *Cancel*, the Options
  Bar's *Cancel* and the Ribbon's *Modify* call `end_command`; a second
  Esc clears the selection.
- **Options Bar:** a tool declares its controls in `ToolKind::options()`;
  the values live in `FerroApp::tool_options` (kept between commands) and
  are copied into `ToolState::opts`. The command reads `opts` when it
  builds its command (`wall_type`, `height`, `location_line`, lateral
  `offset_polyline`, `floor_type`, floor offset, Move copy / constrain,
  Rotate centre / angle, Offset distance, Mirror copy / pick or draw
  axis, Align multiple). Adding a tool option = a
  `ToolOption` variant, its control in `options_bar.rs`, its use in the
  tool.
- **Prompt:** `ToolState::prompt()` (the hint plus the keys that apply)
  is drawn at the top of the viewport while a command runs; the status bar
  shows messages.
- **Dimming:** while a command runs, other Ribbon buttons, Quick Access
  (except Undo), other Tool Strip buttons and the Properties / Type /
  Project Browser / Materials panels are disabled (`options_bar::Dimmed`).
- **Contract:** each frame `preview()` builds an `AnyCommand`, `preview_here`
  runs it on a copy; a failure shows its text. Commit = one command through
  `FerroApp::run` (accepts open proposals first; held while a script runs).
  Esc → `cancel()` (keeps `last_push`). Backspace: VCB char, then last chain
  point, then deletes the selection.
- **Work plane** (`pick_plane`, glossary `WorkPlane`): the first click fixes it. Form face (non-BIM
  tools) → that face, imprinted; horizontal face of another element →
  horizontal at that z; Ground → active level (or snap z). **BIM tools always
  use the active level plane.** `on_plane()` projects later points onto it.
  Only Move, Rotate, Scale, Mirror, Align and Tape use raw 3D points. This is
  the main blocker for free 3D; the target is ADR 0012 §3 (inferred `DrawPlane`).
- **Snap** (`ferro_snap::snap`): Endpoint/Origin > Midpoint > OnEdge >
  OnAxis / Parallel / Perpendicular (Perpendicular = ref × Z) > OnFace >
  Ground; 10 px; occluded points hidden; nearer wins on the same pixel. An
  anchor exists only for chain tools, the Move base and the Rotate/Scale
  pivot. Missing: intersection, centre/quadrant/tangent, `ReferenceLine`
  (M6-1), datums (D-60), hover tracking, grid snap (M5-10.6 open).
- **Locks:** Shift with an anchor freezes the inferred direction; → X, ← Y,
  ↑ Z, ↓ releases (SketchUp: ↓ = parallel). Released after a click. Tools
  that read `ctx.ray` (Push/Pull, Section) ignore locks.
- **VCB:** captured while a command runs or after a Move-copy (`5x`,
  `x5`, `*5`, `/5`). Enter → `apply_vcb` → `ToolState::typed`. Lengths in
  project units (`units::parse_lengths`, `4000,3000`); angles
  `parse_angle`. Empty Enter ends a chain. Digits, and anything typed
  after a digit (`4m`), go to the VCB; a letter typed with an empty VCB
  opens type-to-search instead. Missing: `[x,y,z]` / `<dx,dy,dz>`,
  length+angle, amend after commit, segment count `12s`.
- **Type-to-search:** with no text field focused a letter opens the list
  (`command_search::handle_keys`); one catalogue (`catalogue()`) serves it
  and the Ctrl+K palette. Keymap single letters are listed first and run
  with Enter / Space; a two-letter Revit code typed within 0.8 s runs at
  once unless another command's name starts with it.
- **Modifiers:** Shift = select toggle and lock; Ctrl/Cmd = copy (Move);
  Alt + click is navigation, ignored by tools. **No Tab** yet; chains have
  *Finish* in the Options Bar and the right-click menu. Double-click edits
  the element under the cursor when no command runs (Form / Type /
  element editing) and repeats the last distance in Push/Pull.
- **Draw gate:** strip and ribbon disable Line … Push/Pull unless nothing is
  selected or a Form is edited; keyboard `set_tool` bypasses it (bug).
- **Phases / options / pins:** `run()` gives new elements the view phase;
  inside a design option commands run in the option layer; pins are refused
  by the transaction (`ferro.model.pinned`), never checked in the tool.
- **Tests:** tool state machines are almost untested (6 unit tests in
  `tools.rs`). Snap: 13 scenarios in `ferro-snap/tests/scenarios.rs`.
  Commands: core `scenario_tests`, `stress_tests`, `fuzz_tests`.

## Brief template

Copy it; keep 30-60 lines; link to shared mechanics, never repeat them.
Write "none" rather than dropping a section.

```markdown
# <Tool>

Purpose: <one line>. Team: <team>. Shortcut: <keys>. Status: <status>.
Code: <files>.

## Input methods (Tab cycle)
## Click sequence
## Typed values (VCB)
## Modifiers
## Snaps / inference
## Commands emitted
## Failures surfaced
## Preview / feedback
## Never / pitfalls
## Lessons
## Tests / acceptance
## Gaps vs free-3D principle
```

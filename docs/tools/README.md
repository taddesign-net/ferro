# Tool briefs

One brief per app tool: what it does, what to avoid, what is missing. Read the
brief and the shared mechanics below before touching a tool. Facts are as of
commit `6c59d8f`; update the brief in the same PR as the code.

Rules that bind every tool live elsewhere; a brief links, never repeats:
D-60 (inference) and D-72 (tool contract) in
[`foundation/README.md`](../foundation/README.md), commands in
[`04-operations.md`](../foundation/04-operations.md), terms in
[`05-naming-conventions.md`](../foundation/05-naming-conventions.md), UI in
[ADR 0010](../decisions/0010-workspace-ui.md). Owner teams: [`docs/teams/`](../teams/).

## Index

Status: **ok** works, **partial** works with known gaps, **stub** code
skeleton only, **planned** nothing yet.

| Tool | Brief | Team | Shortcut | Status |
|---|---|---|---|---|
| Select | [select](select.md) | modify | Space | partial |
| Line | [line](line.md) | drawing | L, LI | partial |
| Rectangle | [rectangle](rectangle.md) | drawing | R | partial |
| Circle | [circle](circle.md) | drawing | C | partial |
| Arc | [arc](arc.md) | drawing | A | partial |
| Polygon | [polygon](polygon.md) | drawing | G | partial |
| Push/Pull | [push-pull](push-pull.md) | drawing | P | partial |
| Offset | [offset](offset.md) | drawing | F, OF | partial |
| Move | [move](move.md) | modify | M, MV | ok |
| Rotate | [rotate](rotate.md) | modify | Q, RO | partial |
| Scale | [scale](scale.md) | modify | S, RE | partial |
| Eraser | [eraser](eraser.md) | modify | E | partial |
| Paint | [paint](paint.md) | modify | B, PT | partial |
| Tape Measure | [tape](tape.md) | drawing | T | partial |
| Section Plane | [section](section.md) | drawing | J | partial |
| Wall | [wall](wall.md) | bim | WA | partial |
| Floor | [floor](floor.md) | bim | SB | partial |
| Door / Window | [door-window](door-window.md) | bim | DR / WN | partial |
| Subtract / Unite / Intersect | [solid-booleans](solid-booleans.md) | modify | SU / UN / IN | ok |
| Cut Geometry | [cut-geometry](cut-geometry.md) | modify | CG | ok |
| Join / Unjoin / Switch Join Order | [join-geometry](join-geometry.md) | modify | JG / UJ / SJ | ok |
| Mirror | [mirror](mirror.md) | modify | MM (free) | planned |
| Align | [align](align.md) | modify | AL (free) | planned |
| Array | [array](array.md) | modify | AR (free) | planned |
| View Cube | [view-cube](view-cube.md) | ui | — | stub |
| Edit handles | [edit-handles](edit-handles.md) | ui | — | stub |
| Type editing | [type-editing](type-editing.md) | ui | double-click | stub |

## Free-3D principle (owner)

Clone every Revit element and its creation methods, but SketchUp-free:
every click is a snapped **3D point**; Shift / arrows lock an axis; typing
fills the VCB at any time; a ✓ next to the cursor, double-click, clicking the
first point or empty Enter finishes; loops close automatically; elevation and
plane come from the points; **Tab cycles the tool's methods** and keeps the
points the next method can use. Curves aim at the Rhino toolset. Loadable
families come as a packaged library: place and draw at once. Each brief's
last section says what this means for that tool.

## Shared mechanics (every tool, today)

- **Code:** `ferro-app/src/tools.rs` (`ToolKind`, `ToolState`: `click`,
  `typed`, `preview`, hint), `ui/viewport.rs` (snap, locks, dispatch,
  double-click), `app.rs` (`shortcuts()`, `apply_vcb()`, `run()`),
  `keymap.rs`, `ui/tool_strip.rs`, `ui/ribbon.rs`, `ferro-snap/src/lib.rs`.
- **Contract:** each frame `preview()` builds an `AnyCommand`, `preview_here`
  runs it on a copy; a failure shows its text. Commit = one command through
  `FerroApp::run` (accepts open proposals first; held while a script runs).
  Esc → `cancel()` (keeps `last_push`). Backspace: VCB char, then last chain
  point, then deletes the selection.
- **Draw plane** (`pick_plane`): the first click fixes it. Form face (non-BIM
  tools) → that face, imprinted; horizontal face of another element →
  horizontal at that z; Ground → active level (or snap z). **BIM tools always
  use the active level plane.** `on_plane()` projects later points onto it.
  Only Move, Rotate, Scale and Tape use raw 3D points. This is the main
  blocker for free 3D; changing it needs an ADR (`WorkPlane`).
- **Snap** (`ferro_snap::snap`): Endpoint/Origin > Midpoint > OnEdge >
  OnAxis / Parallel / Perpendicular (Perpendicular = ref × Z) > OnFace >
  Ground; 10 px; occluded points hidden; nearer wins on the same pixel. An
  anchor exists only for chain tools, the Move base and the Rotate/Scale
  pivot. Missing: intersection, centre/quadrant/tangent, `ReferenceLine`
  (M6-1), datums (D-60), hover tracking, grid snap (M5-10.6 open).
- **Locks:** Shift with an anchor freezes the inferred direction; → X, ← Y,
  ↑ Z, ↓ releases (SketchUp: ↓ = parallel). Released after a click. Tools
  that read `ctx.ray` (Push/Pull, Section) ignore locks.
- **VCB:** captured only while `tool.is_active()` (after the first pick) or
  after a Move-copy (`5x`, `x5`, `*5`, `/5`). Enter → `apply_vcb` →
  `ToolState::typed`. Lengths in project units (`units::parse_lengths`,
  `4000,3000`); angles `parse_angle`. Empty Enter ends a chain. While a tool
  is active every letter goes to the VCB (no tool switch until Esc).
  Missing: typing before the first click, `[x,y,z]` / `<dx,dy,dz>`,
  length+angle, amend after commit, segment count `12s`.
- **Modifiers:** Shift = select toggle and lock; Ctrl/Cmd = copy (Move);
  Alt + click is navigation, ignored by tools. **No Tab, no ✓ button**;
  double-click acts only in Select and Push/Pull.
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

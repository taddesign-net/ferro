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
| Freehand | [freehand](freehand.md) | drawing-tools | Shift+F | ok |
| Push/Pull | [push-pull](push-pull.md) | drawing-tools | P | partial |
| Offset | [offset](offset.md) | drawing-tools | F, OF | partial |
| Move | [move](move.md) | drawing-tools | M, MV | ok |
| Rotate | [rotate](rotate.md) | drawing-tools | Q, RO | partial |
| Scale | [scale](scale.md) | drawing-tools | S, RE | partial |
| Eraser | [eraser](eraser.md) | drawing-tools | E | partial |
| Paint | [paint](paint.md) | drawing-tools | B, PT | partial |
| Tape Measure | [tape](tape.md) | drawing-tools | T | partial |
| Protractor | [protractor](protractor.md) | drawing-tools | Shift+T | ok |
| Axes | [axes](axes.md) | drawing-tools | Shift+A | partial |
| Section Plane | [section](section.md) | drawing-tools | J | partial |
| Wall | [wall](wall.md) | drawing-tools | WA | partial |
| Floor | [floor](floor.md) | drawing-tools | SB | partial |
| Door / Window | [door-window](door-window.md) | drawing-tools | DR / WN | partial |
| Level | [level](level.md) | drawing-tools | LV | partial |
| Column | [column](column.md) | drawing-tools | CL | partial |
| Beam | [beam](beam.md) | drawing-tools | BM | partial |
| Grid | [grid](grid.md) | drawing-tools | GR | partial |
| Reference Plane | [reference-plane](reference-plane.md) | drawing-tools | RP | partial |
| Set Work Plane | [work-plane](work-plane.md) | drawing-tools | WP | partial |
| Roof | [roof](roof.md) | drawing-tools | RF | partial |
| Ceiling | [ceiling](ceiling.md) | drawing-tools | CE | partial |
| Stair | [stair](stair.md) | drawing-tools | ST | partial |
| Railing | [railing](railing.md) | drawing-tools | RA | partial |
| Room | [room](room.md) | drawing-tools | RM | partial |
| Text | [text-note](text-note.md) | drawing-tools | TX | methods 1–4 |
| Dimension | [dimension](dimension.md) | drawing-tools | DM | partial |
| Tag | [tag](tag.md) | drawing-tools | TG | partial |
| Pipe / Flex Pipe | [pipe](pipe.md) | drawing-tools | PI / FP | partial |
| Duct / Flex Duct | [duct](duct.md) | drawing-tools | DT / FD | partial |
| Cable Tray | [cable-tray](cable-tray.md) | drawing-tools | CT | partial |
| Conduit | [conduit](conduit.md) | drawing-tools | CN | partial |
| Subtract / Unite / Intersect | [solid-booleans](solid-booleans.md) | drawing-tools | SU / UN / IN | ok |
| Cut Geometry | [cut-geometry](cut-geometry.md) | drawing-tools | CG | ok |
| Join / Unjoin / Switch Join Order | [join-geometry](join-geometry.md) | drawing-tools | JG / UJ / SJ | ok |
| Mirror | [mirror](mirror.md) | drawing-tools | MM | partial |
| Align | [align](align.md) | drawing-tools | AL | partial |
| Array | [array](array.md) | drawing-tools | AR (free) | planned |
| Model Line | [spline](spline.md) | drawing-tools | CV (free) | partial |
| Curve edits (Trim … Divide) | [curve-edit](curve-edit.md) | drawing-tools | TR, SL, EX, MG, FI, CH, BL, OC, RB, DV | partial |
| Curve snaps | [curve-snaps](curve-snaps.md) | drawing-tools | — | partial |
| View Cube | [view-cube](view-cube.md) | viewport-render | — | stub |
| Zoom Window, Previous, Position Camera, Walk, Look Around | [camera-tools](camera-tools.md) | viewport-render | ZR, ZP | partial |
| Edit handles | [edit-handles](edit-handles.md) | drawing-tools | — | stub |
| Type editing | [type-editing](type-editing.md) | app-ui | double-click | stub |

## Target: free 3D drawing

The target input grammar (3D points, Shift / arrow locks, VCB at any time, ✓ /
double-click finish, auto-close, Tab methods, level and host inference) has one
spec: [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md) (D-72 amended),
summarised in [catalog § grammar](../catalog/revit-elements.md#free-3d-drawing-grammar).
A tool declares its methods as a `DrawingMethod` table (ADR 0012 §2) in
`ferro-app/src/tools/elements.rs`; the shared engine (Tab, picks, inferred
`DrawPlane`, Planar mode, finish, VCB) is `tools/method.rs`, and its pure
helpers are `ferro_snap::{draw_plane, level_infer, vcb}`. Done for Wall,
Floor, Level, Column, Beam, Grid, Reference Plane, Roof, Ceiling, Stair,
Railing, Room, Text, Dimension and the MEP tools (`tools/mep.rs`); the Form tools (Line … Polygon) still
use the older one-plane state machine below.
Each element's target methods are its catalog row (walls and floors: ADR 0012 §9 / §10). A brief's last section lists
only that tool's gaps and links the row; it never re-lists the methods.

## Shared mechanics (every tool, today)

- **Code:** `ferro-app/src/tools/` (`mod.rs`: `ToolKind`, `ToolState`:
  `click`, `typed`, `preview`, `hint`, `prompt`; `ToolOption`,
  `ToolOptions`; `method.rs` and `elements.rs`: drawing methods;
  `geometry.rs`, `draw_plane.rs`, `solid.rs`: helpers),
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
  Esc clears the selection. Ending a Tool Strip drawing tool outside
  editing also drops the selection its commits made, so one Esc after a
  commit is enough to start a drawing tool again (they start only with
  nothing selected; M7-24.24). A Ribbon or Tool Strip click on the running
  tool's own button restarts it at its first pick (`restart_tool`); it
  never ends it.
- **Finish / Cancel** (ADR 0012 amendment 2): Finish (`FE`, the Ribbon's
  *Mode* group, the Options Bar's *Finish*; `FerroApp::finish_current`)
  and Enter confirm a waiting ghost, finish a chain, end the command
  (`FE` only) or leave edit mode keeping its changes. Esc only cancels:
  a waiting ghost goes back one step, picks are dropped, edit mode is
  cancelled (its steps undone). Ctrl / Cmd + Z, Ctrl / Cmd + Shift + Z and
  Ctrl+Y undo / redo one transaction, not while a text field has focus.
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
- **Draw plane.** Method tools: an inferred `DrawPlane` per cursor move
  (ADR 0012 §3 rules 1, 3-6; rule 2, Shift on a face, is not wired yet);
  point snaps are used as they are unless the rule projects; empty space
  is the ray on the rule's plane. Form tools (`pick_plane`, glossary
  `WorkPlane`): the first click fixes the plane (Form face → imprinted;
  horizontal face → that z; Ground → active level) and `on_plane()`
  projects later points onto it.
- **Snap** (`ferro_snap::snap`): Endpoint/Origin > Midpoint > OnEdge >
  OnAxis / Parallel / Perpendicular (Perpendicular = ref × Z) > OnFace >
  Ground; 10 px; occluded points hidden; nearer wins on the same pixel. An
  anchor exists only for chain tools, the Move base and the Rotate/Scale
  pivot. Missing: intersection, centre/quadrant/tangent, `ReferenceLine`
  (M6-1), datums (D-60), hover tracking, grid snap (M5-10.6 open).
- **Locks:** Shift with an anchor freezes the inferred direction; → X, ← Y,
  ↑ Z (the same key again releases); ↓ locks parallel to the reference
  edge, again perpendicular, again off (ADR 0012 §4). Released after a
  click. Tools that read `ctx.ray` (Push/Pull, Section) ignore locks.
- **VCB:** captured while a command runs or after a Move-copy (`5x`,
  `x5`, `*5`, `/5`). Enter → `apply_vcb` → `ToolState::typed`. Lengths in
  project units (`units::parse_lengths`, `4000,3000`); angles
  `parse_angle`. Empty Enter ends a chain. Digits, and anything typed
  after a digit (`4m`), go to the VCB; a letter typed with an empty VCB
  opens type-to-search instead. Method tools read the full grammar of
  ADR 0012 §5 (`ferro_snap::vcb`): `[x,y,z]` (also as the first pick),
  `<dx,dy,dz>`, `3000<45`, `a,b`, `*n`, `12s`, `key=value` fields; a
  refused value never edits the document. Missing: amend after commit.
- **Type-to-search:** with no text field focused a letter opens the list
  (`command_search::handle_keys`); one catalogue (`catalogue()`) serves it
  and the Ctrl+K palette. Keymap single letters are listed first and run
  with Enter / Space; a two-letter Revit code typed within 0.8 s runs at
  once unless another command's name starts with it.
- **Modifiers:** Shift = select toggle and lock; Ctrl/Cmd = copy (Move);
  Alt + click is navigation, ignored by tools. Tab / Shift+Tab cycle a
  method tool's methods (also the Options Bar menu; the last one is kept in
  `AppSettings::tool_methods`). Finish: the ✓ 24 px up and left of the
  last pick (clear of the snap label on the right), double-click (egui's
  triple click counts), empty Enter, a click on the
  first pick, *Finish* in the Options Bar and the right-click menu.
  Double-click edits the element under the cursor when no command runs and
  repeats the last distance in Push/Pull.
- **Draw gate:** strip and ribbon disable Line … Push/Pull unless nothing is
  selected or a Form is edited; keyboard `set_tool` bypasses it (bug).
- **Phases / options / pins:** `run()` gives new elements the view phase;
  inside a design option commands run in the option layer; pins are refused
  by the transaction (`ferro.model.pinned`), never checked in the tool.
- **Tests:** method state machines in `tools/method_tests.rs` (every
  method: basic, degenerate, tolerance edge, keys); older tools in
  `tools/tests.rs`. Snap: 14 scenarios in `ferro-snap/tests/scenarios.rs`;
  helpers unit-tested in `ferro-snap` (`vcb`, `level_infer`, `draw_plane`).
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

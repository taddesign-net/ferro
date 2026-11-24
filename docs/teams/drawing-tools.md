# drawing-tools

Inference, tool state machines, VCB, grips. Free 3D drawing is the product.

## Owns
- `crates/ferro-snap/**`
- `crates/ferro-app/src/tools.rs`
- `crates/ferro-app/src/ui/handles.rs`
- `crates/ferro-app/src/ui/tool_strip.rs`: the behaviour. Its layout belongs to [app-ui](app-ui.md).

## Read first
- D-60 (snap priority), D-72 (tool contract), D-73 (semantic push-pull).
- ADR 0010 §4 and §7; ADR 0003 §1 (reference lines, snapping).
- The per-element methods in [`docs/catalog/`](../catalog/) and the [tool briefs](../tools/).

## Rules
- A tool is an app-side state machine: idle → picking → preview → commit.
  - Esc cancels; Backspace steps back.
  - Typed values (VCB) are accepted at any time: `3m`, `4000,3000`, `*5`.
  - Arrow keys or Shift lock an axis.
- A tool ends in exactly one named command. The preview is that command evaluated on a copy or a rolled-back group, so preview = execute.
- Snap priority: points > edges > directions > faces > grid/ground.
- Snap tolerance is in screen pixels and never mixed with model tolerances.
- `ferro-snap` stays pure and deterministic.
- Every element gets several free 3D methods, and Tab cycles between them. Examples:
  - **Floor:** click point to point on any 3D point; the outline auto-closes; finish with the ✓ button at the cursor or a double-click; elevation comes from the points.
  - **Wall:** the Revit way, 3 points (length then height, or the reverse), 2 diagonal points, and free vertical.
- The tool converts 3D picks into the command's terms: level plus offset, and a `Point2` outline. A new command shape, such as a sloped floor, needs a [bim-model](bim-model.md) ADR.

## Never
- Mutate the document from a tool or grip, except through one command on release.
- Pick with ad-hoc code that bypasses `ferro-snap`.
- Put model logic in the app.

## Lessons
- a7d9285: in a plan view, a top corner and the corner below it share a pixel, so drawing from a roof corner started at z=0. Same-kind candidates within 0.5 px now prefer the one nearer the camera. Test: `in_plan_view_the_nearer_of_two_coincident_corners_wins`.
- M5-15.11: faces ranked above directions meant an axis inference could never win. Directions now rank above faces (SketchUp's order).
- a63024a: pinned elements get no grips. Each wall end has one marker, not an old square drawn over the grip.
- e8af9b2: grips run existing commands with a live ghost (`set_wall`, `set_floor`, `move_elements`, `scale_elements`). Esc cancels a drag first.
- M5-10.6 (open): picking still reads the document rather than the `DisplayScene`. That change is [viewport-render](viewport-render.md)'s.

## Interfaces
- [bim-model](bim-model.md) and [core-geometry](core-geometry.md): command arguments, the `Curve` toolset.
- Rhino-style curves: `Curve` types from core-geometry (M5-9.1); offset, fillet and blend from [kernel](kernel.md).
- [viewport-render](viewport-render.md): picking.
- [app-ui](app-ui.md): ribbon and tool strip enablement, keymap.
- [ai-agents](ai-agents.md): the same command as an MCP tool, so a human and an agent produce the same history.

## Done
- [ ] A `ferro-snap` scenario test for each new inference.
- [ ] Unit tests for the tool's geometry helpers, including degenerate input.
- [ ] An on-screen acceptance line in TREE: what was clicked and what resulted, checked by a non-author.
- [ ] The equivalent MCP tool exists.

## Verify
```
cargo test -p ferro-snap --test scenarios
cargo test -p ferro-app tools
cargo test -p ferro-app -- --ignored
```

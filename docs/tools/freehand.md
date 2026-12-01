# Freehand

Purpose: draw a freehand stroke (SketchUp *Freehand*, ADR 0030 §8). Team:
drawing-tools. Shortcut: Shift+F, alias FH. Status: ok. Code:
`ferro-app/src/tools/mod.rs` (`ToolKind::Freehand`, `track`,
`finish_freehand`), `tools/shapes.rs` (`freehand_sample`, `simplify`).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Click the start: the draw plane is picked as for Line (a Form or Direct
  face, else the ground or a horizontal face).
- Move: the stroke is sampled every 20 mm along the **raw cursor ray** on
  that plane (no snaps, no axis inference, no anchor).
- Click (or double-click, or an empty Enter) ends it. The stroke is
  simplified (2 mm, Ramer-Douglas-Peucker):
  - ending within 10 px of the start, or inside a face → a closed shape;
  - on a face with both ends on its edges → an open split (`imprint_face`);
  - in space → closed into a face, as Line does (`create_polygon`).
- The tool stays active (ADR 0030 amendment 1 §2); Esc or Space ends it.

## Typed values (VCB)
None.

## Commands emitted
`create_polygon`, or `imprint_face` on a face. The undo step reads
*Freehand*.

## Failures surfaced
"Draw a longer stroke" (under 3 points); `create_polygon` refuses an outline
that crosses itself.

## Never / pitfalls
- Never sample through the snap: axis inferences from the last sample turn
  the stroke into steps that double back on themselves (M7-24.10).

## Tests / acceptance
`tools::gap_tests` `freehand_*`, `shapes::tests` (sampling, simplify),
`ux_freehand_follows_the_cursor_and_closes_a_face`; script
`qa/ui/tool_gaps.json` (01, 02).

## Gaps vs free-3D principle
1. Press-drag-release drawing (SketchUp's gesture) besides click-move-click.
2. Kept as a curve (`CurveEdge`, M7-24.6) instead of a polyline.

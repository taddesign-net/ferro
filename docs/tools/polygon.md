# Polygon

Purpose: draw a free point-by-point closed outline as a face. Team: drawing-tools.
Shortcut: G (Ferro key). Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Polygon`, shares Line's state machine). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: point chain. No Tab.

## Click sequence
As [line](line.md), except: no automatic split on reaching a face boundary;
the hint says Enter closes.

## Typed values (VCB)
Length along the cursor direction from the last point.

## Modifiers
Shift / arrows lock from the last point. Before the first point, Shift held on a face
freezes that face's plane until released (ADR 0012 §3 rule 2).

## Snaps / inference
As Line.

## Commands emitted
`create_polygon`, or `imprint_face` on a Form face (open chains split it).

## Failures surfaced
`ferro.geom.degenerate`, `short_curve`, `not_planar`,
`self_intersecting_profile`, `ferro.topo.not_found`, `ferro.model.not_a_form`.

## Preview / feedback
Rubber band only; `preview()` returns None, as for Line.

## Never / pitfalls
- **Naming trap:** not SketchUp's regular N-sided polygon. Do not rename
  the tool (stable string); add regular polygons as a Tab method.

## Lessons
- Two tools on one state machine drift apart; keep shared logic in one
  place and the differences listed here.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Same as Line: 3D points, plane inferred, auto face on close.
2. Tab methods: free outline · regular N-sided inscribed · circumscribed
   (VCB `6s` sides).
3. ✓ / double-click finish, auto close.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Polygon in a face | works (free polygon by points) | `form2/f32-polygon-top-face` |
| N sides, inscribed / circumscribed | missing | `form2/f32a-polygon-tab` |

## Regular polygons (M7-24.10)
Tab cycles *Points* → *Regular, inscribed* → *Regular, circumscribed*.
Regular: click the centre, then the radius and the direction of the first
corner (inscribed) or of the first edge's middle (circumscribed), or type
the radius. `Ns` (3 to 360) sets the sides (default 6) and stays for the
next polygon; `Ns` in *Points* is refused. Tests:
`shapes::tests::*hexagon*`, `*square*`, `gap_tests::regular_polygon_*`;
script `qa/ui/tool_gaps.json` (04).

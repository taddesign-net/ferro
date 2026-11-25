# Curve edit tools

Purpose: edit model lines by picking them: Trim, Split, Extend, Merge,
Fillet, Chamfer, Blend, Offset Curve, Rebuild, Divide (Rhino P0 curve
edits, ADR 0014 §8.4).
Team: drawing-tools. Status: partial (M7-7.11.11). Code: `tools/curves.rs`
(`TRIM` … `DIVIDE`, `typed`, `offset_side`, `curve_marks`), one
`ToolKind::Curve*` per tool, registry entries `curve_*` (Modify → Curves,
Massing → Curves). Commands: the `*_curves` commands of
[ADR 0014 §7](../decisions/0014-curves-nurbs-and-curve-tools.md).
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

Every tool runs on the method engine: the preview is the command run on a
copy with the cursor as the last pick, the last pick commits one command
(one undo step), Esc cancels, Backspace drops a pick. A pick must hit a
model line (the cursor says "Click a model line." otherwise). The picked
model lines are drawn thick in the accent, the one under the cursor
lighter.

| Tool | Code | Picks | Options Bar | Typed number | Command |
|---|---|---|---|---|---|
| Trim | TR | cutter, then the part to remove | Multiple | — | `trim_curves {picks: [{curve, point}], cutters}` |
| Split | SL | a point on a model line | Multiple | — | `split_curves {curves, points}` |
| Extend | EX | Tab 1: boundary, then the curve near its end; Tab 2: the curve near its end | Length, Multiple | length (By a length) | `extend_curves {curves, curve_end, boundaries \| length, style: smooth}` |
| Merge | MG | touching model lines, then finish | Multiple | — | `merge_curves {curves}` |
| Fillet | FI | two model lines near the corner (one line twice: its own corners) | Radius (500), Merge result | radius | `fillet_curves {curves, radius, picks, join}` |
| Chamfer | CH | two model lines near the corner | Distances (500, 500), Merge result | both distances | `chamfer_curves {curves, distance, second_distance, picks, join}` |
| Blend | BL | two model lines near the ends | Continuity G1 / G2 | — | `blend_curves {first, second: {curve, end}, continuity}` |
| Offset Curve | OC | the model line, then the side | Distance (by cursor / fixed), Corners (sharp / round / chamfer), Both sides | distance, on the cursor's side | `offset_curves {curves, distance, plane, corners, both_sides}` |
| Rebuild | RB | a model line | Points (10), Degree (3) | point count | `rebuild_curves {curves, point_count, degree}` |
| Divide | DV | a model line | Divide by count (4) / length | count | `divide_curves {curves, count \| length, split: true}` |

A typed number sets the tool's value and keeps it for the next use; when
the cursor gives the last pick (on a model line, or anywhere for Offset's
side), it commits at once: click the first line of a fillet, hover the
second, type `500`, Enter → `fillet_curves` with radius 500 mm.

Offset side: the chain's own plane (normal up), the horizontal plane
through a straight horizontal line, else the plane through the line and
the cursor; positive is left of the curve seen from the normal. The plane
is sent with the command. Under 1 mm from the curve is refused.

Divide splits the curve at the division points (`split: true`): there is no
`ReferencePoint` element to show bare points yet (ADR 0014 §7 amendment).

## Tests
`cargo test -p ferro-app curves` (`trim_removes_the_picked_part_in_one_command`,
`fillet_two_crossing_lines_with_a_typed_radius_in_one_step`,
`extend_to_a_boundary_and_by_a_typed_length`,
`offset_follows_the_cursor_side_and_a_typed_distance`,
`offset_at_the_tolerance_edge_and_of_a_tilted_line`,
`merge_picks_touching_lines_then_finishes`,
`chamfer_blend_rebuild_and_divide_commit_their_commands`).

## Open
- Trim / Extend with several cutters or boundaries at once (window pick);
  Extend style choice (line / arc / smooth) in the Options Bar.
- Blend bulges by dragging; Offset cap for both sides.
- Preselected model lines are not used yet: each tool starts with picks.

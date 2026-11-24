# Join / Unjoin / Switch Join Order

Purpose: manage `join` relationship rows between two elements. Team:
drawing-tools. Shortcut: JG / UJ / SJ. Status: ok. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::JoinGeometry`, `UnjoinGeometry`, `SwitchJoinOrder`),
`app/joins.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: two picks. No Tab.

## Click sequence
Pick the first element, then the second. For Join the first wins (join
order).

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
- Join → `create_relationship` `join` `[first, second]`.
- Unjoin → `delete_relationship` (uid from `join::join_between`, either order).
- Switch → `set_relationship` with `reverse: true`.
- Wall-end handles / context menu → `set_wall` `join_start` / `join_end`.

## Failures surfaced
`ferro.model.invalid_relationship`, `duplicate_relationship`,
`missing_element`, `missing_relationship`, `invalid_uid`. No row: status
"These two elements are not joined." and no command.

## Preview / feedback
Status line message.

## Never / pitfalls
- `join` never means a boolean union (that is `unite_forms`).
- `WallJoin` (end state) and a `join` row are different concepts.

## Lessons
- Look up the row in either order; users never remember who was first.

## Tests / acceptance
`join_tools_create_unjoin_and_switch_the_pair_row`,
`set_join_changes_one_end_only`; core `join_tests`; kernel `--test join`.

## Gaps vs free-3D principle
Ctrl multi-join (one element with many); preview which element wins before
the second click.

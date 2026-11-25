# 0017. Mirror and align

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** chapter 4 (§4.10), chapter 5 (§5.5 verbs), ADR 0008 (pins), M7-7.1, M7-7.2; tools [mirror](../tools/mirror.md), [align](../tools/align.md)

## Context

Revit's Modify tab has Mirror (`MM` pick axis, `DM` draw axis) and Align
(`AL`). Ferro showed both disabled: there was no command, and the Mirror
brief warned that mirroring flips handedness (wall exterior side, door
hand, Form face orientation), which a `scale_elements` factor of −1 would
get wrong. "Align" was not a standard verb (05 §5.5). The owner asked to
proceed with both as new commands (`mirror_elements`, `align_elements`).
The free 3D grammar (ADR 0012) asks that any plane can be picked in 3D.

## Decision

### 1. `mirror_elements {elements, plane | axis, copy?: false}`

1. **Mirror plane.** Exactly one of:
   - `plane: {point, normal}`: any plane (mm; `normal` need not be unit).
   - `axis: {start, end}`: a line in plan; the plane is vertical through it
     (z of the points is ignored), Revit `MM` / `DM`.

   A zero normal, an axis shorter than `VERTEX_TOL` in plan, or both / neither
   given fail with `ferro.ops.invalid_mirror_plane`.
2. **Elements.** Forms take any plane. Walls, floors, doors and windows
   take only a vertical plane (`|normal.z| ≤ ANGLE_TOL`), else
   `ferro.ops.mirror_plane_not_vertical`: their curves and outlines are
   horizontal by definition. Levels, types, materials, phases, views and
   design options fail with `ferro.model.not_movable` as for move.
   An empty `elements` fails with `ferro.ops.nothing_selected`.
3. **Handedness (as Revit).** The result is the mirror image:
   - *Wall:* the location curve is reflected, then **reversed**, so the
     exterior face (left of the curve) lands on the mirror image of the old
     exterior side; `location_line` keeps its meaning; `join_start` and
     `join_end` swap. Doors and windows hosted by the wall keep their host
     and get `position = length − position`, so they stay at the mirror
     image of their place and their hand flips with the wall direction.
   - *Floor:* the outline and holes are reflected and reversed (first
     vertex kept), so each loop keeps its winding.
   - *Form:* the body is reflected; every loop is reversed so faces stay
     outward (`Body::transform`); face, edge and vertex ids are preserved.
   - *Door / window alone* (host not mirrored): it keeps its host and
     slides along it to the point nearest the mirror image of its centre,
     as `move_elements` does.
4. **Copy.** `copy: true` mirrors copies and leaves the originals (Revit's
   *Copy* checkbox; Ctrl in the app). Copies are not pinned; a copied wall
   brings copies of its doors and windows. Output: `{elements}`, the
   mirrored ids (the new ids with `copy`).
5. **Pins.** Mirroring a pinned element (without `copy`) is a move and
   fails with `ferro.model.pinned` through the `Transaction` (ADR 0008 §2).
   `Element::pin_moved` counts a floor whose loops are reflected and
   reversed as moved.

6. **Bodies of ADR 0015** (amendment, wave 3). Every located body mirrors;
   only Forms, model curves, reference planes and annotations take a plane
   that is not vertical, the others fail with
   `ferro.ops.mirror_plane_not_vertical`.
   - *Column / beam:* the base point (and slant top) or the curve is
     reflected, the section turns with the reflected axis, and the new
     instance field `mirrored` toggles: the section is drawn reflected
     across its v axis (u → −u, Revit's *Mirrored*), so an L, C or custom
     section is the exact mirror image. A beam also negates its roll and
     swaps `left` / `right` justification. Mirroring twice restores the
     original. Pins count a change of `mirrored` as a move.
   - *Stair:* each run's path is reflected without reversing (the stair
     still climbs from the mirror image of its old start); a `left` /
     `right` run location line swaps; sketched landings keep their winding.
     Railings hosted by the stair swap `side`.
   - *Railing:* a free rail is reflected; a hosted railing stays on its host.
   - *Grid, room, room separation line, ceiling, roof, family instance,
     text note, dimension, tag, model curve:* their points are reflected
     (outlines keep their winding, as floors). A mirrored copy of a grid
     takes the next free grid name.
   - *Reference plane:* origin, normal and x direction are reflected.

### 2. `align_elements {elements, reference, target_reference, offset?: 0, lock?: false}`

1. **References.** `reference` and `target_reference` are each
   `{point, normal?}` (a face or datum plane) or `{point, direction?}` (an
   edge). The reference defines the alignment plane:
   - with `normal`: the plane through `point` with that normal;
   - with `direction`: the vertical plane through the edge, normal
     `Z × direction` (a plan edge, Revit's Align in plan). A vertical edge
     has no such plane.

   Both or neither of `normal` / `direction`, a zero vector, or a vertical
   reference edge fail with `ferro.ops.invalid_reference`. The target may
   also be a bare `{point}` (align a point, e.g. a centre).
2. **Parallel.** A target face must be parallel to the reference plane
   (normals parallel or opposite) and a target edge must lie parallel to it
   (`direction ⟂ normal`), both within `ANGLE_TOL`, else
   `ferro.ops.not_parallel`.
3. **Motion.** The elements are translated along the reference normal `n`
   by `((reference.point − target_reference.point) · n + offset)` mm, so the
   target lies on the reference plane shifted by `offset` (the VCB value).
   A distance within `VERTEX_TOL` changes nothing. The translation goes
   through the same path as `move_elements` (doors and windows slide along
   their host; walls take z into their offsets).
4. **Lock.** Revit's lock is a constraint; Ferro has no constraints table.
   `lock: true` fails with `ferro.ops.lock_not_supported`; the app shows
   no lock.
5. **Pins.** A pinned element that would move fails with
   `ferro.model.pinned` (ADR 0008).
6. Output: `{elements, vector, distance}` (mm).

### 3. Verbs and naming

`mirror` is already a standard verb. `align` becomes one (05 §5.5):
"translate elements so a picked edge or face lies on a reference plane".
The second reference is `target_reference`, not `target`, because `target`
is an element id in `subtract_forms` / `unite_forms` / `intersect_forms`.

### 4. Not decided here

- Groups stay out (D-71; deferred in [ADR 0015 §7](0015-revit-element-set.md#7-deferred));
  mirroring a group waits for that ADR.
- Door / window hand and facing as parameters wait for loadable families
  (ADR 0013); today they follow the host wall's direction. Once doors and
  windows are `FamilyInstance`s, mirroring one toggles `flip_hand` and
  moves its point, never reflecting the family body (ADR 0013 §4).
- Mirroring a wall about a horizontal plane, or align locks, need a
  constraints / sloped-wall ADR.

## Alternatives considered

- **Mirror as `scale_elements` with a −1 factor.** Rejected: walls and
  floors are not scalable, and it would not swap joins or opening
  positions.
- **Align emitting `move_elements` (no new command).** Rejected: an agent
  would have to compute the projection itself, and the parallel check and
  failure codes would live only in the app.
- **Keep the wall direction on mirror (exterior flips side).** Rejected:
  Revit keeps the exterior on the mirrored side, and a mirrored house must
  keep its walls facing out.

## Consequences

- Two new MCP tools and Python SDK functions with the same names.
- The app enables Mirror (`MM`) and Align (`AL`) in the Tool Strip, Ribbon
  and radial menu.
- Scenario tests cover both commands (pins included: `PINNED_REFUSED`).
- ADR 0010 §10 (Mirror / Align shown disabled) is superseded for these two
  tools. D-register entry: D-86.

## 2026-11-24 amendment: ghost preview, confirmation, highlights, edge direction

Owner feedback after wave 2: the moved element jumped to the result while
hovering, picked faces and edges were not shown, and an Align to an edge
had a fixed direction. No command changes; the app's tools change.

1. **Ghost preview.** Move, Rotate, Scale, Mirror and Align no longer draw
   the previewed document in place of the model. The model stays as
   committed; the elements the preview changes or adds are drawn on top as
   a *ghost preview* (glossary): translucent accent faces and accent edges
   (`ui/viewport.rs` `GhostPreview`, `GHOST_FACE`, `GHOST_EDGE`). The
   preview is still the command run on a copy (preview = execute, D-72).
2. **Confirmation (Mirror, Align).** Once Mirror's axis is set (an edge
   click, the second point, or a typed angle) and once Align's target is
   picked, the ghost stays and the tool waits: a click anywhere or Enter
   commits the one command; Esc drops the pending result and goes back
   one pick (the axis, the target) without ending the command; a second
   Esc ends it. Copy (Ctrl or the option) is read when the axis is set and
   again at the confirming click. Align's typed offset updates the waiting
   ghost. Move, Rotate and Scale keep their one-click commit.
3. **Highlights.** While Align runs, the face (accent tint) or edge (thick
   accent line) or corner (dot) under the cursor that would be picked is
   highlighted, and the picked reference and target stay highlighted
   (thicker) until the command commits. Mirror's *Pick axis* highlights
   the edge under the cursor and the set axis. An orange arrow shows
   Align's motion from the target to where it lands.
4. **Edge reference direction (Revit).** An edge reference no longer means
   "the vertical plane through the edge". The app sends `align_elements`
   a face-style reference `{point, normal}` whose normal is the
   perpendicular from the target to the edge's line
   (`tools::align_edge_normal`): only the part across a target edge
   counts (it slides along itself); in a plan or elevation (the view looks
   along an axis) the perpendicular stays in that work plane; in other 3D
   views a horizontal edge moves the target horizontally when it can, else
   along the 3D perpendicular; a target face perpendicular to the edge
   slides along its own normal. A vertical edge is therefore a valid
   reference in the app. The command's own `direction` rule (§2.1) is
   unchanged for agents.

Tests: `tools::tests::align_edge_direction_is_the_perpendicular_from_the_target`,
`align_edge_direction_degenerate_and_tolerance_edge`,
`align_to_an_edge_moves_the_target_edge_onto_it_in_plan`, the updated
`mirror_*` / `align_*` tool tests, and the headless
`ux_mirror_shows_a_ghost_until_confirmed`,
`ux_align_highlights_references_and_ghosts_the_result`.

## Amendment 2 (2026-11-25, wave 4): Move, Copy, Rotate and Scale confirm too

Owner feedback after wave 3: Move, Rotate and Scale should behave like
Mirror and Align. Amendment 1 §2's "Move, Rotate and Scale keep their
one-click commit" is replaced:

- The click that sets the result (Move's and Copy's destination, Rotate's
  angle, Scale's size) no longer commits. The ghost preview stays where it
  was set and the original stays in place; a click anywhere, Enter or
  Finish (`FE`, ADR 0012 amendment 2) commits the one command; Esc drops
  the result and goes back one step (the ghost follows the cursor again,
  the command stays); a second Esc ends it.
- Ctrl / Cmd held at the confirming click turns a Move into a copy (as
  Mirror reads Copy again at its confirming click).
- A value typed in the VCB (distance, angle, factor) still commits at once:
  typing is the confirmation.
- Grip drags (edit handles) keep committing on release.

Tests: `tools::tests::move_waits_as_a_ghost_until_a_click_enter_or_esc`,
`rotate_and_scale_wait_as_a_ghost_until_confirmed`, headless
`ux_move_rotate_scale_show_a_ghost_until_confirmed`.

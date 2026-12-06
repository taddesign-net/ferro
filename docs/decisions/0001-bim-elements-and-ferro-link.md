# 0001. First BIM elements, Ferro Link and AI proposals (milestone 2)

- **Status:** Accepted
- **Date:** 2026-11-23
- **Affects:** D-14, D-16, D-18, D-26, D-41, D-65, D-70, D-73; chapters 3, 4, 5, 7
- **Amendment 1:** 2026-12-05, openings in arc and NURBS walls (Brain for the director; §6, §10)
- **Amendment 2:** 2026-12-06, joins of arc and NURBS walls (Brain for the director; §9, with ADR 0002 T-joins and ADR 0004 §5)

## Context

Milestone 2 adds real BIM elements (walls, floors, doors, windows) with system
family types and materials, and lets AI agents edit the model that is open in
the app. The spec described the target (Category → Family → Type → Instance,
regeneration, hosting, joins) without fixing how the first elements store their
data or how agents reach a running app.

## Decision

**Elements and types**

1. New `ElementBody` variants: `Material`, `WallType`, `FloorType`, `Wall`,
   `Floor`, `Opening`. Types are elements (they have ids and uids, and they are
   saved, undone and journaled like everything else). A type carries the
   category of its instances (`walls`, `floors`); `Element::is_definition()`
   tells types and materials apart from placed elements.
2. New category `Materials` (`OST_Materials`, `IfcMaterial`). A Form cannot be
   classified as a material.
3. A type holds a `CompoundStructure`: `CompoundLayer`s
   `{function, thickness, material}` from the exterior (wall) or top (floor)
   face inwards. `LayerFunction` = structure | substrate | insulation | finish |
   membrane (Revit `MaterialFunctionAssignment`). "Layer" alone stays banned
   (D-74).
4. `Wall` = location `Curve` (line or arc, horizontal), `base_offset`, `top`
   (`unconnected {height}` or `level {level, offset}`), `location_line`
   (Revit `WALL_KEY_REF_PARAM`). Base level = `Element::level_id`. The
   **exterior face is on the left** of the curve direction, as in Revit: a closed chain drawn clockwise (seen from above) faces outwards.
5. `Floor` = plan outline + holes (`Point2`, mm) and an `offset`; the top sits at
   level + offset and the slab extends down by the type thickness.
6. `Opening` = door or window hosted by a straight wall (`host_id`):
   `position` (distance along the wall to the centre), `width`, `height`,
   `sill`. Category `doors` / `windows`. A sill below 0.5 mm cuts a notch
   instead of a hole. Openings in curved walls: see amendment 1.
7. Missing types are created on demand as `Generic - 200mm`.

**Regeneration**

8. Wall, floor and opening geometry is **derived** and stored on the element as
   a cache (`geometry: Body`). `model::generate::regenerate` rebuilds all of it
   whenever a transaction touches a level, type, wall, floor or opening, and
   only writes elements whose geometry actually changed (structural sharing is
   kept). Output is deterministic.
9. **Joins (M2 rule):** two straight walls whose location curves share an end
   point (within 1 mm), and no third wall at that point, are mitred. Three or
   more walls at a point, T-junctions and very sharp angles (mitre point more
   than 5 × thickness away) stay butt-ended. Joins are inferred from the
   geometry, like Revit's automatic joins; explicit join relationships
   (§3.8: allow / disallow join, join order) come with T-joins in a later
   milestone.
   Arc and NURBS walls: see amendment 2.
10. An opening that does not fit (outside the wall, taller than the wall,
    overlapping another) is an **error** in the transaction that creates it,
    and a **warning** afterwards (e.g. the wall was shortened); a warned
    opening is not cut.
11. Computed, read-only parameters: `ferro.dimensions.length`, `.height`,
    `.thickness`, `.area` (floors, plan area) and `.volume`.

**Editing**

12. `push_pull_face` on a wall, floor or opening edits **parameters**, never the
    derived geometry (D-73): wall top → height (or top offset), bottom → base
    offset, end → length, side → moves the wall; floor top → offset; opening
    edges → width / height / sill. Thickness always comes from the type.
13. Moving or rotating a wall moves its curve; hosted openings follow. Moving
    an opening alone slides it along its host. Copying a wall copies its
    openings. Deleting a host deletes its openings. A type in use cannot be
    deleted (`ferro.model.type_in_use`). Deleting a level keeps walls and
    floors where they are by converting heights and offsets.

**Agents**

14. New crate `ferro-tools`: tool schemas, unit normalisation and dispatch,
    shared by `ferro-mcp` and the app. Every command is still a tool with the
    same name.
15. **Ferro Link** (D-65): the app listens on `127.0.0.1` (random port) and
    writes `~/.ferro/link.json` (`port`, secret `token`, `pid`, `project`,
    `version`; mode 0600). Clients send one JSON request per line
    `{token, tool, args, agent, prompt}` and get `{ok, body}`. `ferro-mcp`
    forwards every call to the app when a link is reachable and otherwise
    works on its own session. `FERRO_HOME` overrides the folder.
16. **Proposals** (D-26): with autonomy "Propose" (default), the first agent
    command opens a transaction group named after the agent; further commands
    join it; the user accepts (one undo step, journaled with the agent as
    actor) or rejects (rolled back). Any user edit accepts the open proposal
    first; Undo rejects it. "Apply directly" skips the review.
17. The in-app chat uses the user's own key (Anthropic Messages API or any
    OpenAI-compatible endpoint, including local ones). Its tool calls go
    through the same Ferro Link queue, so they are proposals too. Settings live
    in `~/.ferro/settings.json` in plain text, which the UI states.

## Alternatives considered

- *Types as plain structs inside each instance:* simpler, but breaks "change
  the type, every instance updates" and Revit round-tripping.
- *Storing only parameters and meshing on the fly in the app:* the kernel would
  no longer be the single source of geometry for snapping, export and MCP.
- *Explicit join elements now:* needed for T-joins and join order; deferred to
  keep M2 small. The inferred rule is a subset of the explicit one.
- *WebSocket or HTTP for Ferro Link:* more moving parts; newline JSON over TCP
  is enough on localhost and needs no dependency.

## Consequences

- `.fro` files from v0.1 open unchanged (new variants only). Files with walls
  cannot be opened by v0.1.
- Every geometry consumer (render, snap, export, MCP detail) uses
  `Element::geometry()` instead of Forms only.
- Regeneration is global for BIM elements; a dependency graph (§4.4) replaces
  it when models grow (budget work in milestone 3).

## Amendment 1 (ACCEPTED 2026-12-05, Brain for the director): openings in curved walls

Until now every opening (door, window, `create_opening`) hosted by an arc or
NURBS wall was not cut and warned `ferro.opening.curved_host`. From this
amendment arc and NURBS walls cut their openings as straight walls do.

1. **Station.** An opening's `position` on any wall is its *station*: the
   arc length along the wall's location curve from its start to the
   opening's centre, in mm (on a straight wall that is the distance it
   already is). `width` is measured along the location curve too, so the
   opening spans stations `position ± width / 2`.
   *Closed walls (2026-12-06, Brain):* on a closed location curve (a full
   circle or a closed NURBS curve) stations are taken modulo the curve
   length. An opening whose range crosses the seam (station 0) is still one
   opening: its cut is made in two pieces, one each side of the seam, and
   the checks of §3 use the wrapped range ("outside the wall" cannot happen
   on a closed curve).
2. **Cut.** The hole (or the notch, for a sill below 0.5 mm) is the part of
   the wall body between the two stations and between `sill` and
   `sill + height` above the wall base. Its sides are the planes through the
   two end stations square to the curve (they contain the curve normal and
   Z). The cut follows the curve through the whole thickness, so on an arc
   or NURBS wall the jambs are radial and the head and sill are curved
   faces of the offset body. The cut is computed from the wall's layout like
   the straight case; nothing is approximated by chords beyond the wall's
   own tessellation.
3. **Checks.** The straight-wall checks of §10 apply with stations:
   outside the wall (a station before 0 or past the curve length),
   too small, too tall, overlap (station ranges overlap; heights are not
   compared, as on straight walls). They use the existing codes `ferro.opening.outside_host`,
   `too_small`, `too_tall`, `overlap`: an error in the transaction that
   creates or moves the opening, a warning afterwards (the wall was
   shortened, reshaped or re-curved), and a warned opening is not cut.
4. **Instances stay rigid.** A door or window family instance is placed in
   the wall's frame at the centre station: origin on the location curve at
   that station (plus the host offset), X along the curve tangent there,
   Y along the curve normal (the wall's exterior side, flips as today),
   Z up. Its body is not bent along the curve. Only the host cut (§2)
   follows the curve; the gap between a flat frame and a curved wall face
   is accepted, as in Revit.
5. **`ferro.opening.curved_host` stays** (a stable string). It is no longer
   reported for arc and NURBS walls whose cut can be built. It remains a
   warning for a host curve the cut cannot follow at that opening: where,
   within the opening's station range, the wall's inner face lies at least
   the radius of curvature away from the location curve, so the offset body
   folds; the opening is not cut, as before. In practice the wall itself
   already fails to build there with a `ferro.geom.*` code, so tools do not
   reach `curved_host`; it stays as a guard (bim-model, M7-7.11.17).
6. **Unchanged.** No new element, key, unit, failure code or file format.
   `.fro` files keep `position` as stored: on an existing straight wall it
   means what it meant; on arc and NURBS walls no opening was cut before, and
   a stored `position` is read as the station. Spec 03 (openings) and the
   tool brief `docs/tools/door-window.md` say the same.
7. **Owners.** bim-model: station frame, cut and checks in `ferro-core`
   (`model/generate.rs`, `family_instance.rs`, `ops/bim_commands.rs`) with
   spec 03's openings text and the door / window tool brief in the same
   change (TREE M7-7.11.17); core-geometry reviews the cut; kernel verifies.

## Amendment 2 (ACCEPTED 2026-12-06, Brain for the director): joins of curved walls

Until now only straight walls joined: an arc or NURBS wall end was always
square, whatever met it. From this amendment arc and NURBS walls join by the
same rules as straight walls (§9 here, ADR 0002 T-joins, ADR 0004 §5 join
rows), using the location curve's **end tangent** where the straight rules
use the wall direction.

1. **Same rules.** Two walls whose ends meet (within 1 mm) and no third wall
   there: L mitre. A `join` row between them: butt corner, the row order is
   the join order (first runs through). Three or more walls at a point:
   square ends. A wall end with `disallow`: square. A mitre point more than
   5 × thickness away: square. Parallel end tangents (within `math::tol`):
   no join. All tests that straight walls use (angle, distance, order) read
   the end tangent of an arc or NURBS location curve.
2. **Exact corners.** A curved wall's faces are offset curves of its location
   curve. A mitre or butt corner is the exact intersection of the two faces
   concerned (offset curve with a line, or with another offset curve), found
   by Newton iteration seeded at the corner the two end tangents give. If it
   does not converge (within the iteration limit, or to a point off either
   face's parameter range) the end stays square; this is not an error and has
   no new failure code.
3. **T-joins.** A wall end (straight, arc or NURBS) that lies on the location
   curve of a curved wall away from its ends stops at that wall's face on its
   own side: the exact intersection of its two faces with the through wall's
   offset curve (same Newton rule; no convergence = square end at the
   location curve). The through wall is not cut (ADR 0002).
4. **Tangent-continuous ends.** Two walls whose end tangents are parallel and
   whose curves continue smoothly (e.g. an arc wall followed by a straight
   wall along its tangent) stay square-ended, as rule 1's parallel case says;
   the faces already line up.
5. **Frozen walls.** The extension of a wall end that touches a frozen wall
   (ADR 0004 §5) stays straight walls only; a curved wall end touching a
   frozen wall stays square.
6. **Unchanged.** No new element, key, failure code, unit or file format.
   Joins stay inferred (plus `join` rows and `disallow`), so files keep
   their data; walls that met at an arc or NURBS end regenerate with the new
   corners. IFC (`IfcRelConnectsPathElements`) and Revit export map these
   joins like straight ones.
7. **Owners.** bim-model in `ferro-core` (`model/generate.rs` wall joins,
   with core-geometry reviewing the offset-curve intersection); spec 03
   (§3.8 joins) in the same change; kernel verifies (TREE M7-7.11.18).


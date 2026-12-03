# Component (place a family type)

**Tool:** `FamilyPlace` · Ribbon: Architecture › Component › Component · key `CM` · registry `family_place`
**Spec:** ADR 0013 §4, §7, §12; families README *Place and draw UX*
**Commands:** `place_family_instance` (one per click); `create_family_type` + `place_family_instance` in one step for a typed width

## What it does

- Places the armed type: the one the Library panel passes to
  `FerroApp::place_family_type`, else the first loaded family type.
- Host from the pick, by the family's `host`:
  - `wall`: the clicked wall;
  - `face`: the clicked element and face;
  - `floor` / `ceiling` / `roof`: an element of that category;
  - `level` / `work_plane`: the level inferred from the point's height, plus the rotation.
- **Space** turns the rotation 90°. `<45` or `r=45` sets it. The rotation is about the host's normal (Z on a level, the face normal on a face, floor, ceiling or roof). It is kept until the tool is re-armed.
- A wall-hosted family follows its wall: Space or a typed angle shows a message saying so instead of turning it.
- **A typed width** (`1200` or `w=1200`) picks the family's type with that width (and the armed type's height) within `VERTEX_TOL`. Otherwise it creates the type, named by its size (`1200 × 2100`), and places it in the same undo step. The width stays armed for the next clicks.
- **Tab** cycles the methods:
  - **Single:** one click.
  - **Along a wall:** a free family's back goes on the clicked wall face (local Y along the face's outward normal, then the typed or Space rotation); a hosted family places as Single.
  - **Array:** `*n` (default 2) evenly from the first click to the last, as n `place_family_instance` in one undo step (the Window precedent; `copy_elements` cannot name an instance that does not exist yet).
  - **2 points (size):** two corners on one wall face give width × height (doors from the wall's base; others from the lower corner, which sets `offset`). The type of that size is picked or created.
- **Snap-into** (ADR 0019 §12.3, amendment 6): a type with two or more MEP connectors (a pipe or duct accessory), clicked on a straight, level MEP curve, sits on the curve's axis at the foot of the click. It is turned so connectors 0 and 1 lie along the curve, then the typed or Space rotation is added. One `place_family_instance` with `connect` [{0, curve}, {1, curve}] splits the curve, and core drops the piece between the connectors. A flex or sloped run is refused with a message; core refuses off-axis connectors or a split within 0.5 mm of an end (`ferro.mep.cannot_connect`).
- Stays armed until Esc.

## Avoid

- Never place a wall family off a wall: the tool refuses with a message, the same as `ferro.family.host_required`.
- Rotation is in radians in the command; MCP converts degrees at its edge.
- Array with a typed width creates the type once, before the n placements.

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
- **Space** turns the rotation 90°. `<45` or `r=45` sets it. The rotation is kept until the tool is re-armed.
- **A typed width** (`1200` or `w=1200`) picks the family's type with that width (and the armed type's height) within `VERTEX_TOL`. Otherwise it creates the type, named by its size (`1200 × 2100`), and places it in the same undo step. The width stays armed for the next clicks.
- Stays armed until Esc.

## Avoid

- Never place a wall family off a wall: the tool refuses with a message, the same as `ferro.family.host_required`.
- Rotation is in radians in the command; MCP converts degrees at its edge.
- Tab methods along wall, array and two points are later parts of M7-7.3.13.1.

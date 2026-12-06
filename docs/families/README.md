# Loadable family library

Plan for Ferro's packaged ("spoon-fed") library: open Ferro, pick a family, place
and draw immediately. Tasks: M7-7.3, M7-7.12. Decided by [ADR 0013](../decisions/0013-loadable-families.md).

## Concept (glossary)

| Term | Meaning here |
|---|---|
| `Family` | Definition of a loadable kind of thing, e.g. "Single Swing Door" (D-14) |
| `FamilyType` | Named set of type parameters, e.g. "900 × 2200" |
| Instance | Placed `Element` whose `type_id` points to its `FamilyType`; carries instance parameters only |
| `.ffa` | Family file: parameters + formulas + `Form` geometry + constraints + type catalog (D-43, M5-25) |

Spec: [03-elements-data-model.md §3.3](../foundation/03-elements-data-model.md), D-43 and D-71 in
[foundation README](../foundation/README.md). Hosting rules per category: [catalog](../catalog/revit-elements.md).

## Starter library

Sizes in mm. Vietnamese sizes follow common practice and TCVN where natural; check each
against the cited standard before release. Each family ships its types as a type catalog.

| Group | Category | Starter families | Key type parameters · starter types |
|---|---|---|---|
| Doors | `Doors` | Single swing, double swing, unequal double, sliding single/double, folding, pocket, WC door, glass door, fire door, roller shutter, garage sectional | Width, Height, Frame width/depth, Leaf thickness, Material, Fire rating · 700×2200 (WC), 800×2200, 900×2200, 1200×2200, 1400×2200, 1600×2400, 1800×2200 (sliding) |
| Windows | `Windows` | Fixed, casement single/double, sliding 2/3/4 panel, awning, louvre, corner, bay, skylight (roof-hosted), ventilation block | Width, Height, Sill height (default 900), Frame, Glazing, Mullion count · 600×600, 1200×1500, 1400×1600, 1800×1600, 2400×1800 |
| Furniture | `Furniture` | Single/double/queen bed, sofa 2/3 seat, armchair, dining table + chairs, desk, office chair, wardrobe, bookcase, TV unit, coffee table, bunk bed | Width, Depth, Height, Material · beds 1200×2000, 1600×2000, 1800×2000; table 1600×900; desk 1200×600; wardrobe 1600×600×2200 |
| Casework | (`Casework`, new) | Base cabinet, wall cabinet, tall cabinet, sink base, corner base, drawer base, island, vanity | Width, Depth, Height, Door count, Countertop · base 600 deep × 850 high, wall 350 deep × 700 high, widths 300–1200 step 150 |
| Plumbing fixtures | (`PlumbingFixtures`, new) | WC (floor, wall-hung), lavabo (counter, wall), urinal, shower tray, bathtub, kitchen sink 1/2 bowl, floor drain, squat toilet, water heater, mop sink | Width, Depth, Mounting height, Host (wall/floor) · WC 380×700; lavabo 500×400 at 800; bathtub 1500/1700×700; shower 900×900 |
| Columns | `Columns` | Rectangular, round, L, T, clad steel, decorative round | Width, Depth or Diameter, Material · 220×220, 220×300, 300×300, 400×400, Ø300, Ø400 |
| Structural sections | (`StructuralColumns` / `StructuralFraming`, new) | H/I beam, H column, channel C, angle L, box (SHS/RHS), pipe (CHS), concrete rectangular beam, cold-formed C/Z purlin | Profile dimensions per section table, Material grade · H100×100–H400×400, I200–I600, box 100×100×3, beams 220×300 / 220×400 / 300×600 |
| Site | (`Site`, `Planting`, `Parking`, new) | Tree (3 sizes), palm, shrub, hedge, parking stall, car, motorbike, bench, lamp post, bollard, fence panel, gate | Height, Spread / Width, Length · stall 2500×5000, motorbike stall 700×2000, tree 4000 / 6000 / 9000 |
| Annotation symbols | (annotation categories, new) | Level head, grid bubble, section head, elevation mark, callout head, north arrow, door / window / room / wall tags, spot elevation, title block A0–A4 | Text height, Bubble size, Sheet size · TCVN sheet sizes A0–A4 |

## TaD Library Management plan (ADR 0040, M7-7.12.50–.59)

The director's *TaD Library Management* workbook (about 2,255 rows in 10 tabs) is the
target list. The workbook stays outside the repository; this table keeps only shapes and
counts. Route A rebuilds rows as generator families in `library/standard/` (CC0-1.0);
route B converts the 201 `.rfa` families Ta.D owns into `library/tad/`. Names are kind and
size, never a brand or a designer. One family per shape; a row that differs only in size is
a `FamilyType`. Each family assigns a material parameter per part (`material` on its
forms: wood, metal, fabric, glass, ceramic) and has coarse, medium and fine forms.

| Wave · leaf | Tab (rows) | Shapes (families) |
|---|---|---|
| 1 · .53 | Tables & Desks (624) | dining table rectangular (exists), round pedestal, trestle; coffee table rectangular, round, with shelf; side table square, round; nightstand with drawers, open; desk (exists), writing desk with drawers, L desk; conference table rectangular, racetrack, round; outdoor slatted table; bistro table; children's table; changing table; display table |
| 2 · .54 | Beds & Sleepers (105) | bed (exists), platform bed, upholstered headboard bed, bunk bed, loft bed, crib, toddler bed, daybed, sofa bed / futon, headboard (wall), divan |
| 3 · .55 | Storage Furniture (398; about 100 by route B) | bookcase (exists), ladder bookcase, cube unit, wardrobe (exists), dresser, chest, TV stand, sideboard / credenza, display cabinet, file cabinet, storage cabinet, shoe rack, coat rack, hall tree, umbrella stand, kitchen cart, makeup vanity, jewellery armoire, outdoor planter |
| 3 · .56 | Chairs & Seating (99; about 100 by route B) | sofa (exists), loveseat, sectional L, modular unit, armchair, side chair, lounge chair, recliner, rocking chair, office chair, bench, bar / counter stool, ottoman / pouf, outdoor chair |
| 4 · .57 | Bathroom (35), Support & Utility (18), Bedroom (4) | trash can round / square, bath mat, soap dispenser, clothes rack, drying rack, floor mirror, plant stand, pedestal, towel stand, valet stand, patio umbrella, storage box |
| 5 · .58 | Living Room (410) | vase (revolve profiles: bottle, round, cylinder, flared), plant pot round / square, picture frame (wall), wall mirror rectangular / round / arched, wall clock, table mirror |
| 5 · .59 | Kitchen (461), Dining (101) | plate, bowl, mug, drinking / wine / beer / cocktail glass, carafe, teapot, kettle, cooking pot, pan, baking dish, cutting board, knife block, tray, jar, food container, dish rack, paper towel holder, napkin holder, kitchen trash can |

Route B (.51, .52): the Revit add-in exports each Ta.D family at fine detail as a Direct
`.ffa` (one fixed form per material), its types, materials and preview; families then
rename and file them by the table above.

## Place and draw UX

- **Palette:** a library panel (categories → families → type thumbnails), searchable, drag or click to arm.
- **Arm and place:** the free 3D grammar applies ([catalog § grammar](../catalog/revit-elements.md#free-3d-drawing-grammar)); host and level come from the face under the cursor; Space rotates 90°, typed angle at any time.
- **Methods (Tab):** single · along wall (back snaps to wall) · array (`*n`, or fill a typed length) · 2 points for size-driven families (door / window width × height on the face).
- **Type on the fly:** typing `1200` while armed picks or creates the nearest `FamilyType` by width; a new type is named by its size.
- **One command per placement** (D-72), with an MCP tool of the same name; repeat placement stays armed until Esc.
- **Load on demand:** a family is copied into the `Document` on first placement; the library itself is read-only.

## Family editor UX

- **Open:** double-click an instance → type editing (glossary) or Edit Family; or File → New family from a category template.
- **Visual first:** model with `Form` tools (push/pull, sweep, revolve, loft); no code needed. Scripts only for advanced cases (D-43).
- **Reference planes:** drawn with the free grammar; geometry faces snap and lock to them; dimensions between planes become parameters (click dimension → "make parameter").
- **Parameters panel:** type vs instance, units (mm / radians internal), formulas (M6-9), type catalog table (M6-8).
- **Flex test:** a slider/table that cycles types and extreme values, live preview; any failed regenerate is reported as a `Failure`, never silent.
- **Host and category:** chosen from the template; the opening cut for hosted families is a void `Form`.
- **Save:** `.ffa`; reload into the project updates all instances in one `Transaction`.

## Family freeform editing (ADR 0030 §1, M7-24.15)

The core half of owner decision D1. The UI (warning dialog, editing, Finish) is M7-24.16.

- **Convert:** `set_geometry_source {element: <instance>, source: "direct"}` makes the instance's family **Direct** in one undo step. `family::make_direct` regenerates the family for that instance's values at fine detail. Its solids become one fixed form, `Direct`, and a `forms` host cut becomes one fixed void, `Direct cut`. Reference planes keep their positions as constants, so a rectangle host cut still cuts. `version` goes up by one.
- **Symbolic lines:** every point becomes a constant at the instance's values; a line hidden there by its `visible` parameter is left out, the others lose `visible` and keep `detail` (M7-7.12.20).
- **Dropped:** parameters read by forms, planes or symbolic lines, and the parameters their formulas read. They leave the definition, the catalog and every type and instance (`ferro.family.parameter_dropped`).
- **Kept:** the `uid`, name, category, host, mappings, data parameters, `ferro.family.offset` and `ferro.family.material`, and parameters that MEP connectors read. Every instance stays a `FamilyInstance` of the same family and type. A family with voids needs the kernel, so its voids are never lost silently.
- **Already Direct:** `is_direct()` is true when every form is fixed. Converting again changes nothing.
- **Finish:** since ADR 0030 amendment 3 §11, Finish only leaves editing, because each Form command already saved its edit. `def.with_direct_body(body)` puts in edited solids (family frame, mm) and raises `version`. `direct_body()` gives the solids.
- **Edit through an instance (M7-24.25.1):** the Form commands take an instance of a Direct family as `element`:
  - `family_instance::direct_family_of(doc, instance)` gives the family. It fails with `ferro.family.not_a_family`, or with `ferro.family.not_direct` when the family is not Direct.
  - Picks and vectors go to the family frame with `FamilyInstance::to_family_point` / `to_family_vector`. Results come back with `to_model_point` / `to_model_vector`. The map covers placement, rotation, up, flips and the host offset, from the placement last regenerated, and it is rigid.
  - Face and edge ids need no map: a Direct family's instance body is the `Direct` form's body, placed, so its ids are the form's. `def.direct_face(id)` / `def.direct_edge(id)` check that an id exists.
  - `def.edit_direct(|body| ...)` runs the edit on a copy of the form body. It returns the new definition (`version` raised) and the edit's result.
  - The command then writes the new definition to the family element in its own transaction. Every instance regenerates at commit, in one undo step per command.
- **Warning count:** `family_instance::instances_of(doc, family)` lists the instances of every type of the family.

## Library loading (M7-7.3.12)

`ferro-io` (`library.rs`) scans the library; `ferro-core` never does IO.

- **Sources.** Bundled: the families compiled into `ferro-core` (the doors and windows, furniture, casework, MEP fittings, accessories, terminals, plumbing fixtures and equipment), `$FERRO_LIBRARY` and the app resources `library/`. User: `$FERRO_HOME/families`, else `~/.ferro/families/`.
- **Ids.** A family's `library` id is its path under the root without `.ffa` (`standard/doors/basic_door`); `load_family {library}` looks in the user library first, then the bundled folders, then the compiled-in families.
- **Precedence.** One entry per family `uid`: a user family overrides a bundled one; otherwise the first found wins.
- **Cache.** The user library index is cached in `~/.ferro/families/.index.json` and re-read per file when its modification time or length changes. Bundled folders are read-only and never get a cache.
- **Previews.** Every bundled family carries a 128 × 128 grey + alpha PNG in its `preview` (ADR 0013: at most 256 × 256 px and 64 KB), written by `scripts/gen_family_previews.py`: ferro-cli places one instance (on a wall, a box face or at the origin, by host) and exports OBJ; the script draws an isometric view from the front right with flat shading and crease and outline edges. `--check` fails on a stale preview; unchanged pixels are never rewritten. After changing a bundled family's geometry, run the generator; `gen_mep_fittings.py` keeps the previews.
- **Doors and windows.** Bundled and compiled in (`family::BUILTIN_DOORS_WINDOWS`): Basic Door (single swing) and Basic Window, written by hand, and Double Swing Door, Sliding Door, Fixed Window, Casement Window and Sliding Window, written by `scripts/gen_doors_windows.py` (`--check` fails when stale; previews kept). All are wall families with a Width × Height rectangle cut: coarse is one panel, medium adds the frame and leaves or glass, fine adds handles, pulls or glazing beads. Basic Door shows its latch side from medium (a pull, a lever at fine), so `flip_hand` visibly moves it to the other jamb; its plan shows the swing as symbolic lines at every level: the open leaf at 90° from the hinge jamb (`leaf_left`) and the arc to the latch jamb, opening to +Y, so `flip_facing` swings it to the other side (M7-7.12.23). Double Swing Door draws two such swings, hinged at both jambs and meeting in the middle, and Sliding Door an arrow along the outer leaf's track in plan, no arc. Casement Window draws a dashed triangle per sash in front (apex at the hinge jamb) and Sliding Window an arrow per pane. Basic Window and Fixed Window have none: the plan cut shows their glass. Types are common nominal sizes from the table above, not checked against a standard (no `standards`; the checked sizes are the Vietnam pack below). The generated families give Width and Height a min and max for flex all; a Basic family keeps its first type first, because scripts place `types.0`. Projects of format < 10 migrate their openings to the current Basic Door / Basic Window with its whole catalog, so a newer build migrates the same file to more types (the same bytes within one build).
- **Furniture.** Bed, Sofa, Dining Table, Desk, Wardrobe and Bookcase in `library/standard/furniture/`, written by `scripts/gen_furniture.py` (`--check` fails when stale; previews kept) and compiled in (`family::BUILTIN_FURNITURE`). All are level families: Width (x, centred) × Depth (+y from the back at y = 0) × Height, so along-a-wall placement puts the back on the wall, and a floor face sets the level. Coarse is one box, medium the main parts, fine the small ones (pillows, cushions, aprons, handles, a back panel). Types are common nominal sizes from the table above; Width, Depth and Height have a min and max for flex all.
- **Casework.** Base Cabinet, Wall Cabinet, Tall Cabinet, Drawer Base and Sink Base in `library/standard/casework/`, written by `scripts/gen_casework.py` (`--check` fails when stale; previews kept) and compiled in (`family::BUILTIN_CASEWORK`). Level families in the furniture frame (back at y = 0), so a run along a wall has its backs on the face; the wall cabinet hangs from its instance Mounting height (default 1450). Base and wall cabinets take one door below 600 mm wide and two from 600 (yes / no parameters with a formula). Coarse is one box, medium the carcass, plinth, countertop and fronts, fine the handles. Base and wall cabinet widths are 300 to 1200 in steps of 150; base 600 deep × 850 high, wall 350 deep × 700 high. Filling a typed run length with `*n` is the placement tool's (M7-7.12.17).
- **Accessories.** `library/standard/mep/pipe_accessories/` (gate and ball valve, one type per DN 15 to 100) and `duct_accessories/` (round and rectangular volume damper, common duct sizes as types) are written by `scripts/gen_mep_accessories.py` (`--check` fails when stale; previews kept). They are work-plane families with connectors 0 and 1 on local x at ±Length / 2, so snap-into splits a run of the same size; other sizes are new types. Like the fittings, they are compiled into `ferro-core` (`family::BUILTIN_ACCESSORIES`), so every build lists them.
- **Terminals and plumbing fixtures (M7-14.17).** `library/standard/mep/air_terminals/` (Supply Diffuser: square face, round neck, connector `supply` duct in / supply air; Return Grille: rectangular neck, connector `return` duct out / return air), `mep/sprinklers/` (Pendent and Upright Sprinkler, DN 15 and DN 20, connector `inlet` piping in / wet fire protection) and `library/standard/plumbing/` (Sink: `waste` DN 50 sanitary out, `cold_water` and `hot_water` in under the tap deck; WC: `waste` DN 100 through the floor at `Outlet distance` from the back (305 mm), `cold_water` in at the cistern back; Floor Drain: grate flush with the floor, `outlet` DN 50, 75 or 100 below; fixture drains connect to the PVC-U drainage pipe type, M7-14.33), written by `scripts/gen_mep_terminals.py` (`--check` fails when stale; previews kept) and compiled in (`family::BUILTIN_MEP_TERMINALS`). Air terminals and sprinklers are work-plane families with z = 0 at the mounting plane and z up: placed without a host they sit at level + Offset, a diffuser's face below and its neck rising to the duct, a pendent sprinkler below its inlet and an upright above. Fixtures are level families, back at y = 0, depth to +y. Every connector sits on a face of the body facing out at every detail level and connects to a pipe or duct of its size (the session test). The three fixtures name `TCVN 4474:1987` in `standards` for their drain diameters (sink 50, WC 100, floor drain 50 / 75 / 100); supply diameters, plan sizes, diffuser and grille sizes and sprinkler sizes are nominal. Sources and open sizes: [tcvn-sources.md](tcvn-sources.md).
- **MEP equipment and lighting (M7-14.17.1).** `library/standard/mep/mechanical_equipment/` (Fan Coil Unit: a level family hung at Offset 2800 by default, `supply_air` out of a front spigot and `return_air` in at the back, both rectangular `Duct width` × `Duct height`; chilled water supply in / return out and `condensate` out on the right side; Air Handling Unit: on the floor, supply and return ducts up from the top, chilled water and condensate on the front), `mep/lighting_fixtures/` (Recessed Panel Light: a work-plane family like a diffuser, trim below z = 0, housing above, connector `power` electrical / lighting on top) and `mep/electrical_equipment/` (Panel Board: a level family, back at y = 0, bottom at `Mounting height` 1200, connector `power` electrical / power on top). Same generator (`gen_mep_terminals.py`), compiled in as `family::BUILTIN_MEP_EQUIPMENT`. Electrical connectors have shape `none` and flow `bidirectional` and connect to nothing until wires exist (ADR 0019 §3); every pipe and duct connector connects to a curve of its size. All sizes are nominal: no TCVN sets them (tcvn-sources.md).
- **Vietnam pack (M7-7.12.12, D-67).** `library/vn/` (`Ferro Vietnam`, CC0-1.0, pack `standards`: QCVN 06:2022/BXD, QCVN 10:2024/BXD, TCVN 9366-2:2012) holds VN Single Door (`single_door`), VN Double Swing Door, VN Aluminium Sliding Door and VN Aluminium Fixed, Casement and Sliding Window, written by `scripts/gen_vn_pack.py` from the bundled standard family of the same shape (same geometry, symbolic lines and host cut; own `uid` from `ferro.family.vn.<folder>.<name>`, version 1), compiled in as `family::BUILTIN_VN_PACK` with `library` ids `vn/<folder>/<name>`. Each family names the codes its types are checked against, and every type, its Width × Height default and the corners of its bounds meet them (a double door counts one opening leaf): escape door clear width ≥ 0.8 m and clear height ≥ 1.9 m, accessible door clear width ≥ 800 mm (one single door type ≥ 900 mm for an entrance), metal door ≤ 2000 × 2400, metal window ≤ 1600 × 1800 with perimeter ≤ 8800. No public TCVN gives nominal door or window sizes, so the types are common sizes, not a standard's table. The standard pack's door sizes (moved here from M7-7.12.3) stay nominal: a 700, 800 or 900 mm Basic Door has a clear width below 800 mm. Sources, the clear-width rule and open sizes: [tcvn-sources.md](tcvn-sources.md).
- **Packs and the index file (ADR 0013 §12).** Each pack folder has a `pack.json` (`id` = the folder name, `name`, `version`, `licence`, `standards`); `library/standard/` is `Ferro Standard`, CC0-1.0, no pack standards (its sizes are nominal; a family whose sizes were checked names its own standard). `scripts/library_index.py` writes `library/index.json`: `packs` (the `pack.json` keys) and `families` sorted by id, each with `id`, `pack`, `uid`, `name`, `category`, `host`, `version`, `types` (`name`, `width?`, `height?` in mm) and `preview?`, keys sorted. Run it after any change under `library/`; `scripts/lint.py` fails while it is stale. The app does not read it: the scan above builds the same entries at run time.
- **Broken files** are listed in `failures` (`path`, `code`, `message`) and skipped; they never stop the scan.
- **`list_library_families {query?, category?, host?}`** result, one object per family: `id`, `uid`, `name`, `category`, `host`, `version`, `source` (`bundled` | `user`), `pack?`, `types` (`name`, `width?`, `height?` in mm), `preview?`, `project_version?`, `update_available`. `update_available` is true only when the library `version` is higher than the project's; listing never loads or reloads (reload is an explicit `load_family`).

## File format

`.ffa` (D-43, schema in M5-25) with a `.ffa.json` interchange form ([06-interop.md §6.1](../foundation/06-interop.md)). The library is a folder of `.ffa` files plus an index (category, family, types, thumbnail). `.rfa` import only via the Revit add-in (D-43). Keys in `.ffa` are stable strings once released.

## Symbolic lines (ADR 0013 amendment *symbolic lines*, M7-7.12.20)

- **Data:** `FamilyDefinition::symbolic_lines`, a list of `SymbolicLine` (`name`, `plane` = `plan` | `front`, `points`, `closed`, `dashed`, `visible`, `detail`). A point is `[u, v]` or `{at, through}`; `through` belongs to the edge arriving at the point, so an open line's first point takes none (`ferro.family.invalid_definition`), and a closed line's closing arc is on its first point.
- **Regeneration:** `FamilyBody::symbolic_lines` holds the lines shown at the detail level as `EvaluatedSymbolicLine`s in the family frame: `plan` at z = 0, `front` at y = 0; edges are `SymbolicEdge::Line` or a 3-point `SymbolicEdge::Arc`. Points within `VERTEX_TOL` are one point; zero-length edges are dropped; an arc whose `through` is on an end or within `VERTEX_TOL` of the line through its ends becomes a line.
- **Placement:** `InstanceRegen::symbolic_lines` and `family_instance::instance_symbolic_lines_at` give them placed by the instance's transform, flips included. `SymbolicPlane::normal()` is the local axis a view must be parallel to (Z for `plan`, Y for `front`).
- **Not yet:** the `.ffa` v2 / `.fro` keys and migration (M7-7.12.21), drawing (M7-7.12.22), content (M7-7.12.23). Until M7-7.12.21 a definition without lines writes no key, so no file changes.

## Decided (ADR 0013)

Bodies, hosting and cuts, Form types, the `.ffa` schema, commands, migration of doors and windows, IFC and Revit mapping, the editor, and the library location and licence (CC0-1.0) are in [ADR 0013](../decisions/0013-loadable-families.md). New categories for the groups marked *new* above come from ADR 0015, and annotation symbols from ADR 0016. TCVN references are fixed per group in the M7-7.12 leaves.

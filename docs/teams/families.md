# families

Loadable families, Form Types (D-71) and the packaged library. Content is in [`docs/families/`](../families/).

## Owns
- Tasks M5-25 (`.ffa` format), M5-6 (Revit FamilyInstance), M6-4 (components), M6-8 (type catalog, CSV), M6-9 (formulas), M6-10 (structural members), M6-11 (catalog wizards), M7-7.3.
- Since ADR 0013:
  - `crates/ferro-core/src/model/family*.rs`;
  - the `.ffa` reader in ferro-io, co-owned with [interop](interop.md);
  - the packaged library folder (proposed `library/`).
- Since ADR 0019: the `mep` block of a family definition (connectors, `part_type`), the built-in fitting families compiled into `ferro-core`, and the MEP starter sets (fittings, accessories, air terminals, sprinklers, equipment, fixtures with connectors).

## Read first
- D-14, D-36, D-43 (declarative `.ffa`, `.fte`), D-54 (constraints only in the family editor).
- D-66 (rfa→ffa, never redistributed), D-67 (bundled packs), D-70 (three family kinds), D-71 (a Form type plus instances, no groups).
- ADR 0004 §1.5, ADR 0010 §10.

## Rules
- Follow ADR 0013. Anything it does not cover (a general constraint solver, groups, annotation families) needs a new ADR first.
- Families are data (parameters, formulas with `QuantitySpec` units, Form geometry, a type catalog), not code.
- Instances are placed and edited only through commands.
- The library is spoon-fed: each family ships with a preview, types and materials, and categories mapped to Revit and IFC, so it can be placed at once.

## Never
- Add a group concept (D-71).
- Redistribute converted Revit content.
- Name things outside the glossary.

## Lessons
- ADR 0004 §1.5, M5-6: Revit cannot make in-place families through its API. Direct and Mesh elements go to Revit as one loadable family per element.
- ADR 0002 §6: doors and windows currently use the first loaded family of their category in Revit. Families must replace this.
- M7-7.3.12: `library` ids were looked up bundled-first, so a user file at the same path never won over the bundled one. Id lookup and listing now share one precedence (user over bundled, compiled-in last); keep `library_roots` and `scan_library` in step.
- M7-7.3.13.3: the index took the compiled-in families first with no `preview`, and the first entry per `uid` wins, so no bundled family ever showed its preview (the packaged `library/` copy lost too). Compiled-in entries now read `preview` from their `.ffa` text. When a family file gains a field the index shows, carry it on the compiled-in path as well.
- M7-14.25: changing the fittings' host from `face` to `work_plane` looked equivalent because `place_family_instance` treats both alike without a host, but regeneration did not: a hostless work-plane instance went back to its level and lost its `up`, which would have flattened every riser. A hostless work-plane instance with an explicit `up` now keeps point and up (ADR 0019 am. 7). Before claiming two host kinds behave the same, read the regeneration path (`family_instance.rs`), not only the command.
- M7-7.12.13: forms of one family are separate solids with no union, so two forms that touch (a leaf against its frame, a rail against a jamb) fail `validate_solid` as `SelfIntersecting`. Keep a joint between parts (3 mm clearance for a leaf or glass, 1 mm at frame joints), written as `min(.., Width / 20, Height / 20)` so tiny sizes never invert a profile.
- M7-7.12.13 / .16: the door and window content changes passed the team verify and `ferro-check --quick`, but broke `cargo test -p ferro-cli --test corpus` (the corpus fingerprints every element's faces and volume); viewport-render found it. Any change to bundled family geometry runs the full corpus and re-blesses it in its own commit (`FERRO_BLESS=1 cargo test -p ferro-cli --test corpus`), listing each changed number for qa-release.
- M7-7.12.3 / .4: adding catalog types to Basic Door / Basic Window broke tests in other crates that found a type by its position (ferro-io migrate_openings took `elements[2]`) or listed the windows by hand. Keep a Basic family's first type first (scripts place `types.0`); tests find types by name and derive versions and counts from the bundled packages.
- M7-7.12.5: ferro-cli scripts go through the MCP tool layer, where `rotation` is in degrees; core's `Angle` is radians. The preview script first turned level families by `math.pi` (3°); a previews change is checked by looking at the images, not only by `--check`.
- M7-7.12.6: a generator must write form keys in the struct's order (`visible` before `detail`) or the ffa round trip fails; a parameter name with a space needs brackets in an expression (`[Mounting height]`), while `visible` takes the bare name.
- M7-14.29: a generator expression spliced into another (`f"{b} - {end}"` with `end = "0.3 * D + 10mm"`) lost its parentheses and moved a form into its neighbour (`SelfIntersecting` at DN 15 only). Parenthesise every compound sub-expression a generator splices; test every catalog type at every detail level, not one size.
- M7-7.12.13 / .16: the same version bump (Basic Door 1 → 3) broke ferro-mcp and ferro-tools tests that wrote a user override with a literal version (2, 4) and expected *Update available* (a project version 1). Tests outside the team read the bundled version at runtime (`bundled + 1`), and any bundled-content change runs the full `scripts/ferro-check` before hand-off (HQ).

- M7-24.15: when a family becomes Direct, "drives geometry" cannot mean "a form or plane reads it". Basic Door's `panel_bottom` reads `[Offset]`, yet `ferro.family.offset` places the instance, so `make_direct` always keeps the placement offset and the material. MEP connector parameters are kept for the same reason.

- M7-24.15 verify: dropping a family's width and height broke every caller that reads door/window size by parameter key (`create_opening` → `sized_type`, `opening_size`), so no second Direct door could be placed and opening checks went blind. A Direct door or window takes its size from its geometry (`FamilyDefinition::direct_opening_size`, the frozen host-cut rectangle). An explicit width or height for it is refused with `ferro.family.parameter_dropped`. Before dropping a parameter, grep its `keys::` constant for readers outside the family.

- M7-14.17: a family can name a TCVN size that the project cannot connect: TCVN 4474 lists a 75 mm floor drain, but the pipe size list rounds 75 to 80, so the drain's connector refused every default pipe (`sizes differ (80 and 75 mm)`). Test that each connector connects to a pipe or duct of its size through the commands (`create_pipe` / `create_duct` with `start`), not only that the family validates; and check that every connector sits on a face at coarse too (the one-box coarse sink hid its supply connectors).

- M7-7.12.12: a new pack is a new library root of compiled-in families, so every test that derives "the bundled doors / windows" from `BUILTIN_DOORS_WINDOWS` alone broke (ferro-io's query test, ferro-tools' library listing), and a VN copy kept at `vn/doors/basic_door` matched the query "BASIC door" by its id. Before adding a pack, grep every `BUILTIN_*` reader outside the team and give a copy a file name of its own.

- M7-7.12.12 verify (qa-release): the VN pack's types met the codes, but the parameter defaults and bounds it copied from the standard families did not (a 900 × 2100 default single door has 760 mm clear; window max 3000 > TCVN 9366-2's 1600), and the double door counted both leaves where QCVN 06 §3.2.9 counts only the opening one. A family that names a standard checks its defaults and min / max corners as well as its types, and reads the clause in full before turning it into a check.
- M7-7.12.53: a form's `material` names a parameter, but `validate` does not check the name and neither regeneration nor the renderer reads it, so a typo or a missing material parameter passes every geometry test. The tables test checks that each form names an `element_ref` parameter; do the same for each new generator.

- M7-7.12.53: on the director's Windows machine cargo lives in `%USERPROFILE%\.cargo\bin`, which is not on PATH, and `python3` is a Store alias that does not run. The families agent took the toolchain as missing and handed off untested. Prepend `$HOME/.cargo/bin` to PATH (Bash) and point `python3` at `python` (a one-line shim; `scripts/ferro-check` calls `python3`) before concluding a tool is absent.

- M7-7.12.54: `scripts/gen_family_previews.py` wrote each family with `write_text`, so on Windows every file it touched became CRLF. `--check` of the generators reads with universal newlines and passed, `git add` normalised the commit, but the working copy that `include_str!` compiles and ferro-io's byte-for-byte round trip read was CRLF. It now writes LF bytes, like the generators; any script that writes under `library/` writes bytes (or `newline="\n"`), never `write_text`.

- M7-7.12.55: a handle helper spliced a centre of `0.0` as `f"{cx} - 80mm"`, so the file cabinets read `0.0 - 80mm`: a bare number minus a length is `ferro.family.formula_units`, and every regeneration failed. A numeric pre-check in Python evaluates it happily; only the Rust flex test caught it. Splice coordinates through `plus` / `minus` of `scripts/gen_tables.py` (they drop a zero term) and give every literal a unit (`0mm`).

- M7-7.12.55: two lessons above had been written through a shell string, which turned `\b` into a backspace (`.cargo\bin` read `.cargoin`) and `\n` into a line break. Write text with backslashes through a file or the editor, never an interpreted shell string.

- M7-7.12.56: `validate_solid` finds real triangle crossings between forms, after the arcs are cut into 8 chords each. A spoke that stopped 1 mm short of a foot ring's true inner circle still crossed the ring's chord near the cut, and a half ring drawn about a centre moved 1 mm off the cut stood 1 mm behind y = 0, which `bundled_furniture_places_on_a_floor_at_its_level` caught (the back must be on the point at every level, not only at medium). Keep curved neighbours 5 mm apart (a chord dips up to 2 % of the radius inside its arc), and keep an arc's `through` point on the circle you mean, cutting the end points instead of moving the centre.

- M7-7.12.57: ADR 0040 §6 puts small objects on a `face` host so they sit on a table top. Placing one on a table's top face works, but `generate.rs` regenerates family instances in document order against the host's stored body, so a face-hosted instance on another family instance follows a move of the table one regeneration late (the next transaction catches up). A placement-only test passes; only a test that moves the host shows it. The tabletop objects are level families with an Offset until bim-model regenerates hosts first; test a host kind by moving its host, not only by placing on it. (Fixed by M7-7.12.62; decor is face hosted since M7-7.12.58.)

- M7-7.12.61: the benches' stretcher ran 1 mm clear of the side frames in x, but the frames are open at y = Depth / 2 below the seat rail, so it joined nothing and floated. `validate_solid` and the flex test only catch parts that touch; a part that touches nothing passes. When a part is meant to join another, check the neighbour is there over the part's whole end face (y and z as well as x), and look at the fine preview.

- M7-7.12.61 / .58: the Toothbrush Tumbler became an extrusion with a 1 mm slit (redone as a revolved ring in M7-7.12.58) because the author took a furniture family to have no plane for a revolve axis. ADR 0013 §2.4's origin planes always exist (`center_lr`, `center_fb`, `ref_level`) and a family may add its own. A revolve's profile lies in the plane of its `normal` through the origin (w = 0), so the axis must lie in that plane: about the vertical through the origin use `normal: y` and `["center_lr", "center_fb"]`; about a centre at y = Diameter / 2 use `normal: x` (u is y) and `center_lr` with a y plane at Diameter / 2. A profile may not touch its axis; keep 1 mm off it. Before deciding a form kind is blocked, read its build path in `family.rs`.

- M7-7.12.58: on a vertical face a face-hosted instance's hand is model X projected, so local y is up only on faces whose normal has a negative y (or a positive x) component; elsewhere wall decor hangs upside down until rotated 180°. Wall decor tests use a -y face and assert local y maps to model z. The preview renderer draws glass opaque: an open-faced clock shows its hands, a picture frame looks like a mirror, and wall decor on a top face reads as a tray, so the preview script hangs it on a side face (`ON_WALL`).

- M7-7.12.59: a three-point arc (`at`, `through`, next vertex) whose bulge is more than half its chord is more than a half circle and swings past its end points. The Teapot's loop handle, 159 mm deep at the widest Width and the narrowest Depth, dipped 4 mm under the face; only the medium-box check at that one corner shows it. A loop handle now caps its round end at a half circle (straight arms take the rest of the reach). Size an arc from the chord, not from the reach you want.

- M7-7.12.59: "each level adds parts" counts faces, so a medium blend of two rectangles (6 faces) is no more than a coarse box, and a fine of plain boxes can have fewer faces than a medium with arcs (8 chords each). Give the medium a chamfer and the fine more parts. A scratch evaluator that computes every profile at each type and min / max corner (simple polygon, edges of 0.5 mm or more, 1 mm off a revolve axis, the medium box, the 25 mm rule) finds these in seconds, before the Rust flex test.

- M7-7.12.59: the decor placement test put instance k at a fixed pitch (70 mm on a coffee table, 1500 mm along a 30 m wall), so adding 27 tableware families to `BUILTIN_DECOR` would have walked them off both hosts. A test that places every entry of a growing list derives its pitch and its host length from the list's length.

## Interfaces
- [bim-model](bim-model.md): types and instances.
- [interop](interop.md): `.ffa`, the Revit family operation, IFC type objects.
- [drawing-tools](drawing-tools.md): placement tools.
- [app-ui](app-ui.md): the library browser and the family editor.

## Done
- [x] ADR accepted and glossary updated (ADR 0013).
- [x] Format in place: `Family`, `FamilyType`, `FamilyInstance` bodies in `.fro` format 8, `.ffa` format 1 (`ferro-io/src/ffa.rs`).
- [ ] Opening to `FamilyInstance` migration and the `create_opening` / `set_opening` wrappers (M7-7.3.9).
- [ ] A corpus model with instances.
- [x] An MCP tool for each command (`load_family`, `create_family_type`, `set_family_type`, `place_family_instance`, `set_family_instance`, read-only `get_family`).

## Verify
```
cargo test -p ferro-core family
cargo test -p ferro-core formula
cargo test -p ferro-io ffa
cargo test -p ferro-io --test roundtrip
cargo test -p ferro-kernel --test family
python3 scripts/gen_family_previews.py --check   # bundled previews are current
python3 scripts/gen_mep_accessories.py --check    # bundled valves and dampers are current
python3 scripts/gen_doors_windows.py --check      # bundled doors and windows are current
python3 scripts/gen_furniture.py --check          # bundled furniture is current
python3 scripts/gen_casework.py --check           # bundled casework is current
python3 scripts/gen_mep_terminals.py --check      # bundled terminals and plumbing fixtures are current

python3 scripts/gen_vn_pack.py --check            # the Vietnam pack (library/vn/) is current
python3 -I scripts/gen_tables.py --check          # bundled tables and desks are current
python3 -I scripts/gen_beds.py --check            # bundled beds and sleepers are current
python3 -I scripts/gen_storage.py --check         # bundled storage furniture is current
python3 -I scripts/gen_seating.py --check         # bundled chairs and seating are current
python3 -I scripts/gen_utility.py --check         # bundled bathroom, support and utility objects are current
python3 -I scripts/gen_decor.py --check           # bundled decor (vases, pots, frames, mirrors, clocks) is current
python3 -I scripts/gen_tableware.py --check       # bundled kitchen and dining tableware is current
cargo test -p ferro-cli --test corpus             # after any bundled family geometry change
scripts/ferro-check                               # FULL, not --quick, before handing off any bundled-content change
python3 -I scripts/library_index.py --check   # after any change under library/
```

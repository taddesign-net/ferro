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

- M7-24.15: when a family becomes Direct, "drives geometry" cannot mean "a form or plane reads it". Basic Door's `panel_bottom` reads `[Offset]`, yet `ferro.family.offset` places the instance, so `make_direct` always keeps the placement offset and the material. MEP connector parameters are kept for the same reason.

- M7-24.15 verify: dropping a family's width and height broke every caller that reads door/window size by parameter key (`create_opening` → `sized_type`, `opening_size`), so no second Direct door could be placed and opening checks went blind. A Direct door or window takes its size from its geometry (`FamilyDefinition::direct_opening_size`, the frozen host-cut rectangle). An explicit width or height for it is refused with `ferro.family.parameter_dropped`. Before dropping a parameter, grep its `keys::` constant for readers outside the family.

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
```

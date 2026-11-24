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

## Interfaces
- [bim-model](bim-model.md): types and instances.
- [interop](interop.md): `.ffa`, the Revit family operation, IFC type objects.
- [drawing-tools](drawing-tools.md): placement tools.
- [app-ui](app-ui.md): the library browser and the family editor.

## Done
- [x] ADR accepted and glossary updated (ADR 0013).
- [ ] Format and migration in place.
- [ ] A corpus model with instances.
- [ ] An MCP tool for each command.

## Verify
Planned: these targets exist once M7-7.3.2 and later leaves land.
```
cargo test -p ferro-core family
cargo test -p ferro-io --test roundtrip
cargo test -p ferro-cli --test corpus
```

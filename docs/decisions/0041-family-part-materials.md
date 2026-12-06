# 0041. Family part materials and multi-form bodies

- **Status:** Proposed (coordinator, 2026-12-05; the director agreed to the ADR being written, not yet to its content)
- **Date:** 2026-12-05
- **Affects:** ADR 0013 §2.2, §2.5, §6, §7.1; ADR 0030 §1 (Direct families); ADR 0040 §8; `docs/families/README.md`

## Context

ADR 0040 §8 asks every library family to carry PBR materials per part
(wood top, metal legs, glass, fabric). Two pieces of work found the same
gap (M7-7.12.53 generator families, M7-7.12.51 Revit converter):

1. A form's `material` names a parameter (ADR 0013 §2.5). An `ElementRef`
   parameter can only hold a document element id. Nothing links it to an
   entry in the `.ffa` `materials` array. `validate` does not check the
   name it points to.
2. `materials` is "Material body as in .fro.json" (§6). The exact shape is
   not written down, and `load_family` keeps the array but never imports
   it, although §7.1 says loading adds the materials the document is
   missing.
3. Nothing reads a form's material: not regeneration, the viewport, nor
   IFC / Revit export. Every family instance draws in its category colour.
4. The forms of a family instance are separate solids, never unioned
   (families lesson M7-7.12.13). `validate_solid` and `ferro-cli check`
   test the instance body as one solid, so two forms that touch fail
   with `ferro.topo.self_intersecting`. Generators work round it with a
   1 mm joint. Converted Revit families cannot: their parts touch.
5. A Direct family (ADR 0030 §1) has one fixed form named `Direct`.
   `direct_body()` finds only that form. The converter writes one fixed
   form per material, so `is_direct()` is true but Direct editing fails.

## Decision

1. **Binding.** A material parameter is a type or instance parameter with
   data type `ElementRef` that some form names in `material`, or that
   has the key `ferro.family.material`. In a `.ffa`, its `default` and
   any type's value for it may be a **string**: the `uid` of an entry in
   the file's `materials`, or that entry's `name`. A number keeps today's
   meaning (an element id, documents only). `validate` fails with
   `ferro.family.unknown_material` when a string names no entry, and with
   `ferro.family.unknown_reference` when a form's `material` names no
   parameter, or a parameter that is not `ElementRef`.
2. **Entry shape.** A `materials` entry is `{uid, name}` plus the
   `Material` body fields exactly as `.fro.json` writes them (`color`,
   `roughness`, optional `appearance`, `physical`, `thermal`,
   `environmental`, `cost`). Unknown keys are ignored (§6.1). Image
   mappings may name only files inside the same pack folder. A
   converter on the user's machine may point at local files (D-66), and
   such a family is never shipped.
3. **Loading.** `load_family` imports each entry the document does not
   yet have, matching by `uid` and then by name (ADR 0013 §6: an existing
   project material is kept). It then turns every string default and type
   value into the document element id, in the same transaction. A
   material used by no parameter is not imported. Saving a family back to
   `.ffa` writes the strings again: the `uid` of the referenced material,
   and its entry.
4. **Drawing and export.** A form draws with the material its parameter
   resolves to. Then `ferro.family.material`, then the category
   material. Coarse, medium and fine use the same rule. IFC export
   writes one `IfcMaterial` per used material on the type's
   representation items. The Revit link sends the material per solid. The
   same resolution feeds quantities by material.
5. **Bodies are a set of form solids.** An instance's body at a detail
   level is the list of its non-void form solids, one per form, after
   voids. Each is validated alone. Two forms may touch or overlap; that
   is never `self_intersecting`. Volume and area quantities add up the
   solids. The 1 mm joint rule (lesson M7-7.12.13) is no longer needed
   for validity. Generators may keep it for looks. Host cuts and
   picking are unchanged.
6. **Direct families with several forms.** A family is Direct when every
   non-void form is fixed (unchanged). `make_direct` writes one fixed form
   per resolved material, named `Direct` for the first and
   `Direct · <material name>` for the rest, instead of a single form.
   `direct_body()` becomes `direct_forms()`. A Form command acting on an
   instance edits the fixed form that owns the picked face or edge.
   Face and edge ids are taken per form, so an id is a pair
   (form, id). An edit that would move geometry from one form to
   another is out of scope; it fails with
   `ferro.family.direct_cross_form`.
7. **Format.** These are reader-side meanings of existing keys, with no
   new key. `format_version` stays 1 while `.ffa` is unreleased. Interop
   decides at merge whether the string values need a bump.

## Alternatives considered

- **A new `material` key on each form holding the entry `uid`.** Rejected:
  it bypasses parameters, so a user could not swap the top's wood per
  type, which Revit users expect.
- **Union each material's solids in the converter through the kernel.**
  Rejected as the main fix: touching parts of different materials would
  still fail, and generator families would still need the joint. The
  converter may still union same-material solids to keep files small.
- **Keep one `Direct` form and give up per-material parts on conversion.**
  Rejected: converted families would lose their materials, against
  ADR 0040 §8.

## Consequences

- Leaves, one team each, in this order:
  - families: §1 validation, §3 load import, and §6 Direct with several
    forms, in `model/family*.rs` (review: bim-model);
  - interop: `.ffa` read and write of string values and the entry shape;
  - bim-model: §5 per-form validation and quantities, with `ferro-cli check`
    following (qa-release);
  - viewport-render: §4 drawing;
  - interop: IFC and the Revit link.
- Wave 1 and the converter already write the right shape (one parameter
  per part, an entry of the same name). Once §1 lands they only add the
  string defaults. Generators then name a bundled material set (wood,
  metal, fabric, glass, ceramic) that ships in each pack.
- Tests: a family whose parts touch passes `check`; a type that switches
  the top material redraws only the top; a missing entry name fails
  `validate`; load into a document that already has *Oak* keeps the
  document's *Oak*.

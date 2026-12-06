# 0039. Revit family conversion (`.rfa` → `.ffa`)

- **Status:** Accepted (the director, 2026-12-06, in chat: "spec main + the
  existing converter code"). Q1 is answered by ADR 0040; Q2 and Q3 take the
  recommended answers (all three detail levels; flatten nested families).
- **Date:** 2026-12-05
- **Affects:** D-108 (this ADR); details D-66 (Revit library reuse) and D-43
  (`.rfa` only through the add-in); amends ADR 0013 §2 (definition settings),
  §6 (`.ffa` keys), §10 (Revit import) and §12 (licence gate); 06-interop
  (`.ffa` version step); team docs interop, families, qa-release
- **Reviewers:** interop, families, qa-release. The director accepts.

## Context

The director has a large Revit family library and a Windows PC with Revit. They
want it converted to `.ffa` there, in bulk, so the families can be placed in
Ferro. D-66 already says *how* in one line: a Revit add-in batch-converts `.rfa`
types on the user's machine, and Ferro never redistributes converted content.
ADR 0013 §10 covers only instances met during a project import (one `fixed`
form per type, `source: revit`). Nothing specifies a bulk run, the uids of a
converted family, its parameters, its provenance and licence, or how a pack of
converted families is checked.

`.rfa` is a closed format. Only Revit itself can open it and evaluate its types.

## Decision

### 1. Route: the add-in extracts, the Rust core writes

- A new add-in command **Export Families to Ferro** (ribbon tab "Ferro") takes
  a folder of `.rfa` files and an output folder. It runs without a project
  open and without the Ferro app.
- For each `.rfa`, the add-in (C#, owned by interop) opens the family
  document, and for each `FamilyType`: makes it current, regenerates, and
  extracts what §3 lists into one **extraction file**
  `<name>.rfa.json` (UTF-8 JSON, Revit internal units, `"units": "revit"`).
  Then it closes the document without saving. The add-in never decides
  Ferro semantics.
- `ferro_ffi.dll` (file mode, as today) turns each extraction file into an
  `.ffa`: `ferro-revit` maps it (§3), converts units at this edge (feet →
  mm, radians stay), builds the `FamilyDefinition`, regenerates every type
  with `ferro-core` to prove it, and writes it with `ferro-io`. A family that
  fails regeneration is not written.
- The same Rust step runs from `ferro-cli convert-rfa-json <dir> --out <dir>`,
  so the mapping is tested on macOS and Linux from stored extraction files,
  with no Revit (*recommended*: interop commits a few small extraction
  fixtures, made from families the team authors itself, never from third-party
  content).
- The run writes `convert-report.json` next to the output: one row per file,
  `status` `converted` | `partial` | `refused`, its failure codes, the type
  count and the time taken. A run can be resumed: a file whose output `.ffa`
  is newer than its `.rfa` is skipped.

### 2. Identity: uids that survive a re-conversion

A second conversion of the same `.rfa` must reload the family (ADR 0013 §7.1,
same `uid`), not add a copy. All uids are UUID v5, *recommended*:

- family `uid` = v5(Ferro-Revit namespace, `"rfa:" + <family name>`), the
  family name being the `.rfa` file name without its extension (amendment 1);
- `FamilyType` uid = v5(family uid, type name);
- `ParameterDefinition` uid = the shared parameter GUID when the parameter is
  shared, otherwise v5(family uid, `"param:" + parameter name`);
- material uid = v5(namespace, `"mat:" + material name`), so the same Revit
  material in many families becomes one Ferro material on load (ADR 0013 §6:
  matched by uid, then name).

Renaming a type or a non-shared parameter in Revit therefore makes a new uid;
that is accepted.

### 3. What is converted

| Revit | Ferro |
|---|---|
| family category (`OST_*`) | `category` by the ADR 0015 table; an unmapped category is `refused` with `ferro.revit.family_category_unmapped` |
| `FamilyPlacementType`, template host | `host` (ADR 0013 §4): wall, floor, ceiling, roof, face, level, work plane |
| each `FamilyType` | one `FamilyType` with its parameter values |
| type and instance parameters | `ParameterDefinition`s: length (mm), angle (rad), number, integer, text, yes/no, material; other storage types are kept as text with warning `ferro.revit.family_parameter_as_text` |
| formulas | not evaluated; values are baked per type, and the formula text is kept in the definition's `revit.formulas` map for later re-parametrisation (D-66 "AI re-parametrises") |
| geometry per type, per detail level Coarse / Medium / Fine | `fixed` forms (triangulated `Body`s, as ADR 0013 §10 import) with `detail` set (ADR 0013 §2); identical geometry at several levels is one form with several `detail` entries |
| symbolic lines and masking in the plan view | symbolic lines (ADR 0013 amendment *symbolic lines*) |
| host cut (doors, windows, openings) | `host_cut` `rectangle` from the family's opening cut; when it is not a rectangle, `host_cut` `forms` with the cut as a named void form (ADR 0013 §2.6) |
| nested families | flattened into the parent's forms in this ADR; shared nested families are listed in the report |
| materials | PBR `Material`s by the D-66 rule: colour and scalars convert, Autodesk texture files stay on that machine and are not referenced |
| preview image | the `.ffa` thumbnail |
| `revit.family_name`, type names | kept in `revit`, so a Ferro → Revit export finds the original family (ADR 0013 §10) |

A type whose geometry is empty at every detail level makes the file `partial`
(`ferro.revit.family_geometry_empty`); a file Revit cannot open is `refused`
(`ferro.revit.family_open_failed`). The four codes in this section are stable
strings.

### 4. Provenance and licence fields

The definition gains one `provenance` object (stable keys), written only by the
converter:

```json
"source": "revit",
"provenance": {
  "rfa_name": "M_Door-Single-Panel.rfa",
  "revit_unique_id": "…",
  "revit_version": "2025",
  "converter_version": "0.9.0",
  "licence": "proprietary",
  "redistributable": false
}
```

- `licence` is an SPDX id or `proprietary`; `redistributable` defaults to
  `false`. The converter never guesses them: the run takes them as options for
  the whole folder (the person running it states what they own).
- No timestamps and no machine paths, so a re-conversion of an unchanged
  `.rfa` is byte-identical.
- This is a new `.ffa` key: interop assigns the next `.ffa` format version
  with a migration step that reads older files with no `provenance`.

### 5. Where converted families go, and the library gate

- *Recommended default:* the output is a **private pack** in the user library
  (`~/.ferro/families/<pack>/`, ADR 0013 §12), with a `pack.json` whose
  `licence` is the run's licence. The panel shows it like any pack.
- The repository's `library/` (shipped packs) refuses any family with
  `source: revit` unless `provenance.redistributable` is `true` **and** its
  `licence` is in the pack's allowed list. families owns this gate in
  `scripts/` index checks (with qa-release, who owns `scripts/`); today's rule
  (ADR 0013 §12: "no shipped family may derive from Revit or manufacturer
  content") stays the default until the director answers Q1.
- families curates a converted pack before anyone else uses it: categories,
  names by the glossary, hosts, which types to keep, duplicates against Ferro
  Standard.

### 6. Bulk check

`ferro-cli check-library <dir>` (qa-release) loads every `.ffa`, regenerates
every type at every detail level, places one instance of each on its host in a
scratch document, and reports failures, timings and file sizes per family. It
needs no Revit and runs on any OS. It is the acceptance gate for a converted
pack, and families reads its report while curating.

### 7. Owners and order

1. interop: the add-in command and extraction file (`revit-addin/`); the
   `ferro-revit` mapping, `ferro_ffi` entry and `ferro-cli convert-rfa-json`
   (with qa-release reviewing the CLI surface); the `.ffa` version step and
   `provenance`. Starts after M7-24.27.
2. qa-release: `ferro-cli check-library`.
3. families: the library gate and curation of the first converted pack.
4. The director: the live run on the Windows PC with Revit, on a small folder
   first (10 families of mixed categories), then the whole library.

## Alternatives considered

- **Read `.rfa` directly** (OLE compound file): closed and undocumented, the
  types cannot be evaluated without Revit. Rejected.
- **Autodesk Platform Services Design Automation for Revit** (cloud Revit):
  no Revit PC needed, but paid per use, uploads the library to a third party,
  and needs an Autodesk app account. Rejected while a Revit PC exists.
- **Export families as IFC, import IFC:** loses types, parameters, hosts and
  detail levels. Rejected.
- **Write `.ffa` in C# in the add-in:** duplicates the writer and skips the
  Rust regeneration proof; the add-in would hold mapping logic (ADR 0002
  requires the C# add-in to hold none). Rejected.

## Consequences

- A converted family behaves like any loadable family; its geometry is fixed
  per type until it is re-parametrised.
- Re-running the converter after editing the `.rfa` files updates the pack in
  place, and `load_family` offers *Update available* in projects.
- Converted content stays private by default; shipping any of it needs an
  explicit licence statement and the library gate.

## Open questions for the director

1. **Q1. Redistribution.** Is the converted library for the director's own
   use only (private pack, *recommended* default), or should part of it ship
   in Ferro? Shipping needs the director to own the rights to those `.rfa`
   files (made in-house, not Autodesk or manufacturer content) and amends D-66.
2. **Q2. Detail levels.** All three (Coarse / Medium / Fine, *recommended*)
   or Medium only, to keep files small?
3. **Q3. Nested shared families.** Flatten (*recommended* now), or convert
   them as separate families and nest them later (needs nested families in
   Ferro, not yet specified)?

## Answers (2026-12-06)

- **Q1:** ADR 0040. The `.rfa` families Ta.D owns ship in the Ta.D pack
  `library/tad/` (`LicenseRef-TaD-Library`, `redistributable: true`); all
  other converted content stays in private packs.
- **Q2:** all three detail levels.
- **Q3:** flatten nested families.
- The converter written before this ADR (`m7/interop-rfa-export`, M7-7.12.51)
  is adapted to it under M7-7.12.33, not rewritten.

## Amendment 1 (2026-12-06): family uid from the family name

The first live run (12 Ta.D families, Revit 2026) gave all 12 families the
same uid: in a family document `OwnerFamily.UniqueId` is the same constant
(`da0cea1e-82fa-11d3-a7db-00105aa73639-00000011`) in every `.rfa`, so it
cannot identify a family. The family uid is therefore
v5(namespace, `"rfa:" + <family name>`), the family name being the `.rfa`
file name without its extension (no folder, so no machine path). Renaming
the `.rfa` makes a new family, as renaming a type already does.
`provenance.revit_unique_id` is dropped from the uid inputs and is no longer
written (it carried no information); the key stays readable in format 3
files. Parameter and material uids are unchanged; a non-shared parameter's uid
follows the new family uid.

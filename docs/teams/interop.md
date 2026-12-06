# interop

Files, IFC, OBJ/glTF, Revit, FFI, the C# add-in.

## Owns
- `crates/ferro-io/**`
- `crates/ferro-revit/**`
- `crates/ferro-ffi/**`
- `revit-addin/**`
- Since ADR 0019: IFC distribution ports (`IfcDistributionPort`, `IfcRelConnectsPorts`), systems (`IfcDistributionSystem` / `IfcDistributionCircuit`) and the Revit MEP mapping (`Pipe` / `Duct` / `CableTray` / `Conduit` / flex, fittings, `Connector.ConnectTo`, system types).
- `crates/ferro-worksharing/**` (central folder, change sets, ownership, sync, history; ADR 0020 §7, from M7-15.2)

## Read first
- Foundation 06 §6.1, §6.3 and §6.4.
- D-13, D-21, D-56…D-58, D-75.
- ADR 0002, ADR 0004 §1.5 and §1.6, ADR 0006 (exports of combinations), ADR 0020 (worksharing: §4 central, §5 change set, §10 mapping).
- [`revit-addin/README.md`](../../revit-addin/README.md).

## Rules
- Unit conversion happens only here. Feet and Revit names live in `ferro-revit`.
- The C# add-in holds no geometry or mapping logic. The planner decides, and FNV-1a signatures keep the add-in stateless.
- The IFC GlobalId is the element `Uid`.
- A central is a folder written by temp file + atomic rename and exclusive create; never open a `.fro` from several machines (ADR 0020 §4.1).
- The change format is a wire format from M7-15.2 on: its paths are stable strings.
- Exports are deterministic: exporting twice gives the same output, and `ferro-cli check` tests this.
- When a new saved field would be dropped or refused by an older reader:
  - bump `FORMAT_VERSION`;
  - add a migration step, tested on saved fixtures.

  A newer file than the reader knows is refused with `ferro.io.version`.
- File keys are never renamed.
- An element that cannot be sent gets an explicit warning code (`ferro.revit.cut_not_sent`, `ferro.revit.join_not_sent`). Never drop it silently.
- Generated and snapshot files use LF.

## Never
- Put a local `ElementId` or local id in any exported identifier.
- Export voids or views to IFC.
- Delete types on the Revit side.

## Lessons
- M5-27.4, M5-22.3: bump the format even when nothing breaks. Format 6 readers would silently drop `pinned`, so format 7 is a no-op bump. Format 5 was the same.
- M5-15.9 (open): an unnamed element exports the IFC `Name` `"walls #<local id>"`, which changes when ids are renumbered on load. Use the uid.
- 2d8081c, 7251a65: Windows CRLF broke snapshots and generated files. Pin LF and compare without CR.
- M7-24.27: the `family_instance` op sent point, offset and rotation but not the flips, so a flipped instance arrived in Revit unmirrored, and no test noticed. When an op places a Ferro element, check every placement field of the element (point, rotation, `up`, flips, host offset) against the op in a plan test, plus a pretend snapshot that reads them back. Send `false` flags as absent keys so unflipped ops keep their signatures.
- M3: the add-in is compiled in CI but has never run inside Revit. Floors are recreated, not sketch-edited. Revit 2024 and older need a .NET 4.8 target.
- M5-24.3: IFC site angles use compound degrees: −33.87° is `(-33,-52,-12,0)`. Test negative values.
- M5-5.6: IFC and Revit exports of a design-option combination must pass the session's kernel, or the cuts vanish.
- M7-20.4 (format 10, openings → Basic Door / Basic Window instances):
  - A step that rewrites elements must also rewrite design option layers: they hold whole elements (`/elements/<uid>`) and field edits (`/elements/<uid>/body/width`) in the change format.
  - Elements a step adds get `Uid::from_name` uids, so the same file always migrates to the same bytes.
  - Derived data of rewritten elements is filled after assembly (`migrate::after_load`) for those elements only. A full regeneration without a kernel would drop the `cut` rows of walls.
  - A value equal to 0 is not a value equal to the default. Basic Window's offset defaults to 900, so a window with sill 0 must store `ferro.family.offset` = 0. Omit a value only when it equals the family default (found by bim-model in M7-20.3).
  - Opening a `.fro` rewrites SQLite header bytes (WAL). A test that a failed load left the file alone compares the data, not the bytes.
  - Doors and windows are no longer `ElementBody::Opening`. Every reader that matched on `Opening` silently lost them: the IFC writer kept `IfcDoor` / `IfcWindow` but dropped their `IfcOpeningElement`, `IfcRelVoidsElement` and `IfcRelFillsElement`. Read doors and windows only through `model::opening::{opening_kind, opening_size}`, and test the void and fill counts, not just the door count. Test fixtures must look up ids (`create_opening` now adds family and type elements, so later ids shift).
- M5-6.1 (found on `m7/wave5`): after M7-20.4, `create_opening` makes a door `FamilyInstance`, but `ferro-revit` import still matched only `ElementBody::Opening`. Every re-import re-sent the doors as changed, and a door deleted in Revit stayed in Ferro. Read doors and windows through `model::opening::{opening_kind, opening_size}`, never by body. Run `cargo test -p ferro-revit` after any format migration.
- M7-15.2.2 (kernel verify): "clippy clean" was reported from `cargo clippy ... | grep '^error'`, but cargo colours its output, so the escape codes hid `error:` and the grep matched nothing. Judge cargo runs by exit code (`; echo $?`), on the committed head, with `--all-targets`.

- M5-15.13 (IFC4 schema errors found by M7-7.13.6's validation, present since M3 / M5):
  - The `IFC4` schema is ADD2 TC1: `IfcCartesianPointList3D` has one attribute. The IFC4.3 `TagList` (`,$`) made every tessellated export fail schema validation.
  - A roof or stair whole is written without a body (its aggregated parts carry it), but its mesh shape was still written: an `IfcProductDefinitionShape` no product uses breaks the inverse `ShapeOfProduct [1:?]`.
  - Validate the whole file with IfcOpenShell both ways, `python -m ifcopenshell.validate f.ifc` and `--rules` (needs `pytest` in the venv), not only the entities a change adds. `crates/ferro-io/tests/ifc_schema.rs` checks attribute counts and unused shapes in `cargo test`, and its ignored `write_tessellated_ifc` writes the file to validate.
- M7-7.13.6 (annotation to IFC and Revit):
  - Only IfcOpenShell `--rules` (see M5-15.13) catches value rules such as `IfcFontWeight.WR1`: bold is `'700'`, never `'bold'`, even where an ADR names the word.
  - An untracked file with public items makes `scripts/ferro-check` fail on `docs/api/TREE.md out of date`. Move work in progress out before a check of another branch.
- M7-24.12.2 (soft / hidden edges, format 13): keys that join an unreleased shared step skip files already saved at that version, so the step's data rewrite also runs on a file at that version that lacks the key (`migrate()`'s `version == 13` guard). Write migrations on the raw JSON, not through a core type's load fallback: the fallback may go, the migration must not. Compare migrated documents by saved text: `Document.version` counts edits and differs after a reload.
- M7-7.12.21 (`.ffa` v2): writers always write the current `.ffa` version, so a bump breaks `every_library_family_reads_and_writes_back_byte_identical` until every bundled file and every `scripts/gen_*.py` writes it too (one regeneration commit for families). Prove the edit is only the version with each generator's `--check`, and grep tests for a hard-coded `"format_version": <n>` replace (library.rs had one).
- M7-24.17 (Direct families): a Direct family drops its width / height parameters, so the IFC writer's `length_by_key(WIDTH / HEIGHT)` wrote `OverallWidth` / `OverallHeight` 0 for its doors. Read door and window sizes through `model::opening::opening_size` (it falls back to the Direct size), never by parameter, in IFC and Revit alike.
- M7-15.2.9 harness bugs (sync): `synced_seq` means "every set up to here is read", never "the last seq I wrote": a sync that stopped at a fresh claim and still wrote moved `synced_seq` past sets it never read (lost update). Don't write past a set you have not read at all: a first fix that wrote past the claim and kept `synced_seq` behind still wrote over other copies' unread sets without merging them (qa-release's ✗: a delete and a rename behind one claim made a set that no longer applies, the central was unusable). Refuse with `central_busy` while a fresh claim blocks the pull. And identical edits on both sides are not conflicts but must not be applied twice (`Remove` twice fails `ferro.change.missing`).
- M7-15.2.5 (ownership): `cargo test -p <crate> <word>` filters on the test path (`module::tests::name`), not on the file under `tests/`. Tests named by an accept command go in a module with that word in its path (`ownership::tests` via `#[path = "ownership_tests.rs"]`), else the accept run passes with 0 tests.
- M7-15.2.18: `change::conflicts` compares paths only, so a delete on one side and a new reference on the other merged into a dangling reference. A per-path fix was not enough (qa-release ✗): a door's tag, or a wall and its door resolved apart, still dangled. Resolve a deleted element with everything that refers to it, transitively, as one conflict entry with one side. Test a merge rule with chains (door + tag), both sync orders × both sides, and 100 random sessions on several seed ranges.
- M7-7.13.14 (Revit → Ferro annotation): a tag goes with its tagged element, so `delete_elements` listing a deleted wall's door and that door's tag failed (`element #n does not exist`) and deleted nothing. A dimension instead keeps its last points. Before one delete, drop every element another listed delete already takes (`import_annotation::refers`), and test a wall deleted together with its door, tag and dimension. Read annotation only when the snapshot's `annotation` block is present: an older add-in's snapshot must not delete Ferro annotation.

## Interfaces
- [bim-model](bim-model.md): every new field or element.
- [families](families.md): `.ffa`, family instances.
- [ai-agents](ai-agents.md): the Ferro Link tools `revit_plan` and `revit_import`.
- [qa-release](qa-release.md): the CI revit-addin job.

## Done
- [ ] Round-trip test, plus a migration fixture if the format changed.
- [ ] Two exports are byte-identical.
- [ ] IfcOpenShell validation for IFC changes.
- [ ] The add-in builds.

## Verify
```
cargo test -p ferro-io --test roundtrip
cargo test -p ferro-revit
dotnet build revit-addin/FerroRevit.csproj -c Release
```

# Ferro for Revit

Two-way link between Ferro and Revit 2025+ (ADR 0002). The add-in is a thin
C# shell: what to create, update or delete is decided by the Rust core
(`crates/ferro-revit`), reached over **Ferro Link** (the Ferro app open on the
same computer) or through `ferro_ffi.dll` (a `.fro.json` file).

```
Revit ── FerroRevit.dll (C#) ── Ferro Link (TCP, localhost) ── Ferro app ── ferro-revit
                             └─ ferro_ffi.dll (file mode) ──────────────── ferro-revit
```

## Buttons (ribbon tab "Ferro")

| Button | Does |
|---|---|
| **Pull from Ferro** | Brings levels, materials, wall / floor types, walls, floors, doors, windows and Forms (as DirectShapes) into Revit. Unchanged elements are skipped. Without the Ferro app open, asks for a `.fro.json` file. |
| **Push to Ferro** | Sends Revit levels, types, walls, floors, doors and windows to the open Ferro app. Changes arrive there as one proposal (Accept / Reject). New Revit elements get linked to their new Ferro elements. |
| **Live sync** | Pulls automatically within seconds whenever the Ferro model changes. |

Doors and windows use the first door / window family loaded in the project,
with one type per size ("Ferro 900 x 2100 mm"). Load the families you want
first. A family edited freely in Ferro (Direct, ADR 0030 §1) is built as its
own loadable family instead (see Status).

## Install

From a Ferro release: copy the `revit-addin` folder anywhere, then copy
`Ferro.addin` to `%AppData%\Autodesk\Revit\Addins\2025\` and edit its
`<Assembly>` to the full path of `FerroRevit.dll`. Keep `ferro_ffi.dll` next to
`FerroRevit.dll`.

## Build

```bash
cargo build -p ferro-ffi --release            # ferro_ffi.dll
dotnet build revit-addin/FerroRevit.csproj -c Release
```

The project references Revit 2025 API reference assemblies from NuGet
(`Nice3point.Revit.Api.*`), so it builds without Revit installed (CI does).

## Status

- [x] Ferro → Revit: levels, materials, types with layers, walls (line / arc,
      top constraint, location line), floors with holes, doors, windows, Forms
- [x] Revit → Ferro: levels, types, walls, floors, doors, windows; deletions
- [x] Live pull
- [x] Phases (ADR 0006): Phase Created / Phase Demolished set by phase name.
      The Revit API cannot create phases, so a Ferro phase missing in Revit
      renames the Revit phase at the same position, or is reported (add it in
      Manage > Phases). Revit → Ferro phases are not imported yet.
- [x] Worksets (ADR 0020 §10): user worksets created or renamed by uid / name
      and element worksets set (`ELEM_PARTITION_PARAM`) in a workshared model;
      one `ferro.revit.worksets_not_sent` warning otherwise. Revit → Ferro: user
      worksets by name and element assignments. Not run inside Revit yet.
- [x] Annotation (ADR 0016 §7): text note and dimension types, text notes,
      dimensions from wall / grid / door / window references, tags; each in
      the plan view of its level (the model needs one). Not run inside Revit yet.
      Revit → Ferro (`Snapshot` `annotation` block): text notes of floor plans
      come in as view text notes in the Ferro plan view of the same level (made
      when missing), with their type, text, format and leaders; linear
      dimensions whose references are imported wall faces or door / window
      references, and tags of imported elements. Notes in other views,
      dimensions with an unresolved reference and tags of elements Ferro lacks
      (rooms, linked) are reported in the import warnings. Not run inside Revit yet.
- [x] Direct families (ADR 0030 §1): a Ferro family whose geometry was edited
      freely is built from the Door / Window / Generic Model template, its
      solids added as `FreeFormElement`s, one family type per Ferro type
      (doors and windows: the template opening set to the Direct size), and
      loaded under the Ferro family name before the main transaction. Its
      doors and windows place that type; its free-standing instances are placed
      at their point, offset and rotation. Revit → Ferro: the family and type
      names come back; a Direct door moved in Revit moves (position, sill),
      its size stays the family's, a swapped family or type is reported and
      Ferro keeps its own. Not run inside Revit yet: the template origin and
      facing must match the Ferro family frame.
- [ ] Revit 2024 and older (.NET Framework 4.8)
- [ ] Roofs, rooms, grids, curved-wall openings, loadable families

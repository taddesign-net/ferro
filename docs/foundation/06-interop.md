# 6. Interop: file format, MCP, Revit, IFC

## 6.1 The `.fro` file (D-21, D-43)

| Extension | Content | Revit analogue |
|---|---|---|
| `.fro` | Project document | `.rvt` |
| `.ffa` | Family definition (parameters, reference planes and labels, forms, type catalog); UTF-8 JSON (ADR 0013 §6) | `.rfa` |
| `.fte` | Project template | `.rte` |
| `.fro.json` / `.ffa.json` | JSON interchange form of the same schema | — |

- A `.fro` file is a **SQLite database** holding one `Document`: element table,
  geometry blobs, command journal (D-29), snapshots and embedded assets.
  Saves are incremental and crash-safe.
- A **local copy** (ADR 0020 §4.3, format 13) is a `.fro` with a `worksharing`
  table: central folder, local copy uid, user name, last synced seq, closed
  worksets and the sync base (the central state at that seq, as `.fro.json`
  text). Full saves keep the table; *Detach* drops it. `.fro.json` never
  carries it. The central itself is a folder, never a `.fro` (ADR 0020 §4.1,
  `ferro-worksharing`).
- **Format 13** is one shared, unreleased step (ADR 0030 amendment 4 §3): it brings the
  local copy's `worksharing` table (above) and, on each body, `soft_edges` and
  `hidden_edges` (edge ids; soft edges draw only as silhouettes, hidden edges never
  draw; display only, Revit and IFC export unchanged). `migrate_v12_to_v13` writes
  `soft_edges` on every body without the key from the edges between two different faces
  of one smooth group, and the same runs on a file already at 13 that lacks the key;
  the migration writes no `hidden_edges`: a body without the key hides no edge (M7-24.12.2). Other keys of the release join 13 too
  (M7-7.12.21); the next step after a release is 14.
- The **JSON interchange form** (`.fro.json`) carries the same logical schema
  for AI agents, git diffs and external tools. Its top-level keys:

```json
{
  "format": "ferro",
  "format_version": 1,
  "app_version": "0.2.0",
  "project": { "units": {}, "info": {}, "origins": {}, "true_north_rad": 0.0 },
  "elements": [ { "uid": "…", "category": "walls", "type_uid": "…", "parameters": {}, "location": {}, "body": {} } ]
}
```

Rules:

1. Elements reference each other by **`Uid`** in files (never `ElementId`).
2. Keys are `snake_case` and stable. Removing or renaming a key requires bumping
   `format_version` and a migration function `migrate_v<n>_to_v<n+1>`.
3. Lengths are stored in mm, angles in radians, with no unit strings.
4. Readers must ignore unknown keys (forward compatibility).

## 6.2 MCP

- One `Command` = one MCP tool, same name and argument schema (chapter 4).
- Read-only tools (`list_elements`, `get_element`, `get_parameters`) do not open
  transactions.
- Tool arguments accept lengths as numbers (mm) or unit strings (`"3m"`), angles
  in **degrees** (agent-friendly), converted at the edge.
- Results return `uid`s alongside `id`s, plus any `Failure`s.
- Tool descriptions are written for an AI reader: purpose, units, preconditions,
  example.
- **`run_python { code, timeout_s? }`** (ADR 0005 part 2) is a host tool, not a
  command: it runs a Python script, written against the generated SDK
  (`doc`, `tools`, `ferro` predefined), as one transaction group: all or
  nothing, one undo step, one Proposal for agents without raised autonomy.
  Returns `{ok, stdout, stderr, result, changed, failures}`: output capped at
  64 KB per stream (`*_truncated: true` when cut), `result` = the script's
  `result` variable as JSON, `changed` = sorted ids of elements the script
  added, modified or deleted. Time limit 30 s by default, 300 s at most.
  Failure codes `ferro.python.*` (§4.5). Served by the app and by headless
  `ferro-mcp` / `ferro-cli` (same code, `ferro_mcp::python`); the journal
  entry of the group carries the script text (`scripts`, D-29).
  `in_design_option` (optional) sends every command of the script into that
  design option's layer (ADR 0006, `Session::execute_in_option`) unless a
  call names its own; in the app it defaults to the option the user is
  editing. The shared model is then untouched and `changed` names the option.
- **`cancel_python {}`** (ADR 0005, M5-14.7) stops the running script: its
  process tree is killed (as on a timeout), everything it did is rolled
  back and its `run_python` call fails with `ferro.python.cancelled`
  (output so far kept). Allowed for the user (in the app: Stop button, Esc
  twice) and the client that started the script; others get
  `ferro.python.not_allowed`. Returns `{cancelled: true}`, or
  `{cancelled: false}` when no script runs. `ferro-mcp` answers it (and the
  MCP `notifications/cancelled` of a waiting `run_python`) while it waits
  for the script; the Python SDK sends it on Ctrl+C during `run_python`.
- **Requests only a running script may send** (not MCP tools; stable
  names): `begin_transaction`, `commit_transaction`, `rollback_transaction`
  (savepoints, ADR 0005) and **`get_user_input {prompt, default?}`** (ADR
  0009, SDK `ferro.ask`): the app shows a small dialog and answers
  `{value}` (a string, or `null` when the user cancelled); the script's time
  limit is paused while it is open. A script also reads the selection with
  `get_selection` (SDK `doc.selection()`, the ids). Headless hosts
  (`ferro-mcp` / `ferro-cli` without the app) answer `get_user_input` with
  its `default` and `get_selection` with an empty list.
- **Plugins** (ADR 0009): a `PluginCommand` runs exactly like `run_python`
  (same host, one undo step named after its label, all or nothing,
  stoppable), committed as the plugin (actor kind `plugin`, the user's
  rights, never a Proposal). Format: `docs/plugins/` and `ferro_mcp::plugins`.
- **Target of a change** (ADR 0006, M5-14.8): every command tool and
  `run_python` take `in_design_option`: a design option id, or the string
  `"shared"` for the shared model. Omitted (or `null`): the option the user
  is editing in the app, else the shared model, for single commands and
  scripts alike. An agent's Proposal bar names the target ("into option:
  X" or "shared model").

## 6.3 Revit mapping

| Ferro | Revit |
|---|---|
| `Document` | `Document` |
| `Element.uid` | Stored on the Revit element in Extensible Storage (`FerroElement.Uid`, with the last sync signature); the Revit `UniqueId` is kept on the Ferro side of the sync state |
| `Category` | `BuiltInCategory` |
| `FamilyType` | `ElementType` / `FamilySymbol` |
| `WallType` / `FloorType` + `CompoundStructure` | Duplicated basic `WallType` / `FloorType` with `SetCompoundStructure`; layer functions map to `MaterialFunctionAssignment` |
| `Material` | `Material` (name, colour); `thermal` → Thermal asset, `physical` → Structural asset (`PropertySetElement`, SI converted with `UnitUtils`) |
| `Wall` | `Wall.Create` (+ `WALL_KEY_REF_PARAM`, `WALL_HEIGHT_TYPE` / `WALL_USER_HEIGHT_PARAM`, `WALL_TOP_OFFSET`); exterior on the left in both; an `attach` row to a roof → `Wall.AddAttachment(roof, Top)` |
| `Floor` | `Floor.Create` with curve loops; `FLOOR_HEIGHTABOVELEVEL_PARAM`; a `Slope` becomes the slope arrow and slope of `Floor.Create` |
| `RoofType` / `CeilingType` + `CompoundStructure` | Duplicated basic roof / compound ceiling type with `SetCompoundStructure` |
| `Roof` (footprint) | `NewFootPrintRoof`, then per footprint curve `set_DefinesSlope` / `set_SlopeAngle` / `set_Overhang`; `ROOF_LEVEL_OFFSET_PARAM` |
| `Roof` (extrusion) | `NewExtrusionRoof` on a `ReferencePlane` through the profile, extrusion start / end |
| `Ceiling` | `Ceiling.Create` with curve loops (and slope arrow); `CEILING_HEIGHTABOVELEVEL_PARAM` |
| `Opening` (door / window) | `FamilyInstance` of the first loaded door / window family, type duplicated per size, hosted by the wall |
| `Family` / `FamilyType` / `FamilyInstance` | Mapped Revit family (`revit.family_name`) or a family built by the add-in; `FamilySymbol`; `FamilyInstance` on its host (ADR 0013 §10) |
| Direct `Family` (ADR 0030 §1) and its instances | A loadable family built from the Door / Window / Generic Model template: its solids as `FreeFormElement`s in the family frame, one `FamilySymbol` per Ferro type (doors and windows: the template width / height set to the Direct size), loaded under the Ferro family name (`direct_family`). Its doors and windows place that symbol on the wall; its upright free-standing instances are placed at point, offset and rotation, then flipped (`family_instance`: `point`, `offset`, `rotation`, `flip_hand` → `flipHand()`, `flip_facing` → `flipFacing()`; a flip key is sent only when true, M7-24.27). Import: the snapshot names each opening's `family_name` and `type_name`; a Direct door comes back by position and sill only, a swapped family or type is reported and kept; `family_instances` (Ferro-tagged free-standing instances: `family_name`, `type_name`, `flip_hand` = `HandFlipped`, `flip_facing` = `FacingFlipped`, `pinned`, `workset`) bring the flips back through `set_family_instance`; an instance whose family or type was swapped in Revit is reported and keeps Ferro's flips (M7-24.28) |
| `Parameter` (built-in) | `BuiltInParameter` where one exists, otherwise shared parameter |
| `Level`, `Grid`, `ReferencePlane` | same |
| `WorkPlane` (ADR 0037) | `SketchPlane.Create` from its resolved plane; each view whose `work_plane` it is gets `View.SketchPlane` on the Revit view of the same name and type (`sketch_plane`). Revit cannot move a sketch plane, so a changed plane makes a new one; one with elements drawn on it is kept. IFC: not exported |
| `Form` (unclassified) | `DirectShape` (category Generic Models / Mass) |
| `Form` classified as Walls / Floors | `DirectShape` with that category, or a native element after `convert` |
| `Location::Point / Curve` | `LocationPoint / LocationCurve` |
| Internal Origin / PBP / SP | same |
| `MepCurve` + type (ADR 0019 §11) | `Pipe.Create` / `Duct.Create` / `CableTray.Create` / `Conduit.Create` / `FlexPipe.Create` / `FlexDuct.Create` with the type matched by name and the size parameters; insulation / lining via `PipeInsulation` / `DuctInsulation` / `DuctLining` (`mep_curve` operation) |
| MEP fitting | Mapped family, else `NewElbowFitting` / `NewTeeFitting` / `NewCrossFitting` / `NewTransitionFitting` / `NewUnionFitting` on the connected curves (`ferro.revit.fitting_substituted`) (`mep_fitting`) |
| MEP connection row | `Connector.ConnectTo` (`mep_connection`) |
| `TextNoteType` / `DimensionType` (ADR 0016 §7) | Duplicated `TextNoteType` / linear `DimensionType` (font, paper size, bold / italic / underline, arrowhead or tick mark, background); a text height override gets its own type `<type> <n> mm` (`text_note_type`, `dimension_type`) |
| `TextNote` | `TextNote.Create` in the Revit plan view of its level (a view-scope note: its Ferro plan view's level; Ferro views are not sent), alignment, rotation, wrap width, leaders, whole-text format; lower / title case sent transformed, content and case kept in `FerroText` storage (`text_note`) |
| `Dimension` | `NewDimension` from the anchors' references: wall side faces, grid curves, door / window `Left` / `Right` / `CenterLeftRight`; prefix, suffix, text override (`dimension`). Point references, other anchors, angular and non-plan dimensions → `ferro.revit.dimension_not_sent` |
| `AnnotationTag` | `IndependentTag.Create` by category (rooms `NewRoomTag`) with free leader end / elbow (`annotation_tag`). Annotation in a section or 3D view, or tagging an element that is not sent → `ferro.revit.annotation_not_sent`; model text without a level → `ferro.revit.model_text_not_sent` |
| `MepSystemType` / `MepSystem` | `PipingSystemType` / `MechanicalSystemType` by name or created; `NewPipingSystem` / `NewMechanicalSystem` (`mep_system_type`, `mep_system`) |
| `Workset` (user, ADR 0020 §10) | User `Workset` of a workshared model: found by the uid map on Project Information (`FerroWorksets`), else by name, else `Workset.Create`; renamed with `WorksetTable.RenameWorkset`; *Visible in all views* = `visible_by_default` (`workset`). Never deleted. A model that is not workshared gets no worksets and one `ferro.revit.worksets_not_sent` warning |
| `Element.workset` | `ELEM_PARTITION_PARAM` on every sent element (`workset_assignments`, after all elements); import reads each element's user workset by name. Revit ownership is never imported; view / family / standards worksets are not imported |
| Length mm | feet (convert at the C# / FFI edge only) |

Rules (ADR 0002):

1. Unit conversion to feet happens only in the Revit bridge (`ferro-revit`).
2. All mapping decisions are made in Rust (`ferro_revit::plan` /
   `ferro_revit::import`); the C# add-in only executes operations and reads
   the model.
3. Re-syncing updates elements matched by uid instead of duplicating them;
   unchanged elements (same signature) are not touched.
4. Changes coming from Revit enter Ferro as commands, as one proposal.

Stable strings of the add-in wire protocol (never renamed once released): the
operation kinds, including `direct_family` and `family_instance` (M7-24.17),
and the snapshot keys, including `family_name` and `type_name` on openings;
`flip_hand` / `flip_facing` on `family_instance` and the snapshot's
`family_instances` (M7-24.27).

## 6.4 IFC mapping (export since milestone 3; import milestone 4)

| Ferro category | IFC4 class |
|---|---|
| `Walls` | `IfcWall` |
| `Floors` | `IfcSlab` (`FLOOR`) |
| `Roofs` | `IfcRoof` (`HIP_ROOF`, `GABLE_ROOF`, `SHED_ROOF`, `FLAT_ROOF`), aggregating one `IfcSlab` (`ROOF`) per roof plane (ADR 0015 §3) |
| `Ceilings` | `IfcCovering` (`CEILING`) |
| `Rooms` | `IfcSpace` (Name = number, LongName = name) + one `IfcRelSpaceBoundary` per exported bounding element |
| `Stairs` | `IfcStair` aggregating `IfcStairFlight`s, `IfcSlab` `LANDING`s and `IfcMember` `STRINGER`s (`IfcRelAggregates`, ADR 0015 §3) |
| `Railings` | `IfcRailing` `GUARDRAIL` |
| `Levels` | `IfcBuildingStorey` |
| `Doors`, `Windows` | `IfcDoor`, `IfcWindow` |
| `Forms` (unclassified) | `IfcBuildingElementProxy` |
| `PipeCurves` / `FlexPipeCurves` | `IfcPipeSegment` (`RIGIDSEGMENT` / `FLEXIBLESEGMENT`) + `Qto_PipeSegmentBaseQuantities` (ADR 0019 §10) |
| `DuctCurves` / `FlexDuctCurves` | `IfcDuctSegment` (`RIGIDSEGMENT` / `FLEXIBLESEGMENT`) + `Qto_DuctSegmentBaseQuantities` |
| `CableTrays` / `Conduits` | `IfcCableCarrierSegment` (`CABLETRAYSEGMENT` / `CONDUITSEGMENT`) |
| `PipeFittings` / `DuctFittings` | `IfcPipeFitting` / `IfcDuctFitting` (`BEND`, `JUNCTION`, `TRANSITION`, `CONNECTOR`, `USERDEFINED` + ObjectType `CAP`) |
| `CableTrayFittings` / `ConduitFittings` | `IfcCableCarrierFitting` (`BEND`, `TEE`, `CROSS`, `REDUCER`, `USERDEFINED`) |
| Connectors / MEP connections | `IfcDistributionPort` nested by `IfcRelNests` (GlobalId from element uid + index) / `IfcRelConnectsPorts` (row uid) |
| `PipingSystems` / `DuctSystems` / `ElectricalSystems` | `IfcDistributionSystem` / `IfcDistributionCircuit` with members by `IfcRelAssignsToGroup`, served building by `IfcRelServicesBuildings` |
| `Worksets` (user worksets) | `IfcGroup` with `ObjectType` `'Workset'` (GlobalId = workset uid) and an `IfcRelAssignsToGroup` of its exported elements; derived worksets and ownership are not exported |
| `StructuralColumns`, `StructuralFraming` | `IfcColumn`, `IfcBeam` (braces `IfcMember`, ADR 0015 §3) |
| `RoomSeparationLines`, `ModelLines` | not exported (model lines optionally `IfcAnnotation`, ADR 0014 §4.1) |
| `TextNotes`, `Dimensions`, `AnnotationTags` | `IfcAnnotation` (ObjectType `TextNote` / `Dimension` / `Tag`) in its storey, `Annotation` representation of `IfcTextLiteralWithExtent` styled by `IfcTextStyle` and `IfcGeometricCurveSet`s; model text notes and dimensions by default, view annotation and tags with `IfcOptions::view_annotation` (ADR 0016 §7). Bold is `FontWeight` `'700'` (IFC4 `IfcFontWeight` allows no `'bold'`); the extent is estimated (0.6 × height per character, 1.2 × height per line) |

`Category::ifc_product_by_default` says which categories export as products.

`Uid` maps to `IfcGloballyUniqueId` (base64-compressed form of the same UUID).
Types map to `IfcWallType` / `IfcSlabType` / `IfcRoofType` / `IfcCoveringType` with `IfcMaterialLayerSet`;
openings to `IfcOpeningElement` + `IfcRelVoidsElement` + `IfcRelFillsElement`;
quantities to `Qto_WallBaseQuantities` / `Qto_SlabBaseQuantities` /
`Qto_RoofBaseQuantities` / `Qto_CoveringBaseQuantities`; the uid
also to `Pset_FerroCommon.FerroUid`. Material assets become
`IfcMaterialProperties`: `Pset_MaterialCommon.MassDensity`,
`Pset_MaterialThermal` (`ThermalConductivity`, `SpecificHeatCapacity`),
`Pset_MaterialMechanical` (`YoungModulus`, `PoissonRatio`,
`ThermalExpansionCoefficient`) and `Pset_FerroMaterial` for the rest
(strengths, emissivity, solar absorptance, vapour resistance, GWP per stage,
EPD source, price); a complete U-value becomes
`Pset_WallCommon` / `Pset_SlabCommon` / `Pset_RoofCommon` /
`Pset_CoveringCommon.ThermalTransmittance` on the type. SI
derived units are declared only when such data exists. Geometry is `IfcTriangulatedFaceSet`
in millimetres.

Loadable family instances export under their category's class with an
`IfcTypeObject` per `FamilyType` (ADR 0013 §9).

Views (§3.11) are neither exported to IFC nor synced to Revit yet.

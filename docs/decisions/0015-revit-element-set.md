# 0015. Revit element set

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** D-12, D-14, D-40, D-43, D-70, D-71, D-73, D-76; ADR 0001, 0002, 0004 §1 / §5, 0012, 0013, 0014, 0016, 0017, 0018; chapters 3, 4, 5; [catalog](../catalog/revit-elements.md); M7-7.5…M7-7.10

## Context

The owner wants every Revit element cloned, with Revit's own creation methods
and free SketchUp-style methods where every point snaps in 3D. The
[catalog](../catalog/revit-elements.md) lists the elements and their drawing
methods. Today `ferro-core` has bodies only for levels, walls, floors,
doors / windows and Forms. The `Category` enum
(`crates/ferro-core/src/model/category.rs`) is fixed by D-14 / D-40, and a new
category is a spec change. Without one decision, each element PR would invent its
own category strings, parameter keys, command names, relationships and export
rules.

The ADRs written alongside this one cover other parts of the request:
- ADR 0012: free 3D drawing grammar (Tab methods, ✓, auto-close, inference of level and host).
- ADR 0013: loadable families and the packaged library.
- ADR 0014: Rhino curves.
- ADR 0016: annotation.
- ADR 0017: `mirror_elements` / `align_elements`.
- ADR 0018: type edits.

This ADR does not repeat their content. It decides, for each element, what
the model holds and how it leaves Ferro.

## Decision

### 1. Element kinds

Each element belongs to exactly one kind. The kind decides where its geometry
comes from.

| Kind | Geometry | Examples | Type element |
|---|---|---|---|
| **System** | Generated in `ferro-core` from the instance's sketch / curve and its type (`GeometrySource::Parametric`, ADR 0004 §1) | wall, floor, roof, ceiling, stair, railing, ramp, toposolid, slab edge | `<Noun>Type` body (e.g. `RoofType`) |
| **Profile** | System-like core body (structural semantics in core) swept from a 2D `Profile` of its type. A type may later point to an ADR 0013 family for its look | column, structural column, beam, brace, isolated foundation | `ColumnType`, `BeamType`, `FoundationType` |
| **Loadable** | A family instance (ADR 0013): `Form` geometry from a `.ffa` | furniture, casework, plumbing, equipment, site / planting / parking, curtain-panel doors | `FamilyType` (ADR 0013) |
| **Sub-part** | Derived from its owner's data. Not an element and never saved. Per-part overrides live on the owner, keyed by a stable index | curtain grid lines, mullions, panels; stair runs, landings, supports; railing rails, balusters | type is data on the owner type |
| **Datum** | No body geometry; drawn as a datum (ADR 0008 §4) | grid, reference plane, level | none |
| **Spatial** | Volume computed from bounding elements; a placement point is the truth | room, area, space | none |
| **In-place** | A `Form` with a category (D-12, ADR 0004 §1.2) | in-place families, masses, generic models | Form Type (D-71) |

Every non-datum element also accepts a `Direct` source (ADR 0004 §1.2).
Parametric → Direct (freeze) works for every new body.

Rules for **Profile** elements. Columns, beams and footings carry structural
meaning: base and top constraints, slant, analytical line, attach. That
meaning has to be in core whether or not ADR 0013 has landed. So their bodies
are core bodies, and their types hold a built-in parametric profile:
- `rectangle {w, d}`;
- `circle {d}`;
- `i {h, b, tw, tf}` (I and H sections);
- `l`, `t`, `c` and `box {h, b, t}`, `pipe {d, t}`;
- `custom {Profile}`.

Once ADR 0013 lands, a type may point to a family. The instance stays a
`Column` / `Beam` / `Foundation`, placed with this ADR's commands; ADR 0013
§1 keeps these categories out of `place_family_instance`.

Rules for **Sub-parts** (as Revit curtain panels and stair runs). An override,
such as removing a mullion, swapping a panel type or changing a run's width, is
stored on the owner under a key that survives regeneration:
- grid line: its index from the owner's start;
- cell: `(u, v)`;
- run: its creation order.

IFC exports sub-parts as aggregated products (`aggregate`, ADR 0004 §5). Revit
creates them as native sub-elements.

### 2. Categories added

Stable strings follow the existing `#[serde(rename_all = "snake_case")]`
form. Each category maps to one Revit `BuiltInCategory` and a default IFC4
class (D-40). The variant is added to `Category::ALL` in the PR of its first
element. Nothing is added speculatively. In the "Form" column, ✓ means
`classifiable_form` is true and ✗ means a Form may not take the category
(spatial and line categories).

| Variant | Stable string | Revit | IFC4 default class | Form | Wave |
|---|---|---|---|---|---|
| `StructuralColumns` | `structural_columns` | `OST_StructuralColumns` | `IfcColumn` | ✓ | A |
| `StructuralFraming` | `structural_framing` | `OST_StructuralFraming` | `IfcBeam` | ✓ | A |
| `RoomSeparationLines` | `room_separation_lines` | `OST_RoomSeparationLines` | `IfcVirtualElement` (not exported) | ✗ | A |
| `CurtainPanels` | `curtain_panels` | `OST_CurtainWallPanels` | `IfcPlate` | ✓ | B |
| `CurtainWallMullions` | `curtain_wall_mullions` | `OST_CurtainWallMullions` | `IfcMember` | ✓ | B |
| `Ramps` | `ramps` | `OST_Ramps` | `IfcRamp` | ✓ | B |
| `StructuralFoundation` | `structural_foundation` | `OST_StructuralFoundation` | `IfcFooting` | ✓ | B |
| `SlabEdges` | `slab_edges` | `OST_EdgeSlab` | `IfcBeam` | ✓ | B |
| `Toposolid` | `toposolid` | `OST_Toposolid` | `IfcGeographicElement` | ✓ | B |
| `Site` | `site` | `OST_Site` | `IfcBuildingElementProxy` | ✓ | B |
| `Parking` | `parking` | `OST_Parking` | `IfcBuildingElementProxy` | ✓ | B |
| `Planting` | `planting` | `OST_Planting` | `IfcGeographicElement` | ✓ | B |
| `CurtainSystems` | `curtain_systems` | `OST_CurtaSystem` | `IfcCurtainWall` | ✓ | C |
| `WallSweeps` | `wall_sweeps` | `OST_Cornices` | `IfcBuildingElementProxy` | ✓ | C |
| `WallReveals` | `wall_reveals` | `OST_Reveals` | `IfcOpeningElement` | ✓ | C |
| `WallOpenings` | `wall_openings` | `OST_SWallRectOpening` | `IfcOpeningElement` | ✗ | C |
| `ShaftOpenings` | `shaft_openings` | `OST_ShaftOpening` | `IfcOpeningElement` | ✗ | C |
| `FloorOpenings` | `floor_openings` | `OST_FloorOpening` | `IfcOpeningElement` | ✗ | C |
| `RoofOpenings` | `roof_openings` | `OST_RoofOpening` | `IfcOpeningElement` | ✗ | C |
| `CeilingOpenings` | `ceiling_openings` | `OST_CeilingOpening` | `IfcOpeningElement` | ✗ | C |
| `RoofSoffits` | `roof_soffits` | `OST_RoofSoffit` | `IfcCovering` | ✓ | C |
| `Fascias` | `fascias` | `OST_Fascia` | `IfcCovering` | ✓ | C |
| `Gutters` | `gutters` | `OST_Gutter` | `IfcPipeSegment` | ✓ | C |
| `Areas` | `areas` | `OST_Areas` | `IfcSpace` | ✗ | C |
| `AreaBoundaryLines` | `area_boundary_lines` | `OST_AreaSchemeLines` | `IfcVirtualElement` (not exported) | ✗ | C |
| `Spaces` | `spaces` | `OST_MEPSpaces` | `IfcSpace` | ✗ | C |
| `StructuralBeamSystems` | `structural_beam_systems` | `OST_StructuralFramingSystem` | `IfcElementAssembly` | ✗ | C |
| `StructuralTrusses` | `structural_trusses` | `OST_StructuralTruss` | `IfcElementAssembly` | ✗ | C |
| `Casework` | `casework` | `OST_Casework` | `IfcFurniture` | ✓ | C |
| `PlumbingFixtures` | `plumbing_fixtures` | `OST_PlumbingFixtures` | `IfcSanitaryTerminal` | ✓ | C |
| `PlumbingEquipment` | `plumbing_equipment` | `OST_PlumbingEquipment` | `IfcBuildingElementProxy` | ✓ | C |
| `MechanicalEquipment` | `mechanical_equipment` | `OST_MechanicalEquipment` | `IfcUnitaryEquipment` | ✓ | C |
| `LightingFixtures` | `lighting_fixtures` | `OST_LightingFixtures` | `IfcLightFixture` | ✓ | C |
| `ElectricalFixtures` | `electrical_fixtures` | `OST_ElectricalFixtures` | `IfcOutlet` | ✓ | C |
| `ElectricalEquipment` | `electrical_equipment` | `OST_ElectricalEquipment` | `IfcElectricDistributionBoard` | ✓ | C |
| `SpecialtyEquipment` | `specialty_equipment` | `OST_SpecialityEquipment` | `IfcBuildingElementProxy` | ✓ | C |
| `FurnitureSystems` | `furniture_systems` | `OST_FurnitureSystems` | `IfcSystemFurnitureElement` | ✓ | C |
| `Entourage` | `entourage` | `OST_Entourage` | `IfcBuildingElementProxy` | ✓ | C |
| `Signage` | `signage` | `OST_Signage` | `IfcBuildingElementProxy` | ✓ | C |
| `FoodServiceEquipment` | `food_service_equipment` | `OST_FoodServiceEquipment` | `IfcBuildingElementProxy` | ✓ | C |
| `MedicalEquipment` | `medical_equipment` | `OST_MedicalEquipment` | `IfcMedicalDevice` | ✓ | C |
| `AudioVisualDevices` | `audio_visual_devices` | `OST_AudioVisualDevices` | `IfcAudioVisualAppliance` | ✓ | C |
| `VerticalCirculation` | `vertical_circulation` | `OST_VerticalCirculation` | `IfcTransportElement` | ✓ | C |
| `Roads` | `roads` | `OST_Roads` | `IfcCivilElement` | ✓ | C |
| `Hardscape` | `hardscape` | `OST_Hardscape` | `IfcCivilElement` | ✓ | C |
| `PropertyLines` | `property_lines` | `OST_SiteProperty` | `IfcAnnotation` (not exported) | ✗ | C |
| `Masses` | `masses` | `OST_Mass` | `IfcBuildingElementProxy` | ✓ | C |
| `MassFloors` | `mass_floors` | `OST_MassFloor` | `IfcVirtualElement` (not exported) | ✗ | C |
| `ModelLines` | `model_lines` | `OST_Lines` | `IfcAnnotation` (not exported by default; ADR 0014 §4.1) | ✗ | ADR 0014 (M7-7.11.6) |
| `Assemblies` | `assemblies` | `OST_Assemblies` | `IfcElementAssembly` | ✗ | C |
| `Parts` | `parts` | `OST_Parts` | `IfcBuildingElementPart` | ✓ | C |

**Existing categories reused.** These are used as they are:
- `Grids`, `ReferencePlanes`, `Roofs`, `Ceilings`, `Columns` (architectural), `Stairs`, `Railings`, `Rooms` (wave A);
- `Walls` (stacked and curtain walls are wall types);
- `Furniture`, `GenericModels` (adaptive components and model text);
- `Doors` / `Windows` (also curtain-panel doors and windows, which use their own category, as in Revit).

**No category of their own.** These are sub-parts or data:
- curtain grid lines;
- stair runs, landings and supports (Revit `OST_StairsRuns`, `OST_StairsLandings` and `OST_StairsStringerCarriage` become their Revit sub-elements);
- railing top rails, handrails and balusters;
- legacy topography and building pads, which are imported as `Toposolid`.

**`Forms` → `OST_Mass` (catalog gap 2).** `Forms` keeps its stable string,
but its Revit export changes to `OST_GenericModel`. Real masses get `Masses`
(`OST_Mass`). Before wave C, a Revit `OST_Mass` element is imported as a `Form`,
as today. `revit_builtin()` is an export mapping, not a saved string, so this
change is allowed.

**Reserved strings.** These names are fixed now, but the enum does not get the
variants until their ADR exists:
- `structural_rebar`, `structural_area_reinforcement`, `structural_path_reinforcement`, `structural_fabric_areas`;
- `duct_curves`, `pipe_curves`, `cable_trays`, `conduits` (MEP ADR; now used by [ADR 0019](0019-mep-connectors-systems-pipes-ducts.md) §2);
- `model_groups`, `detail_groups` (deferred, see §7).

Later ADRs add categories outside this list: ADR 0019 §2 (MEP curves,
fittings, accessories, air terminals, sprinklers, MEP systems) and ADR
0020 §2.1 (`worksets`, no Revit `OST_` category).

Annotation categories are decided in ADR 0016 §1, which adds `TextNotes`
(`text_notes`), `Dimensions` (`dimensions`, from ADR 0003) and
`AnnotationTags` (`annotation_tags`). They are not repeated here. Detail
items, section marks, scope boxes and revision clouds stay with Revit.

### 3. IFC class refinements

D-40 stays as written: each category has one default IFC4 class. A body may
refine the class only in the cases listed here (Revit's exporter does the
same). Each refinement is tested in `ferro-io`.

| Category | Condition | IFC4 class · PredefinedType |
|---|---|---|
| `structural_framing` | `BeamUsage::Brace` | `IfcMember` · `BRACE` |
| `structural_foundation` | `FoundationKind::Isolated` / `Wall` | `IfcFooting` · `PAD_FOOTING` / `STRIP_FOOTING` |
| `structural_foundation` | `FoundationKind::Slab` | `IfcSlab` · `BASESLAB` |
| `roofs` | footprint / extrusion roof | `IfcRoof`, aggregating one `IfcSlab` · `ROOF` per plane |
| `ceilings` | — | `IfcCovering` · `CEILING` |
| `slab_edges` | — | `IfcBeam` · `USERDEFINED` (`EDGEBEAM`) |
| `toposolid` | — | `IfcGeographicElement` · `TERRAIN` |
| `gutters` | — | `IfcPipeSegment` · `GUTTER` |
| `wall_reveals` | — | `IfcOpeningElement` · `RECESS` |
| `stairs` / `ramps` / `railings` / curtain walls | sub-parts | `IfcStairFlight`, `IfcSlab` · `LANDING`, `IfcMember` · `STRINGER`; `IfcRampFlight`; `IfcRailing` · `HANDRAIL` / `BALUSTRADE`; `IfcPlate` + `IfcMember` · `MULLION` under `IfcCurtainWall`, all via `IfcRelAggregates` |

### 4. Shared conventions for every new element

- **Units.** Lengths are in mm and angles in radians, including slopes; the
  angle is stored, never a ratio. The MCP and UI edge converts `30°`, `1:2`
  and `%`.
- **Parameter keys.** Keys are `ferro.<noun>.<name>`, with the noun singular
  as in `ferro.wall.base_offset`: `ferro.roof.slope`, `ferro.stair.riser_count`.
  Values are `ParamValue::Quantity` with a `Uid::from_name` definition.
- **Failure codes.** Codes are `ferro.<noun>.<problem>`. The proposed codes in
  §5 are added to 04 §4.5 by the element's PR.
- **Levels.** Base level is `Element::level_id`. Every vertical element has
  `base_offset` plus `top`. `top` reuses `WallTop` (`unconnected {height}` or
  `level {level, offset}`) for every vertical element.
- **Body kind tags.** The tags below are stable once released. Each new body
  bumps the file format (interop) and needs a migration test.

  | Wave | Body kind tags |
  |---|---|
  | A | `grid`, `reference_plane`, `roof`, `roof_type`, `ceiling`, `ceiling_type`, `column`, `column_type`, `beam`, `beam_type`, `stair`, `stair_type`, `railing`, `railing_type`, `room`, `room_separation_line` |
  | B | `ramp`, `ramp_type`, `foundation`, `foundation_type`, `slab_edge`, `slab_edge_type`, `toposolid`, `toposolid_type`, `curtain_panel_type`, `mullion_type` |

  Wave C tags are fixed in the element's leaf, following the same pattern.
- **Commands.** Each element gets `create_<noun>` and `set_<noun>`, and each
  system type gets `create_<noun>_type`. Edits to types go through ADR 0018.
  Deleting, moving, rotating and copying use the generic commands. Mirror and
  align come from ADR 0017. Loadable instances use the ADR 0013 placement
  command.
- **Drawing methods.** Each element's methods are the catalog row in Tab
  order, under the ADR 0012 grammar. Every element ships the Revit-classic
  method plus at least three free methods (bim-model element recipe).
- **Elevation and host.** These come from the picked 3D points (ADR 0012). A
  command always receives explicit `level`, offsets and host ids. Inference
  happens in the tool, never in core.

### 5. Per-element decisions

Each table gives, per element:
- **Inputs:** the minimal stored inputs, with the type's inputs after `|`.
- **Commands:** the stable command names.
- **Rel.:** the `RelationshipKind` rows the element uses, `[first, second]`.
- **IFC:** the IFC class.
- **Revit:** the Revit API call the add-in uses.

"DS" means the add-in falls back to a `DirectShape` or a one-instance family
(ADR 0004 §1.5) because Revit has no creation API.

#### Wave A

| Element | Cat. · kind | Inputs `instance` \| `type` | Commands | Rel. | IFC | Revit | Codes (proposed) |
|---|---|---|---|---|---|---|---|
| Floor (extension) | `floors` · System | adds `slope: Option<{edge: index, angle}>` (Revit slope arrow on an edge) | `create_floor`, `set_floor` (`slope`; one command per drawing method, ADR 0012 §10) | — | `IfcSlab` · `FLOOR` | `Floor.Create(…, slope, slopedEdge)` | `ferro.floor.slope_edge` |
| Grid | `grids` · Datum | `curves` (a line, an arc, or a connected chain of them, in plan; stored as a list, WP4), `name`, `extent {bottom, top}` (level or Z) | `create_grid`, `set_grid` | — | `IfcGrid` + `IfcGridAxis` | `Grid.Create(Line \| Arc)`, `MultiSegmentGrid.Create` | `ferro.grid.too_short`, `ferro.grid.name_taken` |
| Reference plane | `reference_planes` · Datum | `origin: Point3`, `normal: Vec3`, `x_dir: Vec3`, `half_size {u, v}`, `name` | `create_reference_plane`, `set_reference_plane` | — | not exported | `NewReferencePlane(bubble, free, cut, view)` | `ferro.reference_plane.degenerate` |
| Roof by footprint | `roofs` · System | `footprint: CurveLoop` (plan) + per edge `{defines_slope, slope, overhang}`, `base_offset` (eave Z), `cut_off: Option<height>` \| `CompoundStructure` | `create_roof`, `set_roof`, `create_roof_type` | `attach` [wall, roof] (Attach Top); `join` [roof, wall] | `IfcRoof` (§3) | `NewFootPrintRoof` + `set_DefinesSlope / SlopeAngle / Overhang` | `ferro.roof.open_footprint`, `ferro.roof.no_slope`, `ferro.roof.self_intersecting` |
| Roof by extrusion | `roofs` · System | `shape: Extrusion {profile: open curve chain, plane: WorkPlane, start, end}` (same body, `RoofShape` enum) | same as above | same | `IfcRoof` | `NewExtrusionRoof` | `ferro.roof.profile_closed`, `ferro.roof.zero_depth` |
| Ceiling | `ceilings` · System | `outline: Profile` (plan), `offset` from level, `slope` (as floor) \| `CompoundStructure` | `create_ceiling`, `set_ceiling`, `create_ceiling_type` | `host` [ceiling, fixture] (ceiling-hosted families) | `IfcCovering` · `CEILING` | `Ceiling.Create(curveLoops, typeId, levelId)` | `ferro.ceiling.open_outline` |
| Architectural column | `columns` · Profile | `location: Point3` (base on level), `rotation`, `base_offset`, `top: WallTop` \| `profile`, `material` | `create_column`, `set_column`, `create_column_type` | `attach` [column, roof \| floor \| beam] (top / base); `join` [column, wall] (takes wall finish) | `IfcColumn` | `NewFamilyInstance(pt, symbol, level, NonStructural)` (symbol from the add-in's profile families) | `ferro.column.no_height` |
| Structural column | `structural_columns` · Profile | as column + `slant: Option<{top: Point3}>` (2-point slanted) | `create_column` (`category`), `set_column` | as column; `connect` [beam, column] | `IfcColumn` | `NewFamilyInstance(pt \| line, symbol, level, StructuralType.Column)` | `ferro.column.no_height`, `ferro.column.slant_too_flat` |
| Beam | `structural_framing` · Profile | `curve: Curve` (3D line or arc; slope follows points), `usage: beam` (`BeamUsage`), `z_justification`, `y_justification`, `rotation` (section roll) \| `profile`, `material` | `create_beam`, `set_beam`, `create_beam_type` | `connect` [beam, column \| beam] at ends; `join` [column, beam], `join` [floor, beam] | `IfcBeam` | `NewFamilyInstance(curve, symbol, level, StructuralType.Beam)` | `ferro.beam.too_short`, `ferro.beam.curve_unsupported` |
| Stair (by component) | `stairs` · System + sub-parts | `base` level + offset, `top: WallTop`, `runs: [StairRun {path: Curve chain in plan, width, location_line}]`, `landings: [auto \| outline]`, `riser_count: Option` (else derived) \| `max_riser`, `min_tread`, `tread_depth`, run / landing / support structure, `material` | `create_stair`, `set_stair`, `create_stair_type`, `set_stair_type` | `host` [stair, railing] | `IfcStair` (§3) | `StairsEditScope` + `StairsRun.CreateStraightRun / CreateSpiralRun / CreateSketchedRun`, `StairsLanding.CreateAutomaticLanding` | `ferro.stair.no_height`, `ferro.stair.too_steep` (warning), `ferro.stair.run_overlap` |
| Railing | `railings` · System + sub-parts | `path: Curve chain` (3D; follows slopes) **or** `host` (stair / ramp / floor edge) + `side`, `offset` \| `height`, top rail / handrail profiles, baluster spacing and profile, `material` | `create_railing`, `set_railing`, `create_railing_type`, `set_railing_type` | `host` [stair \| ramp \| floor, railing] | `IfcRailing` | `Railing.Create(doc, CurveLoop, typeId, levelId)` / `Railing.Create(doc, stairsId, typeId, placement)` | `ferro.railing.too_short`, `ferro.railing.no_host` |
| Room | `rooms` · Spatial | `point: Point2` on `level`, `upper_limit: WallTop`, `name`, `number`; boundary derived | `create_room`, `set_room` | `bounds` [room, element] derived each regeneration from `ferro.element.room_bounding` (default true for walls, floors, roofs, ceilings, columns, room separation lines); not saved | `IfcSpace` + derived `IfcRelSpaceBoundary` | `NewRoom(level, UV)` | `ferro.room.not_enclosed` (warning), `ferro.room.redundant` (warning) |
| Room separation line | `room_separation_lines` · Datum-like line | `curve: Curve` (plan) on `level` | `create_room_separation_lines` (a chain makes one element per curve, like `create_walls`) | bounds rooms | not exported | `NewRoomBoundaryLines(sketchPlane, CurveArray, view)` | `ferro.geom.short_curve` |

#### Wave B

| Element | Cat. · kind | Inputs `instance` \| `type` | Commands | Rel. | IFC | Revit | Codes (proposed) |
|---|---|---|---|---|---|---|---|
| Curtain wall | `walls` · System + sub-parts | a `Wall` whose `WallType` has `kind: curtain` with a grid layout `{u, v: fixed_distance \| fixed_number \| max_spacing \| none, spacing, justification}`, default panel / mullion types. Instance overrides: `curtain_grid {added, removed lines}`, `mullions {segment → type \| none}`, `panels {(u,v) → panel type \| family}`, `embed: bool` | `create_wall` (curtain type), `set_curtain_grid`, `set_mullions`, `set_curtain_panels`, `create_wall_type` (`kind`) | `cut` [curtain wall, host wall] when embedded; sub-parts aggregated | `IfcCurtainWall` (§3) | `Wall.Create` (curtain type), `CurtainGrid.AddGridLine`, `CurtainGridLine.AddMullions`, panel type swap | `ferro.curtain.grid_outside`, `ferro.curtain.panel_unhostable` |
| Curtain panel / mullion types | `curtain_panels` / `curtain_wall_mullions` | panel: `thickness`, `material`, or family (ADR 0013). Mullion: `profile`, `position`, `material` | `create_curtain_panel_type`, `create_mullion_type` | — | `IfcPlate` / `IfcMember` · `MULLION` | panel / mullion types | — |
| Ramp | `ramps` · System + sub-parts | as stair: `base`, `top`, `runs [path, width]`, landings \| `max_slope`, `thickness`, `shape: solid \| thickness`, `material` | `create_ramp`, `set_ramp`, `create_ramp_type` | `host` [ramp, railing] | `IfcRamp` + `IfcRampFlight` | **no Revit API**: DS | `ferro.ramp.too_steep` (warning), `ferro.ramp.no_height` |
| Isolated foundation | `structural_foundation` · Profile | `location: Point3`, `rotation`, `kind: isolated` \| `profile` (plan), `thickness`, `material` | `create_foundation`, `set_foundation`, `create_foundation_type` | `attach` [column, foundation] (column base) | `IfcFooting` · `PAD_FOOTING` | `NewFamilyInstance(pt, symbol, level, StructuralType.Footing)` | `ferro.foundation.zero_size` |
| Wall foundation | `structural_foundation` · System | `kind: wall`, `wall` id \| `width`, `thickness`, `heel`, `toe`, `material` | as above | `host` [wall, foundation] | `IfcFooting` · `STRIP_FOOTING` | `WallFoundation.Create(doc, typeId, wallId)` | `ferro.foundation.no_host` |
| Foundation slab | `structural_foundation` · System | `kind: slab`, `outline: Profile`, `offset` \| `CompoundStructure` | as above | — | `IfcSlab` · `BASESLAB` | `Floor.Create` with a foundation slab type | `ferro.floor.thin` (reused) |

Foundations amendment (wave 3, M7-7.8.5–7.8.7). One `Foundation` body and
one `FoundationType` body serve the three rows; their kind is saved as
`foundation_kind` (`kind` is the body tag). The type holds every size:
`profile` + `thickness` (isolated), `thickness` + `width` (bearing, centred
under the wall) or `heel` / `toe` (retaining, beyond the wall's interior /
exterior face) (wall), `structure` or `thickness` (slab). Tops: level +
`offset` (isolated, slab), the wall's base + `offset` (wall). The wall host
is `Element::host_id`, as for openings and railings (no extra `host` row).
Commands add `set_foundation_type` (ADR 0018 type edits) and the code
`ferro.foundation.invalid_input` (no kind, missing inputs, or inputs of
another kind). The `attach` row to a column base and the native Revit
calls are not done yet: Revit gets direct shapes of
`OST_StructuralFoundation` (ADR 0004 §1.5).
| Slab edge | `slab_edges` · System (swept) | `host` floor / roof, `edges: [edge key]` (outline index; top / bottom), `offset` \| `profile`, `material` | `create_slab_edge`, `set_slab_edge`, `create_slab_edge_type` | `host` [floor \| roof, slab edge] | `IfcBeam` (§3) | `NewSlabEdge(type, ReferenceArray)` | `ferro.slab_edge.bad_edge` |
| Toposolid | `toposolid` · System | `boundary: CurveLoop` (3D points keep Z), `points: [Point3]` (interior), `base_offset` \| `CompoundStructure` (top layers + fill) | `create_toposolid`, `set_toposolid`, `create_toposolid_type` | `cut` [element, toposolid] (excavate, wave C), `host` [toposolid, site component] (drape) | `IfcGeographicElement` · `TERRAIN` | `Toposolid.Create(doc, profiles, points, typeId, levelId)` (Revit 2024+; older: DS) | `ferro.toposolid.too_few_points`, `ferro.toposolid.self_intersecting` |
| Project base / survey point | — (`SiteLocation`) | `SiteLocation` gains `project_base {position, angle_to_true_north}`, `survey_point {position}` | `set_site_location` (extended) | — | `IfcSite` placement, `IfcMapConversion` | `ProjectLocation.SetProjectPosition`, `BasePoint` | `ferro.site.bad_angle` |
| Site / parking / planting components | `site` / `parking` / `planting` · Loadable | family instance (ADR 0013) on a toposolid face | ADR 0013 placement command | `host` [toposolid, component] | §2 | `NewFamilyInstance(face, …)` | ADR 0013 |

#### Wave C (the rest)

Wave C fixes names and kinds now. Each element's leaf fills in the details
before code, as an ADR amendment row in this table.

| Element | Cat. · kind | Inputs (minimal) | Commands | Rel. | IFC | Revit |
|---|---|---|---|---|---|---|
| Stacked wall | `walls` · System | `WallType.kind: stacked {[sub-type, height]}` | `create_wall_type` (`kind`) | — | `IfcWall` aggregating `IfcWall` | `Wall.Create` with a stacked type (the type must already exist in Revit) |
| Wall profile edit, slanted / tapered wall | `walls` | `profile: Option<Profile>` in the wall plane, `cross_section: vertical \| slanted {angle} \| tapered {ext, int}` | `create_wall` (`profile`, for `wall.vertical_sketch`, ADR 0012 §9), `set_wall` | — | `IfcWall` | `Wall.Create(curves profile)`, `WallCrossSection` |
| Curtain system | `curtain_systems` · System + sub-parts | `faces: [face ref]` of Forms / masses, grid layout as curtain wall | `create_curtain_system`, `set_curtain_system` | `host` [form, curtain system] | `IfcCurtainWall` | `NewCurtainSystem(FaceArray, type)` |
| Wall sweep / reveal | `wall_sweeps` / `wall_reveals` · System (swept) | `wall`, `orientation: horizontal \| vertical`, `offset`, `distance` \| `profile`, `material` | `create_wall_sweep`, `set_wall_sweep` (`kind: sweep \| reveal`) | `host` [wall, sweep]; a reveal also `cut` | §2 / §3 | `WallSweep.Create(wall, typeId, WallSweepInfo)` |
| Wall / floor / roof / ceiling / shaft opening | `wall_openings`, `floor_openings`, `roof_openings`, `ceiling_openings`, `shaft_openings` · System | `Opening` body (doors and windows left it in ADR 0013 §8) with `OpeningKind` extended to `wall_rect`, `vertical`, `by_face`, `shaft`, `dormer`: host-face `Profile` or shaft `{outline, base, top}` | `create_opening` (`kind`; `door` / `window` stay the ADR 0013 wrapper), `set_opening` | `host` [host, opening]; a shaft cuts every floor / roof / ceiling in its range (derived) | `IfcOpeningElement` + `IfcRelVoidsElement` | `NewOpening(wall, p1, p2)` / `NewOpening(host, CurveArray, perpendicular)` / `NewOpening(bottom, top, CurveArray)` |
| Roof by face | `roofs` · System | `RoofShape::Face {faces}` | `create_roof` (`shape`) | `host` [form, roof] | `IfcRoof` | `NewFaceRoof` (`FaceRoof`), else DS |
| Roof soffit / fascia / gutter | `roof_soffits` / `fascias` / `gutters` | soffit: `outline`, `offset` \| structure. Fascia / gutter: `host` roof, `edges` \| `profile` | `create_roof_soffit`, `create_fascia`, `create_gutter` (+ `set_…`) | `host` [roof, …] | §2 / §3 | `NewFascia`, `NewGutter(type, ReferenceArray)`; soffit DS |
| Stair by sketch | `stairs` | `StairRun::Sketch {boundary, risers, path}` | `create_stair` (run `sketch`) | as stair | `IfcStair` | `StairsRun.CreateSketchedRun` |
| Area | `areas` · Spatial | `point`, area plan `View`, `scheme` | `create_area`, `set_area` | `bounds` [area, area boundary line] (derived) | `IfcSpace` | `NewArea(viewPlan, UV)` |
| Area boundary line | `area_boundary_lines` | `curve`, area plan `View` | `create_area_boundary_lines` | bounds areas | not exported | `NewAreaBoundaryLine` |
| Space | `spaces` · Spatial | as room (+ `room` link) | `create_space`, `set_space` | `bounds` (derived) | `IfcSpace` | `NewSpace(level, UV)` |
| Brace | `structural_framing` · Profile | `Beam` with `usage: brace` | `create_beam` (`usage`) | `connect` [brace, column \| beam] | `IfcMember` · `BRACE` | `NewFamilyInstance(curve, symbol, level, StructuralType.Brace)` |
| Beam system | `structural_beam_systems` | `outline: CurveLoop`, `direction_edge`, `layout {spacing \| count}`, `beam_type` | `create_beam_system`, `set_beam_system` | `aggregate` [beam system, beam] (the command creates and keeps the member beams) | `IfcElementAssembly` | `BeamSystem.Create` |
| Truss | `structural_trusses` | `curve`, `height`, `bearing: top \| bottom`, `truss_type` (layout + chord / web beam types) | `create_truss`, `set_truss` | `aggregate` [truss, member] | `IfcElementAssembly` | `Truss.Create(doc, typeId, sketchPlaneId, curve)` |
| Loadable equipment groups | `casework`, `plumbing_fixtures`, `plumbing_equipment`, `mechanical_equipment`, `lighting_fixtures`, `electrical_fixtures`, `electrical_equipment`, `specialty_equipment`, `furniture_systems`, `entourage`, `signage`, `food_service_equipment`, `medical_equipment`, `audio_visual_devices`, `vertical_circulation` · Loadable | family instance | ADR 0013 placement command | `host` [wall \| floor \| ceiling \| face, instance] | §2 | `NewFamilyInstance(…)` |
| Toposolid subdivision / excavation | `toposolid` | subdivision: `boundary` draped, `host` toposolid. Excavation: `cut` rows | `create_toposolid` (`host`), `create_relationship` (`cut`) | `host`, `cut` | `IfcGeographicElement` | `Toposolid.CreateSubDivision`, excavation via `Toposolid` API |
| Property line | `property_lines` | `CurveLoop` or bearings table (converted to curves at the edge) | `create_property_line`, `set_property_line` | — | not exported | `PropertyLine.Create(doc, CurveLoop)` |
| Roads / hardscape | `roads` / `hardscape` | family instance, or a draped toposolid subdivision | ADR 0013 / `create_toposolid` | `host` | `IfcCivilElement` | family / subdivision |
| Masses, conceptual mass | `masses` · In-place | `Form` (D-12) + loft / sweep / revolve (ADR 0014) | `set_category` | — | `IfcBuildingElementProxy` | DS / family (ADR 0004 §1.5) |
| Mass floor | `mass_floors` | `mass` id, `level` | `create_mass_floor` | `host` [mass, mass floor] | not exported | `MassInstanceUtils.AddMassLevelDataToMassInstance` |
| Model line | `model_lines` | **decided in ADR 0014 §4** (`ModelCurve` body holding a `CurveChain`) | `create_model_curve`, `set_model_curve` (ADR 0014 §7) | `drive` (ADR 0014 §6) | not exported by default | `NewModelCurve(curve, sketchPlane)` |
| Model text | `generic_models` | **deferred** (ADR 0016 §3.6: needs glyph outlines in core); names `create_model_text` / `set_model_text` reserved | — | — | `IfcBuildingElementProxy` | DS |
| Adaptive component | `generic_models` · Loadable (adaptive) | family instance with ordered `Point3`s; needs an ADR 0013 amendment (adaptive points) before its leaf | ADR 0013 placement | `host` per point | §2 | `AdaptiveComponentInstanceUtils.CreateAdaptiveComponentInstance` |
| Assembly / part | `assemblies` / `parts` | assembly: member ids. Part: source element + dividing curves | `create_assembly`; `create_parts`, `split_parts` | `aggregate` [assembly, member], `aggregate` [source, part] | `IfcElementAssembly` / `IfcBuildingElementPart` | `AssemblyInstance.Create`, `PartUtils.CreateParts / DivideParts` |

Existing elements (walls, doors, windows, floors, levels, Forms) keep their
bodies. Their M7 work is the free methods (ADR 0012) and the floor slope in
wave A.

### 6. Priority and waves

- **Wave A:** roofs, ceilings, columns (both), beams, grids, reference
  planes, stairs, railings, rooms. It also includes the free methods for the
  existing wall, door, window, floor (with slope) and level.
- **Wave B:** curtain walls, ramps, foundations, slab edges, toposolid, site
  (base and survey point, site components after ADR 0013).
- **Wave C:** everything else in §5. Wall / shaft openings and casework /
  plumbing (catalog P1) go first in wave C.

A wave starts when the previous wave's bim-model leaves are merged. Leaves of
other teams may overlap. Within a wave, elements are independent leaves.

### 7. Deferred

- **Groups (catalog row "Group").** Deferred: D-71 stands (no group concept;
  Form Types instead). A Revit model or detail group is imported as a Form
  Type with instances where possible, otherwise ungrouped. `model_groups` and
  `detail_groups` are reserved (§2).
- **MEP curves** (duct, pipe, cable tray, conduit) need an MEP ADR. *Decided in [ADR 0019](0019-mep-connectors-systems-pipes-ducts.md) (2026-11-24).*
- **Rebar and reinforcement** need a structural ADR. Their names are reserved.

### 8. Element recipe

Every new element PR follows the **element recipe** in
[`docs/teams/bim-model.md`](../teams/bim-model.md#element-recipe). The team
order is in the [teams README](../teams/README.md#splitting). The task tree
has one leaf per element under M7-7.5…M7-7.10.

## Alternatives considered

- **Columns, beams and footings as plain family instances (ADR 0013 only).**
  Rejected: this would block wave A on ADR 0013. Their structural semantics
  (slant, attach, analytical line, connect) also belong in core. A type may
  still point to a family for its look.
- **One `openings` category for all host openings.** Rejected: it breaks the
  1:1 Revit category mapping (D-40). Five categories cost nothing.
- **Stair runs, mullions and panels as separate elements.** Rejected for
  runs and rails: they have no life outside their owner, and Revit edits them
  only in the owner's edit mode. Mullions and panels keep categories (for
  visibility, Form classification and swappable types) but stay sub-parts with
  keyed overrides. Saved truth stays small and regeneration is deterministic.
- **Saved `bounds` rows for rooms.** Rejected: boundaries change with every
  wall edit. Deriving them avoids storing the same fact twice (bim-model
  "Never").
- **Strict 1:1 IFC class per category, no refinements.** Rejected: braces
  as `IfcBeam` and foundation slabs as `IfcFooting` would be wrong for
  consumers. The refinement list (§3) is closed and tested.
- **Adding groups now.** Deferred by the owner (D-71).

## Consequences

- The `Category` enum grows from 20 to about 70 variants over three waves.
  `Category::ALL`, `revit_builtin`, `ifc_class` and `classifiable_form` change
  in each element's PR, and the scenario tests over `Category::ALL` cover each
  variant.
- Every new body is a format bump with a migration (interop), plus a Revit op
  in `ferro-revit/src/plan.rs` and the add-in. Ramps and roof soffits (and
  model text once its ADR lands) go to Revit as DirectShape or family
  because Revit has no creation API.
- `Forms` export to Revit as `OST_GenericModel` once `Masses` exists. This is
  a visible change for Revit users and is noted in the release notes.
- The glossary gains the wave A and B nouns (Roof, Ceiling, Column, Beam,
  Stair, Railing, Room, Curtain grid, Mullion, Curtain panel, Ramp, Foundation,
  Slab edge, Toposolid). The `Opening` entry widens to host openings in wave C.
  Each lands with its first element PR (05 §5.1 rule).
- Profile types need a small built-in profile set (`ProfileShape`), shared by
  columns, beams, footings, slab edges, sweeps and mullions. It is written once,
  in core-geometry's `Profile` (05 glossary).
- `room_bounding` becomes a standard element parameter
  (`ferro.element.room_bounding`).

# 3. Elements and data model

This chapter follows Revit's data model closely. If you know the Revit API,
almost every term here means what you expect.

## 3.1 Document

`Document` is the single container of a project (Revit: `Document`). It owns:

- all elements, keyed by `ElementId`
- project settings (`ProjectUnits`, `ProjectInfo`, origins and north, chapter 1)
- the undo history and the transaction state (chapter 4)
- the dependency graph used for regeneration

There is no global document. Every API that touches elements takes `&Document`
or works inside a `Transaction`.

## 3.2 Element and identity (D-13)

Everything that exists in the model and can be selected, scheduled or exported is
an **Element**.

| Field | Type | Meaning | Revit |
|---|---|---|---|
| `id` | `ElementId(u64)` | Fast, document-local id. Never reused within a document | `ElementId` |
| `uid` | `Uid` (UUID v7) | Stable, globally unique. Survives save, copy between files, export, Revit round-trip | `UniqueId` |
| `category` | `Category` | What kind of thing it is | `Category` |
| `type_id` | `Option<ElementId>` | Its `FamilyType`, if it has one | `GetTypeId()` |
| `name` | `Option<String>` | User-visible name | `Name` |
| `parameters` | `ParameterSet` | Typed data (3.5) | `Parameters` |
| `location` | `Location` | Where it is (3.7) | `Location` |
| `host_id` | `Option<ElementId>` | Hosting element (3.8) | `Host` |
| `level_id` | `Option<ElementId>` | Associated level (3.6) | `LevelId` |
| `body` | `ElementBody` | Category-specific data and geometry | — |
| `pinned` | `bool` | Cannot be moved or deleted (3.13); omitted from files when `false` | `Pinned` |

Rules:

1. `ElementId` is for runtime references; `Uid` is for anything that leaves the
   process (files, MCP results the agent may store, Revit / IFC export).
2. Copying an element creates a new `ElementId` **and** a new `Uid`.
3. References between elements use `ElementId` in memory and are rewritten to
   `Uid` on save.

## 3.3 Classification: Category → Family → Type → Instance (D-14)

| Level | Meaning | Example | Revit |
|---|---|---|---|
| **Category** | Fixed classification, defined by Ferro | `Walls`, `Floors`, `Doors`, `Rooms`, `Levels`, `Forms` | `BuiltInCategory` |
| **Family** | A definition of how a kind of thing is built and behaves | "Basic Wall", "Single Flush Door" | `Family` |
| **Type** (`FamilyType`) | A named set of type parameters within a family | "Interior 100 mm Partition" | `ElementType` / `FamilySymbol` |
| **Instance** | A placed element of a type | The wall on grid B | `FamilyInstance`, `Wall`, … |

Family kinds:

| Kind | Meaning | Revit |
|---|---|---|
| **System family** | Built into Ferro, geometry generated from parameters + profile/curve | Wall, Floor, Roof, Ceiling |
| **Loadable family** | Defined in a `.ffa` file, embedded in the document as a `Family` element with `FamilyType`s, placed as `FamilyInstance`s on a `FamilyHost` (ADR 0013) | `.rfa` families |
| **Form** | Free-form geometry edited directly with SketchUp/Rhino-style tools | In-place mass / generic model |

Milestone 2 implements the system families `Wall` and `Floor` with `WallType`
/ `FloorType` (a `CompoundStructure` of `CompoundLayer`s), `Material`, and the
hosted `Opening` (door / window). Types and materials are elements. See ADR 0001.
Since ADR 0013 §8, `create_opening` places a wall-hosted `FamilyInstance` of
the built-in *Basic Door* or *Basic Window*, of the type named by its size
(`900 × 2100`), with the sill as `ferro.family.offset` (not written for a door
with a sill of 0). `set_opening` moves it along the wall, sets the sill, and
switches it to the type of that size (found or created). The `Opening` body
remains only in files not yet migrated.
On arc and NURBS walls (ADR 0001 amendment 1) an opening's position is its
station, the arc length along the location curve to its centre, and its
width is measured along the curve; the cut runs between the two end stations
with sides square to the curve, through the whole thickness, and the door or
window instance stays rigid in the tangent frame at the centre station.
Out-of-range, too-small, too-tall and overlapping openings use the
straight-wall codes; `ferro.opening.curved_host` is reported only where the
cut cannot follow the curve (radius of curvature in the opening's range
below the offset of the wall face on the inside of the bend, half the wall
thickness on a centred wall), and that opening is not cut. On a closed wall
(a full circle) stations are taken modulo the curve length: an opening
across the seam (the curve start) is one opening, cut on both sides of the
seam, its instance at the wrapped centre station; the checks use the
wrapped range, so `outside_host` cannot happen, and an opening that meets
itself across the seam (as long as the wall, less 1 mm) is refused
`ferro.opening.overlap` (ADR 0001 am. 1 §1).

Wave A (ADR 0015 §5) adds the envelope:
- A floor may carry a `Slope` `{edge, angle}` (Revit slope arrow): outline
  edge `edge` stays at level + offset and the top rises at `angle` (radians)
  into the outline. Thickness is measured square to the slope; sides stay
  vertical. `Slope::through` turns a planar outline drawn with 3D points
  into a slope when one of its edges is horizontal (ADR 0012 §3).
- `Roof` with `RoofType`: by footprint (a convex plan outline and one
  `RoofEdge {defines_slope, slope, overhang}` per edge; the underside of
  each sloped plane passes through its edge at the roof base, level +
  `base_offset`; edges that define no slope end in gables; `cut_off` cuts
  it flat) or by extrusion (an open profile in a vertical plane, swept from
  `start` to `end` along the plane's right-hand normal, hanging below the
  profile by the type thickness). Concave footprints wait for a straight
  skeleton (`ferro.roof.concave_footprint`).
  A wall with an `attach` row `[wall, roof]` (Revit Attach Top) has its
  top follow the roof's underside; a straight wall not under the roof
  everywhere keeps its own top with the warning `ferro.wall.attach_outside`,
  and a door or window that would reach above the roof is not cut
  (`ferro.opening.too_tall`). Curved walls ignore the row for now.
- `Ceiling` with `CeilingType`: a plan outline with holes whose underside
  sits at level + `offset`, optionally with a `Slope`, extending up by the
  type thickness.

Roof and ceiling types report `StructureQuantities` with upward heat flow.
Body kind tags: `roof`, `roof_type`, `ceiling`, `ceiling_type` (format 8).

Wave 1 adds circulation and spatial elements (ADR 0015 §5):

- **`Stair`** (`stairs`, body kind `stair`) by component: `base_offset`,
  `top` (a `WallTop`), `runs` (each a `StairRun`: a path in plan walked
  upwards, `width`, `location_line` `center` / `left` / `right`),
  `landings` (`landings[i]` joins run `i` to run `i + 1`: `auto` or an
  `outline` in plan) and `riser_count` (absent = height ÷ the type's
  `max_riser`, rounded up). Regeneration spreads the risers over the runs
  by length (largest remainder; a run of `r` risers has `r - 1` treads),
  builds a waisted run (straight runs) or one block per tread (spiral
  runs), each landing and optional stringers. Runs, landings and stringers
  are sub-parts keyed by creation order (ADR 0015 §1), never elements.
  **`StairType`** (`stair_type`): `max_riser`, `min_tread`, `tread_depth`,
  `run_thickness`, `landing_thickness`, optional `stringer` {width, depth},
  `material`. A riser above `max_riser` or a tread below `min_tread`
  (beyond `VERTEX_TOL`) warns `ferro.stair.too_steep`; runs that overlap in
  plan with less than 2000 mm between them fail with
  `ferro.stair.run_overlap`.
- **`Railing`** (`railings`, `railing`): its own `rail` (a 3D chain of
  curves, z from the level) or a host (`Element::host_id`): a stair (the
  run edge on `side`, `offset` inward, along the nosing line and across the
  landings) or a floor (its outline, `offset` inward), derived each
  regeneration, so a hosted railing follows its host and is deleted with
  it. **`RailingType`** (`railing_type`): `height`, `top_rail_diameter`,
  `baluster_width`, `baluster_spacing`, `material`. The top rail is a
  faceted sweep along the rail (`algo::sweep_along_rail`, ADR 0014 §6.2);
  square balusters stand at the spacing, one at each end of an open rail.
- **`Room`** (`rooms`, `room`): a placement `point` on its level,
  `base_offset`, `upper_limit` (a `WallTop`), `number`; the name is the
  element name. The boundary is derived each regeneration, after every
  other element, from the room-bounding elements at 1200 mm above the base
  (half the room when lower): wall faces from the wall layout (openings do
  not break a room), room separation lines on the same level, sections of
  other bounding bodies (columns become islands). The region is the
  smallest closed face of the planar arrangement of those segments around
  the point (vertices merged within `VERTEX_TOL`). The room's body is that
  region extruded to the upper limit; `ferro.dimensions.area` (plan),
  `volume` and `height` are computed. The derived `bounds` rows
  (`model::room::room_bounds`) are never saved. A room in no closed region
  warns `ferro.room.not_enclosed`, a second room in one region
  `ferro.room.redundant`; both keep no volume.
  `ferro.element.room_bounding` (`Bool`) turns an element off or on;
  default on for walls, floors, roofs, ceilings, columns, structural
  columns and room separation lines.
- **`RoomSeparationLine`** (`room_separation_lines`,
  `room_separation_line`): one curve in plan on its level, drawn as a thin
  strip; it bounds rooms like a wall.

A `Material` (ADR 0004 §3) has a colour (OpenPBR `base_color`), a roughness
(`specular_roughness`) and optional assets: `appearance` (further OpenPBR
parameters, image mappings), `physical` (density, Young's modulus, Poisson
ratio, strengths, thermal expansion), `thermal` (conductivity, specific heat,
density, emissivity, solar absorptance, vapour resistance factor),
`environmental` (GWP per EN 15804 stage, declared unit, EPD source) and
`cost` (unit price, ISO 4217 currency, unit). Asset values are SI with the
unit in the field name (`conductivity_w_mk`); unknown values are absent,
never zero. A wall / floor type derives `StructureQuantities` from its
layers when read (not stored, since they depend on the materials):
U-value by ISO 6946 (Rsi 0.13 / 0.10 / 0.17 m²·K/W for horizontal / upward /
downward heat flow, Rse 0.04; wall types horizontal, floor types downward),
mass, GWP A1–A3 and cost per m². A quantity is only given when every layer
has the data; the layers that lack it are listed. Layers thinner than
`VERTEX_TOL` add no resistance or mass, but per-m² GWP and prices apply.

`Category` is a closed Rust `enum` (adding one is a spec change). Each category
declares its Revit `BuiltInCategory` and IFC class (chapter 6). Wave 1 adds
`structural_columns`, `structural_framing`, `room_separation_lines`
(ADR 0015 §2), `model_lines` (ADR 0014 §4) and the annotation categories
`text_notes`, `dimensions`, `annotation_tags` (ADR 0016 §1,
`Category::is_annotation`). The structure package also adds
`structural_foundation` (ADR 0015 §2, Revit `OST_StructuralFoundation`,
IFC `IfcFooting`; its bodies come with the foundation leaves).

## 3.4 Forms: where free modelling lives (D-12)

The designer-first workflow happens inside **`Form`** elements:

- A `Form` owns an editable half-edge body. Push-pull, lines, faces, offset all
  operate *inside* one Form.
- **Geometry never sticks across elements.** This is SketchUp's "group" rule made
  the default, and avoids SketchUp's sticky-geometry mess.
- A Form can be **classified** later: assigning a category (`Walls`, `Floors`,
  `Rooms` …) plus parameters turns sketch geometry into BIM data. Converting a
  Form into a true system family (a real `Wall` with a location curve) is a
  separate, explicit command.
- **Converted to Direct** (`set_geometry_source direct`, ADR 0004 §1, ADR 0030
  §1): walls, floors, roofs, ceilings, columns, beams, foundations, stairs and
  railings keep their current solid as a Form body; category, type, level and
  parameters stay, and computed quantities (volume, height, a floor's area) come
  from the solid. Elements generated from the host are converted with it, in the
  same undo step: openings and wall foundations of a wall, railings of a stair or
  floor. Family instances (ADR 0030 §1, family freeform editing) and MEP curves
  are refused (`ferro.model.no_geometry`). Only plain walls and floors are
  recognised back as parametric.

This is the bridge between "design freely" and "Revit-grade data".

## 3.5 Parameters (D-15)

All data on elements is held in **typed parameters**, never free-form strings.

| Property | Values | Revit |
|---|---|---|
| Key | Stable string id, e.g. `ferro.wall.unconnected_height` | `BuiltInParameter` / shared GUID |
| Storage | `Quantity { spec, value }` (ADR 0004 §2; `Length`, `Angle`, `Area`, `Volume`, `Number` kept for older files), `Integer`, `Bool`, `Text`, `Tags`, `ElementRef` | `StorageType` + spec |
| Definition | `ParameterDefinition` with a `Uid`: built-in registry, or project definitions in `ProjectInfo` | shared parameter / binding |
| Scope | **Instance** or **Type** | instance / type parameter |
| Origin | **Built-in** (defined by Ferro), **Shared** (defined in a shared parameter file, has a GUID), **Project** (user, this document only) | same |
| Read-only | `true` when computed (e.g. `area`) | `IsReadOnly` |
| Group | `ParameterGroup` (below) | `GroupTypeId` |

**Parameter groups** (ADR 0029 §2–§3). Listed in the Properties palette's order;
`label()` is the palette title (UI text, translated), `revit_group()` the Revit
`GroupTypeId` used by interop. Serde tags are stable.

| `ParameterGroup` | Tag | Palette label | Revit `GroupTypeId` |
|---|---|---|---|
| `Constraints` | `constraints` | Constraints | `Constraints` |
| `Construction` | `construction` | Construction | `Construction` |
| `Graphics` | `graphics` | Graphics | `Graphics` |
| `Text` | `text` | Text | `Text` |
| `Materials` | `materials` | Materials and Finishes | `Materials` |
| `Dimensions` | `dimensions` | Dimensions | `Geometry` |
| `Structural` | `structural` | Structural | `Structural` |
| `Mep` | `mep` | Mechanical | `Mechanical` |
| `Analysis` | `analysis` | Energy Analysis | `EnergyAnalysis` |
| `IdentityData` | `identity_data` | Identity Data | `IdentityData` |
| `Phasing` | `phasing` | Phasing | `Phasing` |
| `Data` (default) | `data` | Other | `Data` |

Every built-in definition has a group other than `Data`. *Phase Created* and
*Phase Demolished* are element fields (§3.10), not parameter keys; the palette
shows them under `Phasing`.

Rules:

1. Built-in keys are namespaced `ferro.<category>.<name>` in `snake_case` and
   are **never renamed** once released.
2. Shared parameters carry a GUID so they can be matched to Revit shared
   parameters.
3. A type parameter value is read through the instance (`element.param(key)`
   falls back to the type), exactly like Revit.
4. Computed parameters (area, volume, length) are produced by regeneration, never
   written by commands.

## 3.6 Datums: levels, grids, reference planes (D-16)

Datums are elements that other elements are constrained to.

| Element | Defines | Revit |
|---|---|---|
| `Level` | A named elevation (Z) | `Level` |
| `Grid` | A named vertical plane from a line / arc in plan | `Grid` |
| `ReferencePlane` | A named infinite plane used for alignment and as a work plane host | `ReferencePlane` |
| `ReferenceLine` / `ReferencePoint` | An infinite alignment line / an alignment point (SketchUp guides, ADR 0003 §1) | reference plane (on request) / `ReferencePoint` |
| `WorkPlane` | The plane sketches are drawn on (hosted by a level, reference plane or face, or free); per view, set with *Set Work Plane* (ADR 0037) | `SketchPlane` |

Stored inputs (ADR 0015 §5; body kind tags `grid`, `reference_plane`):

- `Grid { curves, extent }`: a connected chain of lines / arcs in plan
  (one curve for a plain grid, z ignored) and an optional vertical
  `GridExtent { bottom, top }` (elevations, mm); without it the grid spans
  every level. The name (`Element::name`) is unique among grids; a new grid
  without a name continues the last grid's sequence (`1, 2, 3`, `A, B, C`,
  `Z` → `AA`), and copies are renamed the same way. Problems:
  `ferro.grid.too_short`, `ferro.geom.loop_not_connected`,
  `ferro.geom.degenerate` (extent top not above bottom).
- `ReferencePlane { origin, normal, x_dir, half_size }`: unit normal and
  unit in-plane x direction; `half_size { u, v }` is the drawn rectangle
  (the plane is infinite). Names are unique among reference planes. Not
  exported to IFC. Problem: `ferro.reference_plane.degenerate`.
- `ReferenceLine { origin, direction }` (body kind `reference_line`): an
  infinite line, unit direction; `create_reference_line` takes `origin` +
  `direction` or two `points`. `ReferencePoint { point }` (body kind
  `reference_point`), from `create_reference_point`. Both are category
  `ReferencePlanes`, saved, selectable, have no body and are not exported to
  IFC; the Revit add-in sends a reference line as a vertical reference plane
  when asked. Moved, rotated, mirrored, copied and erased with the usual
  commands. Problems: `ferro.geom.degenerate` (zero direction, coincident
  points), `ferro.model.out_of_extent`. The UI may call them "Guide" in the
  SketchUp keymap only (ADR 0030 amendment 1 §8).

- `WorkPlane { host, offset, plane }` (body kind `work_plane`, category
  `work_planes`, ADR 0037): `host` is `{level: id}` (the level's plane, x
  along model X), `{reference_plane: id}` (its frame), `{face: {element,
  face, status}}` (a planar face) or `{free: plane}` (an explicit frame);
  `offset` (mm, default 0) moves it along the normal; `plane` is the
  resolved frame, regenerated from the host on every commit. The name
  (`Element::name`) is unique among work planes. Not drawn, not exported to
  IFC (Revit: `SketchPlane`, no user category). Host lifecycle: a moved
  level or reference plane carries the work plane; a deleted host element
  leaves it `free` with its last frame; a face host follows its face while
  the face id is in the body with the same normal (or exactly reversed),
  and otherwise becomes `status: lost`, keeps its last plane and reports
  `ferro.reference.lost` (ADR 0027 §3 rules 1 and 4). The face host is the
  `element`, `face` and `status` of ADR 0027's `FaceReference`; M5-29 adds
  `fingerprint`, `piece`, `unverified` and rules 2–3 to the same keys
  (additive, no rename). A free work plane is moved, rotated and mirrored
  with the usual commands; a hosted one is refused with
  `ferro.model.not_movable` (it follows its host).

Datums have no body geometry. A change to a grid's curves or a reference
plane's origin / directions is a move (refused when pinned); renaming is
not.

Rules:

1. Vertical position of building elements is **level + offset**
   (`base_level`, `base_offset`, `top_level`, `top_offset`), never a raw Z alone.
   Moving a level moves everything constrained to it (via regeneration).
2. A `Form` may be unconstrained (pure sketch) or attached to a level.

## 3.7 Location

| Variant | Used by | Revit |
|---|---|---|
| `Location::None` | Datums with own geometry, Forms | — |
| `Location::Point { point, rotation }` | Furniture, columns, doors | `LocationPoint` |
| `Location::Curve { curve }` | Walls, beams, grids | `LocationCurve` |

Moving an element means changing its `Location` (or its body, for Forms) through
a command. Geometry is derived from location + parameters + type.

## 3.8 Hosting and relationships

- A **hosted** element (door, window, opening) has `host_id` pointing to its host
  (wall, roof, floor). Deleting the host deletes or orphans hosted elements per
  category rule, reported as a failure (chapter 4).
- **Relationships are data** (ADR 0004 §5, M5-5): the document holds a
  relationship table next to its elements. A row (`Relationship`) has its own
  `Uid`, a `RelationshipKind` and the linked element ids, ordered per kind:

  | Kind | Elements | Revit / IFC |
  |---|---|---|
  | `join` | `[first, second]`; `first` wins where they overlap | Join Geometry, wall joins / `IfcRelConnectsPathElements` |
  | `cut` | `[cutter, cut]`; non-destructive void | Cut Geometry / `IfcRelVoidsElement` |
  | `host` | `[host, hosted]` | `FamilyInstance.Host` / `IfcRelFillsElement` |
  | `attach` | `[attached, target]` | Attach Top/Base |
  | `bounds` | `[space, boundary]` | Room Bounding / `IfcRelSpaceBoundary` |
  | `connect` | `[a, b]`; no geometric effect; between MEP elements it carries `connectors: [i, j]` (an MEP connection, §3.16) | `IfcRelConnectsElements` / `IfcRelConnectsPorts` |
  | `aggregate` | `[whole, part, …]` | `IfcRelAggregates` |
  | `drive` | `[model curve, element]`; the element's location curve follows the `ModelCurve` (ADR 0014 §6.3) | pick lines / — |

  Rules: only elements with geometry take part; elements are distinct; one
  row per kind and pair (a reversed `join` is the same pair, a reversed `cut`
  is not); an optional `phase` says when the row is made (ADR 0006 §5).
  Deleting an element deletes its rows in the same transaction; a phase used
  by a row cannot be deleted except by merging. Files store rows with
  element uids (`relationships` in `.fro.json`, a `relationships` table in
  `.fro`, format 4); the change format addresses them as
  `/relationships/<uid>`. Commands: `create_relationship`,
  `set_relationship` (replace the elements or reverse a pair, uid kept),
  `delete_relationship`; query `list_relationships`. Failure codes:
  `ferro.model.invalid_relationship`, `ferro.model.duplicate_relationship`,
  `ferro.model.missing_relationship`, `ferro.model.missing_element`,
  `ferro.model.invalid_uid`.
- **Cuts** (M5-5.3, non-destructive, like Revit's Cut Geometry with voids):
  a row `cut [cutter, cut]` makes the geometry of the `cut` element (the
  *target*: a wall, a floor or a Form of any category; not an opening) its
  own body minus the cutter's body. The cutter is any element with
  geometry (Form, wall, floor, opening) and contributes its *uncut* body
  (cuts do not chain). Nothing but the row is stored as source: the result
  is regenerated through the session's `Kernel` (ADR 0007) whenever the
  row, the cutter or the target changes, so moving or editing the cutter
  moves the cut and deleting the row (or the cutter) restores the body.
  Walls and floors carry the cut in their generated `geometry`; a Form keeps
  its drawn `body` (what commands edit) and gets a derived `cut_body`
  (omitted from files when absent), which `Element::geometry` returns.
  Several rows on one element apply one after the other: rows without a
  phase first, then by phase order, each group in uid order. Faces of the
  target that survive keep their ids (kernel lineage, D-25), so references
  to them survive re-cuts; faces made by a cut belong to no source face
  and cannot be pushed / pulled (edit the cutter instead). Quantities
  (`ferro.dimensions.volume`, `ferro.form.volume`, areas) come from the cut
  body. A cut never fails a transaction: without a kernel the target keeps
  its uncut body and regeneration warns `ferro.kernel.unavailable` once; a
  kernel error on a row (`ferro.kernel.empty_result`,
  `ferro.kernel.non_manifold_result`, `ferro.kernel.not_solid`, …) skips
  that row with a warning carrying the kernel's code. A cut on a pinned
  element is allowed (a pin blocks only moving and deleting, ADR 0008).
  Freezing a cut wall or floor (`set_geometry_source`) freezes it uncut, so
  its rows keep cutting the Form. Every regeneration of a session goes
  through its kernel, including documents resolved for a design-option
  combination, edits in an option, previews and exports of a combination,
  so an option layer that changes a cut element keeps its cut (M5-5.6).
  The session keeps a cache of row results (`model::cut::CutCache`,
  M5-5.7) keyed by the target's source body, the rows before, the row
  (uid, phase) and the cutter's body: a regeneration calls the kernel only
  for rows whose inputs changed. The cache is not part of the document and
  never changes a result.
- **Voids.** A Form of category `Forms` that is the cutter of at least one
  `cut` row is a *void* (Revit: a void form). It is derived from the table,
  not stored. As in Revit, views hide a void once it cuts; it shows faint
  (translucent, dashed edges, selectable) when View > Show voids is on, when
  it is selected, or when an element it cuts is selected. Exports leave it
  out as an element (IFC, OBJ / glTF, Revit) and quantities do not count it. Deleting its last cut row makes it an ordinary Form again. Walls,
  floors and openings used as cutters stay ordinary elements.
- **Interop of cuts.** IFC: a cut wall or slab gets an `IfcOpeningElement`
  (the cutter's body; `GlobalId` from the row's uid) and an
  `IfcRelVoidsElement`; other cut elements carry their cut body; rows made
  after the export phase are left out. Revit: Forms send their cut body as
  a `DirectShape`; native walls and floors are rebuilt by Revit from their
  parameters, so their cuts are not sent and the plan carries one warning
  `ferro.revit.cut_not_sent` (freeze them to send the cut body).
- **Wall-end joins** (M5-5.2, `model::join`, like Revit's automatic wall
  joins) stay inferred: straight walls whose location ends meet (within
  1 mm) are mitred (L); a wall end on the middle of another wall stops at
  its face (T); three or more ends at one point stay square (ADR 0001,
  0002). They follow every edit, so walls moved into contact join and walls
  moved apart separate. Each wall end has a **join state** `join_start` /
  `join_end`: `auto` (default, omitted from files) or `disallow` (Revit
  `DisallowWallJoinAtEnd`): a disallowed end stays square, never joins and
  is not seen by the other walls, even when touching. A `join` row between
  two walls whose ends meet sets the corner type to **butt** with the row
  order as join order: `first` runs through to the far face of `second`,
  `second` stops at the near face of `first`; without a row the corner is
  mitred. At a T the crossed wall wins by default; a row with the stem
  `first` makes the stem run through and cuts the crossed wall through the
  kernel. Command: `set_wall` with `join_start` / `join_end`. Pinned walls
  may change join state (not a move, ADR 0008).
  Arc and NURBS walls (ADR 0001 amendment 2) join by the same rules
  through the end tangents of their location curves: a corner is the exact
  intersection of the two faces concerned (an offset curve with a line or
  another offset curve, found by Newton iteration from the tangent corner),
  and the end stays square when that intersection is not found. A T stem
  (straight, arc or NURBS) may end on a curved wall and stops at its face;
  tangent-continuous ends stay square. The frozen-wall extension below is
  for straight walls only.
- **Geometry joins** (M5-5.2, Revit's Join Geometry): a row `join [first,
  second]` between walls, floors and Forms (of any category; openings join
  through their host) makes the overlap belong to `first`: `second`'s
  geometry becomes `second` − `first` through the session's `Kernel` at
  regeneration, exactly like a cut row but `first` stays visible and is not
  a void. `first` contributes its unjoined, uncut body (joins do not
  chain); joins apply before cuts; several rows on one element apply in uid
  order. A wall pair already settled by its ends (L, or T whose stem
  loses) needs no boolean, and bodies that only touch (bounding boxes
  overlapping by no more than `VERTEX_TOL`) are left as they are. Join
  booleans share the session's `CutCache` (M5-5.7): the key chains the
  second element's source body, the rows before, the row (uid, phase, kind
  and element order, so a switched row never reuses an old result) and the
  first element's body; the cut chain then starts from the joined body. Walls and
  floors carry the result in `geometry`, Forms in their derived `cut_body`
  (Foundation's name for "body less cuts and joins"). Failures never fail a
  transaction: without a kernel `second` keeps its body with one
  `ferro.kernel.unavailable` warning per regeneration; a kernel error skips
  the row with a warning carrying its code. Commands: `create_relationship`
  / `delete_relationship` with kind `join` (Join / Unjoin Geometry) and
  `set_relationship` (`reverse: true` = Switch Join Order, the row keeps
  its uid). App: Solid tools Join Geometry `JG`, Unjoin Geometry `UJ`,
  Switch Join Order `SJ` (first pick wins), and "Disallow join" / "Allow
  join" per end in the viewport menu of a selected wall.
- **Joins survive freezing.** Rows reference element ids, which
  `set_geometry_source direct` keeps, so a frozen wall keeps its rows; its
  Form keeps the shape it had (mitred, butt, without geometry-join trims,
  which keep applying to the Form through the kernel). Freezing turns the
  wall's inferred end joins into `join` rows with the frozen wall `first`.
  A parametric wall end that touches a frozen wall (a Form of category
  `Walls`) it has a `join` row with is extended square to the far side of
  that Form, and the row trims it back: an L stays mitred, a T stem stops
  at the face, as before freezing.
- **Interop of joins.** IFC: every L / T wall join is an
  `IfcRelConnectsPathElements` (`ATSTART` / `ATEND` / `ATPATH`; relating
  element = the row's `first`, GlobalId = the row's uid when there is a
  row, else derived from the two wall uids); geometry joins write the
  joined bodies. Revit: disallowed ends are sent
  (`WallUtils.DisallowWallJoinAtEnd`); rows between native walls / floors
  become `JoinGeometryUtils.JoinGeometry` + `SwitchJoinOrder` so `first`
  cuts (wall pairs whose ends meet are left to Revit's wall joins); a native
  element joined to a Form is sent unjoined with `ferro.revit.join_not_sent`
  (the Form sends its joined body).
- Hosted openings use `host_id` and are deleted with their host.
- **Model curves** (ADR 0014 §4, M7-7.11.6): a `ModelCurve` element
  (category `model_lines`, body kind `model_curve`, `GeometrySource::Direct`,
  no solid) holds a chain of curves end to end within `VERTEX_TOL`, open or
  closed, planar or not, saved as `curves` (lines and arcs until
  `NurbsCurve` / `CurveChain` land, M7-7.11.1 / M7-7.11.2). Its computed
  `Length` is exact. A curve drawn while a Form is edited has the Form as
  `host_id` and is deleted with it. Move, rotate, copy, mirror and delete
  apply as to any element; a pinned model curve refuses moves, not
  reshapes. Not exported to IFC or Revit yet (ADR 0014 §9, M7-7.11.15).
- **Drives** (ADR 0014 §6.3): a `drive [model curve, wall]` row makes the
  wall's location curve the model curve's single curve on the plan (z
  ignored; a horizontal line, arc or open NURBS curve, ADR 0014 §6.1), in the transaction that creates the
  row or edits the curve. A wall has at most one driving curve; one curve
  may drive several walls. Editing the wall's curve directly (moving it
  alone, `set_wall`) removes the row in the same transaction with the
  warning `ferro.model.drive_removed`; moving curve and wall together keeps
  it. Deleting the model curve deletes the row and the wall keeps its last
  curve. A chain the wall cannot follow (several curves, a sloped arc or NURBS
  curve, a vertical line, a closed curve, or a curve tighter than half the
  wall's thickness) leaves the wall as it is with the warning
  `ferro.model.drive_unsupported`, whether the row is created or the curve
  is edited; the row stays, and the wall follows again once the curve can
  be followed. A drive may not move a pinned wall
  (`ferro.model.pinned`).
- Loadable family instances are hosted per their family's `FamilyHost`; a
  family with a host cut cuts its host like an opening (ADR 0013 §4).
- **Groups** (later) are elements referencing members; a group is not a Form.

## 3.9 Out of scope for v1 (but reserved)

Sheets are a Revit concept Ferro may need for documentation (phases,
design options and views landed, §3.10–§3.12; worksets landed, §3.17).
`Sheet` is a **reserved name**: do not use it for anything else. Sheets
and title blocks are intentionally left to Revit (views carry a scale
since ADR 0021, §3.11). Annotation inside Ferro's own views and model
(text notes, dimensions, annotation tags) is in scope since ADR 0016 (D-85),
§3.14.

## 3.10 Phases (ADR 0006, D-77)

A `Phase` is an element of category `Phases` (Revit: `Phase`, `OST_Phases`)
with an `order` and optional ISO dates (`YYYY-MM-DD`, information only). The
project's phases are ordered by `order` (then id); commands keep `order`
equal to the position. New documents have **no** phases; the first time the
simple mode (`set_renovation_status`) is used, "Existing" and "New
Construction" are created (if one phase exists it plays "Existing" and only
"New Construction" is added). `create_phase` on an empty list creates only
the phase asked for.

Elements placed in the model (Forms, walls, floors, doors, windows) carry
`phase_created` and `phase_demolished` (Revit: *Phase Created*, *Phase
Demolished*); both must be phases and demolished must not be earlier than
created (`ferro.model.invalid_phase_order`). Levels, types, materials and
phases have no phases (`ferro.model.not_phased`) and are in every phase.

**Missing fields.** No `phase_created` means "created before every phase":
the element is *existing* in every phase until it is demolished. This is the
state of unphased data (imports, models drawn before phasing was used, scan
results — ADR 0006 §7 asks for the first phase, which shows the same). Revit
instead assigns the view's phase on creation; the app does the same while
phasing is used (new elements get the view's phase in the same undo step),
but the kernel commands never guess a phase.

**`PhaseStatus`** of an element in a view of phase *v* (pure function
`model::phase::phase_status`):

| Created | Demolished | Status | Shown |
|---|---|---|---|
| after *v* | any | `future` | no |
| any | before *v* | `past` (gone) | no |
| *v* | *v* | `temporary` | yes |
| before *v* / none | *v* | `demolished` | yes |
| *v* | after *v* / none | `new` | yes |
| before *v* / none | after *v* / none | `existing` | yes |

`past` is not in ADR 0006 §3 (which lists five); it names elements already
demolished in an earlier phase, which Revit does not show either.

Deleting a phase used by elements fails with `ferro.model.phase_in_use`;
`delete_phase` with `merge_into` (the phase just before or after,
`ferro.model.phase_not_adjacent` otherwise) moves its elements to that phase
first (Revit: combine with previous / next).

**Simple mode** (`set_renovation_status`, ADR 0006 §4) maps to the first and
last phase: `existing` = created first; `demolish` = created first,
demolished last; `new` = created last.

**Quantities by status** (`PhaseQuantities`, MCP `get_phase_quantities`):
per category and shown status, count, volume of closed bodies and area
(floors: plan area; walls: gross length × height; others: the
`ferro.dimensions.area` parameter).

**Interop.** Phases are not IFC products: IFC export shows the export phase
(the last by default), leaves out future / past elements and writes
`Pset_<Class>Common.Status` = `NEW` / `EXISTING` / `DEMOLISH` / `TEMPORARY`
(`PEnum_ElementStatus`). Revit: phases are looked up by name (the Revit API
cannot create them) and *Phase Created* / *Phase Demolished* are set by name.

**Phased cuts** (ADR 0006 §5, M5-23.6). A `cut` row's optional `phase`
says when the cut is made. In a view of a phase before it the target is
uncut; in the row's phase the removed part is demolished; in later phases
the target is cut. The stored geometry is the latest state (every row
applied). `model::cut::body_in_phase` gives the body in any phase and
`removed_in_phase` the part a phase removes; `get_phase_quantities`
(`PhaseQuantities::from_document_with_kernel`) counts each element with
its body in the phase and, for an element *existing* in the cut's phase,
adds the removed volume to its category's `demolished` volume (count
unchanged: a removed part is not an element). A wall *new* in the cut's
phase has no demolished part. The app draws the target uncut before the
row's phase and cut from it on. In the row's phase, for an element
*existing* there, the removed part follows the view's phase filter like a
demolished element (M5-23.10): overridden, it is drawn as a display-only
solid with the demolished look (translucent red, dashed edges, not
selectable); hidden, only the cut element is drawn; *No overrides* draws
the element as it was before the phase's rows. A cut made in the app while
phasing is used is made in the view's phase.

## 3.11 Views (D-33, M5-22)

A `View` is an element of category `Views` (Revit: `View`, `OST_Views`).
Its `ViewType` is one of:

| `ViewType` | Revit | Cut |
|---|---|---|
| `view_3d` | `View3D` | optional `SectionPlane` and `SectionBox` (the box limits the view while `section_box_active`) |
| `plan_view` | `ViewPlan` | horizontal plane at the level + `ViewRange.cut_height` (default 1200 mm); the level is the element's `level_id` |
| `section_view` | `ViewSection` | its `SectionPlane`, showing `depth` mm beyond it (default 10 m; the far clip is not drawn yet) |

Every view carries a `ViewCamera` (eye, target, up, perspective / parallel,
vertical field of view; mm and radians), a `DisplayStyle` (shaded, X-ray,
wireframe, hidden line), `hidden_elements` (sorted, unique; only elements
with geometry, levels and annotation, §3.14), `hidden_tags`, an optional `phase` (none = the
last phase), a `PhaseFilter`, and `design_options`, the combination shown
(ADR 0006, ADR 0021 §3: open options, at most one per option set, sorted;
empty = the primary of every set; set with `set_view`; deleting or
accepting an option drops it from every view in the same transaction), and an
optional `work_plane` (ADR 0037 §3: the view's set work plane; Revit
`View.SketchPlane`; omitted when none). View names
are unique (`ferro.model.duplicate_name`).

Commands: `create_view`, `set_view` (also hides / unhides elements with
`hide`, `unhide`, `unhide_all`, and sets the phase; `null` clears a 3D cut,
a section box or the phase), `delete_view`. Failure codes:
`ferro.model.invalid_view` (degenerate camera — eye and target within
`VERTEX_TOL`, up along the view direction, field of view outside (0°, 180°)
—, view range not ordered `view_depth ≤ bottom ≤ cut_height ≤ top`, section
box without volume, depth ≤ `SHORT_CURVE_TOL`, a field the view type does
not have), `ferro.model.not_a_view`, `ferro.model.not_hideable`, plus the
usual `not_found`, `not_a_level`, `not_a_phase`, `invalid_name`.

**References and deletion.** The view's phase, hidden elements, design
options and work plane are element references: ids in memory, uids in files and in the
change format (`model::change::visit_element_refs`). Deleting an element
removes it from every view in the same transaction, silently. Deleting a
level deletes its plan views, and deleting a view deletes its view
annotation (Revit behaviour, §3.14). A phase used only by views
is not *in use*: deleting it clears those views' phase (they show the last
phase); `delete_phase` with `merge_into` moves views to the phase merged
into, like elements.

**View Control Bar fields** (ADR 0021 §3, ADR 0020 §2.6 / §2.8), all
optional in files and set by `create_view` / `set_view` under the same
names: `scale` (the *n* of 1 : *n*, 1 to 100 000, default 100),
`detail_level` (coarse / medium / fine, default medium), `crop_region`
(`CropRegion {min, max}`, mm in the view plane, plan and section views;
`min < max` by more than `SHORT_CURVE_TOL`), `crop_view` and
`show_crop_region` (plan and section views; on needs a region),
`section_box_active` (3D views, default true; off keeps the box),
`hidden_categories` (sorted, unique; `set_view` takes `hide_categories` /
`unhide_categories`; materials, phases, views, design options and
worksets are refused with `ferro.model.not_hideable`),
`workset_visibility` (a list of `{workset, shown}` overrides sorted by
workset; absent = the workset's `visible_by_default`; `set_view` replaces
the list; a non-workset is `ferro.model.invalid_workset`) and
`worksharing_display` (`off`, `worksets`, `checkout_status`, `owners`,
`model_updates`). A field the view type does not have is
`ferro.model.invalid_view`. The overrides' worksets are element
references (uids in files); deleting a workset drops its overrides.

**Phase filters** (Revit names): show all (default), show complete, show
new, show previous + demo, show previous + new, show demo + new, no
overrides. `PhaseFilter::graphics(status)` gives normal / overridden /
hidden per status; future and past are always hidden. Overridden means the
status graphics (existing grey, demolished / temporary red and dashed).

**In the app** the screen shows the active view. Each change except the
camera is one `set_view` undo step; orbiting never creates undo steps (as
in Revit): the camera is written only by *Save camera*; switching to
another view remembers where the user left the old one as app state for the
session and restores it on return. A document without views shows a default 3D view held in
memory; the first view change creates it as "3D View" in the same undo
step, so opening and looking never changes a file.

**Interop.** Views are not IFC products and are not exported. They are not
synced to Revit yet (Revit views need view family types; a later task).

**App state of a View tab** (ADR 0021 §2, §4, §5): temporary hide /
isolate (by element or category; hides add up, an isolate replaces; new
elements join an isolate; *Apply to view* turns it into one `set_view`) and
reveal hidden elements are never saved, never in undo and never seen by
agents. The View Control Bar at the bottom of the Viewport tab writes view
state through `set_view` and app state locally.

## 3.12 Design options (ADR 0006, D-32)

An `OptionSet` and its `DesignOption`s are elements of category
`DesignOptions` (Revit: `OST_DesignOptions`). An option's set is its
`host_id`, so deleting a set deletes its options. Sets are ordered by
`order`; options within a set too. `create_option_set` makes the set with
its first option "Option 1", primary.

**Option layer.** An option holds a list of `Change`s in the change format
(M5-26): paths `/elements/<uid>...` and `/relationships/<uid>...` (a join
or cut that exists only in that option). A whole new element adds it, a
`remove` of `/elements/<uid>` hides a shared element in that option, a
property path overrides it (e.g. `/elements/<uid>/body/top/height`). Shared
elements are never copied. A layer never touches the project, option sets /
options or the `design_option` field, and stores no derived data
(regenerated geometry `body/geometry`, read-only computed parameters).
Layers are checked against the shared model on write
(`ferro.model.invalid_option_layer`).

**Status.** `open`; `accepted` (its layer was merged); `archived` (another
option of its set was accepted). Only open options are shown, edited or
primary; every set with open options has exactly one primary
(`ferro.model.invalid_design_options` otherwise). The primary option cannot
be deleted (`ferro.model.option_is_primary`).

**Combination.** One open option per set; sets not named show their primary;
sets without open options show nothing. `resolve(doc, combination)` (pure,
`ops::design_option_commands`) applies the chosen option layers in set order
and regenerates. Two option layers that touch the same property (or one removes
what another changes, `model::change::conflicts`) are reported as
`ferro.model.option_conflict`, never merged. In a resolved document every
option carries an empty layer (resolving again changes nothing) and each
element added by an option layer has `design_option` = that option. In the shared
model `design_option` is always `None`.

**Editing in an option.** `Session::execute_in_option(option, combination,
command)` runs any command on the document seen in the combination and
stores `diff(seen without this option, edited)` (minus derived data) as the
option layer, through one `set_design_option` (one undo step). Editing an
element that only another set's option adds fails with
`ferro.model.invalid_option_layer`. MCP: every command tool takes an
optional `in_design_option`.

**Accept** (`accept_design_option`): the option layer is applied to the shared model;
the option becomes `accepted`, the other open options of its set
`archived` (kept with their layers).

**Stale option layers.** A shared change that makes an open option layer fail (e.g.
deleting an element the option overrides) commits with a
`ferro.model.option_layer_stale` warning on the option; the option layer is kept and
`resolve` reports `ferro.model.invalid_option_layer` for it.
`model::change::partition_applicable` splits the edits that still apply,
for an explicit repair with `set_design_option`.

**Interop.** IFC exports the primary combination (the app: the
combination shown). Revit gets the primary combination, with a `warning`
operation when other open options exist (Revit design options are a later
step).

## 3.13 Pins (ADR 0008, D-79)

Every element has `pinned: bool` (Revit `Element.Pinned`). A pin keeps an
element where it is, as in Revit: it guards datums and big references
against a stray drag, a careless agent or a script, and nothing more.

Rules:

1. **What a pin blocks.** Deleting a pinned element and moving it fail
   with `ferro.model.pinned` naming the element, and roll back. Moving
   (`Element::pin_moved`) is: a level's elevation changing; a wall's
   location curve changing (moved, rotated, an end dragged); a door or
   window sliding along its wall or going into another; a Form's body or
   a floor's outline moved as a whole (translation, rotation or mirror;
   changes within `VERTEX_TOL` are not moves). Deleting a host whose
   hosted element is pinned is refused the same way (the failure names the
   pinned element, then the host). An option layer may not move or remove
   a pinned element either (`set_design_option`, or editing in the option).
2. **What stays free.** Everything else: parameters, type, name, level and
   offsets, phase, category, editing a Form's shape (push / pull, moving
   some of its vertices, scaling, freezing / unfreezing) or a floor's
   profile, option-layer overrides other than moves, copying (copies are
   not pinned), and everything regeneration derives (a pinned wall
   re-mitred because its neighbour moved, a pinned Form following its
   unpinned level).
3. **Where it is enforced.** In the `Transaction` (`finish`, step 0, before
   regeneration): each element pinned when the transaction began is
   compared with what the commands made of it, so every path (commands,
   MCP, scripts, agents, plugins, design options, `apply_changes`) obeys
   it alike. An element pinned when a transaction begins stays pinned for
   that whole transaction: unpinning takes effect from the next one.
4. **Who may unpin.** Anyone who may edit (`set_pinned`): the user, an agent
   under its normal autonomy (in a Proposal when it proposes), scripts and
   plugins. No extra rule.
5. **Auto-pin.** `ProjectSettings.auto_pin_datums` (default `false`, as
   Revit; omitted from files when `false`; `set_project_name
   {auto_pin_datums}` switches it) pins new datums (levels, grids,
   reference planes: `Category::is_datum`) on creation. Linked models will
   be created pinned once they exist.
6. **Interop.** Revit: `pinned` travels in the plan's level, wall, floor,
   opening, DirectShape, grid and reference plane operations (omitted when false); the add-in sets
   `Element.Pinned` (unpinning while it applies an operation); the Revit
   snapshot reports `pinned` and an import makes Ferro's pins follow
   Revit's. IFC: not exported.

## 3.14 Annotation (ADR 0016, D-85)

Text notes, dimensions and annotation tags belong to Ferro's own views and
model. Sheets, title blocks and view scale stay with Revit. Annotation has
no solid, no materials and no phases (`ferro.model.not_phased`); it can be
pinned, hidden per view and moved like other elements.

| Body | Category | Revit | Type body |
|---|---|---|---|
| `TextNote` (`text_note`) | `text_notes` | `TextNote` | `TextNoteType` (`text_note_type`) |
| `Dimension` (`dimension`) | `dimensions` | `Dimension` | `DimensionType` (`dimension_type`) |
| `AnnotationTag` (`annotation_tag`) | `annotation_tags` | `IndependentTag`, `RoomTag` | `AnnotationTagType` (`annotation_tag_type`) |

**Scope.** Every annotation element has an `AnnotationScope`: `{"view": id}`
(Revit `OwnerViewId`: shown only in that view, deleted with it) or `"model"`
(every view; its `level_id` comes from the ADR 0012 elevation rule: the
highest level at or below its first point). The owner view is an element
reference (ids in memory, uids in files and changes).

**Text notes.** `content` (UTF-8, `\n` line breaks, 1 to 4096 characters
after trimming trailing whitespace), `origin` (mm), `facing` (`camera`, or
`plane {x_dir, up}`), `align` (horizontal left / center / right, vertical
top / middle / bottom; default top left), optional wrap `width`, up to 16
`leaders` (`end`, optional `elbow`, `side`), `format` overrides and a
`height` override. A `TextNoteType` holds `font` (default the bundled
"Noto Sans"), `height`, `size_basis` (`paper`: printed mm, constant screen
size until views have a scale, 0.5 to 100 mm; `model`: real mm, 1 mm to
100 m), `format` (`bold`, `italic`, `underline`, `case`), `leader_arrowhead`
(`arrow`, `dot`, `tick`, `none`) and `background`. Case is a display
transform: `model::text_note::display_text(content, case)` gives the shown
string (Unicode upper / lower, `title` capitalises each word); `content` is
never rewritten. The document stores no text extent: core has no font
metrics.

**Dimensions.** `dimension_kind` (`aligned`, default; `linear` along a
`direction`; `angular`: vertex then one point on each arm), `references`
(`point {at}` or `element {element, anchor, at}`), `scope`, plane `normal`
(default +Z), `offset` of the dimension line, `text_override`, `prefix`,
`suffix`, `format` and `height` overrides. Anchors are stable names, never
topological indices: wall `location_start`, `location_end`,
`face_exterior`, `face_interior`, `core_exterior`, `core_interior` (points
of the wall's start section at its base; straight walls only for faces);
level and grid `datum`; door and window `center`, `edge_left`,
`edge_right`. Regeneration re-reads every anchor; `at` keeps the last
point, so a lost anchor keeps its position and warns
`ferro.annotation.dimension_reference_lost`. Deleting a referenced element
turns its references into points (same warning). The value is always
derived (`Dimension::values`), shown in the project units. A
`DimensionType` holds the text settings, `tick_mark`, `witness_gap` and
`witness_extension`.

**Annotation tags.** `tagged` (an element reference; the tag is deleted
with it), `scope`, `head`, `facing`, `leader` with optional free `end` and
`elbow`, `format` and `height` overrides. An `AnnotationTagType` names its
`tagged_category`, a `label` (keys `name`, `type_name` or a parameter key
read from the element, else its type, each with prefix and suffix), text
settings and a `frame` (`none`, `box`, `circle`, `ellipse`). The label is
derived, never stored; it shows `?` while every value is empty. Built-in
keys `ferro.common.mark` (Revit `ALL_MODEL_MARK`) and
`ferro.common.type_mark` (`ALL_MODEL_TYPE_MARK`, on the type) are the
default labels (type mark for walls, name for rooms, mark otherwise).
Types, materials, phases, views, design options, levels and annotation
cannot be tagged.

**Default types.** Documents start without annotation types. The first
command that needs one creates it: text "2.5 mm", "3.5 mm", "5 mm"
(paper) and "Model 250 mm" (model); dimensions "Linear 2.5 mm" (paper) and
"Model 250 mm" (model); one tag type per tagged category ("Doors Tag"…).
View annotation defaults to a paper type, model annotation to a model type.

**Interop.** IFC exports no annotation by default (`IfcAnnotation` with
`IfcTextLiteralWithExtent` when asked, ADR 0016 §7, still to build). The
Revit plan does not send annotation yet.

## 3.15 Structure: columns and beams (ADR 0015 §1, §5)

Columns and beams are **Profile** elements: core bodies swept from the
built-in section of their type. Their geometry is a regenerated cache
(`GeometrySource::Parametric`); freezing to `Direct` works as for walls.

`ProfileShape` (stable tag `shape`) is the section of a profile type, in
its own frame (`u` across, `v` up, centred on the bounding box, mm):
`rectangle {w, d}`, `circle {d}`, `i {h, b, tw, tf}`, `l` / `t` / `c` /
`box {h, b, t}`, `pipe {d, t}`, `custom {outer, holes}`. A size under
0.5 mm fails with `ferro.geom.degenerate` (e.g. a zero flange); walls that
leave no web, opening or bore fail with `ferro.geom.invalid_profile`.

| Body (kind tag) | Category | Stored inputs |
|---|---|---|
| `ColumnType` (`column_type`) | `columns` or `structural_columns` (the category of its columns) | `profile`, `material` |
| `Column` (`column`) | `columns`, `structural_columns` | `location` (base point in plan), `rotation` (section about +Z, rad), `base_offset`, `top: WallTop`, `slant: Option<{top}>` (structural only: plan position of the top), `mirrored` (section reflected across its v axis; set by `mirror_elements`, ADR 0017 §1.6; omitted when false) |
| `BeamType` (`beam_type`) | `structural_framing` | `profile`, `material` |
| `Beam` (`beam`) | `structural_framing` | `curve` (3D line or arc, z from the level), `usage` (`BeamUsage`: `beam`), `z_justification` (`top` default, `center`, `bottom`), `y_justification` (`left`, `center` default, `right`), `rotation` (section roll, rad), `mirrored` (as for `Column`) |

Rules:

1. A column's base is its level + `base_offset`; its top is `WallTop`
   (unconnected height or level + offset). Moving a level moves both; a
   deleted level is absorbed into the offsets so the column stays where it
   is. A top not 0.5 mm above the base fails with `ferro.column.no_height`;
   a slanted axis flatter than 30° from horizontal fails with
   `ferro.column.slant_too_flat`.
2. A column type serves columns of its own category only; type names are
   unique per category. `set_element_type` swaps a column's type within its
   category and a beam's type among beam types.
3. A beam's section stays upright (its `v` axis in the vertical plane of
   the curve) and square to the curve; on a curve that is not horizontal
   the side faces between tessellation stations may be split into
   triangles to stay planar. A beam under 0.5 mm fails with
   `ferro.beam.too_short`; a closed or vertical curve fails with
   `ferro.beam.curve_unsupported` (use a structural column).
4. Beam ends connect to columns and beams with `connect` rows
   (`create_relationship`, ADR 0004 §5); joins and attach rows follow the
   ADR 0015 §5 table when the kernel cuts them.
5. Interop: IFC `IfcColumn` (`.COLUMN.`) / `IfcBeam` (`.BEAM.`) with
   `Qto_ColumnBaseQuantities` / `Qto_BeamBaseQuantities` (Length,
   NetVolume); grids export as one `IfcGrid` of `IfcGridAxis`. Revit:
   columns and beams go as direct shapes of their category until the
   add-in carries profile families (ADR 0004 §1.5 fallback); grids and
   reference planes are native (`grid`, `reference_plane` operations).

### Foundations (ADR 0015 §5, wave B)

| Body (kind tag) | Category | Stored inputs |
|---|---|---|
| `FoundationType` (`foundation_type`) | `structural_foundation` | `foundation_kind` (`isolated`, `wall`, `slab`), `profile` (isolated: the pad in plan), `thickness`, `width` (wall: bearing footing) or `heel` / `toe` (wall: retaining footing), `structure` (slab layers), `material` |
| `Foundation` (`foundation`) | `structural_foundation` | `foundation_kind`, `location` + `rotation` (isolated), `outline` + `holes` (slab), `offset`; the host wall of a wall foundation is `Element::host_id` |

1. Every foundation hangs down from its top by its type's depth. The top of
   an isolated footing or slab is its level + `offset`; the top of a wall
   foundation is its wall's base + `offset`.
2. A wall foundation follows its wall (its section is the wall's location
   curve offset to the footing edges: lines, arcs and NURBS) and is
   deleted with it. `width` centres a bearing footing on the wall; without
   it the footing reaches `heel` beyond the wall's interior face and `toe`
   beyond its exterior face.
3. A foundation's kind is its type's; `set_element_type` swaps types of
   the same kind only. Moves, rotations and mirrors move isolated footings
   and slabs; a wall foundation goes with its wall. A deleted level is
   absorbed into `offset`.
4. A thickness, width or pad size under 0.5 mm fails with
   `ferro.foundation.zero_size`; slab layers under 0.5 mm with
   `ferro.floor.thin`; a wall foundation without a wall with
   `ferro.foundation.no_host`; inputs of another kind with
   `ferro.foundation.invalid_input`.
5. Interop: IFC `IfcFooting` `.PAD_FOOTING.` / `.STRIP_FOOTING.` with
   `Qto_FootingBaseQuantities`, and `IfcSlab` `.BASESLAB.` for a slab
   (ADR 0015 §3). Revit: direct shapes of `OST_StructuralFoundation` until
   the add-in creates isolated footings, `WallFoundation`s and foundation
   slabs (ADR 0004 §1.5 fallback).

## 3.16 MEP: connectors, curves, fittings, systems (ADR 0019)

| Body (`kind`) | Categories | Holds |
|---|---|---|
| `MepCurve` (`mep_curve`) | `pipe_curves`, `flex_pipe_curves`, `duct_curves`, `flex_duct_curves`, `cable_trays`, `conduits` | `curve` (the centre line between the two nodes, model coordinates: a `Line`; flex: an interpolated NURBS curve or a line), `size` (`MepSize`: `{diameter}` \| `{width, height}` \| `{oval: {width, height}}`, mm; pipes and conduits the nominal size), `system_type`, `horizontal_justification`, `vertical_justification` (what the drawn points were, applied by `create_<noun>`), `roll` (rad); type = `Element::type_id` |
| `MepCurveType` (`mep_curve_type`) | the six curve categories | `shape`, `segments` (`{material, schedule, sizes: [{nominal, inner, outer}], min, max}`), `routing` (`elbow`, `junction` + `junction_kind`, `cross`, `transition`, `union`, `cap`: ordered `{family_type, min, max}`), `material`, `default_size`, `standard`, `insulation`, `lining`, `thickness` (trays) |
| `MepSystemType` (`mep_system_type`) | `piping_systems`, `duct_systems`, `electrical_systems` | `classification` (`SystemClassification`), `abbreviation`, `material` (system colour), `ifc_predefined` |
| `MepSystem` (`mep_system`) | the system categories | `seeds`, `base_equipment`; type = `Element::type_id`; members derived |

Rules:

1. **Connectors are derived** (`model::mep::connectors_of`): an MEP curve has
   connector 0 at its effective start pointing back along it and 1 at its
   effective end; a family instance has its definition's `mep` connectors
   placed by its transform. Two connectors may connect when domain, shape
   and size (rectangles also swapped) match within `VERTEX_TOL`, origins
   coincide and directions are opposite within `ANGLE_TOL`; a curve end may
   also join a fitting connector on the curve's line. Otherwise
   `ferro.mep.cannot_connect` names the failing rule.
2. **Connections are `connect` rows with `connectors`** and the only stored
   connectivity; a connector is in at most one row
   (`ferro.mep.connector_in_use`), an index must exist
   (`ferro.mep.not_a_connector`). Rows change no geometry except that a
   curve end joined to a fitting, accessory or equipment connector on its
   line ends there (the effective end); one off the line warns
   `ferro.mep.connection_broken` and keeps the drawn end.
3. **Sizes** snap up to the type's listed sizes (`ferro.mep.size_rounded`,
   stored rounded); above the largest or under 0.5 mm fails
   `ferro.mep.size_out_of_range`; a shape the type does not have, or a rigid
   curve that is not a line, fails `ferro.mep.invalid_curve`; effective ends
   closer than 0.5 mm or reversed fail `ferro.mep.curve_too_short`.
4. **Fittings are family instances** of the fitting categories, placed by
   the command that changed the curves (never by regeneration): elbow at the
   angle between two curves, transition between two sizes in line (larger
   first), tee where a curve ends on another (the in-line pair is the main),
   cross for two in-line pairs, none for two curves of one size in line (a
   direct row), and a `ferro.mep.no_fitting` warning (the command still
   commits) when no routing rule fits or the family cannot make the angle;
   five curves at a node warn `ferro.mep.too_many_connections`. The
   built-in fitting families (`Ferro Pipe Elbow` …, 30 for pipe, round duct,
   rectangular duct, cable tray and conduit × elbow, tee, cross,
   transition, union, cap) are face-based families placed without a host,
   compiled into core from `library/standard/mep/`.
5. **Follow**: moving or editing an MEP curve moves the fittings at its
   moved ends, stretches the curves beyond them and re-resolves those nodes
   keeping fittings of the same type; a moved fitting stretches its curves.
   One level deep, one transaction.
6. **Systems**: membership is derived by walking MEP connections from the
   seeds through curves, fittings and accessories, stopping at equipment
   that is not a seed; an element reached by two systems belongs to the
   lower uid (`ferro.mep.systems_overlap`); a system without seeds warns
   `ferro.mep.system_empty`; a member curve of another system type warns
   `ferro.mep.classification_mismatch`.
7. **Parameters** (`ferro.mep.*`, `model::mep::keys`): insulation and
   lining thickness / material are stored on curves (`set_<noun>`) and,
   in the same transaction, on the fittings at the curve's two nodes (the
   node's fitting and chained transitions take the thickest covering of
   the node's curves with that curve's material, and lose it when none has
   one; ADR 0019 amendment 5). Every node resolve applies the same rule
   (`create_<noun>`, `connect_mep`, `regenerate_mep_fittings`, follow, a
   type default): a new or replaced fitting takes its curves' thickest
   covering; a fitting kept by the resolve (same uid) takes it only for a
   kind it has none of, so a `set_parameter` override survives; a kind none
   of the curves has is left as the fitting has it. Known limit: a fitting
   override to *no* covering cannot be told from never set, so a resolve
   refills it; remove it through `set_<noun>`.
   `set_parameter` on a fitting edits only it.
   A fitting stores its sizes and `ferro.mep.angle`. Length, slope and offsets
   are computed on read.

## 3.17 Worksets (ADR 0020 §2, phase 1)

A user `Workset` is an element of category `worksets` (Revit user
workset; Revit has no category for it, `WorksetTable`) with body
`{order, visible_by_default, is_default}`; its name is the element's
`name`, unique ignoring case. Every element belongs to exactly one
workset, derived by `model::workset::workset_of` (`WorksetRef`):

| `WorksetKind` | Elements | Stored |
|---|---|---|
| `view` | a `View` and its view-scope annotation ("View: <name>") | no |
| `family` | a `Family` and its `FamilyType`s ("Family: <name>") | no |
| `standards` | other types, materials, phases, option sets and options, worksets ("Project Standards") | no |
| `user` | everything else | `Element.workset` (a uid in files) |

Rules:

1. A document without worksets carries no workset data. The first
   `create_workset` makes it workshared: that workset is the default and
   takes every element that takes a user workset, in the same transaction.
2. At every commit (`Transaction::finish`), an element that takes a user
   workset and has none goes to the default workset; a derived one carries
   none; a reference to a missing workset fails with
   `ferro.model.invalid_workset`.
3. Exactly one workset is the default (`set_workset {is_default: true}`
   moves it). `delete_workset {move_to}` moves its elements first.
4. The **active workset** is per user, app state: the session runs a
   creating command with `Session::execute_in_workset`, which records the
   command and the `set_element_workset` it implies as one journal entry
   and undo step, so a replay lands the same. Agents and scripts pass
   `workset` on creating commands (`ferro_tools::with_default_workset`
   applies the app's active workset when they do not). Copies go to the
   active workset, not the source's.
5. Visibility: a workset is shown in a view unless the view's
   `workset_visibility` hides it or, without an override, its
   `visible_by_default` is false (§3.11). Hidden worksets are not drawn,
   picked or snapped to; *Reveal hidden elements* shows them.

Commands: `create_workset`, `set_workset`, `delete_workset`,
`set_element_workset`; query `list_worksets`; `get_element` adds `workset`
and `workset_ref` in a workshared document. Ownership, central models and
open / closed worksets are phase 2 (ADR 0020 §3, §4).

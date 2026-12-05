# 0013. Loadable families

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** D-14, D-43, D-54, D-66, D-67, D-69, D-70, D-71; chapter 3
  (§3.3, §3.7, §3.8), chapter 5 (glossary, verbs), chapter 6 (`.ffa`,
  Revit and IFC mapping); ADR 0002 §6, ADR 0004 §1.5, ADR 0010 §10;
  tasks M5-6, M5-25, M6-4, M6-8, M6-9, M7-7.3, M7-7.12

## Context

The owner wants Revit's elements, placed as freely as in SketchUp, and a
ready ("spoon-fed") library: open Ferro, pick a family, place it and keep
drawing. He also wants a very visual family editor.

Today:

- D-14 and D-70 name loadable families, and D-43 fixes the `.ffa` file,
  but nothing is built. `Element::type_id` is reserved.
- Doors and windows are an `Opening` body (`opening_kind`, `position`,
  `width`, `height`, `sill`) with fixed defaults (900 × 2100 and
  1200 × 1200). They have no type or family. In Revit they become the
  first loaded door or window family (ADR 0002 §6).
- D-71 says any Form can become a Form type with instances, with no group
  concept. Nothing is built (M6-4).
- D-54 allows a full geometric constraint solver in the family editor but
  does not require one.
- `ferro-core` is pure (D-19): it cannot read files, so loading a family
  file is an edge job.

Revit model: a `Family` (from an `.rfa`) owns `FamilySymbol`s (types)
and is placed as `FamilyInstance`s. The family's template fixes its
category and host (level, work plane, face, wall, floor, ceiling, roof).
The family editor uses reference planes, dimensions labelled with
parameters, EQ constraints, aligned-and-locked geometry, formulas and a
type catalog. IFC exports each instance under its category's class, with
an `IfcTypeObject` per type.

This ADR uses the free 3D drawing grammar (ADR 0012) for placement and for
drawing in the family editor. New categories come from the element set
(ADR 0015), annotation families from ADR 0016, mirror and align of
instances from ADR 0017, and the type-editing UI from ADR 0018.

## Decision

### 1. Three bodies in `model`

Loadable families add three element bodies to `ElementBody`
(`crates/ferro-core/src/model/family*.rs`, owned by families):

| Body (`kind` tag) | Element | Revit | Holds |
|---|---|---|---|
| `Family` (`family`) | One per loaded family | `Family` | The **definition** (§2): name, category, host kind, parameters, reference planes, forms, host cut, mapping, `version` |
| `FamilyType` (`family_type`) | One per type | `FamilySymbol` | `family` (the `Family` element id), type parameter values in `params` |
| `FamilyInstance` (`family_instance`) | One per placement | `FamilyInstance` | Placement (§4), flips, host reference; instance values in `params`; derived `geometry` |

- All three take the family's `Category`, as `WallType` elements take
  `Walls`. A query by category filters by body kind.
- An instance's `type_id` points to its `FamilyType`. A value is read
  through the instance and falls back to the type (§3.5 rule 3).
- Families and types live in the shared model, as wall types do. Instances
  are ordinary elements: phases, design options, pins and relationships
  apply unchanged.
- Only categories marked loadable can hold a `Family`: `Doors`, `Windows`,
  `Furniture` and `GenericModels` now, plus the loadable categories that
  ADR 0015 adds (casework, plumbing fixtures, planting, site, parking…).
  Any other category fails with `ferro.family.category_not_loadable`. This
  ADR adds no category.
- **Profile categories.** Columns, structural columns, structural framing
  and isolated foundations are core *Profile* elements (ADR 0015 §1), not
  family instances. A `Family` of category `Columns`,
  `StructuralColumns`, `StructuralFraming` or `StructuralFoundation` may be
  loaded only as the look of a Profile type (a `ColumnType` / `BeamType` /
  `FoundationType` pointing to it); it is placed with `create_column` /
  `create_beam` / `create_foundation`. `place_family_instance` with such a
  type fails with `ferro.family.category_not_loadable`. One column model
  serves IFC, Revit and schedules.
- `kind` in the definition is `model` (3D). `annotation` (2D symbols, tags,
  title blocks) is reserved for ADR 0016.

### 2. What a family definition holds

The definition is data, never code (D-43). In a project it is stored
inside the `Family` element, so a `.fro` file is self-contained, as in
Revit. In a file it is the `family` object of a `.ffa` (§6).

1. **Settings.** `uid`, `name`, `category`, `kind`, `host` (§4),
   `version` (an integer that goes up on each save; used for reloads),
   `classification` (D-40), `revit` and `ifc` mapping overrides (§9, §10),
   `standards` (the norms the sizes were checked against, e.g. TCVN), and
   an optional `preview` image.
2. **Parameters.** Each has a `name` (unique in the family; formulas and
   labels use it), a storage `key`, a `scope` (`type` or `instance`), a
   `data_type` (`ParameterDataType`, so lengths carry `QuantitySpec`
   length), a `default`, an optional `min` and `max`, an optional
   `formula`, and a `group` for the Properties panel.
   - A key is either a **built-in** key or a family key with its own
     `ParameterDefinition` `Uid` (any `snake_case` dotted key outside
     `ferro.`; default `family.<snake_name>`). Values are matched by
     definition `Uid` on reload, so renaming a parameter keeps its values.
   - New built-in keys, shared by every family so that schedules, IFC and
     Revit read them the same way: `ferro.family.width`,
     `ferro.family.height`, `ferro.family.depth` (type lengths, mm),
     `ferro.family.offset` (instance length, mm: above the level for
     level-based, above the wall base for wall-based (a window's sill),
     along the face normal for face-based), and `ferro.family.material`
     (`ElementRef` to a `Material`).
3. **Formulas** (shared with M6-9). The grammar is numbers with an
   optional unit (`900`, `0.9m`, `30°`), parameter names (in brackets when
   they contain spaces, e.g. `[Frame width]`), `+ - * / ( )`, comparisons,
   `and` / `or` / `not`, and `if(c, a, b)`, `min`, `max`, `abs`, `round`,
   `roundup`, `rounddown`, `sqrt`, `sin`, `cos`, `tan`. Units are checked
   through `QuantitySpec` (length × length = area). A parameter with a
   formula is read-only. Parameters are evaluated in dependency order, and
   a cycle fails with `ferro.family.parameter_cycle`.
4. **Reference planes and labels.** This is the deterministic first solver
   (see 5 below). Three **origin planes** always exist and cannot be
   deleted: `center_lr` (normal X), `center_fb` (normal Y) and `ref_level`
   (normal Z). Their intersection is the family origin, which is the
   insertion point (Revit *Defines Origin*). Every other plane has a
   `name`, a `normal` (`x`, `y` or `z`; axis-aligned in this version) and
   exactly one **label**: `from` (a plane with the same normal) plus a
   `value` (a constant in mm, a parameter name or a formula). Its position
   is `from + value`. An EQ pair is two labels from the same plane with
   values `-s/2` and `+s/2`, tagged with an `equal` group so the editor can
   draw the EQ glyph. The planes form a tree rooted in the origin planes.
   A cycle fails with `ferro.family.plane_cycle`, and an unknown name fails
   with `ferro.family.unknown_reference`.
5. **Forms**, the family's geometry. Each form has a `name`, a `kind`, a
   `void` flag, an optional `material` (a parameter name), an optional
   `visible` (a bool parameter name), `detail` (a subset of coarse, medium,
   fine; D-69) and an optional `rotate` (an axis given as the line where
   two named planes meet, plus an angle formula, e.g. a door leaf's opening
   angle). Kinds:
   - `extrusion`: a profile in a plane of normal `n`, with `start` and
     `end` along `n`;
   - `blend`: two profiles with the same vertex count on two parallel
     planes;
   - `revolve`: a profile, an axis (two planes) and start and end angles;
   - `sweep`: a profile and a path of points;
   - `fixed`: a stored `Body` that does not flex (converted or imported
     geometry, or a Form type, §5).

   A **profile vertex** is a pair `[u, v]`. Each coordinate is a plane
   name (the vertex follows that plane; the editor shows a padlock) or a
   value (a constant or formula, measured from the origin plane of that
   axis). An edge may carry `through: [u, v]` to make it a 3-point arc.
   Extrusion ends, path points and blend planes are bound the same way.
   Voids are subtracted from the family's solids through the session's
   `Kernel`.
6. **Host cut** (hosted families only), what the instance removes from its
   host:
   - `rectangle`: four bound edges (`left`, `right`, `bottom`, `top`),
     cut through the host's thickness. It needs no kernel on straight walls
     (it reuses the opening generator) and is what doors and windows use.
   - `forms`: named void forms cut the host through the `Kernel` (floor
     drains, skylights, curved hosts).
7. **Types.** A family file carries its **type catalog**: a list of named
   types, each with values for type parameters. M6-8 adds CSV import and
   export of this table.
8. `constraints` is a reserved key for a later general solver.

**Why this solver.** D-54 allows a full solver in the family editor, but a
tree of labels from the origin planes covers what Revit families actually
use (sizes, offsets, EQ, angles). It is deterministic, has no convergence
failures and maps one-to-one to Revit labelled dimensions. Sketch
constraints that a tree cannot express (tangency, a fixed perimeter) wait
for the general solver, behind the reserved key.

*Amendment (ADR 0019 §4, 2026-11-24):* a definition of an MEP category
may hold an `mep` block: connectors bound to reference planes (domain,
shape, size linked to parameters, flow direction, classification) and,
for fittings, a `part_type`; `place_family_instance` takes an optional
`connect` argument (ADR 0019 §9).

### 3. Regeneration of a family

`model::family::regenerate_family(definition, type values, instance
values, kernel) -> Result<FamilyBody, Failure>` is pure and deterministic.
It runs in this order:

1. Evaluate parameters: instance values, then type values, then defaults,
   then formulas in dependency order. A value outside `min` / `max` fails
   with `ferro.family.value_out_of_range`.
2. Place planes in tree order.
3. Build each form in local coordinates. Forms whose `visible` is false,
   or that are not at the view's detail level, are skipped. Planar forms
   use `geom` / `topo`, and revolves and sweeps use the `Kernel`.
4. Subtract voids through the `Kernel`. Without a kernel, voids are skipped
   with one warning, `ferro.kernel.unavailable`, as for cuts.
5. Give faces ids derived from `(form name, profile edge index | start |
   end)`. The ids stay stable while the family flexes, so face-hosted
   instances and references survive (D-25).

Failure codes: `ferro.family.formula_syntax`, `ferro.family.formula_units`,
`ferro.family.formula_invalid` (division by zero, a domain error),
`ferro.family.parameter_cycle`, `ferro.family.plane_cycle`,
`ferro.family.unknown_reference`, `ferro.family.invalid_profile` (fewer
than 3 vertices, self-intersecting, zero area), `ferro.family.empty_form`
(length or angle below tolerance), and `ferro.family.value_out_of_range`.
They are errors: a command that makes any instance or type fail to
regenerate is rolled back (Revit: "can't make type").

The instance geometry is the local body after the instance transform
(§4). The session caches local bodies in `model::family::FamilyCache`,
keyed by family `uid` and `version`, type id and instance values, like
`CutCache`. The cache is not part of the document and never changes a
result, so 500 chairs of one type are built once.

### 4. Placing an instance (host kinds)

The definition's `host` (the Revit template) is one of:

| `host` | Placed on | Follows | Deleted with host |
|---|---|---|---|
| `level` (default) | A level (inferred from Z per ADR 0012) | Level elevation + `ferro.family.offset` | No |
| `work_plane` | A level, a `ReferencePlane` or a planar face | That plane | No; it falls back to the level with warning `ferro.family.host_lost` |
| `face` | Any planar face of an element with geometry | The face, by persistent face id (D-25) | No; it is orphaned in place with warning `ferro.family.host_lost` |
| `wall` | A wall (parametric, or frozen when `as_wall` holds) | The location curve: `position` along it, `ferro.family.offset` above the base | Yes |
| `floor`, `ceiling`, `roof` | That element's top or bottom face | The face, by XY and offset | Yes |

- **Placement.** `Location::Point { point, rotation }` holds the family
  origin. Local X is the *hand* direction (along the wall for wall-based),
  local Y is the *facing* direction (the wall's exterior normal), and local
  Z is up (the face normal for face-based). `flip_facing` and `flip_hand`
  mirror local Y and X. For a hosted instance, the host relation is
  `Element::host_id`, as for openings, plus a `host` reference (element
  and, for faces, the face id) that stores the position in the host's
  frame. Moving or regenerating the host moves the instance.
- **Hosted openings and free instances.** A family with a host cut is a
  *hosted opening*: its instance cuts its host when the host regenerates.
  There is no stored `cut` row, because the cut comes from the host
  relation, exactly like today's `Opening`. The rectangle cut on a straight
  wall reuses `ferro.opening.*` failure codes (`outside_host`,
  `too_small`, `too_tall`, `overlap`, `curved_host`, `no_host`), so agents
  handle doors the same way as before. Every other family is a *free
  instance*: it touches no other element's geometry.
- **Wrong host.** Placing a `wall` family without a wall fails with
  `ferro.family.host_required`. A host whose category the family does not
  accept fails with `ferro.family.wrong_host`.
  A family instance may host another on a face; hosts regenerate before
  the instances they host. A host that would close a cycle (the instance
  itself, or one it hosts) also fails with `ferro.family.wrong_host`; a
  cycle read from a file regenerates once with that code as a warning
  (M7-7.12.40).
- **Mirror** (ADR 0017) of an instance toggles `flip_hand` and moves the
  point. It never mirrors the local body, as in Revit.

### 5. Form types (D-71) are families

A Form type is a `Family` whose definition has one `fixed` form per source
Form and no parameters. Its instances are `FamilyInstance`s. The same
mechanism therefore covers components (M6-4) and loadable families:

- `create_family {forms: [ids], name, category}` replaces the Forms with
  one instance of a new family. The origin is the bottom centre of their
  bounding box, on their level.
- *Make unique* is `create_family {instance: id, name}`. It copies the
  instance's family and moves that instance to the copy.
- Saving a Form type as `.ffa` is the normal family save.
- Editing a Form type in the family editor (§11) and adding planes and
  labels turns it into a parametric family. Nothing else changes.
- **No groups.** D-71 stays. A Revit model group is not cloned: Ferro uses
  Form types, and multi-element families wait for a later ADR. Groups are
  deferred in one place, [ADR 0015 §7](0015-revit-element-set.md#7-deferred).

### 6. The `.ffa` file

- `.ffa` is **UTF-8 JSON**, the same schema as the `.ffa.json` interchange
  form named in §6.1. D-21's SQLite container is not used: families are
  small, the library is reviewed in git, and agents write families as text
  (D-43). Readers check that the file starts with `{`, so a binary
  container can arrive later as `format_version` 2.
- Top-level keys:

```json
{
  "format": "ferro-family",
  "format_version": 1,
  "app_version": "0.3.0",
  "family": {
    "uid": "0193…", "name": "Single Swing Door", "category": "doors",
    "kind": "model", "host": "wall", "version": 3,
    "parameters": [
      {"name": "Width", "key": "ferro.family.width", "scope": "type",
       "data_type": {"quantity": "length"}, "default": 900, "min": 600, "max": 1400},
      {"name": "Frame width", "key": "family.frame_width", "uid": "0193…",
       "scope": "type", "data_type": {"quantity": "length"}, "default": 50},
      {"name": "Leaf width", "key": "family.leaf_width", "uid": "0193…",
       "scope": "type", "data_type": {"quantity": "length"},
       "formula": "Width - 2 * [Frame width]"}
    ],
    "reference_planes": [
      {"name": "left",  "normal": "x", "from": "center_lr", "value": "-Width / 2", "equal": "w"},
      {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2",  "equal": "w"},
      {"name": "top",   "normal": "z", "from": "ref_level", "value": "Height"}
    ],
    "forms": [
      {"name": "leaf", "kind": "extrusion", "normal": "y",
       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
       "start": -20, "end": 20, "material": "Leaf material", "detail": ["medium", "fine"]}
    ],
    "host_cut": {"kind": "rectangle", "left": "left", "right": "right", "bottom": "ref_level", "top": "top"},
    "revit": {"family_name": "M_Single-Flush"},
    "standards": ["TCVN 9366"]
  },
  "types": [ {"name": "900 × 2200", "values": {"Width": 900, "Height": 2200}} ],
  "materials": [ { "uid": "…", "name": "Oak", "...": "Material body as in .fro.json" } ],
  "preview": "data:image/png;base64,…"
}
```

- Rules from §6.1 apply: lengths in mm, angles in radians, stable
  `snake_case` keys, unknown keys ignored, and a migration
  `migrate_ffa_v<n>_to_v<n+1>` per bump. A file with a newer
  `format_version` fails with `ferro.family.unsupported_version`, and a
  bad schema fails with `ferro.family.invalid_definition`.
- The preview is a PNG of at most 256 × 256 px and 64 KB.
- Materials are matched on load by `uid`, then by name. A project material
  that already exists is kept (Revit behaviour).
- Reading and writing live in `ferro-io` (co-owned by families and
  interop). `ferro-core` only sees the parsed definition.
- In a `.fro`, the `Family` body serialises the same `family` object. This
  takes a `.fro` format bump (owned by interop; the number is assigned at
  merge). Openings migrate in a second bump (§8). Interop assigns the
  format numbers of all M7 ADRs (0013, 0014, 0015, 0016) in merge order;
  no ADR fixes a number.

### 7. Commands and tools

Two new standard verbs go in the glossary: `load` (bring a definition into
the document) and `place` (create an instance of a type at a point). Every
command has an MCP tool and a Python SDK function with the same name:

| Command | Arguments (lengths mm or unit strings, angles in degrees at the edge) | Does |
|---|---|---|
| `load_family` | `family` (the definition and catalog), `types?` (names; default all), `values?` (`keep` \| `overwrite`), `as_name?` | Loads, or reloads a family with the same `uid` (§7.1) |
| `create_family_type` | `family`, `name`, `values?`, `from_type?` | Duplicates or creates a type (Revit Duplicate) |
| `set_family_type` | `type`, `name?`, `values` | Sets type parameter values (a type edit; UI in ADR 0018) |
| `place_family_instance` | `type`, `point`, `rotation?`, `host?` (`{element, face?}`), `level?`, `offset?`, `values?`, `flip_facing?`, `flip_hand?` | Places one instance; host and level follow §4 |
| `set_family_instance` | `id`, `host?`, `flip_facing?`, `flip_hand?`, `values?` | Changes an instance (moving stays `move_elements`; type stays `set_element_type`) |
| `create_family` | `forms` or `instance`, `name`, `category?` | Form type, or Make unique (§5) |
| `set_family_settings` | `family`, `name?`, `category?`, `host?`, `revit?`, `ifc?`, `classification?`, `standards?` | Edits definition settings |
| `create_family_parameter` / `set_family_parameter` / `delete_family_parameter` | `family`, `name`, fields of §2.2 | Edits parameters |
| `create_family_plane` / `set_family_plane` / `delete_family_plane` | `family`, `name`, `normal`, `from`, `value`, `equal?` | Edits reference planes and their labels |
| `create_family_form` / `set_family_form` / `delete_family_form` | `family`, `name`, fields of §2.5; or `from_form` (a Form id → `fixed`) | Edits forms |

1. **Loading and reloading.** A new `uid` adds the `Family` element and the
   chosen types, plus the materials it is missing. A known `uid` with the
   same `version` and the same content does nothing. Otherwise it replaces
   the definition: types are matched by name, `values: keep` (default)
   keeps their values, and `overwrite` takes the file's. Instances keep
   their uids. Values of parameters that are gone are dropped, with warning
   `ferro.family.parameter_dropped`. If any instance fails to regenerate,
   the load is rolled back. A different `uid` with a name already used
   fails with `ferro.family.name_conflict` (use `as_name`).
2. **Placing a type that is not loaded yet.** The type is created in the
   same transaction from the catalog, so a large catalog is never loaded in
   full.
3. **Delete.** `delete_elements` on a type deletes its instances, and on a
   family deletes its types and instances, in one transaction (as Revit's
   delete type). A duplicate type name fails with
   `ferro.family.duplicate_type_name`. A non-family id fails with
   `ferro.family.not_a_family`.
4. **The edge reads files.** `ferro-core` never does IO. The MCP tool
   `load_family` also accepts `path` (an `.ffa` file) or `library` (a
   library id, §12). `ferro-mcp`, `ferro-cli` and the app read the file
   and pass `family` to the command, as unit strings are converted at the
   edge. Agents may also write a definition directly (D-43: AI makes
   families from a description or a catalogue image).
5. **Read-only tools** (no transaction): `get_family {family}` returns the
   definition and catalog as `.ffa` JSON. `list_library_families {query?,
   category?, host?}` lists the library index (§12).
6. **Family documents.** `new_document` takes `kind: "family"` and
   `template`. `open_document` and `save_document` accept `.ffa` (§11).
   These are host tools, as today, not commands.
7. **Wrappers.** `create_opening` and `set_opening` keep their names and
   arguments (stable strings). They now place and edit instances of the
   built-in Basic Door and Basic Window families (§8).

### 8. Doors and windows become families (migration)

1. **Built-in families.** *Basic Door* and *Basic Window* reproduce today's
   `Opening` geometry (frame and panel) exactly. Their definitions are
   compiled into `ferro-core` as constants (`include_str!` of JSON, which
   is pure) and also ship as `.ffa` in the library with the same `uid`. A
   test keeps the two identical.
2. **The wrappers.** `create_opening {kind, position, width, height,
   sill}` loads the built-in family if needed, finds or creates the type
   named by its size (`900 × 2100`), and places a wall-hosted instance at
   `position` with `ferro.family.offset = sill`. The failure codes do not
   change.
3. **Old files.** A migration in `ferro-io`
   (`migrate_v<n>_to_v<n+1>`) turns each `Opening` element into a
   `FamilyInstance`. It keeps the uid, host, position and sill, makes one
   type per distinct width × height, and embeds the built-in families.
   Bodies match within `VERTEX_TOL` (corpus test). After the migration
   ships, `ElementBody::Opening` never holds a door or window again; ADR
   0015 §5 (wave C) reuses it for host openings (wall, floor, roof,
   ceiling and shaft openings), and `create_opening` routes by `kind`:
   `door` / `window` place a family instance, the other kinds create an
   `Opening` body.
4. **Glossary.** `Opening` keeps its meaning: "a door or window hosted by
   a wall", now any `FamilyInstance` of category `Doors` or `Windows`
   whose family has a host cut. Openings that are not doors or windows
   (shaft, by-face, wall opening) belong to ADR 0015 §5 and keep the
   `Opening` body.

### 9. IFC export

Each instance is exported under its category's class, with one
`IfcTypeObject` subtype per `FamilyType` (GlobalId from the type's uid)
and an `IfcRelDefinesByType`:

| Category | Instance | Type |
|---|---|---|
| `Doors` | `IfcDoor` (`OverallWidth` / `OverallHeight` from width / height) | `IfcDoorType` |
| `Windows` | `IfcWindow` (same) | `IfcWindowType` |
| `Furniture`, casework | `IfcFurniture` | `IfcFurnitureType` |
| `Columns`, structural columns, framing, foundations | exported by their Profile element (ADR 0015 §2, §3), with the family only as geometry | `IfcColumnType` / `IfcBeamType` / `IfcMemberType` / `IfcFootingType` |
| Plumbing fixtures | `IfcSanitaryTerminal` | `IfcSanitaryTerminalType` |
| Lighting fixtures | `IfcLightFixture` | `IfcLightFixtureType` |
| Planting | `IfcGeographicElement` | `IfcGeographicElementType` |
| `GenericModels`, site, parking, others | `IfcBuildingElementProxy` | `IfcBuildingElementProxyType` |

- Rows for categories that do not exist yet take effect when ADR 0015 adds
  them. The definition's `ifc` key may override the class and the
  `PredefinedType`.
- Type values go to `Pset_<Class>Common` where IFC defines the property
  (e.g. `FireRating`), and the rest to `Pset_FerroFamily`. The uid goes to
  `Pset_FerroCommon.FerroUid`, as today.
- A host cut becomes `IfcOpeningElement` + `IfcRelVoidsElement` +
  `IfcRelFillsElement`, as openings are today.
- Geometry is one `IfcTriangulatedFaceSet` per instance. An
  `IfcRepresentationMap` per type with `IfcMappedItem`s is a later size
  optimisation.
- Annotation families are not exported.

### 10. Revit link

- `FamilyType` maps to `FamilySymbol` and `FamilyInstance` to
  `FamilyInstance`, matched by `Uid`. Hosts map to `NewFamilyInstance` with
  a wall, face, level or work plane. `ferro.family.offset` maps to
  `INSTANCE_SILL_HEIGHT_PARAM` for windows and
  `INSTANCE_FREE_HOST_OFFSET_PARAM` / `INSTANCE_ELEVATION_PARAM`
  otherwise.
- **Export.** If the definition names `revit.family_name` and the Revit
  project has that family loaded, its type is duplicated per Ferro type
  with width and height set. This replaces "first loaded family" (ADR 0002
  §6). Otherwise the add-in builds one Revit family per Ferro family (the
  M5-6.2 path): its category and host template, one type per Ferro type
  with that type's geometry as `FreeFormElement`, and a rectangle host cut
  as a family opening. Later, extrusions and labels map one-to-one to a
  parametric Revit family.
- **Import.** A Revit `FamilyInstance` uses a Ferro family whose
  `revit.family_name` and type name match. Otherwise it becomes a `Family`
  with one `fixed` form per Revit type, marked `source: revit`. Such
  content stays on the user's machine and the library never ships it
  (D-66).

### 11. The family editor

- **Family document.** A family is edited in a `Document` of kind
  `family` (Revit family document). It holds exactly one `Family` element,
  its `FamilyType`s (the catalog) and a preview instance of the current
  type on a sample host (a wall for wall-based, a slab for face- and
  floor-based). The definition is the only source, so opening and saving
  lose nothing. Ordinary Forms in the document are scratch modelling,
  captured with `create_family_form {from_form}`.
- **Open.** In the project, double-click an instance → type editing (ADR
  0018) → *Edit Family*. Or use File → New → Family from a template (§12).
  The family document opens in its own view tabs.
- **Load into Project** saves and runs `load_family` on the source project
  in one transaction, regenerating all its instances. Agents use
  `get_family`, edit the JSON and call `load_family`, or work on an `.ffa`
  through `open_document` and the family commands.
- **Visual first.** It opens in 3D with the origin planes and the
  template's planes shown dashed and named.
  - Planes are drawn with the free grammar (ADR 0012).
  - Drawing a dimension between two planes and picking a parameter (or
    *New parameter…*) makes a label (`set_family_plane`). EQ appears on
    symmetric pairs.
  - A profile vertex snapped to a plane shows a padlock and binds to it.
    One that is not snapped keeps a value.
  - Push / pull of a form face moves its bound plane's label value
    (semantic push-pull, D-73) or, when unbound, its constant.
  - Dragging a labelled plane changes that parameter in the current type
    (flex by dragging).
  - Profiles use the curve tools of ADR 0014; lines and 3-point arcs are
    kept in this version.
- **Parameters panel.** Type and instance parameters, units shown per
  `ProjectUnits`, formulas with live errors, and the type catalog as an
  editable table (rows are types, columns are type parameters).
- **Flex test.** It cycles every type, then for each length parameter with
  `min` / `max` it tries the extremes and the default. Results show as a
  table of pass or `Failure` code per case, plus a slider per parameter for
  a live preview. A failed regeneration is always reported, never silent.
  *Flex all* is also the library gate (M7-7.12).

### 12. Packaged library: location and loading

- **Layout.** The repository folder `library/` (owned by families) holds
  packs (D-67): `library/standard/`, `library/vn/` and the
  construction-system packs later. Each pack has a `pack.json` (`id`,
  `name`, `version`, `licence`, `standards`) and category folders of
  `.ffa` files. `library/templates/` holds the family templates: generic
  (level, face, work plane, wall), door, window, furniture, casework,
  plumbing fixture, column and structural framing. A script writes
  `library/index.json` (pack, family uid, name, category, host, types and
  their key sizes, preview).
- **Install.** Packaging copies `library/` into the app resources
  (`Ferro.app/Contents/Resources/library`, or `resources/library` next to
  the executable on Windows and Linux). It is read-only.
- **User library.** `~/.ferro/families/` uses the same layout, with any
  `.ffa` files allowed. It is where users save families and where D-66
  conversions go. Its index is cached in `~/.ferro/families/.index.json`
  and rebuilt when files change.
- **Precedence.** A family already in the project is used for placement.
  Between libraries, a user family overrides a bundled family with the
  same `uid`. When the library has a higher `version` than the project,
  the panel shows *Update available*. A reload is always explicit
  (`load_family`) and never silent.
- **Licence.** Content shipped in Ferro's packs is **CC0-1.0**, so families
  can go into any project or deliverable without attribution. The app stays
  MPL-2.0 (D-22). Third-party packs state their own licence in
  `pack.json`. No shipped family may derive from Revit or manufacturer
  content (D-66),
  except content Ta.D owns, which ships only in the Ta.D pack
  `library/tad/` (ADR 0039).
- **Place and draw UX** is the plan in
  [`docs/families/README.md`](../families/README.md#place-and-draw-ux):
  - a Library dock panel (category → family → type thumbnails, search);
  - click or drag to arm, then place with the free grammar (host and level
    from the face under the cursor);
  - Space rotates 90°, and a typed angle works at any time;
  - Tab cycles single / along wall / array (`*n`, emitting
    `copy_elements`) / two points for size-driven families;
  - typing `1200` while armed picks or creates the nearest type by width;
  - one `place_family_instance` per click, and the tool stays armed until
    Esc.

## Alternatives considered

- **A general geometric constraint solver** (sketch constraints like
  SolveSpace or planegcs). Rejected for now: it is non-deterministic at the
  edges and can fail to converge, and it costs months. Labels on a plane
  tree express what door, window, furniture and section families need, and
  `constraints` is reserved.
- **Families as scripts** (Python or node graphs that emit geometry).
  Rejected by D-43: data is diffable, reviewable, safe to load and easy for
  agents to write. Scripts stay for advanced cases later.
- **A separate Form type mechanism beside families** (D-71 on its own).
  Rejected: two instancing systems would mean two caches, two exports and
  two editors. A Form type is a parameterless family.
- **`.ffa` as SQLite** like `.fro`. Rejected for now: families are small,
  and JSON can be reviewed in git and written by agents. A binary
  container can come as version 2.
- **Keep `Opening` and add families only for other categories.**
  Rejected: doors and windows are the families users need first (catalog
  P0), and two door models would split IFC, Revit and schedules.
- **Store the instance cut as a `cut` row.** Rejected: the host relation
  already implies the cut. A row would duplicate state that could disagree
  with it.
- **Groups for multi-element families.** Deferred (D-71 kept, recorded in
  ADR 0015).

## Consequences

- One instancing path serves doors, windows, furniture, columns,
  components and every later loadable category. IFC, Revit and schedules
  read the same built-in keys.
- Agents can write families as JSON and load them with one tool.
- `ferro-core` gains `model/family*.rs` and a formula evaluator (M6-9).
  `ferro-io` gains the `.ffa` reader and writer, two format bumps and the
  library index. `ferro-scene` can later draw instances of one type as GPU
  instances.
- Existing openings migrate. `create_opening` / `set_opening` stay as
  wrappers, and old files and the corpus keep loading.
- Families with only axis-aligned planes cannot express sloped or rotated
  reference planes, except through form `rotate`. That waits for the
  general solver.
- Revit export of non-mapped families is non-parametric (one geometry per
  type) until the parametric family builder.
- The library needs a CI gate: every shipped family loads, flexes all
  types and extremes without a `Failure`, has a preview, and maps to Revit
  and IFC (M7-7.12.11).
- Glossary: `FamilyInstance`, label, type catalog, family document, flex
  test, Form type, family library, verbs `load` and `place`. Spec chapters
  3 and 6 point here.


## Amendment: symbolic lines (accepted 2026-12-03 by the director; proposed by coordinator from HQ, M7-21 and M7-7.12.18)

- **Status:** Accepted (director 2026-12-03) with choices (i) the 90° open leaf at every
  detail level, (ii) `front` lines ship now (casement and sliding window marks), (iii) Revit
  export of symbolic lines is a later leaf.
- **Affects:** §2 (a new definition item), §3 (regeneration output), §6 (`.ffa` and `.fro`
  keys), §9 and §10 (not exported), 05-naming (new term *Symbolic line*), ADR 0021 (what a
  plan view draws), TREE M7-7.12 (door swing, window sash).

**Context.** A plan drawing shows a door's swing (the open leaf and its arc) and a window's
opening direction. These are lines, not solids. All five form kinds of §2.5 are 3D, and
`kind: annotation` is a whole 2D family (ADR 0016), not lines inside a model family. A thin
3D arc solid would be wrong: it would show in 3D views, be counted in quantities, and be
exported to IFC. Without symbolic lines, `flip_hand` and `flip_facing` change nothing a plan
shows for symmetric leaves (M7-21). Revit's equivalent is the family's *symbolic lines*.

**Decision.**

1. **Term.** A *symbolic line* is a 2D line of a model family's definition, drawn only in
   views parallel to its plane and never part of the instance's body. Revit name: *Symbolic
   Line*. Not a model curve (an element of its own), and not an edge.
2. **Data** (a new §2 item, after Forms). `symbolic_lines` is a list. Each entry has:
   - `name` (unique among the family's forms and symbolic lines);
   - `plane`, one of two frames in this version (left and right are reserved):
     - `plan`: u = local X, v = local Y, at z = `ref_level`, seen from +Z;
     - `front`: u = local X, v = local Z, on `center_fb`, seen from +Y (the facing side).
     A view from the other side sees the same lines mirrored, as any projection does.
   - `points`: each entry is either `[u, v]` or `{"at": [u, v], "through": [u, v]}`.
     - Coordinates are bound like §2.5: a plane name or a formula.
     - `through` belongs to the edge arriving at that point and makes it a 3-point arc.
     - For a `closed` entry, the closing edge's `through` is written on the first point.
   - `closed` (default false), `dashed` (default false);
   - `visible` (an optional bool parameter name) and `detail` (a subset of coarse, medium,
     fine; D-69), as forms have.
   The canonical write skips defaults and an empty `symbolic_lines`. Keys are written in
   this order: `name`, `plane`, `points`, `closed`, `dashed`, `visible`, `detail`.

   **Example: a single swing door** (Basic Door, frame planes `leaf_left` and `leaf_right`).
   - It is two `plan` entries, hinged at `leaf_left`; the latch and handle are at
     `leaf_right`.
   - The open leaf goes from `[leaf_left, 0]` to `[leaf_left, L]`, where
     L = `leaf_right - leaf_left`.
   - The arc goes from the leaf's end to `[leaf_right, 0]`, through the point at 45°. That
     point is the hinge plus L · (cos 45°, sin 45°), written as a formula.
   - The leaf opens to +Y, the facing side, so `flip_facing` opens it to the other side.
   - Every point is bound to planes and formulas, so the lines flex with the type.
3. **Regeneration** (§3). After forms, symbolic lines are evaluated in local coordinates into
   polylines, with arcs kept as arcs. They have no face ids and take no part in voids.
   - An unknown plane name fails with `ferro.family.unknown_reference`.
   - Fewer than two distinct points fails with `ferro.family.empty_form`, and so does a
     `closed` entry with fewer than three.
   - A degenerate arc becomes a straight line, not a failure, because flex extremes can
     collapse an arc. It is degenerate when `through` is collinear with the edge's ends, or
     on an end, within `VERTEX_TOL`.
   - No new failure codes.
   `FamilyBody` gains the evaluated lines next to the body. Output stays deterministic.
4. **Placement.** The instance's placement transform applies to the lines exactly as to the
   body, including the `flip_hand` and `flip_facing` mirrors (§4). So a hand flip moves the
   swing to the other jamb, and a facing flip opens it to the other side.
5. **Drawing** (viewport-render; ADR 0021).
   - A `plan_view` draws an instance's `plan` lines only when its local Z is parallel to the
     view direction within `ANGLE_TOL`, so a face-hosted family on a wall draws none.
     - It draws them for every instance its view range shows, projected to the view's cut
       plane like the body's projection, not at the family's `ref_level`. A door's
       `ref_level` is its threshold, and lines drawn there would sit under a floor finish.
     - They are drawn on top of the instance's own projection, not depth tested against it.
   - A `section_view` draws an instance's `front` lines when its direction is parallel to
     the instance's local Y within `ANGLE_TOL`, in either sense.
   - 3D views never draw symbolic lines.
   - Lines follow the element's visibility: category, workset, phase, hidden elements, and
     the view's detail level.
   - Picking a symbolic line picks its instance.
6. **Not geometry.** Symbolic lines are not in the body, in quantities, in clash or snap
   targets, or in the IFC geometry. They are not sent to Revit in this version (§9 and §10
   unchanged). The Revit add-in writing them as symbolic lines is a later leaf.
7. **Format.**
   - `.ffa`: `format_version` 1 → 2 with `migrate_ffa_v1_to_v2`, which adds no lines.
     Writers always write 2. An app that only reads version 1 refuses a version 2 file
     with `ferro.family.unsupported_version`, so it never silently drops the lines on save.
   - Because writers always write 2, every bundled `.ffa` and the compiled-in copies change
     in the interop leaf's PR. That PR includes one families-owned regeneration commit,
     which families reviews, so the repo library still equals the compiled-in one.
   - `.fro`: the `Family` body carries the same key. It takes the shared unreleased
     12 → 13 step of ADR 0030 amendment 4 §3 (whichever lands first creates 13; one
     migration function per step), or the next free step if 13 has shipped. Interop assigns
     the number.
8. **Commands and tools.** There are no new verbs.
   - `load_family` and `get_family` carry the new key.
   - The library generators write it.
   - A *Symbolic Line* tool in the family editor (§11) is a later leaf.
9. **Content.** Each family that gains lines bumps its `version`, so loaded projects see
   *Update available* (§12) and never reload silently.
   - Basic Door: the swing at every detail level, an open leaf at 90° and its arc (choice i).
   - Double Swing Door: two leaves and two arcs, hinged at both jambs.
   - Sliding Door: in plan, an arrow along the track on the moving leaf's side; no arc.
   - Casement Window: in `front`, a dashed triangle per sash, with its apex on the hinge
     side.
   - Sliding Window: in `front`, an arrow per moving pane.
   - Basic Window and Fixed Window: none. The plan cut already shows their glass.
   These are families' leaves after acceptance. M7-7.12.18 (handles) stays separate.

**Choices for the director** (decided 2026-12-03: (i) every level, (ii) now, (iii) later).
- (i) Is the 90° open leaf drawn at every detail level (proposed, as Revit does, and
  families' advice: coarse plans need it most), or at medium and fine only?
- (ii) Should `front` lines ship now with the casement and sliding window marks, or wait,
  leaving only `plan`?
- (iii) Should Revit export of symbolic lines join this amendment, or stay a later leaf?

**Leaves after acceptance** (split order of the teams README):
- interop: `.ffa` v2 and `.fro` keys plus migration;
- families (with bim-model review of `model/family*.rs`): definition, regeneration and
  placement, with basic, degenerate (a collapsed arc) and tolerance-edge tests;
- viewport-render: plan and section drawing, and picking;
- families: content;
- ai-agents: the `get_family` schema;
- qa-release: a corpus plan check.
Each leaf gets a verifier who is not its author.

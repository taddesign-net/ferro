# 0019. MEP: connectors, systems, pipes, ducts, cable trays, conduits

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave build)
- **Date:** 2026-11-24
- **Affects:** D-14, D-40, D-69, D-84 (D-88 here); ADR 0020 (worksets, ownership of follow edits); ADR 0004 §5 (relationships), 0012, 0013 §2 / §4 / §9 / §10, 0014 §6, 0015 §2 / §7, 0018; chapters 3 (§3.8), 4 (§4.5), 5 (glossary, verbs), 6; [catalog](../catalog/revit-elements.md#mep); M7-14

## Context

The owner wants every Revit tool cloned, MEP included: pipes, ducts, cable
trays, conduits, their fittings and accessories, equipment and fixtures,
drawn point to point in free 3D with automatic elbows and tees (ADR 0012),
and editable by hand (`GeometrySource::Direct`, ADR 0004 §1.2).

ADR 0015 §7 deferred MEP curves to this ADR. It reserved the strings
`duct_curves`, `pipe_curves`, `cable_trays` and `conduits`, and it gave
the loadable equipment categories (`plumbing_fixtures`,
`mechanical_equipment`, `lighting_fixtures`, `electrical_fixtures`,
`electrical_equipment`) names but no connectors. ADR 0013 has no connectors
in a family definition. Nothing in the model knows that two elements are
joined by a flow, which system they belong to, or which fitting goes where.

Revit's model, which this ADR clones:
- `MEPCurve` (`Pipe`, `Duct`, `CableTray`, `Conduit`, `FlexPipe`,
  `FlexDuct`) is a system element on a straight line (flex: a spline), with
  a `MEPCurveType` whose **routing preferences** pick fittings by size range.
- Fittings, accessories, terminals, fixtures and equipment are
  `FamilyInstance`s whose families carry **connectors** (domain, shape,
  size, flow direction, system classification). Fittings have a `PartType`
  (elbow, tee, cross, transition, union, cap, tap…).
- Connectors are connected one to one. A connected network with a
  `MEPSystemType` (classification: supply air, sanitary…) forms an
  `MEPSystem` (`PipingSystem`, `MechanicalSystem`, `ElectricalSystem`).
- Drawing a pipe or duct places fittings automatically; changing a size
  re-sizes fittings and adds transitions.

IFC4 has the same model: `IfcPipeSegment` / `IfcDuctSegment` /
`IfcCableCarrierSegment`, `IfcPipeFitting` / `IfcDuctFitting` /
`IfcCableCarrierFitting`, `IfcDistributionPort`s nested in each element and
joined by `IfcRelConnectsPorts`, and `IfcDistributionSystem` /
`IfcDistributionCircuit` groups.

## Decision

### 1. Scope

In: connectors on families and MEP curves; connections; MEP curves (pipe,
duct, cable tray, conduit, flex pipe, flex duct) and their types with
routing preferences; automatic fittings; systems and system types for
piping, duct and electrical; sizes as parameters; insulation and lining as
parameters; drawing methods; IFC and Revit mapping.

Out, each needing its own ADR before code:
- **Calculation**: flow, velocity, pressure drop, sizing, balancing, heat
  loads. Their parameter keys are reserved (§8) and stay absent until then.
- **Electrical circuits**: wires, panels, circuit numbers, panel schedules,
  load classification. Electrical systems here are groups only (§6).
- **Generate Layout / auto-route**, placeholders (single-line drafts),
  fabrication parts (ITM), hangers, sloped-pipe annotations, rise / drop
  symbols beyond the coarse line.

### 2. Categories

Stable strings follow `#[serde(rename_all = "snake_case")]`. The four
reserved by ADR 0015 §2 are used as reserved, so the variants follow the
strings (`PipeCurves`, not `Pipes`), which also matches Revit's
`OST_PipeCurves`. Variants are added to `Category::ALL` in the PR of their
first element (ADR 0015 §2 rule). ✓ / ✗ in the Form column is
`classifiable_form`.

| Variant | Stable string | Revit | IFC4 default class | Form | Kind |
|---|---|---|---|---|---|
| `PipeCurves` | `pipe_curves` | `OST_PipeCurves` | `IfcPipeSegment` · `RIGIDSEGMENT` | ✓ | MEP curve |
| `FlexPipeCurves` | `flex_pipe_curves` | `OST_FlexPipeCurves` | `IfcPipeSegment` · `FLEXIBLESEGMENT` | ✓ | MEP curve |
| `PipeFittings` | `pipe_fittings` | `OST_PipeFitting` | `IfcPipeFitting` | ✓ | Loadable (fitting) |
| `PipeAccessories` | `pipe_accessories` | `OST_PipeAccessory` | `IfcValve` | ✓ | Loadable |
| `DuctCurves` | `duct_curves` | `OST_DuctCurves` | `IfcDuctSegment` · `RIGIDSEGMENT` | ✓ | MEP curve |
| `FlexDuctCurves` | `flex_duct_curves` | `OST_FlexDuctCurves` | `IfcDuctSegment` · `FLEXIBLESEGMENT` | ✓ | MEP curve |
| `DuctFittings` | `duct_fittings` | `OST_DuctFitting` | `IfcDuctFitting` | ✓ | Loadable (fitting) |
| `DuctAccessories` | `duct_accessories` | `OST_DuctAccessory` | `IfcDamper` | ✓ | Loadable |
| `AirTerminals` | `air_terminals` | `OST_DuctTerminal` | `IfcAirTerminal` | ✓ | Loadable |
| `CableTrays` | `cable_trays` | `OST_CableTray` | `IfcCableCarrierSegment` · `CABLETRAYSEGMENT` | ✓ | MEP curve |
| `CableTrayFittings` | `cable_tray_fittings` | `OST_CableTrayFitting` | `IfcCableCarrierFitting` | ✓ | Loadable (fitting) |
| `Conduits` | `conduits` | `OST_Conduit` | `IfcCableCarrierSegment` · `CONDUITSEGMENT` | ✓ | MEP curve |
| `ConduitFittings` | `conduit_fittings` | `OST_ConduitFitting` | `IfcCableCarrierFitting` | ✓ | Loadable (fitting) |
| `Sprinklers` | `sprinklers` | `OST_Sprinklers` | `IfcFireSuppressionTerminal` · `SPRINKLER` | ✓ | Loadable |
| `PipingSystems` | `piping_systems` | `OST_PipingSystem` | `IfcDistributionSystem` | ✗ | MEP system |
| `DuctSystems` | `duct_systems` | `OST_DuctSystem` | `IfcDistributionSystem` | ✗ | MEP system |
| `ElectricalSystems` | `electrical_systems` | `OST_ElectricalCircuit` | `IfcDistributionCircuit` | ✗ | MEP system |

**Reused from ADR 0015 §2 (wave C rows)**: `MechanicalEquipment`,
`PlumbingFixtures`, `PlumbingEquipment`, `ElectricalEquipment`,
`ElectricalFixtures`, `LightingFixtures`, `Spaces`. This ADR only gives
their families connectors (§4). Their IFC classes stay as ADR 0015 set them.

All new loadable categories are loadable in the sense of ADR 0013 §1
(`place_family_instance` works). MEP curve and MEP system categories are
not loadable: `load_family` with one fails
`ferro.family.category_not_loadable`.

Insulation and lining are **not** categories here (§8): Revit's
`OST_PipeInsulations`, `OST_DuctInsulations` and `OST_DuctLinings` are
produced by the Revit link from parameters.

### 3. Connectors

A **connector** is a point on an element where a flow, a cable or a duct
enters or leaves. It is data, never an element.

```rust
/// A connection point of an MEP element (Revit `Connector`, IFC `IfcDistributionPort`).
pub struct Connector {
    /// Stable within its owner: definition order in a family, 0 = start / 1 = end on an MEP curve.
    pub index: u32,
    /// Family connectors only: unique name, used to match connectors on reload.
    pub name: Option<String>,
    pub domain: ConnectorDomain,         // piping | duct | electrical | cable_tray | conduit
    pub shape: ConnectorShape,           // round {diameter} | rectangular {width, height} | oval {width, height} | none
    pub origin: Point3,                  // model coordinates after regeneration (mm)
    pub direction: UnitVec3,             // points out of the element, into what it connects to
    pub up: Option<UnitVec3>,            // rectangular / oval only: the height axis
    pub flow: FlowDirection,             // in | out | bidirectional (electrical and carriers: bidirectional)
    pub classification: Option<SystemClassification>, // fixed by the family (a WC's sanitary outlet); None = takes the system's
}
```

- **Derived, never saved.** An element's connectors are computed at
  regeneration (MEP curves: from their ends and size; family instances:
  from the definition, §4, after the instance transform). `connectors()` is
  a getter on the regenerated element. Only the *index* is ever stored (in
  connection rows, §5).
- **Compatibility.** Two connectors may connect when the domains are equal,
  the shapes are equal (`none` connects only to `none`), the sizes are
  equal within `VERTEX_TOL` (rectangular: after swapping width and height
  when the `up` axes are perpendicular), the origins coincide within
  `VERTEX_TOL` and the directions are opposite within `ANGLE_TOL`. Flow
  `in` to `in` or `out` to `out` is allowed with the warning
  `ferro.mep.flow_conflict` (Revit allows it too). Anything else fails
  `ferro.mep.cannot_connect` with the failing rule in the message.
- **`cable_tray` and `conduit`** carry no flow and no system (as in Revit).
  `electrical` connectors are on fixtures and equipment only; there is no
  wire curve (§1).

### 4. Connectors on families (ADR 0013 amendment)

ADR 0013 §2 gains item 9, **MEP**, valid for the categories of §2 marked
Loadable plus the reused equipment categories:

```json
"mep": {
  "part_type": "elbow",
  "connectors": [
    { "name": "c1", "domain": "piping", "shape": "round",
      "origin": ["center_lr", "-[Length]/2", "ref_level"], "direction": "-x",
      "size": { "diameter": "Nominal diameter" },
      "flow": "bidirectional", "classification": null }
  ]
}
```

- `origin` is a family vertex bound as a profile vertex (ADR 0013 §2.5):
  each coordinate a plane name or a value. `direction` is an axis
  (`±x`, `±y`, `±z`) in family coordinates, or for fittings with an angle
  parameter `{ "in_plane": "xy", "angle": "<formula>" }` measured from
  `+x`. `size` names the family parameters that hold the connector's size
  (Revit *linked parameters*). Those parameters are instance parameters;
  auto-fitting and size changes write them.
- `part_type` (`FittingPartType`, Revit `PartType`) is required for the
  four fitting categories and absent otherwise: `elbow`, `tee`, `wye`,
  `cross`, `transition`, `union`, `cap`, `tap`, `offset`, `multiport`. A
  fitting family's connector count must match its part type (elbow,
  transition, union, offset 2; tee, wye, tap 3 (a tap's third connector
  is its body contact, `domain` of the curve it taps); cross 4; cap 1;
  multiport ≥ 2), otherwise `ferro.family.mep_invalid`.
- A fitting family also declares its **angle parameter** (`angle`: a
  parameter name, default absent = fixed 90°) and its **length rule** is
  just its connector origins: the curve stops at the connector (§7.4).
- Connectors regenerate with the family (ADR 0013 §3 step 3) and use the
  family's failure codes; a connector that leaves the family's bounding
  box is allowed.
- **Built-in fittings.** `ferro-core` ships one generic fitting family per
  domain and part type (`Ferro Pipe Elbow`, `Ferro Pipe Tee`, `Ferro Pipe
  Cross`, `Ferro Pipe Transition`, `Ferro Pipe Union`, `Ferro Pipe Cap`,
  `Ferro Pipe Tap`, the duct set for round and rectangular, and the cable
  tray and conduit sets), compiled in as JSON constants like Basic Door
  (ADR 0013 §8.1) and also shipped in the library with the same `uid`. The
  default type of every MEP curve type uses them, so a pipe drawn in a new
  project gets real fittings with nothing loaded.

### 5. Connections are `connect` rows with connector indices (ADR 0004 §5 amendment)

A connection is a `Relationship` of kind `connect` (`[a, b]`, no geometric
effect, `IfcRelConnectsElements`). Rows between two MEP elements gain an
optional field:

```rust
/// Connector indices `[on elements[0], on elements[1]]` (ADR 0019); `None` for non-MEP rows.
#[serde(default, skip_serializing_if = "Option::is_none")]
pub connectors: Option<[u32; 2]>,
```

- A row with `connectors` is an **MEP connection**. It is validated on
  every write and on load: both elements have connectors with those
  indices, the pair is compatible (§3) after regeneration, and a connector
  is in at most one row (`ferro.mep.connector_in_use`). The one-row-per-pair
  rule of Foundation §3.8 becomes one row per *(pair, connectors)*.
- A row whose connectors stop coinciding after a later edit (a frozen
  element moved by hand, a family reloaded smaller) is kept and reported as
  the warning `ferro.mep.connection_broken`; it is not silently deleted
  (Revit disconnects silently; Ferro reports, as for cuts).
- Rows are the only stored connectivity. **Networks** (connected
  components) and system membership are derived (§6).
- Deleting a connection is `delete_relationship`; it changes no geometry
  (fittings stay, as Revit *Disconnect*).

### 6. Systems

**`MepSystemType`** (body kind `mep_system_type`, category
`PipingSystems` / `DuctSystems` / `ElectricalSystems`; Revit
`PipingSystemType` / `MechanicalSystemType` / `ElectricalSystemType`)
holds `name`, `classification`, `abbreviation`, an optional line
`material` / colour for graphics, and an optional `ifc_predefined`
override. **`MepSystem`** (body kind `mep_system`, same category as its
type) holds `system_type`, `name` (unique per category, default
`<abbreviation> <n>`), optional `base_equipment` and `seeds`: the terminals
/ fixtures / equipment the user put in the system (Revit *Create System*).

`SystemClassification` (stable strings, Revit `MEPSystemClassification`)
and its IFC `IfcDistributionSystemEnum`:

| Domain | Classification | IFC |
|---|---|---|
| piping | `supply_hydronic`, `return_hydronic` | `HEATING` (type may override, e.g. `CHILLEDWATER`) |
| piping | `domestic_hot_water` / `domestic_cold_water` | `DOMESTICHOTWATER` / `DOMESTICCOLDWATER` |
| piping | `sanitary` / `vent` / `storm` | `WASTEWATER` / `VENT` / `STORMWATER` |
| piping | `fire_protection_wet`, `fire_protection_dry`, `fire_protection_pre_action`, `fire_protection_other` | `FIREPROTECTION` |
| piping | `other_pipe` | `USERDEFINED` |
| duct | `supply_air` / `return_air` | `VENTILATION` (type may override `AIRCONDITIONING`) |
| duct | `exhaust_air` / `other_air` | `EXHAUST` / `USERDEFINED` |
| electrical | `power`, `lighting`, `data`, `communication`, `telephone`, `security`, `fire_alarm`, `nurse_call`, `controls` | `ELECTRICAL`, `LIGHTING`, `DATA`, `COMMUNICATION`, `TELEPHONE`, `SECURITY`, `FIREPROTECTION`, `SIGNAL`, `CONTROL` (`IfcDistributionCircuit`) |

**Membership (derived, deterministic).** At regeneration, for each
`MepSystem` in uid order: start from its seeds and walk MEP connection
rows within one domain, through curves, fittings and accessories,
stopping at equipment that is not a seed (equipment bounds a system, as
in Revit). The visited elements are its members. An element reached by
two systems belongs to the first in uid order and both report
`ferro.mep.systems_overlap` (warning). A curve or fitting reached by no
system has no system (Revit "Undefined"). A member connector whose fixed
`classification` differs from the system's reports
`ferro.mep.classification_mismatch` (warning). A system with no seeds left
is kept and reports `ferro.mep.system_empty` (warning).

**MEP curves also carry `system_type`** (Revit pipe *System Type*): what
the user picked while drawing. It sets the drawing colour and the
classification of new connections; when a curve is in a system whose type
differs, the system wins for display and the curve reports
`ferro.mep.classification_mismatch`. `set_mep_system` keeps them in step.

Electrical systems group connectors of fixtures and equipment only (no
curves). Wires, circuits, panels and loads wait for the electrical ADR
(§1).

### 7. MEP curves and their types

#### 7.1 Body

One body serves the six curve categories, as Revit's `MEPCurve`:

| Body (`kind` tag) | Holds |
|---|---|
| `MepCurve` (`mep_curve`) | `curve`: a `Line` (rigid) or, for `flex_*`, a `CurveChain` of one interpolated `NurbsCurve` (ADR 0014) with end tangents; `size` (`MepSize`: `diameter` \| `{width, height}` \| `oval {width, height}`); `system_type` (pipes, ducts, flex); `horizontal_justification` (`left` \| `center` \| `right`) and `vertical_justification` (`top` \| `middle` \| `bottom`) of the drawn line against the body; `roll` (rectangular / oval / tray: rotation of the section about the axis, radians) |
| `MepCurveType` (`mep_curve_type`) | `name`, `shape` (ducts: `round` \| `rectangular` \| `oval`; pipes, conduits, flex pipe: `round`; trays: `ladder` \| `channel` \| `solid_bottom` \| `trough`), `segments` (§7.2), `routing` (§7.3), `material`, default sizes, conduit `standard` (name only), default `insulation` / `lining` (§8) |

- The category says which curve it is. A body whose shape or `curve` does
  not fit its category fails `ferro.mep.invalid_curve` (a rigid curve that
  is not a `Line`, a round size on a rectangular type).
- `curve` holds the **drawn** line between the two **nodes**; the body is
  generated between the **effective ends** (§7.4). The level is
  `Element::level_id`; the curve is in model coordinates (ADR 0001
  convention for location curves), and `middle_elevation` (offset of the
  start node from the level) is a derived parameter.
- **Geometry.** Rigid round: a cylinder (pipes: outer diameter of the
  segment size, §7.2), faceted at the facet preset with a smooth group.
  Rectangular / oval: the section swept along the line. Flex: the section
  swept along the rail (ADR 0014 §6.2, faceted core sweep until kernel
  phase 2). Cable tray: the U section of its shape (`width`, `height`,
  side and bottom thickness from the type). Conduit: a tube with outer
  diameter. The coarse detail level (D-69) draws the centre line only, as
  Revit single-line; medium and fine draw the body.
- **Direct.** `set_geometry_source` to `Direct` freezes a curve into a
  `Form` of the same category (ADR 0004 §1.2); its connectors are then
  fixed points stored with the Form (`mep.connectors` on the Form, the only
  place connectors are saved) so a hand-edited pipe stays in its system.
  The owner's "edit by hand" request is this rule plus `set_<noun>`.

#### 7.2 Segments and sizes

A type's `segments` (Revit `PipeSegment` + `PipeScheduleType`, duct /
tray / conduit size lists) is an ordered list of
`{material, schedule, sizes: [{nominal, inner, outer}], min, max}` (mm).
Pipes and conduits store the **nominal** diameter; inner and outer come
from the segment row and are read-only parameters. Ducts and trays store
width / height (or diameter) as drawn; a non-empty size list snaps them.

- A size not in the list rounds **up** to the next listed size with the
  warning `ferro.mep.size_rounded` (Revit snaps to the segment's sizes).
  Above the largest, or ≤ 0, fails `ferro.mep.size_out_of_range`.
- The segment used is the first whose `[min, max]` contains the nominal
  size (Revit routing rule *Segment*).

#### 7.3 Routing preferences

`routing` is a map from rule group to an ordered list of
`{family_type, min, max}` (nominal size range, mm; empty = all sizes):
`elbow`, `junction` (with `junction_kind: tee | tap`), `cross`,
`transition`, `union`, `cap`. As Revit, **the first rule whose range
contains the size wins**. A group with no matching rule leaves that node
without a fitting (§7.5). Each `family_type` must be a `FamilyType` of the
type's fitting category with the matching `part_type`, otherwise
`ferro.mep.routing_invalid`.

Type edits go through `set_<noun>_type` (ADR 0018 rules: identity kept,
instances re-read their type). As in Revit, changing routing preferences
does **not** replace fittings that already exist; `regenerate_mep_fittings`
(§9) re-applies them to chosen elements on request.

#### 7.4 Nodes and effective ends

- A **node** is a point where MEP elements meet: a curve end, a fitting,
  or a family connector.
- A curve end connected (§5) to a fitting, accessory or equipment
  connector has its **effective end** at that connector's origin. That
  origin must lie on the curve's line within `VERTEX_TOL` (on a flex
  curve: at the end, any direction, the tangent is rotated to match),
  otherwise `ferro.mep.connection_broken` and the body uses the drawn end.
- A curve whose effective ends are closer than `SHORT_CURVE_TOL`, or
  reversed, fails `ferro.mep.curve_too_short` (Revit "too short for
  fittings").
- Regeneration order: family instances (fittings, equipment) first, then
  MEP curves, then systems (§6). Curves never move fittings in
  regeneration; only commands do (§7.6). So there is no cycle.

#### 7.5 Automatic fittings (deterministic)

A command that creates or changes MEP curves (§9) runs
`model::mep::resolve_node` on every node it touched, in order of the
node's first curve uid then connector index. For the curves meeting at a
node (same domain; curves of other domains are never joined):

| Curves at the node | Condition | Fitting (part type) |
|---|---|---|
| 1 | open end | none (`create_mep_caps` adds a `cap`) |
| 2 | collinear (directions opposite within `ANGLE_TOL`), same size | `union` if the type has a union rule, else a direct connection row (no fitting) |
| 2 | collinear, different size | `transition` (larger side first) |
| 2 | not collinear | `elbow` at the angle between them, sized by the curve drawn first; if sizes differ, the elbow takes the first size and a `transition` is added on the second curve |
| 3 | one collinear pair (the **main**) + a branch | `junction`: `tee` (or `tap` when the type's junction kind is `tap`), sized main / branch; if the main sizes differ, a transition on the second main curve |
| 3 | no collinear pair | the pair with the smallest deflection is the main, ties broken by lower curve uid; a branch angle the tee family cannot make (no angle parameter, or out of its `min` / `max`) gives no fitting |
| 4 | two collinear pairs | `cross` (main = the pair with the larger size, ties by uid) |
| 4 not as above, ≥ 5 | — | no fitting; `ferro.mep.too_many_connections` |
| a curve end on the **body** of another curve | from `connect_mep` or a pick on a curve | the target curve is split at the foot point (`split`), then the 3-curve rule; `tap` types do not split |

- **Fitting choice:** the curve type of the main (or first) curve; the
  group of the part type; first matching rule (§7.3).
- **Placement:** the fitting is a `FamilyInstance` placed with its origin
  at the node; its rotation maps connector `c1` onto the first curve and
  `c2` (and `c3`, `c4`) onto the others in the order above; its size and
  angle parameters are written from the curves. If the resolved family
  connectors do not coincide with the curve lines within `VERTEX_TOL`
  (a family that cannot make that angle), the fitting is dropped.
- **No fitting found** (no rule, angle impossible, too many curves):
  the curves are joined by direct connection rows where compatible, the
  node is flagged, and the command reports the warning
  `ferro.mep.no_fitting` naming the node. The command never fails for a
  missing fitting (Revit places the pipe and warns).
- **Same inputs, same fittings, same uids**: fitting uids are
  `Uid::from_name` of the command's new-element seed and the node order,
  like other created elements, so preview equals execute.

#### 7.6 Connected elements follow (commands only)

When a command moves or resizes MEP elements (`move_elements`,
`rotate_elements`, `set_<noun>`, `set_family_instance` on a fitting), it
runs `model::mep::follow` in the same `Transaction`, as Revit drags
connected parts:

1. A fitting connected to a moved curve end that is not itself moved is
   moved with that end.
2. Each other curve connected to that fitting has its connected end moved
   by the same displacement (it stretches); its far end stays.
3. Each touched node is re-resolved by §7.5: a fitting keeps its uid and
   family type when its part type is unchanged (angle and sizes updated);
   otherwise it is replaced.
4. Depth stops there. Pinned elements (ADR 0008) refuse as usual.
5. Worksharing (ADR 0020): fittings a command creates take the command's
   `workset` (the active workset, ADR 0020 §2.5), like the curves; every
   element follow or §7.5 changes is a stored change and needs ownership
   at commit (ADR 0020 §3.5), so a run touching a fitting owned by another
   user fails with `ferro.worksharing.owned_by_other` and nothing moves.

Resizing a curve resizes the fittings at its ends and adds or removes
transitions by the same rules. Neighbouring curves keep their size.

### 8. Parameters

Shared keys (`ferro.mep.<name>`, as `ferro.family.*`, so schedules, IFC and
Revit read one key for every MEP element). Values are
`ParamValue::Quantity` with `Uid::from_name` definitions; lengths mm,
angles radians.

| Key | On | Stored / derived |
|---|---|---|
| `ferro.mep.diameter` | round curves (nominal), round fittings / connectors | stored |
| `ferro.mep.inner_diameter`, `ferro.mep.outer_diameter` | pipes, conduits | derived from the segment |
| `ferro.mep.width`, `ferro.mep.height` | rectangular / oval curves, trays | stored |
| `ferro.mep.system_type` | pipes, ducts, flex | stored (`ElementRef`) |
| `ferro.mep.system`, `ferro.mep.system_classification` | every member | derived (§6) |
| `ferro.mep.length` | curves (between effective ends) | derived |
| `ferro.mep.slope` | rigid pipes and ducts: angle of the line to the horizontal | derived (angle stored, never a ratio; the edge shows `1%`, `1:100`) |
| `ferro.mep.middle_elevation`, `ferro.mep.start_offset`, `ferro.mep.end_offset` | curves: offsets of the line from the level | derived |
| `ferro.mep.angle` | fittings with an angle | stored on the instance |
| `ferro.mep.insulation_thickness`, `ferro.mep.insulation_material` | pipes, ducts, fittings, accessories | stored; type default |
| `ferro.mep.lining_thickness`, `ferro.mep.lining_material` | ducts, duct fittings | stored; type default |
| `ferro.mep.flow`, `ferro.mep.velocity`, `ferro.mep.pressure_drop` | curves, connectors | **reserved**; added with the calculation ADR (needs a volumetric flow `QuantitySpec`) |

Insulation and lining are drawn by the scene as a translucent shell
outside / inside the body (not part of `geometry`, so cuts and quantities
are unchanged) and appear in the Revit link and IFC (§10, §11).

### 9. Commands

Each has an MCP tool and a Python SDK function with the same name. Points
are `Point3` in model coordinates; lengths mm and angles degrees (or unit
strings) at the edge. Commands receive explicit `level`, sizes and ids;
inference is the tool's (ADR 0015 §4).

| Command | Arguments | Does |
|---|---|---|
| `create_pipe` / `create_duct` / `create_cable_tray` / `create_conduit` | `type`, `level`, `points` (≥ 2; one curve per segment), `size` (`diameter` or `width`,`height`), `system_type?` (pipe, duct), `slope?` + `slope_direction?` (`up` \| `down`; recomputes the z of points after the first along the run), `justification?`, `start?` / `end?` (`{element, connector}` to connect the first / last node), `roll?` | Creates the run, resolves every node (§7.5), returns `{curves, fittings, warnings}` |
| `set_pipe` / `set_duct` / `set_cable_tray` / `set_conduit` | `id`, `start?`, `end?` (node points), `size?`, `type?`, `system_type?`, `justification?`, `roll?`, `insulation?`, `lining?` | Edits one curve, then follow (§7.6) |
| `create_flex_pipe` / `create_flex_duct` | `type`, `level`, `points` (≥ 2, interpolated, ADR 0014 InterpCrv), `start_tangent?`, `end_tangent?`, `size`, `system_type?`, `start?`, `end?` | Creates one flex curve |
| `set_flex_pipe` / `set_flex_duct` | `id`, `points?`, tangents, `size?`, `type?`, `system_type?` | Edits it |
| `create_pipe_type` … `create_flex_duct_type` (six) | `name`, `from_type?`, `shape?`, `segments?`, `routing?`, `material?`, defaults | Creates or duplicates a type |
| `set_pipe_type` … `set_flex_duct_type` (six) | `<noun>_type`, fields as above | Edits in place (ADR 0018) |
| `connect_mep` | `a: {element, connector?}`, `b: {element, connector?}` (connector omitted: the nearest open one, or the body of a curve) | Coincident compatible connectors → a connection row; a curve end onto a curve body → split + junction (§7.5); a curve end onto an equipment connector on its line → the end moves to it; else `ferro.mep.cannot_connect` |
| `create_mep_caps` | `elements` (curves / fittings; empty = all open ends of the given system) | Caps open ends (Revit *Cap Open Ends*) |
| `regenerate_mep_fittings` | `elements` | Re-applies routing preferences to the fittings at those nodes (§7.3) |
| `create_mep_system_type` / `set_mep_system_type` | `category`, `name`, `classification`, `abbreviation?`, `material?`, `ifc_predefined?` | System types |
| `create_mep_system` | `system_type`, `elements` (seeds), `name?`, `base_equipment?` | Creates a system (Revit *Create System*) |
| `set_mep_system` | `id`, `name?`, `add?`, `remove?` (seeds), `base_equipment?`, `system_type?`, `apply_to_curves?` (default true: writes `system_type` on member curves) | Edits a system |

Fittings, accessories, terminals, equipment and fixtures are placed with
`place_family_instance` (ADR 0013 §7) and connected with `connect_mep`;
swapping a fitting is `set_element_type`. Delete, move, rotate, copy,
mirror (ADR 0017) are the generic commands; copying a run copies its
connection rows among the copied elements only. Deleting a curve leaves
its fittings with an open connector (Revit leaves them too); deleting a
fitting leaves open curve ends.

**New verb** (glossary §5.5): `connect` (join two MEP connectors, Revit
*Connect Into*: `connect_mep`). `regenerate` is already a glossary term
(Regenerate) and becomes a command verb only for `regenerate_mep_fittings`.

**Failure codes** (stable, `ferro.mep.*`, added to 04 §4.5 by M7-14.2):
errors `invalid_curve`, `curve_too_short`, `size_out_of_range`,
`cannot_connect`, `connector_in_use`, `routing_invalid`,
`not_a_connector` (index does not exist), `domain_mismatch` (system type
of another domain); warnings `size_rounded`, `no_fitting`,
`too_many_connections`, `connection_broken`, `flow_conflict`,
`systems_overlap`, `classification_mismatch`, `system_empty`. Family:
`ferro.family.mep_invalid` (connector or part type rules of §4).

### 10. IFC export

- Curves: the §2 class and PredefinedType, `IfcPipeSegmentType` /
  `IfcDuctSegmentType` / `IfcCableCarrierSegmentType` per `MepCurveType`,
  body as `IfcExtrudedAreaSolid` (rigid) or `IfcSweptDiskSolid` (round
  flex) / `IfcTriangulatedFaceSet` (other flex), plus an `Axis`
  representation (the centre line). `Qto_PipeSegmentBaseQuantities` /
  `Qto_DuctSegmentBaseQuantities` (`Length`, `GrossCrossSectionArea`,
  `OuterSurfaceArea`).
- Fittings and other family instances: their category class (§2, ADR 0013
  §9). `PredefinedType` of pipe and duct fittings from `part_type`: `BEND`
  (elbow, offset), `JUNCTION` (tee, wye, cross, tap, multiport),
  `TRANSITION`, `CONNECTOR` (union), `USERDEFINED` with ObjectType `CAP`
  (cap). Cable tray and conduit fittings: `BEND`, `TEE`, `CROSS`,
  `REDUCER` (transition), else `USERDEFINED`.
- **Ports.** Each connector is an `IfcDistributionPort` nested in its
  element by `IfcRelNests`, with `FlowDirection` (`out` → `SOURCE`,
  `in` → `SINK`, `bidirectional` → `SOURCEANDSINK`), `PredefinedType`
  (`PIPE`, `DUCT`, `CABLE`, `CABLECARRIER`) and `SystemType` (§6 table).
  Port GlobalIds are `Uid::from_name(element uid + connector index)`, so
  they are stable. Each MEP connection row is an `IfcRelConnectsPorts`
  (GlobalId = row uid).
- **Systems**: `IfcDistributionSystem` (electrical:
  `IfcDistributionCircuit`) with the §6 `PredefinedType`, members by
  `IfcRelAssignsToGroup`, building by `IfcRelServicesBuildings`.
- **Insulation / lining**: `IfcCovering` · `INSULATION` / `WRAPPING`
  linked by `IfcRelCoversBldgElements`, generated from §8 parameters.

### 11. Revit link

| Ferro | Revit (add-in) |
|---|---|
| `MepCurve` pipe / duct | `Pipe.Create(doc, systemTypeId, pipeTypeId, levelId, p1, p2)` / `Duct.Create(doc, systemTypeId, ductTypeId, levelId, p1, p2)`; `RBS_PIPE_DIAMETER_PARAM`, `RBS_CURVE_WIDTH_PARAM`, `RBS_CURVE_HEIGHT_PARAM`, `RBS_CURVE_DIAMETER_PARAM` |
| cable tray / conduit | `CableTray.Create(doc, typeId, p1, p2, levelId)` / `Conduit.Create(doc, typeId, p1, p2, levelId)` |
| flex pipe / duct | `FlexPipe.Create(doc, systemTypeId, typeId, levelId, startTangent, endTangent, points)` / `FlexDuct.Create(…)` |
| `MepCurveType` | `PipeType` / `DuctType` / `CableTrayType` / `ConduitType` / `FlexPipeType` / `FlexDuctType` matched by name, else duplicated from the first of its shape; routing rules → `RoutingPreferenceManager.AddRule` for fittings whose family is mapped (ADR 0013 §10), segments → `PipeSegment` by material + schedule |
| Fitting | mapped family loaded in Revit: `NewFamilyInstance` + `Connector.ConnectTo`; otherwise `doc.Create.NewElbowFitting` / `NewTeeFitting` / `NewCrossFitting` / `NewTransitionFitting` / `NewUnionFitting` / `NewTakeoffFitting`, which use the Revit type's own routing preferences, with the warning `ferro.revit.fitting_substituted` |
| Connection row | `Connector.ConnectTo` (curves are created node to node, then connected) |
| `MepSystemType` | `PipingSystemType` / `MechanicalSystemType` by name, else `PipingSystemType.Create(doc, classification, name)` / `MechanicalSystemType.Create(…)` |
| `MepSystem` | `doc.Create.NewPipingSystem(base, connectors, type)` / `NewMechanicalSystem(…)`; electrical: data only until the electrical ADR |
| Insulation / lining | `PipeInsulation.Create`, `DuctInsulation.Create`, `DuctLining.Create` |

**Import.** `Pipe` / `Duct` / `CableTray` / `Conduit` / `FlexPipe` /
`FlexDuct` become `MepCurve`s with their types (segments and routing rules
read from `RoutingPreferenceManager`); fittings and other MEP
`FamilyInstance`s import through ADR 0013 §10 with their `ConnectorManager`
connectors (origin, direction, shape, size, domain, flow,
classification) written into the imported definition's `mep` block, and
`PartType` into `part_type`; `Connector.AllRefs` become connection rows;
systems and system types map back by name. Signatures (FNV-1a) cover
connections and sizes.

### 12. Drawing methods (ADR 0012)

Every MEP curve tool shares these methods, key `<tool>.<method>` with
`<tool>` = `pipe`, `duct`, `cable_tray`, `conduit` (flex tools: §12.2).
VCB keys: `d=` diameter, `w=,h=` (or `w,h` pair) width / height, `o=`
middle elevation (offset from level), `s=` slope (`1%`, `1:100`, `0.5°`),
`t=` type by name. Options bar: type, system type, size, justification,
*Inherit elevation*, *Inherit size*, *Auto-connect* (Revit options; on by
default), slope off / up / down.

| # | Key | Label | Picks | Result |
|---|---|---|---|---|
| 1 | `<tool>.chain` | Plan run at offset (Revit) | Chain, open, `PlaneRule::WorkPlane` at the middle elevation; typing `o=` mid-run inserts a vertical riser at the last pick (Revit offset change); slope applied from the options bar | `create_<noun>` |
| 2 | `<tool>.points_3d` | Point to point 3D | Chain, open, `PlaneRule::Inferred`: every pick keeps its z (snaps to equipment connectors, curve ends, faces, levels), ↑ locks a riser, Shift locks the direction | `create_<noun>` |
| 3 | `<tool>.from_connector` | From connector | First pick on an open connector (a `+` glyph on hover; equipment, fixture, curve end): size, elevation and system inherited; then as method 2 | `create_<noun>` with `start` |
| 4 | `<tool>.to_connector` | Connect into | Pick a curve or element, then a target connector or curve; the route is two segments (horizontal then vertical, Tab flips) ending on it | `create_<noun>` with `start` and `end` |
| 5 | `<tool>.pick_lines` | Pick lines | Elements(edges, model curves), multi-pick, ✓; straight edges only, arcs offer flex | one `create_<noun>` per chain |
| 6 | `<tool>.parallel` | Parallel runs | Pick an existing run, typed count and spacing (`*3`, `300`) | `create_<noun>` per copy (Revit *Parallel Pipes / Conduits*) |

- A first pick on the body of a curve starts a branch (tap or tee by the
  type's junction kind); a last pick on a curve body or a connector ends
  there. The preview shows the fittings that §7.5 will place, so preview
  is execute.
- A pick that would make a segment shorter than the fittings is refused
  in the preview with the `curve_too_short` text.
- **12.2 Flex.** `flex_pipe.points` / `flex_duct.points` (interpolated
  spline through 3D picks, ✓), `flex_*.from_connector` (first pick a
  connector), `flex_*.pick_curve` (a model curve). They end in
  `create_flex_<noun>`.
- **12.3 Families with connectors** (fittings, accessories, terminals,
  equipment, fixtures) use the ADR 0013 placement methods, plus: hovering
  a curve snaps an accessory **into** it (the curve splits and both halves
  connect, Revit inline accessories), and an air terminal hovering a duct
  face connects to it (Revit *Air terminal on duct*). Both end in one
  `place_family_instance` with the optional argument `connect: [{connector,
  target: {element, connector?}}]`, which this ADR adds to ADR 0013 §7: the
  instance is placed, then each pair is connected by the `connect_mep`
  rules, in one transaction.
- **12.4 Edit.** Selected curves show end grips (drag → `set_<noun>`
  with follow) and `+` glyphs on open connectors (drag → method 3); a
  fitting shows `+` / `−` glyphs to upgrade an elbow to a tee or downgrade
  a tee to an elbow (Revit), sending `regenerate_mep_fittings` after the
  edit.

### 13. App

- **System Browser** dock panel (Revit *System Browser*): systems by
  domain and type, members, unassigned elements; click selects; *Create
  System* from a selection; shows warnings of §9.
- Ribbon tab **Systems** (Revit): HVAC (Duct, Flex Duct, Air Terminal,
  Duct Fitting, Duct Accessory, Mechanical Equipment), Plumbing & Piping
  (Pipe, Flex Pipe, Plumbing Fixture, Sprinkler, Pipe Fitting, Pipe
  Accessory), Electrical (Cable Tray, Conduit, fittings, Lighting Fixture,
  Electrical Equipment / Fixture). Keymap codes as Revit: `DT` duct, `PI`
  pipe, `CT` cable tray, `CN` conduit, `FD` / `FP` flex, `AT` air terminal,
  `ME` mechanical equipment.
- System colours come from the system type's material, not the theme.

## Alternatives considered

- **Connections derived from coincidence** (no stored rows): no storage,
  but two pipes crossing at one point would connect, moving a fitting by
  0.02 mm would disconnect it silently, and IFC port relations would have
  no stable GlobalId. Rejected; rows are explicit, as Revit's connector
  links.
- **A new `RelationshipKind` `mep_connect`**: clean but duplicates
  `connect`, whose meaning ("joined, no geometric effect",
  `IfcRelConnectsElements`) already fits. Adding indices to `connect` keeps
  one kind; the IFC writer emits `IfcRelConnectsPorts` when indices are
  present.
- **One body per curve noun** (`Pipe`, `Duct`, …): six bodies with the
  same fields. Revit's API has one `MEPCurve` base; one body with the
  category deciding is less code and one regeneration path. Commands stay
  per noun so agents use Revit's words.
- **Fittings as sub-parts of curves** (not elements): simpler, but Revit,
  IFC and schedules treat fittings as elements with their own type, and
  users swap them. Rejected.
- **Fittings derived at regeneration** (no stored instances): deterministic
  but every regeneration would re-create them, losing uids, manual swaps
  and parameters. Fittings are created by commands and kept.
- **Curve ends stored at the fitting connector** (Revit's storage): needs
  every fitting regenerated before a curve can be drawn, and a size change
  would move curve ends. Storing the node and trimming to the connector is
  equivalent on export and keeps the drawn route.
- **`create_pipes` for chains** (as `create_walls`): one route is one
  Revit tool session and one undo step with its fittings; `create_pipe`
  with `points` serves one or many segments.
- **Pipe insulation as elements** (Revit's model): more elements to keep in
  step for no geometry Ferro uses; the link creates them.

## Consequences

- `ferro-core` gains `model::mep::{connector, mep_curve, mep_curve_type,
  routing, mep_system, resolve_node, follow}` (M5-13 discipline layout),
  the `connectors` field on `Relationship`, an `mep` block in family
  definitions, built-in fitting families, 17 categories, 4 body kinds
  (`mep_curve`, `mep_curve_type`, `mep_system`, `mep_system_type`) and a
  format bump with a migration test.
- Every MEP edit runs node resolution and follow in the command, so one
  click gives one undo step with its fittings; preview equals execute.
- The equipment categories reserved by ADR 0015 become useful: their
  families get connectors, and plumbing, HVAC and electrical starter sets
  ship with them.
- Calculation, electrical circuits and auto-route stay out; their keys and
  names are reserved so they add without renames.
- IFC exports carry real distribution ports and systems; the Revit link
  round-trips pipes, ducts, trays, conduits, fittings, connections and
  systems.
- Glossary: `Connector`, `ConnectorDomain`, `ConnectorShape`,
  `FlowDirection`, `MepCurve`, `MepCurveType`, `MepSize`, segment, routing
  preference, node, effective end, `FittingPartType`, fitting,
  `MepSystem`, `MepSystemType`, `SystemClassification`, network, System
  Browser, verb `connect`. Spec chapters 3, 4 and 6 point here (M7-14.2,
  M7-14.6).

## Amendment 1 (2026-11-24, M7-14.3–.13 implementation)

Decisions taken while building the core, to review with the wave:

- **Curve storage.** `MepCurve.curve` holds the **centre line**; the
  justification fields record what the user drew, and `create_<noun>`
  turns the drawn points into the centre line (horizontal: the polyline
  offset to the right or left by half the width; vertical: half the height
  up or down). Fittings then always sit on the centre-line nodes, as in
  Revit, whose location curve is the centre line too. A vertical segment of a run
  takes the roll that keeps the width axis of the nearest non-vertical
  segment, so rectangular sections stay continuous through risers and
  drops, and a fitting writes its rectangular sizes with one width / height
  decision for all its connectors.
- **Sizes are stored rounded.** The command that rounds warns
  `ferro.mep.size_rounded` once; regeneration warns only for a size that is
  not listed after a type edit.
- **Fitting families** are `host: face` families placed **without a host**
  (keeps `point` and `up`, so a fitting can sit in any 3D orientation); the
  local frame of every built-in fitting has `c1` facing `-x` at the node
  side. Family connectors of rectangular and oval shape have family Z as
  their height axis (family Y for a vertical connector). The built-in set
  is generated by `scripts/gen_mep_fittings.py` (30 families: pipe, round
  duct, rectangular duct, cable tray, conduit × elbow, tee, cross,
  transition, union, cap); `tap` waits for the junction-kind tools. The
  default routing has **no union rule**, so in-line curves of one size join
  by a direct row (Revit's default pipe types behave so). A default or new type
  without `routing` keeps `builtin_routing: true` and gets the built-in
  rules (loading those families) the first time one of its curves needs a
  fitting, so a project loads only the fitting families it uses.
- **Tee and cross bodies** keep their branch shells 0.5 mm off the run, so
  a family body is never a self-intersecting solid without the kernel; the
  kernel union of family forms removes the gap later.
- **Connection rule curve ↔ fitting.** A row between a curve end and a
  fitting / equipment connector is valid when sizes match, directions are
  opposite and the connector lies on the curve's line (not beyond its far
  end); a curve ↔ curve row needs the drawn ends to coincide.
- **Derived values are computed on read**: system membership, length,
  slope and offsets are not stored as parameters (they would be rewritten
  by every unrelated edit); MCP `get_element` and the Properties panel
  compute them.
- **Deletes** drop the element from systems' seeds and curves' system type
  silently; the emptied system warns `ferro.mep.system_empty`.
- **`create_mep_caps`** with no elements caps every open curve end.
- **Not yet** (next leaves): freezing an MEP curve to a Form with stored
  connectors (§7.1 Direct), `place_family_instance` `connect` (§12.3),
  insulation as `IfcCovering`, Revit import of MEP, drawing tools, System
  Browser, coarse single-line display.

## Amendment 2 (2026-11-25, M7-14.14 drawing tools)

Decisions taken while building the routing tools, to review with the wave:

- **Methods.** The four rigid tools have, in Tab order, `<tool>.chain`
  (§12 method 1), `<tool>.points_3d` (method 2), the new
  **`<tool>.riser`** (a foot pick, then the top by a click on the vertical
  plane, `o=` or a length; one vertical curve; owner request "vertical riser
  by typed elevation") and `<tool>.from_connector` (method 3). A first pick
  on an open connector or a curve body works in every method, so method 3
  only adds the refusal of other starts. The flex tools have
  `flex_pipe.points` / `flex_duct.points` only (§12.2); a first or last
  pick on a connector makes the spline tangent to it. Methods 4–6 and the
  flex `from_connector` / `pick_curve` keys stay reserved for later leaves.
- **Work plane.** The work plane of `chain` (and the default plane of
  every first pick) is the level plus the Options Bar *Middle elevation*;
  after a pick it is the last pick's height while *Inherit elevation* is
  on. Typing `o=` mid-run adds a pick straight above or below the last one
  (Revit's offset change), and sets the middle elevation.
- **Connector snapping** lives in `ferro_snap::connector`: the open
  connectors of the document (no MEP connection row uses them) of the
  tool's domain, within 12 screen pixels, nearer the camera on a tie,
  suppressed while a direction lock holds. A hovered rigid curve of the
  tool's domain gives the point of its centre line nearest the cursor ray;
  ending there sends `end: {element}` (split + tee, §7.5), starting there
  `start: {element}`.
- **Routing rules of the tool** (the command is unchanged): a run that
  starts or ends on a *family* connector (not a curve end) goes along the
  connector's axis first, as far as the next pick or at least 1.5 × the
  nominal size (150 mm minimum), because `connect` refuses an end off the
  axis (§7.4); in `chain`, a curve body at another height is reached by a
  vertical drop; collinear picks merge into one curve; a pick that turns
  the run back on itself and segments shorter than `SHORT_CURVE_TOL` are
  refused in the preview.
- **Size.** *Inherit size* (default on) takes the start connector's size;
  otherwise the Options Bar size, else the type default. Typed `d=`, `w=`,
  `h=`, a pair `w,h` (rectangular tools), `s=` and `t=` change the Options
  Bar values; `s=` takes `1%`, `1:100`, an angle, or a bare number read as a
  percentage, negative for up, `0` for off; trays and conduits refuse it.
- **Finish and cancel.** FE, Enter, ✓ or a double-click finish the run;
  Esc cancels it, never finishes. The tool stays after a run (Revit); the
  Options Bar shows no Chain toggle for it.
- **Value box.** During a command, a letter followed by `=` (`o=`, `h=`,
  `d=`) goes to the value box instead of type-to-search.
- **Ribbon.** *Systems* tab: HVAC (Duct, Flex Duct), Plumbing & Piping
  (Pipe, Flex Pipe), Electrical (Cable Tray, Conduit), all large buttons as
  in Revit; Fittings (Caps, Regenerate). Keymap `PI`, `DT`, `CT`, `CN`,
  `FP`, `FD`. The four sample-run palette entries are replaced by the
  tools.
- **Not yet:** methods 4–6, accessory snap-into-curve (§12.3), edit grips
  and `+` drags (§12.4), a sloped run that ends on a connector (the slope
  moves the end off it and the command refuses).

## Amendment 3 (2026-12-03, M7-14.14.4 Connect into)

- **No Tab flip.** §12 method 4 said "Tab flips" the Connect-into route.
  That clashes with ADR 0012 §7, where Tab cycles the drawing methods, and
  ADR 0012 wins (Brain, 2026-12-03). Tab is not reused for the route.
- **Route.** The Connect-into route is always across, then vertical:
  the horizontal segment first, the vertical one ending on the target.
- **Flip key deferred.** A key that flips the route to vertical, then
  across, is deferred. drawing-tools records the gap in `docs/tools/pipe.md`.

## Amendment 4 (2026-12-03, M7-14.19 upgrade and downgrade a fitting)

§12.4's `+` / `−` glyphs on a fitting get their own commands. The glyph
does not just send `regenerate_mep_fittings`, because that command does
not change a fitting's part type.

| Command | Arguments | Does |
|---|---|---|
| `upgrade_fitting` | `element` (an elbow) | Makes the elbow a tee. The new fitting takes the first `junction` rule (§7.3) of the curve type at connector `c1` that fits the size. The curve at `c1` becomes the main run, the curve at `c2` becomes the branch `c3`, and the new `c2` stays open, collinear with `c1` |
| `downgrade_fitting` | `element` (a tee) | Makes the tee an elbow. The tee needs exactly one open connector, and it must be a run end (`c1` or `c2`). The new fitting takes the first `elbow` rule that fits the size, and joins the two connected curves |

- The fitting keeps its id. Its type changes (as `set_element_type`), its
  connection rows are re-indexed onto the new connectors, and it is placed
  by the §7.5 rules, all in one transaction and one undo step. Keeping
  the id keeps tags, schedules and joins on the fitting valid (Brain
  confirmed this and the error code below, 2026-12-03).
- **New error code** `ferro.mep.fitting_not_changeable` (stable). The
  command fails with it when the element is not an elbow (upgrade) or a
  tee (downgrade), when the tee's open connectors are wrong (none, two, or
  only the branch), or when the routing group has no rule for the size. It
  never falls back to a direct connection.
- **New verbs** (glossary §5.5): `upgrade` and `downgrade`, used only for
  fittings. Revit names them the same way (the `+` / `−` on a fitting).
  Tee ↔ cross and tap fittings are not in scope; a later amendment may add
  them under the same verbs.
- **Re-resolve keeps it** (Brain, 2026-12-03). A later re-resolve of the
  node (an edit of a joined curve, a move with follow, §7.6) keeps the
  upgraded tee with its open `c2`, and its id, rather than planning an
  elbow again from the two curves.
- **90° only.** The built-in tee takes a branch at 90° within `ANGLE_TOL`.
  An elbow whose legs meet at another angle cannot be upgraded and fails
  with `ferro.mep.fitting_not_changeable`. Angled tees (wyes) come later.
- **Glyphs** (§12.4): a selected elbow shows `+`; a tee whose only open
  connector is a run end shows `−` on that connector. Clicking a glyph
  sends the command; the glyph is hidden when the command would fail.

## Amendment 5 (2026-12-03, M7-14.22 insulation and lining on fittings)

- **Fittings follow their curves (Revit).** When `set_<noun>` writes
  `insulation` or `lining` on a curve, the same transaction writes the same
  values (`ferro.mep.insulation_*`, `ferro.mep.lining_*`, §8) on the
  fittings at that curve's two nodes. A fitting between two curves with
  different values takes the larger thickness. Removing the covering from
  the curve removes it from those fittings too. `set_parameter` on a
  fitting still edits that one fitting.
- **Every node resolve applies it** (from kernel's verify of M7-14.22).
  The same rule runs whenever a node is resolved: `create_<noun>` joining
  a covered run, `connect_mep`, `regenerate_mep_fittings`, and a type
  default given at creation. A new or replaced fitting therefore always
  carries its curves' covering.
- **The scene reads the fitting's own values.** The shell of a fitting is
  drawn from its stored parameters, never inferred from a neighbour, so
  the drawing, the Revit link and IFC agree.
- No new term, key, command or format.
- Approved by HQ (2026-12-03): the fitting stores the values because
  schedules and quantities read them.

## Amendment 6 (2026-12-03, M7-14.24 inline split on place)

Amendment 2 listed accessory snap-into-curve as "not yet", and §12.3's
`connect` argument (M7-14.8) only joins connectors or moves an open curve
end, as `connect_mep` does. Brain approved the inline split:

- When a `place_family_instance` `connect` pair names a family connector
  and a **line** curve's body as its target, and the connector point lies
  on the curve's axis within `VERTEX_TOL` and more than `SHORT_CURVE_TOL`
  from both ends, the curve is split at the connector points.
- With two connectors on the curve (an inline valve or damper), the piece
  between them is dropped. The far half keeps the old far-end connection
  rows (as the split of §7.5 does), and each half connects to its nearer
  connector. Everything happens in one transaction.
- A flex curve target, or a connector point off the axis, fails with
  `ferro.mep.cannot_connect`, and nothing changes.
- A single connector on the body (no target connector) is refused with
  `ferro.mep.cannot_connect`, because an inline split needs two; taps and
  branches are outside this amendment. Spec 04 says the same.
- No new term, key, code or format.

## Amendment 7 (2026-12-03, M7-14.25 fitting families hosted by a work plane)

Brain decided this; it is not urgent.

- **Host kind.** The built-in fitting families change from `host: face`
  (amendment 1) to `host: work_plane`. Placement still keeps `point` and
  `up`, so a fitting can sit in any 3D orientation, and routing (§7.3,
  §7.5) is unchanged.
- **Explicit `up` kept** (HQ, 2026-12-03, from families' finding that
  today's regeneration drops it). A hostless work-plane instance with an
  explicit `up` keeps its `point` and `up` on regeneration. Without an
  `up` it is placed on its level, as today.
- **Placed by hand.** Users can place a fitting freely, unhosted, as in
  Revit, where fittings are work-plane based.
- **Update, never silent.** `scripts/gen_mep_fittings.py` emits the new
  host and bumps the 30 family files to `version` 2. Open projects see
  *Update available* (ADR 0013); nothing reloads silently.
- **Revit.** interop checks that the export still maps fittings correctly
  (work-plane based rather than face based).
- No new term, key, code or format.

## Amendment 7 (2026-12-03, M7-14.25 fitting families hosted by a work plane)

Brain decided this; it is not urgent.

- **Host kind.** The built-in fitting families change from `host: face`
  (amendment 1) to `host: work_plane`. Placement still keeps `point` and
  `up`, so a fitting can sit in any 3D orientation, and routing (§7.3,
  §7.5) is unchanged.
- **Explicit `up` kept** (HQ, 2026-12-03, from families' finding that
  today's regeneration drops it). A hostless work-plane instance with an
  explicit `up` keeps its `point` and `up` on regeneration. Without an
  `up` it is placed on its level, as today.
- **Placed by hand.** Users can place a fitting freely, unhosted, as in
  Revit, where fittings are work-plane based.
- **Update, never silent.** `scripts/gen_mep_fittings.py` emits the new
  host and bumps the 30 family files to `version` 2. Open projects see
  *Update available* (ADR 0013); nothing reloads silently.
- **Revit.** interop checks that the export still maps fittings correctly
  (work-plane based rather than face based).
- No new term, key, code or format.

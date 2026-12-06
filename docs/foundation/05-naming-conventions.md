# 5. Naming and code conventions

Consistent names are what let many humans and AI agents work in one codebase.
These rules are enforced in review.

## 5.1 Glossary (D-20)

Use the **left column**. The right column lists words that must **not** be used
for the same concept.

| Use | Meaning | Don't use |
|---|---|---|
| `Document` | The project container | Model, Scene, Project (as a type) |
| `Element` | Anything in the document with identity | Entity, Object, Node, Item |
| `ElementId` | Document-local id | Handle, Key, Index |
| `Uid` | Stable global id | Guid (as a name), UUID (as a name), PersistentId |
| `Category` | Fixed classification | Kind, Class, Layer |
| `Family` / `FamilyType` | Definition / named type | Template, Style, Preset, Component (for this) |
| `FamilyInstance` | A placed element of a loadable `FamilyType` (Revit `FamilyInstance`): origin point and rotation, flips, host reference, instance values (ADR 0013) | Block, Insert (as a type), Placement (as a type), Component instance |
| `HostReference` | Where a hosted `FamilyInstance` sits in its host: the host element, a persistent face id for face and work-plane hosts, and the position in the host's frame (along a wall's location curve, in a face's plane) (ADR 0013 §4) | Anchor, Attachment (for this), Mount point |
| Host cut | What a hosted family removes from its host: a `rectangle` of four planes through the host (doors, windows; no kernel on straight walls) or named void `forms` cut through the kernel (ADR 0013 §2.6) | Hole, Cutout, Void (alone, for this) |
| `FamilyHost` | What a loadable family is placed on, fixed by its definition: `level`, `work_plane`, `face`, `wall`, `floor`, `ceiling`, `roof` (Revit family template hosting) | Mount, Attachment (for this), Placement type |
| Label (family) | A family reference plane's position as `from` plane + value (constant, parameter or formula); drawn as a labelled dimension, EQ for symmetric pairs (Revit label, ADR 0013) | Driver, Binding, Constraint (alone) |
| Type catalog | The list of named types with their values carried by a family file (Revit type catalog) | Size table, Preset list, Design table (as a name) |
| Family document | A `Document` of kind `family` holding one `Family`, its types and a preview instance; edited in the family editor and loaded back with `load_family` (Revit family document) | Family file (for the open document), Component editor |
| Flex test | Regenerating a family for every type and for each parameter's `min` / `max` and reporting each `Failure` (Revit flexing) | Stress test, Validate (for this) |
| Form type | A `Family` made of `fixed` forms with no parameters (D-71 component); placed as `FamilyInstance`s; *Make unique* copies it | Group, Block, Symbol, Component (as a type) |
| Family library | The packaged (`library/`, app resources) and user (`~/.ferro/families/`) folders of `.ffa` files with their index, shown in the Library dock panel | Content browser, Asset library, Catalog (for this) |
| Symbolic line | A 2D line of a model family's definition (`symbolic_lines`), drawn only in views parallel to its plane (`plan`, `front`) and never part of the instance's body, e.g. a door swing or a window sash direction; follows the instance's flips (ADR 0013 amendment *symbolic lines*, accepted 2026-12-03) | Annotation line, 2D geometry, Plan line, Model curve (for this) |
| `Connector` | A connection point of an MEP element (Revit `Connector`, IFC `IfcDistributionPort`): index, domain, shape and size, origin, outward direction, flow direction, optional fixed system classification; derived at regeneration from an MEP curve's ends or a family's `mep` block, never an element (ADR 0019 §3) | Port (as a type), Socket, Connection point, Endpoint (for this) |
| `ConnectorDomain` / `ConnectorShape` / `FlowDirection` | `piping`, `duct`, `electrical`, `cable_tray`, `conduit` / `round {diameter}`, `rectangular {width, height}`, `oval {width, height}`, `none` / `in`, `out`, `bidirectional` (Revit `Domain`, `ConnectorProfileType`, `FlowDirectionType`; ADR 0019) | Discipline (for this), PortShape, FlowSide |
| MEP connection | A `connect` `Relationship` between two MEP elements carrying `connectors: [a, b]`, the connector indices it joins; the only stored MEP connectivity (ADR 0019 §5) | Link (for this), Pipe joint, Connection (alone) |
| `MepCurve` / `MepCurveType` | The one body of pipes, ducts, cable trays, conduits, flex pipes and flex ducts (category decides which; Revit `MEPCurve`): a drawn line (flex: an interpolated curve) between two nodes, an `MepSize`, system type, justification / its type: shape, segments, routing preferences (Revit `MEPCurveType`; ADR 0019 §7) | MepRun, Run (for this), Pipe segment (as a type), Duct object |
| `MepSize` | An MEP curve's size: nominal `diameter`, `{width, height}` or `oval {width, height}`, mm | Dimension (for this), Gauge |
| Segment (MEP) | A row of an MEP curve type: material, schedule, the list of `{nominal, inner, outer}` sizes and the size range it covers (Revit `PipeSegment`) | Size table, Pipe schedule (as a type), SegmentTable |
| Routing preference | An MEP curve type's ordered rules per group (`elbow`, `junction`, `cross`, `transition`, `union`, `cap`) of `{family_type, min, max}`; the first rule whose size range fits wins (Revit routing preferences; ADR 0019 §7.3) | Fitting table, Routing rule set, Fitting preset |
| Fitting | A `FamilyInstance` of `pipe_fittings`, `duct_fittings`, `cable_tray_fittings` or `conduit_fittings` whose family has a `FittingPartType`; placed by automatic fitting or by hand (ADR 0019) | Joint, Coupling (for this), Fitting element (as a type) |
| `FittingPartType` | What a fitting does: `elbow`, `tee`, `wye`, `cross`, `transition`, `union`, `cap`, `tap`, `offset`, `multiport` (Revit `PartType`) | Fitting kind, Fitting type (for this: that is its `FamilyType`) |
| Node / effective end (MEP) | A point where MEP elements meet (curve end, fitting, family connector) / where a curve's body actually ends: the connector origin of what it is connected to, else its drawn end (ADR 0019 §7.4) | Junction (for this), Vertex (for this), Trimmed end |
| Automatic fitting | The deterministic rule set that chooses, sizes and places the fitting at a node after an MEP command (`model::mep::resolve_node`; ADR 0019 §7.5) | Auto-join, Fitting solver, Auto-route (that is Generate Layout, deferred) |
| `MepSystem` / `MepSystemType` | A named MEP system (Revit `PipingSystem`, `MechanicalSystem`, `ElectricalSystem`; categories `piping_systems`, `duct_systems`, `electrical_systems`): system type, seeds, base equipment; members derived by walking MEP connections / its type: classification, abbreviation, graphics (ADR 0019 §6) | Network (as a type), Circuit (for a piping or duct system), Service, PipeSystem |
| `SystemClassification` | What an MEP system carries: `supply_air`, `return_air`, `exhaust_air`, `supply_hydronic`, `domestic_cold_water`, `sanitary`, `vent`, `fire_protection_wet`, `power`, `lighting`… (Revit `MEPSystemClassification`; ADR 0019 §6) | Service type, System kind, Medium |
| Network (MEP) | A connected component of MEP elements through MEP connections within one domain; derived, never stored | Graph (as a type), Run (for this) |
| System Browser | The dock panel listing MEP systems by domain and type, their members and unassigned elements (Revit *System Browser*; ADR 0019 §13) | System tree, MEP navigator |
| `Parameter` | Typed data on an element | Property, Attribute, Tag, Field |
| `ParameterDefinition` | What a parameter key means (data type, group, binding, mapping), with a `Uid` (Revit shared parameter) | ParamDef, Schema, Field definition |
| `QuantitySpec` | Physical quantity of a value (length, density, U-value…), Revit `SpecTypeId` | UnitType, Measure (as a type), Dimension (for this) |
| `DisplayUnit` | A unit a quantity is typed in or shown in | Unit (alone), DisplayFormat |
| `Level` | Named elevation | Storey, Floor (as a datum), Story |
| `Grid` | Named plan datum | Axis line |
| `ReferencePlane` | Named alignment plane | Guide, Construction plane |
| `ReferenceLine` / `ReferencePoint` | Alignment line / point (SketchUp guides) | Guide, Construction line, Construction point |
| `Dimension` | Distance or angle annotation, view or model scope, with point or associative `DimensionReference`s (ADR 0003, 0016) | Measure, Dim (as a type) |
| `DimensionKind` / `DimensionReference` / `DimensionType` | aligned, linear, angular (radial, diameter, arc length later) / a witness point or an element plus a named stable anchor (`face_exterior`…) / tick, text and witness-line settings (Revit `DimensionType`; ADR 0016) | Dim style, Witness ref, Topological id (for this) |
| `TextNote` / `TextNoteType` | Text annotation with optional leaders (Revit `TextNote`, `OST_TextNotes`) / its type: font, height, size basis, format (ADR 0016) | Label (for this), Text object, Text style (for the type) |
| `AnnotationScope` | Where an annotation element lives: `view` (one `View`, Revit `OwnerViewId`) or `model` (3D, every view) (ADR 0016) | View-specific flag, Annotation mode |
| `TextFormat` / `TextCase` | Bold, italic, underline and case of a whole text / case shown: `as_typed`, `upper`, `lower`, `title`; a display transform, content is never rewritten (ADR 0016) | Font style, Text style (for this), Caps mode |
| `TextSizeBasis` | What a text height means: `paper` (printed mm; drawn at paper × the view's `scale` in plan, section and parallel 3D views, constant screen size in perspective views; ADR 0021) or `model` (real mm in the model) (ADR 0016) | Size mode, Screen text (as a type) |
| `Leader` | Line from a text or tag to what it points at: end, optional elbow, side (Revit `Leader`) | Callout line, Arrow (as a type) |
| `Arrowhead` | The mark at a leader or dimension line end: `arrow`, `dot`, `tick`, `none` (Revit `LEADER_ARROWHEAD`, dimension tick mark) (ADR 0016) | Terminator, End symbol |
| `TextFacing` / `TextAlign` | How a text faces the viewer: `camera` (upright, screen text) or `plane {x_dir, up}` / which point of the text box is at its origin (Revit Horizontal / Vertical Align) (ADR 0016) | Billboard, Orientation mode, Justification |
| `AnnotationTag` / `AnnotationTagType` | Annotation showing parameters of one tagged element (Revit `IndependentTag`, `RoomTag`; category `AnnotationTags`) / its label keys, frame and text settings (ADR 0016) | Tag (alone, for this: Tag is the user visibility tag of D-74), Label (for this), Marker |
| `TagLabelPart` / `TagFrame` | One value of a tag label: a key (`name`, `type_name` or a parameter key) with prefix and suffix / the frame around the label: `none`, `box`, `circle`, `ellipse` (ADR 0016) | Label field, Border |
| `WorkPlane` | Active sketch plane: an element (category `work_planes`, Revit `SketchPlane`) hosted by a level, a reference plane, a face or free; per view, set with *Set Work Plane* (ADR 0037) | Sketch plane, Drawing plane |
| `DrawPlane` | A tool's transient plane for the current pick: inferred per cursor move from snaps, locks and earlier picks, or taken from a `WorkPlane`; app state, never stored (ADR 0012) | Sketch plane (for this), Temp plane, Construction plane (for this) |
| `DrawingMethod` | One way a tool gathers picks (Revit line, 3 points, 2 diagonal points…), cycled by Tab; every method of a tool ends in that tool's commands; key `<tool>.<method>` (ADR 0012) | Draw mode, Tool mode, Input mode, Sub-tool |
| `Interaction` | The headless state and logic between user input and commands: the running tool with its method, options and picks, the selection and sub-selection, the editing state, per-view app state (active view, View tabs, temporary hide / isolate, axis frame), active level, workset and material; crate `ferro-interaction`, no window, no GPU; never mutates a `Document`, returns commands (ADR 0038) | Controller, Editor (for this), Workspace (for this), InputManager, ToolManager, Session (for this), Mode (for the whole) |
| Interaction input / output | `Input`: one abstract user event (pointer ray with modifiers, click, drag, key (value type `InputKey`), typed text, start tool, options, select, edit, view, answer, undone / redone) / `Output`: what one input produces (undo step, preview command, state changes, status, message, refusal, question to ask) (ADR 0038) | Event (alone, as the type), Action, Result (for this) |
| Undo step (interaction) | `UndoStep { commands, label }`: the commands one `Input` finishes with, which the host runs as one transaction, shown in the undo list as `label`; the `Output.undo_step` field (ADR 0038 §4) | Commit, CommandBatch, Action |
| Planar mode | A region method's state once 3 non-collinear picks fix its `DrawPlane`; later picks project onto it (ADR 0012) | Coplanar mode, Flat mode, Plane lock (for this) |
| Finish button | The ✓ drawn by the cursor that finishes a chain or multi-pick method, like double-click or empty Enter (ADR 0012) | Check button, Confirm button, Done button |
| `Form` | Geometry edited directly (geometry source `Direct`); any category, e.g. a free-form wall | Mass (for this; `Masses` is a category a Form may take, ADR 0015), Group, Blob, Mesh element |
| `ProjectUnits` | How quantities are shown and typed in a project (display only) | Units settings, Display settings |
| `SiteLocation` | The project's place on Earth: latitude, longitude, elevation, UTC offset, weather file | Location (that is an element's placement), Geo |
| `GeometrySource` | Where an element's geometry comes from: `Parametric` (generated from parameters) or `Direct` | Mode, Kind, Origin (for this) |
| `Profile` | Outer loop + holes | Shape, Outline, Polygon (for this) |
| `CurveEdge` | A run of body edges that facet one exact curve (an `Arc` today), kept with that curve in `Body.curve_edges`; picked, snapped and dimensioned as one edge (ADR 0030 §5, amendment 2) | Welded edge, Polyline edge, Edge group, Smooth edge |
| Soft edge | An edge of a Form body in `Body.soft_edges`: drawn only in editing and wireframe; the faces on either side shade as one surface (their `smooth_group` is derived from soft edges) (ADR 0030 amendment 4, accepted 2026-12-03) | Smooth edge, Welded edge |
| Hidden edge | An edge of a Form body in `Body.hidden_edges`: not drawn except in editing (dashed, pickable); no effect on shading; not the element hiding of ADR 0021 (ADR 0030 amendment 4, accepted 2026-12-03) | Invisible edge |
| `FaceReference` / `EdgeReference` | A stored reference to one face / edge of one element's body: the element, the persistent id, a `FaceFingerprint` (edge: midpoint, length, direction and the unordered pair of adjacent face ids), a `piece` flag and a `ReferenceStatus`; resolved on regeneration by id, then lineage, then fingerprint (ADR 0027) | Face pointer, Topo ref, Sub-element (for this), Selector |
| `FaceFingerprint` | A face's geometry when its reference was last resolved: centroid (mm), area (mm²), unit normal and surface kind in the element's frame; used only to match, never to rebuild (ADR 0027) | Signature, Hash, Geometric key |
| `ReferenceStatus` | How a reference resolved: `exact`, `unverified` (matched by fingerprint, waiting for confirmation) or `lost` (last geometry kept); never silently re-attached (ADR 0027, M5-19) | Validity, State (for this), Broken flag |
| `CurveLoop` | Closed connected curves | Polyline, Path, Ring |
| `CurveChain` | Connected curves, open or closed, planar or not (Rhino polycurve, ADR 0014); a polyline is a chain of lines | Polycurve, Path (for this), Wire (for this) |
| `NurbsCurve` | A NURBS curve: degree, control points, weights, clamped knots (Revit `NurbSpline`, ADR 0014) | BSpline, Spline (as a type), NurbSpline (as a name) |
| Control point / edit point | A NURBS control vertex (`control_points`) / a point on the curve at a knot or grip parameter (Rhino PointsOn / EditPtOn) | CV (as a name), Pole, Handle (for this) |
| Knot / degree / weight | A parameter value of the knot vector / the polynomial degree (1–11) / a control point's rational weight (> 0) | Breakpoint, Order (for this) |
| Continuity (G0–G4) | How smoothly two curves meet: G0 touching, G1 tangent, G2 curvature, G3 / G4 higher | Smoothness level, C-level (for this) |
| `ModelCurve` | An element of category `ModelLines` (`model_lines`, Revit `OST_Lines`) holding a `CurveChain`: visible 3D model geometry (Revit `ModelCurve` / model line); a `ReferenceLine` is a guide instead | Model line (as a type), Sketch line, Drawing (for this) |
| Rail | The 3D `CurveChain` a railing, beam, kerb or sweep follows; the profile frame is Roadlike (stays upright) | Path (for this), Trajectory, Spine |
| `Stair` / `StairType` | A stair by component (Revit `Stairs`, category `Stairs`): runs, landings, riser count, base and top / its riser and tread limits, waist, landing thickness, stringers (ADR 0015 §5) | Staircase (as a type), Steps, Flight (for the whole) |
| Stair run / landing / stringer | Sub-parts of a `Stair`, keyed by creation order, never elements: a flight of treads along a path in plan (`StairRun`, Revit `StairsRun`, IFC `IfcStairFlight`) / the platform between two runs (`StairLanding`, `IfcSlab` `LANDING`) / a support beam along a run's side (`IfcMember` `STRINGER`) | Flight (for the type), Platform, Carriage (for this) |
| `Railing` / `RailingType` | A top rail and balusters along a rail or a host's edge (Revit `Railing`, category `Railings`) / its height, top rail diameter, baluster size and spacing (ADR 0015 §5) | Handrail (for the whole), Balustrade (as a type), Guardrail (as a type) |
| `Ramp` / `RampType` | A ramp by component (Revit `Ramps`, category `Ramps`, IFC `IfcRamp` + `IfcRampFlight`): base and top, runs and landings reusing `StairRun` / `StairLanding` / its `max_slope` (radians), `thickness`, `shape` (`RampShape`: `solid` or `thickness`), material (ADR 0015 §5) | Slope (for the element), Incline, Ramp run (as its own type) |
| `Room` / room separation line | A spatial element placed by a point whose boundary and volume are derived from room-bounding elements (Revit `Room`, IFC `IfcSpace`) / a curve on a level that bounds rooms (`RoomSeparationLine`, category `RoomSeparationLines`) (ADR 0015 §5) | Space (for this: `Spaces` is the MEP category), Zone, Area (for this), Room boundary line |
| Blend / fillet / chamfer (curves) | A G1 / G2 bridge curve between two curve ends / an arc / a line that rounds / cuts a corner and trims both curves | Bridge, Round (for this), Bevel |
| Rebuild | Refit a curve to a point count and degree, reporting the deviation (Rhino Rebuild) | Reparameterise (for this), Smooth (for this) |
| `TessellationSpec` | How a curve is split into segments: max chord (mm), max angle, max segments; display and facet presets (ADR 0014 §2) | LOD, Resolution, Quality |
| Gumball | The move / rotate / scale edit handle on a selection or on picked control points, with VCB input (Rhino Gumball) | Gizmo, Transform widget, Manipulator |
| `Point3` / `Vec3` | Location / displacement | XYZ, Pos, V3 |
| `Transform` | Affine transform | Matrix (as a name), Xform |
| `Transaction` | Atomic change | Batch, Edit session |
| `Command` | Serialisable intent | Action, Operation, Op |
| `Failure` | Reported problem | Issue, Problem |
| `Regenerate` | Rebuild dependents | Update, Refresh, Recompute |
| `Host` / hosted | Containment relation | Parent / child (for this) |
| `Material` | Appearance + physical data, an element | Texture, Shader (for this) |
| `AppearanceAsset`, `PhysicalAsset`, `ThermalAsset`, `EnvironmentalAsset`, `CostAsset` | Optional data groups of a `Material` (Revit: Appearance / Physical / Thermal asset); appearance follows OpenPBR | Properties, Shader, Profile (for this) |
| `ImageMapping` | An image laid on faces at a real-world tile size (mm) | Texture (as a type), UV map |
| `MaterialUnit` | Unit a GWP figure or price refers to: m³, kg or m² of material (EPD "declared unit") | Measure, Uom |
| `StructureQuantities` | U-value, mass, GWP and cost per m² of a `CompoundStructure`, from its layer materials | Build-up data, Assembly properties |
| `CompoundStructure` / `CompoundLayer` | Layers of a wall / floor type | Build-up, Layer (alone), Ply |
| `WallType` / `FloorType` | System family types | WallStyle, Assembly |
| `RoofType` / `CeilingType` | System family types of roofs and ceilings; layers top to bottom | RoofStyle, Assembly |
| `Roof` | A roof element: by footprint or by extrusion (`RoofShape`, ADR 0015 §5) | Canopy, Cover (for this) |
| `RoofShape` | How a roof is given: `footprint` (plan outline + one `RoofEdge` per edge) or `extrusion` (open profile in a vertical plane, swept between two depths) | Roof kind, Roof mode |
| `RoofEdge` | Settings of one footprint edge: `defines_slope`, `slope` (radians), `overhang` (mm); an edge that defines no slope ends in a gable | Eave (as a type), Slope line |
| `Ceiling` | A ceiling element: plan outline whose underside sits at level + offset | Soffit (for this), Drop ceiling (as a type) |
| `Slope` | The tilt of a floor or ceiling from one outline edge: `{edge, angle}` (Revit slope arrow); the angle is stored, never a ratio | Pitch, Grade, Fall (as a type) |
| `ProfileShape` | Built-in parametric section of a profile type: `rectangle`, `circle`, `i`, `l`, `t`, `c`, `box`, `pipe`, `custom` (ADR 0015 §1) | Section (as a type), Cross-section, Profile family (for this) |
| `Column` / `ColumnType` | Vertical profile element of category `columns` or `structural_columns`, base on a level, top a `WallTop`, optional slant / its type: profile and material (ADR 0015 §5) | Pillar, Pier |
| `Beam` / `BeamType` | Profile element of category `structural_framing` along a 3D line or arc / its type: profile and material (ADR 0015 §5) | Girder, Joist (as a type), Member (for this) |
| `Foundation` / `FoundationType` / `FoundationKind` | Footing or foundation slab of category `structural_foundation`: `isolated` (pad, Revit isolated foundation), `wall` (strip footing hosted by its wall, Revit wall foundation) or `slab` (Revit foundation slab) / its type: pad profile, thickness, width or heel / toe, slab layers, material (ADR 0015 §5) | Footer, Base (for this), Raft (as a type name), Pad (as a type name) |
| `BeamUsage` | What a framing member does: `beam` (later `brace`; Revit `StructuralType`) | Framing type, Member kind |
| z / y justification | Where a beam's section sits on its curve: `top`, `center`, `bottom` / `left`, `center`, `right` (Revit z- / y-justification) | Alignment, Offset mode, Anchor |
| `GridExtent` | A grid's vertical extent: bottom and top elevations | Grid range, Grid height |
| `Opening` | Door or window hosted by a wall: a `FamilyInstance` of `Doors` / `Windows` with a host cut (ADR 0013 §8). From ADR 0015 wave C the `Opening` body holds only host openings (wall, floor, roof, ceiling, shaft openings) | Hole, Cutout, Insert (as a type) |
| `LocationLine` | Which line of a wall its curve follows | Justification, Alignment |
| `WallJoin` (`join_start` / `join_end`) | Join state of a wall end: `auto` (joins walls it meets) or `disallow` (stays square; Revit Allow / Disallow Join) | Join mode, Join flag, Cleanup |
| Join order | Which element of a `join` row wins: the first (it runs through a wall corner, it keeps the overlap of a geometry join); *Switch Join Order* reverses the row (`set_relationship`, `reverse`) | Join priority, Winner (as a field) |
| Ferro Link | Local protocol for agents to drive the open app | Bridge, Socket API |
| `Plugin` | A folder in `~/.ferro/plugins/` with a `PluginManifest` and Python code on the SDK; runs with the user's rights (ADR 0009). Its commands sit on the Ribbon's *Add-ins* tab (Revit's tab name, ADR 0022 amendment 2) | Add-in (except as that tab's name), Addon, Extension, Package (for this) |
| `PluginManifest` | A plugin's `plugin.json`: id, name, version, author, description and its `PluginCommand`s | Descriptor, Plugin config, Package file |
| `PluginCommand` | An entry a plugin adds to the Ribbon's *Add-ins* tab (the former Plugins menu, ADR 0022 amendment 2), the command palette, the left panel's plugin group and the keymap; runs Python as one script run (it is not a `Command`: the tools the script calls are) | Plugin action, Button (as a type), Macro |
| Services | The paid, closed services around the open core, reached only through the open contract (`docs/services/`, ADR 0036); `ServiceConfig` says where they are or that they are off (offline mode) | Cloud (alone), Backend, Platform (for this) |
| `Entitlement` / `Entitlements` | An id of something owned (`plugin:<id>`, `cloud.sync`, ...) / the set the app owns: the union of the valid `LicenseToken`s' entitlements | Permission, Feature flag, Right (for this) |
| `LicenseToken` | A signed statement of entitlements for an account: `base64url(payload).base64url(sig)`, Ed25519, checked offline against a `KeyRing` by `kid`, 14-day grace after `exp` | License key, Serial, Activation key (for this) |
| `KeyRing` | The built-in public keys licence tokens are checked against, by `kid` (production keys plus the DEVELOPMENT key for local services) | Keystore, Key list, Trust store |
| `Listing` | A plugin in the marketplace catalog: id, name, `Publisher`, summary, version, `Price`, entitlement, download URL and `sha256` | Product, Store item, Catalog entry |
| `Price` | What a plugin costs, in đồng: free, one-time or subscription (month / year) | Cost (for this), Fee, Tariff |
| `Publisher` | Who sells a plugin in the marketplace (id, name, verified) | Vendor, Seller, Merchant (for this) |
| Proposal | Agent changes awaiting the user's accept / reject | Draft, Suggestion (for this) |
| Pin / `pinned` | An element's flag that keeps it in place (Revit `Element.Pinned`, ADR 0008): a pinned element cannot be moved or deleted (`ferro.model.pinned`), every other edit stays allowed; verbs *pin* / *unpin*, command `set_pinned` | Lock (as a type, field or command), Freeze, Protect (for this) |
| `Phase` | A construction stage (Revit `Phase`), an element of category `Phases`; ordered | Stage, Period (for this) |
| `PhaseStatus` | Status of an element in a view's phase: existing, new, demolished, temporary, future, past (derived, never stored) | RenovationState, Lifecycle |
| `RenovationStatus` | Simple-mode choice existing / demolish / new, mapped to the first and last phase (ArchiCAD renovation status) | Phase type, Status (alone) |
| `PhaseQuantities` | Volumes and areas per category split by `PhaseStatus` in one phase | Phase schedule, Demolition list |
| `Relationship` | A row of the document's relationship table: a `Uid`, a `RelationshipKind` and the linked elements in kind order (ADR 0004 §5) | Link, Association, Connection (alone), Constraint |
| `GeometricConstraint` | A relation between sketch or family-editor geometry (coincident, parallel, tangent, distance, angle…), solved simultaneously by the `ConstraintSolver` (D-54, ADR 0026). Not a model-level `Relationship` | Constraint (alone), Relationship (for this), Rule |
| `RelationshipKind` | `join`, `cut`, `host`, `attach`, `bounds`, `connect` (with connector indices between MEP elements, ADR 0019 §5), `aggregate`, `drive` (a `ModelCurve` drives an element's curve, ADR 0014 §6) | RelationType, LinkType |
| `View` (`View3D`, `PlanView`, `SectionView`) | An element of category `Views` (Revit `View`, `OST_Views`, D-33): camera, cut, display style, hidden elements / tags / categories, phase and phase filter, combination, scale, detail level, crop (ADR 0021), workset visibility and worksharing display (ADR 0020); `ViewType` says which kind | Viewport, Camera (as an element), Scene (for this), Sheet |
| `ViewCamera` | A view's eye, target, up direction, projection (perspective / parallel) and vertical field of view | Viewpoint, Eye (as a type) |
| `SectionPlane` / `SectionBox` | A plane cutting a view (a point and the normal of the side cut away) / a 3D view's box limiting what is drawn (Revit *Section Box*) | Clip plane, Cutting plane (as a type), Crop box (for this) |
| View scale (`scale`) | The *n* of a view's scale 1 : *n* (Revit `View.Scale`), 1 to 100 000; paper-sized annotation is drawn × *n* in plan, section and parallel 3D views (ADR 0021) | Zoom (for this), Plot scale, Drawing scale (as a field) |
| `DetailLevel` | A view's `coarse` / `medium` / `fine` level: which family geometry and which layer detail is drawn (Revit `ViewDetailLevel`, D-69); development LOD is a separate parameter | LOD (for this), Resolution, Fidelity |
| `CropRegion` | A plan or section view's crop rectangle in the view plane (mm); `crop_view` clips to it, `show_crop_region` draws its frame (Revit *Crop Region*, ADR 0021) | Crop box (as a name), Clip rectangle, Viewport (for this) |
| Hidden categories (`hidden_categories`) | Categories hidden in one view (Revit Visibility / Graphics category check boxes, D-74; ADR 0021) | Layer off, Category filter (for this) |
| `ViewRange` | A plan view's top, cut height, bottom and view depth as offsets from its level (Revit *View Range*) | Cut settings, Plan range |
| `DisplayStyle` | How a view draws: shaded, X-ray, wireframe, hidden line (Revit `DisplayStyle`); presentation styles are `RenderStyle` (D-49) | Visual style, Render mode, Shading mode |
| `PhaseFilter` / `PhaseGraphics` | A view's choice of which `PhaseStatus` values are shown and how (Revit *Phase Filter*: show all, show complete, show new…) / normal, overridden (status graphics) or hidden | Phase view mode, Phase visibility mode |
| `OptionSet` | A set of mutually exclusive design alternatives (Revit *Option Set*), an element of category `DesignOptions`; ordered | Option group, Variant set |
| `DesignOption` | One alternative of an `OptionSet` (Revit `DesignOption`): an **option layer** over the shared model; hosted by its set; one open option per set is primary | Variant, Alternative (as a type), Branch |
| Option layer | The list of `Change`s a `DesignOption` holds (add elements, remove shared elements, override properties); always qualified ("option layer"), never "layer" alone | Overlay, Patch, Delta |
| `OptionStatus` | `open` / `accepted` (merged into the shared model) / `archived` (another option of the set was accepted; kept) | Option state, Lifecycle |
| `Combination` | One design option per option set, primary by default (ArchiCAD design option combination); what a view shows | Configuration, Scenario, Variant |
| `Change` | One edit in the change format (M5-26): set or remove the value at a uid-keyed JSON-pointer path | Patch, Delta, Diff (for one edit) |
| `Workset` | A user-created group every element of a model category belongs to exactly once (Revit user workset), an element of category `Worksets`: name, order, visible by default; the unit of visibility and, in worksharing, of ownership (ADR 0020) | Layer, Group (for this), Zone (for this), Revit partition (as a name) |
| `WorksetKind` / `WorksetRef` | `user`, `view`, `family`, `standards` (Revit workset kinds; only `user` worksets are elements) / which workset an element belongs to, derived by `workset_of` (ADR 0020 §2) | Workset type, Workset category |
| Active workset | The workset new elements go to; per user, app state, written into creating commands by the session (Revit status bar) | Current layer, Default layer |
| `WorksharingDisplay` | A view's colouring by worksharing data: `off`, `worksets`, `checkout_status`, `owners`, `model_updates` (Revit Worksharing Display); saved per view in `View.worksharing_display` (ADR 0020 §2.8), picked in the View Control Bar (ADR 0021 §7) | Collaboration view, Team colours |
| Central | The shared copy of a workshared project: a central folder on a file share or a Ferro sync server, holding a base, change sets, ownership and editing requests (Revit central model, ADR 0020 §4) | Master, Server file, Hub (for this) |
| Local copy | A user's `.fro` made from a central, with its sync base and local copy uid; works offline (Revit local model) | Checkout (for this), Clone, Working copy |
| Change set | The `Change`s of one Synchronize with Central with seq, author, time and comment; written to a central or sent to a server, read for history and blame (ADR 0020 §5) | Commit (for this), Revision, Patch |
| Ownership / borrow | Who may edit an element, a relationship row or a whole workset in worksharing; *borrow* = take ownership of a free, up-to-date element on edit (Revit borrowing, *Editable*); central state, never document data | Lock (as a type or field), Checkout (for this; a marketplace purchase is `Checkout`, ADR 0036), Reservation |
| Synchronize with Central | Pull the central's change sets, rebase local changes (conflicts resolved per property), write one change set, relinquish (Revit SWC; tool `synchronize_central`) | Push, Commit, Save to central |
| Relinquish | Give back ownership without writing changes (Revit Relinquish All Mine; `relinquish_elements`) | Release, Unlock, Check in |
| Editing request | A request to an owner to give up elements, granted or denied (Revit editing request) | Lock request, Ownership request |
| `OwnershipCheck` | The trait a `Transaction` commit asks whether the uids it touches may be edited; injected like `Kernel`; absent = granted (ADR 0020 §3.4) | Lock manager, Permission engine |
| `Kernel` | The B-rep library behind Ferro's seam (booleans, later blends and curved geometry): a trait in `ferro_core::algo`, implemented by `ferro-kernel` on solidcore (ADR 0007) | Engine, Backend, Modeler, CAD core |
| `BooleanOp` | Which boolean a `Kernel` computes: `union`, `difference`, `intersection`; a value, not a `Command` | BooleanType, CsgOp, Operation |
| Void | A Form of category `Forms` that is the cutter of a `cut` relationship (Revit *void form*): derived from the relationship table, drawn faint, not exported as an element (M5-5.3) | Negative, Hole (as a type), Opening (for this), Cutter (as a category) |
| `cut_body` | A Form's derived body after its `cut` relationships (its drawn `body` stays the source); `None` when uncut | Result body, Display body, Final body |
| `DisplayScene` / `DrawRecord` | Display data derived from a `Document` snapshot (`ferro-scene`, ADR 0004 §6) / what to draw for one element; never saved | Scene (alone, as a type), Render model, Node |
| Ribbon | The tabbed command band at the top of the app (Revit ribbon), with a contextual *Modify \| <Category>* tab (ADR 0010) | Toolbar (for this), Menu bar, Command bar |
| Tool Strip | The vertical icon column of drawing and modify tools left of the viewport (SketchUp tool palette, ADR 0010) | Toolbox, Tool palette, Sidebar |
| Ribbon group | One panel of a Ribbon tab: its controls over a title bar with the caption and an optional dialog launcher (↘); collapses into one large dropdown when the window is too narrow (Revit ribbon panel, ADR 0022 amendment 2) | Panel (alone, for this: a dock panel is something else), Section, Toolbar group |
| Split button | A Ribbon control whose main part runs the default entry and whose arrow lists the variants, e.g. Wall: architectural, structural, by face (Revit split button, ADR 0022 amendment 2) | Dropdown (for this), Combo button, Menu button |
| Command registry | The one table of every user-facing function of the app and where it is placed (Ribbon tabs and groups, Tool Strip, Quick Access Toolbar, File menu); the palette and type-to-search are generated from it (`ferro-app/src/ui/registry.rs`, ADR 0022) | Action registry, Command manager, Menu config |
| Registry entry (`RegistryEntry`) | One user-facing function in the command registry: stable id, label, icon, tooltip, keymap target, aliases, MCP tools, what it runs; enabled rule and selected state derived from what it runs (ADR 0022) | Action, Button (as a type), Command (for this: a `Command` mutates a `Document`) |
| Property grid | The editable Properties rows generated from a schema per element body: each row names a body value, its kind (a quantity with its `QuantitySpec`, text, yes / no, a choice, an element reference) and the argument of the element's own `set_<noun>` command; an edit is that one command (`ferro-app/src/ui/property_grid.rs`, ADR 0022 amendment 3) | Property sheet, Inspector, Attribute editor |
| Type properties | The Properties section that edits the type of the selected element with its `set_<noun>_type` command and copies it with *Duplicate* (`create_<noun>_type`), Revit's Type Properties dialog (ADR 0018, ADR 0022 amendment 3) | Type dialog, Type sheet, Family editor (for this) |
| Undo list / redo list | The arrows beside Undo and Redo in the Quick Access Toolbar listing the steps by name, most recent first; a click undoes or redoes back to the chosen step (Revit undo / redo drop-downs, ADR 0010 2026-11-25 amendment) | History panel, Undo stack (in the UI), Timeline |
| Dock / dock panel | The app's rearrangeable panel layout (`egui_dock`) / one panel in it: Viewport, Properties, Type, Project Browser, Materials, AI Console, Messages (ADR 0010) | Pane, Widget, Window (for a docked panel) |
| Project Browser | The dock panel listing project, levels, views, phases, design options and tags (Revit Project Browser) | Outliner, Tree view, Navigator |
| View tab | A tab above the viewport for an open View, as in Revit document tabs; clicking it shows that view, × closes it (app state, not saved; ADR 0010 amendment) | Document tab, Viewport tab |
| Section indicator | The chip at the right of the View tab bar while the active 3D view has a `SectionPlane` or `SectionBox`: "Section on" / "off", Hide / Show (app state) and Clear (`set_view`) (ADR 0010 amendment §5) | Clip badge, Cut badge |
| Section grip | A drag grip of the active view's cut in the viewport: the section plane's centre grip (moves it along its normal) or one of a `SectionBox`'s six face grips (moves that face); one `set_view` on release (Revit section box grips) | Clip handle, Section gizmo |
| Options Bar | The fixed-height row under the Ribbon showing the running command and its options (type, height, chain, multiple…), or how selection works when no command runs (Revit Options Bar, ADR 0010 amendment §6) | Tool settings bar, Property bar |
| Type-to-search | The list that opens next to the cursor when a letter is typed with no text field focused, with its command line in the status bar; it finds tools, commands, views, levels, elements and settings by name, shortcut or AutoCAD alias (AutoCAD dynamic input) | Omnibox, Quick search, Spotlight |
| View Control Bar | The one-row strip at the bottom of the Viewport dock tab for the active View: scale, detail level, display style, crop, temporary view properties, temporary hide / isolate, reveal hidden elements, section box, worksharing display, and the phase, design option and active workset pickers (Revit View Control Bar, ADR 0021) | View toolbar, Status strip, View bar (alone) |
| Temporary hide / isolate | App state of an open View tab hiding the selected elements or categories, or isolating them (hiding the rest); not saved, not undone, cyan frame; *Apply hide / isolate to view* makes it view state (Revit Temporary Hide/Isolate, ADR 0021 §4) | Quick hide, Solo, Focus mode, Isolate (alone, for permanent hiding) |
| Reveal hidden elements | App mode of an open View tab drawing the elements hidden in the view in magenta, pickable, to unhide them (Revit Reveal Hidden Elements, ADR 0021 §5) | Show hidden mode, X-ray (for this), Ghost mode |
| Temporary view properties | App mode where view state changes edit a copy of the view's state, purple frame; restored or applied to the view with one `set_view` (Revit Temporary View Properties, ADR 0021 §6) | Preview mode, Sandbox view |
| View Cube | The clickable cube at the viewport's top right that turns the camera to standard views and holds the orbit settings (Revit ViewCube) | Nav cube, Gizmo, Orientation widget |
| `OrbitStyle` | How mouse buttons orbit / pan the camera: `revit` or `sketchup` (an app setting) | Navigation mode, Camera mode |
| Theme | The app's brand colours for light and dark mode, split 60 background / 30 primary (TaD Sage) / 10 accent (rust); source `brand/tokens.json`, code `ferro-app/src/theme` (ADR 0011) | Skin, Colour scheme, Style (for this), Palette (for this) |
| Start screen | The page the app opens on: new from template, open, recent projects (Revit Home, SketchUp Welcome) | Splash, Launcher, Dashboard |
| Project template | A named recipe of commands that seeds a new `Document` (levels, types, settings) | Preset, Starter, Template file (for this) |
| Edit handle | A screen-space control drawn on a selected element: the handle button that opens the radial menu, or a drag grip that runs a command on release (ArchiCAD pet palette, Revit grips) | Gizmo, Widget, Manipulator, Control point (for this) |
| Type editing | The app state entered by *Edit Type* on a typed element (Properties, radial menu, contextual tab, Element editing banner; not by double-click, ADR 0030 amendment 1): its `FamilyType` is edited, its instances highlighted, everything else ghosted (Revit Edit Type) | Type mode, Family mode, Isolate (for this) |
| Element editing | The app state entered by double-clicking any element other than a Form: it stays selected with its grips, everything else ghosted, only it and its sub-elements can be picked; Finish or Cancel leaves (Revit Edit Group; ADR 0030 §2 and amendment 1) | Isolate mode, Focus mode |
| Ghost preview | The translucent accent copy of a transform command's result (Move, Copy, Rotate, Scale, Mirror, Align) drawn while the original stays in place; it waits for a confirming click, Enter or Finish (ADR 0017 amendments 1 and 2) | Phantom, Shadow copy, Live move |
| Finish | The keymap target (`FE`), Ribbon *Mode* button and Enter action that completes what is in progress: a waiting ghost, a chain, a command or edit mode, keeping the result; Esc is always Cancel (ADR 0012 amendment 2) | Done, Complete, Commit key |
| AI Console | The dock panel for chatting with agents (chat UI: bubbles, tool steps, proposals, composer with attachments; ADR 0010 second amendment) | Chat window, Terminal (alone), Assistant panel |
| Guided setup | The AI Console's step-by-step connection flow, shown as chat messages with big buttons: Claude, ChatGPT, Local AI or an API key, each tested before it counts (ADR 0010 third amendment) | Wizard (for this), Onboarding, Login |
| Local AI | A small open model run on the user's computer with `llama-server` (bundled with the installer); its weights download automatically on first run from Hugging Face (mirror fallback), pinned with size and sha256 in the manifest (ADR 0010 third amendment, ADR 0031) | Offline model, On-device AI, Embedded LLM |
| AI status | The status bar chip and its card in the AI Console showing Local AI state (downloading, starting, ready, error), the last automatic test message and each external agent's connection (connected, needs repair) (ADR 0031 §3) | AI health, Model indicator, AI badge |
| Orthographic | The UI name of `Projection::Parallel` (Revit's word; SketchUp "Parallel Projection" is a search synonym); plan and section views are always orthographic (ADR 0028 §4) | Parallel (as a UI label), Iso mode, Flat view |
| Orient to view / Orient to a plane | View Cube commands that turn a 3D view's camera to look along another view, or straight at a picked face, reference plane or level (Revit ViewCube, ADR 0028 §2) | Look at, Align view, Face camera |
| Orbit style switch | The two-segment *Revit* \| *SketchUp* control under the View Cube that sets `OrbitStyle` (ADR 0028 §3) | Nav toggle, Mouse mode switch |
| Properties palette | The Properties dock panel in Revit's layout: Type Selector, filter and *Edit Type*, then collapsible groups (`ParameterGroup`) of name / value rows (ADR 0029) | Inspector, Attribute panel, Property sheet |
| Sub-element | A vertex, edge or face of the element being edited, picked in editing (Tab cycles face → edge → vertex) and moved, rotated or scaled with `move_geometry`, `rotate_geometry`, `scale_geometry` (ADR 0030 §2) | Component (for this), Subobject, Topology item |
| Shape handle | The triangle edit handle at a planar face's centroid along its outward normal; dragging it moves the face, adjacent faces stretch (Revit massing shape handle; Push/Pull extrudes instead) (ADR 0030 §3) | Face grip, Arrow handle, Push handle |
| Family freeform editing | Editing a loadable family's geometry freely from one of its instances, after a one-time warning that its geometry parameters are lost and every instance changes; the family link is kept (ADR 0030 §1) | Explode family, Convert to Form (for this), Bake |
| New Project wizard | The modal dialog that *New from template* opens: four skippable pages (template and units, levels, project information, site), *Create now* on each, one undo group on *Create* (ADR 0033) | New project dialog, Setup wizard, Onboarding |
| Project information | The document's identity fields in `ProjectInfo` with Revit's names (project name and number, client, address, status, issue date, building, author, organization), edited with `set_project_info` (Revit Project Information, ADR 0033 §2) | Project properties, Project metadata, Project details |
| Site map | The slippy map page (wizard page 4 and Manage → *Site*) where the user finds the site, places the project base point pin and brings context; attribution always shown (ADR 0034 §2) | Map view (for this), Geo picker, Location dialog |
| Site boundary | The UI name in the site map for the property line (category `property_lines`) drawn by sketch or by distances and bearings (ADR 0034 §4) | Lot line, Plot outline, Site outline |
| Geolocation | Placing the document on the earth: latitude, longitude and elevation of the project base point, X east and Y north there, angle to true north (ADR 0034 §3) | Georeferencing (for this), Geotag, Positioning |
| Context | Existing surroundings pulled from geodata within a radius around the site: terrain, context buildings, trees, imagery; one undo group, refreshed or removed with one command (ADR 0034 §5) | Surroundings, Environment, Neighbourhood |
| Context building | A neighbouring building of the context: an extruded footprint as a `Form` in category `Forms` with `height`, `levels`, `source`, `source_id`, phase Existing, excluded from quantities (ADR 0034 §5) | Context mass, Neighbour block, OSM building |
| Geodata source | One entry of `ferro-geo`'s source table: a keyless public service for imagery, terrain, buildings or trees, with URL, licence, attribution text, max zoom and rate limit (ADR 0034 §6) | Map provider, Tile server (for this), Data feed |
| Attribution | The credit text a geodata source's licence requires, always shown in the site map, in Settings → *Map data* and in sheet / export metadata (ADR 0034 §6) | Credits, Copyright line, Source note |
| Sun study | Sun position, sun path and shadows for a date and time at the site location, live in the viewport and as a video (ADR 0035 §3) | Shadow study, Solar view, Sun sim |
| Sun hours | Hours of direct sun per analysis grid point over a date range (ADR 0035 §3) | Sunlight hours (for this), Insolation (for this), Sun time |
| Wind analysis | The lattice Boltzmann wind simulation of the model and its context (urban mode, then indoor mode) with particles, slices, Lawson comfort and facade Cp (ADR 0035 §4) | CFD (as the UI name), Wind sim, Airflow study |
| Analysis grid | Points laid on faces or slices where an analysis computes values (ADR 0035 §2) | Sensor grid, Test points, Mesh (for this) |
| Analysis result | The values an analysis computed on an analysis grid; app data per view, cached outside the document, saved only as a sidecar by *Save results* (ADR 0035 §2) | AnalysisData, Simulation output, Result set |
| Walkthrough | The viewport-render camera mode that walks with gravity, step-up and an eye height of 1600 mm, merged with SketchUp *Walk* / *Look Around* (ADR 0035 §5) | Fly mode, First person (for this), Camwalk |
| Point cloud | Scan points read from LAS / LAZ (later E57) into an octree cache by `ferro-pointcloud`, drawn with EDL, used by fit tools to create elements (ADR 0035 §6) | Scan, Splat (for this), Reality capture (for this) |

Adding a term requires adding it here first.

## 5.2 Types

- `PascalCase` nouns, matching the glossary.
- One concept per type. No "manager", "helper", "util" or "data" suffixes
  (`WallManager`, `GeomUtils` are rejected).
- Error types: one `enum` per module boundary, named `<Area>Error`
  (`GeomError`, `CommandError`).

## 5.3 Functions

Follow Rust API guidelines, plus:

| Pattern | Use for | Example |
|---|---|---|
| `new(...)` | Infallible constructor of a plain value | `Point3::new(x, y, z)` |
| `from_<inputs>(...)` | Constructor that names its inputs; returns `Result` if it can be degenerate | `Line::from_points(a, b) -> Result<Line, GeomError>`, `Arc::from_three_points(..)`, `Plane::from_origin_normal(..)` |
| `<noun>()` | Getter (no `get_` prefix) | `level.elevation()` |
| `set_<noun>(..)` | Setter on a value type (documents mutate only via commands) | `profile.set_plane(..)` |
| `is_<adj>()`, `has_<noun>()` | Boolean queries | `loop_.is_closed()`, `face.has_holes()` |
| `to_<x>()` / `into_<x>()` / `as_<x>()` | Conversions (cost / ownership per Rust conventions) | `plane.to_local(p)` |
| `<verb>ed()` | Returns a modified copy | `curve.reversed()`, `solid.transformed(&t)` |
| `<verb>()` on `&mut self` | Modifies in place | `profile.reverse()` |
| `try_<verb>()` | Only when an infallible `<verb>()` also exists | — |

Units are carried by types (`Length`, `Angle`). When a raw number must appear at
an edge (FFI, MCP JSON, file), the name carries the unit: `height_mm`,
`rotation_deg`.

## 5.4 Algorithms

- Free functions in `algo::<verb>` modules.
- Name: `<verb>_<a>_<b>`, arguments in the **same order as the name**:
  `intersect_line_plane(&line, &plane)`, `distance_point_curve(p, &curve)`.
- Pure: no document, no IO, no global state. Inputs by reference, outputs by
  value.
- Results with several outcomes return a dedicated `enum` (see chapter 2).
- Each algorithm documents: inputs' preconditions, tolerance used, complexity, and
  a reference (paper / book / Revit behaviour) when non-trivial.

## 5.5 Commands and MCP tools

- `verb_noun` snake_case, identical for the Rust `Command::NAME` and the MCP tool:
  `create_level`, `create_rectangle`, `push_pull_face`, `set_parameter`,
  `move_elements`, `delete_elements`.
- Standard verbs only: `create`, `delete`, `move`, `rotate`, `copy`, `mirror`,
  `array`, `set`, `get`, `list`, `join`, `unjoin`, `host`, `classify`, `convert`,
  `import`, `export`, plus geometric verbs (`push_pull`, `offset`, `split`,
  `extrude`, `subtract`: a solid boolean difference, ADR 0007; `unite`: a
  solid boolean union, `unite_forms`; `intersect`: a solid boolean
  intersection, `intersect_forms`). `join` stays the verb and
  `RelationshipKind` of joined elements, never a boolean union. New verbs
  need a glossary entry.
- Verbs and names of the solid tools (ADR 0030 §8, amendment 3): `split` on Forms (three pieces: `split_forms`), `thicken` (move faces together along their normals: `thicken_faces`), `fillet` and `chamfer` on solid edges (`fillet_edges`, `chamfer_edges`); `intersect_faces` imprints intersection lines and is not a boolean (the boolean is `intersect_forms`). Whole names kept from SketchUp, not verbs to reuse: `outer_shell` (keep the outer shell of a union), `follow_me` (sweep a face along a path). No `trim_forms`: Trim is `subtract_forms` with `keep_cutter`. Edge and face clean-up (ADR 0030 amendment 4, accepted 2026-12-03): `soften` (`soften_edges`: adds edges to the body's soft edges), `hide` on edges (`hide_edges`; not the view hide of ADR 0021), `merge` on coplanar faces (`merge_coplanar_faces`, *Clean up*), and `create_faces` (*Make Faces*: faces in closed loops of loose edges).
- Verb of alignment (ADR 0017): `align` (translate elements so a picked
  edge or face lies on a reference plane: `align_elements`).
- Verbs of the change format and design options (ADR 0006): `accept`
  (merge a proposal or a design option into the shared model:
  `accept_design_option`), `apply` (replay a change list: `apply_changes`),
  `diff` (compute a change list between two documents: `diff_documents`).
- Verbs of worksharing (ADR 0020): `synchronize` (pull, rebase and write
  local changes to a central: `synchronize_central`), `reload` (pull only:
  `reload_central`), `relinquish` (give back ownership:
  `relinquish_elements`), `request` (ask an owner for elements:
  `request_elements`), `compact` (fold change sets into a new base:
  `compact_central`).
- Verbs of families (ADR 0013): `load` (bring a family definition into
  the document, or reload it: `load_family`), `place` (create an instance
  of a type at a point: `place_family_instance`).
- Verbs of curves (ADR 0014): `trim` (remove the picked side at cutters:
  `trim_curves`), `extend` (`extend_curves`), `merge` (touching curves into
  one chain, Rhino Join: `merge_curves`; `join` stays a relationship),
  `fillet`, `chamfer`, `blend`, `rebuild`, `divide` (division points along
  curves: `divide_curves`).
- Verb of MEP (ADR 0019): `connect` (join two MEP connectors, or a
  curve end onto a curve or equipment, Revit *Connect Into*:
  `connect_mep`). `regenerate` is used as a command verb only for
  `regenerate_mep_fittings` (re-apply routing preferences at nodes).
  `upgrade` and `downgrade` are used only for fittings (ADR 0019 amendment 4,
  Revit `+` / `−` on a fitting): `upgrade_fitting` makes an elbow a tee,
  `downgrade_fitting` makes a tee an elbow.
- Verbs of scripts (ADR 0005): `run` (start a script: `run_python`),
  `cancel` (stop a running script and roll it back: `cancel_python`).
- Plural noun when the command takes many ids (`delete_elements`).

## 5.6 Parameters and failure codes

- Parameter keys: `ferro.<category>.<name>`, e.g. `ferro.wall.base_offset`.
- Failure codes: `ferro.<area>.<problem>`, e.g. `ferro.geom.short_curve`.
- Both are `snake_case`, stable forever once released.
- `ferro.reference.*` (ADR 0027 §7), for `FaceReference` / `EdgeReference`:
  `ferro.reference.unverified` (warning: matched by fingerprint only),
  `ferro.reference.ambiguous` (warning: candidates tie, listed),
  `ferro.reference.lost` (warning: no candidate, last geometry kept),
  `ferro.reference.invalid` (error: a command named a face or edge that is
  not in the element's current body). Named dimension anchors keep
  `ferro.annotation.dimension_reference_lost`.
- `ferro.solver.*` (ADR 0026 decision 5), for `GeometricConstraint` solves:
  `ferro.solver.unavailable` (no solver injected),
  `ferro.solver.conflicting` (unsatisfied constraints listed, including a
  dropped priority level), `ferro.solver.diverged` (no convergence).
  Under-constrained geometry is not a failure.

## 5.7 Files and modules

- One concept per file, file named after it: `geom/plane.rs`, `topo/half_edge.rs`,
  `algo/intersect.rs`, `model/level.rs`, `ops/transaction.rs`.
- `mod.rs` / `lib.rs` only re-export; no logic.

## 5.8 Tests

- Name: `<behaviour>_<condition>`: `push_pull_face_keeps_normals_outward`,
  `line_from_points_rejects_short_curve`.
- Every algorithm has: a basic case, a degenerate case (zero length, parallel,
  coincident), and a tolerance-edge case.
- Geometry invariants (`Solid::validate`) run after every operation in tests.
- Property-based tests (`proptest`) for core math are encouraged.

## 5.9 Formatting, lint, docs

- `cargo fmt`, `cargo clippy -- -D warnings` must pass (CI enforces).
- Every public item has a doc comment saying **what**, **units**, and **failure
  cases**. Use Revit terms in docs and link the Revit equivalent when useful.
- Code, comments, identifiers and docs are in **English**.

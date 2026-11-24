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
| `TextSizeBasis` | What a text height means: `paper` (printed mm; constant screen size until views have a scale) or `model` (real mm in the model) (ADR 0016) | Size mode, Screen text (as a type) |
| `Leader` | Line from a text or tag to what it points at: end, optional elbow, side (Revit `Leader`) | Callout line, Arrow (as a type) |
| `Arrowhead` | The mark at a leader or dimension line end: `arrow`, `dot`, `tick`, `none` (Revit `LEADER_ARROWHEAD`, dimension tick mark) (ADR 0016) | Terminator, End symbol |
| `TextFacing` / `TextAlign` | How a text faces the viewer: `camera` (upright, screen text) or `plane {x_dir, up}` / which point of the text box is at its origin (Revit Horizontal / Vertical Align) (ADR 0016) | Billboard, Orientation mode, Justification |
| `AnnotationTag` / `AnnotationTagType` | Annotation showing parameters of one tagged element (Revit `IndependentTag`, `RoomTag`; category `AnnotationTags`) / its label keys, frame and text settings (ADR 0016) | Tag (alone, for this: Tag is the user visibility tag of D-74), Label (for this), Marker |
| `TagLabelPart` / `TagFrame` | One value of a tag label: a key (`name`, `type_name` or a parameter key) with prefix and suffix / the frame around the label: `none`, `box`, `circle`, `ellipse` (ADR 0016) | Label field, Border |
| `WorkPlane` | Active sketch plane | Sketch plane, Drawing plane |
| `DrawPlane` | A tool's transient plane for the current pick: inferred per cursor move from snaps, locks and earlier picks, or taken from a `WorkPlane`; app state, never stored (ADR 0012) | Sketch plane (for this), Temp plane, Construction plane (for this) |
| `DrawingMethod` | One way a tool gathers picks (Revit line, 3 points, 2 diagonal points…), cycled by Tab; every method of a tool ends in that tool's commands; key `<tool>.<method>` (ADR 0012) | Draw mode, Tool mode, Input mode, Sub-tool |
| Planar mode | A region method's state once 3 non-collinear picks fix its `DrawPlane`; later picks project onto it (ADR 0012) | Coplanar mode, Flat mode, Plane lock (for this) |
| Finish button | The ✓ drawn by the cursor that finishes a chain or multi-pick method, like double-click or empty Enter (ADR 0012) | Check button, Confirm button, Done button |
| `Form` | Geometry edited directly (geometry source `Direct`); any category, e.g. a free-form wall | Mass (for this; `Masses` is a category a Form may take, ADR 0015), Group, Blob, Mesh element |
| `ProjectUnits` | How quantities are shown and typed in a project (display only) | Units settings, Display settings |
| `SiteLocation` | The project's place on Earth: latitude, longitude, elevation, UTC offset, weather file | Location (that is an element's placement), Geo |
| `GeometrySource` | Where an element's geometry comes from: `Parametric` (generated from parameters) or `Direct` | Mode, Kind, Origin (for this) |
| `Profile` | Outer loop + holes | Shape, Outline, Polygon (for this) |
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
| `BeamUsage` | What a framing member does: `beam` (later `brace`; Revit `StructuralType`) | Framing type, Member kind |
| z / y justification | Where a beam's section sits on its curve: `top`, `center`, `bottom` / `left`, `center`, `right` (Revit z- / y-justification) | Alignment, Offset mode, Anchor |
| `GridExtent` | A grid's vertical extent: bottom and top elevations | Grid range, Grid height |
| `Opening` | Door or window hosted by a wall: a `FamilyInstance` of `Doors` / `Windows` with a host cut (ADR 0013 §8). From ADR 0015 wave C the `Opening` body holds only host openings (wall, floor, roof, ceiling, shaft openings) | Hole, Cutout, Insert (as a type) |
| `LocationLine` | Which line of a wall its curve follows | Justification, Alignment |
| `WallJoin` (`join_start` / `join_end`) | Join state of a wall end: `auto` (joins walls it meets) or `disallow` (stays square; Revit Allow / Disallow Join) | Join mode, Join flag, Cleanup |
| Join order | Which element of a `join` row wins: the first (it runs through a wall corner, it keeps the overlap of a geometry join); *Switch Join Order* reverses the row (`set_relationship`, `reverse`) | Join priority, Winner (as a field) |
| Ferro Link | Local protocol for agents to drive the open app | Bridge, Socket API |
| `Plugin` | A folder in `~/.ferro/plugins/` with a `PluginManifest` and Python code on the SDK; runs with the user's rights (ADR 0009) | Add-in, Addon, Extension, Package (for this) |
| `PluginManifest` | A plugin's `plugin.json`: id, name, version, author, description and its `PluginCommand`s | Descriptor, Plugin config, Package file |
| `PluginCommand` | An entry a plugin adds to the palette, the Plugins menu, the left panel and the keymap; runs Python as one script run (it is not a `Command`: the tools the script calls are) | Plugin action, Button (as a type), Macro |
| Proposal | Agent changes awaiting the user's accept / reject | Draft, Suggestion (for this) |
| Pin / `pinned` | An element's flag that keeps it in place (Revit `Element.Pinned`, ADR 0008): a pinned element cannot be moved or deleted (`ferro.model.pinned`), every other edit stays allowed; verbs *pin* / *unpin*, command `set_pinned` | Lock (as a type, field or command), Freeze, Protect (for this) |
| `Phase` | A construction stage (Revit `Phase`), an element of category `Phases`; ordered | Stage, Period (for this) |
| `PhaseStatus` | Status of an element in a view's phase: existing, new, demolished, temporary, future, past (derived, never stored) | RenovationState, Lifecycle |
| `RenovationStatus` | Simple-mode choice existing / demolish / new, mapped to the first and last phase (ArchiCAD renovation status) | Phase type, Status (alone) |
| `PhaseQuantities` | Volumes and areas per category split by `PhaseStatus` in one phase | Phase schedule, Demolition list |
| `Relationship` | A row of the document's relationship table: a `Uid`, a `RelationshipKind` and the linked elements in kind order (ADR 0004 §5) | Link, Association, Connection (alone), Constraint |
| `RelationshipKind` | `join`, `cut`, `host`, `attach`, `bounds`, `connect`, `aggregate`, `drive` (a `ModelCurve` drives an element's curve, ADR 0014 §6) | RelationType, LinkType |
| `View` (`View3D`, `PlanView`, `SectionView`) | An element of category `Views` (Revit `View`, `OST_Views`, D-33): camera, cut, display style, hidden elements / tags, phase and phase filter; `ViewType` says which kind | Viewport, Camera (as an element), Scene (for this), Sheet |
| `ViewCamera` | A view's eye, target, up direction, projection (perspective / parallel) and vertical field of view | Viewpoint, Eye (as a type) |
| `SectionPlane` / `SectionBox` | A plane cutting a view (a point and the normal of the side cut away) / a 3D view's box limiting what is drawn (Revit *Section Box*) | Clip plane, Cutting plane (as a type), Crop box (for this) |
| `ViewRange` | A plan view's top, cut height, bottom and view depth as offsets from its level (Revit *View Range*) | Cut settings, Plan range |
| `DisplayStyle` | How a view draws: shaded, X-ray, wireframe, hidden line (Revit `DisplayStyle`); presentation styles are `RenderStyle` (D-49) | Visual style, Render mode, Shading mode |
| `PhaseFilter` / `PhaseGraphics` | A view's choice of which `PhaseStatus` values are shown and how (Revit *Phase Filter*: show all, show complete, show new…) / normal, overridden (status graphics) or hidden | Phase view mode, Phase visibility mode |
| `OptionSet` | A set of mutually exclusive design alternatives (Revit *Option Set*), an element of category `DesignOptions`; ordered | Option group, Variant set |
| `DesignOption` | One alternative of an `OptionSet` (Revit `DesignOption`): an **option layer** over the shared model; hosted by its set; one open option per set is primary | Variant, Alternative (as a type), Branch |
| Option layer | The list of `Change`s a `DesignOption` holds (add elements, remove shared elements, override properties); always qualified ("option layer"), never "layer" alone | Overlay, Patch, Delta |
| `OptionStatus` | `open` / `accepted` (merged into the shared model) / `archived` (another option of the set was accepted; kept) | Option state, Lifecycle |
| `Combination` | One design option per option set, primary by default (ArchiCAD design option combination); what a view shows | Configuration, Scenario, Variant |
| `Change` | One edit in the change format (M5-26): set or remove the value at a uid-keyed JSON-pointer path | Patch, Delta, Diff (for one edit) |
| `Kernel` | The B-rep library behind Ferro's seam (booleans, later blends and curved geometry): a trait in `ferro_core::algo`, implemented by `ferro-kernel` on solidcore (ADR 0007) | Engine, Backend, Modeler, CAD core |
| `BooleanOp` | Which boolean a `Kernel` computes: `union`, `difference`, `intersection`; a value, not a `Command` | BooleanType, CsgOp, Operation |
| Void | A Form of category `Forms` that is the cutter of a `cut` relationship (Revit *void form*): derived from the relationship table, drawn faint, not exported as an element (M5-5.3) | Negative, Hole (as a type), Opening (for this), Cutter (as a category) |
| `cut_body` | A Form's derived body after its `cut` relationships (its drawn `body` stays the source); `None` when uncut | Result body, Display body, Final body |
| `DisplayScene` / `DrawRecord` | Display data derived from a `Document` snapshot (`ferro-scene`, ADR 0004 §6) / what to draw for one element; never saved | Scene (alone, as a type), Render model, Node |
| Ribbon | The tabbed command band at the top of the app (Revit ribbon), with a contextual *Modify \| <Category>* tab (ADR 0010) | Toolbar (for this), Menu bar, Command bar |
| Tool Strip | The vertical icon column of drawing and modify tools left of the viewport (SketchUp tool palette, ADR 0010) | Toolbox, Tool palette, Sidebar |
| Dock / dock panel | The app's rearrangeable panel layout (`egui_dock`) / one panel in it: Viewport, Properties, Type, Project Browser, Materials, AI Console, Messages (ADR 0010) | Pane, Widget, Window (for a docked panel) |
| Project Browser | The dock panel listing project, levels, views, phases, design options and tags (Revit Project Browser) | Outliner, Tree view, Navigator |
| View tab | A tab above the viewport for an open View, as in Revit document tabs; clicking it shows that view, × closes it (app state, not saved; ADR 0010 amendment) | Document tab, Viewport tab |
| View Cube | The clickable cube at the viewport's top right that turns the camera to standard views and holds the orbit settings (Revit ViewCube) | Nav cube, Gizmo, Orientation widget |
| `OrbitStyle` | How mouse buttons orbit / pan the camera: `revit` or `sketchup` (an app setting) | Navigation mode, Camera mode |
| Theme | The app's brand colours for light and dark mode, split 60 background / 30 primary (TaD Sage) / 10 accent (rust); source `brand/tokens.json`, code `ferro-app/src/theme` (ADR 0011) | Skin, Colour scheme, Style (for this), Palette (for this) |
| Start screen | The page the app opens on: new from template, open, recent projects (Revit Home, SketchUp Welcome) | Splash, Launcher, Dashboard |
| Project template | A named recipe of commands that seeds a new `Document` (levels, types, settings) | Preset, Starter, Template file (for this) |
| Edit handle | A screen-space control drawn on a selected element: the handle button that opens the radial menu, or a drag grip that runs a command on release (ArchiCAD pet palette, Revit grips) | Gizmo, Widget, Manipulator, Control point (for this) |
| Type editing | The app state entered by double-clicking a typed element: its `FamilyType` is edited, its instances highlighted, everything else ghosted (Revit Edit Type) | Type mode, Family mode, Isolate (for this) |
| AI Console | The terminal-styled dock panel for chatting with an agent (replaces the AI chat window) | Chat window, Terminal (alone), Assistant panel |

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
- Verb of alignment (ADR 0017): `align` (translate elements so a picked
  edge or face lies on a reference plane: `align_elements`).
- Verbs of the change format and design options (ADR 0006): `accept`
  (merge a proposal or a design option into the shared model:
  `accept_design_option`), `apply` (replay a change list: `apply_changes`),
  `diff` (compute a change list between two documents: `diff_documents`).
- Verbs of families (ADR 0013): `load` (bring a family definition into
  the document, or reload it: `load_family`), `place` (create an instance
  of a type at a point: `place_family_instance`).
- Verbs of curves (ADR 0014): `trim` (remove the picked side at cutters:
  `trim_curves`), `extend` (`extend_curves`), `merge` (touching curves into
  one chain, Rhino Join: `merge_curves`; `join` stays a relationship),
  `fillet`, `chamfer`, `blend`, `rebuild`, `divide` (reference points along
  curves: `divide_curves`).
- Verbs of scripts (ADR 0005): `run` (start a script: `run_python`),
  `cancel` (stop a running script and roll it back: `cancel_python`).
- Plural noun when the command takes many ids (`delete_elements`).

## 5.6 Parameters and failure codes

- Parameter keys: `ferro.<category>.<name>`, e.g. `ferro.wall.base_offset`.
- Failure codes: `ferro.<area>.<problem>`, e.g. `ferro.geom.short_curve`.
- Both are `snake_case`, stable forever once released.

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

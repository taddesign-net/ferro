# Revit element catalog

Every Revit element, how Revit creates it, and how Ferro creates it in free 3D.
Principle: clone each Revit element and its Revit creation methods, then add
SketchUp-style free methods where every point snaps in 3D. Status at commit `6c59d8f`.

Legend:
- **Sys/Load:** S system · L loadable (`.ffa`, D-43) · IP in-place (a `Form`) · Ad adaptive.
- **Core:** **Y** category + body exist · **C** category only (a `Form` can be classified into it) · **N** missing: spec change / ADR first.
- **Cmd:** existing command (= MCP tool) or `—`. Proposed names: [§ Gaps](#gaps-spec-or-adr-before-code).
- **Pri:** P0 must · P1 next · P2 niche/later.
- **Methods:** numbered in Tab order. Method 1 or the method marked *Revit* is the Revit-classic way, always available.

## Free 3D drawing grammar

Shared by every drawing tool. Builds on D-60 (inference, typed values) and D-72
(tool state machine). Spec: [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md),
which wins where this table is shorter; its §9 / §10 fix the wall and floor
Tab order. Rows below list only element-specific methods.

| Input | Meaning |
|---|---|
| Click | A 3D point from inference (D-60 order; datums snap too). No fixed `WorkPlane` needed: an inferred `DrawPlane` (ADR 0012 §3). |
| Shift (hold) | Lock the inferred direction (axis, parallel, perpendicular, or face plane). |
| ← → ↑ / ↓ | Lock red / green / blue axis; ↓ parallel/perpendicular to the last edge. |
| Typing (VCB) | At any time, no focus: `3000`, `a,b`, `*n` / `/n` array, `<45` angle, `[x,y,z]` absolute, `<dx,dy,dz>` relative, named field `h=3000`. Enter applies. |
| ✓ by cursor / double-click / click first point / Enter on empty VCB | Finish. Region elements **auto-close** the loop. |
| Tab | Next method of the tool. Picked points are kept when the next method can use them. |
| Ctrl / Alt | Variant (from centre, symmetric, copy) / flip side (location line, exterior face, extrusion direction). Today Alt + click is viewport navigation (`ui/viewport.rs`); using Alt as a tool modifier must not break that. |
| Esc / Backspace | Cancel tool / undo last pick (D-72). |
| Elevation inferred | `level` = highest `Level` at or below the lowest picked Z; `offset` = Z − level elevation. Top = next level up when height ≥ level-to-level height − tol, else unconnected. |
| Host inferred | Face under the first click: wall face → wall-hosted; floor/roof/ceiling face → face-hosted; `Form` face → work-plane face; empty → inferred level. |
| Planar mode | After 3 non-collinear points of a region, the plane is fixed; later picks project onto it (translucent preview). Non-planar → fit plane or warn with a `Failure`, never silent. |
| Curves | Every sketch method uses the curve toolset in [rhino-curves.md](rhino-curves.md); planar results become host boundaries, non-planar ones become paths. |

## Architecture

### Walls and wall-hosted

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Basic wall | OST_Walls | S | Line, Rect, Polygon, Circle, arcs (start-end-radius, centre-ends, tangent, fillet), Pick Lines, Pick Faces; Height/Depth, Location Line, Chain, Offset; Edit Profile; Attach Top/Base | 1 *Revit* chain (base Z from 1st point, height from type or `h=`) · 2 free vertical: points on any 3D plane, base follows sloped ground · 3 three points: length then height (Alt: height first) · 4 two diagonal points (vertical rectangle) · 5 rect/polygon/circle/arc loop · 6 pick edges/curves · 7 pick face. Top snapped to a level → top constraint = that level. `t=` location offset | Y · create_wall, create_walls, create_arc_wall, set_wall, set_wall_height | P0 |
| Stacked wall | OST_Walls | S | As basic wall, Stacked type | As basic wall; type defines stack | N | P2 |
| Curtain wall | OST_Walls | S | As wall with Curtain type; grid layout from type; Automatically Embed | As basic wall + pick face | N | P1 |
| Curtain system | OST_CurtaSystem | S | By Face: pick faces, Create System | 1 pick faces (multi, ✓) · 2 loop on a face | N | P2 |
| Curtain grid | OST_CurtainGrids* | S | All / One Segment / All Except Picked; snaps mid, thirds, levels, grids | Click panel face (mid, thirds, level, grid, typed distance) · Tab all / one / all-except · Shift U↔V · `*n` divide | N | P1 |
| Mullion | OST_CurtainWallMullions | S (profile L) | Grid Line / Segment / All Grid Lines | Tab segment / line / all empty · click or window grid edges | N | P1 |
| Curtain panel | OST_CurtainWallPanels | S/L | Tab-select panel, swap type | Click panel, swap type; door/window panel drops in | N | P1 |
| Wall sweep / reveal | OST_Cornices / OST_Reveals | S (profile L) | Pick wall face, horizontal/vertical | Click wall face · Shift horizontal↔vertical · `h=` · chain across walls | N | P2 |
| Wall opening | OST_SWallRectOpening | S | Pick wall, rectangle in elevation | 1 two diagonal points on wall face · 2 `w,h` then sill point | N (`OpeningKind` door/window only) | P1 |
| Door | OST_Doors | L | Click on wall (plan/elev/3D); Space flips; Tag on Placement | 1 *Revit* hover wall face, click; temp dims, type `500` from corner · 2 two points on face (w × h) · 3 centred between walls (Ctrl). Space hand, Alt swing | Y · create_opening, set_opening | P0 |
| Window | OST_Windows | L | As door; Sill Height; wall or roof host | As door + `s=900` sill · Tab single / array along wall (`*n`) | Y · create_opening, set_opening | P0 |

### Floors, ceilings, roofs, openings

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Floor | OST_Floors | S | Sketch boundary (Line/Rect/Polygon/Circle/Arcs/Pick Lines/Pick Walls), Slope Arrow, Span Direction; Floor by Face; Modify Sub Elements | 1 **point-to-point 3D**, auto-close; equal Z → flat at that Z (level + offset); else plane fit → slope · 2 pick walls: click inside bounded area (Alt core↔finish) · 3 rect / polygon / circle · 4 pick face · 5 pick edges. First point on a wall top → floor top at that Z | Y · create_floor, set_floor (`slope`), create_floor_type | P0 |
| Slab edge | OST_EdgeSlab | S (profile L) | Pick floor/roof edges | Click edges, Shift-click chain · Tab top / bottom / edge | N | P2 |
| Ceiling | OST_Ceilings | S | Automatic (click in room) / Sketch; Slope arrow | 1 click room (`h=2700` from level) · 2 point-to-point 3D · 3 rect · 4 pick face | Y · create_ceiling, set_ceiling, create_ceiling_type, set_ceiling_type | P1 |
| Roof by footprint | OST_Roofs | S | Sketch footprint or Pick Walls; slope per edge, Overhang, slope arrow | 1 pick walls (one click takes the chain; `o=600`, `s=30°` or `1:2`) · 2 point-to-point 3D footprint (Z = eave, snap wall top) · 3 rect. Edge glyph toggles slope/gable; Tab presets hip / gable / mono / flat | Y (convex footprints) · create_roof, set_roof, create_roof_type, set_roof_type | P0 |
| Roof by extrusion | OST_Roofs | S | Work plane, open profile, extrusion start/end | 1 open profile on any vertical plane, push depth (VCB) · 2 two eave points + ridge point | Y · create_roof (`profile`), set_roof | P1 |
| Roof by face | OST_Roofs | S | Pick mass/generic faces | Pick faces, ✓ | C | P2 |
| Roof soffit / fascia / gutter | OST_RoofSoffit / OST_Fascia / OST_Gutter | S (profile L) | Sketch or pick roof edges / walls | Soffit: roof edge + wall face auto-fill, or loop · fascia/gutter: click edges, chain; Alt flips profile | N | P2 |
| Shaft opening | OST_ShaftOpening | S | Sketch in plan, base/top constraints | 1 rect/polygon on floor face, height to next level or VCB · 2 three-point box · 3 pick existing edge, extend | N | P1 |
| Vertical / by-face opening | OST_FloorOpening, OST_RoofOpening, OST_CeilingOpening | S | Vertical / By Face sketch | Loop on host face · Tab vertical ↔ normal-to-face | N | P1 |
| Dormer opening | OST_RoofOpening | S | Pick roof then bounding elements | Click roof then bounding elements, or loop on roof face | N | P2 |

### Circulation

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Stair by component | OST_Stairs (+ Runs, Landings, StringerCarriage) | S | Run (Straight, Full-Step / Centre-Ends Spiral, L/U Winder, Sketch), Landing, Support; Automatic Landing | 1 **bottom → top in 3D**: ΔZ gives rise and riser count, vector gives direction · 2 straight run, live riser count, auto landing per segment · 3 L / U / winder presets · 4 spiral (centre, radius, angle; helix path) · 5 sketch boundary + risers. `n=18`, `w=1200` | Y · create_stair, set_stair, create_stair_type | P1 |
| Stair by sketch | OST_Stairs | S | Boundary / Riser / Path sketch | Method 5 above | C | P2 |
| Railing | OST_StairsRailing (+ TopRail, HandRail, Baluster) | S | Sketch Path / Place on Stair/Ramp; Pick New Host | 1 point-to-point 3D path, follows slopes · 2 click stair / ramp / slab edge · 3 pick edge chain. Alt inside↔outside. Balusters = divide + array along curve | Y · create_railing, set_railing, create_railing_type | P1 |
| Ramp | OST_Ramps | S | Run / Boundary / Riser sketch | 1 bottom → top in 3D, length from max slope, warn if exceeded · 2 run with auto landings · 3 sketch | N | P2 |

### Loadable families

Revit rule for all: load family, Place on host, Space flips/rotates, Vertical Face / Face / Work Plane hosting. Ferro: click on any face, host and level from the click; Space rotates 90°, typed angle; Tab free / along wall (back snaps to wall) / array (`*n`). Library: [../families/README.md](../families/README.md).

| Element | OST | S/L | Ferro specifics | Core · Cmd | Pri |
|---|---|---|---|---|---|
| Furniture | OST_Furniture | L | Common rule | C | P0 |
| Furniture system | OST_FurnitureSystems | L | Common rule | N | P2 |
| Casework | OST_Casework | L | Along wall by default; `*n` fills a typed run length | N | P1 |
| Plumbing fixture / equipment | OST_PlumbingFixtures / OST_PlumbingEquipment | L | Host inferred: wall vs floor | N | P1 |
| Mechanical, lighting, electrical, specialty equipment | OST_MechanicalEquipment, OST_LightingFixtures, OST_ElectricalFixtures, OST_ElectricalEquipment, OST_SpecialityEquipment | L | Ceiling hover hosts on ceiling; MEP families carry connectors ([§ MEP](#mep)) | N | P2 |
| Entourage, planting, signage, food service, medical, AV, vertical circulation | OST_Entourage, OST_Planting, OST_Signage, OST_FoodServiceEquipment, OST_MedicalEquipment, OST_AudioVisualDevices, OST_VerticalCirculation | L | Common rule | N | P2 |
| Generic model | OST_GenericModel | L/IP/Ad | Common rule; a `Form` classified `GenericModels` works today | C · set_category | P0 |

### Spatial

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Room | OST_Rooms (+ OST_RoomSeparationLines) | S | Click inside bounded region; Place All; separators | 1 click inside walls · 2 all rooms on level (Ctrl) · 3 point-to-point boundary (draws separator). Level from click Z, upper limit next level | Y · create_room, set_room, create_room_separation_lines | P1 |
| Area | OST_Areas (+ OST_AreaSchemeLines) | S | Area plan, boundary (Apply Area Rules), click | As room in an area-plan view · Tab click / boundary | N | P2 |
| Space (MEP) | OST_MEPSpaces | S | Click, or from linked rooms | As room | N | P2 |

## Structure

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Architectural column | OST_Columns | L | Place in plan, Height/Depth, rotate after | 1 *Revit* click: base inferred level, top next level · 2 two points vertical (base, top) · 3 at grid intersections (window). Space rotates 90° | Y · create_column, set_column, create_column_type, set_column_type | P0 |
| Structural column | OST_StructuralColumns | L | Vertical (single, At Grids, At Columns) / Slanted (2 clicks, levels + offsets) | 1 single click · 2 slanted: 2 points in 3D, `<angle` · 3 at grids (window) · 4 inside architectural column | Y · create_column (`category`), set_column, create_column_type, set_column_type | P1 |
| Beam | OST_StructuralFraming | L | Line / Arc / Pick Lines / On Grids; 3D Snapping, Chain | 1 two points in 3D (slope follows points) · 2 chain · 3 on grids (window) · 4 pick edges · 5 arc / any curve. Alt z-justification, Ctrl rotate section | Y · create_beam, set_beam, create_beam_type, set_beam_type | P1 |
| Brace | OST_StructuralFraming | L | Two points, start/end levels | Two points in 3D · Tab single / X pair / chevron | N | P2 |
| Beam system | OST_StructuralFramingSystem | S | Automatic (click bounding beam) / Sketch; layout rule | 1 click inside beam-bounded bay · 2 loop. Typed spacing; direction from clicked edge | N | P2 |
| Truss | OST_StructuralTruss | L | Two points, attach chords | Span 2 points, then height (VCB or 3rd click) · Tab top / bottom bearing | N | P2 |
| Isolated foundation | OST_StructuralFoundation | L | Click, At Grids, At Columns | 1 click under column · 2 window over columns · 3 at grids | Y · create_foundation (`kind: isolated`), set_foundation, create_foundation_type, set_foundation_type | P1 |
| Wall foundation | OST_StructuralFoundation | S | Pick walls | Click walls, chain | Y · create_foundation (`kind: wall`), set_foundation | P1 |
| Foundation slab | OST_StructuralFoundation | S | Structural floor sketch | As floor | Y · create_foundation (`kind: slab`), set_foundation | P1 |
| Rebar, area/path reinforcement, fabric | OST_Rebar, OST_AreaRein, OST_PathRein, OST_FabricAreas | S/L | Host face, sketch or shape | Out of scope; reserved name only | N | P2 |

## Site

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Toposolid | OST_Toposolid | S | Sketch, import CAD/points, sub-elements, Subdivide, Excavate, Graded Region | 1 point-to-point 3D boundary, points keep Z (surface from the start) · 2 click interior points (`z=`) · 3 import points/CAD (ferro-io) · 4 subdivide: loop drapes on surface · 5 excavate: pick elements | N | P1 |
| Topography (legacy), building pad | OST_Topography, OST_BuildingPad | S | Points / import; pad; subregion | Imported as toposolid | N | P2 |
| Site / parking component | OST_Site, OST_Parking | L | Hosted on topography | Click terrain, Z drapes · Tab single / array along edge (`*n`) | N | P2 |
| Roads, hardscape | OST_Roads, OST_Hardscape | L/S | Loadable families or subdivisions | Point-to-point draped loop | N | P2 |
| Property line | OST_SiteProperty | S | Sketch / distances and bearings | 1 points · 2 typed bearings table | N | P2 |
| Project base / survey point | OST_ProjectBasePoint, OST_SharedBasePoint | S | Always present; move / Specify Coordinates | Via site location | partial · set_site_location | P1 |

## Datums and annotation

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Level | OST_Levels | S | Line or Pick Lines in elevation/section; Make Plan View, Offset | 1 click any 3D point → elevation = Z · 2 typed elevation · 3 offset from picked level (`+3000`, `*n`) · 4 pick face. Plan view made by default, Ctrl skips | Y · create_level, set_level_elevation | P0 |
| Grid | OST_Grids | S | Line, Arc, Pick Lines, Multi-Segment | 1 two points (projected to plan) · 2 arc 3 points · 3 multi-segment · 4 pick edge · 5 array: pick grid, `*n` + spacing. Auto names 1,2,3 / A,B,C; extent lowest→highest level | Y · create_grid, set_grid | P0 |
| Reference plane | OST_CLines | S | Line / Pick Lines in work plane | 1 two points + view direction · 2 three points (3D plane) · 3 pick face (Alt offset) · 4 point + axis key normal | Y · create_reference_plane, set_reference_plane | P1 |
| Dimension | OST_Dimensions | — | Aligned, Linear, Angular, Radial, Diameter, Arc Length; Entire Walls; temp → permanent | Tab aligned / linear / angular / radial / arc · click refs, then line · whole-wall pick includes openings · 3D dims on inferred plane (ADR 0003) | N | P1 |
| Spot elevation / coordinate / slope | OST_SpotElevations, OST_SpotCoordinates, OST_SpotSlopes | — | Click face/edge | Click point; value from Z / XY | N | P2 |
| Tags | OST_WallTags, OST_DoorTags, OST_WindowTags, OST_RoomTags, OST_MultiCategoryTags, OST_MaterialTags, OST_KeynoteTags | L | By Category, Tag All, on placement | Hover + click · Ctrl Tag All in view | N | P1 |
| Text note | OST_TextNotes | — | Click or box, leaders | Click and type; drag for box | N | P2 |
| Detail line / item / region | OST_Lines, OST_DetailComponents, OST_InsulationLines | S/L | Sketch tools; Repeating Detail, Insulation (2 points); Filled/Masking Region | Curve toolset view-locked · 2 points for repeating · loop as floor | N | P2 |
| Section / elevation / callout | OST_Sections, OST_Elev, OST_Callouts | — | Section 2 points + depth; elevation marker; callout rect | Section 2 points then depth (VCB) · Tab building / wall section. Section tool exists (cuts views) | partial · create_view | P1 |
| Scope box | OST_VolumeOfInterest | — | Two points in plan + height | Three-point box | N | P2 |
| Revision cloud, matchline | OST_RevisionClouds, OST_Matchline | — | Sketch / pick | — | N | P2 |

## Massing and generic

| Element | OST | S/L | Revit creation | Ferro free-3D methods | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| In-place family / mass | any / OST_Mass | IP | Model In-Place: Extrusion, Blend, Revolve, Sweep, Swept Blend, Void; Create Form | A `Form` (D-12) + set_category; all SketchUp tools | Y · create_box, push_pull_face, set_category, … | P0 |
| Conceptual mass | OST_Mass | L/IP | Create Form from profiles/points, Divide Surface, adaptive | `Form` + loft / sweep / revolve ([rhino-curves.md](rhino-curves.md) §4) | partial (`Forms` → OST_Mass collides with real masses) | P1 |
| Mass floor | OST_MassFloor | S | Tick levels, then Floor by Face | Select `Form`, click levels to slice (Ctrl all), then floor pick face | N | P1 |
| Adaptive component | OST_GenericModel | Ad | Place points 1..n on faces/lines; repeater | Click n 3D points in order · Tab single / array along divided curve | N | P2 |
| Model line | OST_Lines | S | Line, Rect, Polygon, Circle, Arcs, Spline, Ellipse, Pick Lines on work plane | Full curve toolset in 3D, no fixed plane | partial (Line tool makes `Form` edges) | P0 |
| Model text | OST_GenericModel | S | Type text, place on work plane | Click face; Shift baseline direction; `d=` depth | N | P2 |
| Group | OST_IOSModelGroups, OST_IOSDetailGroups | S | Create from selection, place, edit | Conflicts with D-71 (no group concept; Form types instead): resolve in ADR | N | P2 |
| Assembly / part | OST_Assemblies, OST_Parts | S | From selection / split layered element | Parts: divide by drawing a 3D curve on the face | N | P2 |

## MEP

Spec: [ADR 0019](../decisions/0019-mep-connectors-systems-pipes-ducts.md). MEP curves share one body (`MepCurve`) and the methods of ADR 0019 §12 in Tab order: 1 *Revit* plan run at offset (`o=` mid-run adds a riser) · 2 point to point 3D (picks keep Z; ↑ riser) · 3 from connector (`+` glyph; size, elevation, system inherited) · 4 connect into (route ends on a picked connector or curve; Tab flips the jog) · 5 pick lines · 6 parallel runs (`*n`, spacing). VCB `d=`, `w=,h=`, `o=`, `s=1%`, `t=`. Fittings are placed automatically by the type's routing preferences (elbow, tee / tap, cross, transition, union, cap); the preview shows them. Every element can be frozen (`Direct`) and edited by hand; frozen curves keep their connectors.

| Element | OST | S/L | Revit creation | Ferro free-3D methods (Tab order) | Core · Cmd | Pri |
|---|---|---|---|---|---|---|
| Pipe | OST_PipeCurves | S | Pipe tool: plan / section, Middle Elevation, slope up / down, Inherit Elevation / Size, Tag on Placement, Justification; drag from connector; Connect Into | ADR 0019 §12 methods 1–6; `s=` slope applied along the run | N · create_pipe, set_pipe, create_pipe_type, set_pipe_type | P1 |
| Duct | OST_DuctCurves | S | Duct tool (round / rectangular / oval types), offset, justification, drag from connector | §12 methods 1–6; Ctrl rolls a rectangular section | N · create_duct, set_duct, create_duct_type, set_duct_type | P1 |
| Cable tray | OST_CableTray | S | Cable Tray tool (with / without fittings), offset, justification | §12 methods 1–6 | N · create_cable_tray, set_cable_tray, create_cable_tray_type | P2 |
| Conduit | OST_Conduit | S | Conduit tool, Parallel Conduits | §12 methods 1–6 (6 = Parallel Conduits) | N · create_conduit, set_conduit, create_conduit_type | P2 |
| Flex pipe / flex duct | OST_FlexPipeCurves, OST_FlexDuctCurves | S | Spline through points; from connector | 1 spline through 3D picks · 2 from connector · 3 pick a model curve | N · create_flex_pipe, create_flex_duct (+ set_…) | P2 |
| Pipe / duct / tray / conduit fitting | OST_PipeFitting, OST_DuctFitting, OST_CableTrayFitting, OST_ConduitFitting | L | Placed by routing preferences; manual place; `+` / `−` upgrade elbow ↔ tee; Cap Open Ends | Automatic (ADR 0019 §7.5) · manual: common rule, snaps onto open connectors · `+` / `−` glyphs | N · place_family_instance, regenerate_mep_fittings, create_mep_caps | P1 |
| Pipe / duct accessory | OST_PipeAccessory, OST_DuctAccessory | L | Click on a pipe / duct: splits and connects inline | Hover a curve: snaps into it, curve splits, both halves connect · common rule elsewhere | N · place_family_instance (`connect`) | P1 |
| Air terminal | OST_DuctTerminal | L | Place on ceiling / face, or on a duct face | Ceiling hover hosts on ceiling · on a duct face connects to it | N · place_family_instance (`connect`) | P1 |
| Sprinkler | OST_Sprinklers | L | Place on ceiling / face, connect to pipe | Ceiling hover · then pipe from connector (method 3) | N · place_family_instance | P2 |
| Mechanical equipment, plumbing fixture / equipment, electrical equipment / fixture, lighting fixture | OST_MechanicalEquipment, OST_PlumbingFixtures, OST_PlumbingEquipment, OST_ElectricalEquipment, OST_ElectricalFixtures, OST_LightingFixtures | L | Place family; connectors drawn as `+` glyphs to start pipes / ducts | Common loadable rule; `+` glyph starts method 3 | N · place_family_instance | P1 |
| Connect | — | — | Connect Into, drag end onto connector, Disconnect | Drag a curve end onto a connector or curve body · Disconnect = delete the connection row | N · connect_mep, delete_relationship | P1 |
| Piping / duct / electrical system | OST_PipingSystem, OST_DuctSystem, OST_ElectricalCircuit | — | Create System from selection, System Browser, Select Equipment, Edit System | Select terminals / fixtures → Create System; System Browser panel; members derived by connectivity | N · create_mep_system, set_mep_system, create_mep_system_type | P1 |
| Insulation / lining | OST_PipeInsulations, OST_DuctInsulations, OST_DuctLinings | — | Add Insulation / Lining to selection | Properties: thickness and material on the curve or type (parameters, no element) | N · set_pipe, set_duct (`insulation`, `lining`) | P2 |
| Generate Layout, placeholders, fabrication parts, wires / circuits, sizing | OST_DuctCurvesPlaceholder, OST_PipeCurvesPlaceholder, OST_FabricationParts, OST_Wire, OST_ElectricalCircuit | — | Routing solutions, Duct / Pipe Sizing, panel circuits | Out of scope: each needs its own ADR (ADR 0019 §1) | N | P2 |

## Collaboration (worksharing)

Spec: [ADR 0020](../decisions/0020-worksharing.md); tasks M7-15. These are
Revit's *Collaborate* tab tools, not drawn elements: "Ferro method" is the
click path; phase = ADR 0020 §1. Display controls sit in the View Control
Bar ([ADR 0021](../decisions/0021-view-control-bar.md) §7).

| Revit tool / concept | Revit API | Revit behaviour | Ferro | Core · Cmd | Phase · Pri |
|---|---|---|---|---|---|
| Worksets (user-created) | `Workset`, `WorksetTable` (no OST category) | Worksets dialog: New, Rename, Delete (move elements), Visible in all views; first open enables worksharing with Workset1 + Shared Levels and Grids | Same dialog; *Enable worksharing* = one transaction; category `worksets` | N · create_workset, set_workset, delete_workset | 1 · P1 |
| View / family / standards worksets | `WorksetKind` | One per view, per loaded family, per settings kind; automatic | Derived from category and scope (`workset_of`), never stored | N · list_worksets | 1 · P1 |
| Element workset | `ELEM_PARTITION_PARAM` | Properties › Workset | Properties › Workset combo; multi-select | N · set_element_workset | 1 · P1 |
| Active workset | status bar | New elements go to it | Picker 16 at the right of the View Control Bar (ADR 0021 §1); session writes it into creating commands | N · (app state) | 1 · P1 |
| V/G › Worksets | view setting | Use Global Setting / Shown / Hidden per view | View `workset_visibility` | N · set_view | 1 · P1 |
| Open / close worksets | `WorksetConfiguration` | Closed = not loaded | Per local copy, hidden everywhere | N · (local) | 1 · P2 |
| Worksharing Display | `WorksharingDisplayMode` | Off, Checkout Status, Owners, Model Updates, Worksets | View `worksharing_display`, View Control Bar control 12 (ADR 0021) | N · set_view | 1 (worksets) / 2 · P1 |
| Save as central / Create New Local | `SaveAsOptions.WorksharingOptions`, `WorksharingUtils.CreateNewLocal` | Central `.rvt` on a share; local copy | Central **folder** (append-only change sets, lock files); local `.fro` with sync base | N · create_central, create_local | 2 · P1 |
| Synchronize with Central | `Document.SynchronizeWithCentral` | Reload, merge, write, relinquish checkboxes, comment | Same dialog; conflict list per property for offline edits; undo cleared | N · synchronize_central | 2 · P1 |
| Reload Latest | `Document.ReloadLatest` | Pull only | Same | N · reload_central | 2 · P1 |
| Relinquish All Mine | `WorksharingUtils.RelinquishOwnership` | Give back without writing | Same; refused with unsynced changes | N · relinquish_elements | 2 · P1 |
| Borrowing / Editable | `WorksharingUtils.CheckoutElements`, `CheckoutWorksets` | Borrow on edit if free and up to date; workset Editable | Same rules at commit via `OwnershipCheck`; owner = user + local copy | N · (commit), get_element_ownership | 2 · P1 |
| Editing Requests | Editing Requests dialog | Place / grant / deny | Notice in the app; folder polled (server pushes in phase 3) | N · request_elements, set_editing_request, list_editing_requests | 2 · P2 |
| Show History | `WorksharingUtils.GetWorksharingTooltipInfo` (file-level) | Who last changed an element; history is per sync only | Per element history and per property blame | N · get_element_history, get_blame | 2 · P2 |
| Detach from Central | `OpenOptions.DetachFromCentralOption` | Copy without central | Open detached: drops the `worksharing` table | N · (open option) | 2 · P2 |
| Cloud worksharing (BIM 360 / ACC) | — | Hosted central, live | Ferro sync server, self-hostable or Ferro Cloud; soft ownership mode | N · (own ADR) | 3 · P2 |

## View Control Bar

Not elements: the controls Revit puts at the bottom of every view window,
and where each one lives in Ferro. Spec: [ADR 0021](../decisions/0021-view-control-bar.md).
**State:** *view* = saved in the `View`, changed by `set_view` (undo, agents);
*app* = per open View tab, not saved, not undone.

| Revit control | Revit API / setting | Ferro | State | Core · Cmd | Pri |
|---|---|---|---|---|---|
| Scale | `View.Scale` | `View.scale` (1 : *n*), menu of ISO 5455 scales + custom | view | N · set_view | P1 |
| Detail Level | `View.DetailLevel` | `View.detail_level`: coarse / medium / fine (D-69) | view | N · set_view | P1 |
| Visual Style | `View.DisplayStyle` | `View.display_style` (wireframe, hidden line, shaded, X-ray); realistic / consistent colours disabled until `RenderStyle` (D-49) | view | Y · set_view | P0 |
| Sun Path, Shadows | `SunAndShadowSettings`, `View.ShadowIntensity` | shown disabled with reason (later ADR) | — | N | P2 |
| Crop View, Show Crop Region | `View.CropBoxActive`, `View.CropBoxVisible`, `View.CropBox` | `View.crop_view`, `View.show_crop_region`, `View.crop_region` (plan / section) | view | N · set_view | P1 |
| Temporary View Properties | `View.EnableTemporaryViewPropertiesMode` | copy of the view state edited without undo; restore or apply | app | — | P2 |
| Temporary Hide/Isolate | `View.HideElementsTemporary`, `IsolateElementsTemporary`, `IsolateCategoriesTemporary`, `DisableTemporaryViewMode` | per View tab; cyan frame; `HH` `HI` `HC` `HR`; *Apply to view* → `set_view` | app | — | P0 |
| Reveal Hidden Elements | `View.EnableRevealHiddenMode` | magenta mode; *Unhide element / category* → `set_view` (`RH`) | app | — | P0 |
| Hide in View: Elements / Category | `View.HideElements`, `View.SetCategoryHidden` | `View.hidden_elements` (exists), `View.hidden_categories` (new); `EH`, `VH` | view | partial · set_view | P0 |
| Section Box | `View3D.IsSectionBoxActive`, `SetSectionBox` | `section_box` (exists) + `section_box_active`; drawn with grips | view | partial · set_view | P0 |
| Worksharing Display | `View.SetWorksharingDisplayMode` | menu; saved per view in `View.worksharing_display` (ADR 0020 §2.8 names the modes) | view | N · set_view | P1 |
| Analytical Model | `View.AreAnalyticalModelCategoriesHidden` | shown disabled with reason | — | N | P2 |
| Active Workset (status bar) | `WorksetTable.SetActiveWorksetId` | picker at the bar's right (ADR 0020) | app | N | P1 |
| Design Options (status bar) | `DesignOption.GetActiveDesignOptionId`, view *Visibility of design options* | combination picker → `View.design_options`; *Edit option* stays app state | view + app | partial · set_view | P1 |
| Phase / Phase Filter (view properties) | `VIEW_PHASE`, `VIEW_PHASE_FILTER` | quick picker at the bar's right | view | Y · set_view | P0 |
| Lock 3D View, Reveal Constraints, Highlight Displacement | `View3D.SaveOrientationAndLock`, … | not in ADR 0021 | — | N | P2 |

## Gaps: spec or ADR before code

Items 1–4 are decided in [ADR 0015](../decisions/0015-revit-element-set.md) (categories, kinds, commands, waves), with families in ADR 0013, model lines in ADR 0014 and annotation in ADR 0016; item 5 in ADR 0012.

1. **Categories** (D-14 / D-40 list is fixed): structural (columns, framing, foundation, truss), curtain (panels, mullions, grids, systems), openings (shaft, vertical, by-face), ramps, casework, plumbing / equipment, areas, spaces, toposolid, site, parking, model lines, mass floors, assemblies, parts, annotation set (dimensions, tags, text notes, detail items, scope boxes).
2. **`Forms` → `OST_Mass`** collides with real masses; map real masses separately or `Forms` → OST_GenericModel.
3. **Model:** sloped/3D `Floor` (plane fit, shape points); `OpeningKind` wall / shaft / vertical / by-face / dormer; wall profile edit and slanted/tapered section; system bodies for roof, ceiling, column, stair, railing, room; loadable family model ([../families/README.md](../families/README.md), M7-7.3).
4. **Commands** (decided; the ADRs are the source): create_grid, create_reference_plane, create_roof, create_ceiling, create_column (`category` for structural), create_beam (`usage: brace` for braces), create_foundation (`kind`), create_stair, create_railing, create_ramp, create_room, set_curtain_grid / set_mullions / set_curtain_panels, create_opening (`kind: shaft` …), create_toposolid ([ADR 0015](../decisions/0015-revit-element-set.md) §5); load_family, place_family_instance ([ADR 0013](../decisions/0013-loadable-families.md) §7); create_model_curve ([ADR 0014](../decisions/0014-curves-nurbs-and-curve-tools.md) §7); create_dimension, create_annotation_tag (not `create_tag`: Tag is the visibility tag), create_text_note ([ADR 0016](../decisions/0016-annotation-text-notes-dimensions-tags.md) §4); mirror_elements, align_elements ([ADR 0017](../decisions/0017-mirror-and-align.md)). Groups stay deferred ([ADR 0015 §7](../decisions/0015-revit-element-set.md#7-deferred)).
5. **Tool contract (D-72 amendment):** done in [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md) (code: M7-7.4).
6. **MEP** (ADR 0015 §7 deferral): decided in [ADR 0019](../decisions/0019-mep-connectors-systems-pipes-ducts.md): connectors, connections, `MepCurve`, routing preferences, automatic fittings, systems, commands create_pipe / create_duct / create_cable_tray / create_conduit / create_flex_pipe / create_flex_duct, connect_mep, create_mep_system, set_mep_system (code: M7-14).

# 0028. View Cube parity with Revit, and Perspective / Orthographic views

- **Status:** Accepted (2026-11-30, owner approval; new 3D views orthographic)
- **Date:** 2026-11-30
- **Affects:** D-97 (this ADR, amends ADR 0010 §6 and ADR 0021 §1); 05-naming (View Cube,
  `OrbitStyle`, new terms *Orthographic*, *Orient to view*, *Orient to a plane*,
  *Orbit style switch*); tool brief `docs/tools/view-cube.md`; M7-3, M7-16.11; TREE M7-22

## Context

Owner request 2026-11-30, items 1 and 2: "a user who knows Revit and SketchUp opens
Ferro and uses it at once; learn from Revit and SketchUp, do not invent".

What the code does today (`ui/view_cube.rs`, `camera.rs`, read 2026-11-30):

- The cube is projected with the camera's *rotation only*, as an orthographic drawing
  (`Basis::project`). Its vertical edges are always parallel, so it reads as a flat
  hexagon, not a box. Revit draws the ViewCube with its own small perspective and
  shading, so it looks like a solid box turning with the model.
- Faces, edges and corners are clickable, there is a Home button and a small options
  menu with the orbit style, Perspective / Parallel and *Set current view as Home*
  (M7-3). There are no roll arrows, no adjacent-face triangles, no compass ring
  directions, no right-click menu, no *Orient to view*, no *Orient to a plane*, no
  *Save view*, no *Lock to selection*.
- `ViewCamera.projection` (`perspective` / `parallel`) is already saved per view and
  `ViewCamera::plan` and `::section` are parallel. The app toggles `camera.parallel`
  only from the cube's menu and the View Control Bar; the View tab of the Ribbon has
  no switch, and a new 3D view starts in perspective.
- Ferro has no separate *elevation* view type: Revit elevations are section views in
  Ferro (`ViewType::SectionView`), and the Ribbon's Front / Right… buttons turn the
  camera of a 3D view.

## Decision

### 1. The cube is a real 3D box

- The cube is drawn with a fixed small perspective (field of view 30°, eye at
  3.5 cube sizes), from the camera's rotation, so vertical edges converge as in Revit.
  It is the same in perspective and orthographic model views.
- Faces are lit by a fixed light from the viewer's upper left (three shades: the face
  most towards the viewer lightest), with a thin darker edge outline, face labels
  TOP / FRONT / RIGHT / BACK / LEFT / BOTTOM drawn on the face plane (foreshortened),
  and back faces culled. Hover highlights the face, edge or corner region in the
  accent colour.
- Below the cube: the compass ring with N, E, S, W on the ground plane, drawn with the
  same perspective. Dragging the ring turns about the vertical; clicking a letter
  turns to that side.
- Hit testing uses the same projection as drawing (one function), so what lights up
  is what a click picks.

### 2. Revit's command set

| Action | Result (Revit ViewCube) |
|---|---|
| Click a face, edge or corner (26 regions) | Animate to that view; projection kept |
| Drag the cube | Free orbit about the pivot (`OrbitStyle` unchanged) |
| Face-on view: the four triangles around the cube | Turn to the adjacent face |
| Face-on view: the two curved roll arrows | Roll the view 90° about the view direction |
| Home button | Animate to Home |
| Right-click the cube, or the options button | Context menu below |

Context menu, in Revit's order: *Go Home* · *Save View* (creates a 3D view with
`create_view`, named by the user) · *Lock to Selection* (orbit centre and cube clicks
frame the selection) · *Perspective* / *Orthographic* (radio) · *Set Current View as
Home* · *Set View as Front* (redefines FRONT for the cube of this view, app setting) ·
*Reset Front* · *Orient to View ▸* (submenu listing the plan, section and 3D views:
the 3D camera looks along that view, cropped to its extents when it has a section box
or crop) · *Orient to a Direction ▸* (the 26 directions by name) · *Orient to a Plane…*
(pick a face of any element, a reference plane or a level in the viewport: the camera
looks straight at it, its normal towards the viewer, its up the plane's up or model Z
projected) · *Show Compass* · *Options…* (the View Cube section of Settings: size,
opacity when idle, position, keep scene upright, snap to closest view, fit on change).

Every entry is a command registry entry (ADR 0022) with a keymap target, so Type to
Search finds it and a UI script can click it.

### 3. Orbit style switch under the cube

A two-segment switch directly below the compass ring: **Revit** | **SketchUp**, the
current `OrbitStyle` highlighted, tooltip with the mouse mapping of each. It writes
the same app setting as the menu entry (saved). It hides with the cube.

### 4. Perspective and Orthographic

- UI label: **Orthographic** (Revit's word). `Projection::Parallel` and its serde tag
  `parallel` stay (stable string); the glossary maps *Orthographic* (UI) to
  `Projection::Parallel`. SketchUp users find it as "Parallel Projection" through
  Type to Search (synonym in the registry entry).
- Switches: the cube menu (§2), a **Perspective / Orthographic** toggle in the
  Ribbon's View tab (*Graphics* group), and the View Control Bar control of ADR 0021.
  All three run one registry entry and change the active view's `ViewCamera.projection`
  through `set_view` (one undo step, as other view state in ADR 0021).
- Defaults: plan views and section views (Revit elevations and sections) are always
  orthographic: the perspective entries are disabled with the reason "Plan and section
  views are orthographic". A new 3D view starts **orthographic** (Revit's default
  `{3D}`); a view made by *Save View* keeps the current projection.
- Orthographic views zoom by changing the view height, keep zoom to cursor, have no
  near clip in front of the model, and pick and snap with parallel rays (one shared
  ray function for render, picking and `ferro-snap`).
- Switching projection keeps the target and the visible height at the target, so the
  model does not jump.

### 5. Out of scope

A separate *Elevation* view type (Revit's elevation markers) needs its own ADR; until
then elevations are section views. Steering wheels, the SketchUp *Position Camera* /
*Walk* / *Look Around* tools are listed in ADR 0030's tool gap list.

## Alternatives considered

- Keep the orthographic cube with stronger shading. Rejected: parallel vertical edges
  are exactly what makes it look flat; the owner asked for Revit's look.
- Use a 3D mesh in the wgpu scene for the cube. Rejected for now: the egui painter
  with a fixed perspective is enough, keeps hit testing in one place and stays out of
  the scene sync. Revisit if anti-aliasing is not good enough at 1×.
- Name the mode *Parallel* in the UI (SketchUp). Rejected: the owner asked for Revit
  first; the synonym covers SketchUp users.

## Consequences

- Projection becomes view state edited with `set_view` (no format bump: the field is
  already saved). The ai-agents schemas already carry `projection`.
- Tests: hit testing equals drawing (sampled points per region); roll arrows and
  adjacent-face triangles only face-on; *Orient to a Plane* on 0°, 30°, 45° faces and a
  vertical face 5 km from the origin; projection switch keeps the visible height.
- Glossary: *Orthographic*, *Orient to view*, *Orient to a plane*, *Orbit style switch*.

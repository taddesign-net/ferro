# 0012. Free 3D drawing grammar

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** D-72 (amended), D-60 (typed values), chapter 2 §2.3 (`WorkPlane`), chapter 5 (glossary: `DrawPlane`, `DrawingMethod`, Planar mode, Finish button), `ferro-app/src/tools.rs`, `ferro-snap`, [catalog § grammar](../catalog/revit-elements.md#free-3d-drawing-grammar), [tool briefs](../tools/README.md)

## Context

The owner wants every Revit element drawn the way Revit draws it, and also
much more freely, as in SketchUp. Every point snaps in 3D. A floor is clicked
point to point and gets its elevation from those points. A wall can be drawn
from 3 points (length, then height) or from 2 diagonal points. Tab switches
between methods. A ✓ by the cursor or a double-click finishes the tool, and
regions close themselves. The [catalog](../catalog/revit-elements.md#free-3d-drawing-grammar)
wrote this grammar down, but it is not spec yet. The code and the spec still
go against it:

- D-72 has one click sequence per tool. It has no methods, no finish button
  and no auto-close.
- Chapter 2 §2.3 says "sketching tools always draw on the active work plane".
  The app does that: `pick_plane` fixes a `DrawPlane` at the first click, and
  BIM tools always use the active level plane. Wall and floor drop the clicked
  z ([wall](../tools/wall.md), [floor](../tools/floor.md)).
- The typed-value box (VCB) works only after the first pick. It has no
  coordinates, no named fields and no segment count.
- There is no Tab handling. Double-click works only in Select and Push/Pull.

Constraints: D-72 still holds (app-side state machine, one named command per
tool, preview = execute, so a human and an agent produce the same history).
D-60 keeps its snap order. `ferro-core` stays pure. Internal units are mm and
radians. Snap tolerances are in screen pixels and never mix with `math::tol`.

## Decision

### 1. D-72 amended

D-72 now reads: *every tool is an app-side state machine with one or more
**drawing methods** cycled by Tab (idle → picking → preview → commit; Esc
cancels, Backspace steps back). Each pick is a 3D point from inference on an
inferred `DrawPlane` (§3). The tool takes typed values at any step (§5) and
offers arrow and Shift locks (§4), modifier variants and a finish gesture (§6).
It previews by evaluating its command and ends in one named command.*

A method changes only how the picks are gathered. It never changes what is
committed: every method of a tool ends in one of that tool's existing named
commands (or in a command an ADR adds). Methods and modifiers are different
things. A **method** is a different sequence of picks (Tab). A **variant** is
the same sequence read differently (Ctrl: from centre, symmetric, copy; Alt:
flip side). Alt + click is still viewport navigation. A tool reads Alt only
as a held modifier while the cursor moves, never on the click itself.

### 2. How a tool declares its methods

This is app-side data in `ferro-app/src/tools.rs` (or a `tools/` module once
that file is split). Core does not change. The shape is:

```rust
/// One way to gather picks for a tool, cycled by Tab (ADR 0012).
pub struct DrawingMethod {
    /// Stable key `<tool>.<method>`, e.g. `wall.length_height`.
    pub key: &'static str,
    /// Short label shown by the cursor and in the options bar.
    pub label: &'static str,
    /// How many picks and what they must hit.
    pub picks: PickRule,
    /// Where the cursor point lies before Planar mode fixes a plane.
    pub plane: PlaneRule,
    /// Command for the picks so far plus the cursor; Err = refusal text.
    pub build: fn(&MethodInput) -> Result<Option<AnyCommand>, String>,
}

pub enum PickRule {
    /// Commits by itself at `n` picks.
    Fixed(usize),
    /// Open or closed chain; finishes on a finish gesture (§6).
    Chain { min: usize, region: bool },
    /// Element / face / edge picks (Pick Walls, Pick Faces); multi-pick then finish.
    Elements(PickTarget),
}

pub enum PlaneRule { WorkPlane, Horizontal, Vertical, Inferred }

/// One pick: the snapped point and what it hit.
pub struct Pick { point: Point3, kind: SnapKind, element: Option<ElementId>,
                  face: Option<FaceId>, normal: Option<UnitVec3> }

impl ToolKind {
    /// The tool's methods in Tab order; index 0 is the first-use default.
    pub fn methods(self) -> &'static [DrawingMethod];
}
```

- `ToolState` keeps the current method index, `picks: Vec<Pick>`, the
  Planar-mode plane, the locks and the typed values. Tab, finish, Backspace,
  Esc, Planar mode, locks and VCB parsing are shared code. A method supplies
  only `picks`, `plane` and `build`.
- Preview calls `build` with the cursor as the last pick and runs the command
  on a copy, as today. Commit calls `build` without the cursor. So preview is
  still execute.
- A tool with one method declares one. Moving a tool to this shape changes
  none of its behaviour until a second method is added.
- Method keys are stable strings once released (Hard rules). The app saves the
  last method used per tool in app settings. A tool opens on that method,
  otherwise on index 0.
- Pure helpers (VCB parser, level inference, plane fit, plane inference)
  live in `ferro-snap`. They are deterministic, have no dependency on egui,
  and agents can use them (D-60).
  `DrawPlane` stays in `ferro-app`. The helpers take and return `Point3` /
  `ferro_core::geom::Plane`.

### 3. Picks, the inferred `DrawPlane` and Planar mode

Each click gives a raw 3D point from `ferro_snap::snap` (D-60 order; datums
too once D-60 datum snapping lands). The point is not flattened. A
`DrawPlane` is worked out again for every cursor move, by the first rule
that applies:

1. **Planar mode** is on: its fixed plane.
2. **Shift held on a face**: that face's plane.
3. **Method rule** `PlaneRule::WorkPlane` (Revit-classic methods): the set
   `WorkPlane` element, otherwise the active level plane. The behaviour of
   today's tools is kept here.
4. **Face under the cursor** that contains every pick so far (within
   `VERTEX_TOL`): that face's plane.
5. **Two picks plus an axis lock or axis inference**: the plane through the
   two picks and that axis.
6. **Method default**: `Horizontal` means horizontal through the last pick
   (or through the active level before the first pick). `Vertical` means
   vertical through the first two picks (or through the first pick and the
   cursor direction). `Inferred` means horizontal through the last pick.

A snapped point (point, edge or direction snap) is used as it is. It is
projected only under rules 1-3. When the ray hits nothing, the cursor point is
where the ray meets the rule's plane. This is how a point "in the air" is
placed, as in SketchUp.

**Planar mode.** It applies to methods with `PickRule::Chain { region: true }`.
Once the picks hold 3 non-collinear points (more than `VERTEX_TOL` off the line
of the first two), the plane through them is fixed. Later picks and the cursor
project onto it. The plane is drawn translucent while Planar mode is on.
Backspace back to 2 picks turns it off. A planar result the target element
cannot take is refused in the preview with text, and finishing is disabled.
A tilted floor commits only as the floor `slope` of ADR 0015 §5 (wave A):
the plane must contain one outline edge that is horizontal within
`VERTEX_TOL`, which becomes `slope.edge`. Until that lands, and for any
other tilt, the result is refused. It is never flattened silently. This ADR adds no new failure code: the refusal is the
preview text, as for any preview failure today.

Chapter 2 §2.3 is amended. Sketching tools draw on the inferred `DrawPlane`.
A `WorkPlane` element is used when the user sets one (Revit *Set Work Plane*)
or when a method's rule is `WorkPlane`. A `WorkPlane` element is never
created as a side effect of an inferred plane.

### 4. Locks

| Input | Effect |
|---|---|
| Shift (hold) | Freezes the current inference: axis, parallel, perpendicular, or the face plane under the cursor. Released on key up. |
| → / ← / ↑ | Lock world X (red) / Y (green) / Z (blue) from the last pick. The same key again releases it. |
| ↓ | Lock parallel to the reference edge; pressed again, perpendicular to it (SketchUp magenta). Today ↓ releases: this changes it. |

Locks are released after every pick. Tools that read the raw ray (Push/Pull,
Section) keep ignoring them.

### 5. Typed values (VCB)

Typing goes to the VCB whenever a tool is active, even before the first pick,
and needs no focus. Enter applies it. Values are in project display units and
are converted to mm / radians when parsed (an edge, per the Hard rules).

| Form | Meaning | Before first pick |
|---|---|---|
| `3000` | Length along the current direction (locked or inferred) from the last pick | refused (hint) |
| `a,b` | Per-step pair, e.g. width,height of a rectangle or length,height of a wall | refused |
| `[x,y,z]` | Absolute pick in model coordinates (internal origin) | becomes the first pick |
| `<dx,dy,dz>` | Pick relative to the last pick | refused |
| `<45` (one value) | Angle of the next segment in the `DrawPlane`, from its u axis; with a length, `3000<45` | refused |
| `*n` / `/n` | Array copies / divide (Move, array-capable methods) | refused |
| `12s` | Segment count (polygon, arc tessellation preview only) | sets the option |
| `h=3000`, `t=…`, `o=…`, `s=900` | Named field; the keys a method accepts are listed in its table or catalog row | sets the option |
| empty Enter | Finish (§6) | no effect |

A single value inside `<…>` is an angle. Three values inside `<…>` are a
relative pick. Any other count is refused. A value typed right after a commit
amends that commit, as in SketchUp: it is undone and committed again as one
step. A refusal never edits the document. The cursor hint shows why the value
was refused.

### 6. Finish and auto-close

The **finish button** is a ✓ drawn about 24 px from the cursor, near the last
pick. It shows while `Chain` / `Elements` methods have enough picks to commit.
These gestures all finish the tool:

- clicking the finish button;
- a double-click. Its first click adds a pick and its second finishes. A pick
  within `VERTEX_TOL` of the previous one is dropped, so a double-click never
  makes a zero-length edge;
- clicking the first pick (within the snap radius), with at least 3 picks;
- Enter with an empty VCB.

When a region method finishes, it **auto-closes**: the closing edge is added,
and the user never clicks back to the start. An open chain (wall chain) stays
open unless the last pick is the first. After the commit the tool returns to
idle in the same method, as SketchUp does. Esc during picking clears the
picks and the VCB and stays in the tool. Esc when idle works as today (leaves
Form editing, then clears the selection).

### 7. Tab

Tab moves to the next method and Shift+Tab to the previous one. The app takes
Tab from egui while a tool is active. The picks are kept up to the longest
prefix the new method accepts. For example, the 2 base points of
`wall.length_height` carry over to `wall.diagonal` as its first point only.
Typed named fields are kept. The options bar (M6-13) and the cursor label
show the method, and the options bar also lists every method in a menu, so a
long list need not be tabbed through.

### 8. Level and host inference

These rules apply when a method's rule is not `WorkPlane`. Under `WorkPlane`
the level is the active level, as today.

- **Base level**: the highest `Level` whose elevation is at most
  `z_min + VERTEX_TOL`, where `z_min` is the lowest base pick. Below every
  level means the lowest level with a negative offset. Offset =
  `z_min − level elevation`, or exactly 0 when the two are within
  `VERTEX_TOL`.
- **Top** (walls, columns and other elements with a height): when the top z
  is within `VERTEX_TOL` of a level, `top_level` is that level and
  `top_offset` is 0. When the height is at least the level-to-level height
  minus `VERTEX_TOL`, `top_level` is the next level up and `top_offset` is
  `z_top − its elevation`. Otherwise the element is unconnected and `height`
  is `z_top − z_min`.
- **Host** (only for commands that take one: openings, hosted families, later
  face-hosted elements): the face under the first pick. How that face is
  used is the family's host kind (ADR 0013 §4), never guessed by the tool: a
  `wall` family takes the wall, a `floor` / `ceiling` / `roof` family takes
  that element, a `face` family takes the face, a `work_plane` family takes
  the face's plane, and a `level` family takes only the level from §8. Empty
  space means the inferred level. A host that the command cannot take is
  refused in the preview.
- Walls and floors have no host argument. Only the level rules apply to
  them.

### 9. Wall methods (Tab order)

Command for all of them: `create_walls`, `create_wall` or `create_arc_wall`,
with `level` and `base_offset` from §8. Base lines are horizontal. If the two
base picks of a method differ in z by more than `VERTEX_TOL`, the method is
refused with text until a sloped-base wall model exists.

| # | Key | Label | Picks | Result |
|---|---|---|---|---|
| 1 | `wall.chain` | Line / chain (Revit) | Chain, open; the first pick sets base z (Ground means the active level, as Revit), and later picks project onto the horizontal plane through it | `create_walls`; closed if the last pick is the first; `h=` height, `t=` location offset |
| 2 | `wall.rectangle` | Rectangle (Revit) | Fixed(2) diagonal corners on the horizontal plane through pick 1; `a,b` typed | `create_walls` closed |
| 3 | `wall.pick_lines` | Pick lines (Revit) | Elements(edges, model lines); multi-pick, finish | one `create_wall` / `create_arc_wall` per edge at the edge's z; Shift-click takes the connected chain |
| 4 | `wall.pick_faces` | Pick faces (Revit) | Elements(faces); vertical planar faces only | `create_wall` along the face's bottom edge, height = face height; other faces refused |
| 5 | `wall.two_points` | 2 points | Fixed(2) in 3D | one `create_wall`, height from type or `h=` |
| 6 | `wall.length_height` | 3 points: length, then height | Fixed(3): base start, base end, then a point whose height above the base sets the height (↑ inferred) | `create_wall`, top from §8 |
| 7 | `wall.height_length` | 3 points: height, then length | Fixed(3): base start, a point above it (Z locked), then the base end on the horizontal through pick 1 | `create_wall`, top from §8 |
| 8 | `wall.diagonal` | 2 diagonal points | Fixed(2): one bottom corner and the opposite top corner of a vertical rectangle; base = the xy of both at the lower z, height = \|Δz\| | `create_wall`; refused when Δxy or Δz is below `VERTEX_TOL` |
| 9 | `wall.vertical_sketch` | Vertical free sketch | Chain, region, `PlaneRule::Vertical`; Planar mode keeps it on one vertical plane | `create_wall` with `profile` (ADR 0015 §5 wave C, wall profile row); listed and refused with text until then |

Polygon, circle and arc loops come from the curve toolset (ADR 0014,
[rhino-curves](../catalog/rhino-curves.md)) inside methods 1 and 2. They are
not separate wall methods.

### 10. Floor methods (Tab order)

Command for all of them: `create_floor`. The points are `Point2` in the
floor's horizontal plane, with `level` and `offset` from §8 (the z of the
plane). A non-horizontal Planar-mode plane becomes `create_floor` with
`slope` (ADR 0015 §5 wave A) under the rule of §3; otherwise, and until
that lands, it is refused with text.

| # | Key | Label | Picks | Result |
|---|---|---|---|---|
| 1 | `floor.points` | Point to point 3D | Chain, region, `PlaneRule::Horizontal`; picks keep their z; Planar mode after 3 picks | flat floor at that z; auto-close on finish |
| 2 | `floor.sketch` | Sketch (Revit) | Chain, region, `PlaneRule::WorkPlane`: picks project onto the active level / set `WorkPlane` | flat floor on the active level, offset 0 (today's tool) |
| 3 | `floor.pick_walls` | Pick walls (Revit) | One click inside an area bounded by walls; Alt switches between wall core and finish face; Shift-click toggles single walls | outline from the wall faces at the click's level; needs a pure bounded-area helper in `ferro-core` `algo` (core-geometry) |
| 4 | `floor.rectangle` | Rectangle | Fixed(2) diagonal corners, or Fixed(3) with Ctrl for a rotated rectangle (edge, then width); `a,b` typed | 4-point floor |
| 5 | `floor.pick_face` | Pick face | Elements(faces); horizontal planar faces only | outer loop (and holes) of the face at its z; others refused |
| 6 | `floor.pick_edges` | Pick edges | Elements(edges); must close a loop, finish | floor from the loop; refused while it is open |

A first pick on a wall top puts the floor top at that z (rule 4 or a point
snap, then §8). Circles and arc edges wait for curved floor profiles (ADR
0014). Until then they are refused with text. A circle is never turned
silently into a polygon. Curved floor outlines come from ADR 0014 §4.3.

### 11. Other elements

Each element's methods are its [catalog](../catalog/revit-elements.md) row,
in Tab order. When an element is built, its tool declares those methods as
data (§2), with keys `<tool>.<method>`, and follows §3-§8 unchanged. A method
that needs a model change is listed and refused with text until its ADR
lands. It is never faked with a different command.

### 12. Tests

- **State-machine tests per method** in `ferro-app` (`cargo test -p ferro-app tools`).
  A headless `ToolCtx` holds a `Document` with two levels. A script of events
  (click at a point with a given `SnapKind` / face, typed text, Tab, Shift,
  arrow, finish gesture, Backspace, Esc) drives `ToolState`. The test checks
  the committed `AnyCommand` as serde JSON. Every method needs:
  - *basic*: the shortest valid sequence gives the expected command;
  - *degenerate*: collinear, zero-length and zero-height input, and a
    double-click on the same point, are refused or dropped, never committed;
  - *tolerance edge*: z within `VERTEX_TOL` of a level gives that level and
    offset 0; z just beyond it gives an offset;
  - *keys*: the VCB at each step, Tab keeping picks (§7), Backspace leaving
    Planar mode, Esc clearing the picks.
- **Pure helpers** in `ferro-snap` (VCB grammar, level inference, plane fit
  and plane inference rules 1-6): unit tests, including the refusals in §5.
- **Snap**: every new inference gets a `ferro-snap/tests/scenarios.rs` case
  (team rule).
- **On screen**: one TREE acceptance line per method, for example "clicked 4
  corners on a box top at z = 3000, ✓ → floor at Level 1 + 3000", checked by
  someone other than the author.

## Alternatives considered

- **Keep one fixed work plane per tool and add a "3D mode" toggle.** Rejected.
  It splits every tool in two, and the owner wants free 3D to be the normal
  way, not an option.
- **A trait object per method (`Box<dyn DrawingMethod>`).** Rejected for
  now. Methods differ only in pick rules and how they build the command, so a
  const table with a function pointer is enough. It is simpler to list for
  the options bar, and its tests need no allocation.
- **Put methods in `ferro-core` as command metadata.** Rejected. Methods are
  UI. Agents call commands directly, and D-72 keeps tools app-side.
- **Silently flatten non-horizontal floor picks to the first z.** Rejected:
  the [floor brief](../tools/floor.md) forbids it, and users read it as a
  bug.
- **Alt switches length-first and height-first in one wall method** (the
  catalog's first wording). Rejected. Alt + click is navigation, and two Tab
  methods are easier to find.

## Consequences

- Every drawing tool moves to the `DrawingMethod` table. A tool with one
  method keeps its behaviour, so this can happen one tool at a time (M7-7.4,
  then M7-7.5 to M7-7.10).
- Walls and floors get their 3D methods with no core change, except
  `floor.pick_walls` (a bounded-area helper in `algo`). Sloped floors wait
  for ADR 0015's floor `slope` (wave A) and the vertical wall sketch for its
  wall profile (wave C); sloped wall bases need a later model ADR. They are
  listed and refused until then.
- The arrow ↓ changes meaning (parallel / perpendicular instead of release),
  and pressing the same arrow again releases it. The shared mechanics in
  the tool briefs must be updated with the code.
- The VCB is active before the first pick. While a tool is active, letters
  still go to the VCB, so `h=` works. Tool switching by letter still needs
  Esc first.
- Mirror and align (ADR 0017), curves (ADR 0014), families placement (ADR
  0013) and annotation (ADR 0016) use this grammar and declare their methods
  in the same shape.
- No file-format, command or MCP change. Agents keep calling the same
  commands, and the history of a human and an agent stays identical.

## Amendment (2026-11-24, M7-7.4 build)

What the first implementation (`ferro-app/src/tools/method.rs`,
`tools/elements.rs`, `ferro_snap::{draw_plane, level_infer, vcb}`) fixed
where §2-§11 left a choice:

- **Shape (§2).** `DrawingMethod::plane` is a slice: one `PlaneRule` per
  pick index, the last one repeating (`wall.length_height` is `[H, H, V]`).
  A method also lists `prompts`, one per pick index. `PickTarget` has
  `Edges` and `Faces`; a "click inside" method (`floor.pick_walls`,
  `room.click`) is `Fixed(1)`. `PlaneRule` lives in `ferro_snap::draw_plane`
  and the app re-exports it.
- **Several commands (§1, §2).** `build` returns a list. It has more than
  one command only when one use places several elements: one wall per
  picked edge or face, one floor per picked face, one column per grid
  intersection, one beam per chain segment, one level per `*n` step. They
  commit as one undo group (`ToolEvent::CommitAll`, `FerroApp::run_all`),
  all or none, so the history holds the same named commands an agent
  would call.
- **Level typing (§5).** For the Level tool a bare length before any pick
  is the height above the top level, and `*n` repeats it (`3000 *4`).
- **Finish (§6).** egui counts a quick third click after a pick as a
  triple click; the viewport takes a double or a triple click as the
  double-click finish.
- **Not yet wired:** rule 2 (Shift on a face; Shift keeps its axis-lock
  meaning), amending a commit with a value typed right after it, and
  `WorkPlane` elements under rule 3 (the active level is used).
- **Shortcuts.** Level LV (Revit's LL would break L L = Line twice),
  Dimension DM (DI is Tape), Column CL, Beam BM, Grid GR, Reference Plane
  RP, Roof RF, Ceiling CE, Stair ST, Railing RA, Room RM, Text TX.

## Amendment 2 (2026-11-25, wave 4): Finish and Cancel everywhere

Owner feedback after wave 3: "FE or Enter finishes whatever is being
finished; Esc is always Cancel, never finish." This amends §6, D-72's Esc
rule as amended by §6, ADR 0010 §8 and amendment §6 (g) (Esc left editing
keeping the changes) and ADR 0016 §9 (Esc committed typed text).

1. **Finish** (glossary) is one keymap target, `Target::Finish`, with the
   two-letter code `FE` (Revit and Ferro presets; Revit has a Finish button
   but no code) and the registry entry `finish` in the Ribbon's *Mode*
   group, shown after *Select* while a command or edit mode runs. Finish,
   Enter and the Options Bar's *Finish* button do the same thing, in this
   order: confirm a waiting ghost (Move, Copy, Rotate, Scale, Mirror,
   Align); finish the chain or multi-pick method (as an empty Enter); with
   no picks, end the command (FE only: an empty Enter in an idle chain
   tool does nothing, as before); with no command, leave edit mode (Form,
   Type or element editing) keeping its changes.
2. **Esc cancels and never commits.** In order: an edit handle or section
   grip drag; a waiting ghost (back one step, the command stays); the
   picks and the command; the sub-selection of an edited Form; edit mode,
   undoing every step made in it (the banner's *Cancel*; the steps stay on
   the redo stack, so Ctrl+Shift+Z brings them back); the selection.
3. **Typed text keeps its keys.** While a text note waits for its text,
   every letter, Space and `FE` go to the text; Enter commits it, Esc
   drops it.
4. **One edit step per transaction.** Edit mode counts undo steps, not
   commands: a tool use that commits several commands as one undo group
   counts once, so *Cancel* undoes exactly what was done in edit mode.
5. **Undo / redo keys.** Ctrl+Z, Ctrl+Shift+Z and Ctrl+Y on every
   platform, and Cmd+Z / Cmd+Shift+Z on macOS, each undo or redo one
   transaction. A focused text field keeps its own undo.
6. **Converted to Direct on the first direct edit.** In Type or element
   editing of one parametric wall, floor, roof or ceiling, the drawing
   tools and Push/Pull are enabled. The first click of Line, Rectangle,
   Circle, Arc, Polygon, Push/Pull or Offset on that element runs
   `set_geometry_source` direct (its own undo step, inside the edit, so
   Esc reverts it with the rest) and continues as Form editing of it; the
   same click then picks on it. The banner says "Converted to Direct ·
   Make parametric to revert". The banner's *Edit freely* stays for doing
   it without a tool.

Tests: `keymap::tests::fe_finishes_in_the_revit_and_ferro_presets`, the
registry tests (the `finish` entry and its *Mode* placement), headless
`ux_esc_cancels_while_fe_and_enter_finish`,
`ux_undo_redo_with_ctrl_or_cmd_per_transaction`,
`ux_editing_a_wall_converts_it_on_the_first_push`.

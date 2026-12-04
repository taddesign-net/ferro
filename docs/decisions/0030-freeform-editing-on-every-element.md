# 0030. Freeform editing on every element, SketchUp-strong

- **Status:** Accepted (2026-11-30, owner decisions D1–D4 below)
- **Date:** 2026-11-30
- **Affects:** D-99 (this ADR, amends ADR 0012 amendment 2 §6, ADR 0010 §7 (edit
  handles) and §1 (Ribbon / Tool Strip)); D-81; 05-naming (new terms *Sub-element*,
  *Shape handle*, *Family freeform editing*); ADR 0013 (family documents); tool briefs
  push-pull, move, edit-handles, select; M7-19.4, M7-20.8; TREE M7-24

## Context

Owner request 2026-11-30, item 4: freeform on **every** element (walls, floors,
ceilings, columns… and Form), never weaker than SketchUp.

What exists (read 2026-11-30):

- Core: `imprint_face` (a drawn loop or edge-to-edge line splits a face), `push_pull_face`
  (extrudes a new volume), `offset_face`, `move_geometry` (moves vertices / edges /
  faces, connected faces stretch, **refused** when a face would stop being planar),
  `erase_edges`, `erase_faces`, Form booleans.
- Converted to Direct (ADR 0012 amendment 2 §6, M7-19.4): the first Line / Rectangle /
  Circle / Arc / Polygon / Push/Pull / Offset click on a wall, floor, roof or ceiling in
  editing converts it. `set_geometry_source` refuses every other body (columns, beams,
  foundations, stairs, railings, family instances, MEP curves).
- Edit handles: triangle grips only on a Form's six bounding-box faces
  (`GripKind::FormFace`), axis-aligned; they scale the Form.
- Push/Pull commits on click-move-click; drag-release is M7-20.8 (open). A typed value
  after a commit amends it (ADR 0012 §5).
- Tab cycles drawing methods inside a tool (ADR 0012); Select has no Tab cycling of
  vertex / edge / face under the cursor.

## Decision

### 1. Which elements can be edited freely

Converted to Direct (ADR 0012 amendment 2 §6) extends from walls, floors, roofs and
ceilings to **columns, beams, foundations, stairs and railings** (their category and
type are kept, as for walls; quantities come from the solid, M5-2.1). Form is always
free.

**Family freeform editing (owner D1).** Double-clicking a loadable family instance
(door, window, furniture, MEP fitting or equipment) opens its family for freeform
editing. Before the first edit Ferro warns once per family: "Parametric parameters of
this family will be lost, and every other instance of this family and its types will
change shape too", with the instance count. On *Continue* the family's geometry becomes
Direct (its parameters that drive geometry are dropped, identity and data parameters
stay) and is edited with every tool of this ADR; Finish saves it back to the family and
regenerates every instance (one undo step). The family link is kept: instances stay
`FamilyInstance`s of the same `Family`, nothing is converted to Form, and the family
still round-trips to Revit through the add-in (its free geometry written as family
free-form solids). *Cancel* on the warning changes nothing. MEP curves (pipes, ducts,
cable trays, conduits) are system elements, not families, and are not edited freely in
this ADR.

### 2. Element editing shows sub-elements

Double-click an element (or *Edit* in its radial menu) enters editing (glossary:
Element editing / Form editing). In editing, the Select tool picks **sub-elements**
(vertex, edge, face) of that element only:

- Hover pre-highlights the sub-element under the cursor in this priority: vertex
  (within 6 px), edge (within 4 px), face.
- **Tab** cycles the candidates under the cursor (face → its nearest edge → that edge's
  nearest vertex → back), as Revit Tab-selection; the status bar names the candidate.
  Inside a drawing tool Tab keeps cycling methods (ADR 0012).
- Click selects, Shift+click adds or removes, Ctrl+click adds, drag-box selects
  (left-to-right inside, right-to-left crossing), Ctrl+A all of the element. Double-click
  a face selects the face and its edges (SketchUp).
- Move (M), Rotate, Scale on a sub-selection run `move_geometry` (and its rotate / scale
  siblings, §6), connected faces stretching.
- **Axis locks** while moving: the arrow keys lock to model X (→, red), Y (←, green),
  Z (↑, blue), as SketchUp; ↓ locks to the **parallel / perpendicular of an edge**:
  hover an edge then press ↓ (or Shift while the magenta "Parallel to edge" inference
  shows) to move along that edge's own direction. A second press releases the lock.

### 3. Shape handles move faces; Push/Pull makes volume

- Every planar face of an element in editing shows a **shape handle**: a filled
  triangle at the face's centroid pointing along its outward normal (Revit massing
  shape handle). Dragging it **moves the face** along its normal
  (`move_geometry { faces: [f] }`): adjacent faces follow and stretch, the face count
  stays the same. On non-axis faces the handle follows the face normal, not the box
  axes. The old bounding-box FormFace grips are replaced.
- The **Push/Pull** tool **extrudes**: `push_pull_face` adds the side faces of a new
  volume (or cuts into the solid), as SketchUp. Ctrl toggles "new starting face"
  (SketchUp). The two never swap meaning, and the tooltip says which one runs.

### 4. Controlled drags: commit on release (owner D2)

A drag of Push/Pull, Move (of elements or sub-elements), a shape handle, Rotate or Scale
feels like Revit and SketchUp:

- While the button is held only a **ghost preview** of the result is drawn (ADR 0017
  amendment 1); the document does not change during the drag.
- Snapping and inference are the full set of ADR 0012 and `ferro-snap` (endpoints,
  midpoints, on face / edge, axis and parallel / perpendicular inferences, references
  to other elements, the arrow-key locks of §2), as strong as in drawing tools.
- **Typing while the button is held** goes to the VCB and fixes the exact value; the
  ghost shows that value.
- **Release commits** one transaction: with the typed value if one was typed, else as
  dragged. Esc while the button is held cancels and commits nothing.
- Click-move-click keeps working (first click starts, second commits). After a commit
  a typed value still amends it (ADR 0012 §5). Push/Pull double-click on a face repeats
  the last distance (SketchUp); Ctrl toggles a new starting face.
- A drag shorter than the click tolerance stays a click (M7-20.8).

### 5. Draw on a face splits it

Line, Arc (every variant), Rectangle, Circle, Polygon and Freehand drawn on a face of a
Direct element or Form imprint at once: an edge-to-edge line or arc splits the face in
two; a closed loop inside a face makes an inner face. Each piece is then picked and
Push/Pulled on its own. Arcs stay arcs on screen (tessellated by the shared segment
count) and are one curve edge for selection.

### 6. Non-planar results

`move_geometry` refuses a move that bends a face today. Owner D3: as SketchUp, a bent
planar face is folded into triangles automatically; the new edges are soft (drawn
smooth, hidden in shaded styles, selectable in editing). A fold that would make the
solid self-intersect is refused with a failure code and the ghost turns red with the
reason in the hint.

### 7. Ribbon creates BIM elements; the Tool Strip edits shape

- The Ribbon (Architecture, Structure, Systems, Annotate, Massing…) holds only tools that
  **create or configure elements with BIM data** (Wall, Floor, Door, Column, Roof, Form
  by type…) and project / view commands.
- The **Tool Strip** (SketchUp's toolbar) holds the freeform tools that **edit shape
  after creation**: Line, Freehand, Arc, Shapes ▸ (Rectangle, Circle, Polygon), Push/Pull
  Tools ▸ (Push/Pull, Thicken Faces), Follow Me, Offset, Move, Rotate, Scale, Flip
  Along ▸ (red, green, blue), Construction ▸ (Tape, Dimension, Protractor, Text, Axes,
  Reset Axes), Section Plane, Eraser, Paint, Solid Tools ▸ (Subtract, Unite, Intersect,
  Trim, Split, Outer Shell, Intersect Faces). A flyout (▸) button runs the member used
  last; its corner arrow lists the members. The flyouts keep the strip to 16 buttons, so
  it fits a 900 px high window. There is no Select button (ADR 0010 §4): the Ribbon's
  Modify button selects. Drawing on empty space with a Tool Strip tool creates a Form
  (generic model), as today.
- The Ribbon's *Modify* tab keeps Revit's modify commands (Align, Mirror, Trim, Join,
  Cut, Split…). A function appears in one place per area; the command registry test
  (ADR 0022) checks that no Tool Strip shape tool sits in a Ribbon create panel.

### 8. SketchUp tool gap list (owner item 4e)

Default SketchUp tools (2024–2026 Make / Pro toolbars) against Ferro, read from
`tools/mod.rs` `ToolKind` on 2026-11-30:

| SketchUp tool | Ferro | Gap → TREE |
|---|---|---|
| Select (with Ctrl / Shift / Ctrl+Shift, triple-click) | Select | sub-element select, Tab, triple-click connected → M7-24.4 |
| Line | Line | draw on face splits (verify) → M7-24.6 |
| Freehand | — | new tool → M7-24.10 |
| Arc, 2-Point Arc, 3-Point Arc, Pie | Arc | verify every variant on faces → M7-24.6 |
| Rectangle, Rotated Rectangle | Rectangle | Rotated Rectangle method → M7-24.10 |
| Circle, Polygon | Circle, Polygon | verify inscribed / circumscribed, segment count `12s` |
| Push/Pull | Push/Pull | drag (M7-20.8), commit on release, Ctrl new face, double-click repeat → M7-24.5 |
| Follow Me | — | new: sweep a face along a path → M7-24.11 (kernel) |
| Offset | Offset | verify on faces and edges |
| Move (with Ctrl copy, arrow locks, Alt auto-fold) | Move | sub-elements, arrow locks, auto-fold (D3) → M7-24.4 |
| Rotate | Rotate | sub-elements (rotate geometry) → M7-24.4 |
| Scale (grips, Ctrl about centre, Shift uniform) | Scale | sub-element scale, grips → M7-24.4 |
| Flip Along | Mirror | Flip Along red / green / blue axis entry → M7-24.10 |
| Tape Measure (guide lines, guide points, rescale model) | Tape | guide lines and points as Form / view guides, rescale → M7-24.10 |
| Protractor | — | new: angle guides → M7-24.10 |
| Dimension, Text, 3D Text | Dimension, TextNote | 3D Text (extruded glyphs into a Form) → M7-24.12 |
| Axes | — | new: drawing axes (`DrawPlane` override) → M7-24.10 |
| Section Plane | Section | ok |
| Eraser (Shift hide, Ctrl soften) | Eraser | soften / smooth edges, hide edge → M7-24.12 |
| Paint Bucket (Alt sample, Ctrl connected, Shift all) | Paint | modifiers → M7-24.10 |
| Solid tools: Outer Shell, Intersect, Union, Subtract, Trim, Split | Unite, Subtract, Intersect | Outer Shell, Trim, Split → M7-24.11 |
| Intersect Faces (with model / selection / context) | — | new: imprint intersections without boolean → M7-24.11 |
| Orbit, Pan, Zoom, Zoom Window, Zoom Extents, Previous | partial | Zoom Window, Previous view → M7-24.13 |
| Position Camera, Walk, Look Around | — | M7-24.13 |
| Sandbox: From Contours, From Scratch, Smoove, Stamp, Drape, Add Detail, Flip Edge | — | later (site, needs toposolid ADR) |
| Make Group / Component | Form, families | groups are deferred (D-71); unchanged |

Popular extensions to cover (behaviour only, no code taken):

| Extension | What we adopt | TREE |
|---|---|---|
| Joint Push Pull (Fredo6) | thicken / offset many faces along their normals | M7-24.11 (kernel) |
| RoundCorner (Fredo6) | 3D fillet / chamfer of solid edges | M7-24.11 (kernel) |
| Curviloft | loft between curves, skin a contour | later, with M5-9 surfaces |
| FredoScale / Shape Bender | taper, twist, bend along a curve | later |
| Vertex Tools, SubD | soft selection, subdivision | later |
| Selection Toys | select by type, layer, material in editing | M7-24.13 |
| CleanUp³ / Solid Inspector² | merge coplanar faces, find holes; Ferro: `ferro-cli check` + a *Clean up* command | M7-24.12 |
| Weld / Make Faces | join curves (exists: merge), faces from closed edges | M7-24.12 |

New verbs proposed for the tools above (each gets an MCP tool, bim-model registers):
`follow_me` (face + path → Form solid), `intersect_faces`, `outer_shell`, `trim_forms`,
`split_forms`, `thicken_faces`, `fillet_edges`, `chamfer_edges`, `soften_edges`,
`rotate_geometry`, `scale_geometry` (`create_guide` withdrawn by amendment 1 §8). Names become stable on acceptance.

### Owner decisions (2026-11-30)

- **D1.** Family instances: freeform editing of the family, link kept, with the warning
  (§1). Not the recommended options (open the family editor, or convert to Form).
- **D2.** Commit on release with ghost preview and typing while held (§4), not a wait
  for Finish.
- **D3.** Auto-fold into soft triangles (§6).
- **D4.** Everything in one wave, the tool gaps of §8 included.

## Alternatives considered

- Make shape handles run Push/Pull. Rejected: the owner asked to keep moving a face and
  extruding a volume separate, as Revit masses and SketchUp do.
- A new editing mode separate from Element editing. Rejected: one double-click, one mode,
  as Revit's and SketchUp's users expect.

## Consequences

- bim-model: `set_geometry_source` for five more bodies; new commands of §8 after kernel
  work.
- families: Direct family geometry, the warning's data (instance count), regeneration
  of every instance; interop: free-form solids in the Revit add-in round trip.
- core-geometry: arc imprint, auto-fold triangulation with soft edges and its refusal
  code, sub-element transforms.
- kernel: sweep, edge fillet / chamfer, thicken, outer shell, intersect faces.
- drawing-tools: sub-element picking, Tab, axis locks, shape handles, commit on release.
- app-ui: Ribbon / Tool Strip split, registry test, Tool Strip layout.
- ai-agents: schemas for every new verb; interop: no format change expected (Direct
  bodies already save); qa-release: UI scripts for each owner item.

## Amendment 1 (2026-12-01, coordinator, from the M7-24.2 audit)

The drawing-tools audit (`docs/tools/freeform-audit.md` on `m7/drawing-freeform-audit`,
build `4f21179`) found conflicts and unstated details. Decisions:

1. **Double-click enters Element editing for every element** (§2 wins over ADR 0010 §8
   and its amendment (g), which sent a typed wall / floor to Type editing). A Form still
   enters Form editing. **Type editing is entered by *Edit Type*** (Properties palette,
   radial menu, the contextual Ribbon tab, and an *Edit Type* button on the Element editing
   banner), never by double-click, as in Revit. In Element editing a parametric wall,
   floor, roof or ceiling is picked by sub-element like a Form; the first sub-element
   transform or face drawing converts it to Direct through the M7-19.4 path (its own undo
   step, *Cancel* undoes both). Glossary *Type editing* and *Element editing* updated.
2. **Shape tools stay active after a commit** (SketchUp): Push/Pull, Line, Arc,
   Rectangle, Circle, Polygon, Offset stay in the tool for the next pick, so the Push/Pull
   double-click repeat (§3) is reachable; Esc or Space returns to Select. Ribbon BIM tools
   and Move / Rotate / Scale keep their current rule (ADR 0017).
3. **Modifiers in editing** (§2 made exact, SketchUp): click replaces, **Ctrl+click adds**,
   Shift+click toggles, Ctrl+Shift+click removes. macOS uses Option for Ctrl here only if
   the platform keymap already maps it so (ADR 0022 keymap targets).
4. **Arcs on faces** need the core-geometry half of M7-24.6: `imprint_face` takes arc
   segments and keeps each as one curve edge; the tool stops sending `arc_points`
   polylines.
5. ***Edit free* on an element that cannot convert yet** is disabled with the reason
   ("Columns can't be edited freely yet"), never a no-op message; it converts once
   M7-24.3 adds the body.
6. **Owner item 4 a–d** maps to §1 (4a), §2 (4b), §3 (4c), §4 (4d), as the audit read it.
7. **Circle segment count** (`12s`) and **N-sided Polygon** (inscribed / circumscribed,
   `6s`) join the M7-24.10 tool gaps.
8. **No `create_guide`.** "Guide" is a listed non-synonym (glossary, ADR 0003): Tape guide
   lines and points are `ReferenceLine` / `ReferencePoint` elements made by
   `create_reference_line` / `create_reference_point` (ADR 0003 §1); a Protractor guide is
   a `ReferenceLine` through a point at an angle. The UI may say "Guide" in the SketchUp
   keymap only. The §8 verb list drops `create_guide`.
9. **Axes** set a per-view axis frame (a `Plane`: origin, X, Y) that `ferro-snap`'s axis
   inference and arrow locks use; it is app state, not saved, like `DrawPlane`. Saving it
   with a view (SketchUp keeps axes in the model) needs a `View` field and is left for a
   later ADR if users ask.

10. **Push/Pull "new starting face"** (§3, §4; from drawing-tools M7-24.5). `push_pull_face`
   gains an optional argument **`new_start_face: bool`** (stable string, default `false`;
   omitted when false). When true, the pushed face is not stretched from where it is: its
   boundary edges stay in place as a ring and a new segment of side faces is added from
   there (SketchUp's Ctrl with Push/Pull), so the body gains faces even where the side faces
   were coplanar with the push direction. Lineage: the pushed face keeps its id, the ring of
   new side faces is *created*. It applies to Forms and Direct bodies; on a parametric
   element (the semantic push / pull path) `new_start_face: true` is refused with the
   existing `ferro.model.wrong_type`, because the tool converts the element first
   (amendment 1 §1). The tool's Ctrl toggles it.

## Amendment 2 (2026-12-01, coordinator, `CurveEdge`, from core-geometry for M7-24.6.1)

`topo::Body` edges are straight segments and a body has no per-edge data, so "an arc stays
one curve edge" (§5, amendment 1 §4) needs new body state. Accepted as proposed by
core-geometry:

1. **Term `CurveEdge`**: a run of body edges that facet one exact curve (an `Arc` today),
   kept with that curve; picked, snapped and dimensioned as one edge. Non-synonyms: Welded
   edge, Polyline edge, Edge group, Smooth edge (soft edges stay the separate flag of
   M7-24.7).
2. **Data.** `Body.curve_edges: BTreeMap<CurveEdgeId, CurveEdge { curve: Curve, edges:
   Vec<EdgeId> }>`, file key **`curve_edges`** (stable string), `#[serde(default,
   skip_serializing_if = "BTreeMap::is_empty")]`: additive, old files load unchanged.
   `CurveEdgeId` comes from the body's single id counter (D-25) and is never reused.
   **`FORMAT_VERSION` 10 → 11** (interop's format review, 2026-12-01; corrects the first
   wording, which expected no bump): a format-10 reader ignores the unknown key, so opening
   a new file in an older build and saving it would drop the arcs silently; with the bump
   older builds refuse the file with `ferro.io.version` (the rule of format 7 `pinned` and
   format 9 `mirrored`). Migration `v10_to_v11` is a no-op step, landing with
   `curve_edges` in the same merge.
3. **Rules** (core-geometry, `topo/body.rs`, `algo/imprint.rs`):
   - facets follow `Curve::tessellate()` with the facet `TessellationSpec` (ADR 0014),
     unless the tool gives a segment count (amendment 1 §7);
   - `Body::rebuild` keeps a `CurveEdge` while all its edges survive, and drops it
     otherwise (its edges become plain edges);
   - an imprint that cuts a `CurveEdge` splits it in two with `Arc::sub_arc`, reported in
     `Lineage` (`curve_edges_created` with the parent, `curve_edges_deleted`);
   - `Body::validate` checks that the edges are contiguous and that their vertices lie on
     the curve within `VERTEX_TOL` **plus the sagitta of the facet chord** they sit on: a
     vertex made by cutting a facet lies on the chord, not on the curve (spec 02 §2.6 rule 4,
     confirmed 2026-12-01 from the M7-24.6.1 implementation);
   - a rigid move of all of a `CurveEdge`'s vertices moves its curve with them; any other
     move of its vertices makes its edges plain edges;
   - Push/Pull and face Move copy a `CurveEdge` on the moved face's boundary to the new
     face as one `CurveEdge` with its curve translated by the pull vector, recorded in
     `curve_edges_created` with the source as parent (M7-24.6.5).
4. **API.** `algo::imprint_curves(body, face, &CurveChain)` (lines and arcs). The
   `imprint_face` command gains an optional `curves: CurveChain` beside `points`, exactly
   one of the two, and an optional **`segments`** (facet count for the curves, amendment 1
   §7; omitted → the facet `TessellationSpec`) (both or neither of `points` / `curves` is refused by `AnyCommand::from_tool` as bad arguments,
   the existing path; no new failure code); the MCP schema gains `curves` (ai-agents leaf).
5. **References.** An `EdgeReference` (ADR 0027) to an edge of a `CurveEdge` resolves to
   the `CurveEdge`. `snap_body` in the kernel snaps to the exact arc (later kernel leaf).


## Amendment 3 (2026-12-03, coordinator, solid tool verbs, from bim-model for M7-24.11.1.1)

§8 accepted the names; this fixes their arguments before the first one is released, and
withdraws one name that duplicates an existing command. Every verb is one transaction, its
MCP tool has the same name, failures are `ferro.kernel.*` from the kernel call plus the
codes the sibling commands already use (`ferro.ops.same_element`, an unknown element, face
or edge). Lengths are mm inside, user units at the MCP edge. Ids of faces and edges are
those of `push_pull_face` / `erase_edges`.

1. **`trim_forms` withdrawn.** SketchUp *Trim* is target − cutter with the cutter kept,
   which is `subtract_forms {target, cutter, keep_cutter: true}`; the Trim tool runs that.
   A second command name for the same change would be a synonym (05 §5.5).
2. **`outer_shell {target, other?, keep_other?: false}`**: the target Form's body becomes the
   outer shell of target ∪ other (void shells and solids inside voids dropped; ids of
   target kept); `other` deleted unless `keep_other`. Without `other`, the target alone is
   cleaned the same way (`Kernel::outer_shell_of`). Output as `unite_forms`.
3. **`split_forms {target, other}`**: target becomes target − other, other becomes
   other − target, and a new Form holds target ∩ other (category, phase, workset, design
   option and material of target). A side piece that comes out empty deletes its element.
   No overlap: `ferro.kernel.empty_result`. Output: `element`, `other`, `common`,
   `deleted`, `lineage`.
4. **`intersect_faces {target, other}`**: imprints the face-face intersection lines on both
   bodies, no volume change (SketchUp *Intersect Faces*). Not a boolean: the boolean is
   `intersect_forms`. No intersection: `ferro.kernel.empty_result`. Output: `edges` per
   element, `lineage`.
5. **`chamfer_edges {element, edges, distance, second_distance?}`** and
   **`fillet_edges {element, edges, radius}`**: as `chamfer_curves` / `fillet_curves`, on
   solid edges of one Form. Output: `element`, `lineage`, `faces`.
6. **`thicken_faces {element, faces, distance}`**: the faces move together along their
   normals by `distance` (signed, + outward) as one joined set, side faces made at the set's
   boundary (SketchUp Joint Push Pull). Output: `element`, `lineage`, `faces`.
7. **`follow_me {element, face, path}`**: `path` is `{edges: [...]}` (edges of the same Form)
   or `{curve: id}` (a model curve); the face's profile is swept along the path and the
   result united into the same Form (SketchUp *Follow Me*). Output: `element`, `lineage`,
   `faces`.
8. **Names without a noun.** `outer_shell` and `follow_me` keep SketchUp's tool names (§8);
   the glossary lists both as whole names, not as new verbs to reuse.
9. **Files.** bim-model puts these commands in its own `ops/solid_commands.rs` and
   `ops/solid_commands_tests.rs` (not in core-geometry's `form_commands.rs`), registered in
   `ops/commands.rs`.
10. **Selection Toys row of §8** (2026-12-03, HQ): *select by type in editing* means select
    faces, edges or corners of the edited element (M7-24.13); *select by material* waits for
    per-face materials (M6-3); *layer* is dropped, Ferro has no layer concept (worksets and
    categories cover it).
11. **Family freeform editing through the Form commands** (2026-12-03, director; from
    drawing-tools' pre-read of M7-24.16, option (a)): `push_pull_face`, `offset_face`,
    `move_geometry`, `imprint_face`, `erase_edges`, `erase_faces` (and `rotate_geometry` /
    `scale_geometry` once M7-24.7 lands) accept a `FamilyInstance` whose `Family` is Direct
    as `element`. The command maps its picks and vectors into the family's frame, edits the
    family's Direct form, and regenerates every instance, as **one undo step per command**,
    so Undo and amend-after-commit keep working; *Finish* only leaves editing (it no longer
    saves, §1 is amended). Face and edge ids are the family form's. No new verb.
    **Which instances** (wording amended 2026-12-03, Brain, from bim-model's M7-24.25.3
    question): an instance of a Direct family edits the family form as above; `push_pull_face`
    on a parametric door or window instance keeps the existing parameter push / pull
    (`semantic_push_pull`, M5: width, height, sill); any other instance of a family that is not
    Direct is refused with `ferro.family.not_direct`.
    **Warning** (§1 made exact): once per family; editing an instance of a family that is
    already Direct starts without asking.


## Amendment 4 (accepted 2026-12-03 by the director; proposed by coordinator with bim-model, soft and hidden edges, Clean up, Make Faces; HQ split of M7-24.12)

- **Status:** Accepted (director 2026-12-03) with choices (i) two sets in `Body`, (ii)
  `smooth_group` derived from soft edges, (iii) `merge_coplanar_faces` leaves loose edges.

`topo::Body` keeps no per-edge state except `curve_edges` (amendment 2). Soft is implicit
today: ferro-scene `visible_edges` skips an edge between two faces of one `Face.smooth_group`
(fold, extrude). Groups are transitive, so one edge can't be softened without softening every
edge between the joined faces, one edge of a curved surface can't be made hard again, and
nothing says *hidden*. Amendment 2 kept "soft edges the separate flag of M7-24.7"; this adds
it. Three verbs are new (`hide_edges`, `merge_coplanar_faces`, `create_faces`); §8 named only
`soften_edges`.

1. **Terms** (05 glossary):
   - **Soft edge:** an edge of a Form body drawn only in editing and in wireframe (not in
     shaded or hidden-line styles); the faces on either side shade as one surface.
     Non-synonyms: Smooth edge, Welded edge.
   - **Hidden edge:** an edge not drawn in any style except editing, where it is drawn dashed
     and stays pickable; it doesn't smooth shading. SketchUp *Hide* on an edge; not the
     element hiding of ADR 0021. Non-synonym: Invisible edge.
2. **Data** (core-geometry, `topo::Body`): `soft_edges: BTreeSet<EdgeId>` and
   `hidden_edges: BTreeSet<EdgeId>`, file keys **`soft_edges`** and **`hidden_edges`**
   (stable strings), `#[serde(default, skip_serializing_if = "BTreeSet::is_empty")]`. An edge
   is in at most one set. `Face.smooth_group` is derived: after any change to `soft_edges`,
   the faces connected through soft edges form one smooth group (connected components,
   numbered deterministically from the lowest face id). fold, extrude and sweep insert the
   soft edges they make into `soft_edges`; `Body::rebuild` softens nothing new (a spec
   `smooth_group` is not a reason to soften an edge). Edge ids follow lineage as today: a command that keeps
   an edge id keeps its flag, an erased edge leaves both sets, and an edge the kernel or a
   rebuild makes anew is neither soft nor hidden: only fold, extrude and sweep record soft edges, a
   rebuild does not soften a new edge between two faces of one group, and an imprint line or a
   boolean cut across a softened surface is drawn, as in SketchUp (HQ 2026-12-03). A rebuild from face specs reuses edge ids by
   vertex pair, so it keeps flags; an edge gets a new id only when a command splits or joins
   it (`imprint_face` splitting an edge, *Clean up* joining collinear pieces), and then its
   flag is lost by this rule. M7-24.12.1 pins it with a `push_pull_face` test (a kept id
   keeps the flag) and an `imprint_face` split test (the pieces come back visible).
   Known limit: a hard edge whose two faces stay connected through other soft edges (one
   seam of a cylinder ring) is drawn, but shading across it stays smooth, because the faces
   are still one group.
3. **Format** (interop): `FORMAT_VERSION` 13 → 14 (renumbered 2026-12-05: 13 is the local
   copy's `worksharing` table, M7-15.2.3, already written by main builds; interop takes the
   next free number if the order changes), for amendment 2's reason: an older build
   would drop the sets on save without a word. Migration 13 → 14 writes `soft_edges` from
   today's edges between two faces of one smooth group, so old files draw unchanged. The
   load path (`From<BodyFile>`) fills an empty `soft_edges` the same way, as a fallback for a
   body with no key; both give the same set, and the migration is the canonical place.
   **Shared step** (HQ 2026-12-03): another unreleased change that needs a file key shares
   this one 13 → 14 step instead of taking its own number, as format 9 did for wave 3:
   whichever lands first creates 14, the others add their keys and their part of the migration
   to the same step (one migration function per step). M7-15.1.4 needs none (worksets are in
   format 9; interop checked); M7-15.2.3, the local copy's `worksharing` table (ADR 0020 §10),
   took 13 on its own before this amendment's keys landed.
4. **Drawing** (viewport-render): `visible_edges` draws neither set in shaded and hidden-line
   styles; it draws soft edges dashed in wireframe and in editing, and hidden edges only in
   editing (dashed, pickable). Smooth normals come from `smooth_group` as today.
5. **Verbs** (bim-model, `ops/edge_commands.rs`, registered in `ops/commands.rs`; each one
   transaction and one undo step, an MCP tool of the same name (ai-agents), the ids of
   `push_pull_face` / `erase_edges`; an unknown element or edge is refused as `erase_edges`
   refuses it):
   1. **`soften_edges {element, edges, soft?: true}`**: adds the edges to `soft_edges`
      (`soft: false` removes them). An edge without exactly two faces:
      `ferro.model.invalid_parameter_value`. Softening a hidden edge un-hides it. Output:
      `element`, `edges`, and with `soft: false` also `still_soft`: the edges made hard whose
      two faces stay one smooth group through other soft edges (the known limit of §2; drawn,
      shading still smooth). Those are listed, not refused.
   2. **`hide_edges {element, edges, hidden?: true}`**: adds the edges to `hidden_edges`
      (`hidden: false` shows them again). Hiding a soft edge un-softens it. Output:
      `element`, `edges`.
   3. **`merge_coplanar_faces {element, faces?}`** (*Clean up*, SketchUp CleanUp): every edge
      between two faces in one plane (`math::tol`) is erased; with `faces`, only edges among
      those faces. Vertices left between two collinear edges are dropped. The merged face
      keeps the id of its largest piece; the others go to `lineage` as deleted. Loose edges
      (no face) stay: `erase_edges` removes them, and `create_faces` needs them. Nothing to
      merge is not an error: no change and no undo step, output `faces: []`. Output:
      `element`, `faces` (the merged-into ids), `lineage`.
   4. **`create_faces {element, edges?}`** (*Make Faces*, SketchUp Make Faces): every closed
      planar loop of loose edges in the body, or of the given edges, gets a planar face; a
      loop inside a new face becomes its hole. Non-planar loops are skipped and listed. No
      loop at all: `ferro.kernel.empty_result`. Named with the standard verb `create`, not
      `faces_from_edges`, to keep `verb_noun` (05 §5.5). Output: `element`, `faces`,
      `skipped`.
   The Eraser modifiers (Ctrl: `soften_edges`; Ctrl + Shift: `soften_edges soft: false`;
   Shift: `hide_edges`) and *Unhide edges* on the edited Form (`hide_edges hidden: false`
   over all its hidden edges; a single hidden edge can also be picked in editing and shown
   with `hide_edges hidden: false`) are app entries for these verbs, not new verbs.
   Review notes from bim-model on 4747a52, folded in: `still_soft` (§5.1), *Unhide edges*,
   and flags lost when an edge is split or joined (§2, reworded from bim-model's build on 22d884b:
   a rebuild does not renumber).
6. **No undo step without a change** (spec 04 §4.3 rule 4, added by bim-model with
   M7-24.12.1): a command that leaves the document unchanged commits no transaction and makes
   no undo step, for every command, not only the verbs here. It changes the behaviour of
   existing commands that can end with nothing done: `divide_curves` without a split no longer
   adds an undo step.
7. **3D Text** stays in M7-24.12 for a later leaf, with its own amendment.
8. **Split** (TREE M7-24.12): .1 bim-model, the verbs plus the `topo::Body` changes (the
   sets, the derived groups, the loop-to-face routine), with core-geometry reviewing the
   `topo/` part; .2 interop, the format; .3 ai-agents, MCP; .4 viewport-render, drawing;
   .5 drawing-tools, the Eraser modifiers and *Unhide edges*; .6 app-ui, the registry rows.
9. **Choices for the director** (recommendation first, as in bim-model's proposal; all
   three recommendations accepted 2026-12-03):
   (i) two sets in `Body`, not one `edge_display` map; (ii) `smooth_group` derived from
   soft edges (one source of truth), not kept separate; (iii) `merge_coplanar_faces` leaves
   loose edges.

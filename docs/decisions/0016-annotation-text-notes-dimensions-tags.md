# 0016. Annotation: text notes, dimensions, tags

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** §3.9 (annotation left to Revit), §3.11 (views), chapter 4
  (commands, failure codes), §6.3 / §6.4 (Revit, IFC), D-20 (glossary),
  D-72 (tool contract), ADR 0003 §2 (dimensions), ADR 0010 §7 (edit handles).
  Related: ADR 0012 (free-3D grammar), 0013 (families), 0014 (curves),
  0015 (element set), 0017 (mirror / align), 0018 (type edits).

## Context

The owner wants every Revit element cloned, drawn as freely as in SketchUp.
Annotation is part of that set (catalog
[Datums and annotation](../catalog/revit-elements.md#datums-and-annotation)):
text notes, dimensions and tags. The radial menu already reserves text
commands: "text bold / italic / case wait for a text element" (M7-4.1). The
owner asked for Bold, Italic, Case and size on the radial menu.

What exists:

- §3.9 leaves "documentation (views, sheets, annotation)" to Revit. ADR 0003
  §2 already amended it for *model* dimensions: a two-point `Dimension`
  element of category `Dimensions`, command `create_dimension` (M6-2, not
  built yet; `Category` has no `Dimensions` variant today).
- Views exist (§3.11, D-33): `View3D`, `PlanView`, `SectionView`, with a
  camera that orbits. Views have **no scale** and there are no sheets.
- "Tag" already means a user visibility tag (D-74, `ParamValue::Tags`,
  `View.hidden_tags`). Revit's annotation tag (door tag, room tag) is a
  different thing and cannot reuse the word alone.
- The app draws text only through egui (`painter.text`) with egui's default
  fonts, which have no bold or italic faces.

Constraints: `ferro-core` stays pure and has no font metrics, so the
document cannot know a text's extent. Revit has two kinds of text: the
view-specific `TextNote` (`OST_TextNotes`, owned by one view) and Model Text
(an extruded 3D solid in category Generic Models). IFC4 has `IfcAnnotation`
with `IfcTextLiteralWithExtent` and `IfcTextStyle`. Its text model has a
`TextTransform` (`uppercase`, `lowercase`, `capitalize`) that matches our case
options one for one.

## Decision

### 1. Scope (amends §3.9 and extends ADR 0003 §2)

1. Annotation that belongs to Ferro's own views and model is in scope:
   text notes, dimensions and annotation tags. **Sheets, title blocks,
   schedules on sheets and view scale stay with Revit**, as before.
   *Update (ADR 0021): view scale moves into Ferro as `View.scale`;
   sheets, title blocks and schedules on sheets stay with Revit.*
2. Three categories are added to the closed `Category` enum (ADR 0015 keeps
   them in its list unchanged):

   | Category | Revit | IFC4 |
   |---|---|---|
   | `TextNotes` | `OST_TextNotes` | `IfcAnnotation` (`ObjectType` `TEXT`) |
   | `Dimensions` (ADR 0003) | `OST_Dimensions` | `IfcAnnotation` (`ObjectType` `DIMENSION`) |
   | `AnnotationTags` | `OST_<Target>Tags` (`OST_DoorTags`, `OST_RoomTags`…), else `OST_MultiCategoryTags` | `IfcAnnotation` (`ObjectType` `TAG`), only when asked (§7) |

3. Annotation elements have no body solid, no materials and **no phases**
   (`ferro.model.not_phased`, as levels). They can be inside a design
   option's option layer like any element. They are selectable, pinnable,
   hideable per view and by category.

### 2. Annotation scope: view or model

Every annotation element has an `AnnotationScope`:

- `view` (Revit `OwnerViewId`): it belongs to one `View` and shows only in
  that view. The view is an element reference (ids in memory, uids in files,
  `visit_element_refs`). **Deleting the view deletes its view annotation in
  the same transaction** (Revit behaviour). `ferro.model.not_a_view` if the
  id is not a view.
- `model`: it lives in 3D, shows in every view (unless hidden), and gets a
  `level_id` from the elevation rule of ADR 0012 (for IFC containment).

`View.hidden_elements` (today "only elements with geometry and levels") is
extended to accept annotation elements.

### 3. `TextNote`

A `TextNote` (category `TextNotes`, Revit `TextNote`) is an element with a
`TextNoteType` and this body:

| Field | Type | Meaning |
|---|---|---|
| `content` | `String` | Text as typed, UTF-8, `\n` for line breaks; 1 to 4096 chars after trimming trailing whitespace |
| `scope` | `AnnotationScope` | §2 |
| `origin` | `Point3` (mm) | Anchor point; the text box is placed around it by `align` |
| `facing` | `camera` \| `plane { x_dir: Vec3, up: Vec3 }` | `camera`: upright, always faces the screen (SketchUp screen text). `plane`: lies in the plane spanned by `x_dir` (baseline) and `up` |
| `align` | `{ horizontal: left \| center \| right, vertical: top \| middle \| bottom }` | Which point of the text box is at `origin` (Revit Horizontal / Vertical Align) |
| `width` | `Option<Length>` | Wrap width (Revit box text); `None` = no wrap |
| `leaders` | `Vec<Leader>` (0 to 16) | §3.4 |
| `format` | `TextFormat` overrides | §3.2; unset fields come from the type |
| `height` | `Option<Length>` | Height override; unset = the type's |

#### 3.1 `TextNoteType`

A system type, like `WallType` (body tag `text_note_type`; Revit
`TextNoteType`). It is not an ADR 0013 `FamilyType`, which is only for
loadable families. It holds
`font` (a name; the app falls back to its bundled font), `height`
(Length), `size_basis` (`TextSizeBasis`), `format` (`TextFormat`),
`leader_arrowhead` (`arrow` \| `dot` \| `tick` \| `none`), `background`
(`opaque` \| `transparent`). New documents get "2.5 mm" (paper, the default),
"3.5 mm" and "5 mm" types (ISO 3098 heights). Type commands follow ADR 0018
(`create_text_note_type`, `set_text_note_type`).

#### 3.2 `TextFormat` and `TextCase`

`TextFormat` = `bold`, `italic`, `underline` (bools) and `case`
(`TextCase`: `as_typed` \| `upper` \| `lower` \| `title`).

- Format applies to the **whole note** in this ADR. Per-run formatting
  (Revit `FormattedText` runs) is reserved for later; `content` stays plain.
- Case is a **display transform**: `content` is never rewritten. A pure
  function `model::text_note::display_text(content, case)` gives the shown
  string, so the app, IFC and Revit export agree. Upper / lower use Unicode
  case mapping (Vietnamese diacritics included); `title` upper-cases the
  first letter of each whitespace-separated word and leaves the rest as
  typed (CSS / IFC `capitalize`).

#### 3.3 `TextSizeBasis`

- `paper`: `height` is the printed height in mm. Views have no scale yet,
  so paper text is drawn at a **constant screen size**: 1 paper mm = 1 mm
  on screen at 100 % UI scale. When view scale lands (with sheets, not in
  this ADR) the model height becomes paper × scale.
  *Update (ADR 0021): views get a `scale`; plan, section and parallel 3D
  views draw paper text at paper × scale, perspective views keep the
  constant screen size.*
- `model`: `height` is the real height in the model (mm); it gets smaller
  as the camera moves away.

Defaults: `view` scope → `paper`; `model` scope → `model`. Any combination
is allowed. Limits: paper 0.5 to 100 mm, model 1 mm to 100 m
(`ferro.annotation.invalid_text_height`).

#### 3.4 `Leader`

`Leader { end: Point3, elbow: Option<Point3>, side: left | right | auto }`
(Revit `Leader`, `TextNoteLeaderTypes`). The end is free (not attached to
an element) in this ADR. `end` within `VERTEX_TOL` of `origin` →
`ferro.annotation.leader_too_short`; more than 16 →
`ferro.annotation.too_many_leaders`.

#### 3.5 Extent and snapping

The document stores no text extent (core has no font metrics). The app
measures the shown text for picking, selection boxes and grips. Snapping
uses `origin`, leader ends and elbows as endpoints; the text is not a face.

#### 3.6 Extruded model text

Revit Model Text (a 3D solid of letters) is **not** in this ADR: it needs
glyph outlines in core (a new dependency). Reserved as a later ADR; the
catalog row stays P2. ADR 0015 §5 (wave C) points here and reserves the
names `create_model_text` / `set_model_text`.

### 4. Commands and MCP tools

Each command has an MCP tool with the same name (5.5). Lengths take the
usual `length()` schema (number = mm, or a string with units).

| Command | Does |
|---|---|
| `create_text_note` | `content`, `type` (optional: the default type), `scope` (`{"view": id}` or `"model"`), `origin`, optional `facing`, `align`, `width`, `leaders`, `format`, `height`. Returns `{element}` |
| `set_text_note` | `text_note` + any of the fields above; `null` clears an override (`format.bold: null` → from the type) |
| `create_text_note_type`, `set_text_note_type` | Per ADR 0018 |
| `create_dimension` | Extended, back-compatible (§5) |
| `set_dimension` | New (§5) |
| `create_annotation_tag`, `create_annotation_tags` | One tag / Revit *Tag All* (§6) |
| `set_annotation_tag` | Head position, leader, orientation, type |

Existing commands apply: `move_elements` moves `origin`, leader points and
elbows; `rotate_elements` rotates them and a `plane` facing (a `camera`
facing only moves); `copy_elements`, `delete_elements`, `set_pinned`;
`scale_elements` scales positions and, for `model` basis, the height
(paper text keeps its size, as Revit). `mirror_elements` and
`align_elements` (ADR 0017) mirror / align positions but keep text readable
(never mirrored glyphs), as Revit.

Failure codes (new area `annotation`): `ferro.annotation.empty_text`,
`ferro.annotation.text_too_long`, `ferro.annotation.invalid_text_height`,
`ferro.annotation.invalid_text_frame` (`x_dir` or `up` zero, or parallel),
`ferro.annotation.leader_too_short`, `ferro.annotation.too_many_leaders`,
`ferro.annotation.not_a_text_note`, `ferro.annotation.not_taggable`,
`ferro.annotation.dimension_reference_lost` (a warning, §5), plus the usual
`not_found`, `not_a_view`, `pinned`.

### 5. Dimensions (extends ADR 0003 §2)

ADR 0003's two-point model dimension stays valid; files and scripts that use
it keep working. The `Dimension` body gains:

1. `kind` (`DimensionKind`): `aligned` (ADR 0003, default), `linear` (along
   a given direction, e.g. plan X / Y), `angular`, and later `radial`,
   `diameter`, `arc_length` (after ADR 0014 curves).
2. `references`: a list of `DimensionReference`, each either
   `point { at: Point3 }` (ADR 0003) or
   `element { element, anchor }`, an **associative** reference. `anchor` is a
   stable, named string per category (wall `location_start`,
   `location_end`, `face_exterior`, `face_interior`, `core_exterior`,
   `core_interior`; level and grid `datum`; opening `center`,
   `edge_left`, `edge_right`), never a topological index. On regenerate
   the dimension re-reads its anchors. When one is gone, the dimension
   keeps its last points and reports `ferro.annotation.dimension_reference_lost`
   as a warning. Deleting a referenced element turns its reference into a
   point at its last position (Revit deletes the dimension; Ferro keeps
   the information, the warning says so).
3. `scope` (§2) and a plane normal (ADR 0003 "3D dims on inferred plane"
   stored explicitly).
4. A `DimensionType` (Revit `DimensionType`): text height, font, size
   basis and format as `TextNoteType`, tick mark (`arrow`, `tick`, `dot`),
   witness-line gap and extension. Units and rounding come from
   `ProjectUnits`.
5. Text override, prefix and suffix (Revit *Replace with text*, *Prefix*,
   *Suffix*); the measured value is always derived, never stored.
6. **Not in this ADR:** EQ and locks (they are constraints; own ADR), spot
   elevations / coordinates / slopes (names `SpotDimension` reserved,
   P2). Temporary dimensions on selection (M6-7) stay app state; *make
   permanent* runs `create_dimension`.

### 6. Annotation tags

An `AnnotationTag` (category `AnnotationTags`, Revit `IndependentTag` /
`RoomTag`) shows data of one tagged element:

- `tagged`: an element reference (not a `Host`; Revit
  `TaggedLocalElementId`). Deleting the tagged element deletes its tags in
  the same transaction (Revit behaviour). Not taggable (types, materials,
  views, other annotation) → `ferro.annotation.not_taggable`.
- `scope` (§2; Revit tags are always view-specific, `model` is a Ferro
  extension), `head: Point3`, `facing` as text notes, `leader: bool` with
  an optional free `end` / `elbow` (default: attached to the element's
  location).
- An `AnnotationTagType` (a system type like `TextNoteType` until loadable
  annotation families exist; ADR 0013 reserves `kind: annotation`) holds the label: an ordered list of parameter keys (a mark, the type name;
  a built-in *Mark* key per category is added in the wave 1 build, Revit
  `ALL_MODEL_MARK`) with prefix / suffix, its text height and
  format, and a frame (`none`, `box`, `circle`, `ellipse`). The shown
  label is derived on regenerate, never stored. New documents get one type
  per taggable category of ADR 0015 (mark for doors / windows, name and
  number for rooms, type mark for walls).
- `create_annotation_tags` tags every untagged element of the given
  categories in a view (Revit *Tag All*), one transaction.

### 7. Interop

**Revit (§6.3).**

| Ferro | Revit |
|---|---|
| `TextNote`, view scope | `TextNote.Create(doc, viewId, position, width, text, TextNoteOptions)` in the mapped view; `AddLeader`, `Leader.End` / `Elbow`; alignment and rotation from `align` / `facing` |
| `TextNoteType` | Duplicated `TextNoteType` (`TEXT_FONT`, `TEXT_SIZE` in feet, `TEXT_STYLE_BOLD` / `ITALIC` / `UNDERLINE`, `LEADER_ARROWHEAD`) |
| `format` overrides | `FormattedText.SetBoldStatus` / `SetItalicStatus` / `SetUnderlineStatus` / `SetAllCapsStatus` on the whole text |
| `height` override | A type duplicated per height ("<type> 3.5 mm"); Revit has no instance size |
| `case` `lower` / `title` | The transformed string is sent (Revit has only All Caps); the original `content` and `case` stay in `FerroElement` storage so a re-sync restores them |
| `TextNote`, model scope | A `TextNote` in the plan view of its level when that view is sent, else not sent with `ferro.revit.model_text_not_sent` |
| `Dimension` with element references | `doc.Create.NewDimension(view, line, ReferenceArray)` from the anchors' Revit `Reference`s |
| `Dimension` with point references only | Not sent, `ferro.revit.dimension_not_sent` (Revit needs references) |
| `AnnotationTag` | `IndependentTag.Create` (rooms: `NewRoomTag`) with the first loaded tag family of that category |

*Amendment (proposed 2026-12-03, coordinator, from interop's M7-7.13.6; HQ chose the new code over folding; waiting for the director, since stable strings are permanent):*
- **Mapped view.** Ferro views are not sent to Revit (M5-22), so the *mapped view* of a
  view-scope annotation is the Revit plan view of its Ferro plan view's level. The add-in
  finds it, as it already does for room separation lines.
- **New code `ferro.revit.annotation_not_sent`** (one warning with a count), for
  annotation Revit cannot take:
  - (a) a text note or tag scoped to a section or 3D view, until views are mapped;
  - (b) a tag whose tagged element is not sent (a model curve, a void, a reference line).
- The two existing codes keep their meaning: `model_text_not_sent` for model-scope text
  and `dimension_not_sent` for point-only dimensions. Nothing is skipped silently.

Import from Revit brings `TextNote`s of imported views as view text notes;
tags and dimensions are imported when their references resolve.

**IFC (§6.4).** Model-scope text notes and dimensions are exported by
default; view-scope annotation and tags only with the export option
`view_annotation` (IFC has no views). Each is an `IfcAnnotation` contained
in its storey (`IfcRelContainedInSpatialStructure`), representation
`Annotation` / `Annotation` context:

- text: `IfcTextLiteralWithExtent` (`Literal` = `display_text`, `Path`
  `RIGHT`, `BoxAlignment` from `align`, extent measured with the bundled
  font's metrics at export), styled by `IfcTextStyle` with
  `IfcTextStyleFontModel` (`FontFamily`, `FontStyle` `italic`, `FontWeight`
  `700` for bold, `FontSize` = height in mm; *correction 2026-12-03, from
  interop's M7-7.13.6: IFC4 rule `IfcFontWeight.WR1` allows only `normal`,
  `small-caps` and `100`–`900`, so the earlier `bold` was invalid*) and `IfcTextStyleTextModel`
  (`TextAlign`, `TextDecoration` `underline`, `TextTransform` `uppercase` /
  `lowercase` / `capitalize`);
- leaders and dimension lines: `IfcGeometricCurveSet` of `IfcPolyline`s;
- uid as `GlobalId` and `Pset_FerroCommon.FerroUid`, as other elements.

IFC import (M4 roadmap) reads `IfcAnnotation` text literals back as model
text notes.

**File format.** New bodies and categories need a format bump (interop
owns `FORMAT_VERSION` and assigns the numbers of all M7 ADRs in merge order,
ADR 0013 §6); one bump may be shared with the other M7 ADRs.

### 8. Rendering

- `ferro-scene` gets a pure `DrawRecord` for annotation: anchor, facing,
  shown string (after `display_text`), format, height and basis, leader
  polylines. No GPU or font types in the scene.
- **Wave 1: egui overlay.** `camera` facing and `paper` basis text is
  drawn by the viewport with the egui painter after the 3D pass and before
  edit handles: always on top (annotation is not hidden by geometry, as
  Revit), crisp at any zoom, cheap. Leaders, dimension lines and tag
  frames are drawn the same way (projected polylines). Underline is a
  line under each text row.
- **Wave 2: scene text.** `plane` facing with `model` basis is drawn in the
  3D pass as glyph quads from the font atlas, depth tested, so text on a
  face looks painted on it. Until then it is drawn as overlay text
  rotated to the projected baseline.
- **Fonts.** `ferro-app` bundles one OFL sans family with regular, bold,
  italic and bold-italic faces that covers Vietnamese (proposed: Noto Sans),
  registered in egui. Unknown font names fall back to it. No font in core.

### 9. Drawing and editing UX

**Text tool** (Annotate group of the ribbon, Revit shortcut `TX`), following
the free-3D grammar of ADR 0012. Methods in Tab order:

1. *Revit*: click a point → type. View text, paper size, `camera` facing
   in a 3D view, the view plane in plan and section views.
2. Drag a box → wrapped text with that width.
3. Click a point on an element or face (leader end), then the text point
   → text with a leader (SketchUp text tool).
4. Click a face → model text lying on the face (`plane`, `model` basis);
   Shift locks the baseline direction; `h=` sets the height.

While typing, an in-place editor sits at the note: **Enter** is a new line;
**✓ by the cursor, Ctrl / Cmd + Enter or a click outside** commits one
`create_text_note`. **Esc** cancels the note being typed (it never
commits); a second Esc leaves the tool. Typed letters, Space and `FE` stay
text (ADR 0012 amendment 2, which replaced this section's earlier "Esc
commits typed text" exception). Ctrl / Cmd +
B, I, U toggle the whole note's format in the editor.

**Edit handles** (ADR 0010 §7) on a selected text note:

- Radial menu, text commands first (owner's request): **Bold**,
  **Italic**, **Underline**, **Case ▸** (As typed, UPPER, lower, Title),
  **Size ▸** (1.8, 2.5, 3.5, 5, 7 mm and a typed value), **Align ▸**
  (left, center, right), **Leader ▸** (Add, Remove all), **Edit text**,
  then the common Move, Copy, Rotate, Mirror, Delete, Pin. Each item is one
  `set_text_note`; with several notes selected, one `set_text_note` per
  note in one transaction (one undo step).
- Grips: origin (→ `move_elements`), wrap width (→ `set_text_note`
  `width`), leader end and elbow, and a rotation grip for `plane` facing.
- **Double-click edits the text in place** (Revit). This is an exception
  to ADR 0010 §8: text notes enter type editing from the Type panel, not by
  double-click.

Dimensions and tags get the same radial items that apply (Size, Bold,
Italic, Case on their text; *Replace with text* for dimensions; *Leader*
for tags) and grips on the dimension line, text and witness ends.

## Alternatives considered

- **Annotation stays with Revit (keep §3.9).** Rejected: the owner wants
  every Revit element in Ferro, and SketchUp users expect text and
  dimensions in the model.
- **Two elements, `TextNote` (view) and `ModelText`.** Rejected: one
  element with an `AnnotationScope` is simpler for tools, agents and the
  radial menu; extruded Model Text, which really is different (a solid),
  is deferred to its own ADR.
- **Name the tag element `Tag` and its command `create_tag`** (catalog
  gap list). Rejected: "Tag" is the user visibility tag (D-74). Revit's API
  name `IndependentTag` reads poorly; `AnnotationTag` is clear and maps to
  it.
- **Store case-transformed text.** Rejected: switching back to "as typed"
  would lose the original casing.
- **Store text extents in the document.** Rejected: core has no font
  metrics and results would depend on the font installed.
- **All text in the 3D pass from the start.** Better for text on faces,
  but needs a glyph pipeline before anything is visible; the overlay ships
  first and stays for paper text.
- **Per-character formatting now.** Revit supports runs, but the owner asked
  for whole-note toggles on the radial menu; runs can be added without
  breaking the plain `content`.
- **Delete a dimension when a referenced element is deleted** (Revit).
  Rejected for now: keeping it as point references loses nothing and the
  warning tells the user.

## Consequences

- `Category` grows by three (`TextNotes`, `Dimensions`, `AnnotationTags`)
  with Revit and IFC mappings; chapter 3 (§3.9 rewritten, §3.11 hidden
  elements, new §3.x Annotation), chapter 4 (commands, `annotation` codes)
  and chapter 6 change in the wave 1 build.
- Deleting a view or a tagged element now deletes dependent annotation;
  `visit_element_refs` learns the new references.
- `ferro-app` gains bundled font files (licence file shipped); no new crate
  dependency in `ferro-core`.
- The Revit bridge has to resolve anchors to Revit `Reference`s; until it
  does, associative dimensions are not sent.
- The catalog's `create_tag` becomes `create_annotation_tag`.
- D-register entry D-85 ("Annotation: text notes, dimensions, tags in
  Ferro's views and model; sheets stay with Revit"); §3.9 now points here.

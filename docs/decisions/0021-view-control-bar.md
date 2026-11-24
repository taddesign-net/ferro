# 0021. View Control Bar

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave build)
- **Date:** 2026-11-24
- **Affects:** D-90 (this ADR), D-33 (views), D-49 (render styles), D-69 (detail levels),
  D-74 (visibility), ADR 0006 (phases, combinations), ADR 0010 (workspace;
  this ADR is its §7 amendment), ADR 0016 §3.3 (paper text), ADR 0020
  (worksharing), chapter 3 §3.11, chapter 5 (glossary)

## Context

Revit puts a *View Control Bar* at the bottom of every view window: scale,
detail level, visual style, sun path, shadows, crop view, show crop region,
temporary view properties, temporary hide / isolate (the sunglasses, with a
cyan frame round the view), reveal hidden elements (the light bulb, with a
magenta frame), worksharing display and analytical model. The status bar
next to it holds the active workset and the design option pickers. The
owner asked for this bar under Ferro's viewport, with show / hide,
design options, worksharing and the rest.

Ferro already has parts of it, spread over the ribbon *View* tab and the
Project Browser: `DisplayStyle`, hidden elements and tags, phase and phase
filter on the `View` element (foundation §3.11), a stored but undrawn
`SectionBox`, and a combination that the app keeps as app state
(`app/design_options.rs`) while `View.design_options` is reserved. Views
have no scale (ADR 0016 §3.3 draws paper text at a constant screen size),
no detail level (D-69 is accepted but not built), no crop region and no
visibility by category (D-74).

Two kinds of state must stay apart, as in Revit:

- **View state** is part of the document: saved, undoable, shared, readable
  and settable by agents. It changes only through `set_view` (one undo
  step per change).
- **App state** is the user's working state for the session: never saved,
  never in undo, invisible to agents and to other users. Revit's temporary
  hide / isolate and reveal hidden elements are app state (they are lost
  when the project closes).

## Decision

### 1. The bar

The *View Control Bar* is a one-row strip, 24 pt high, at the bottom of
the *Viewport* dock tab, under the viewport and above the status bar (the
View tabs of the ADR 0010 amendment §4 are on top of the same dock tab).
It belongs to the active View and changes with the View tab. Controls are
icon buttons (22 pt, `ui/icons.rs`), each with a tooltip naming it in
glossary words, and a popup menu where the control has choices. Left to
right, in Revit's order:

| # | Control | Kind | State | Saved in |
|---|---|---|---|---|
| 1 | Scale `1:100` (shown as text) | menu | view | `View.scale` (new, §3) |
| 2 | Detail level | menu coarse / medium / fine | view | `View.detail_level` (new, §3) |
| 3 | Display style | menu wireframe / hidden line / shaded / X-ray | view | `View.display_style` (exists) |
| 4 | Sun path | toggle, **disabled** | — | — |
| 5 | Shadows | toggle, **disabled** | — | — |
| 6 | Crop view | toggle | view | `View.crop_view` (new, §3) |
| 7 | Show crop region | toggle | view | `View.show_crop_region` (new, §3) |
| 8 | Temporary view properties | menu | app | §6 |
| 9 | Temporary hide / isolate | menu | app | §4 |
| 10 | Reveal hidden elements | toggle | app | §5 |
| 11 | Section box | toggle | view | `View.section_box_active` (new, §3) |
| 12 | Worksharing display | menu | view | `View.worksharing_display` (ADR 0020 §2.8; §7) |
| 13 | Analytical model | toggle, **disabled** | — | — |

At the right end of the bar, as Revit's status bar pickers, three combo
boxes act on the active View or on the app:

| # | Picker | State | Saved in |
|---|---|---|---|
| 14 | Phase and phase filter (`New Construction · Show All`) | view | `View.phase`, `View.phase_filter` (exist) |
| 15 | Design option: the combination shown, one option per set, and *Edit option…* | view (combination) + app (option edited) | `View.design_options` (exists, reserved) |
| 16 | Active workset | app (per user) | ADR 0020 |

A picker with nothing to pick (no phases, no option sets, a document that
is not workshared) shows its value dimmed and opens the matching dialog
(Phases, Design options, worksharing) instead of a list. Controls that do
not apply to the view type are disabled with a reason, never hidden, so
the bar does not move (table in §8). Disabled controls carry their reason
in the tooltip (app-ui rule): sun path and shadows *"Needs the sun from
`SiteLocation` and a shadow pass in the renderer (later ADR)"*; analytical
model *"Needs the structural analytical model (later ADR)"*.

The ribbon *View* tab keeps its display style buttons; they and the bar
call the same functions, so they always agree. Labels use glossary words:
*Display style*, not *Visual style* (glossary).

### 2. Which control writes what

- Every **view state** change is one `set_view` command, one undo step,
  labelled with the control's name ("Detail level: fine"). Agents can do
  the same through the MCP tool `set_view`; nothing new is needed for
  them to read it (`get_element` on the view).
- **App state** is held per open View tab (keyed by the view's id) in
  `ferro-app`, cleared when the tab or the file closes. It is not saved,
  not in undo, not sent through Ferro Link and never written to the
  document. No command is added for it.
- Like today (§3.11), a document without views gets its default 3D view
  created by the first view state change, in the same undo step.
- In a workshared document (ADR 0020 phase 2) every view state change,
  including the combination and the worksharing display, edits the
  `View` element, so it needs ownership of that view's workset
  (`workset/view/<uid>`, ADR 0020 §3.1), as in Revit. App state needs no
  ownership.

### 3. New `View` fields

All are optional in files (old files read with the defaults) and settable
by `create_view` and `set_view` under the same names. Every field is an
error on a view type that does not have it (`ferro.model.invalid_view`,
"a field the view type does not have", as today).

| Field | Type | View types | Default | Meaning |
|---|---|---|---|---|
| `scale` | `u32` | all | `100` | The *n* of the view scale 1 : *n* (Revit `View.Scale`), 1 to 100 000. Plan, section and parallel 3D views draw paper-basis text (ADR 0016 §3.3), dimension ticks, tag frames and line patterns at paper size × *n*. Perspective 3D views ignore it and keep paper text at a constant screen size. Out of range → `ferro.model.invalid_view` |
| `detail_level` | `DetailLevel` | all | `medium` | Coarse / medium / fine (Revit `ViewDetailLevel`, D-69): which family geometry is drawn (ADR 0013 detail visibility) and how layered elements draw in cut (coarse: outer outline and one fill; medium and fine: every `CompoundLayer`; fine adds the details D-69 lists when they exist) |
| `crop_region` | `Option<CropRegion>` | `plan_view`, `section_view` | `None` | The view's crop rectangle (Revit *Crop Region*), §3.1 |
| `crop_view` | `bool` | `plan_view`, `section_view` | `false` | Clip what is drawn to the crop region (Revit *Crop View*) |
| `show_crop_region` | `bool` | `plan_view`, `section_view` | `false` | Draw the crop region's frame, selectable, with grips (Revit *Crop Region Visible*) |
| `section_box_active` | `bool` | `view_3d` | `true` | Whether the stored `section_box` limits the view (Revit *Section Box* check box). Off keeps the box, so turning it on again restores it |
| `hidden_categories` | `Vec<Category>` (sorted, unique) | all | empty | Categories hidden in this view (Revit Visibility / Graphics category check boxes; D-74 visibility by category). `set_view` takes `hide_categories` / `unhide_categories` like `hide` / `unhide`. Categories whose elements are never drawn (`views`, `phases`, `design_options`, `worksets` of ADR 0020, `piping_systems`, `duct_systems`, `electrical_systems` of ADR 0019) cannot be hidden → `ferro.model.not_hideable`. Visibility by workset is `workset_visibility` (ADR 0020 §2.6), not a category |

Rules:

- `crop_view` or `show_crop_region` turned on with no `crop_region` makes
  the app send, in the same `set_view`, a region around the elements drawn
  in the view plus 5 % per side (Revit makes the crop the view's extents).
  Agents must send a region; `crop_view: true` without one is
  `ferro.model.invalid_view`.
- Turning the section box on in a view without one makes the app send a
  `section_box` round the visible elements' bounds plus 5 % per side, as
  Revit does.
- The default `section_box_active: true` keeps today's files meaning the
  same: a stored box was active. It is saved only when off.
- *Integration note (wave 3, owner feedback "Section Box must remember
  where it was cutting"):* `section_box_active` was built ahead of the
  rest of M7-16.2 on `m7/w3-edit-ux`, with exactly the name, default and
  meaning above; at the wave 3 merge the single copy kept is the `View`
  field of M7-16.2 (`View.section_box_active`, set through `set_view`'s
  view settings), not a `View3D` variant field. The ribbon's *Section Box* (and later control 11) toggles
  it with one `set_view`: off keeps the box, on restores it; only a 3D
  view without a box gets the 5 % auto box. *Clear section* still removes
  plane and box. The section plane has no such flag: its *Hide* stays app
  state (the plane is kept while hidden).
- Combination: the design option picker writes `View.design_options`. The
  app's combination (app state today, `app/design_options.rs`) moves into
  the view, as ADR 0006 *Consequences* already plans; the option being
  edited stays app state.

#### 3.1 `CropRegion`

`CropRegion { min: [f64; 2], max: [f64; 2] }` (mm), a rectangle in the
view's own plane: for a plan view, model x / y; for a section view, the
section plane's right and up directions measured from its point. `min <
max` on both axes by more than `SHORT_CURVE_TOL`, finite, else
`ferro.model.invalid_view`. Non-rectangular crops (Revit *Edit Crop*) and
crops of 3D views are not in this ADR. Crop regions are not exported to
IFC (views are not exported).

### 4. Temporary hide / isolate (app state)

The sunglasses menu (Revit names):

- *Isolate category* / *Hide category*: the categories of the selection.
- *Isolate element* / *Hide element*: the selection.
- *Reset temporary hide / isolate* (enabled while one is active).
- *Apply hide / isolate to view*: turns the temporary state into view
  state with one `set_view`: hidden elements → `hide`, hidden categories →
  `hide_categories`; an isolate hides every other hideable element (or
  category) of the view. Then the temporary state is reset.

Behaviour:

1. Several hides add up; an isolate replaces the temporary state.
   Combining it with the view's own hidden elements is "hidden if either
   hides it".
2. Temporarily hidden elements are not drawn, not pickable, not snapped
   to, not selected by box or *Select all*, and leave the selection when
   hidden. Hiding never re-meshes (viewport-render rule).
3. Elements created while an isolate is active are added to it, so the
   user sees what was just drawn (Revit does the same). Deleted elements
   drop out of the sets.
4. While anything is temporarily hidden the viewport has a **cyan frame**
   (2 pt, inside the edge) with the label *Temporary Hide/Isolate* at its
   top left, and the sunglasses button is highlighted.
5. Keys (Revit shortcuts): `HH` hide element, `HI` isolate element, `HC`
   hide category, `HR` reset. The permanent hide, bound to `HH` / `HR`
   today, moves to `EH` (hide in view, element) and `VH` (hide in view,
   category), as in Revit; *Unhide all* stays in the menu. New keymap
   targets: `temporary_hide`, `temporary_isolate`,
   `temporary_hide_category`, `temporary_isolate_category`,
   `reset_temporary_hide`, `reveal_hidden`, `hide_category`. Existing
   target names (`hide`, `unhide_all`) keep their meaning; only the default
   letters change.
6. Type editing (ADR 0010 §8) ghosts on top: an element hidden temporarily
   stays hidden while a type is edited.

### 5. Reveal hidden elements (app state)

The light bulb toggles a mode of the active View tab (`RH`):

1. The viewport gets a **magenta frame** with the label *Reveal Hidden
   Elements*. Visible elements draw ghosted (the type-editing ghost
   style); every element hidden in the view by `hidden_elements`,
   `hidden_categories`, `hidden_tags` or the temporary state draws in
   magenta, translucent, and is pickable.
2. With a hidden element selected, the contextual menu offers *Unhide
   element* and *Unhide category*: one `set_view` (`unhide` /
   `unhide_categories`), or a change of the temporary state for a
   temporarily hidden one. An element hidden by a tag shows *Hidden by tag
   <name>* and offers *Show tag*.
3. Elements hidden by `workset_visibility` (ADR 0020 §2.6) are revealed
   too, labelled *Hidden by workset <name>*, with *Show workset* (one
   `set_view` of `workset_visibility`). Elements of a **closed** workset
   are not revealed (not loaded, ADR 0020 §2.7).
4. Not revealed: elements hidden by the phase (`future`, `past`, phase
   filter *hidden*), elements outside the shown combination, elements
   outside the section box or crop region, voids. Revit does not reveal
   these either; the tooltip says so.
5. Leaving the mode (bulb, Esc with no tool active, switching View tab)
   returns to normal drawing; selection of hidden elements is cleared.

### 6. Temporary view properties (app state)

Revit applies a view template for a while. Ferro has no view templates yet
(D-33 lists them), so the menu has:

- *Enable temporary view properties*: the app takes a copy of the view
  state; every bar or ribbon change then edits the copy only (no
  `set_view`, no undo step) and the viewport gets a **purple frame** with
  the label *Temporary View Properties*.
- *Restore view properties*: drops the copy.
- *Apply temporary properties to view*: one `set_view` with the
  differences, then leaves the mode.
- *Temporarily apply template…*: disabled, *"Needs view templates (D-33,
  later ADR)"*.

The camera is not part of it (orbiting never writes, §3.11).

### 7. Worksharing display (view state) and active workset (app state; ADR 0020)

Worksharing itself, its `Workset`, ownership and the names of the display
modes are ADR 0020's; this ADR fixes only their place and state kind.

- The *Worksharing display* menu (Revit: off, checkout status, owners,
  model updates, worksets) colours elements per mode with a legend in the
  viewport corner. It is **view state**, saved per view as Revit does:
  `View.worksharing_display` (ADR 0020 §2.8), written by one `set_view`.
  The modes `checkout_status`, `owners` and `model_updates` read
  ownership from the central (phase 2) and are disabled with a reason
  before it; the colours are display data, never document data. The menu
  is disabled with *"Needs worksharing (ADR 0020)"* until that lands and
  *"This project is not workshared"* in a document that is not.
- The *Active workset* picker (status bar position, Revit) names the
  workset new elements go to. It is the user's local state, never in the
  document. Its rules (default workset, editable worksets only) are ADR
  0020's.
- *Integration note (wave 3 build, 2026-11-24):* this section first made
  the worksharing display app state pending ADR 0020; ADR 0020 §2.8 saves
  it in the `View`, so it is view state here too. ADR 0020 also adds the
  `View` field `workset_visibility` (the V/G *Worksets* tab); neither is
  counted among the seven fields of §3.

### 8. Per view type

| Control | `view_3d` | `plan_view` | `section_view` |
|---|---|---|---|
| Scale | parallel only (perspective: disabled, *"Perspective views have no scale"*) | ✓ | ✓ |
| Detail level, display style | ✓ | ✓ | ✓ |
| Crop view, show crop region | disabled, *"Crop applies to plan and section views"* | ✓ | ✓ |
| Section box | ✓ | disabled, *"Section box applies to 3D views"* | disabled, same |
| Temporary view properties, hide / isolate, reveal hidden | ✓ | ✓ | ✓ |
| Worksharing display, pickers 14–16 | ✓ | ✓ | ✓ |

### 9. Drawing (viewport-render)

- Frames: cyan (temporary hide / isolate), magenta (reveal hidden), purple
  (temporary view properties) are **semantic colours** (ADR 0011 §4), named
  constants beside the axis and demolished colours, not theme colours.
  Several active frames nest (magenta outside, then cyan, then purple),
  each label on its own filled chip with white text (contrast ≥ 4.5).
- Section box: when active, drawn as a thin frame only while the view's
  section box is selected (click its frame) or the Section tool is
  active, with six face grips that run `set_view { section_box }` on
  release; drawing clips by the box (stored today, not drawn: §3.11).
- Crop region: clipped by `crop_view`; its frame drawn when
  `show_crop_region`, with four edge grips that run `set_view {
  crop_region }` on release.
- Scale and detail level change no meshes for elements without family or
  layer detail; they re-run only the annotation overlay and the cut fill.
  Hiding by category never re-meshes.

### 10. Icons

New `Icon` values in `ui/icons.rs`, drawn with egui shapes on the 24 × 24
grid after the brand rules (`brand/README.md`, ADR 0011 §5); no font
glyphs:

| Icon | Drawing |
|---|---|
| `ViewScale` | a ruler with three ticks (the scale text sits beside it) |
| `DetailCoarse` / `DetailMedium` / `DetailFine` | a wall cut drawn as one outline / two layers / three layers with hatch |
| `StyleWireframe` / `StyleHiddenLine` / `StyleShaded` / `StyleXray` | the isometric block as edges only / edges without hidden ones / shaded faces / translucent faces |
| `SunPath` | a sun disc on an arc |
| `Shadows` | the block casting a dark parallelogram |
| `CropView` | two crop corner marks |
| `CropRegion` | a dashed rectangle with corner grips |
| `TemporaryViewProperties` | a view frame with a small clock |
| `HideIsolate` | sunglasses (two lenses and a bridge) |
| `RevealHidden` | a light bulb |
| `SectionBox` | an isometric wire box with one grip |
| `WorksharingDisplay` | two overlapping user heads |
| `Workset` | three stacked sheets |
| `AnalyticalModel` | a stick frame with node dots |

`Phases` and `Options` icons are reused for pickers 14 and 15. The
highlighted (active) state of a toggle uses the accent (ADR 0011 §4).

### 11. Not in this ADR

Lock 3D view, reveal constraints, highlight displacement, render in the
bar (D-49 `RenderStyle` styles such as realistic or consistent colours
appear in the display style menu disabled with *"Needs RenderStyle
(D-49)"*), sun settings, view templates, non-rectangular crops, crops of
3D views, Visibility / Graphics overrides other than hiding a category.

### 12. Implementation notes (wave 3, M7-16.2, .5–.8, .13 part)

- **Shared fields.** `create_view` and `set_view` take the §3 fields
  through one flattened `ViewSettings` struct, so both validate the same
  way. The count of §3 fields is unchanged.
- **Section box toggle.** The bar's control and *View › Section Box* call
  the same `toggle_section_box`: with a box shown it writes
  `section_box_active: false` (the box is kept); with a stored box turned
  off it writes `true` (the box comes back where it was); with none it
  makes one round the selection or the drawn elements plus 5 %. Removing
  the box outright stays *Clear* on the section chip.
- **Keys.** `IC` (Revit default) runs *Isolate category* beside `HH`, `HI`,
  `HC`, `HR`, `RH`, `EH`, `VH`.
- **Temporary view properties (§6)** are shown disabled with their reason
  until M7-16.9.
- **Reveal hidden elements** draws view-hidden elements (ids, tags,
  categories, worksets, temporary) in the semantic magenta of the scene
  and ghosts the rest; phase-hidden elements and voids stay hidden.
  *Unhide element / category* is the bulb's context menu.
- **Active workset picker** shows *Not workshared* in a document without
  worksets and offers *Enable worksharing…* (Workset1 + Shared Levels and
  Grids, datums moved, one undo step).

## Alternatives considered

- **Everything as view state** (temporary hide saved in the view). Rejected:
  Revit's temporary hide exists precisely because it is not saved; saving
  it would fill files and undo history with throwaway steps and make other
  users see someone's isolate.
- **Everything as app state** (scale, detail level in the app only).
  Rejected: agents, exports and other users must see the same drawing; D-33
  says views carry style and filters.
- **Hide category by hiding its elements** (no `hidden_categories`).
  Rejected: elements added later would show, unlike Revit, and D-74 asks
  for visibility by category.
- **Section box by clearing `section_box`.** Rejected: the extents would
  be lost; Revit keeps them when the check box is off.
- **Put the bar in the status bar.** Rejected: it belongs to the view
  (Revit draws one per view window) and moves with the Viewport dock tab.

## Consequences

- bim-model: seven `View` fields, `DetailLevel`, `CropRegion`,
  `set_view` / `create_view` arguments, validation, references (categories
  are not elements: no change to `visit_element_refs`), spec 03 §3.11 and
  04.
- interop: new saved fields, additive with defaults; interop decides the
  format bump (Foundation 06). Views are still not exported.
- ai-agents: `set_view` / `create_view` schemas and `gen_python`.
- viewport-render: frames, reveal mode drawing, crop and section box
  clipping and grips, paper × scale for annotation.
- app-ui: `ui/view_control_bar.rs`, icons, keymap defaults, the
  combination moved to `View.design_options`.
- ADR 0016 §3.3: paper text is drawn at paper × `scale` in plan, section
  and parallel 3D views; constant screen size stays for perspective views.
- The default `HH` / `HR` letters change meaning (temporary instead of
  permanent hide); release notes must say so.

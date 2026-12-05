# 0022. Command registry

- **Status:** Accepted (2026-11-24, owner asked for it; review at wave build)
- **Amended by:** ADR 0038 §6 (`Run::ToolMethod(ToolKind, key)` replaces `tools::entry_method`, HQ #25; three `ELSEWHERE` rows for the interaction MCP tools)
- **Date:** 2026-11-24
- **Affects:** D-91 (this ADR), ADR 0010 §3 (Ribbon), §4 (Tool Strip) and its
  amendment §6 (Options Bar, type-to-search), ADR 0009 (plugin commands),
  chapter 5 (glossary)

## Context

The owner found functions with no button: they existed as a keymap target,
a palette entry or an MCP tool, but the Ribbon did not show them. Roof,
column, stair, grid, text note, dimension, tag and more could only be
reached from the command palette; the Ribbon's Roof / Column / Stair buttons
still said "arrives in milestone 3" while the commands had landed. The owner
asked for "a folder tree for the ribbon so every function always points to
the right entry, which forces features to be added and displayed", and for
function and UI never to be separate.

The cause was structural. The Ribbon (`ui/ribbon.rs`), the Tool Strip
(`ui/tool_strip.rs`), the Quick Access Toolbar, the File menu, the command
palette and type-to-search (`ui/command_search.rs`) each kept a hand-written
list. A new tool or command had to be added to each list by hand, and
nothing failed when one was forgotten.

## Decision

### 1. One table

`crates/ferro-app/src/ui/registry.rs` holds the **command registry**: every
user-facing function of the app is one **registry entry**
(`RegistryEntry`) with

| Field | Meaning |
|---|---|
| `id` | Stable snake_case id, never renamed once released (like a command name) |
| `label`, `long` | Ribbon / Tool Strip label; palette name when it differs |
| `icon` | A `ui::icons::Icon` drawn by the brand rules (ADR 0011 §5) |
| `tip` | Tooltip; the keymap shortcut or fixed shortcut is appended |
| `run` | What it runs: a keymap `Target` (tools and keymap commands), a palette create entry by id, an `AppCommand`, a menu head, a widget that draws itself, or *pending* with the reason |
| `aliases` | AutoCAD aliases (type-to-search) |
| `mcp` | The MCP tools (same `verb_noun` commands) it runs |
| `shortcut` | A fixed app shortcut (Ctrl+S) |

The enabled rule and the selected state are derived from `run`: a tool is
enabled by the drawing gate and selected while it runs; a keymap command or
an `AppCommand` has one exhaustive rule (`AppCommand::available`,
`AppCommand::is_on`) returning the disabled reason. A pending entry is shown
disabled with its reason (team rule: an unavailable feature is shown
disabled with its reason).

### 2. Placements are a tree of ids

The same file holds where entries appear, as ids:

```
RIBBON: Tab → RibbonGroup (caption, shown-when rule) → Slot
        Slot = Large(id) | Stack([id; 1..=3]) | Menu(head id, [id])
SELECT_GROUP, QUICK_ACCESS, TOOL_STRIP, FILE_MENU
```

Ribbon tabs: Architecture, Structure, Systems, Annotate, Massing, Modify,
Collaborate, View, Manage, AI, Plugins, and the contextual *Modify |
<Category>* tab. An entry may be placed several times (Paint on
Architecture and Massing); it is still one entry.

### 3. Everything is generated

The Ribbon, the Tool Strip, the Quick Access Toolbar, the File menu, the
command palette and type-to-search draw from the registry only. No other
file draws a Ribbon button; `ribbon.rs` and `tool_strip.rs` name no icon.
Clicking a button, choosing it in the palette and typing its alias run the
same `registry::invoke` → `run_search_action` → `run_target` /
`run_app_command` path. Dynamic content (plugin commands, views, levels,
elements) stays generated at run time and is not in the table.

### 4. Enforcement (tests fail the build)

`ui/registry/tests.rs`:

- every `ToolKind`, every keymap `Target`, every palette create entry and
  every `AppCommand` (parameters expanded) has **exactly one** entry;
- every entry has a Ribbon placement (a tab, the Select group, Quick
  Access or the File menu) and every tool is on a fixed tab; every placement
  names an entry; menu heads and stacks are well formed;
- every MCP tool of `ferro_tools::list()` is either in some entry's `mcp`,
  or in `ELSEWHERE` with where it lives: `Query` (read-only), `Agent` (agent
  plumbing), `Panel(name)` (edited in a panel that calls it), `Tool(how)`
  (run by a modifier or step of a tool, e.g. Eraser + Ctrl for `soften_edges`;
  added 2026-12-05, M7-24.12.6), or `Gap(task)` (a user verb with no UI yet). The `Gap` count may only go
  down (`MAX_GAPS`); tools that `ferro-mcp` lists outside `ferro_tools::list()` (the
  worksharing tools of ADR 0020 §8) are checked the same way. *Exception (2026-12-05,
  M7-15.2.15):* the 7 worksharing user verbs enter as `Gap("M7-15.2.8")` and raise
  `MAX_GAPS` from 2 to 9 once (built in M7-15.2.15, f3fb2834); `compact_central`
  (M7-15.2.17) enters the same way and takes it to 10 (Brain, 2026-12-05). The
  raise is temporary: M7-15.2.8 adds the worksharing commands and dialogs to the
  app (Save as central, Create local, Synchronize with Central, Reload Latest,
  Relinquish, Compact, editing requests), replaces the 8 gaps with entries and
  brings it back to 2. No other gap may use this headroom;
- ids are unique snake_case, aliases unique and upper case, every icon
  paints, and the Revit codes `WA` `DR` `WN` `MM` `AL` still run at once in
  type-to-search;
- no source file outside `ribbon.rs` calls `ribbon::small_button` /
  `large_button`, and `ribbon.rs` / `tool_strip.rs` name no `Icon::`.

### 5. The rule

A user function ships with its registry entry; the registry test enforces
it. A branch that adds a tool, a keymap target, a palette entry, an app
command or an MCP tool adds its entry, icon and placement in the same
branch, or the build fails.

## Alternatives considered

- **A checklist in the team doc.** It is what failed: nothing checks it.
- **Separate tables per surface with cross-checks.** Keeps six lists in
  step; the registry makes them one.
- **A data file (JSON / TOML) loaded at run time.** Loses the compiler's
  exhaustive matches on `AppCommand` and `Target`, and needs function
  pointers for widgets anyway.
- **Generating the Ribbon from `ferro_tools::list()`.** Many tools are not
  user verbs (queries, agent plumbing) and many functions are not MCP tools
  (view, layout, plugins); labels and icons are UI decisions.

## Consequences

- Adding a function is one entry plus one id in a placement; the palette,
  search, tooltip and shortcut come for free.
- Branches that add MCP tools (MEP, worksharing) must add entries or list
  the tool in `ELSEWHERE`; the merge fails otherwise. This is intended.
- The audit at the time of this ADR found these functions with no Ribbon
  button and gave each one: roof (by footprint, by extrusion), ceiling,
  column, structural column, beam, grid, reference plane, stair, railing,
  room, room separator, model line, door / window family placement, text
  note, dimension, annotation tag, new 3D view, export submenu entries as
  registry entries. It also added the Structure, Systems (pending: duct,
  pipe, cable tray, conduit), Annotate and Collaborate (pending: worksets,
  synchronize) tabs, and a Foundation button pending its command.
- `ELSEWHERE` lists the remaining gaps (Properties rows and Type panel
  editing for the ADR 0015 elements, arc wall method, Tag All, Load Family,
  Project Parameters, phase rename / delete); they are TREE tasks M7-17.4 to
  M7-17.9.

## Amendment 1 (wave 3 integration)

Merging wave 3 (free 3D drawing tools, foundations and curve edits, MEP,
View Control Bar and worksets, edit fixes, AI onboarding) applied §5 to
every branch:

- **Two more placements.** `TAB_ROW` is the right end of the tab row on
  every tab and holds only `ai_console` (label "AI"): the AI tab is gone,
  setup lives in the chat (ADR 0010, third AI amendment). `VIEW_CONTROL_BAR`
  lists the bar's controls in Revit's order (ADR 0021 §1); the bar draws
  each from its entry (icon, label, tooltip, pending reason). A new
  `Run::Bar` marks controls drawn only by the bar (scale, detail level,
  pickers…); they are not in the palette. The registry test counts both
  placements and scans `view_control_bar.rs` for every bar id and for no
  `Icon::`.
- **Tools replace palette defaults.** The ADR 0012 drawing tools of
  `m7/w3-free3d` (Level, Column, Beam, Grid, Reference Plane, Roof,
  Ceiling, Stair, Railing, Room, Text, Dimension) take over the entries of
  the same ids; their default-placement palette entries are removed.
  Structural column, roof by extrusion, room separator, model line, tag,
  door / window family placement, foundations and MEP runs keep palette
  defaults until their tools land.
- **New entries.** Foundation menu (isolated, wall, slab); Systems tab
  Pipe, Duct, Cable Tray, Conduit (no longer pending) and a Fittings group
  (cap open ends, regenerate fittings); Modify tab Curves menu running the
  ADR 0014 §7 curve edits on the selected model lines with fixed defaults
  (`AppCommand::CurveEdit`); Worksets (enable worksharing or open the
  Project Browser); the temporary hide / isolate, reveal hidden and hide
  category keymap targets.
- **Removed.** Chat settings, Connect agent, Propose / Apply directly and
  Accept / Reject proposal left the Ribbon with the AI tab; they live in the
  AI Console header and proposal card.
- **Gap cap.** The new MCP tools without UI yet (MEP and foundation type
  editing, MEP Properties rows, flex routing and connect, systems, trim)
  are `ELSEWHERE` gaps with their tasks; `MAX_GAPS` became 68 at this
  merge and may again only go down.

## Amendment 2 (wave 4: Ribbon laid out like Revit)

The owner asked for the tool layout "exactly like Revit, from big icons to
stacked icons — learn from Revit". This copies the *arrangement* only:
Ferro's own icons (ADR 0011 §5), names and drawing; no Autodesk asset.

- **Control kinds.** `Slot` gains Revit's controls: `Split(head, ids)` (a
  large split button: the head is a `Run::Menu` entry giving label and
  icon, the top part runs `ids[0]`, the arrow lists all `ids`), `Rows` of
  `Small` controls (small button, small split, small menu, combo box, check
  box), `Icons` (one to three rows of icon-only 16 pt buttons, label in the
  tooltip) and `Separator`. `Large` draws a 32 pt icon with its label on
  one or two lines, small buttons a 16 pt icon. A combo box lists entries
  with an on state and shows the one that is on; a check box needs an entry
  with an on state (`AppCommand::is_on`).
- **Group title bar.** Each `RibbonGroup` draws its caption in a title bar
  under its controls; `.launcher(id)` adds the dialog launcher arrow, which
  runs entry `id` (Manage › Settings opens Project settings). `.when(f)`
  replaces the struct literal for groups shown only for a selection.
- **Collapsing instead of scrolling.** The Ribbon keeps its fixed height.
  When a tab does not fit, its groups collapse from the right, only as many
  as needed (`ribbon::collapse_plan`), each into one large dropdown with
  the group's caption that opens the whole group below it (Revit). Widths
  are measured when a group is drawn and estimated before. The horizontal
  scroll bar stays only as the last resort for a window narrower than all
  groups collapsed. This closes "may come later" in ADR 0010 amendment §3.
- **Tabs in Revit's order:** Architecture, Structure, Systems, **Insert**,
  Annotate, **Massing & Site**, Collaborate, View, Manage, **Add-ins**,
  Modify, then the contextual *Modify | <Category>*. *Add-ins* is the
  former *Plugins* tab: Revit's tab name; the concept stays `Plugin`
  (glossary). Modify moved to the end, as in Revit.
- **Panels in Revit's order.** Architecture: Build (Wall ▾, Door, Window,
  Component ▾, Column ▾, Roof ▾, Ceiling, Floor ▾, curtain system / grid /
  mullion), Circulation (Railing ▾, Ramp, Stair), Model, Room & Area,
  Opening, Datum, Work Plane. Structure: Structure (Beam, Wall ▾, Column ▾
  with structural first, Floor ▾, Truss, Brace), Foundation (Isolated,
  Wall, Slab), Reinforcement, Datum, Work Plane. Systems: HVAC, Plumbing &
  Piping, Electrical, Fittings, Work Plane. Insert: Link, Import, Load from
  Library. Annotate: Dimension ▾, Text, Tag ▾. Massing & Site: the free 3D
  drawing tools, Model by Face, Model Site. View: Graphics, Create (3D View
  ▾, Section, Callout, Section Box…), Navigate, Windows (Switch Windows,
  Close Inactive, Tile Views, Reset layout, Panels). Manage: Settings
  (launcher), Phasing, Design Options. Modify and the contextual tab:
  Properties, Clipboard, Geometry (Cut, Join ▾ as a small split, Paint,
  Demolish, booleans), Modify (Align; Move / Copy / Rotate; icon rows
  Offset, Mirror, Trim/Extend, Split Element, Array, Scale, Pin, Unpin,
  Delete), View (Hide in View ▾), Measure, Create; the contextual tab adds
  Wall, Fittings and Curves when walls, MEP curves or model lines are
  selected.
- **Missing functions are shown, disabled with their reason** (team rule):
  57 `pending` entries (structural wall, by-face hosting, curtain
  elements, ramp, model text, model group (D-71), areas, openings, work
  planes, trusses, braces, reinforcement, MEP fittings by hand, flex runs,
  MEP equipment, links, CAD import, angular / radial / spot dimensions,
  Tag All, site, Visibility/Graphics, Thin Lines, camera, callout, tiled
  views, Project Parameters, Cut, Match Type, Trim/Extend, Split Element,
  Array, Create Similar). Each names the ADR or task it waits for. Two
  functions are new: *Switch Windows* (a widget listing the open View tabs)
  and *Close Inactive* (`AppCommand::CloseInactiveViews`, closes every View
  tab but the active one). The unused *Foundation* menu head was removed.
- **Tests.** `menus_and_slots_are_well_formed` checks every new kind (split
  and combo heads are `Run::Menu`, splits offer a choice, rows and icon rows
  are 1–3 high, combo and check items have an on state, launchers run an
  entry); `disabled_items_carry_a_reason_and_are_on_a_tab`;
  `tabs_follow_revit_order`; `collapse_plan_folds_the_last_groups_first`;
  the ignored `viewport_does_not_move_with_the_ribbon` also asserts that no
  tab overflows at 1024 and 1440 pt and that every disabled Ribbon entry
  gives a reason.
## Amendment 3 (wave 4: Properties and registry gaps, M7-17.4 to M7-17.9)

- **Property grid.** Properties rows of the ADR 0015 elements, openings,
  family instances, MEP curves and systems, worksets and every type the
  Type panel does not edit are generated, not hand-written:
  `ui/property_grid.rs` holds one schema per element body. A schema row
  names a value in the body's JSON (a pointer such as `/top/offset`), its
  kind (a quantity with its `QuantitySpec`, a count, text, yes / no, a
  choice of stable snake_case names, a level / material / MEP system type
  reference, or an action such as *Reverse*) and the argument of the
  element's own `set_<noun>` command. An edit builds that command with
  `AnyCommand::from_tool`, so it is one command and one undo step, and the
  panel holds no model logic. A row whose argument is a path
  (`profile/w`, `half_size/u`) sends the body's whole object with the one
  member changed; `keep` sends a related value along (`top_offset` with
  `top_level`). A quantity the body does not have is not a row (a circle
  profile has no width). Family instances and family types add one row per
  editable family parameter of their scope (`values` by name). The generic
  *Name* row is left out where the element's own command renames it
  (grids, reference planes, worksets, MEP systems, types), so names stay
  unique by that command's rule.
- **Type properties.** Below the grid, the type of the selected element
  is shown with its rows (`set_<noun>_type`, ADR 0018) and *Duplicate…*,
  which runs `create_<noun>_type` with the type's values under the first
  free name `"<name> 2"`, `"<name> 3"`… and switches the element to the copy
  in one undo step (`duplicate` in `ui/property_grid.rs`). Walls and floors
  keep the Type panel (layers). ADR 0018's rule gave stairs and railings
  their missing `set_stair_type` and `set_railing_type`.
- **Windows.** `ui/manage_windows.rs`: *Phases* (Manage tab; rename,
  dates, Up / Down, Delete, Merge back / Merge on: `set_phase`,
  `delete_phase`, `create_phase`), *Project Parameters* (Manage tab,
  `set_parameter_definition` as an upsert by key), *Load Family*
  (Architecture tab: the compiled-in standard families, the library
  folders of `ferro_io::library_roots` and the user's `families` folder
  under the Ferro folder, each with a thumbnail of its edges regenerated
  from default values; *Open file…* for any `.ffa`) and *Tag All Not
  Tagged* (Annotate tab, `create_annotation_tags` for the ticked
  categories in the active view). Three new entries (`tag_all`,
  `load_family`, `project_parameters`) and icons.
- **Gap cap.** Every `Properties` and `Type` gap row became a `Panel`
  row. Six gaps remain, all owned by other tasks: the arc wall method, trim
  with a pick-the-part tool, flex pipe / flex duct drawing, MEP connect and
  creating an MEP system. `MAX_GAPS` is 6 and may only go down.


## Amendment 4 (wave 4 merge)

Wave 4's branches were merged into the Revit layout of amendment 2:

- **Mode group.** *Finish* (`finish`, ADR 0012 amendment 2) sits in
  `MODE_GROUP`, drawn after the Select group and outside the dimmed tab
  body, shown only while a command or edit mode runs (`.when(finishing)`).
- **Curves.** The curve edit tools (ADR 0014 wave 4 amendment) replace the
  wave 3 *Curves* menu in the shared `CURVES` group (Modify tab, and the
  contextual tab when model lines are selected): Trim / Extend / Split and
  Fillet / Chamfer / Blend as stacks, a row of Offset Curve, Merge and the
  small menu *More* (`curve_more`: Rebuild, Divide). *Model Line*
  (`model_curve`) takes the place of `model_line` in Architecture › Model;
  Massing & Site keeps its own *Curves* group.
- **Systems.** The MEP routing tools (ADR 0019 amendment 2) are real
  entries: Duct, Pipe, Cable Tray, Conduit as large buttons and Flex Duct /
  Flex Pipe in the stacks of HVAC and Plumbing & Piping; their `pending`
  rows and the `Flex` icon were removed.
- **Properties gaps.** The real `tag_all`, `load_family` and
  `project_parameters` entries (amendment 3) replace the `pending` rows of
  amendment 2 at the same places (Tag split, Component menu and Insert ›
  Load from Library, Manage › Settings).
- **Gap cap.** Three gaps remain (arc wall method, MEP Connect Into,
  creating an MEP system); `MAX_GAPS` is 3 and may only go down.

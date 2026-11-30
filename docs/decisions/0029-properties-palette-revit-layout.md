# 0029. Properties palette in Revit's layout: groups, names, values

- **Status:** Accepted (2026-11-30, owner approval)
- **Date:** 2026-11-30
- **Affects:** D-98 (this ADR, amends ADR 0022 amendment 2 (property grid) and ADR 0004
  §2 (`ParameterGroup`)); 05-naming (Properties palette, parameter group names); spec
  03 (parameter definitions); M5-3.3, M7-17.4, M5-4.3; TREE M7-23

## Context

Owner request 2026-11-30, item 3: in the Properties panel (and the Material panel)
an open group must sit in a frame with its rows indented under it; the left column is
the parameter's readable **name** (Level, Base Offset, Elevation…), the right column its
**value** (Level 2, 3000…). "Now I see raw keys and values and have to guess." Revit's
groups must be there: Constraints, Dimensions, Identity Data, Phasing…

Today (read 2026-11-30): `ui/properties.rs` draws fixed rows (Id, Name, Category,
Geometry, Level, Type, Faces, Size…) and then the generated property grid
(`ui/property_grid.rs`, ADR 0022 amendment 2) as one flat two-column list without
groups; some labels come from command argument paths (`pretty()` of `base_offset`) and
some free parameters show their `ferro.*` key. `ParameterGroup` has Constraints,
Dimensions, IdentityData, Materials, Analysis, Structural and Data; it has no Phasing,
Construction, Graphics or Text.

## Decision

1. **Layout (Revit Properties palette).** Top to bottom: the Type Selector (family and
   type with a preview swatch, a combo of sibling types), then a row with the filter
   combo ("Walls (1)", "Common (3)" for mixed selections) and *Edit Type*, then the
   groups. Each group is a full-width header bar (darker band, bold title, chevron),
   collapsible, its open/closed state remembered per group name. The open group's rows
   sit inside one framed box, indented one step from the header, in two columns:
   **name** (left, plain text, tooltip with the description and the `ferro.*` key for
   power users) | **value** (right, editable control). A draggable column splitter is
   shared by all groups. Read-only values are greyed. *Apply* is not needed: an edit is
   one command on Enter or focus loss (as today).
2. **Groups and order** (Revit's): Constraints · Construction · Graphics · Materials and
   Finishes · Dimensions · Structural · Mechanical / Electrical / Plumbing (when the
   element has MEP data) · Energy Analysis · Identity Data · Phasing · Other. Empty
   groups are not shown.
3. **`ParameterGroup`** gains `Construction`, `Graphics`, `Phasing`, `Text` and `Mep`
   (serde tags `construction`, `graphics`, `phasing`, `text`, `mep`; added, nothing
   renamed). `ParameterGroup::label()` returns the Revit UI name ("Identity Data",
   "Materials and Finishes", "Other" for `Data`); `revit_group()` stays the Revit
   `GroupTypeId` name for interop (`Phasing`, `Construction`, `Graphics`, `Text`,
   `Mechanical`).
4. **Every row has a group and a Revit name.** Each property grid `Field` declares its
   `ParameterGroup` and its label; labels are Revit's English names where Revit has the
   parameter (wall: Location Line, Base Constraint, Base Offset, Base is Attached, Base
   Extension Distance, Top Constraint, Unconnected Height, Top Offset, Room Bounding,
   Structural, Length, Area, Volume, Mark, Comments, Phase Created, Phase Demolished,
   Workset; floor: Level, Height Offset From Level, Room Bounding, Slope, Perimeter,
   Area, Volume, Thickness…). The fixed rows of `properties.rs` move into the grid under
   their group (Level → Constraints, Category / Id → Identity Data, Geometry source →
   Other). A test fails when a row has no group, or when a label is a raw key (contains
   `.` or `_`). References show the target's name (Level 2), never an id. Values show
   in project display units.
5. **Material panel and editor** use the same grid. The editor gets Revit's Material
   Browser tabs: Identity · Graphics · Appearance · Physical · Thermal (plus Cost and
   Environmental as Ferro extras), each a grouped grid.
6. **Labels are UI text**, not stable strings: they go through `tr!` (ADR 0003 §3).
   Parameter keys, groups' serde tags and command arguments stay as they are.

## Alternatives considered

- Keep a flat list and add a group column. Rejected: not what Revit users expect.
- Reuse `ParameterGroup::Data` for Phasing and Graphics. Rejected: Revit has those
  groups, and interop must map them to the right `GroupTypeId`.

## Consequences

- bim-model: new enum variants, `label()`, built-in definitions regrouped (phase keys to
  Phasing); additive serde, no format bump (interop confirms).
- app-ui: the grid, the fixed rows and the material editor are reworked; the M7-17.4
  round-trip test keeps passing.
- interop: the Revit add-in and IFC Psets map the new groups.
- Tests: every row grouped and named; a mixed selection shows only common rows; a wall
  shows Constraints first with Base Constraint = its level's name.

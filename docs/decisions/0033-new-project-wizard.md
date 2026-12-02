# 0033. New Project wizard: levels, project information, site

- **Status:** Accepted (2026-12-02, director: yes to every owner question, see §Acceptance)
- **Date:** 2026-11-30
- **Affects:** D-102 (this ADR, amends ADR 0010 §Start screen and M5-24 `ProjectInfo`);
  05-naming (*New Project wizard*, *Project information*); spec 03 (`ProjectInfo`);
  format (new `ProjectInfo` fields, interop decides bump); TREE M8-2

## Context

Owner request #2 (2026-11-30) item 1 a–b: creating a document opens a wizard asking for
the number of levels (names pre-filled Level 1, Level 2…, editable later, with a note
not to create ceiling levels because they clutter drawings) and the basic project
information, following Revit's Project Information. Item 1 c–d (site) is ADR 0034.

Today: the Start screen offers *New from template* (`ProjectTemplate`, five recipes of
commands); `ProjectInfo` has `name`, `origins`, parameter definitions and
`ProjectSettings` (`ProjectUnits`, `SiteLocation`, currency). There is no number, client,
address, author, status or issue date.

## Decision

1. **Wizard.** *New from template* opens a modal wizard of four pages, each skippable,
   *Back* / *Next* / *Create*, *Create now* on every page (defaults for the rest):
   1. **Template and units**: the template (as today), project units (metric mm / m,
      imperial ft-in), currency.
   2. **Levels**: number of levels (1–200, default 3), first floor elevation (default 0),
      typical floor-to-floor height (default 3300 mm), a table of rows *Name* | *Elevation*
      pre-filled "Level 1", "Level 2"… (editable here and later with `set_name` /
      `set_level_elevation`), optional *Roof* level on top, optional basement count
      (Level B1…). A fixed note under the table: "Do not add levels for ceilings: ceiling
      heights are a property of the ceiling. Extra levels clutter every plan and section."
      A plan view is made per level, as Revit does.
   3. **Project information** (Revit Project Information, same names): Project Name,
      Project Number, Client Name, Project Address (multi-line), Project Status, Project
      Issue Date, Building Name, Author, Organization Name, Organization Description;
      plus the starting phase name (default "New Construction", ADR 0006).
   4. **Site** (ADR 0034): the map, free and skippable.
2. **Model.** `ProjectInfo` gains `number`, `client_name`, `address`, `status`,
   `issue_date` (ISO date string), `building_name`, `author`, `organization_name`,
   `organization_description` (all `String`, default empty, omitted when empty), edited
   with a new command `set_project_info` (one undo step; replaces nothing; `set_project_name`
   stays). They show in a Project Information window (Manage tab) as a Properties palette
   group *Identity Data* / *Other* (ADR 0029), map to Revit `ProjectInfo` built-ins and to
   IFC `IfcProject` / `IfcBuilding` / `IfcPostalAddress` / `IfcOwnerHistory`.
3. **One transaction.** *Create* runs the template recipe, the levels, the views and
   `set_project_info` as one undo group; *Undo* after *Create* goes back to an empty
   document (as a template today).

4. **Free** (ADR 0032 §Free forever): the wizard and project information are part of the
   free tier.

## Alternatives considered

- Free-form key / value project parameters only. Rejected: Revit users expect these names,
  and IFC / Revit need them as fields.
- Ask for ceiling levels. Rejected by the owner.

## Consequences

- bim-model: fields, `set_project_info`, tests; interop: format and IFC / Revit mapping;
  ai-agents: `set_project_info` schema; app-ui: wizard and Project Information window;
  qa-release: UI script.

## Acceptance (2026-12-02)

The director accepted this ADR in full and said yes to each owner question:

- The four pages in this order (template and units, levels, project information, site), every one skippable, with *Create now* on each.
- Defaults: 3 levels at 3300 mm floor to floor.
- Revit's Project Information field list exactly; no custom project fields for now.

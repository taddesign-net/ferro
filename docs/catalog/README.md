# Catalogs

A catalog is a **target scope list**: everything Ferro is meant to cover in one
area, with its status today and a priority. It is not spec and not a plan.

| Catalog | Scope |
|---|---|
| [revit-elements.md](revit-elements.md) | Every Revit element category, how Revit creates it, Ferro's free-3D methods |
| [rhino-curves.md](rhino-curves.md) | Rhino curve and curve-based surface tools, combined with SketchUp inference and BIM elements |
| [../families/README.md](../families/README.md) | Packaged loadable family library and family editor |

## Rules

- **Catalog → task tree.** A row becomes work only as a leaf in
  [`docs/tasks/TREE.md`](../tasks/TREE.md) (M7-7 children link here). Pick P0 rows first.
- **Catalog ≠ spec.** A row with core status **N** needs a spec change or ADR
  (new `Category`, body, command name, glossary term) before code. Category list: D-14 / D-40
  in [`docs/foundation/README.md`](../foundation/README.md).
- **Proposed names are not stable.** Command names in catalogs are proposals until the
  spec fixes them; once released they never change (AGENTS.md).
- **Revit facts are from memory** (Revit 2025/2026). Check `OST_*` names in the Revit add-in
  before using them as stable strings.
- **Update in the same PR** that changes a row's status (category, command, method shipped).
- Glossary terms only ([05-naming-conventions.md](../foundation/05-naming-conventions.md)).
  Revit and Rhino command names are quoted as their product names, not Ferro terms.

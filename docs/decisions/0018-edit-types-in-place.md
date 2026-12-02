# 0018. Edit types in place

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** D-70, D-76, ADR 0010 §8 (type editing), chapter 4 §4.5, chapter 5 §5.5; TREE M7-5

## Context

Revit's *Edit Type* changes a type, and every instance follows. Ferro had
only `create_wall_type` / `create_floor_type`. The Type panel (ADR 0010 §8)
therefore re-created a type to change its layers: a new type, every
instance moved to it, the old one deleted, the name copied back. The type
got a new `ElementId` and a new `Uid`. That broke anything holding the old
id or uid: a Revit link pairing, a script, a design option change list, a
selection. It was also several commands for one user action.

ADR 0010 §8 already names `set_*_type` as the type-editing commands.
ADR 0013 (families) will give loadable family types their own edits, and
ADR 0017 adds `mirror_elements` / `align_elements`. This ADR covers only
the system family types that exist today: wall types and floor types.

## Decision

1. **Commands.** `set_wall_type {wall_type, name?, layers?, thickness?,
   material?}` and `set_floor_type {floor_type, ...}` edit the type in
   place. They use the standard verb `set`. Each has an MCP tool and a
   Python SDK function with the same name, plus `WallType.set(...)` /
   `FloorType.set(...)`. The id key is the one that `create_wall` /
   `create_floor` already use (`wall_type`, `floor_type`), so an agent
   uses one key for the type everywhere.
2. **Identity.** The type keeps its `ElementId`, `Uid`, parameters and
   category. Omitted fields keep their value. A call with no fields
   succeeds and changes nothing.
3. **Structure.** `layers` is the complete new list: exterior to interior
   for walls, top to bottom for floors, as in `create_*_type`. Or
   `thickness` (mm, + optional `material`) gives one structure layer, as
   in `create_*_type`. The structure rules are the same as for creation:
   no negative layer, total of at least `SHORT_CURVE_TOL` (0.5 mm). A
   zero-thickness layer (a membrane) is allowed. Thickness must be a
   finite number.
4. **Instances.** Instances are not touched by the command. They read
   their type at regeneration (§4.4), so every parametric wall or floor of
   the type regenerates in the same transaction and shows in
   `DocumentChanged.modified`. Hosted openings stay. Joins are recomputed
   as usual. Directly edited (frozen) instances keep their geometry,
   because their geometry is the truth (D-76). Pins do not block a type
   edit, because it neither moves nor deletes an instance (ADR 0008).
5. **Undo.** One command is one transaction, so it is one undo step. Undo
   restores the type and every instance exactly.
6. **Failures.** All of these are existing codes:

   | Code | When |
   |---|---|
   | `ferro.model.not_found` | No element with that id |
   | `ferro.model.wrong_type` | The element is not a wall type (`set_wall_type`) or not a floor type (`set_floor_type`) |
   | `ferro.model.invalid_structure` | `layers` is empty; both `layers` and `thickness` are given; `material` is given without `thickness`; a layer is negative or not finite; the total is under 0.5 mm |
   | `ferro.model.not_a_material` | A layer material is not a material |
   | `ferro.model.invalid_name` | `name` is blank |
   | `ferro.model.duplicate_name` | Another type of the same kind already has `name` (its own name is fine) |

   **Type in use:** a type being used is not a failure. Editing a used type
   is the point of the command. `ferro.model.type_in_use` stays a delete
   rule only.
7. **Output.** `{element, instances}`: the type id and the number of
   elements that use it.
8. **Interop.** No new saved field and no format bump: the type row is
   the same, with new values. The Revit link sends the same type uid with
   a new signature, and the add-in updates the existing Revit type
   (`SetCompoundStructure`, rename). It does not duplicate the type. IFC
   export writes the new layers.
9. **App.** In the Type panel, *Apply layers* and *Rename* run
   `set_*_type`. The Properties panel edits a type's layer thicknesses with
   `set_*_type`. One drag gives one command. Properties also has an *Edit
   type…* button that opens the Type panel. *Duplicate* still runs
   `create_*_type`.

## Alternatives considered

- **Keep the re-create sequence.** Rejected because it breaks the uid and
  takes several commands for one action. Its only advantage was needing no
  new core command.
- **`set_parameter` on the type for each layer.** Rejected because layers
  are a list, not keyed parameters. Index-based keys would not survive
  reordering.
- **A generic `set_type {type, ...}` for every type kind.** Rejected for
  now. Wall and floor structures differ in orientation, and loadable
  family types (ADR 0013) carry other data. A shared verb can come when
  there are three kinds. Using the key `type` would also clash with
  `type_id` in the element JSON.
- **Refuse `thickness` and accept only `layers`.** Rejected because the
  call would not mirror `create_*_type`. The shortcut is common for
  agents ("make this type 250 mm").

## Consequences

- Type editing keeps the identity of the type, so links, scripts, option
  change lists and selections stay valid across type edits.
- Two new command names (`set_wall_type`, `set_floor_type`). They are
  stable strings from this release on.
- One type edit can regenerate many elements. The cost is the same
  regeneration as editing each wall, and it is still one transaction.
- Door and window types become loadable family types (ADR 0013 §8) and
  are edited with `set_family_type` (ADR 0013 §7); no opening-types ADR is
  needed.
- **Pattern for later system types.** Every system type that ADR 0015 or
  ADR 0016 adds (`RoofType`, `CeilingType`, `ColumnType`, `TextNoteType`…)
  gets `set_<noun>_type` with the rules of this ADR: id key `<noun>_type`,
  identity kept, omitted fields kept, instances regenerate, one undo step,
  `type_in_use` only on delete. D-register entry: D-87.

## Amendment 1 (wave 4)

The rule in Consequences was applied to the two types that still had only
a create command: `set_stair_type {stair_type, name?, max_riser?,
min_tread?, tread_depth?, run_thickness?, landing_thickness?,
stringer_width?, stringer_depth?, monolithic?, material?}` and
`set_railing_type {railing_type, name?, height?, top_rail_diameter?,
baluster_width?, baluster_spacing?, material?}`. Both keep the type's id
and uid, regenerate its instances, return `{element, instances}` and fail
with `ferro.model.wrong_type`, `invalid_name`, `duplicate_name`,
`invalid_parameter_value` and `not_a_material`. Every system type is now
edited and duplicated in Properties (*Type properties*, ADR 0022
amendment 2).


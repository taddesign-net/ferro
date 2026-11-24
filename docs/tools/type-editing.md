# Type editing

Purpose: double-click editing (ADR 0010 §8, amendment §6, Revit Edit
Group): a Form enters Form editing; a typed element enters type editing;
any other element enters element editing. Team: app-ui. Shortcut:
double-click with no command running. Status: works for Form editing,
element editing and wall and floor types (M7-5, ADR 0018); door / window
types become family types (ADR 0013, `set_family_type`, M7-7.3.5). Code:
`ferro-app/src/ui/type_edit.rs` (`EditState`, `on_double_click`,
`editable`, `cancel`, `type_panel`, `ghost_alpha`, `set_type_cmd`,
`banner`); Properties layer rows in `ui/properties.rs`.

## Input methods (Tab cycle)
Not a drawing tool; no Tab.

## Click sequence
- Double-click a Form → `EditState::Form`: sub-pick faces / edges /
  corners, Move stretches, drawing tools draw into the Form.
- Double-click a typed wall / floor → `EditState::Type`: the element is
  selected (grips), the Type panel lists every `FamilyType` of the category
  with instance counts; instances of the edited type highlighted; the rest
  ghosted; banner "Editing type <name> — changes apply to N elements".
- Type panel actions: *Apply layers* and *Rename* edit the type in place
  (`set_wall_type` / `set_floor_type`): same id and uid, every instance
  regenerates, one undo step. *Duplicate* creates a copy
  (`create_*_type`); *Swap selected instances* runs `set_element_type`.
- Properties with a type selected: layer thickness fields (one
  `set_*_type` per finished drag or typed value) and *Edit type…*, which
  opens the Type panel.
- Double-click anything else drawn (door, window, untyped wall…) →
  `EditState::Element`: selected with its grips and Properties, the rest
  ghosted.
- Only the edited element (or the type's instances) can be picked.
- Esc or *Finish* (check mark) leaves; *Cancel* leaves and undoes every
  step made while editing (`edit_steps`).

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Form editing: sub-element picking (0.5 mm).

## Commands emitted
`set_wall_type` / `set_floor_type` (layers, name; ADR 0018),
`set_parameter` (type comments), `create_*_type` (Duplicate),
`set_element_type` (Swap); Form editing emits the drawing tools' commands.

## Failures surfaced
The commands' codes: `ferro.model.invalid_structure` (no layers, total
under 0.5 mm, negative layer), `ferro.model.duplicate_name`,
`ferro.model.invalid_name`, `ferro.model.not_a_material`,
`ferro.model.wrong_type`, parameter codes.

## Preview / feedback
Ghosting via `ghost_alpha`, banner, highlighted instances.

## Never / pitfalls
- Editing state is app state, never in the `Document`.
- Do not call it "type mode" or "isolate" (glossary).
- Never re-create a type to change it (delete + create loses its uid);
  use `set_*_type`.

## Lessons
None yet.

## Tests / acceptance
Double-click Form → Form editing; double-click wall → Type state, counts
correct, Esc leaves. Apply layers keeps the type id
(`edited_type_keeps_id_uid_and_instances`; headless flow
`type_editing_flow -- --ignored`).
`cargo test -p ferro-app ux_double_click_edits_any_element -- --ignored`
(a real double-click on a wall and on a Form: editing entered, ghost map
non-empty, Esc / Finish leave).

## Gaps vs free-3D principle
Edit the type's geometry in place (layer thickness by dragging a layer
face) once families and the family editor exist (M7-7.3).

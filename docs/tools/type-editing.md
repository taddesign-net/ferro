# Type editing

Purpose: double-click editing (ADR 0010 §8, amendment §6, Revit Edit
Group): a Form enters Form editing; a typed element enters type editing;
any other element enters element editing. Team: app-ui. Shortcut:
double-click with no command running. Status: partial. Code:
`ferro-app/src/ui/type_edit.rs` (`EditState`, `on_double_click`,
`editable`, `cancel`, `type_panel`, `ghost_alpha`, `banner`).

## Input methods (Tab cycle)
Not a drawing tool; no Tab.

## Click sequence
- Double-click a Form → `EditState::Form`: sub-pick faces / edges /
  corners, Move stretches, drawing tools draw into the Form.
- Double-click a typed wall / floor → `EditState::Type`: the element is
  selected (grips), the Type panel lists every `FamilyType` of the category
  with instance counts; instances of the edited type highlighted; the rest
  ghosted; banner "Editing type <name> — changes apply to N elements".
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
`set_*_type` / `set_element_type` (type editing); Form editing emits the
drawing tools' commands.

## Failures surfaced
The commands' codes (`ferro.model.wrong_type`, parameter codes).

## Preview / feedback
Ghosting via `ghost_alpha`, banner, highlighted instances.

## Never / pitfalls
- Editing state is app state, never in the `Document`.
- Do not call it "type mode" or "isolate" (glossary).

## Lessons
None yet.

## Tests / acceptance
`cargo test -p ferro-app ux_double_click_edits_any_element -- --ignored`
(a real double-click on a wall and on a Form: editing entered, ghost map
non-empty, Esc / Finish leave); `type_editing_flow`.

## Gaps vs free-3D principle
Edit the type's geometry in place (layer thickness by dragging a layer
face) once families and the family editor exist (M7-7.3).

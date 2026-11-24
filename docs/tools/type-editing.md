# Type editing

Purpose: double-click editing (ADR 0010 §8): a Form enters Form editing; a
typed element enters type editing. Team: app-ui. Shortcut: double-click with
Select. Status: stub (M7-5): Form editing works, type editing does not.
Code: `ferro-app/src/ui/type_edit.rs` (`EditState`, `on_double_click`,
`type_panel`, `ghost_alpha`).

## Input methods (Tab cycle)
Not a drawing tool; no Tab.

## Click sequence
- Double-click a Form → `EditState::Form`: sub-pick faces / edges /
  corners, Move stretches, drawing tools draw into the Form.
- Double-click a wall / floor / opening (to build) → `EditState::Type`:
  Type panel lists every `FamilyType` of the category with instance counts;
  instances of the edited type highlighted; the rest ghosted; banner
  "Editing type <name> — changes apply to N elements".
- Esc or *Finish* leaves.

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
Double-click Form → Form editing; double-click wall → Type state, counts
correct, Esc leaves.

## Gaps vs free-3D principle
Edit the type's geometry in place (layer thickness by dragging a layer
face) once families and the family editor exist (M7-7.3).

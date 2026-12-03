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
- Double-click an instance of a parametric family (or *Edit freely* on
  it) → the family edit warning first (ADR 0030 amendment 3 §11,
  M7-24.16): its parameters that drive geometry will be lost and every
  instance of every type of the family changes ("3 instances of Basic
  Door will change"). *Continue* (Enter) runs `set_geometry_source`
  direct and enters `EditState::Element`; the conversion is the edit's
  first step, so Esc / Cancel of the edit undoes it too. *Cancel* (Esc)
  changes nothing, and the one Esc does nothing else. While it is up no
  other key acts. Once per family: an instance of a Direct family edits
  without asking. The entry is `tools/family_edit.rs`; app-ui draws the
  dialog from `app.family_warning`.
- Only the edited element (or the type's instances) can be picked; faces
  and edges of other elements are not picked by tools (their points still
  snap), so tools act on the edited element only.
  Double-clicking a ghosted element does nothing but say "Finish (FE) or
  cancel (Esc) this edit before editing another element".
- The edited element (the Form, the element, or the instance
  double-clicked in Type editing) is emphasised: stronger accent tint and
  a thick accent outline (`emphasized`, `SceneCache::emphasis`); the
  type's other instances keep the lighter selection tint.
- Push/Pull is enabled in every editing state (semantic push / pull on
  openings). For one parametric wall, floor, roof or ceiling the drawing
  tools are enabled too, and the first click of Line, Rectangle, Circle,
  Arc, Polygon, Push/Pull or Offset on it converts it to Direct
  (`auto_edit_freely`: `set_geometry_source` direct, one undo step) and
  continues as Form editing; the banner then reads "Converted to Direct ·
  Make parametric to revert". The banner's *Edit freely* does the same
  without a tool. *Cancel* undoes it with the rest (ADR 0012
  amendment 2).
- *Finish* (check mark), `FE` or Enter leaves keeping the changes; Esc or
  *Cancel* leaves and undoes every undo step made while editing
  (`edit_steps`, one per transaction; redo brings them back).

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Form editing: sub-element picking (0.5 mm).

## Commands emitted
`set_wall_type` / `set_floor_type` (layers, name; ADR 0018),
`set_parameter` (type comments), `create_*_type` (Duplicate),
`set_element_type` (Swap); `set_geometry_source` (*Edit freely*); Form
editing emits the drawing tools' commands; Push/Pull emits
`push_pull_face` (semantic on walls / floors / openings).

## Failures surfaced
The commands' codes: `ferro.model.invalid_structure` (no layers, total
under 0.5 mm, negative layer), `ferro.model.duplicate_name`,
`ferro.model.invalid_name`, `ferro.model.not_a_material`,
`ferro.model.wrong_type`, parameter codes.

## Preview / feedback
Ghosting via `ghost_alpha`, banner, highlighted instances, the edited
element emphasised.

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
non-empty, Esc / Finish leave);
`ux_edited_element_is_emphasised_and_edits_freely` (emphasis set only on
the double-clicked wall, Push/Pull enabled, other elements' faces not
picked, *Edit freely* → Form editing, Cancel restores the wall);
`scene::tests::the_edited_element_is_tinted_more_than_the_selection`.
Family edit warning: `tools::family_edit::tests` (the count, Direct needs
no warning), `ux_family_edit_warns_once_then_edits` and
`ux_cancel_on_warning_changes_nothing` (`-- --ignored`).

## Gaps vs free-3D principle
Edit the type's geometry in place (layer thickness by dragging a layer
face) once families and the family editor exist (M7-7.3).

# Text

Purpose: place a `TextNote`. Team: drawing-tools. Shortcut: TX. Status: methods 1–4, editor and grips done.
Code: `ferro-app/src/tools/text_note.rs` (`TEXT_NOTE` methods), engine in
`tools/method.rs`, in-place editor in `ui/handles.rs` (`note_editor`);
Ribbon *Annotate*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
1. `text_note.click` (Revit): click a point, then type. With a saved view
   open the note is view text (paper size): facing the screen in a 3D
   view, lying in the view plane in plan and section views; in the
   default 3D view (no saved view) it is model text facing the screen.
2. `text_note.box`: click two corners; the text wraps at the box width
   (along the view plane's baseline, else the plan distance) and its
   top-left corner is the origin. A box with no width is refused.
3. `text_note.leader`: click the point the leader points at, then the
   text point (SketchUp text): one leader.
4. `text_note.face`: click a face; model text lies on it, its baseline
   level (along +X on a horizontal face, the ground included). `h=`
   typed before the click sets the height.

## Click sequence
After the method's last pick an in-place editor opens at the note (the
box's first corner, else the text point). Every key goes to it (letters,
Space, `FE`; ADR 0012 amendment 2). **Enter** is a new line;
**Ctrl / Cmd + Enter, ✓ or a click outside** places one
`create_text_note` (the click is not a new pick); an empty note places
nothing. **Esc** drops the note (no journal entry) and keeps the tool; a
second Esc leaves it. Ctrl / Cmd + B, I, U toggle the note's format. The
tool keeps its method when restarted (Tab moves on).

## Typed values (VCB)
The editor's text is the content (`\n` between lines). Before the first
pick the value box takes fields (`h=` for method 4).

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_text_note`: `{"view": id}` scope for methods 1–3 in a saved
view, else `model`; `facing` `camera` or `plane`; `width` (box);
`leaders` (leader); `height` (`h=`); `format` (Ctrl+B / I / U).

## Failures surfaced
Preview refusals: "The box has no width.", "Click a face: the text lies
on it.", "The text is on the leader's end."; core failures in the status
line (`ferro.annotation.*`).

## Preview / feedback
Before the last pick the method's prompt; then the editor itself (the
note is not ghosted while typing).

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- The editor runs inside `handles::edit_handles` (called each frame by
  the viewport) so its clicks never reach the tool; it also syncs
  `ToolState::view` with the active view there.
- Two clicks on one spot within the double-click time read as a
  double-click (finish): a ux test that places a note where it just
  clicked fails for that reason, not the editor's.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `text_note_methods_click_box_leader_face`,
`text_notes_take_the_typed_text_and_dimensions_two_references`;
`cargo test -p ferro-app -- --ignored ux_text_note_in_place_editor`
(and `ux_esc_cancels_while_fe_and_enter_finish`); ui-run
`qa/ui/text_note_methods.json` (the four methods, the editor, screenshots).

## Grips (selected note, `ui/handles.rs`)
- Move (round, at the origin): `set_text_note {origin}`; leaders keep
  their ends.
- Leader end (square, one per leader): `set_text_note {leaders}`.
- Width (dot at the right edge, wrapped notes lying in a plane):
  `set_text_note {width}`, measured along the text direction; zero or
  negative is no change.
- Each drag is one undo step ("Set text note"); grips drag on the
  horizontal plane through the grip. Tests: `handles` `text_note_grips`;
  ui-run `qa/ui/annotation_grips.json`.

## Gaps vs free-3D principle
Shift does not lock the baseline yet on a face (ADR 0016 §9 method 4);
the editor shows plain text (no bold preview); the note is not ghosted
while typing; leader ends are free points (ADR 0016 §3.4).

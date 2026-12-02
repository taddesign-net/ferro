# Text

Purpose: place a `TextNote`. Team: drawing-tools. Shortcut: TX. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`TEXT_NOTE` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`text_note.click`: click where the text goes, then type it and press Enter (text that is not a value goes to the note).

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.
While the note waits for its text every key (letters, Space, `FE`) goes to
the text; Enter commits it and Esc cancels it, never commits
(ADR 0012 amendment 2).

## Typed values (VCB)
The typed text is the content.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_text_note` in model scope.

## Failures surfaced
Preview refusals: None.

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- None yet.

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `text_notes_take_the_typed_text_and_dimensions_two_references`.

## Gaps vs free-3D principle
View-scope notes, leaders, an in-place editor with several lines.

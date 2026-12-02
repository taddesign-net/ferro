# Dimension

Purpose: place a `Dimension`. Team: drawing-tools. Shortcut: DM. Status: partial.
Code: `ferro-app/src/tools/elements.rs` (`DIMENSION` methods), engine in
`tools/method.rs`; Ribbon *Architecture*. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
`dimension.three_points` (two reference points, then where the line goes: the offset), `dimension.two_points`.

## Click sequence
Fixed-count methods commit at their last pick; chains and element picks
finish with ✓, double-click or empty Enter. The command ends after one use.

## Typed values (VCB)
Points as in ADR 0012 §5.

## Snaps / inference
Shared snap; the plane rule per pick is the method's. Level and offsets
come from the picks' z (ADR 0012 §8) unless the method is Revit-classic
(active level).

## Commands emitted
`create_dimension` from free points (aligned).

## Failures surfaced
Preview refusals: Two references at the same place.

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
References to element faces / edges (`references`), linear and angular kinds, chains.

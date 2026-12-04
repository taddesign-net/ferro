# Dimension

Purpose: place a `Dimension`. Team: drawing-tools. Shortcut: DM. Status: references on walls and openings, and the line grip, done.
Code: `ferro-app/src/tools/elements.rs` (`DIMENSION` methods),
`tools/dimension.rs` (references on walls and openings), engine in
`tools/method.rs`; Ribbon *Annotate* › Dimension (and *Modify* › Measure). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
1. `dimension.references` (Revit aligned): click wall faces, doors /
   windows or free points, one reference each; then click off them where
   the line goes and finish (Enter, double-click). A wall click is an
   associative `face_exterior` / `face_interior` reference (the clicked
   face by its normal, else the nearer face); a door or window click its
   nearest of `center`, `edge_left`, `edge_right`; anything else a point.
   n references give n − 1 segments.
2. `dimension.three_points` (two reference points, then where the line
   goes: the offset).
3. `dimension.two_points`.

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
`create_dimension`: method 1 `references` (`element` and `point`),
`linear` along the first wall's normal when it starts on a wall (face to
face, wherever along the walls the clicks are), else `aligned`; `offset`
signed to the side of the placing click. Methods 2–3: free points,
aligned.

## Failures surfaced
Preview refusals: "That reference is picked already." (one element face
twice), "Two references are at the same place.", "The references are at
the same place.".

## Preview / feedback
The method's command each frame; refusals in red at the bottom left.

## Never / pitfalls
- One existing `create_*` command per element; never a different command
  to fake a method.

## Lessons
- A thin wall's snap point can land nearer its far face than the face
  clicked: the side comes from the clicked face's normal, the distance
  only for edge and corner clicks (M7-7.13.8.2).

## Tests / acceptance
`cargo test -p ferro-app method_tests`: `dimension_between_two_walls_references`,
`text_notes_take_the_typed_text_and_dimensions_two_references`; ui-run
`qa/ui/dimension_walls.json` (two walls, 4000, a wall moved: 4500).

## Grips (selected dimension, `ui/handles.rs`)
- Line (square, mid line): `set_dimension {offset}`; the offset changes by
  the drag across the line (plane normal × measured direction, as
  `Dimension::segments`), so it can cross the witness points (negative).
  A drag along the line is no change. Preview: the moved line and its
  witness lines. One undo step ("Set dimension"). Tests: `handles`
  `dimension_grips`; ui-run `qa/ui/annotation_grips.json`.
- Not yet: witness-end and text grips (Revit drags them too).

## Gaps vs free-3D principle
Levels and grids (`datum`) are not picked yet; angular, radial and
diameter kinds have no method; plan X / Y linear (Revit linear) is not a
method; dimensions are model scope (not view scope in a saved view).

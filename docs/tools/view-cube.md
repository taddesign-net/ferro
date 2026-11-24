# View Cube

Purpose: turn the camera to standard views and hold the orbit settings
(ADR 0010 §6). Team: viewport-render. Shortcut: none. Status: stub (M7-3). Code:
`ferro-app/src/ui/view_cube.rs` (draws nothing yet), `app_settings.rs`
(`OrbitStyle`, saved with `settings.save()`).

## Input methods (Tab cycle)
Not a drawing tool; no Tab.

## Click sequence (to build)
- Click a face / edge / corner → animate the camera to that view.
- Home button → home view.
- Small menu: `OrbitStyle` (`revit` / `sketchup`), Perspective / Parallel.

## Typed values (VCB)
None.

## Modifiers
None. Orbit styles: `revit` = Shift + middle drag orbits around the
selection or the point under the cursor, middle drag pans, wheel zooms to
cursor; `sketchup` = middle drag orbits, Shift + middle pans.

## Snaps / inference
None.

## Commands emitted
None: the camera and `OrbitStyle` are app state. Saving a camera into a
`View` is `set_view` (separate action).

## Failures surfaced
None.

## Preview / feedback
Hovered face highlights; animated camera transition.

## Never / pitfalls
- Called last in the viewport so it paints over the model and gets the
  pointer first; keep that order.
- `OrbitStyle` keys are stable strings (`orbit_style_keys_are_stable`).

## Lessons
None yet.

## Tests / acceptance
Click face → expected camera direction; home; orbit style persists.

## Gaps vs free-3D principle
Drag the cube to orbit; click a model face to look at it square (SketchUp
"align view"), which also sets the `WorkPlane` for free 3D tools.

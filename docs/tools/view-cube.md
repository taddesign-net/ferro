# View Cube

Purpose: turn the camera to standard views and hold the orbit settings
(ADR 0010 §6, ADR 0028). Team: viewport-render. Shortcut: none (registry
entries and keymap targets: M7-22.4). Code: `ferro-app/src/ui/view_cube.rs`,
`camera.rs` (`OrbitCamera::axes`, `roll`, `look_along`), `app_settings.rs`
(`OrbitStyle`, `home_view`, `view_cube`), the *Orient to a Plane* pick in
`ui/viewport.rs`.

## Look (ADR 0028 §1)
- A box in its own fixed perspective: eye 3.5 cube sizes from the centre
  (about a 30° field of view), from the camera's rotation and roll. Vertical
  edges converge; the same in perspective and orthographic model views.
- Three shades from a fixed light at the viewer's upper left, a darker
  outline, labels laid on the face planes (foreshortened), back faces culled.
- Compass ring N / E / S / W on the plane of the bottom face, same
  perspective; N in red. *Show Compass* hides it.
- Orbit style switch **Revit | SketchUp** under the ring (§3).

## Click sequence
- Click a face / edge / corner (26 regions) → animate to that view, upright,
  projection kept.
- Drag the cube → free orbit; drag the ring → turn about the vertical; click
  a letter → view from that side.
- Face-on only: four triangles turn to the adjacent face (the cube turns
  about the screen axis, so up stays up for left / right); two curved
  arrows roll the view ±90° (`OrbitCamera::roll`; Top / Bottom views turn
  their yaw instead).
- Home button → Home view.
- Right-click the cube (or the ▾ button) → menu in Revit's order: *Go Home*,
  *Save View* (name prompt → `create_view`, projection kept), *Lock to
  Selection* (orbit and cube clicks centre on / frame the selection),
  *Perspective* / *Orthographic* (disabled in plan and section views),
  *Set Current View as Home*, *Set View as Front*, *Reset Front*,
  *Orient to View ▸*, *Orient to a Direction ▸* (26), *Orient to a Plane…*
  (next viewport click on a face, level or reference plane; Esc cancels),
  *Show Compass*, *Options…*.

## Typed values (VCB)
None.

## Modifiers
None. Orbit styles: `revit` = Shift + middle drag orbits around the
selection or the point under the cursor, middle drag pans, wheel zooms to
cursor; `sketchup` = middle drag orbits, Shift + middle pans. *Lock to
Selection* makes both orbit about the selection.

## Snaps / inference
*Orient to a Plane* uses the snap result's face normal, or the plane of a
level / reference plane picked from the datum overlay.

## Commands emitted
*Save View* runs `create_view`. Everything else is app state: the camera
(orbiting never writes), `OrbitStyle`, Home, `view_cube.show_compass` and
`view_cube.fronts` (per view key `#<id>` / `default`) in `settings.json`.
Projection through `set_view`: M7-22.5.

## Failures surfaced
*Orient to a Plane* on empty space: status message, the pick stays open.

## Preview / feedback
Hovered face, edge, corner, letter, triangle or arrow in the accent colour;
animated camera transitions (yaw and roll the short way).

## Never / pitfalls
- Called last in the viewport so it paints over the model and gets the
  pointer first; keep that order.
- Draw and hit test with the one `Basis` (`project` / `on_plane`); never a
  second projection for picking.
- `OrbitStyle` keys are stable strings (`orbit_style_keys_are_stable`).
- UI script ids: `view_cube:<region>`, `view_cube:compass:<n|e|s|w>`,
  `view_cube:turn:<right|left|up|down>`, `view_cube:roll:<cw|ccw>`,
  `view_cube:orbit:<revit|sketchup>`, `view_cube:item:<label>`,
  `view_cube:item:view:<name>`, `view_cube:item:dir:<direction>`.
  A region is only noted while visible: from Home, N is behind the cube.

## Lessons
- M7-22.2: the old cube used the camera's rotation as an orthographic
  drawing, so it read as a flat hexagon. A fixed small perspective fixes the
  look; the hit test inverts the same projection (ray to face plane), and
  only faces whose plane the cube's eye is outside of are tested.

## Tests / acceptance
`cargo test -p ferro-app view_cube` (vertical edges converge at 30° pitch;
sampled points of all 26 regions hit their region; back faces never hit;
triangles and roll arrows only face-on; roll ±90°; orient to a 30° face and
a vertical face 5 km out looks square at it); `cargo test -p ferro-app
camera`; `qa/ui/view_cube_parity.json`.

## Gaps vs free-3D principle
*Orient to a Plane* does not yet set the `WorkPlane` for free 3D tools.
*Orient to View* frames the view's section box but does not copy it.

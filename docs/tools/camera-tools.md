# Camera tools: Zoom Window, Previous, Position Camera, Walk, Look Around

Purpose: SketchUp's camera tools (ADR 0030 §8, M7-24.13). Team: viewport-render
(registry entries reviewed by app-ui). Shortcut: Zoom Window `ZR` / `ZW`,
Previous `ZP` (type-to-search aliases). Status: partial. Code: `camera.rs`
(`CameraTool`, `CameraTools`, `OrbitCamera::{zoom_window, look_around, walk,
position}`), `ui/viewport.rs` (`camera_tool_input`, `camera_tool_marks`),
`ui/registry.rs` (`AppCommand::Camera`, `AppCommand::PreviousView`; View ›
Navigate).

## Input methods (Tab cycle)
Not drawing tools; no Tab. A camera tool runs on top of the current tool: it
takes the viewport's primary button until Esc (or another tool starts), then
the tool underneath gets the pointer back.

## Click sequence
- **Zoom Window**: drag a rectangle; it fills the view. The model surface under
  its centre becomes the target and the rectangle is filled at that depth (no
  surface: the target's depth). One use, then the tool ends.
- **Previous**: one click, the view before the last orbit, pan, zoom or camera
  tool (projection included). Repeat to go further back (50 views).
- **Position Camera**: click a point (model or ground): the eye stands
  `EYE_HEIGHT` (1600 mm, ADR 0035 §5) above it, looking level along the current
  direction. Drag from the point to another: the eye looks at the second point.
  Then Look Around runs. Perspective.
- **Walk**: press and hold; the pointer's offset from the press point sets the
  speed (20 mm/s per point; up = ahead, left / right = turn). Shift: sidestep
  and rise. Ctrl / Cmd: run (×3). The eye height stays unless Shift rises.
- **Look Around**: drag to turn about the eye (right = look right).

## Typed values (VCB)
None yet (SketchUp types the eye height into Position Camera / Walk).

## Modifiers
Walk: Shift, Ctrl / Cmd as above.

## Snaps / inference
Position Camera stands on the snap point under the cursor (faces, ground).

## Commands emitted
None: the camera is view state (orbiting never writes, M5-22.4).

## Preview / feedback
The prompt at the top of the viewport names the running camera tool; Zoom
Window draws its dashed rectangle, Position Camera its drag line, Walk a cross
at the press point; the ribbon button shows the running tool.

## Never / pitfalls
- History is recorded by `CameraTools::observe` once a frame: a view held for
  0.4 s before it changed is one step. Previous sets the view directly (no
  animation), so it does not record the view it leaves.
- The search label of Walk is *Camera Walk*: a label starting with `wa` would
  shadow the Wall code `WA` (`search_labels_keep_revit_codes_fast`).

## Tests / acceptance
`cargo test -p ferro-app camera::` (zoom window in both projections and at a
surface, look around, walk, position, Previous history);
`cargo test -p ferro-app ux_camera -- --ignored --test-threads=1`;
`scripts/ui-run qa/ui/view_camera_tools.json`.

## Gaps
No collision, gravity or step-up while walking (M8-4.7); no typed eye height;
no arrow keys in Walk; Previous has no Next.

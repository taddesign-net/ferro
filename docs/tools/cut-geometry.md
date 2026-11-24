# Cut Geometry

Purpose: cut a wall / floor / Form with a Form that stays as a void (Revit
Cut Geometry). Team: drawing-tools. Shortcut: CG. Status: ok. Code:
`ferro-app/src/tools/mod.rs` (`ToolKind::CutGeometry`), `app.rs` (`run()`
phase). Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
Click the element to cut, then the cutter.

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
`create_relationship` kind `cut`, elements `[cutter, cut]`. `run()` sets
the row's phase to the view phase when phases are in use.

## Failures surfaced
`ferro.model.invalid_relationship`, `duplicate_relationship`,
`missing_element`; on regeneration warnings `ferro.kernel.unavailable` and
kernel codes.

## Preview / feedback
The cutter becomes a hidden void; voids show when selected, when their
target is selected, or with View > Show voids. The cut follows the cutter.

## Never / pitfalls
- Element order in the row is `[cutter, cut]`: the click order is the
  reverse. Do not "fix" one without the other.
- Voids are left out of phase quantities.

## Lessons
- Cut results go through the session cut cache; never recompute per frame.

## Tests / acceptance
Core `cut_tests`; `ferro-kernel --test cut`; app `phases.rs` (voids, phased
cuts, demolished parts).

## Gaps vs free-3D principle
Ctrl several targets with one cutter; draw the cutter in place (Tab: pick
cutter · draw box / extrusion on the target face). Open: M5-5.4 (Host into
the table), M5-5.5 (IFC).

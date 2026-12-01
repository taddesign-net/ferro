# Protractor

Purpose: place an angle guide (SketchUp *Protractor*, ADR 0030 §8,
amendment 1 §8): a `ReferenceLine` through a centre at an angle to a
reference direction. Team: drawing-tools. Shortcut: Shift+T. Status: ok.
Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Protractor`),
`tools/shapes.rs` (`protractor_angle`, `protractor_guide`). Shared
mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Centre (its plane: a face's, else horizontal), reference direction, then
  the angle: the guide is placed at once. The angle is signed
  (counter-clockwise about the plane's normal) and snaps to 15° within 1.5°.
- The tool stays active; Esc or Space ends it.

## Typed values (VCB)
After the reference: an angle (`30`, `30°`) places the guide exactly.

## Commands emitted
`create_reference_line` (origin = centre, direction in the plane).

## Preview / feedback
Rubber band centre → reference and centre → cursor; the value box shows the
angle.

## Never / pitfalls
- Guides are not drawn in the viewport yet, and nothing snaps to them
  (snapping: M7-24.10.2; drawing: open, see the M7-24.10 report).

## Tests / acceptance
`shapes::tests::protractor_*`, `gap_tests::protractor_places_an_angle_guide…`;
script `qa/ui/tool_gaps.json` (08).

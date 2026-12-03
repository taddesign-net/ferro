# Rectangle

Purpose: draw a rectangular face or imprint it on a Form face. Team:
drawing-tools. Shortcut: R. Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Rectangle`, `shape_cmd`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method: 2 opposite corners. No Tab.

## Click sequence
- First corner (picks the plane), then opposite corner.
- Rejected if a side is < 1 mm.

## Typed values (VCB)
`w,d`, or one value for a square. Signs follow the cursor quadrant. Error
"size too small". Typed right after a commit, it amends that rectangle (undone
and drawn again as one step, ADR 0012 §5); not after an undo or another step.

## Modifiers
Shift held on a face freezes that face's plane (ADR 0012 §3 rule 2) until
released: the rectangle can start off the face, in the air on its plane (a
new shape, not an imprint). Anchor is None, so no axis inference and no locks.

## Snaps / inference
Shared snap for both corners, projected onto the plane.

## Commands emitted
- Horizontal plane off a face → `create_rectangle` (origin relative to the
  level when set).
- On a Form face → `imprint_face` closed.
- Tilted plane off a face → `create_polygon`.

## Failures surfaced
As [polygon](polygon.md) / imprint, plus `ferro.geom.short_curve`.

## Preview / feedback
Live command preview.

## Never / pitfalls
- A vertical rectangle in empty space is impossible today (needs a face);
  do not special-case it, fix the plane rule (`WorkPlane` ADR).

## Lessons
- Missing anchor silently disables locks; give every 2-click tool an anchor.

## Tests / acceptance
`ux_shift_on_a_face_freezes_its_plane_for_rectangle`, `ux_value_typed_after_a_commit_amends_it`. On screen: `qa/ui/shift_face_plane.json` (Shift held on a box top: the rectangle clicked over the ground lies at the top's height; `--check` with its `.py`), `qa/ui/amend_after_commit.json`. Needed: typed `w,d`, square, quadrant sign, face imprint.

## Gaps vs free-3D principle
1. Plane by axis lock: an arrow key picks the plane before or during the
   first click (vertical rectangles in space).
2. Tab methods: 2 corners · **3 points** (rotated: edge, then depth) ·
   centre rectangle (Ctrl) · square / golden-ratio inference.
3. Anchor = first corner so Shift / arrows work.
4. VCB at any time; `[x,y,z]` for the corner.

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Rectangle in a face, Push/Pull the piece | works | `form/f30-push-pull-inner-piece` |
| Rotated Rectangle | missing | `form/f29a-rect-tab` |

## Rotated rectangle (M7-24.10)
Tab switches to *Rotated, 3 points*: first corner, end of the first edge
(any direction in the plane), then the depth (or type the edge length, then
the depth, or `w,d` after the first corner). Emits `create_polygon` or
`imprint_face` on a face; the undo step reads *Rectangle*. Tests:
`shapes::tests::rotated_rectangle_*`, `gap_tests::rotated_rectangle_*`;
script `qa/ui/tool_gaps.json` (03).

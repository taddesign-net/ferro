# Section Plane

Purpose: set the active view's `SectionPlane`. Team: drawing-tools. Shortcut: J
(Ferro key). Status: partial. Code: `ferro-app/src/tools/mod.rs`
(`ToolKind::Section`, `ToolEvent::Section`), `app.rs` (`set_section`,
`set_view_section`). Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
- Click a face (`OnFace` only; edges and points do nothing).
- Move along its normal (ray-based, ignores snaps), click.

## Typed values (VCB)
Depth behind the face.

## Modifiers
None; locks ignored (ray-based).

## Snaps / inference
`OnFace` for the first click only.

## Commands emitted
`ToolEvent::Section` → `set_view` (`section_plane`) on the active view;
creates "3D View" if needed (M5-22). View > Clear section removes it.

## Failures surfaced
`ferro.model.invalid_view`.

## Preview / feedback
No command preview (`preview()` returns None); the section applies on click
and the command ends. The plane is then drawn as SketchUp's section plane
object (tinted rectangle, accent border, four corner arrows to the kept
side, centre grip); clicking it shows it in Properties with Flip / Clear /
Hide. View → *Section Box* adds a Revit section box with six face grips
(`ui/section_grip.rs`; ADR 0010 amendment §6); pressed again it turns the
box off and keeps it (`View.section_box_active`), and on again restores
the same box (ADR 0021 §3).

## Never / pitfalls
- A section is view data: never cut model geometry for it.
- The plan cut comes from `plan_section`, not from this tool.

## Lessons
- Clicking an edge doing nothing reads as broken; say why in the hint.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Tab methods: on a face · 3 points / point + axis key (any plane) ·
   `SectionBox`.
2. Depth from snap points; flip and rotate edit handles; several planes.
3. Section fill (M6-6).

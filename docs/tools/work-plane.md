# Set Work Plane

Purpose: set the plane the active view draws on (ADR 0037 §5, Revit *Set
Work Plane* without the dialog). Team: drawing-tools. Shortcut: WP.
Status: partial. Code: `ferro-app/src/tools/work_plane.rs` (`WORK_PLANE`
methods, `active`, `matching`); Ribbon *Work Plane* › Set / Clear.
Shared mechanics: [README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
1. `work_plane.level`: one click; the level at or below the click.
2. `work_plane.reference_plane`: click a reference plane.
3. `work_plane.face`: click a planar face (curved faces fail in core with
   `ferro.work_plane.host_not_planar`).
4. `work_plane.points`: three snapped 3D points (origin, x direction, a
   point off that line); a `Free` work plane (HQ 2026-12-03).

## Click sequence
Fixed counts; the tool ends after one use, and the new work plane is not
left selected.

## Commands emitted
- A work plane with the same host and no offset (for 3 points: the same
  plane within tolerance) is reused: `set_view {view, work_plane}`.
- Otherwise `create_work_plane {host, view}`; one undo step.
- A document without a 3D view element (the in-memory default view):
  one undo step creates the work plane (or reuses a match), creates the
  view "3D View" and sets its `work_plane` (HQ 2026-12-03, as the view
  edits of `edit_view` do); `FerroApp::set_work_plane_host`.
- *Clear*: `set_view {view, work_plane: null}`, one step; disabled when
  the view has none.

## Rule 3 (ADR 0012 §3)
Methods with `PlaneRule::WorkPlane` draw on `work_plane::active` (the
active view's `work_plane`), else the active level. MEP elevations still win. Inferred planes never create a work
plane. `floor.sketch` on a sloped work plane gives a sloped floor: one
outline edge must be level (the core `Slope` keeps one edge level).

## Failures surfaced
"The three points are on one line (ferro.work_plane.degenerate).",
"Click a reference plane.", "Click a planar face.", "That is this view's
work plane already.", "A floor can't lie on a vertical work plane.", "On a
sloped work plane, draw one edge level (along the slope)."

## Never / pitfalls
- Never write a work plane for an inferred draw plane (ADR 0037 §2.3).
- Don't keep tool state in `ToolState` past a commit: a tool switch
  rebuilds it. App-level steps run from `edit_handles` the next frame.

## Tests / acceptance
`cargo test -p ferro-app work_plane` (a 30° face carries `floor.sketch`;
reuse; saved view `set_view`; Clear back to the level; 3 points on a 45°
slope; Tab order; collinear refusal; level and reference plane picks);
`cargo test -p ferro-app work_plane_ux -- --ignored` (the first Set
creates "3D View" in one undo step; undo, redo, reuse, Clear);
ui-run `qa/ui/work_plane_tool.json`.

## Gaps vs free-3D principle
No offset or name in the Options Bar yet (app-ui); the old non-method
tools (Line, Rectangle, …) still draw on their own planes; a level is
picked by height, not in a list; the work plane grid is not drawn
(viewport-render).

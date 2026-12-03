# Intersect Faces

**Tool:** `IntersectFaces` · Ribbon: Modify › Geometry and Massing & Site › Solid · key `IF` · registry `intersect_faces`
**Spec:** ADR 0030 amendment 3 (M7-24.11.3)
**Command:** `intersect_faces {target, other}`, one per use

## What it does

- Click a Form, then another Form. The lines where their faces cross are imprinted on both bodies (SketchUp *Intersect Faces*). No volume changes, nothing is deleted.
- Clicking the same Form twice restarts with it as the first pick.
- The new edges can then be pushed and pulled, or used to erase faces.
- One undo step.

## Avoid

- Forms that do not cross fail with `ferro.kernel.empty_result`, shown on the status line. The tool stays on its first pick.
- Never use it to cut volume: that is Subtract, Trim or Split.

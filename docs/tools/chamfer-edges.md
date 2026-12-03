# Chamfer Edges

**Tool:** `ChamferEdges` · Ribbon: Modify › Geometry and Massing & Site › Solid · key `EC` · registry `chamfer_edges`
**Spec:** ADR 0030 amendment 3 (M7-24.11.4)
**Command:** `chamfer_edges {element, edges, distance}`, one per use

## What it does

- Click edges of one Form: each is marked. A click on a face picks all its edges. A click on one facet of a curved edge picks the whole curve.
- Clicking a picked edge again drops it. An edge of another Form starts a new pick.
- Type the distance and press Enter: every picked edge is cut back that far along both of its faces. One undo step.
- Esc drops the pick.

## Avoid

- Typing before any edge is picked gives a status-line message; nothing is committed.
- The kernel refuses a distance the faces have no room for (`ferro.kernel.failed`); the body is unchanged. Pick again.
- Never use it on parametric elements: the pick only takes Forms.

## Proof

`qa/ui/chamfer_edges.json` (PASS 45): a 1 m cube, two parallel top edges clicked (marked), type 100, Enter; undo "Chamfer Edges"; `python3 qa/ui/chamfer_edges.py --check <out>/empty.fro`: 8 faces, 0.99 m³.

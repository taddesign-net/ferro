# Fillet Edges

**Tool:** `FilletEdges` · Ribbon: Modify › Geometry · key `EF` · registry `fillet_edges`
**Spec:** ADR 0030 amendment 3 (M7-24.11.5)
**Command:** `fillet_edges {element, edges, radius}`, one per use

## What it does

- Click edges of one Form: each is marked. A click on a face picks all its edges. A click on one facet of a curved edge picks the whole curve.
- Clicking a picked edge again drops it. An edge of another Form starts a new pick.
- Type the radius and press Enter: every picked edge is rounded to it (faceted, as the kernel tessellates the round). The edge pick is the one of Chamfer Edges. One undo step.
- Esc drops the pick.

## Avoid

- Typing before any edge is picked gives a status-line message; nothing is committed.
- The kernel refuses a radius the faces have no room for, or too small for its facets (`ferro.kernel.failed`); the body is unchanged. Pick again.
- Never use it on parametric elements: the pick only takes Forms.

## Proof

`qa/ui/fillet_edges.json` (PASS 45): a 1 m cube, two parallel top edges clicked, type 100, Enter; undo "Fillet Edges"; `python3 qa/ui/fillet_edges.py --check <out>/empty.fro`: 70 faces (faceted rounds), 0.996 m³ = 1 m³ less two quarter rounds of 100 mm.

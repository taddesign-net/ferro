# Follow Me

**Tool:** `FollowMe` · Tool Strip › Follow Me, and Modify › Geometry · key `FM` · registry `follow_me`
**Spec:** ADR 0030 amendment 3 (M7-24.11.7)
**Command:** `follow_me {element, face, path: {curve} | {edges}}`, one per use (SketchUp Follow Me)

## What it does

- Click a flat face of a Form: it is the profile, and it is marked. A curved face is refused with a message.
- Then either:
  - click a model curve: the face sweeps along it at once, from the curve's end nearest the face;
  - or click path edges of the same Form. A curve's facet picks the whole curve; click an edge again to drop it. Press Enter, or click empty space, to sweep.
- The result is ghosted live while the cursor is over a model curve, or once edges are picked. Lines give an exact mitred solid; curves go through the kernel's sweep. The sweep unites into the same Form in one undo step.
- The tool ends after a sweep; Esc drops the picks.

## Avoid

- The path must be edges of the profile's own Form or one model curve. Edges of another Form are refused with a message.
- A branching path or an edge given twice is refused by the command (`ferro.model.invalid_parameter_value`); the Form is unchanged.
- Faces of parametric elements are not picked: Forms only.

## Proof

`qa/ui/follow_me.json` (PASS 43): Tool Strip › Follow Me. A 1 m cube and a 2 m + 2 m L model curve from its front face centre. Click the front face (marked), hover the curve (live preview), click it, then zoom extents to see the mitred L. `python3 qa/ui/follow_me.py --check <out>/empty.fro`: 5.0 m³ (1 m² × 4 m centre line plus the cube), 8 faces.

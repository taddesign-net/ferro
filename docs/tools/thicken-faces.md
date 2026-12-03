# Thicken Faces

**Tool:** `ThickenFaces` · Tool Strip › Push/Pull flyout (beside Push/Pull) · key `TF` · registry `thicken_faces`
**Spec:** ADR 0030 amendment 3 (M7-24.11.6)
**Command:** `thicken_faces {element, faces, distance}`, one per use (SketchUp Joint Push Pull)

## What it does

- Click a face of a Form: it is marked. Shift+click adds or drops more faces of the same Form; a face of another Form starts a new pick.
- Move the cursor: the distance runs along the last picked face's normal, out (+) or in (−), with a ghost of the result. A point snap off the face plane sets the distance, as in Push/Pull.
- Click to commit the dragged distance, or type a distance (a leading `-` goes in) and press Enter. All picked faces move together; the faces around them follow. One undo step.
- The tool stays active after a commit, like Push/Pull; Esc drops the pick, a second Esc ends the tool.

## Avoid

- A plain click after the first pick commits; Shift adds faces. Never expect a plain click to add a face.
- The kernel refuses a distance that moves faces in past the material behind them (`ferro.kernel.failed`); the body is unchanged.
- Faces of parametric elements are not picked: Forms only.

## Proof

`qa/ui/thicken_faces.json` (PASS 61): Tool Strip › Push/Pull flyout › Thicken Faces; a 1 m cube, click the top, Shift+click a side (both marked), type 200, Enter; the tool stays active; click the top, move in (ghost), type −300, Enter. `python3 qa/ui/thicken_faces.py --check <out>/empty.fro`: 1.2 × 1 × 0.9 m = 1.08 m³.

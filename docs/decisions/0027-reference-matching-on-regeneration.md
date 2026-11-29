# 0027. Matching topology references on regeneration

- **Status:** Accepted (2026-11-28, owner approval)
- **Date:** 2026-11-28
- **Affects:** D-96 (this ADR, amends D-25); D-06, D-78; ADR 0007 (kernel lineage), ADR
  0013 (`HostReference.face`), ADR 0016 (`DimensionReference`); 05-naming (new terms,
  new failure area); M5-16, M5-17, M5-19, M6-3; `docs/review/chili3d-study.md` §1.3

## Context

D-25 promises persistent face / edge / vertex ids and a lineage map from every
topological algorithm. Today:

- `topo::Lineage` covers **faces only**: `kept`, `created` (with an optional
  source face) and `deleted`.
- When a kernel boolean splits a face, the **largest piece keeps the id** and
  the other pieces are `created` from it (04-operations, kernel operations).
- References to topology are scattered, and each kind fails in its own way.
  `HostReference.face` (face-hosted families) holds a bare `FaceId`.
  `DimensionReference::Element` holds a named anchor plus the last point, and
  loss reports `ferro.annotation.dimension_reference_lost`. Cuts rely on
  surviving ids.
- M5-19 already sets the rule: references carry `exact` / `unverified`, and a
  lost reference is **reported, never silently re-attached**. But nothing says
  how a reference is resolved when the id alone is not enough.

Curved geometry, fillets and more kernel operations (M5-9, M5-16) will make
ids disappear more often: faces split, merge, or are rebuilt by solidcore.
Chili3D, studied for behaviour only (AGPL, no code taken), handles this with
four rules worth adopting:

1. history first;
2. a geometric fingerprint as a fallback, accepted only with a clear winner;
3. "ambiguous" reported instead of guessed;
4. stored references refreshed after every good rebuild.

## Decision

### 1. Terms (05-naming, added 2026-11-28)

- **`FaceReference`**: a stored reference to one face of one element's body:
  the element, the `FaceId`, a `FaceFingerprint`, a `piece` flag and a
  `ReferenceStatus`. `EdgeReference` is the same for edges (§4).
- **`FaceFingerprint`**: the face's geometry when the reference was last
  resolved: centroid (mm), area (mm²), unit normal and surface kind, all in the
  element's frame. It is used only for matching, never to rebuild geometry.
- **`ReferenceStatus`**: `exact` | `unverified` | `lost` (the M5-19 words,
  serde `snake_case`).

### 2. Lineage grows (amends D-25)

`Lineage` gains, keeping its current fields and serde shape so files and
journals still read:

- `split: Vec<(FaceId, Vec<FaceId>)>`: a face cut into pieces, listing every
  piece. The piece that keeps the id is listed too.
- `merged: Vec<(FaceId, Vec<FaceId>)>`: the surviving face and the faces
  absorbed into it.
- The same three plus `kept` / `created` / `deleted` for **edges**, so edge
  references follow edits too. Vertex lineage stays out until something
  references vertices.

Every algorithm that returns `Lineage` (planar algorithms, `ferro-kernel`) fills
these. A kernel that cannot report a split reports `created` with the source,
as today.

### 3. Resolution order (in `ferro-core`, pure, deterministic)

On regeneration, each `FaceReference` is resolved against the new body in this
order. The first rule that answers wins.

1. **Id present.** The face still has the id, and its normal is within
   `ANGLE_TOL` of the fingerprint's normal or exactly reversed. → `exact`.
   If the normal moved more than that, go to rule 3: an id that turned
   around is not trusted.
2. **Lineage.**
   - The id was `split`: a reference with `piece = false` follows **all
     pieces** (the host or dimension uses the piece containing its stored
     position) → `exact`. A reference with `piece = true` (picked on a piece
     that was already split) never widens to the other pieces.
   - The id was `merged` into a face: follow it → `exact`.
3. **Fingerprint.** Candidates are the body's faces of the same surface kind
   whose normal agrees with the fingerprint (planar faces: a normal gate, so a
   groove's floor never matches its ceiling). They are ranked by centroid
   distance, then area difference. Only a **clear winner** is accepted: the
   best is within `match_tol` and the runner-up is at least twice as far.
   → `unverified`, and the reference **points at the candidate but is reported**
   (M5-19). It becomes `exact` only when the user or an agent confirms it.
4. **Otherwise** → `lost`. There are two cases: no candidate, or a tie on rule
   3, which is reported as ambiguous with the candidates listed. The element
   keeps the **last resolved geometry** (frozen), as dimensions do today, so
   nothing jumps and nothing disappears silently.

`match_tol` is a fixed constant in `math::tol` (proposal: 1 mm for centroids,
1 % for areas). It is checked at 0° / 30° / 45° and 5 km in tests.

### 4. Edges

An `EdgeReference` resolves the same way. Its fingerprint is the edge's
midpoint, length and direction, plus the **unordered pair of adjacent face
ids**. That pair is one identity: an edge between faces A and B is "A·B", never
"anything touching A". After a face split, the pair is read through face
lineage before falling back to the fingerprint.

### 5. Re-anchoring

After a transaction commits, every reference resolved as `exact` stores its new
id (when it changed through lineage) and a new fingerprint. The next edit then
compares against the latest geometry, not the original pick. `unverified` and
`lost` references are **not** re-anchored until confirmed or re-picked.
Re-anchoring is part of the regeneration diff, so it is undoable and
deterministic.

### 6. Who uses it

- `HostReference.face` becomes a `FaceReference` (format bump, migration:
  `exact` with the fingerprint computed on load).
- Painted faces (M6-3) and AI or plugin references to faces use
  `FaceReference`.
- `DimensionReference::Element` keeps its named anchors (`face_exterior`…),
  which are semantic (D-25) and stay first. A new variant for a raw face or
  edge uses `FaceReference` / `EdgeReference`.
- Cuts (ADR 0007, 03-elements) are unchanged: they regenerate from the row,
  not from a stored face.

### 7. Stable failure codes (new area `ferro.reference`)

| Code | Kind | When |
|---|---|---|
| `ferro.reference.unverified` | warning | Matched by fingerprint only (§3 rule 3); waiting for confirmation |
| `ferro.reference.ambiguous` | warning | Two or more candidates tie (§3 rule 3); candidates listed |
| `ferro.reference.lost` | warning | No candidate; the last geometry is kept |
| `ferro.reference.invalid` | error | A command was given a reference to a face or edge that is not in the element's current body |

Regeneration warnings never fail a transaction (D-18). They are listed in the
Problems panel (M5-19), which offers **Confirm** (an `unverified` reference
becomes `exact`) and **Pick again**. Both are one undo step, through a command
`set_reference {element, reference, face}` whose name is checked against
05-naming §5.5 on the leaf that builds it. The existing
`ferro.annotation.dimension_reference_lost` is kept unchanged (stable strings),
and stays the code for named dimension anchors.

### 8. Tests and corpus

- "Golden id" cases in the M5-17 corpus:
  - push / pull that splits a face;
  - a boolean that splits an edge, then a reference on one piece;
  - two references on two pieces of one split face;
  - a merge that absorbs a referenced face;
  - a fingerprint tie that must report `ambiguous`;
  - 5 km from the origin.
- Every algorithm that returns `Lineage` gets a test that the new fields are
  filled (basic, degenerate, tolerance edge).

## Alternatives considered

- **Ids only (status quo).** Simple, but every split or rebuild by the kernel
  loses references without telling the user why. It also does not scale to
  fillets and curved faces.
- **Silent fingerprint re-attach (most CAD tools).** It re-attaches by the
  geometric fingerprint without telling anyone. Rejected: it breaks the M5-19
  rule, and a wrong guess (groove floor versus ceiling) moves hosted elements
  without anyone noticing.
- **Positional names (the n-th face of an operation).** They break when inputs
  change order. Chili3D removed them for that reason; we never add them.
- **Full topological naming à la FreeCAD's TNP, with generated names per
  operation.** Strong, but heavy, and Ferro's persistent ids plus lineage
  already give most of it. The fingerprint covers the rest.

## Consequences

- Hosted families, painted faces and face dimensions survive kernel edits.
  When they cannot, the user sees why and gets one-click fixes.
- `Lineage` and every algorithm that returns it get more work (split, merge,
  edges). The kernel team maps solidcore history into them.
- One file format bump (`HostReference.face`) with a migration fixture
  (interop).
- New glossary terms and a new failure area, added to 05-naming on
  acceptance (2026-11-28).
- TREE M5-29 holds a placeholder (blocked: M5-16); it is split after M5-16. Expected split:
  core-geometry (lineage fields, resolution), kernel (solidcore mapping),
  bim-model (`HostReference`, commands), interop (format bump), app-ui (Problems
  panel actions), qa-release (corpus).

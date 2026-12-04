# 0037. Work plane element and Set Work Plane

- **Status:** Accepted (director, 2026-12-03)
- **Date:** 2026-12-03
- **Affects:** D-106 (this ADR, completes chapter 2 §2.3 and ADR 0012 §3 rule 3); spec 03
  (`WorkPlane` body, hosting), spec 04 (commands, codes), `View` (new field); category
  `work_planes`; Revit `SketchPlane`; TREE M7-7.4.3

## Context

Chapter 2 §2.3 and chapter 3 already name `WorkPlane` as an element: it owns a `Plane` and a
name, is hosted by a level, a reference plane or a face, and maps to Revit `SketchPlane`.
ADR 0012 §3 rule 3 says Revit-classic methods draw on "the set `WorkPlane` element,
otherwise the active level plane", and that a `WorkPlane` is used only when the user sets one,
never created as a side effect. M7-7.4 shipped without rule 3's first half (the active level is
always used), and drawing-tools found in M7-7.4.2 that ferro-core has no `WorkPlane` body and no
command for it (only `FamilyHost::WorkPlane`, a family host kind). The spec does not say:

- which commands create and change a `WorkPlane`;
- how a hosted `WorkPlane` follows its host, and what happens when the host goes;
- where "the set work plane" lives. In Revit it is per view (`View.SketchPlane`, set by
  *Set Work Plane* on the Architecture / Structure / Systems tab, panel *Work Plane*).

## Decision

1. **Element.** `ElementBody::WorkPlane { name, host, offset, plane }` in category
   **`work_planes`** (new; Revit `SketchPlane` has no user category, so the Revit mapping is the
   `SketchPlane` class and the category is internal; IFC: not exported, as Revit does).
   - `host`: `Level(ElementId)` (the level's plane, x along model X), `ReferencePlane(ElementId)`
     (its frame), `Face(FaceReference)` (ADR 0027 matching) or `Free` (an explicit frame).
   - `offset`: mm along the normal (default 0).
   - `plane`: the resolved `Plane` frame, regenerated from the host on every commit; for `Free`
     it is the stored frame.
   - Not drawn in views by default. *Show Work Plane* (Revit *Show*) draws the active view's work plane
     as a grid while it is on; the toggle is app state per open view, not saved (TREE M7-7.4.3.8).
2. **Commands** (each with its MCP tool of the same name; one transaction each):
   - `create_work_plane { host: {level} | {reference_plane} | {face} | {plane: {origin, x_axis,
     y_axis}} | {points: [a, b, c]}, offset?, name?, view? }`; `points` gives a `Free` host
     through `Plane::from_three_points`. With `view`, the same transaction sets that view's work
     plane (point 3).
   - `set_work_plane { work_plane, name?, host?, offset? }`.
   - Delete with `delete_elements`; deleting a work plane clears every view field that points
     to it.
   - Codes: `ferro.work_plane.degenerate` (collinear points, zero axis),
     `ferro.work_plane.host_not_planar` (a curved face), `ferro.work_plane.name_taken`.
3. **Set work plane is per view.** `View` gains `work_plane: Option<ElementId>` (omitted when
   none), set and cleared with the existing `set_view` key `work_plane` (no new verb). ADR 0012
   rule 3 reads the active view's `work_plane`, else the active level plane, as today.
   - Note (HQ, 2026-12-03): in a document whose 3D view has no `View` element yet, the first
     *Set Work Plane* there creates the `3D View` element (as M7-22.5's projection toggle does)
     and sets its `work_plane` in the same transaction, so it is still one undo step.
4. **Host lifecycle.** Level or reference plane moved: the work plane follows (regeneration).
   Host face: re-anchored by ADR 0027; `lost` keeps the last plane, reports
   `ferro.reference.lost`, and the element stays valid. Host element deleted: the work plane
   becomes `Free` with its last frame, so views and tools never point at nothing.
5. **Set Work Plane in the UI** (drawing-tools, Revit flow without the dialog's extra step):
   the *Set* button (keymap `WP`) asks for a pick: a level (in a plan or by name in the Options
   Bar), a reference plane, a planar face, or three points (a `Free` host through `points`; added by HQ 2026-12-03); Tab cycles in that order. If a `WorkPlane` with the same host and
   offset exists it is reused, else `create_work_plane` with `view`; both are one undo step.
   *Clear* runs `set_view` with `work_plane: null`. The Options Bar shows the current work plane
   name. Rule 3 is the only place tools read it; inferred `DrawPlane`s never create one (§2.3).
6. **Format.** New body and view field are additive (old files load with none); interop decides
   note or bump. Revit add-in: `SketchPlane.Create(doc, plane)` and `View.SketchPlane`.
   Format version 12 (interop daa5855).

## Alternatives considered

- **Set work plane in the document** (one for the whole model). Rejected: Revit keeps it per
  view, and a plan and a 3D view need different planes at the same time.
- **Set work plane as app state, not saved.** Rejected: Revit saves it with the view, scripts and
  agents need to set it, and app-only state cannot be undone or sent over MCP.
- **No element: store a `Plane` directly in the view.** Rejected: §2.3 and chapter 3 already make
  it an element (Revit parity, round trip, hosting that follows a moved level).

## Consequences

- bim-model: body, category, two commands, `View.work_plane` through `set_view`, regeneration,
  spec 03 and 04; ai-agents: schemas; interop: format, Revit; drawing-tools: rule 3 and the *Set
  Work Plane* tool; app-ui: Ribbon *Work Plane* panel (*Set*, *Show* placeholder, *Ref Plane*);
  qa-release: corpus and UI script.
- Glossary: `WorkPlane` row gains "per view, set with *Set Work Plane*"; no new term.

## Acceptance (2026-12-03)

The director accepted this ADR in full and said yes to each owner question:

- The set work plane is per view (`View.work_plane`, §3).
- When its host element is deleted, the work plane is kept as `Free` with its last frame (§4).
- The *Set Work Plane* keymap code is `WP` (§5).

## Note (2026-12-03, HQ): face host before M5-29

`FaceReference` (ADR 0027, TREE M5-29) does not exist yet. Until it does, the `Face` host of
§1 ships as `{element, face, status}`: the host element, the `FaceId`, and a `ReferenceStatus`
(ADR 0027 §1) that is only ever `exact` or `lost` for now. Only ADR 0027 rules 1 and 4 apply.
Rule 1 compares the face normal with the work plane's own stored `plane` normal; the
fingerprint's normal is not needed here. If the face keeps its id with its normal within
`ANGLE_TOL` (or exactly reversed), the status is `exact`; otherwise it is `lost` (§4: last
plane kept, `ferro.reference.lost`). There is no top-level `normal` key, because ADR 0027
keeps the normal inside `FaceFingerprint`. M5-29 later adds `fingerprint` and `piece` with
defaults, plus the `unverified` status and rules 2 and 3. That is an additive superset with
no key renamed or left over, and interop writes the format note then.

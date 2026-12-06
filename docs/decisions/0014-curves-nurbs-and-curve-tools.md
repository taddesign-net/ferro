# 0014. Curves: NURBS and curve tools

- **Status:** Accepted (2026-11-24, owner asked to proceed; review at wave 1 build)
- **Date:** 2026-11-24
- **Affects:** D-09, D-10, D-39, D-60, D-72, D-78; Foundation 02 §2.4 / §2.5 / §2.7, 05 §5.1 / §5.5; ADR 0004 §3 / §5, ADR 0007; M7-7.11; [rhino-curves catalog](../catalog/rhino-curves.md)

## Context

The owner wants curves in Ferro to be "extremely easy": the Rhino P0 curve
toolset ([catalog](../catalog/rhino-curves.md)) driven by SketchUp inference
and the free 3D drawing grammar (ADR 0012), with BIM elements that follow
curves. ADR 0004 §3 promised NURBS in the `Curve` type and the file format.

What exists at `e022fed`:

- **`geom`**: `Curve` is `Line | Arc` (`Copy`, serde tag `type`), parameter
  `t ∈ [0, 1]` (D-09). `Arc` covers circles. Arcs are tessellated by angle
  only (`TESSELLATION_ANGLE` = 7.5°). `CurveLoop` is closed; `Profile` is
  planar (D-10). There is no `Ellipse`, no NURBS, no open chain of curves,
  no closest point, no `tangent_at`, no `split_at`.
- **`topo`**: `Body` is a half-edge B-rep. Edges carry **no curve**: an edge
  is the straight segment between its vertices. Faces carry `Surface::Plane`
  or `Surface::Cylinder`; a curved face is a fan of facets sharing a
  `smooth_group`. ADR 0004 §4 body kinds (`Wire`, `Sheet`, `General`) are
  not built yet.
- **`algo`**: planar extrude, imprint, push / pull, mesh, and the `Kernel`
  trait (booleans only).
- **`ferro-kernel` / solidcore** (rev `3d86b62`, ADR 0007): the record types
  already have `Curve::{Line, Circle, Ellipse, Polyline, Spline,
  RationalSpline, SurfaceIntersection}` and NURBS surfaces; `solidcore-ops`
  has `extrude`, `revolve`, `sweep_placed`, `sweep_two_rails`, `loft`,
  `offset_planar`, `blend_curve`, `join_curves`, `extend_curve`,
  `closest_point`, `arc_length`, `curve_fit`. Ferro sends it only faceted
  bodies today.
- **`ferro-scene`**: draws edges from facet topology; wall grips call
  `Curve::tessellate()`.
- **`ferro-snap`**: `Endpoint`, `Origin`, `Midpoint`, `OnEdge`, `OnAxis`,
  `Parallel`, `Perpendicular` (direction only), `OnFace`, `Ground`.
- **Team rule** (core-geometry): "never put curved or NURBS algorithms in
  core; they go behind `Kernel`". Drawing tools need closest point, length
  and tessellation of a spline on every mouse move (D-62: tool feedback
  < 16 ms), which a kernel round trip on the kernel thread cannot promise.

## Decision

### 1. `NurbsCurve` in `geom`

1. New value type `geom::NurbsCurve` (Revit `NurbSpline`, IFC
   `IfcBSplineCurveWithKnots` / `IfcRationalBSplineCurveWithKnots`, STEP
   `B_SPLINE_CURVE_WITH_KNOTS`):
   - `degree`: 1 to 11 (Rhino's maximum, for import fidelity). Tools create
     degree 1, 2, 3 (default) or 5.
   - `control_points: Vec<Point3>` (mm), at least `degree + 1`.
   - `weights: Vec<f64>`, all > 0, one per control point; **omitted from
     files when all are 1** (non-rational).
   - `knots: Vec<f64>`: the **full, clamped** knot vector,
     `control_points.len() + degree + 1` values, non-decreasing, end
     multiplicity `degree + 1`, inner multiplicity ≤ `degree`. Rhino's
     shortened vector (no end knots) and STEP's knots + multiplicities are
     converted at the edges.
   - Periodic curves are not stored: a closed periodic curve is converted to
     the same shape, clamped at its seam (knot insertion; the shape does not
     change). `is_closed()` = start and end within `VERTEX_TOL`.
2. Constructor `NurbsCurve::from_parts(degree, control_points, weights,
   knots) -> Result<NurbsCurve, GeomError>` validates everything above;
   failure `ferro.geom.invalid_nurbs`. A curve shorter than
   `SHORT_CURVE_TOL` fails `ferro.geom.short_curve` (§1.5 rule 3).
3. `Curve` gains the variant `Nurbs(NurbsCurve)`, serde tag `nurbs`. `Curve`
   stops being `Copy` (it stays `Clone`); call sites clone explicitly.
4. **No `Ellipse` variant yet.** An ellipse, an arc of ellipse and a conic
   are exact as rational quadratic NURBS. Writers recognise them at the
   edge (Revit `Ellipse`, IFC `IfcEllipse`) when the target wants it. A
   variant is added by a note on this ADR only if a round trip needs it.
   A helix and a spiral have no exact NURBS form; they are fitted within
   `fit_tol` (§3), as Rhino does.
5. Parameter: the public API stays **normalised `t ∈ [0, 1]`** (D-09),
   mapped linearly onto `[knots[degree], knots[n]]`. It is not arc length;
   arc-length positions go through `param_at_length` (§3).
6. The D-09 interface (`CurveGeom`) is completed for every variant, in
   `geom`: `start`, `end`, `length`, `is_closed`, `point_at`, `tangent_at`,
   `derivatives_at(t, order ≤ 2)`, `curvature_at`, `closest_param`,
   `split_at`, `reversed`, `transformed` (NURBS transform exactly under any
   affine `Transform`, unlike `Arc`), `bounding_box` (control-hull box), and
   `to_nurbs()` (exact for `Line` and `Arc`: degree 1 / rational quadratic,
   ≤ 90° per span, The NURBS Book A7.1), so every curve algorithm has one
   NURBS path plus fast exact cases for lines and arcs.
   Evaluation is de Boor / NURBS Book A2.2–A4.4; `split_at` is knot
   insertion (A5.1); `length` is adaptive Gauss–Legendre per span;
   `closest_param` is span subdivision then Newton, iteration-capped and
   deterministic. These are the only iterative routines in `geom`.
7. **`CurveChain`** (Rhino polycurve): an ordered list of `Curve`s, each
   `end()` within `VERTEX_TOL` of the next `start()`, open or closed,
   planar or not. `CurveLoop` stays the closed case; it may now be
   non-planar (a railing around a sloped opening), while `Profile` stays
   planar (D-10 unchanged). A polyline is a `CurveChain` of `Line`s; there
   is no polyline type.

### 2. Tessellation

1. `Curve::tessellate_with(&TessellationSpec)` where `TessellationSpec {
   max_chord: f64 (mm), max_angle: Angle, max_segments: u32 }`; a segment is
   split until its chord deviation ≤ `max_chord` **and** its turning angle ≤
   `max_angle`, capped by `max_segments` per curve.
2. Two presets:
   - **Display** (`ferro-scene`, never saved): `max_chord` 0.5 mm,
     `max_angle` 7.5°, `max_segments` 4096. It is a display setting, not a
     `tol` constant (§1.5 rule 4 keeps display and kernel tolerances apart).
   - **Facet** (`geom`, used when a curve becomes facet topology, §4): for
     `Line` and `Arc` exactly today's `TESSELLATION_ANGLE` rule, so existing
     files and the corpus freeze fingerprint do not move; for `Nurbs`
     `max_chord` 0.1 mm and `max_angle` 7.5°.
3. Lengths, areas, wall lengths and quantities come from the exact curve,
   never from facets.

### 3. Curve algorithms in `algo`

**Curve algorithms live in `ferro-core`; surface algorithms stay behind
`Kernel`.** This replaces the core-geometry rule quoted above: curves in core
(pure, deterministic, wasm32, fast enough for previews); NURBS surfaces,
sweeps, lofts, revolves, projection onto curved faces and surface–surface
intersection behind `Kernel` (§5). No new `ferro-core` dependency.

New `algo` modules (verb names, Foundation 05 §5.4), P0:

| Module | Functions (illustrative names) | Notes |
|---|---|---|
| `algo::interpolate` | `interpolate_points(&[Point3], degree, end_tangents) -> NurbsCurve` | InterpCrv; chord-length parameters, NURBS Book A9.1; closed variant |
| `algo::construct` | `curve_from_control_points`, `curve_from_handles` (Bezier handles), `arc_from_start_end_point`, `arc_tangent_from`, `circle_from_three_points`, `circle_tangent_tangent_radius`, `helix_from_axis` | Curve / HandleCurve / Arc and Circle variants / Helix |
| `algo::intersect` | `intersect_curve_curve`, `intersect_curve_plane` → explicit enums | Bezier subdivision + Newton; exact closed forms for line / arc pairs |
| `algo::split` / `algo::trim` / `algo::extend` | split at params or by cutters; trim the picked side; extend to a boundary or by length (line, arc or smooth extension) | Trim / Split / Extend |
| `algo::merge` | merge touching curves into a `CurveChain` within `VERTEX_TOL` | Join, CloseCrv |
| `algo::fillet` / `algo::chamfer` | fillet / chamfer two curves or every corner of a chain, trimming them | Fillet, FilletCorners, Chamfer |
| `algo::blend` | G1 (cubic) / G2 (quintic) blend between two curve ends, with bulge factors | BlendCrv |
| `algo::offset` | `offset_curve(&Curve, distance, &Plane, CornerStyle)`, both sides, cap | OffsetCrv: exact for lines and arcs; NURBS by sample-and-fit within `fit_tol` (Piegl–Tiller) |
| `algo::rebuild` | `rebuild_curve(&Curve, point_count, degree)` + reported max deviation; `simplify_curve` (near lines / arcs → exact `Line` / `Arc` within `fit_tol`) | Rebuild, SimplifyCrv |
| `algo::divide` | divide by count or by length, `param_at_length` | Divide, DivideByLength, ArrayCrv input |
| `algo::tessellate` | the §2 subdivision | — |

Rules: functions are pure, return dedicated result enums or
`Result<_, GeomError>`, never panic on user input. Approximating
algorithms take an explicit `fit_tol: f64` argument (§1.5 rule 2), default
`VERTEX_TOL` (0.01 mm, so the fit is "the same point"), and report the
deviation they reached; above it they fail `ferro.geom.fit_failed`.
Topological decisions (which side, inside) use the exact predicates
(D-53) on the curves' tessellation at the facet preset. Each algorithm gets
basic, degenerate and tolerance-edge tests, rotated (0°, 30°, 45°) and 5 km
from the origin, and an oracle test against solidcore in `ferro-kernel`
tests (deviation ≤ `fit_tol`).

New failure codes (stable): `ferro.geom.invalid_nurbs`,
`ferro.geom.fit_failed`, `ferro.geom.no_intersection` (trim / extend /
fillet / chamfer where the curves never meet), `ferro.geom.fillet_too_large`
(radius or distance does not fit the curves). The existing
`ferro.geom.not_planar` (`GeomError::NotPlanar`) is reused, not added,
when an operation that needs a plane gets a non-planar curve and no plane.

### 4. How curves live in the document

1. **`ModelCurve` element** (Revit `ModelCurve`, model line): a new
   `ElementBody::ModelCurve` holding one `CurveChain` (a single curve is a
   chain of one), category **`Lines`** (Revit `OST_Lines`; IFC: not
   exported by default, as Revit; with the option on, `IfcAnnotation` with a
   3D curve representation). It is visible model geometry, unlike
   `ReferenceLine` (a guide). If ADR 0015 also adds `Lines`, it is one
   category; the integrator keeps one entry.
   `GeometrySource::Direct`. Move / rotate / copy / mirror / delete apply as
   to any element.
2. **Inside `Form` editing** (D-12): a curve drawn while a Form is edited
   is a `ModelCurve` hosted by that Form (`host` relationship) until it is
   used. When a closed planar curve makes a face, is imprinted, extruded or
   pushed / pulled, it becomes Form topology **faceted at the facet preset**
   (§2), exactly as arcs are today (facets + `smooth_group`, `Cylinder`
   surface for arcs). The faceted body is honest facet geometry, never
   presented as exact; the exact curve stays with the `ModelCurve` (§6
   history) if the user keeps it. Exact curve edges and NURBS faces in
   `Body` are phase 3 (§5).
3. **Element boundaries** (floor / roof / ceiling outlines, opening
   profiles) accept `Nurbs` curves in their `Profile` like arcs; their
   solids are generated with the facet preset; areas are exact.
4. **File format**: `Curve` variant `nurbs`, element kind `model_curve`,
   category `model_lines`, relationship kind `drive` (§6). Files that use none of
   them are unchanged. The format version goes up by one with a no-op
   migration so older builds reject newer files with a version error
   instead of a parse error.

### 5. What the kernel must support (phased)

| Phase | Kernel | Unblocks |
|---|---|---|
| 1 (now) | Nothing new. Booleans keep receiving faceted bodies (`ferro-kernel` maps facets as today). | All P0 curve tools, model curves, walls / floors on curves |
| 2 | `Kernel` gains `sweep_profile_rail` (Sweep1 Roadlike: the profile's up axis stays in the vertical plane through the rail tangent), `pipe_rail`, `revolve_profile`, `loft_profiles`, `extrude_curve` (curve + direction, tapered later). solidcore builds the exact B-rep; `ferro-kernel` returns a `Body` faceted at the facet preset with smooth groups and lineage (new faces). | Railings, handrails, beams, kerbs, gutters, mouldings on any 3D rail; Form loft / revolve / sweep |
| 3 | Exact geometry in topology: `Edge` carries an optional exact `Curve`; `Surface` gains `Nurbs`, `Cone`, `Sphere`, `Torus` (D-39 amendment, its own ADR); `ferro-kernel` passes exact curves and surfaces to solidcore and back. | Exact curved booleans, exact STEP / IFC B-rep, Rhino-grade surface editing |

Projection of curves onto curved faces and surface intersection curves
(catalog §2 Project, Intersect, Contour on curved faces) are kernel calls
from phase 2; on planar faces they stay core algorithms (imprint exists).

### 6. Elements following curves

1. **Location curves.** A wall's location curve may be any horizontal
   `Curve` including `Nurbs` (z still ignored, ADR 0001). Its body is the
   curve offset both sides (`algo::offset`) × height, side faces faceted at
   the facet preset with a smooth group; length and area are exact. A chain
   drawn with the wall tool makes one wall per chain curve, joined (as
   today). A base path that is not horizontal is refused with text until a
   sloped-base wall model exists (ADR 0012 §9); a vertical free sketch is
   ADR 0015's wall profile (wave C).
   *Closed location curves: see amendment 1 (2026-12-06).*
2. **Rails.** Railings, beams, kerbs, gutters, pipes and sweeps follow a
   **rail**: a `CurveChain` in 3D. The profile frame is Roadlike (§5 phase
   2). These elements are defined by ADR 0015; this ADR fixes only the rail
   contract. Until phase 2 they generate with a faceted sweep in `ferro-core`
   (the profile extruded along each rail facet and mitred: a planar
   polyhedral algorithm like `extrude`) so they are usable at wave 1.
3. **Curve as driving element** (Rhino History, Revit pick lines /
   reference lines): new `RelationshipKind` **`drive`** (ADR 0004 §5):
   `[ModelCurve, element]`. On regenerate, the element's location curve or
   rail is replaced by the model curve's chain (plus the element's own
   offsets). Deleting the model curve deletes the row; the element keeps its
   last curve. Editing the driven element's curve directly removes the row in
   the same `Transaction` with the warning `ferro.model.drive_removed`.
   Cycles are impossible (only a `ModelCurve` can be first).
4. **Arrays along curves** (balusters, posts, mullions, columns): divide
   marks (`algo::divide`) are snap points and the input of `array` along a
   curve; the array command itself belongs to the array tool brief.

### 7. Commands and MCP tools

Each is a `Command` with an MCP tool of the same name (Foundation 05 §5.5);
the drawing tools compute the curve and send the command, so agents and
people get the same result.

| Command | Does |
|---|---|
| `create_model_curve` | Create a `ModelCurve` from an exact `curve` / chain, or from `through_points` + degree (interpolated), or `control_points` + degree |
| `set_model_curve` | Replace its chain (grip and control-point edits, Gumball on points, reverse direction) |
| `split_curves` | Split by params, points or cutter curves; with nothing given, split a chain into its curves (Explode) |
| `trim_curves` | Remove the picked side of curves at their intersections with cutters |
| `extend_curves` | Extend to boundary curves / faces or by a length |
| `merge_curves` | Merge touching model curves into one chain (Rhino Join) |
| `fillet_curves` / `chamfer_curves` | Fillet (radius) / chamfer (two distances) two curves or every corner of a chain |
| `blend_curves` | Add a G1 / G2 blend curve between two curve ends |
| `offset_curves` | Offset on a plane: distance, side or both sides, cap, corner style (sharp / round / chamfer) |
| `rebuild_curves` | Rebuild to a point count and degree, or simplify to lines / arcs |
| `divide_curves` | Division points along curves by count or length, returned as `points` (snap marks, array input); `split` also splits the curves there (amended wave 3: no `ReferencePoint` element exists yet, so none is created) |

New standard verbs (glossary §5.5): `trim`, `extend`, `merge`, `fillet`,
`chamfer`, `blend`, `rebuild`, `divide`. **`join` is not used for curves**:
it stays the `RelationshipKind` of joined elements, so Rhino's Join is
`merge_curves`.

Amendment (wave 3, M7-7.11.7). Positions along a chain are fractions
of its length (`params`) or the nearest point to a given point. A command
that cuts a model curve keeps the element for the first piece and copies
it (category, level, host, name, parameters) for the others, so a
driving curve keeps its `drive` row. `trim_curves` takes
`picks: [{curve, point}]`; `blend_curves` takes `first` / `second`
`{curve, end}`. `ferro.model.nurbs_unsupported` is retired (no longer
raised) now that `create_model_curve` builds NURBS curves.

### 8. Curve tools (drawing-tools, app)

Shared input is the free 3D drawing grammar (ADR 0012): 3D inference,
Shift lock, VCB at any time (`d=` degree, `r=`, `n=`, `g2`), ✓ by the
cursor / double-click, Tab cycles methods, planar results become host
boundaries and non-planar results become rails. Planar tools (arc,
circle, rectangle, polygon, offset) take their plane from ADR 0012's rule
(three picked points, hovered face, active `WorkPlane`).

P0, in build order:

1. **Spline tool** (new), Tab methods: interpolated (default, InterpCrv),
   control points (Curve), handles (HandleCurve), helix.
2. **Line tool → Polyline**: chained segments with an arc mode toggle
   (`A` / `L`, tangent arc segments); auto-close and ✓ (exists for regions).
3. **Arc tool** Tab: 3 points, start-end-point, tangent continuation,
   fillet arc. **Circle** Tab: centre-radius, 2 points, 3 points, TTR.
4. **Edit tools**: Trim (click the part, hovered piece highlighted), Split,
   Extend, Merge, Fillet, Chamfer, Blend, Offset (live drag + VCB), Rebuild.
5. **Control-point editing** on a selected curve: edit points by default,
   control points on Tab; grips as floor vertices (M7-4.2), `+` on segments
   inserts a point, Delete removes one; the **Gumball** (move / rotate /
   scale handles with VCB) on the selection or on picked points; one
   command on release.
6. **Snaps** (`ferro-snap`, D-60 order: points before edges before
   directions): `Intersection` (incl. apparent, in screen space), `Center`,
   `Quadrant`, `Knot` (knots and chain joints), `Tangent` and
   `Perpendicular` foot (from the last point, on any curve), plus
   `Endpoint`, `Midpoint` (length midpoint) and `OnEdge` on NURBS. The
   exact rank among existing kinds is the drawing-tools team's, recorded in
   its tool brief.
7. **Analysis**: live length in the status bar; Tape gains radius,
   curvature and distance to curve; gap check on region tools reports a
   `Failure`, never silent.

P1 and P2 rows of the catalog are not part of this ADR's build; they follow
the same rules (algorithms in core unless they need surfaces).

Amendment (wave 4, M7-7.11.8 to .11, drawing-tools / viewport-render).

- **Scene.** A `ModelCurve` gets a draw record whose mesh has no
  triangles: its points at the display preset as positions and the
  segments between them as edges. It is drawn, selected, ghosted and
  window-selected like any edge.
- **Tools.** The spline tool of item 1 is the **Model Line** tool
  (`ToolKind::ModelCurve`, registry id `model_curve`, code `CV`): Revit's
  name for the command, Rhino's methods. Its Tab methods
  (`model_curve.line`, `.arc_three_points`, `.arc_center_ends`,
  `.arc_tangent`, `.circle_center_radius`, `.circle_three_points`,
  `.interpolated`, `.control_points`) are stable keys. A circle is sent as
  two half arcs (one closed chain); the handle curve and helix methods
  follow. Each edit of item 4 is its own pick tool with Options Bar values
  (registry ids `curve_trim`, `curve_split`, `curve_extend`,
  `curve_merge`, `curve_fillet`, `curve_chamfer`, `curve_blend`,
  `curve_offset`, `curve_rebuild`, `curve_divide`; codes `TR`, `SL`,
  `EX`, `MG`, `FI`, `CH`, `BL`, `OC`, `RB`, `DV`). They replace the wave 3
  Curves menu that ran the commands on the selection with fixed values.
  Divide sends `split: true`.
- **Snaps.** The kinds of item 6 are `SnapKind::{Intersection, Center,
  Quadrant, Knot, Tangent, PerpendicularFoot}` (the existing
  `Perpendicular` stays the direction from the anchor). Their rank is in
  [the curve snaps brief](../tools/curve-snaps.md). Intersections are found
  in screen space between the edges under the cursor, so apparent
  intersections and Form edges are included; chain joints snap as
  endpoints.
- **Grips.** A selected model line shows grips on its chain vertices, or on
  a single non-rational NURBS curve's control points; a drag runs one
  `set_model_curve` (control points keep the degree; their knots become
  uniform). Tab between edit and control points and the Gumball stay with
  M7-7.11.12.

### 9. Interop

- **`.fro`**: §4.4.
- **IFC**: `IfcBSplineCurveWithKnots` / `IfcRationalBSplineCurveWithKnots`
  for axis and profile curves (knots + multiplicities).
- **Revit** (`ferro-revit`): model curves → `NurbSpline` (or `Ellipse` /
  `Arc` / `Line` when recognised); **walls cannot have spline location
  curves in Revit**, so a NURBS wall goes out as a joined chain of arc walls
  fitted within 1 mm (biarcs, `simplify_curve`), with the warning
  `ferro.revit.curve_approximated`. Import of `NurbSpline` / `HermiteSpline`
  converts to `NurbsCurve`.

## Alternatives considered

- **All curve algorithms behind `Kernel` (keep the team rule).** solidcore
  has most of them, but snapping and previews call closest point, length and
  tessellation per mouse move; a kernel round trip per frame breaks D-62,
  and core tests and regeneration without a kernel could not build a wall on
  a spline. Rejected for curves; kept for surfaces.
- **A NURBS crate in `ferro-core`** (e.g. `curvo`, `nurbs`): a new core
  dependency, not all wasm32 / deterministic-tested, and APIs that do not
  follow D-09 / `tol`. The P0 math is about a few thousand lines from The
  NURBS Book; owning it keeps core pure. Rejected.
- **Polyline approximations as stored geometry** (SketchUp): fast, but loses
  exact lengths, Revit / IFC exact curves and Rhino-grade editing. Rejected;
  facets only where topology needs them (§4.2).
- **Exact curved edges in `Body` now** (phase 3 first): blocks every curve
  tool on a topology rewrite (radial edges, ADR 0004 §4). Rejected for now.
- **Rhino-style shortened knot vectors or STEP multiplicities in files**:
  either is fine; the full clamped vector matches Revit `NurbSpline` and The
  NURBS Book algorithms directly. Converters live at the edges.
- **`Ellipse` variant now**: rational NURBS is exact; a variant is only
  needed for round trips we do not have yet.
- **`join_curves`**: reads as Rhino, but `join` is a relationship in Ferro
  and must not mean two things. `merge_curves` instead.
- **Curves as `Form` edges only** (today's Line tool): a curve that drives
  walls or rails needs its own identity; `ModelCurve` gives it one and maps
  to Revit model lines.

## Consequences

- `Curve` loses `Copy`: call sites in `ferro-core`, `ferro-app`,
  `ferro-snap`, `ferro-io`, `ferro-revit` add `.clone()` (one mechanical PR
  with M7-7.11.1).
- The core-geometry rule "never put curved or NURBS algorithms in core"
  becomes "curve algorithms in core; surface algorithms behind `Kernel`".
- Facet output for lines and arcs is unchanged, so existing files, the
  corpus and the freeze fingerprint stay put; NURBS-bearing files need the
  new format version.
- `ferro-snap` must evaluate curves; it depends on `ferro-core` already.
- Railings / beams can ship at wave 1 with faceted sweeps and get exact
  kernel sweeps in phase 2 without a file change (the rail is the source).
- Revit export of spline walls is approximate by design (Revit limit).
- D-register entry: D-83.

## Amendment 1 (ACCEPTED 2026-12-06, Brain for the director): closed NURBS walls

Until now a closed NURBS location curve was refused (`create_wall` /
`set_wall` failed with `ferro.algo.unsupported`); the only closed walls were
full-circle arc walls. From this amendment a wall may follow a closed
horizontal NURBS curve too.

1. **Body.** The uncut body of a wall on a closed location curve (closed
   NURBS or full-circle arc) is a **ring**: the region between its two
   closed offset curves (`algo::offset` both sides), extruded by the height.
   It has no end faces. Side faces are faceted at the facet preset with a
   smooth group, as in §6.1; length and area stay exact.
2. **No ends, no end joins.** A closed wall has no start or end: it takes no
   part in end joins (ADR 0001 amendment 2), its join states and `join`
   rows at ends do not apply, and other walls may still T-join onto it.
3. **Openings.** Stations are taken modulo the curve length and an opening
   across the seam is cut in two pieces (ADR 0001 amendment 1, closed walls;
   M7-7.11.21).
4. **Failure.** If either offset curve folds or self-intersects (radius of
   curvature smaller than half the thickness somewhere, or a waist narrower
   than the thickness), the wall fails as an open wall does today, with the
   existing `ferro.geom.*` codes; nothing is created or changed.
5. **Unchanged.** No new key, failure code, unit or file format: a closed
   curve is already representable in `.fro` (the refusal was in the
   generator). `ferro.algo.unsupported` is no longer reported for a closed
   horizontal NURBS location curve. Revit export stays approximate (§9).
6. **Owners.** bim-model (`model/generate.rs` and the wall validation),
   core-geometry reviews the closed offset; kernel verifies (TREE
   M7-7.11.24).

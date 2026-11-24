# Rhino curve catalog

Goal: curves in Ferro are extremely easy. SketchUp alone is too limited, so Ferro
takes the full Rhino 8 curve and curve-based surface toolset and drives it with
SketchUp inference, the VCB and BIM elements that follow curves. Status at `6c59d8f`.

Legend: **P0** must · **P1** next · **P2** niche. **have** = exists today.
Shared input (3D snap, Shift lock, VCB, ✓ / double-click, Tab): [revit-elements.md § grammar](revit-elements.md#free-3d-drawing-grammar).

## How curves combine with Ferro

- **One tool family, Tab methods.** Curve tools are Tab methods of a few tools (Line, Spline, Arc/Circle, Rectangle/Polygon), not dozens of commands.
- **Constrained lines are snaps, not commands.** Perpendicular, tangent, extension, from-midpoint fold into inference.
- **VCB at any time:** length, `x,y,z`, `@dx,dy,dz`, `<angle`, `r=`, `n=`, `d=` (degree), `g2` (continuity).
- **Planar → host boundary.** A closed planar result becomes a floor / roof / ceiling / room / region boundary automatically.
- **Non-planar → path.** Railings, beams, sweeps, kerbs, adaptive repeaters follow any 3D curve.
- **Curve as driving element.** Elements reference a curve element by id; editing the curve regenerates them in one `Transaction` (Rhino History, Revit Model / Reference Lines). Needs ADR.

## 1. Curve creation

| Rhino command | What | Pri | Ferro combo |
|---|---|---|---|
| Line | 2-point segment | P0 have | 3D inference, Shift axis, VCB length / `<angle` |
| Line BothSides | Symmetric from midpoint | P0 | Alt variant; wall/beam centred on a pick |
| Line Perpendicular / Tangent / Extension | Constrained lines | P0 as snaps | Inference, no separate command |
| Line Normal / Bisector / Angled / Vertical / FromMidpoint | Other variants | P1 | Snaps or VCB |
| Polyline (Lines, Mode=Arc) | Chain, arc segments mid-chain | P0 | Core outline tool for every region element; A/L toggles segment type; auto-close, ✓ |
| PolylineOnSrf / OnMesh | Chain on a surface | P1 | Path on terrain (road, retaining wall) |
| Curve (control points) | NURBS by CVs, degree | P0 | `d=`; Tab CV ↔ interpolated |
| InterpCrv | NURBS through picked points | P0 | Architect default spline; walls, beams, railings, floor edges follow it |
| HandleCurve | Bezier handles per point | P0 | Pen tool; Tab method of Spline |
| InterpCrvOnSrf / CurveOnSrf | Curve on surface | P1 | Paths on curved roofs, shells |
| Sketch / SketchOnSrf | Freehand → fitted curve | P1 | Pen / tablet; fit tolerance from settings |
| CurveThroughPt / CurveThroughPolyline | Curve through points | P1 | Survey points → curve |
| Helix (flat, vertical, around curve) | Helix | P0 | Spiral stair, ramp, handrail path; `pitch`, `turns`, `r1,r2` |
| Spiral | Tapered spiral | P1 | — |
| Catenary | Hanging chain, 2 points + length | P1 | Arches, cable nets, tents |
| Conic / Parabola / Hyperbola | Conic sections | P2 | Arches; exact rational NURBS |
| TweenCurves | N curves between two | P1 | Terraces, louvres, fins |
| TextObject → curves | Font outlines | P1 | Signage, engraved text |
| Divide / DivideByLength / Measure | Points along curve | P0 | Arrays along curve (columns, posts, mullions, balusters); marks are snap targets |
| Circle: centre-radius, 2Pt, 3Pt, TTR | Circle | P0 | Tab method; 3Pt sets its own plane |
| Circle: TTT, AroundCurve, Vertical, FitPoints | Circle | P1 | — |
| Arc: 3Pt, start-end-point, tangent continuation, fillet arc | Arc | P0 | Matches Revit start-end-radius / tangent end, in 3D; VCB `r=` / angle |
| Arc: centre-start-angle, start-end-direction, tangent to curves | Arc | P1 | — |
| Ellipse (centre, diameter, foci, vertical) | Ellipse | P1 | Elliptical rooms, atrium openings |
| Rectangle: corner, centre, 3Pt, vertical | Rectangle | P0 (corner have) | 3Pt = free floor / wall panel; vertical = wall by diagonal |
| Rectangle rounded | Rounded corners | P1 | — |
| Polygon: centre, edge, `n=` | Regular n-gon | P0 have | VCB `n=` at any time |
| Polygon star | Star | P1 | — |
| Slot | Obround | P1 | Openings |
| ArcBlend | Arc blend | P2 | — |

## 2. Blends, fillets, offsets, curves from objects

| Rhino command | What | Pri | Ferro combo |
|---|---|---|---|
| BlendCrv G1 / G2 | Smooth bridge between ends | P0 | Join wall / rail paths; live handles; VCB `g2` |
| BlendCrv G3 / G4 | Higher continuity | P1 | — |
| Fillet (curves) / FilletCorners | Arc fillet, trims | P0 | Rounded wall, floor, kerb corners; VCB radius, live drag |
| Chamfer (curves) | Line chamfer, 2 distances | P0 | As fillet |
| OffsetCrv (both sides, cap, corner sharp/round/chamfer) | Parallel curve | P0 (faces only today) | Wall faces, slab edges, setbacks; both sides + cap → closed wall footprint |
| OffsetCrvOnSrf / OffsetMultiple | Offset on surface / many | P1 | Finish thickness on all room boundaries |
| OffsetNormal | Along surface normal | P2 | — |
| Connect / Extend to boundary | Make curves meet | P0 | Wall-join-like clean-up for free curves |
| Project | Curve onto faces | P0 | Plan curve → terrain / roof path, opening, cut line (imprint exists for planar faces) |
| Pull | Along normals | P1 | — |
| DupEdge / DupBorder / DupFaceBorder | Edges → curves | P0 | Source of "pick edges" for floors, roofs, railings, sweeps |
| Contour | Sections at spacing | P0 | Mass floors, terrain contours, waffles |
| Intersect / IntersectTwoSets | Surface intersection curves | P0 | Roof meets wall, slope meets slab; feeds kernel booleans |
| Section | Section curves | P1 | Section tool exists; expose output as curves |
| ExtractIsocurve / ExtractWireframe | Iso curves | P1 | Ribs, mullions on curved facades |
| Make2D | 2D from 3D | P1 | Belongs to views / sheets |
| Silhouette, CreateUVCrv / ApplyCrv, Crv2View, MeshOutline | Misc | P2 | — |

## 3. Curve editing

| Rhino command | What | Pri | Ferro combo |
|---|---|---|---|
| Trim / Split | Cut by cutters or point | P0 | Click-to-trim, hovered segment highlighted; auto-split on intersect while drawing |
| Extend (to boundary, by length) | Lengthen | P0 | VCB length; walls / beams extend the same way |
| Join / Explode | Chain ↔ pieces | P0 | Auto-join on draw within `tol` |
| CloseCrv | Close open curve | P0 | Automatic in region tools |
| SimplifyCrv | Near-lines/arcs → exact lines/arcs | P0 | Result goes to Revit as line/arc walls; run on import |
| Dir / Flip / Reverse | Direction | P0 | Wall exterior side = curve direction; arrows on hover |
| CurveBoolean | Region by clicking inside | P0 | Floor / room boundary from overlapping curves |
| ProjectToCPlane / SetPt | Flatten / set coordinates | P0 | "Make planar" for near-planar outlines within tolerance |
| PointsOn / EditPtOn | CV / edit-point grips | P0 | Same grips as floor vertices (M7-4.2); edit points by default |
| Insert / Remove point | Grip add/remove | P0 | `+` on segment midpoints |
| Gumball | Move / rotate / scale widget | P0 | Unifies Move/Rotate/Scale; VCB inside |
| ArrayCrv / ArrayCrvOnSrf | Array along curve | P0 | Balusters, columns, mullions, louvres; with Divide |
| Rebuild / Fair / FitCrv | Re-parameterise / smooth / simplify | P1 | "Clean" before a curve drives elements |
| MatchCrv | End continuity to another curve | P1 | — |
| ChangeDegree, InsertKnot, RemoveKnot, InsertKink, MakeUniform | NURBS structure | P1 | — |
| HBar | Tangent / curvature handles | P1 | Pen handles |
| SoftEditCrv / SoftMove | Falloff drag | P1 | Facade / landscape tweaks |
| Flow along curve | Deform along path | P1 | Facade module along a spline |
| CrvSeam | Closed curve seam | P1 (P0 internal for loft) | Auto-align seams for loft |
| Convert (curve → lines/arcs) | Approximate | P1 | NURBS to Revit/IFC targets that want arcs |
| CageEdit, Bend, Twist, Taper, Stretch, Splop | Deformations | P2 | — |

## 4. Analysis

| Rhino command | Pri | Ferro combo |
|---|---|---|
| Length | P0 | Live in status bar; railing quantities |
| ClosedCrv / gap check | P0 | Region tool marks gaps with a `Failure` (`ferro.geom.*`), never silent |
| IsPlanar | P0 | Decides flat floor vs sloped floor vs `Form` |
| Radius / Angle / Distance / EvaluatePt | P0 | Extend the Tape tool |
| CurvatureGraph, CurvatureCircle, GCon, CrvDeviation, ShowEdges | P1 | Rail quality, min radius for ramps / roads |

## 5. Surfaces from curves

| Rhino command | Pri | Ferro combo (element targets) |
|---|---|---|
| PlanarSrf | P0 have (horizontal) | Any 3D-planar loop, not only horizontal |
| ExtrudeCrv straight / both sides / cap | P0 | Push/pull any curve; wall = location curve × height |
| ExtrudeCrv tapered / to point / along curve | P1 | Tapered walls, pyramidal roofs, cones |
| Sweep1 (Roadlike) | P0 | Railings, handrails, beams, mouldings, kerbs, gutters, sweeps / reveals along any curve; profile stays upright |
| Pipe | P0 | Handrails, pipes, cables, tubes |
| Revolve | P0 | Domes, columns, balusters (family editor) |
| Loft | P0 | Masses from sections (Revit Create Form), towers, roofs by sections |
| Sweep2 | P1 | Twisting facades, stringers |
| NetworkSrf / EdgeSrf / Patch | P1 | Freeform roofs, canopies, terrain patches |
| RailRevolve, Ribbon, Fin, Unroll / Smash, SubD from curves | P2 | SubD later (D-39) |

## 6. Modelling aids (snaps)

| Rhino aid | Pri | Ferro today / combo |
|---|---|---|
| End, Near, Mid | P0 have | Extend to arcs / NURBS (mid = length midpoint) |
| **Int** (incl. apparent) | P0 | Missing; the most important missing snap |
| Cen | P0 | Missing |
| Tan | P0 | Missing |
| Perp (foot on curve from last point) | P0 | Partial (edge direction only) |
| Point (point objects / divide marks) | P0 | Missing |
| OnCrv / OnSrf constrain | P0 | Hover + Shift; OnFace exists |
| SmartTrack (point tracking) | P0 | Missing: hover a point, align with it on any axis |
| Ortho / angle step | P0 | Shift axis exists; add 15° / user steps, parallel/perp to last segment |
| Planar mode | P0 | See grammar; solves "3D points → planar floor" |
| CPlane to object / 3Pt / elevation | P0 | Optional: auto plane = hovered face, `Level` = named plane; `x,y,z` relative to it |
| Elevator mode (Ctrl height after XY) | P0 | Covers "3-point wall: length then height" |
| Record History | P0 elements, P1 `Form` | Curve-as-driving-element ADR |
| Quad, Knot / Vertex, Project modifier, grid snap | P1 | Project only as a modifier (Ferro is true 3D) |

## 7. Elements following curves

| Element | Curve need |
|---|---|
| Wall | Location curve accepts polyline / NURBS; 3D path → `Form`-backed or swept-profile wall |
| Floor / roof / ceiling | Planar mode; arc / NURBS edges in `Profile`; slope from 3 points |
| Railing / beam / kerb / gutter / pipe | Any 3D rail + Sweep1 Roadlike / Pipe; balusters by Divide + ArrayCrv |
| Stair / ramp | Path incl. helix, offset both sides, sweep |
| Grids, curtain grids, mullions | Divide, isocurves, ArrayCrv |
| Opening / void | Project closed curve onto host, kernel boolean |
| Toposolid | Contour, Patch |

## Kernel prerequisites

Missing today; each blocks the P0 rows above. Decided in
[ADR 0014](../decisions/0014-curves-nurbs-and-curve-tools.md) (curve algorithms in core,
surface algorithms behind `Kernel`, `ModelCurve`, `drive`, kernel phases); build order in
TREE M7-7.11. Kernel context:
[ADR 0007](../decisions/0007-kernel-solidcore.md); NURBS promise: [ADR 0004 §3](../decisions/0004-foundation-2.md), M5-9.1.

| Missing | Where | Today |
|---|---|---|
| `NurbsCurve` (degree ≤ 5, rational, clamped knots), `Ellipse`, polyline variant, joined curve chain; stable serde tags; `to_nurbs()` for one algorithm path | `geom::Curve` | `Line`, `Arc` only; `02-geometry.md` lists NURBS "later" |
| Evaluation: tangent, curvature, closest point, split, length parameter | `geom` | None |
| NURBS / cone / sphere / torus surfaces | `geom::Surface` | `Plane`, `Cylinder` (D-39) |
| Non-planar curve loops and 3D chains | `geom::CurveLoop` / `Profile` | Planar only |
| Curve intersect, offset, fillet, blend, fit, simplify | `algo` | None |
| Sweep, loft, revolve, pipe, offsets, blends exposed on `Kernel` | `algo::Kernel` + `ferro-kernel` | Booleans only; verify solidcore sweep/loft in the spike before the ADR |
| Curve element that walls / railings / sweeps reference (History) | `model` | None |
| Snaps: Int, Cen, Tan, Perp foot, point tracking, angle step, Planar mode | `ferro-snap` | See §6 |
| Glossary: control point, edit point, knot, degree, continuity G0–G4, rail, blend, loft, sweep; relation of construction plane to `WorkPlane` / `Level` | `05-naming-conventions.md` | None |
| Writers: Revit `NurbSpline` / `HermiteSpline`, IFC `IfcBSplineCurveWithKnots` | ferro-revit, ferro-io | None (ADR 0004 §3) |

Until then, ruled or planar approximations are display only, never stored as exact geometry.

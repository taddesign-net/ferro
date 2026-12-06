# core-geometry

Math, geometry, topology, planar algorithms, Form commands.

## Owns
- `crates/ferro-core/src/{math,geom,topo}/**`
- `crates/ferro-core/src/algo/{extrude,imprint,mesh,push_pull,error,mod}.rs`
- Curve algorithms (ADR 0014 §3): `crates/ferro-core/src/algo/{interpolate,construct,divide,intersect,split,trim,extend,merge,fillet,chamfer,blend,offset,rebuild,bounded_area}.rs` and their solidcore oracle tests in `crates/ferro-kernel/tests/curves.rs`
- `crates/ferro-core/src/ops/{form_commands,form_tests,stress_tests,fuzz_tests}.rs`
- `spikes/ezpz-eval/**` (constraint solver spike, TREE M5-31)

## Read first
- Foundation 01, 02, 05 §5.4 and §5.8.
- D-03…D-11, D-25, D-39, D-53.
- ADR 0004 §4.
- [kernel-spike](../review/kernel-spike.md) §7 (the shape of `Surface` and `Curve`).

## Rules
- Tolerances are fixed: `VERTEX_TOL` 0.01 mm, `SHORT_CURVE_TOL` 0.5 mm, `ANGLE_TOL` 1e-6.
- Topological decisions (orientation, inside, intersection) use the exact predicates in `geom::predicates` (D-53). Tolerances are only for merging vertices.
- Every topological algorithm returns lineage (D-25). Persistent ids are kept or reported deleted, never silently re-attached.
- A new `ferro-core` dependency needs an ADR. The allow-list is serde, serde_json, robust, earcutr and imbl.
- The core still builds for wasm32 (D-35; a CI job checks it).
- Test each algorithm with basic, degenerate and tolerance-edge cases, at 0°, 30° and 45° rotation and 5 km from the origin.
- Each invariant is checked in one central place: `Transaction::finish` or `Body::validate`.

## Never
- Check an invariant in one command only.
- Return `ferro.algo.unsupported` when a specific documented code exists.
- Return different codes for the same meaning.
- Put surface algorithms (NURBS surfaces, sweep, loft, revolve, projection onto curved faces, surface intersection) in core. They go behind `Kernel` ([kernel](kernel.md)). Curve algorithms (NURBS curves included) belong in core `algo` ([ADR 0014](../decisions/0014-curves-nurbs-and-curve-tools.md) §3).

## Lessons
- c75cf7e: `SHORT_CURVE_TOL` was checked only in `create_polygon`, so sub-0.5 mm edges slipped through other commands. The check now runs in `Transaction::finish`.
- 405e060: an inset past the middle of a face kept its orientation while mirroring. Check each edge's direction too; the code is `ferro.geom.offset_too_large`.
- M5-15.10: bow-tie outlines were accepted. Faces, floor outlines, holes and closed imprints now go through `polygon_is_simple` (`ferro.geom.self_intersecting_profile`). Touching holes fail with `ferro.geom.invalid_profile`.
- M5-15.8: `Body::validate` now runs an exact triangle-intersection test (`ferro.topo.self_intersecting`). Gaps: faces that share a vertex are not compared, and `Cylinder` faces are skipped.
- M5-15.7, 9952771: a pocket pulled back flush collapsed. Heal it by merging corners within `VERTEX_TOL` and removing the filled hole. The first fix regressed split-top, so always run the whole stress suite. Gap: coplanar faces split by an imprint stay two faces.
- M5-15.12.2: a collinear outline returns `ferro.geom.degenerate` from both `create_polygon` and `create_floor`.
- M5-31: ezpz reports "satisfied" for the last good priority level and does not list the constraints it dropped; with a duplicate guess it reports "satisfied" 193 mm off. Never trust a solver's own flag: re-check every constraint against `math::tol` and check `priority_solved()` (`docs/review/ezpz-spike.md` §8).
- M7-24.6.1: `cargo test` takes one positional filter. Pass several after `--` (`cargo test -p ferro-core -- imprint curve_edge`), or cargo refuses the command.
- M7-24.6.1: a vertex that an imprint cuts into a facet chord lies on the chord, not on the arc. `CurveEdge` checks allow `VERTEX_TOL` plus that sagitta. Never snap such a vertex onto the arc: that bends the neighbouring faces.
- M7-24.6.1: an additive saved key (`Body.curve_edges`) still needs a `FORMAT_VERSION` bump: an older reader ignores the unknown key and drops it on save. Ask interop for the bump in the same merge (06-interop rule 4; interop doc).
- M7-24.5.1 (kernel review): a new-start side lying in a neighbour's plane and running into it overlaps that face; left to `check_solid` it failed as `SelfIntersecting` / `NonManifold` naming scratch-rebuild face ids. Refuse such cases up front with one named error before any rebuild, and test every case the doc names.
- M7-24.5.4: a new-start side running into a coplanar neighbour is spliced into it as the plain push / pull merges a side, but only those sides: a side running away stays a new face (the ring). When every side of a one-loop face runs in, no ring is left and the result is exactly the plain push / pull (stretch, flush heal), so delegate rather than rebuild it; and map only topology errors of the rebuilt work body (push-through, prism) to `CollapseDetail` (code `ferro.algo.collapse`, topo text kept). Input-side errors, the delegated plain path and other algorithm errors keep their own error (kernel review).
- b9c998b: land the failing test first as `#[ignore]`, and enable it in the fix commit. No ignored test may remain at merge.
- M7-24.7: a quad with one corner lifted by `d` sits only `d / 2` off its Newell plane through the first point, so a fold starts at `d > 2 × VERTEX_TOL`, not `d > VERTEX_TOL`. Write tolerance-edge tests from `tol::VERTEX_TOL` with a clear margin on each side, never at the limit.
- M7-24.25.2: an edge-to-edge imprint also splits the two boundary edges it lands on, so "the first new edge" is often a boundary half; erasing it opens the solid. Find an imprinted chord by its two endpoints.
- M7-24.25.2: volumes in mm³ 5 km from the origin carry rounding far above `VERTEX_TOL`; compare volume changes relative to the volume (1e-6), never with `tol::eq_len`.
- integrate-1204 (family_direct): Form-edit tests that load a library family (`basic_door`) break when families restyle it (M7-7.12.18 added a frame and pulls, so the leaf face could no longer be offset, moved or spun). Strip a fixture family to the forms the test edits, and don't rely on a library family's look. A merge chain whose tests don't compile defeats `git bisect`: swap in the suspect file on a good base instead.
- M7-24.12.7: `imprint_face` snaps a line end within `VERTEX_TOL` of a corner onto that corner, so the soft side edge is not split and keeps its flag; a test that then looks for the line from the drawn point finds nothing. A boolean cut within `VERTEX_TOL` of corners lands on them the same way. Look up an imprinted or cut edge from where it lands. An end farther off splits the side, and the pieces come back hard (amendment 4 §2); at the command level a piece under `SHORT_CURVE_TOL` is refused as `ferro.geom.short_curve` and the soft set stays as it was.
- M7-24.12.12: `imprint_face` refused a point off the face's plane as `ferro.algo.unsupported`, though the tool briefs (line, polygon) list `ferro.geom.not_planar` for it and the doc comment promised a geometry error; a client could not tell "draw on the face" from "not built yet". It now returns `ferro.geom.not_planar`, and a curve that splits nothing returns `ferro.geom.degenerate` as the doc comment and `ferro-tools` promise (two return sites: no new edge, and new edges but no new region, e.g. a closed sliver under `VERTEX_TOL`²). When you add a refusal, grep the tool briefs and `ferro-tools` descriptions for the code they already promise, and pin it in a test (an `is_err()` check let this pass for months).
- M7-7.11.19: an arc segment count was `ceil(sweep / step)`. A sweep that should be a whole number of steps can come out one ulp above it (`Arc::from_three_points` gives π + 1 ulp on macOS but not under glibc), so the count changed by platform and rotation, and an arc wall's cut and uncut bodies disagreed on ubuntu. Every count goes through `math::tol::angle_segments`, which treats a sweep within `ANGLE_TOL` above a whole number of steps as that number. Never `ceil` a quotient of computed angles directly.

## Interfaces
- [kernel](kernel.md): the shape of `Body`, lineage, snap.
- [bim-model](bim-model.md): `Transaction::finish`, `Profile`.
- [drawing-tools](drawing-tools.md): imprint and `WorkPlane` semantics.
- [interop](interop.md): the serde tags of `Body`, `Surface` and `Curve` (stable strings).

## Done
- [ ] Tests at the tolerance edges: ±0.005 mm around `VERTEX_TOL`, and just below `SHORT_CURVE_TOL`.
- [ ] Fuzz still runs in under 10 s in debug.
- [ ] Spec ch. 02 updated if a concept changed.

## Verify
```
cargo test -p ferro-core -- stress_tests fuzz_tests scenario_tests predicates topo::body
cargo build -p ferro-core --target wasm32-unknown-unknown
```

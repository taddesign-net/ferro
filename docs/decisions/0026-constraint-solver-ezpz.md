# 0026. Geometric constraint solver ezpz behind a `ConstraintSolver` seam

- **Status:** Accepted (2026-11-29, owner approval; spike M5-31 passed on all four
  targets, §Notes)
- **Date:** 2026-11-28 (amended 2026-11-29 with the spike findings, §Amendments)
- **Affects:** D-95 (this ADR), D-19, D-35, D-54; 05-naming (new term); ADR 0013 (family
  editor), ADR 0016 (dimensions); M7-7.3.15, M7-7.7.5 (stair by sketch), M6-7, M6-9

## Context

D-54 keeps model-level relations (level, host, alignment, equal spacing) on
ordered regeneration. A **full simultaneous solver** is allowed only inside
sketch profiles and the family editor. That is where Ferro needs one:

- **Family editor (M7-7.3.15).** Named reference planes, labelled dimensions,
  EQ, padlocks, flexing types (M7-7.3.16).
- **Sketches.** Floor, roof and stair by sketch (M7-7.7.5) and profiles of
  Forms: coincident, horizontal / vertical, parallel, perpendicular, tangent,
  equal, distance and angle.
- **M6-7 and M6-9, partly.** Typing a temporary dimension (M6-7) on a model
  element moves it directly, with no solve. Parameter formulas (M6-9) need an
  **expression evaluator** with units in dependency order, not a geometric
  solver. The solver only matters for them inside a family, where a formula
  drives a labelled dimension.

Ferro has no solver today. The glossary forbids "Constraint" as a synonym for
`Relationship`, so the solver's own concept needs its own term.

**ezpz 0.2.29** (checked 2026-11-28, crates.io and the crate source, read only):

| Point | Finding |
|---|---|
| Licence | MIT (repository LICENSE; the published crate has no licence file, only the `license` field). Compatible with MPL-2.0 |
| Scope | **2D only.** Entities: point, line segment, circle, circular arc, scalar distance. About 25 constraint kinds: fixed, coincident, point on arc, distance (fixed or variable), horizontal / vertical distance, point–line distance, horizontal, vertical, angle between lines or points, parallel / perpendicular (as angle), equal length, equal scalar, radius, arc length / angle, midpoint, symmetric, line–circle and circle–circle tangent. No ellipse, spline or 3D |
| Engine | Levenberg–Marquardt on a sparse Jacobian (`faer`). Constraints carry **priorities**, so lower-priority constraints give way first. Reports unsatisfied constraints, warnings (degenerate input, "should be parallel / perpendicular") and a **freedom analysis** (which variables are still free). It also has a text format for constraint problems, useful for test fixtures |
| Maturity | 0.2.x, **API not stable**. 13 releases since 2024-11, last 2026-08-05. Maintained by KittyCAD (Zoo) for its CAD product; about 57 stars |
| Dependencies | `faer` (default features off: `std`, `sparse-linalg`; no rayon), `indexmap`, `libm`, `thiserror`, `winnow`, `mutants` (an attribute-only crate). `image` only behind `residual-viz` |
| Purity, wasm32 | No IO in the library path (only the optional visualiser writes images). Pure Rust. The spike (M5-31) built and ran it on `wasm32-unknown-unknown` with results bit-identical to macOS arm64; Linux and Windows are not run yet (decision 6) |
| Determinism | An iterative float solver. The same binary and input gives the same result, but results may differ in the last bits across targets (SIMD / FMA paths in `faer`). Decision 4 handles this |

## Decision

1. **New glossary term `GeometricConstraint`**: a relation between sketch or
   family-editor geometry, solved simultaneously (D-54). It is distinct from
   `Relationship`, which stays the model-level row. Bare "Constraint" stays
   forbidden. Added to 05-naming on acceptance (2026-11-29).
2. **The seam is a trait in `ferro-core`**, at the `algo` layer:
   `ConstraintSolver: Send + Sync` with
   `solve(&SolveRequest) -> Result<SolveResult, SolveError>`. The request and
   result are Ferro types: points in mm, angles in radians, `GeometricConstraint`
   ids, priorities, and the previous solution as the initial guess. The result
   holds solved values, unsatisfied ids and **free variables**, mapped back to
   the entity ids that own them (for the UI colouring). It carries **no
   degree-of-freedom count**: ezpz lists free variables, not degrees of freedom
   (8 free variables for 2 DOF in the spike), and a true count needs a rank
   computation. A later note may add one, computed in `ferro-solver`.
   **`ferro-core` gets no solver dependency** and stays pure.
3. **A new crate, `ferro-solver`** (owner: core-geometry; kernel team reviews),
   implements the trait on ezpz. It is the only crate that depends on ezpz.
   ezpz types never cross the trait. It is injected like the kernel (ADR 0007
   §4): the `Session` holds `Option<Arc<dyn ConstraintSolver>>`. Without one,
   a solve fails with `ferro.solver.unavailable`, never a panic.
4. **Determinism (D-19).** The **solved values are stored** in the document (or
   the `.ffa`) with the constraints. Opening a file never re-solves.
   Regeneration re-solves only geometry whose constraints or inputs changed,
   starting from the stored solution. So files and journals do not depend on
   last-bit differences between platforms. A solve result counts only when every
   constraint holds within `math::tol`; otherwise the edit fails.
5. **Stable failure codes**: `ferro.solver.unavailable`,
   `ferro.solver.conflicting` (unsatisfied constraints listed),
   `ferro.solver.diverged`. Under-constrained geometry is **not** a failure; the
   free variables are reported to the UI, which draws the free geometry in
   another colour. No DOF number is shown (decision 2). Over-constrained input
   fails and rolls back the edit, as any command does. That includes a dropped
   priority level (amendment 1): there is no "gave way" result.
6. **Gate before acceptance: a spike** (core-geometry, TREE M5-31). It lives in
   `spikes/ezpz-eval/`, a standalone Cargo project outside the workspace (no
   crate is added to the workspace), and reports in `docs/review/ezpz-spike.md`.
   - Build it for `wasm32-unknown-unknown`, macOS, Linux and Windows.
   - Solve the family cases of ADR 0013 (door frame, EQ pair, labelled width,
     flexing between min and max) and a 40-entity sketch.
   - Check that the same result comes out on macOS arm64, Linux x86-64,
     Windows x86-64 and wasm32 within `math::tol`.
   - Measure solve time against D-62: tool feedback < 16 ms for 200 constraints.
   - Feed it bad input (NaN, zero-length lines, contradictions): no panics.
7. **Out of scope.** 3D constraints, splines and ellipses in sketches: ezpz
   lacks them. A later note may extend the seam with another implementation.
   M6-9's formula evaluator is its own design (it gets its own ADR or a note on
   ADR 0013) and does not depend on this solver.
8. **Pin** an exact version with default features off. Bump it only in its own
   PR that reruns the spike cases.

## Amendments (2026-11-29, from the M5-31 spike)

Sources: `docs/review/ezpz-spike.md` §8 (core-geometry) and
`docs/review/ezpz-spike-verify.md` §5 issues 1–3 (kernel). All of them bind
`ferro-solver`, the adapter that implements the trait on ezpz.

1. **Dropped priority levels fail the edit.** ezpz solves priority levels in
   order (priority number 0 is the highest). When a level fails, it returns the
   last good level's result as "satisfied" and leaves the dropped constraints
   out of `unsatisfied`. The adapter treats any drop as a conflict: every
   constraint whose priority **number is greater than** `priority_solved()` is
   added to the unsatisfied list, and the solve fails with
   `ferro.solver.conflicting`. The list puts the dropped constraints first,
   highest priority number first, as the likely culprits. After a drop, ezpz's
   freedom analysis covers only the solved levels (the spike saw all 16
   variables reported free), so **no `free_variables` are returned** on that
   path.

   *Why fail, not a "gave way" list.* Decision 5 already says over-constrained
   input fails and rolls back. A successful edit that quietly drops a labelled
   dimension or an EQ breaks the M5-19 rule that nothing changes silently, and
   the user would see a family flex differently from what it says. It also
   keeps one result shape: a solve either holds every constraint within
   `math::tol` (decision 4) or fails. Priorities still matter: they steer the
   solve and order the conflict list. A "gave way" mode can be added later by a
   note, if the family editor needs soft constraints.
2. **The adapter owns the ids.** ezpz indexes values by id. A duplicate guess
   returned "satisfied" with a 193 mm error, and sparse ids allocate up to the
   largest id. The adapter numbers ids densely `0..n` itself, passes one guess
   per id in id order and maps results back. Caller ids never reach ezpz.
3. **Validate before solving.** On wasm32 a panic is an abort. Before calling
   ezpz, the adapter rejects with `ferro.geom.degenerate` (existing code):
   - NaN or infinite values, and coordinates outside the model range;
   - any line used as a direction that is **shorter than `VERTEX_TOL`**, not
     only zero length. ezpz's own degeneracy check uses an absolute 1e-4 mm, so
     lines between 1e-4 mm and `VERTEX_TOL` pass ezpz but are degenerate in
     Ferro.

   The list of internal ezpz panic sites the adapter must stay away from
   includes `unreachable!` in `is_satisfied` (`lib.rs:366`), as well as the
   sites in the spike report. `ferro-solver` gets its own fuzz test; the spike's
   generator can move over.
4. **Residual tolerance 1e-12, and decision 4's re-check is the real gate.**
   ezpz marks a constraint satisfied when every residual is below an absolute
   1e-4, whatever `convergence_tolerance` is set to. That is up to 1e-4 mm or
   1e-4 rad, 100 × `ANGLE_TOL`. So ezpz's "satisfied" is never trusted alone:
   decision 4's re-check against `math::tol` is the only check that matches
   Ferro's tolerances. The convergence tolerance is set to 1e-12 rather than
   the default 1e-8, because line–arc tangency written as "point–line distance
   = radius" is a double root. At 1e-8 the tangency angle is only good to
   5.3e-6 rad, which is more than `ANGLE_TOL`. At 1e-12 it is good to 8.8e-8 rad,
   for 6 more iterations and about 0.05 ms. A simple-root formulation (radius
   perpendicular to the line, or a tangent constraint on a companion circle) was
   not tested; `ferro-solver` may revisit the value with it.
5. **Free variables, not DOF.** Decisions 2 and 5 are amended as written
   above: `SolveResult` carries `free_variables` mapped to entity ids, and no
   DOF count.
6. **Conflict lists are broad.** ezpz lists a superset (7 of 13 constraints in
   the spike), not the minimal conflicting set. That is enough for
   `ferro.solver.conflicting` with a list. A "which dimension conflicts" UI
   needs a minimal-set search in `ferro-solver` first; that is a later leaf.
7. **Gate on x86-64.** The ADR moves to Accepted only after the Linux x86-64
   and Windows x86-64 runs (in CI) give the same results as
   `results/arm64-darwin.txt` within `math::tol`, checked with
   `ezpz-eval compare`.

Adapter notes from the spike, not decisions:
- ezpz's doc comments for `Horizontal` and `Vertical` are swapped; the code is
  right (`Vertical` means equal x).
- `PointLineDistance` and `HorizontalDistance` are signed.
- `LinesAtAngle` is satisfied by both θ and θ + π.
- A warm start did not make the 200-constraint solve faster, because each solve
  rebuilds the sparse structure. Caching that structure is the first
  optimisation if the budget tightens.
- The spike's 200-constraint case is axis-aligned only. `ferro-solver` adds a
  mixed nonlinear 200-constraint benchmark before the family editor relies on
  D-62.

## Notes

- **2026-11-29, acceptance (owner approval).** Amendment 7's gate is met. CI run
  46221513803 on branch `m7/qa-ezpz-ci` passed on Linux x86-64 and Windows
  x86-64: 1151 of 1151 solved values are bit-identical to macOS arm64 and
  wasm32. `sketch_200` took 1.5 ms on Linux and 3.1 ms on Windows (D-62:
  < 16 ms). The term `GeometricConstraint` and the `ferro.solver.*` codes are
  in 05-naming. The crate `ferro-solver` is TREE M5-33.

## Alternatives considered

- **Hand-written solver** (Newton / LM on our own sparse matrices). Doable,
  but DOF analysis, conflict reporting and robust convergence are most of the
  work. Better to start with ezpz behind the seam and replace it if needed.
- **SolveSpace's solver (C++ libslvs, GPLv3).** Mature, but GPL is incompatible
  with MPL-2.0 distribution, and it is C++.
- **PlaneGCS (FreeCAD, LGPL C++).** Mature and has splines, but it is C++,
  LGPL, and has no wasm32 story.
- **SolidCraft's `sketch` crate (MIT / Apache, Rust; noted in
  `docs/review/2026-11-solidcraft-solidworks.md`).** A serious alternative. The
  M5-31 spike did not run it; the seam keeps the choice open.
- **Chili3D's solver (AGPL).** Excluded by licence (`docs/review/chili3d-study.md`).
- **`argmin` / generic optimisers.** No constraint vocabulary, DOF or conflict
  analysis; we would be writing the solver anyway.

## Consequences

- The family editor and sketches can be built on a real solver without tying
  `ferro-core` to it.
- `ferro-solver` adds `faer` to the app, CLI and MCP builds: compile time grows,
  the core does not.
- Storing solved values makes files a little larger and makes opening files
  independent of the solver. Editing a family without a solver fails cleanly.
- Over-constrained or conflicting families fail instead of flexing with a
  dropped constraint. Users fix them from the conflict list.
- The UI can colour free geometry but cannot show a DOF number until a rank
  computation is added.
- The 0.x API means bumps must be deliberate; the trait limits the blast radius
  to one crate.

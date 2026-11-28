# 0026. Geometric constraint solver ezpz behind a `ConstraintSolver` seam

- **Status:** Proposed (owner 2026-11-28: run the spike first, TREE M5-31)
- **Date:** 2026-11-28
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
| Purity, wasm32 | No IO in the library path (only the optional visualiser writes images). Pure Rust; `faer` without rayon should build for `wasm32-unknown-unknown`. **Not verified yet**: the spike in decision 6 is the gate |
| Determinism | An iterative float solver. The same binary and input gives the same result, but results may differ in the last bits across targets (SIMD / FMA paths in `faer`). Decision 4 handles this |

## Decision

1. **New glossary term `GeometricConstraint`**: a relation between sketch or
   family-editor geometry, solved simultaneously (D-54). It is distinct from
   `Relationship`, which stays the model-level row. Bare "Constraint" stays
   forbidden. The coordinator adds the term to 05-naming when this ADR is
   accepted.
2. **The seam is a trait in `ferro-core`**, at the `algo` layer:
   `ConstraintSolver: Send + Sync` with
   `solve(&SolveRequest) -> Result<SolveResult, SolveError>`. The request and
   result are Ferro types: points in mm, angles in radians, `GeometricConstraint`
   ids, priorities, and the previous solution as the initial guess. The result
   holds solved values, unsatisfied ids, free variables and degrees of freedom.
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
   degrees of freedom are reported to the UI (DOF display, free geometry in
   another colour). Over-constrained input fails and rolls back the edit, as any
   command does.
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
  spike should run the same cases on it if it is published separately; the seam
  keeps the choice open.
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
- The 0.x API means bumps must be deliberate; the trait limits the blast radius
  to one crate.

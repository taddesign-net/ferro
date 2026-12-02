# 0024. NURBS library curvo: test oracle, not a core dependency

- **Status:** Accepted (2026-11-28, owner approval)
- **Date:** 2026-11-28
- **Affects:** D-93 (this ADR), D-19, D-35, D-78; ADR 0007, ADR 0014 §1, §3; M5-9.1

## Context

M5-9.1 asks for the surface and curve types Ferro still lacks (cone, sphere,
torus, NURBS surface) in data, in the file and in the writers. The owner asked
whether [curvo](https://github.com/mattatz/curvo) should supply them.

Ferro already has a lot of this:

- `ferro-core::geom::NurbsCurve` (ADR 0014 §1, about 1 200 lines). It covers
  evaluation, derivatives, exact length, closest point, split, sub-curve, degree
  elevation, join, extension, and exact lines and arcs as NURBS.
- The curve algorithms in `algo` (interpolate, offset, fillet, blend, divide,
  rebuild).
- ADR 0014 §3: curve algorithms live in `ferro-core` with **no new dependency**.
  Surface algorithms stay behind `Kernel`.
- ADR 0007: solidcore (inside `ferro-kernel`) already has NURBS surfaces,
  extrude, revolve, sweep, loft and offset.

M5-9.1 itself is about types and serialisation. Neither needs a library.

**curvo 0.3.3** (checked 2026-11-28, crates.io and the crate source, read only):

| Point | Finding |
|---|---|
| Licence | MIT (repository and crate). Compatible with MPL-2.0: permissive, keep the notice |
| Scope | NURBS curves and surfaces. Interpolation, extrude, loft, sweep, revolve, closest point, curve–curve / curve–plane / surface–curve intersection, trimmed surfaces, curve booleans, offset, fillet, tessellation |
| Maturity | 0.x and **not API-stable**: 99 releases since 2024-04; 0.2.0 → 0.3.3 in three weeks (2026-09-29 → 2026-10-19); one main author; about 220 stars |
| Dependencies | `nalgebra`, `simba`, `argmin`, `geo` (which pulls `i_overlay`), `spade`, `robust`, `gauss-quad`, `hashbrown`, `itertools`, `ordered-float`, `anyhow`. Bevy only behind a feature |
| Purity | No IO in the library path. Several tessellation paths use `std::collections::HashMap` with its random hasher, so whether the output order is deterministic must be tested (D-19) |
| wasm32 | Built for wasm32 by its users, but on `wasm32-unknown-unknown` it turns on `argmin`'s `wasm-bindgen` feature, which links JS glue. That is acceptable in an app, not in `ferro-core` (D-35 wants a pure core build) |
| Panics | Library code uses `unwrap` / `expect` in many places. Ferro must not reach them with user input |

## Decision

1. **`ferro-core` does not depend on curvo.** M5-9.1 adds the types
   (`Surface::{Cone, Sphere, Torus, Nurbs}`, `NurbsSurface` data) in `geom` by
   hand, following the STEP / solidcore-record shapes in ADR 0007 §5. The same
   stable serde tags rule applies. ADR 0014 §3 stays as it is.
2. **curvo may be a `dev-dependency` of `ferro-core`** (core-geometry) as a
   **test oracle**. Property tests compare our `NurbsCurve` (point, derivatives,
   length, closest point, split) with curvo on random curves within `math::tol`.
   A dev-dependency changes neither the core's build nor its wasm32 check.
3. **Runtime use only behind the seam.** If the M5-9 work shows a surface
   operation that solidcore lacks and curvo has, it is added to the `Kernel`
   trait and implemented in **`ferro-kernel`**, the only runtime crate allowed
   to depend on curvo. curvo types never cross the trait; Ferro `Curve` /
   `Surface` / `Body` go in and out, as with solidcore. That use needs a note on
   this ADR naming the operation.
4. **Pin** an exact version (`=0.3.x`) with default features off. Bump it only
   in a PR that reruns the oracle tests and the corpus (M5-17).
5. **Licence note.** Wherever curvo ships, the third-party licence notices
   (none exist yet; qa-release creates them with the first runtime dependency
   that needs one) list it as MIT.

## Alternatives considered

- **curvo inside `ferro-core` for everything NURBS.** Rejected for now. It would
  pull in about ten crates against D-19 and §7.2 rule 2, risk unordered hash
  output, bring JS glue to wasm32, and duplicate the `NurbsCurve` and algorithms
  that ADR 0014 already shipped. An API that is still changing every few weeks
  would also churn the core.
- **Keep everything hand-written, no curvo at all.** Possible. We would lose a
  cheap independent oracle; The NURBS Book algorithms are easy to get subtly
  wrong (knot multiplicity, rational derivatives).
- **kurbo.** 2D Bézier only, no NURBS and no 3D. Good for UI paths, not for
  model geometry.
- **truck (`truck-geometry`).** Has B-splines and NURBS surfaces, but ADR 0007
  set truck aside, and mixing two kernels' geometry types is what the seam
  avoids.
- **solidcore for every surface operation (status quo).** Remains the default
  under decision 3; curvo is only a fallback for a named gap.

## Consequences

- M5-9.1 stays a pure data task for core-geometry plus writers for interop. No
  dependency work blocks it.
- Core NURBS code gets an independent check at no runtime cost.
- If curvo is ever used at runtime, it costs `ferro-kernel` build time and
  size, not the core.
- Risk: curvo's churn breaks the oracle tests on a bump. They are pinned, so
  bumps are deliberate.

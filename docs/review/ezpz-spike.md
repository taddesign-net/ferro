# ezpz constraint solver spike (TREE M5-31, ADR 0026 decision 6)

- **Status:** Evaluation report, 2026-11-28, core-geometry. Verifier: kernel.
- **Question:** can ezpz 0.2.29 sit behind the `ConstraintSolver` seam of ADR 0026 for
  sketches and the family editor: wasm32, the same results on every target within
  `math::tol`, the D-62 budget, no panics on bad input, and a compatible licence?
- **Spike code:** [`spikes/ezpz-eval/`](../../spikes/ezpz-eval/README.md), a standalone
  Cargo project with its own `[workspace]` and `Cargo.lock`. No root `Cargo.toml`,
  `crates/**` or workspace `Cargo.lock` change. ezpz is pinned `=0.2.29`, default features off.
- **Raw results:** `spikes/ezpz-eval/results/arm64-darwin.txt` and `results/wasm32.txt`
  (every solved value as raw `f64` bits).

## 1. Summary

| Gate (ADR 0026 decision 6) | macOS arm64 | wasm32-unknown-unknown | Linux x86-64 | Windows x86-64 |
|---|---|---|---|---|
| Builds | **yes** | **yes** (Node 26) | **not run** | **not run** |
| All cases give the expected outcome | **yes** (26 solves) | **yes** (26 solves) | not run | not run |
| Same bits as macOS arm64 | — | **yes, all 26 solves** (max diff 0) | not run | not run |
| Same input twice gives the same bits | **yes** | **yes** | not run | not run |
| 200 constraints < 16 ms (D-62) | **1.63 ms** median, 2.01 ms max | **3.23 ms** median, 3.33 ms max | not run | not run |
| Bad input: no panic | **0 panics** (12 cases + 400 000 fuzz sketches) | **0 traps** (12 cases + 40 000 fuzz sketches) | not run | not run |
| Licence | MIT; whole dependency tree permissive (§6) | | | |

**Recommendation: accept ADR 0026 with amendments (§8).** ezpz solves every case,
builds and runs on wasm32 with bit-identical results to macOS arm64, is 5–10× under the
D-62 budget for 200 constraints, and never panicked. The amendments come from four
findings that the adapter in `ferro-solver` must handle (priority levels dropped silently,
"satisfied" with bad ids, tangency accuracy at the default tolerance, no DOF count), plus
the Linux x86-64 and Windows runs that this machine cannot do. Acceptance should wait for
those two runs (§7).

## 2. Method

- Machine: Apple M4 (Darwin 25.4), rustc 1.97.0, Node v26.13.1. No Linux or
  Windows machine was available; **no Linux or Windows numbers are reported, none are guessed.**
- Units are mm and radians, as in Ferro. Geometry is at building scale (door 900 × 2100,
  gable 6000 wide).
- Every solve is **re-checked by an independent checker** in the spike (not ezpz's own
  residuals): coincidence, distances, signed point–line distances, symmetry, arc radius
  in mm against `VERTEX_TOL` = 0.01 mm; angles and tangency in radians against
  `ANGLE_TOL` = 1e-6. That is the acceptance rule of ADR 0026 decision 4.
- Time: median and max of 50 solves of `solve_analysis` (freedom analysis on), release build.
  Native uses `Instant`; wasm32 imports `performance.now()` from Node.
- Cross-target: `ezpz-eval compare` reads two reports and gives, per solve, the largest
  absolute difference and whether every value is bit-identical.
- wasm32 runs the same library through three `extern "C"` exports driven by
  `run-wasm.mjs`; a Rust panic on wasm32 is an abort (trap), which the script catches per case.

## 3. Cases and results (macOS arm64 = wasm32, bit-identical)

Constraint indices refer to the order in `spikes/ezpz-eval/src/lib.rs`.

| Case | Entities / vars / constraints | Outcome | Iter. | Unsatisfied | Free variables (freedom analysis) | Max error mm / rad | Within `math::tol` |
|---|---|---|---|---|---|---|---|
| rectangle (4 lines, separate ends, coincident, H/V, 1200 × 800) | 12 / 16 / 12 | satisfied | 2 | — | none | 5.1e-10 / 0 | yes |
| rectangle_5km (same at 5 km, 5 000 000 mm) | 12 / 16 / 12 | satisfied | 2 | — | none | 9.3e-10 / 0 | yes |
| tangent_arc (r 300 fillet between H and V lines) | 8 / 10 / 9 | satisfied | 15 | — | none | 4.2e-9 / **5.3e-6** | **no** (tangency angle) |
| tangent_arc_tight (same, residual tolerance 1e-12) | 8 / 10 / 9 | satisfied | 21 | — | none | 9.7e-13 / 8.8e-8 | yes |
| profile_dims (gable: distances, perpendicular, symmetric ×2, equal length, 150° angle, apex on axis) | 14 / 14 / 12 | satisfied | 3 | — | 11, 13 (the axis end points slide along the axis: correct) | 1.6e-10 / 2.4e-14 | yes |
| door_frame (ADR 0013: reference lines, EQ about the centre, labelled width, height, jambs) | 22 / 28 / 28 | satisfied | 3 | — | none | 2.6e-16 / 0 | yes |
| door_frame flex → 600 (min), warm start | | satisfied | 2 | — | none | 4.0e-17 / 0 | yes |
| door_frame flex → 1200 (max), warm start | | satisfied | 2 | — | none | 2.1e-16 / 0 | yes |
| door_frame flex → 900 (back), warm start | | satisfied | 2 | — | none | 2.1e-16 / 0 | yes |
| over_consistent (rectangle + agreeing diagonal) | 12 / 16 / 13 | satisfied | 3 | — | none | 1.4e-12 / 0 | yes |
| over_conflicting (rectangle + diagonal 1600) | 12 / 16 / 13 | **unsatisfied** | 30 | 0, 1, 4, 5, 10, 11, 12 | none | 31.7 / 0 | no (expected) |
| over_priority (rectangle priority 0, diagonal priority 1) | 12 / 16 / 13 | satisfied, priority solved 0 | 2 | — (diagonal **not listed**) | none | 5.1e-10 / 0 | yes |
| over_priority_reversed (diagonal 0, rectangle 1) | 12 / 16 / 13 | **satisfied**, priority solved 0 | 2 | — (rectangle **not listed**) | all 16 | 165 / 0 | **no** |
| under_constrained (rectangle without width and anchor x) | 12 / 16 / 10 | satisfied | 2 | — | 0, 2, 4, 6, 8, 10, 12, 14 (every x: translation + width) | 5.0e-10 / 0 | yes |
| sketch_40 (closed rectilinear outline, 20 points + 20 lines) | 40 / 40 / 40 | satisfied | 2 | — | none | 4.2e-15 / 0 | yes |
| sketch_200 (17 free-end rectangles in a row) | 204 / 272 / 204 | satisfied | 2 | — | none | 4.2e-9 / 0 | yes |
| sketch_200 drag width 1000 → 1050, warm start | | satisfied | 2 | — | none | 2.9e-15 / 0 | yes |
| sketch_200_rough (corners off by up to ~500 mm) | 204 / 272 / 204 | satisfied | 3 | — | none | 1.1e-13 / 0 | yes |

Solved values (examples; the full lists are the `V` lines of the result files):
rectangle far corner (1200.000000000, 800.000000002); rectangle_5km far corner
(5 001 200.000000000, 5 000 800.000000003); tangent arc centre (1700, 300); gable apex
(3000, 4732.050807569) = 3000 + 3000 · tan 30°; door frame left / right planes and jambs
x = ∓450 / ∓400 at width 900, ∓300 / ∓250 at 600, ∓600 / ∓550 at 1200, and back to
exactly ∓450 / ∓400 at 900.

## 4. Bad input (both targets)

| Case | Result | Panic / trap |
|---|---|---|
| NaN initial guess | unsatisfied, 0 iterations, values NaN | no |
| NaN dimension | unsatisfied, 0 iterations | no |
| Infinite fixed value | unsatisfied after 35 iterations | no |
| Zero-length line in an angle and an equal-length constraint | unsatisfied, 4 "degenerate" warnings | no |
| Zero-length symmetry axis | unsatisfied, 2 warnings | no |
| Contradiction (same pair 100 and 200 apart) | unsatisfied [2, 3] | no |
| Constraint names a variable with no guess | `Err(MissingGuess)` | no |
| Duplicate guess for one variable | **"satisfied", but the re-check is 193 mm off** | no |
| Sparse id 5 000 000 | `Err(FaerMatrix OutOfBounds)`; allocates O(max id) first | no |
| Negative distance | unsatisfied | no |
| No constraints | satisfied, guesses returned | no |
| Fuzz: random sketches with NaN / ±inf / 0 / 1e300 / negative values, 18 constraint kinds, random priorities | native 200 000: 44 323 satisfied, 155 677 unsatisfied, 0 errors; wasm32 20 000 | **0 / 0** |
| Fuzz: the same with ids that have no guess | native 200 000: 194 699 errors, rest solved; wasm32 20 000 | **0 / 0** |

The library still has `unwrap()`s on internal invariants (`solver.rs:311`, `:416`, mutex
locks at `lib.rs:293`, `solver.rs:341`, `:386`). None fired. On wasm32 a panic is an abort
that `catch_unwind` cannot stop, so the adapter must validate before calling (§8).

## 5. Cross-target difference and determinism

| Pair | Solves compared | Largest difference | Bit-identical |
|---|---|---|---|
| macOS arm64 vs wasm32 | 26 (1 151 values) | **0** | **26 / 26** |
| macOS arm64 vs Linux x86-64 | not run | — | — |
| macOS arm64 vs Windows x86-64 | not run | — | — |

The same input solved twice gave the same bits in every case on both targets. The
x86-64 runs are the real open risk: `faer` pulls `private-gemm-x86` and `pulp`, which pick
AVX2 / FMA / AVX-512 kernels at run time, so x86-64 results may differ in the last bits
from arm64 and between x86 CPUs. For these problem sizes the sparse path may never reach
those kernels (arm64 NEON and scalar wasm32 agree to the bit), but that needs the run.
ADR 0026 decision 4 (store solved values, never re-solve on open, accept only within
`math::tol`) already makes last-bit differences harmless; the run tells us whether the
difference stays far below `VERTEX_TOL`.

## 6. Cost: build time, binary size, licence

| Item | Value |
|---|---|
| Clean release build of the spike (all dependencies), native | 28.7 s wall (84 s CPU), Apple M4 |
| Clean release build, wasm32 library | 24.6 s wall (39 s CPU) |
| Crates in the dependency tree (normal, all targets) | 64; new to the Ferro workspace: `faer`, `faer-traits`, `gemm` (+5 sub-crates), `nano-gemm` (+5), `private-gemm-x86`, `pulp`, `qd`, `dyn-stack`, `equator`, `generativity`, `raw-cpuid`, `sysctl`, `num_cpus`, `num-complex`, `mutants`, … (`indexmap`, `winnow`, `thiserror`, `libm`, `bytemuck`, `num-traits` are already in the workspace) |
| Native binary size added (stripped, arm64) | 1 135 040 − 392 848 bytes = **≈ 725 KiB** (spike runner vs `baseline` bin) |
| wasm32 module, whole spike (unoptimised, no `wasm-opt`) | 686 729 bytes ≈ 671 KiB (an upper bound for what ezpz adds) |
| Licence | ezpz MIT (field only; the crate ships no licence file, the repository has one). `faer`, `gemm`, `pulp`, `qd`, `private-gemm-x86` MIT; the rest MIT / Apache-2.0 / Zlib / BSD-2 / Unlicense choices. `unicode-ident` (Unicode-3.0) is a proc-macro build dependency only, not shipped. All compatible with MPL-2.0 |

The ADR's dependency row lists only direct dependencies; with `faer` the tree is 64
crates, mostly the `gemm` family. That is the compile-time cost the ADR already names.

## 7. Not run, and how to run it

Linux x86-64 and Windows x86-64 were **not run** (macOS arm64 only on this machine).
Copy `spikes/ezpz-eval/` with its `results/` folder and run:

- Linux x86-64: `cd spikes/ezpz-eval && ./run.sh` → `results/x86_64-linux.txt`, then
  the script prints the comparison against `arm64-darwin.txt` and `wasm32.txt`.
- Windows x86-64: in Git Bash, `./run.sh`; without Git Bash use the `cmd /c` lines in
  the spike README (PowerShell `>` writes UTF-16, which `compare` cannot read).
- Best: run Linux on one AVX2 and one AVX-512 CPU, because of `faer`'s run-time dispatch.

Pass condition: every case gives the same outcome as in §3, and `compare` reports a
largest difference ≤ 1e-6 mm (four orders under `VERTEX_TOL`) for every solve.

## 8. Recommendation: accept ADR 0026, with these amendments

1. **Priority levels are dropped without being listed.** ezpz solves priority levels in
   order (0 is the highest) and, when a level fails, returns the last good level's result
   as "satisfied"; the dropped constraints are **not** in `unsatisfied`
   (`over_priority`, `over_priority_reversed`). The adapter must report every constraint
   whose priority is above `priority_solved()` as unsatisfied, so a drop either becomes
   `ferro.solver.conflicting` or an explicit "gave way" list in `SolveResult`.
2. **ids must be dense, unique and ordered.** ezpz indexes values by id
   (`index_of(id) = id`). A duplicate guess returned "satisfied" with a 193 mm error;
   sparse ids allocate O(max id). The adapter assigns ids 0..n itself, one guess per id in
   id order, and never passes caller ids through.
3. **Validate before solving.** On wasm32 a panic aborts. The adapter rejects NaN /
   infinite values and zero-length lines used as directions before calling ezpz
   (`ferro.geom.degenerate`, an existing code), and `ferro-solver` gets its own fuzz test
   (the generator in `src/lib.rs` can be moved over).
4. **Residual tolerance 1e-12, not the default 1e-8.** Line–arc tangency, written as
   point–line distance = radius, is a double root: at 1e-8 the tangency angle is only
   good to 5.3e-6 rad (> `ANGLE_TOL`), at 1e-12 to 8.8e-8 rad, for +6 iterations and
   ~0.05 ms. Decision 4's re-check against `math::tol` stays mandatory; this case shows
   ezpz's "satisfied" alone is not enough.
5. **No DOF count.** ezpz's freedom analysis lists free variables, not the number of
   degrees of freedom (`under_constrained`: 8 free variables for 2 DOF). `SolveResult`
   should carry `free_variables`, mapped back to entity ids for the UI colouring; a DOF
   number needs a rank computation in `ferro-solver` or is dropped from decision 2.
6. **Conflict lists are broad.** `over_conflicting` lists 7 of 13 constraints, not the
   minimal conflicting set. Good enough for `ferro.solver.conflicting` with a list; a
   "which dimension conflicts" UI would need priorities or a minimal-set search.
7. **Gate on the two x86-64 runs (§7)** before the ADR moves to Accepted.

Small notes for the adapter: ezpz's doc comments for `Horizontal` / `Vertical` are swapped
(the code is right: `Vertical` means equal x); `PointLineDistance` and
`HorizontalDistance` are signed; `LinesAtAngle` is satisfied by θ and θ + π. A warm start
did not reduce the 200-constraint solve time (≈ 1.6 ms either way): each solve rebuilds
the sparse structure, so caching it is the first optimisation if budgets tighten.

The alternatives in ADR 0026 were not run in this spike (SolidCraft's `sketch` crate was
not checked; the others are excluded by licence or language). The seam keeps that choice open.

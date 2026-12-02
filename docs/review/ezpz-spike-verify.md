# Verify: ezpz constraint solver spike (TREE M5-31)

- **Status:** Verify report, 2026-11-28, kernel. Author of the spike: core-geometry.
- **Verified:** branch `m7/core-geometry-ezpz-spike`, commit `53dc621`
  ([report](ezpz-spike.md), [`spikes/ezpz-eval/`](../../spikes/ezpz-eval/README.md)).
- **Checked against:** the M5-31 accept line in `docs/tasks/TREE.md` (branch
  `m7/coord-chili3d`) and ADR 0026 decision 6.
- **Verdict: PASS for macOS arm64 and wasm32.** Linux x86-64 and Windows x86-64 were not
  run, and the report says so plainly (§1, §5, §7). ADR 0026 must stay Proposed until those
  two runs exist (amendment 7). The issues below do not block the spike. Issues 1–3 should be
  folded into the amendments before the coordinator edits ADR 0026.

## 1. How it was checked

- Machine: Apple M4, Darwin 25.4, rustc 1.97.0, Node v26.13.1, the same toolchain as the
  author. The machine was **loaded** during the runs (load average about 8, other agents
  running clippy and headless Chromium).
- `spikes/ezpz-eval/` was exported from `53dc621` with `git archive` into a scratch folder,
  so the author's worktree and `results/` stayed untouched. The original result files were
  kept aside for comparison.
- I ran the commands from the report and README, one cargo command at a time:
  `./run.sh` (native), then `./run.sh wasm`.
- I compared the new files with the originals using the spike's own
  `ezpz-eval compare`, and diffed the non-`V` lines with the timings removed.
- I read the checker (`src/lib.rs` `Check::residual`, `solve_once`) and the relevant ezpz
  0.2.29 source (`lib.rs`, `solver.rs`, `constraints.rs`, `solve_outcome.rs`).
- I listed the licences of the dependency tree with `cargo metadata`.
- Extra experiment (scratch copy only): residual tolerance 1e-12 on every case.

## 2. Re-run results against the report

| Check | Report | Re-run | Agrees |
|---|---|---|---|
| Native: outcome, iterations, unsatisfied, free variables, errors, per case | §3, §4 | identical text (timings removed) | yes |
| Native values vs original `results/arm64-darwin.txt` | — | 26 / 26 solves bit-identical | yes |
| wasm32 values vs original `results/wasm32.txt` | — | 26 / 26 solves bit-identical | yes |
| New native vs new wasm32 | 26 / 26 bit-identical, max diff 0 | 26 / 26 bit-identical, 1 151 values, max diff 0 | yes |
| Same input twice, same bits | yes on both | `repeat bit-identical true` on every solve, both targets | yes |
| Fuzz (`run.sh`, 20 000 per pass) | 0 panics / 0 traps | native 4 426 / 15 574 / 0 and 234 / 272 / 19 494, 0 panics; wasm32 0 trapped batches | yes |
| `sketch_200` native | 1.63 ms median, 2.01 ms max | 1.70 ms median, 2.15 ms max (loaded machine) | yes |
| `sketch_200` wasm32 | 3.23 ms median, 3.33 ms max | first run 7.92 / **17.58** ms, `rough` 7.38 / **21.96** ms; three Node reruns 3.6–4.1 ms median, 4.7–13.3 ms max | median yes; max depends on load (issue 5) |
| Clean release build, native | 28.7 s wall | 36.7 s (cargo), loaded machine | yes, within load |
| Stripped native size delta | 1 135 040 − 392 848 | 1 135 080 − 392 856 (path strings) | yes |
| wasm32 module size | 686 729 bytes | 690 398 bytes (longer build path embedded) | yes |
| Licences | all permissive, Unicode-3.0 build only | 76 crates incl. build deps: MIT, MIT/Apache-2.0, Unlicense/MIT, Zlib, BSD-2 choices; one `AND Unicode-3.0` (`unicode-ident`, proc-macro) | yes |

The checker is independent of ezpz. It recomputes every constraint from the solved values in
mm and radians and compares them with `VERTEX_TOL` = 0.01 mm and `ANGLE_TOL` = 1e-6. The
tangency check measures the angle between the radius and the line, not the distance the
solver used. The accept line asks for "the largest difference between platforms per case
against `math::tol`". For the two platforms that were run, that difference is 0.

## 3. Accept line, item by item

| Accept item | State |
|---|---|
| Per-platform results: solved values, iterations, unsatisfied list, freedom analysis | met for macOS arm64 and wasm32 (`results/*.txt`, report §3); Linux and Windows marked **not run** |
| Largest difference between platforms per case against `math::tol` | met for arm64 vs wasm32 (0); x86-64 pairs not run, stated |
| Solve times against D-62 (< 16 ms for 200 constraints) | met by median on both targets; see issues 4 and 5 |
| Build time and binary size added | met |
| Licence check | met |
| Recommendation | met: accept ADR 0026 with amendments, gated on the x86-64 runs |
| One command per platform rebuilds and re-runs every case | met (`./run.sh`, `./run.sh wasm`; Windows note in README); reproduced here |
| Scope: own `[workspace]`, ezpz `=0.2.29`, default features off, no root `Cargo.toml` / `crates/**` / workspace lock change | met (`git show --stat 53dc621`) |
| All cases in the scope (rectangle, tangent arc, dimension profile, over / under, 40 entities, 200 constraints, NaN / zero length / contradiction) | met |

## 4. ADR 0026 amendments (report §8)

The report's summary names four adapter findings (amendments 1, 2, 4, 5). §8 lists seven.
All seven are correct, and the re-run confirms each one. Three need more before they go into
the ADR.

| # | Amendment | Verdict |
|---|---|---|
| 1 | Priority levels dropped without being listed | **Correct**, reproduced (`over_priority_reversed`: "satisfied", `priority_solved` 0, rectangle not in `unsatisfied`, re-check 165 mm). **Incomplete:** see issue 1 |
| 2 | Dense, unique, ordered ids assigned by the adapter | **Correct**, reproduced (duplicate guess: "satisfied" at 193 mm; id 5 000 000: `OutOfBounds` after allocating) |
| 3 | Validate before solving (NaN, infinite, zero-length directions) | **Correct but too weak:** see issue 2 |
| 4 | Residual tolerance 1e-12 instead of 1e-8 | **Correct.** I set 1e-12 on *every* case (scratch copy). All solvable cases still pass the re-check, including `rectangle_5km` (error 0) and `sketch_200` (3.6e-17 mm), for at most one extra iteration, with no time change at 200 constraints. The cause belongs in the ADR note: see issue 3 |
| 5 | No DOF count; carry `free_variables` | **Correct** (`under_constrained`: 8 free variables for 2 DOF). Decision 2 ("degrees of freedom") and decision 5 ("degrees of freedom are reported") must be reworded, or `ferro-solver` must compute a rank |
| 6 | Conflict lists are broad, not minimal | **Correct** (7 of 13). An observation, not an ADR change |
| 7 | Gate acceptance on the Linux and Windows x86-64 runs | **Correct and required.** It matches decision 6 and the accept line's "all four targets" |

## 5. Issues

None of these blocks the spike verdict.

1. **Amendment 1 needs a decision, not an either/or.** It ends with "either becomes
   `ferro.solver.conflicting` or an explicit 'gave way' list". ADR 0026 decision 5 says
   over-constrained input fails. The coordinator must pick one before `ferro-solver` is
   written. Also write "a priority *number* greater than `priority_solved()`" ("above" is
   ambiguous because 0 is the highest priority). Add one more finding: after a dropped level,
   the freedom analysis covers only the solved levels (`over_priority_reversed` reports all
   16 variables free), so `free_variables` must not reach the UI after a drop.
2. **Amendment 3: the degeneracy threshold.** ezpz treats a line as degenerate only below
   its absolute `EPSILON` = 1e-4 mm (`ezpz/src/lib.rs:43`, used in `constraints.rs`). A line
   between 1e-4 and 0.01 mm passes ezpz's check, but it is degenerate in Ferro. The adapter
   must reject lengths below `VERTEX_TOL`, not only zero, and range-check coordinates.
   The report's list of internal panic sites misses `lib.rs:366` (`unreachable!` in
   `is_satisfied`). It is an internal invariant and never fired, but it belongs in the list,
   because on wasm32 a panic is an abort.
3. **Amendment 4: say why.** ezpz marks a constraint "satisfied" when every residual is below
   the same absolute 1e-4 (`lib.rs:358–367`), whatever `convergence_tolerance` is set to.
   For angles that is 100 × `ANGLE_TOL`. So a solver "satisfied" means at most 1e-4 mm or
   1e-4 rad. The decision-4 re-check is the only gate that matches `math::tol`, and the
   ADR should say so. The double root of the tangency written as "distance = radius" is why
   the default 1e-8 is not enough. A simple-root formulation was not tested: radius
   perpendicular to the line (`PointsAtAngle`), or `LineTangentToCircle` on a companion
   circle. 1e-12 is a safe default for now. `ferro-solver` can revisit it.
4. **The 200-constraint case is easy.** `sketch_200` is 17 axis-aligned rectangles: only
   coincident, horizontal / vertical and distance constraints, solved in two iterations. It
   meets the D-62 number as the accept line asks, but it says little about a 200-constraint
   sketch with angles, symmetry and tangency. `ferro-solver` should get a mixed nonlinear
   200-constraint benchmark before the family editor relies on the budget.
5. **wasm32 timing depends on load and on the runtime.** On the loaded machine, the first
   wasm32 run had `sketch_200` at 7.9 ms median and 17.6 ms max, and `sketch_200_rough`
   at 22 ms max. Later reruns were 3.6–4.1 ms median. The medians stay under 16 ms; single
   worst cases can go over it under contention. The report should say its numbers come from
   an idle machine and Node (V8), not a browser.
6. **Fuzz counts in §1 and §4 do not match the one command.** The report states 400 000
   native sketches (200 000 per pass) and 40 000 on wasm32. `run.sh` and both result files
   use 20 000 per pass, and the larger native run is not recorded anywhere. Either record
   that run or quote the 20 000 figures.
7. **Binary size is an upper bound.** The 725 KiB delta compares the spike runner, which
   includes the spike's own cases, checker and fuzzer, with a std-only baseline. That is
   fine for a spike, but the report should call it an upper bound, as it does for wasm32.

## 6. Result

- **M5-31: PASS (macOS arm64 + wasm32)**, with Linux x86-64 and Windows x86-64 recorded as
  not run. The leaf can go to `[x]` with the caveat already written in its progress line.
  `✓ verified` for the full four-target scope waits for the two x86-64 runs, which must be
  compared with `ezpz-eval compare` against `results/arm64-darwin.txt`.
- **ADR 0026:** accept with amendments 1–7 as written in the report, plus issues 1–3 above.
  It moves to Accepted only after amendment 7 (the x86-64 runs).

# ezpz-eval (TREE M5-31, ADR 0026 decision 6)

Standalone spike of the ezpz 2D constraint solver. It has its own `[workspace]` and
`Cargo.lock`; it is not part of the Ferro workspace. ezpz is pinned `=0.2.29`, default
features off. Report: [`docs/review/ezpz-spike.md`](../../docs/review/ezpz-spike.md).

## One command per platform

| Platform | Command | Output |
|---|---|---|
| macOS / Linux | `./run.sh` | `results/<arch>-<os>.txt` |
| wasm32-unknown-unknown (needs Node) | `./run.sh wasm` | `results/wasm32.txt` |
| Windows x86-64 | in Git Bash: `./run.sh` (see the note below) | `results/x86_64-mingw…txt` |

`run.sh` builds, runs every case (50 timed repetitions) and a 20 000-sketch fuzz, then
compares the new file with every other file in `results/` (largest difference per case
and whether the values are bit-identical).

Windows without Git Bash: PowerShell's `>` writes UTF-16, which `compare` cannot read, so use

```
cargo build --release
cmd /c "target\release\ezpz-eval.exe 50 > results\x86_64-windows.txt"
cmd /c "target\release\ezpz-eval.exe fuzz 20000 >> results\x86_64-windows.txt"
target\release\ezpz-eval.exe compare results\x86_64-windows.txt results\arm64-darwin.txt
```

## Commands of the binary

- `ezpz-eval [reps]`: every case, `reps` timed repetitions each.
- `ezpz-eval fuzz [n]`: `n` random sketches with garbage values, then `n` with ids that
  have no guess; counts panics (`catch_unwind`).
- `ezpz-eval compare a.txt b.txt`: largest difference per case between two reports.
- `baseline`: the same std surface without ezpz, for the binary-size delta.

## Report format

`CASE` line: entities, variables, constraints. Per solve: outcome, highest priority level
solved, iterations, unsatisfied constraint indices, warnings, free variables (freedom
analysis), largest re-checked error in mm and rad, whether it is within `math::tol`
(`VERTEX_TOL` 0.01 mm, `ANGLE_TOL` 1e-6 rad), whether a second solve gave the same bits,
and solve time. `V` lines hold every solved value as raw `f64` bits for `compare`.

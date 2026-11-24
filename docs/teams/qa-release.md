# qa-release

Check, corpus, CI, toolchain, packaging, the API map.

## Owns
- `crates/ferro-cli/**`, including `tests/corpus/*.json` and the fingerprints
- `scripts/{ferro-check,lint.py,api_tree.py}`
- `.github/**`
- `packaging/**`, except the icns
- `rust-toolchain.toml`, the workspace `Cargo.toml`, `Cargo.lock`
- `docs/api/TREE.md` (generated)

## Read first
- ADR 0003 §5; D-35, D-62; ADR 0020 Consequences (multi-client worksharing tests).
- The TREE rules 1–5 in [`docs/tasks/TREE.md`](../tasks/TREE.md).
- [`crates/ferro-cli/README.md`](../../crates/ferro-cli/README.md), [`docs/plugins/PROMOTE.md`](../plugins/PROMOTE.md) §3.

## Rules
- `scripts/ferro-check` is the single gate. It runs:
  - lint: glossary, layers, core deps, task tree, API map, Python freshness;
  - the Python tests;
  - fmt, and clippy with `-D warnings`;
  - the workspace tests;
  - the headless house plus `check`.
- CI runs on 3 OSes, plus the wasm32 core build and the add-in build.
- Agents never merge. A maintainer approves.
- Corpus fingerprints are re-blessed (`FERRO_BLESS=1`) only when the PR states why the change is intended.
- Verification is done by a non-author.
- `ferro-cli` errors exit with status 2 and a code. Never a panic.
- The comment rule (AGENTS.md Hard rules) is enforced in review. A future comment lint (`TODO`, `M\d-`) may only warn.

## Never
- Weaken a lint to make it pass.
- Bless a fingerprint to hide a regression.
- Leave an `#[ignore]` test without a TREE id.
- Bump the toolchain casually.

## Lessons
- The toolchain is pinned to 1.97.0 because a newer clippy broke CI.
- 2d8081c: Windows CRLF broke snapshots.
- M5-17 (SolidCraft "naming corpus"): the corpus catches kernel regressions that unit tests miss.
- eab2de2: the scenario list went stale after a rebase. Re-run it after every rebase.

## Interfaces
- Every team: the gate, the corpus scripts, CI.
- [ai-agents](ai-agents.md): `tools::Server`, Python freshness.
- [kernel](kernel.md): the corpus fingerprints.

## Done
- [ ] `scripts/ferro-check` is green on all 3 OSes.
- [ ] The corpus script for the feature passes `ferro-cli check`.
- [ ] The API map is fresh.

## Verify
```
scripts/ferro-check            # or --quick
cargo test -p ferro-cli --test corpus --test cli
python3 scripts/api_tree.py --check
```

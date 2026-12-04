# Ferro: coordinator doc for agents

Ferro is an open-source, BIM-grade 3D design tool in Rust: Revit's elements,
drawn as freely as in SketchUp (everything snaps in 3D), with Rhino-grade curves.
This file only points to things. Rules live in the team docs; concepts live in the spec.

## Reading order

1. This file: the hard rules and the team map.
2. Your team doc in [`docs/teams/`](docs/teams/README.md), plus the cross-team protocol in its README.
3. The tool briefs in [`docs/tools/`](docs/tools/) for the tools you touch.
4. The spec sections and ADRs that your team doc and your task name ([`docs/foundation/`](docs/foundation/README.md)).
5. Your leaf in [`docs/tasks/TREE.md`](docs/tasks/TREE.md) and the code map [`docs/api/TREE.md`](docs/api/TREE.md).

## Team map

| Team | Doc | Owns (summary) |
|---|---|---|
| coordinator | this file | `AGENTS.md`, `CLAUDE.md`, `docs/foundation/README.md` (D-register), `05-naming-conventions.md`, `docs/decisions/**`, `docs/tasks/TREE.md`, `docs/ROADMAP.md`, `docs/decision-book/**` |
| core-geometry | [core-geometry](docs/teams/core-geometry.md) | `ferro-core` `math`, `geom`, `topo`, planar `algo`, Form commands |
| kernel | [kernel](docs/teams/kernel.md) | `ferro-kernel`, `algo/{kernel,kernel_result,snap_body}.rs`, `spikes/kernel-eval` |
| bim-model | [bim-model](docs/teams/bim-model.md) | `ferro-core` `model/**`, `ops/**` (except the files of core-geometry and kernel) |
| families | [families](docs/teams/families.md) | loadable families, Form Types (D-71), packaged library (ADR 0013) |
| drawing-tools | [drawing-tools](docs/teams/drawing-tools.md) | `ferro-snap`, `ferro-interaction` (ADR 0038; until the move, `ferro-app` `tools/**`), `ui/handles.rs`, tool strip behaviour |
| viewport-render | [viewport-render](docs/teams/viewport-render.md) | `ferro-scene`, `ferro-app` render, shader, scene, camera, viewport, view cube |
| app-ui | [app-ui](docs/teams/app-ui.md) | `ferro-app` shell, `ui/**`, theme, settings; `brand/**` |
| interop | [interop](docs/teams/interop.md) | `ferro-io`, `ferro-revit`, `ferro-ffi`, `revit-addin/` |
| ai-agents | [ai-agents](docs/teams/ai-agents.md) | `ferro-mcp`, `ferro-tools`, `python/`, plugins, AI Console, Ferro Link |
| qa-release | [qa-release](docs/teams/qa-release.md) | `ferro-cli`, corpus, `scripts/`, `.github/`, `packaging/`, toolchain, `docs/api/TREE.md` |

The exact globs are in each team doc. The hot shared files and their owners are in the
[teams README](docs/teams/README.md#shared-files).

## Coordinator: splitting a request

1. Find the TREE leaf, or add one. Anything new to the spec needs an ADR first (below).
2. Split the work into one leaf per team, in the order and with the hand-off template in
   the [teams README](docs/teams/README.md#splitting). One concept per PR.
3. Spawn one agent per leaf. Its context is: this file's **Before you write code** and
   **Hard rules**, its team doc, the tool briefs it touches and the hand-off block.
4. The verifier is never the author (TREE rule 4). Agents never merge.

## Before you write code

- Pick a leaf and follow the TREE rules: claim it (`[~]` plus `@owner`), mark it done
  (`[x]` plus the commit), and have someone else mark it verified (`✓ verified @who`).
- Use the glossary terms in `docs/foundation/05-naming-conventions.md` exactly.
  **Never invent a synonym** (no `Entity`, `Object`, `Model`, `Manager`, `Utils`).
- If the change needs a concept, term, unit, category, verb, dependency or format bump
  the spec does not have, **stop and propose an ADR** in `docs/decisions/`; never
  improvise (07-architecture §7.3).

## Hard rules

- Internal units: **mm** and **radians**. Convert only at edges (UI, MCP, files, FFI).
- `Point3` ≠ `Vec3`. Don't add points.
- Never compare `f64` with `==`; use `math::tol`.
- Nothing mutates a `Document` except a `Command` inside a `Transaction`.
  Each command has an MCP tool with the same `verb_noun` name.
- `ferro-core` stays pure: no IO, no UI, no global state, deterministic output.
- No `unwrap()` / `expect()` / `panic!` on paths that handle user or agent input.
- Layers depend downward only: `math → geom → topo → algo → model → ops`.
- All geometry belongs to an element; free modelling happens inside `Form`.
- Stable strings (parameter keys, failure codes, command names, file keys) are
  never renamed once released.
- A user function ships with its registry entry; the registry test enforces it
  (ADR 0022, `ferro-app/src/ui/registry.rs`).
- **Comments:**
  - Every public item gets a one-line `///` doc comment saying what it is, with
    units if any. `scripts/api_tree.py` reads the first line.
  - Use `//` only for a short, non-obvious *why*. That should be rare.
  - Keep tasks, requirements, history, TODO narratives, ADR discussion and long
    explanations out of code. They belong in the team or tool doc.
  - Reviewers enforce this rule; it is not a hard ban.

## Every PR

- Run `scripts/ferro-check` (or `--quick` while iterating) and paste its result in the
  PR; fill in `.github/pull_request_template.md`. That covers `cargo fmt --all`,
  `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
- One full workspace test at a time across all teams. To see whether one is running, use
  `pgrep -x cargo`: `pgrep -f 'cargo test'` also matches its own shell (core-geometry lesson).
- Verify your work with `ferro-cli check`: `ferro-cli run <script.json> --out m.fro`,
  then `ferro-cli check m.fro` (see `crates/ferro-cli/README.md`).
- If you added or changed public items, regenerate the API map: `python3 scripts/api_tree.py`.
- New algorithms have basic, degenerate and tolerance-edge tests.
- UI changes: prove them with a qa/ui script run and its screenshots (`scripts/ui-run`, ADR 0023).
- If you changed a concept, change the spec in the same PR.
- When you fix a bug, add its lesson to the owning team doc in the same PR (see the [teams README](docs/teams/README.md#lessons)).
- Keep PRs small and focused on one concept.

## Where things live

| Path | What |
|---|---|
| `docs/foundation/` | The spec: units, coordinates, model, naming, architecture; D-xx register |
| `docs/decisions/` | ADRs (accepted decisions and their notes) |
| `docs/teams/` | Team docs: owned paths, rules, never-do, lessons, verify commands |
| `docs/tools/` | One brief per tool: what it does, what to avoid |
| `docs/catalog/` | Element catalog: Revit parity and the free drawing methods per element |
| `docs/families/` | Loadable family library: format and packaged content |
| `docs/tasks/TREE.md` | The task tree, the single list of work |
| `docs/api/TREE.md` | Generated code map |
| `docs/review/`, `docs/milestones/` | Reviews and milestone records (history, read on demand) |
| `docs/decision-book/` | Owner's decision book (Vietnamese) |

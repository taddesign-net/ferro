# Teams

One doc per team. An agent reads `AGENTS.md` (Hard rules), then its team doc, then the
[tool briefs](../tools/) it touches. Team docs link to the spec; they never repeat it.

| Team | Doc |
|---|---|
| core-geometry | [core-geometry.md](core-geometry.md) |
| kernel | [kernel.md](kernel.md) |
| bim-model | [bim-model.md](bim-model.md) |
| families | [families.md](families.md) |
| drawing-tools | [drawing-tools.md](drawing-tools.md) |
| viewport-render | [viewport-render.md](viewport-render.md) |
| app-ui | [app-ui.md](app-ui.md) |
| interop | [interop.md](interop.md) |
| ai-agents | [ai-agents.md](ai-agents.md) |
| qa-release | [qa-release.md](qa-release.md) |

Each doc has the same sections: Owns, Read first, Rules, Never, Lessons, Interfaces,
Done, Verify.

## Shared files

Before you edit one of these files, consult its owner: name the owner as PR reviewer, or
split the change out as the owner's leaf.

| File | Owner | Why |
|---|---|---|
| `ferro-core/src/ops/{commands,transaction,session,failure}.rs` | bim-model | Every command, central invariants, kernel injection |
| `ferro-tools/src/lib.rs` (`list`, `normalize`, `with_default_design_option`, `with_default_workset`) | ai-agents | Every tool schema; the one target rules (ADR 0006, ADR 0020 §2.5) |
| `ferro-core/src/model/change.rs` | bim-model, interop reviews | The change format is the worksharing wire format (ADR 0020 §5): paths never renamed |
| `docs/foundation/05-naming-conventions.md`, `docs/decisions/*` | coordinator | Glossary and ADR gate |
| `ferro-io/src/migrate.rs` (`FORMAT_VERSION`) | interop | Format bumps |
| `ferro-app/src/app.rs`, `ui/ribbon.rs`, `ui/dock.rs` | app-ui | Integration point |
| `ferro-app/src/tools/**`, `crates/ferro-snap/**` | drawing-tools | Tool contract |
| `ferro-app/src/ui/viewport.rs` | viewport-render | Snap, locks and tool dispatch run here: drawing-tools reviews those parts |
| `brand/tokens.json` | app-ui | Theme test |
| `crates/ferro-cli/tests/corpus/*`, `scripts/*`, `.github/*`, `Cargo.lock`, `rust-toolchain.toml` | qa-release | Gate |

## Consult rules

- Ask the coordinator for an ADR before writing code for a new term, category, verb,
  failure-code area, dependency or format change.
- Ask bim-model before adding a new command shape. Ask ai-agents to add its tool in the same milestone.
- Ask interop for any new saved field, because it may need a format bump.
- Ask app-ui before adding a colour, label or glyph. Glossary wording only.
- Escalate a disagreement between teams to the coordinator. Do not work around it in code.

## Splitting

Coordinator recipe for a cross-team feature, such as a new element (Roof, Column, Stair):

0. **coordinator:** write the ADR (category with its Revit and IFC mapping, body, type,
   verbs, codes, drawing methods, format impact) and add one TREE leaf per team.
1. **bim-model** (blocks the rest): body, type, regeneration, commands, codes, tests, spec 03 and 04.
2. **In parallel once step 1 is merged:**
   - **ai-agents:** schemas and `gen_python`.
   - **interop:** format bump, IFC, Revit.
   - **drawing-tools:** at least 3 free 3D methods plus the Revit way, Tab cycling, VCB.
   - **viewport-render:** graphics.
3. **app-ui:** ribbon, Properties and Type panel, keymap, on-screen acceptance.
4. **families:** library content and placement, if the element is loadable.
5. **qa-release:** corpus script and fingerprint, `ferro-cli check`, verification by a non-author.

Rhino-style curves follow the same order:
1. core-geometry: `Curve` types (M5-9.1).
2. kernel: offset, fillet and blend.
3. bim-model: Form commands.
4. drawing-tools: the tools.
5. ai-agents, interop and qa-release follow.

Rules for leaves:
- Each leaf names its team, the files it may touch, its ADR or spec section, and its acceptance commands.
- If a leaf needs another team's file, split it, or name that team as reviewer.
- A parent is done only when all its children are verified.

## Hand-off template

Put this block in the TREE leaf or the PR.

```
Task: M?-?.? <title>            Team: <team>   Owner: @agent
ADR / spec: <ADR §, foundation §>   New term/code/verb/format? no | ADR link
Scope (may touch): <globs>          Must not touch: <globs / owner to ask>
Inputs from: <task id + what it provides (command name, schema, field)>
Outputs to: <team: what they get next>
Acceptance: <exact cargo/python/ferro-cli commands> ; on screen: <clicks → result>
Tests: basic / degenerate / tolerance edge (0°/30°/45°, 5 km) / rollback code
Stable strings added: <command, keys, codes, serde tags>
Lessons hit / new lesson for team doc: <one line, with commit hash>
ferro-check: <last lines>
```

## Lessons

- When you fix a bug, add its lesson to the owning team's **Lessons** in the same PR.
  Write 1 to 3 lines that cite the task id or commit hash.
- A lesson says what broke, why, and the rule that prevents it now. Leave out the story.
- When a known gap is fixed, rewrite its lesson as the rule, or delete it.
- If a lesson applies to every team, propose it for `AGENTS.md` Hard rules (coordinator).

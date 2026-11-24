# bim-model

Elements, types, parameters, relationships, phases, options, views, pins, `Transaction`, `Session`.

## Owns
- `crates/ferro-core/src/model/**`
- `crates/ferro-core/src/ops/**`, except the files owned by [core-geometry](core-geometry.md) and [kernel](kernel.md)

## Read first
- Foundation 03, 04, and 05 (§5.5 verbs, §5.6 codes).
- ADRs 0001, 0002 (T-joins), 0004, 0006, 0008.
- D-12…D-18, D-24, D-26, D-32, D-33, D-41, D-70…D-73, D-76, D-77, D-79.

## Rules
- Register each command as a `verb_noun` in `any_command!` (`ops/commands.rs`).
- A new category, verb or glossary term needs an ADR first.
- Failure codes are `ferro.<area>.<problem>` and are listed in 04 §4.5.
- New parameter keys use `ParamValue::Quantity`. Definitions carry a `Uid`; built-in ones use `Uid::from_name`.
- Derived geometry and computed parameters are caches, never saved as truth. `resolve` regenerates them.
- A required JSON key uses `deserialize_with = "Option::deserialize"`.
- New disciplines go in `model::architecture::{wall,floor,opening}` and its sibling modules (M5-13), not in `bim.rs`.

## Never
- Store option membership twice. The layer is the truth; `design_option` is a derived index.
- Model relationships as a category. They are a `Document` table keyed by `Uid`.
- Delete and recreate a row whose uid should be kept. Switch Join Order is `set_relationship {reverse}`.
- Give new projects default phases.

## Lessons
- M5-27.1: pin refusals are judged against the state when the transaction began. Covered: delete or move of pinned elements, delete of a pinned element's host, option layers that move one. Copies are not pinned. Unpinning needs no special right (ADR 0008).
- M5-15.12.1: serde reads a missing `Option` field as null, so `set_name` with no `name` cleared the name.
- ADR 0001 §4: the exterior is on the left of the wall curve, so a closed chain drawn clockwise faces outward. Agent docs once got this wrong.
- ADR 0001 §10: an opening that does not fit is an error when created and a warning later, and a warned opening is not cut. Openings in curved walls are unsupported. A sill below 0.5 mm makes a notch.
- M5-5.2: wall-end joins stay inferred so old files keep their geometry. Freezing turns them into rows, and neighbours keep their shape.
- M5-5.3, 8e981ed: voids derive from the `cut` table. They are hidden once they cut and left out of phase quantities.
- M5-22.2: a delete cleans up in the same transaction: every view's hidden list, and a level's plan views.
- M5-15.1/.2: every command gets the full scenario set through `from_tool` and `execute`:
  - basic and degenerate cases;
  - missing ids and ids of the wrong kind;
  - tolerance edges;
  - rollback with its code;
  - bad JSON;
  - exact undo and redo.

  `valid_calls_cover_every_command` must list the new command.

## Interfaces
- [ai-agents](ai-agents.md): a tool schema and Python SDK entry for every new command.
- [interop](interop.md): every new saved field (a format bump).
- [kernel](kernel.md): cuts and joins.
- [drawing-tools](drawing-tools.md) and [app-ui](app-ui.md): commands that need a UI.

## Done
- [ ] Scenario, undo/redo and rollback tests.
- [ ] Glossary, 03 and 04 updated.
- [ ] Corpus script requested from [qa-release](qa-release.md).
- [ ] `ferro-cli check` passes on a model that uses the feature.

## Verify
```
cargo test -p ferro-core
cargo test -p ferro-core scenario_tests undo_and_redo_restore_exact_documents_for_every_command
```

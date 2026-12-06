# bim-model

Elements, types, parameters, relationships, phases, options, views, pins, worksets, `Transaction`, `Session`.

## Owns
- `crates/ferro-core/src/model/**`
- `crates/ferro-core/src/ops/**`, except the files owned by [core-geometry](core-geometry.md) and [kernel](kernel.md)
- Since ADR 0019: `crates/ferro-core/src/model/mep/**` (connectors, `MepCurve`, routing, automatic fittings, follow, systems) and the `connectors` field of `Relationship`

## Read first
- Foundation 03, 04, and 05 (§5.5 verbs, §5.6 codes).
- ADRs 0001, 0002 (T-joins), 0004, 0006, 0008, 0020 (worksets §2, `OwnershipCheck` §3.4), 0021 §3 (new `View` fields).
- D-12…D-18, D-24, D-26, D-32, D-33, D-41, D-70…D-73, D-76, D-77, D-79.

## Rules
- Register each command as a `verb_noun` in `any_command!` (`ops/commands.rs`).
- A new category, verb or glossary term needs an ADR first.
- Failure codes are `ferro.<area>.<problem>` and are listed in 04 §4.5.
- New parameter keys use `ParamValue::Quantity`. Definitions carry a `Uid`; built-in ones use `Uid::from_name`.
- Derived geometry and computed parameters are caches, never saved as truth. `resolve` regenerates them.
- A required JSON key uses `deserialize_with = "Option::deserialize"`.
- New disciplines go in `model::architecture::{wall,floor,opening}` and its sibling modules (M5-13), not in `bim.rs`.
- MEP (ADR 0019): connections are `connect` rows with connector indices, never inferred from coincidence. Automatic fittings and follow run inside the command that changed the curves, never in regeneration; curves never move fittings when regenerating.

## Never
- Store option membership twice. The layer is the truth; `design_option` is a derived index.
- Model relationships as a category. They are a `Document` table keyed by `Uid`.
- Delete and recreate a row whose uid should be kept. Switch Join Order is `set_relationship {reverse}`.
- Give new projects default phases.
- Store ownership in elements or seed workset names in core (ADR 0020 §2.4, §3.3).

## Lessons
- M5-27.1: pin refusals are judged against the state when the transaction began. Covered: delete or move of pinned elements, delete of a pinned element's host, option layers that move one. Copies are not pinned. Unpinning needs no special right (ADR 0008).
- M5-15.12.1: serde reads a missing `Option` field as null, so `set_name` with no `name` cleared the name.
- ADR 0001 §4: the exterior is on the left of the wall curve, so a closed chain drawn clockwise faces outward. Agent docs once got this wrong.
- ADR 0001 §10: an opening that does not fit is an error when created and a warning later, and a warned opening is not cut. Openings in curved walls are unsupported. A sill below 0.5 mm makes a notch.
- M5-5.2: wall-end joins stay inferred so old files keep their geometry. Freezing turns them into rows, and neighbours keep their shape.
- M5-5.3, 8e981ed: voids derive from the `cut` table. They are hidden once they cut and left out of phase quantities.
- M5-22.2: a delete cleans up in the same transaction: every view's hidden list, and a level's plan views.
- M7-20.3: doors and windows are two bodies until every file is migrated (legacy `Opening`, door / window `FamilyInstance`). Read them through `model::opening::opening_size`, never by matching `ElementBody::Opening`, or push / pull, dimensions and freeze silently skip family doors. A wrapper writes exactly what `place_family_instance` writes (the file migration compares the two).
- M7-24.11.1.1: `outer_shell` takes a hollowed Form, with or without `other` (kernel drops the operands' voids first, 5b999bb). `unite_forms` still refuses an operand with an inner void (`ferro.kernel.unsupported`) until M7-24.11.8. Corpus `outer-shell.json` covers `outer_shell` alone and with `other`.
- M7-23.7: a new field on a command struct (`level` on ten `set_*`) broke struct literals in `ferro-app` (`app/joins.rs`, `ui/handles.rs`; E0063) while `cargo test -p ferro-core` stayed green. After adding a field to a command struct, run `cargo clippy --workspace --all-targets` (or `scripts/ferro-check`) before reporting, and grep the workspace for `<Struct> {` literals.
- M7-24.3: a hosted element whose generator reads the host's parametric body (opening, wall foundation, railing) must be frozen with its host. Before this, freezing a wall left its wall foundation with `ferro.foundation.no_host` and freezing a floor left its railing with `ferro.railing.no_host`. Add any new host-driven body to `shaped_by_host` in `ops/geometry_source.rs`.
- M7-7.4.3.2: a new `ElementBody` variant breaks exhaustive matches outside ferro-core: `ferro-revit/src/plan.rs` (Revit sync) and `ferro-tools/src/lib.rs` (element summary). Add a minimal arm there (interop / ai-agents review) in the same PR and run workspace clippy. Grep cargo output only with `CARGO_TERM_COLOR=never`: coloured output hid an E0063 / E0004 from `grep "^error"` and the build looked clean.
- M7-14.19 / M7-14.19.3: an upgraded tee (open `c2`) cannot be derived from its curves, so `reresolve` (follow, `set_<curve>`, `regenerate_mep_fittings`) first asks `resolve::open_tee_plan` and keeps the tee and its id; before M7-14.19.3 any such edit turned it back into an elbow with a new id. A fitting re-planned in place must also drop its flips (`place()` plans unflipped; families' review). The built-in tee takes a branch only at 90° within `ANGLE_TOL` (1e-6 rad): a branch end offset by `VERTEX_TOL` across a 2 m pipe already tilts it past that, so build tolerance tests by offsetting along the run, not across it.
- M7-7.12.62: a face-hosted family instance on another family instance lagged one regeneration, for two reasons in `generate_full`: instances regenerated in document order, and a host instance's fresh body sat in the local `instances` map, not in `out.bodies`, so even a host earlier in the order was read from its stored body. A host lookup in regeneration reads the bodies made in this pass (every map that holds them) before stored geometry, and hosted things regenerate after their hosts (`family_instance::host_order`, O(n), cycles flagged). A hosting cycle is refused by `set_family_instance` (`ferro.family.wrong_host`) and only warned in regeneration (a file), so a bad file never hangs or blocks edits.
- M7-7.12.63: `set_element_type` matched (element body, type body) pairs and had none for `FamilyInstance` / `FamilyType`, so the Properties type selector listed a family's types and every pick failed with `ferro.model.wrong_type`. When a command's doc says another command does a job ("the type stays `set_element_type`"), test that the other command does it. A family swap goes through `family_commands::set_instance_type`: category first (`wrong_type`), then the host as `resolve_host` would take it (`wrong_host`), then instance values by uid, then key, the rest dropped with a warning. Openings and hosted children need no extra code: the wall cut and the face host are derived from the current type at regeneration, and the `FamilyCache` key is the definition and values, not the type id.
- M5-15.1/.2: every command gets the full scenario set through `from_tool` and `execute`:
- M7-7.12.28: `load_family` only checked the definition's shape, so a form or symbolic line naming a plane the family lacks loaded and failed later at `place_family_instance`. A load checks every reference its regeneration resolves (plane names, plane normals, parameter names), so the refusal comes where the bad input enters.
  - basic and degenerate cases;
  - missing ids and ids of the wrong kind;
  - tolerance edges;
  - rollback with its code;
  - bad JSON;
  - exact undo and redo.

  `valid_calls_cover_every_command` must list the new command.
- M7-24.12.1: an empty `DocumentChanged` doesn't mean the document is unchanged; project-level edits such as `set_project_name` report no element. The no-undo-step rule (04 §4.3 rule 4) also compares the documents.
- M7-24.12.1: a hunk another team stacks on your branch (kernel's `blend.rs`) can change corpus fingerprints: the fillet bodies gained `soft_edges` and `scripts/ferro-check` failed after `cargo test -p ferro-kernel` passed. After every stacked commit, re-run `cargo test -p ferro-cli --test corpus` before ferro-check; bless only after reading the diff.
- M7-7.11.13: a `drive` checked only the curve's shape (`wall_curve`), so a closed or too-tight NURBS driving curve reached generation and its error (`ferro.algo.unsupported`, `ferro.geom.offset_too_large`) refused the whole `set_model_curve`: the user could not edit their own curve because a wall depended on it. A derived element must never block an edit of its driver: test whether the new curve builds a body (`generate::wall_curve_issue`) and warn instead. Test the driver edit, not only drawing the row.
- M7-14.30: `connect_end` (the `start` / `end` of a create command and `connect_mep`) compared domains only on the family-connector path (`sizes_match`); a pipe onto a duct's end or body went to the node resolver, which makes nothing across domains, and the call returned `ok` with no row, fitting or warning. Check every precondition before the resolver: a resolver that finds no rule must never be the only refusal. Test a connection by its rows (`connections`) and the document snapshot, not by `ok`.
- M7-14.22.1: a rule that fittings take from their curves goes in `apply_plan`, where every node resolve passes, not in one command. M7-14.22 put the covering only in `set_<noun>`, so fittings from create, connect and regenerate came out bare (found in kernel's verify).
- M7-14.22.1 fix: a rule applied on every resolve must skip fittings the resolve keeps (`PlannedFitting::reuse`) when they already carry the value, or it overwrites `set_parameter` overrides on the next move (kernel's probe).
- M7-7.11.17: the leaf said "openings in NURBS walls as in arc walls", but arc walls never cut openings; `resolve_cuts` warned `ferro.opening.curved_host` for every non-straight host. Read the code a leaf cites as precedent before designing from it, and send a wrong premise to Brain before coding.
- M7-7.11.17: a curved wall cut with openings (`model::curved_wall`) must facet at the uncut wall's own stations (the arc's angle rule of `Curve::tessellate`, the facet preset for NURBS). With different stations, adding a window changed the facets of the whole wall, and the cut volume came out 8 % off on a 5 m arc. Measure a cut as the volume difference, and give its jamb corners exact stations (`algo::param_at_length`), not facet points.
- M7-7.11.18: when a rule widens to new inputs (joins for arc and NURBS walls), keep the old code path for the old inputs: straight–straight pairs still run the original `miter` / `butt` / `tee`, and only pairs with a curved wall go through `*_curved` + `refine`. Even the same lines written another way change the last bits of a corner, which changes every corpus fingerprint with a straight join.
- M7-7.11.22: skipping a builder skips its refusals. Building a curved wall with openings straight from exact offsets lost the uncut path's `ferro.geom.self_intersecting_profile` for a self-crossing curve (core-geometry's review). The cut path now checks its own plan outline (`polygon_is_simple`) and refuses with the same code. One asymmetry is accepted: the offset-curve fit failure of the uncut path is not reported for a wall with openings or joined ends, because the cut path uses exact offsets and needs no fit. Before skipping work, list every error the skipped code can return and re-check each one.
- M7-7.11.21: a closed wall's body may start anywhere, but put the start on a facet point. Starting it in the middle of a gap between openings added a vertex the uncut ring lacks, and the cut volume then depended on where the seam fell (0.2 %). The test that caught it compares a door across the seam with the same door half a turn away (same facet alignment); that check is stronger than a volume tolerance.

## Element recipe

Every new element (ADR 0015) follows this recipe. Team order and hand-off are
in the [teams README](README.md#splitting). The element's row in
[ADR 0015 §5](../decisions/0015-revit-element-set.md#5-per-element-decisions)
fixes its category, inputs, commands, relationships, IFC and Revit mapping.
Each step names its owner team; each step is a leaf or a checklist line in
the element's TREE leaf.

1. **Spec** (coordinator): ADR 0015 row is complete (wave C: amend it first),
   glossary row, 03 body, 04 commands and failure codes.
2. **Core command** (bim-model): body and type in `model::<discipline>::<noun>`.
   Add `create_<noun>` / `set_<noun>` / `create_<noun>_type` to `any_command!`.
   Inputs are explicit level, offsets and host ids. No inference in core.
3. **Generator** (bim-model): regeneration is deterministic and its geometry
   is a cache. It reports failures with the ADR codes. If the element needs a
   cut or a join, it goes through the kernel ([kernel](kernel.md)).
4. **Tests** (bim-model): the generator gets basic, degenerate and
   tolerance-edge tests. Each command gets the full scenario set (lesson
   M5-15.1/.2) and the pinned fixture (ADR 0008). The command is added to
   `valid_calls_cover_every_command`.
5. **MCP tool** ([ai-agents](ai-agents.md)): a schema in `ferro-tools`, with
   units converted only at that edge.
6. **Python SDK** ([ai-agents](ai-agents.md)): `tools.json`, then
   `python3 scripts/gen_python.py`.
7. **File format** ([interop](interop.md)): a format bump, a migration test
   and the body kind tag (ADR 0015 §4).
8. **IFC** ([interop](interop.md)): the class and PredefinedType (ADR 0015
   §2 / §3), `Qto_*` quantities, and an export test.
9. **Revit** ([interop](interop.md)): a `RevitOp` in `ferro-revit/src/plan.rs`
   and the add-in handler, or a DirectShape / family fallback where Revit
   has no API.
10. **Drawing methods** ([drawing-tools](drawing-tools.md)): the Revit-classic
    method plus at least three free 3D methods from the catalog row, in Tab
    order, on the ADR 0012 grammar. Each method ends in one command.
11. **UI** ([app-ui](app-ui.md)): a ribbon button, Properties and the Type
    panel, a keymap code.
12. **Tool brief** (drawing-tools): `docs/tools/<noun>.md` and its row in the
    tools index.
13. **Catalog status**: set the Core column to **Y** and fill in the Cmd
    column in [revit-elements.md](../catalog/revit-elements.md).
14. **Corpus and check** ([qa-release](qa-release.md)): a corpus script, then
    `ferro-cli check`, then `python3 scripts/api_tree.py`.
15. **Families** ([families](families.md)): library content, if the element
    is loadable or uses profile families.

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
cargo test -p ferro-core scenario_tests::undo_and_redo_restore_exact_documents_for_every_command
```

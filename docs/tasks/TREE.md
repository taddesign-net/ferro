# Ferro task tree

The single list of work, as a tree: milestones → steps → tasks. Humans and
agents pick a **leaf**, work on it, and tick it here in the same PR.

## Rules for whoever picks a task (humans and agents)

1. Read `AGENTS.md`, `docs/foundation/README.md`, the ADR named on the parent
   step, and the API map (`docs/api/TREE.md`) before writing code.
2. Claim a leaf: change `[ ]` to `[~]` and add `@owner` (agent or person) in
   the PR that starts it. One owner per leaf.
3. Done means: code + tests (basic, degenerate, tolerance edge) + doc
   comments + spec / glossary updated if a concept changed, and
   `scripts/ferro-check` passes. Then tick `[x]` and add the commit or PR.
4. **Verified** means someone other than the author re-ran the checks and
   the acceptance line written under the task: `✓ verified @who`.
   A parent is done only when all its children are verified.
5. Never rename a task id. New work is added as a new child with the next id.

Legend: `[ ]` open · `[~]` in progress · `[x]` done · `✓` verified ·
`(blocked: …)` waiting on another task.

---

## M5 Foundation 2 (ADR 0004)

- [x] **M5-1 Geometry source** @lead
  - [x] M5-1.1 `GeometrySource` (Parametric / Direct) on `Element` · PR #11 @lead
    - accept: `cargo test -p ferro-core geometry_source` (7 tests) passes
  - [x] M5-1.2 `set_geometry_source`: freeze walls (with openings) and floors; recognise plain walls / slabs · PR #11 @lead
  - [x] M5-1.3 `set_category` keeps fitting types; `set_element_type` on direct walls / floors · PR #11 @lead
  - [x] M5-1.4 Properties panel switch (Edit freely / Make parametric) · PR #11 @lead
    - accept: select a wall, "Edit freely" → Geometry shows Direct, Push/Pull on its faces edits the solid; "Make parametric" on a plain box wall returns it
  - [x] M5-1.5 Type selector and type data shown for direct walls / floors in the properties panel @lead
    - accept: select a frozen wall: the Properties panel shows a Type combo listing wall types; picking one runs `set_element_type`
- [~] **M5-2 Representations and quantities** @lead
  - [x] M5-2.1 Quantities from the body for every category: volume, surface area, footprint area, height (read-only computed parameters) @lead
    - accept: test `direct_walls_and_floors_report_quantities_from_their_solid`; a frozen wall shows Volume / Height / Thickness and no Length
  - [ ] M5-2.2 Wall faces by side (exterior / interior / top / ends) for direct walls, by comparing with the type's layers when possible
  - [ ] M5-2.3 Derived representations: Axis (walls), Footprint (all), Box; cached, not saved
- [ ] **M5-3 Quantity-typed parameters** (ADR 0004 §2)
  - [x] M5-3.1 Spec table: id, SI unit, Revit `SpecTypeId`, IFC measure, display units @agent-quantities · branch `m5/quantities`
    - Acceptance: `cargo test -p ferro-core math::quantity_spec` passes; `QuantitySpec::ALL` has 23 specs with unique ids, and `QuantitySpec::parse("35 MPa", None)` gives `(Stress, 35e6)`. — ✓ tests re-run @lead after merge
  - [x] M5-3.2 `ParamValue::Quantity { spec, value }`; old files still load @agent-quantities · branch `m5/quantities`
    - Acceptance: `cargo test -p ferro-core model::parameter` passes, including `old_variants_still_load_and_report_their_spec` (M1–M4 JSON shapes load). — ✓ tests re-run @lead after merge
  - [x] M5-3.3 Parameter definitions with `Uid` (key, spec, group, instance / type, Revit / IFC Pset mapping); built-in keys registered @agent-quantities · branch `m5/quantities`
    - Acceptance: `cargo test -p ferro-core parameter` passes (covers `parameter_definition` and `parameter_commands`); all 12 `keys::*` have a definition with `Uid = ParameterDefinition::uid_for_key(key)`; `set_parameter_definition` persists in `ProjectInfo` and undoes. — ✓ tests re-run @lead after merge
  - [x] M5-3.4 `set_parameter` takes quantities with units (`"0.8 W/mK"`), UI shows them in display units @agent-quantities · branch `m5/quantities`
    - Acceptance: `cargo test -p ferro-tools` passes; via MCP `set_parameter` with `"value": "1200 kg/m3"` stores `{"type":"quantity","value":{"spec":"density","value":1200.0}}`; the properties panel lists non-`ferro.*` quantity parameters as e.g. `0.8 W/(m·K)`. — ✓ tests re-run @lead after merge ; app ✓ verified @lead (wall param `0.8 W/mK` shown in display units)
- [ ] **M5-4 Material assets** (ADR 0004 §3)
  - [x] M5-4.1 `Material` assets: appearance (OpenPBR subset), physical, thermal, environmental, cost; old files load · branch `m5/materials` @agent-materials
    - Acceptance: `cargo test -p ferro-core model::material` passes; `old_material_json_loads_and_saves_unchanged` shows `{"color":[..],"roughness":..}` re-serialises byte-identical. — ✓ tests re-run @lead after merge
  - [x] M5-4.2 Type quantities from layers: U-value, mass per m², GWP per m², cost per m² · branch `m5/materials` @agent-materials
    - Acceptance: `cargo test -p ferro-core structure_quantities` passes; 200 mm brick (λ 0.77) + 100 mm wool (λ 0.035) gives U = 0.30424 W/m²K (Rsi 0.13, Rse 0.04, ISO 6946), and a layer without λ gives `u_value_w_m2k: null` with a `no_conductivity` gap in `get_element` on the type. — ✓ tests re-run @lead after merge
  - [x] M5-4.3 `create_material` / `set_material` tools and a material editor in the app · branch `m5/materials` @agent-materials
    - Acceptance: `cargo test -p ferro-core material_tests` and `cargo test -p ferro-mcp agent_sets_material_data` pass; in the app, ✎ next to a material opens an editor whose Apply changes the wall type's U-value shown in Properties. — ✓ tests re-run @lead after merge ; app ✓ verified @lead (Wool λ 0.035 via the editor → type U-value 0.304 W/(m²·K), mass 363 kg/m²)
  - [x] M5-4.4 IFC material property sets; Revit material op carries thermal / physical values · branch `m5/materials` @agent-materials
    - Acceptance: `cargo test -p ferro-io ifc` and `cargo test -p ferro-revit material_op` pass; IFC of a material with data contains `IFCMATERIALPROPERTIES('Pset_MaterialThermal'`; the C# add-in (`Applier.cs`, thermal / structural assets) builds in CI. — ✓ tests re-run @lead after merge ; C# ✓ compiled in CI (revit-addin job on 7141d1f)
  - [ ] M5-4.5 Acoustic asset (absorption per octave band) and texture rendering of `ImageMapping`
- [~] **M5-5 Relationships** (ADR 0004 §5) @lead
  - [x] M5-5.1 Relationship table in the document (`Uid`, kind, elements), saved, undoable @lead
    - accept: `cargo test -p ferro-core relationship` (9: undo/redo rows, every refusal code with rollback, duplicates per kind, rows removed with their element in one undo step, phase in use / merged, DocumentChanged marks linked elements, change-format round trip and dangling refusal); `cargo test -p ferro-io relationship` + `incremental_sync_keeps_the_relationship_table` + `a_row_pointing_at_a_missing_element_is_refused_on_load`; `cargo test -p ferro-tools relationship_tools_round_trip_through_mcp`; scenario suite covers `create_relationship` / `delete_relationship` and checks every row after every command
  - [x] M5-5.2 `Join`: inferred L / T joins become explicit; joins survive freezing · branch `m5/joins` @agent-joins
    - [x] M5-5.2.1 Core (`model::join`): wall end join state `auto | disallow` (`set_wall` `join_start` / `join_end`); a `join` row between corner walls = butt, first runs through; geometry joins `second − first` through the kernel before cuts, through the session `CutCache`; no kernel / kernel error → warning; freezing turns inferred joins into rows and neighbours of a frozen wall keep their end shape; `set_relationship` (`reverse` = Switch Join Order) @agent-joins
      - accept: `cargo test -p ferro-core join` (L / T / X volumes unchanged, disallow, butt + switch + unjoin, T stem first, floor − wall, Forms, refusals, freeze ×2, pinned, 0.005 / 0.01 / 0.02 mm, 30° + 5 km, change format, cache) and `cargo test -p ferro-kernel --test join` (real kernel: floor ∩ wall exact, switch, T notch, frozen L mitre / butt and T, join on a frozen wall, tolerance edges, 30° + 5 km) ✓ verified @lead (ferro-cli: butt corner 3.66 → 3.416 with the floor join, 2.34 for the stopped wall, disallowed ends 2.4 each, floor unchanged 9.6; screen: floor join notches the wall, end handles show)
    - [x] M5-5.2.2 Interop: IFC `IfcRelConnectsPathElements` (ATSTART / ATEND / ATPATH); Revit `DisallowWallJoinAtEnd`, `JoinGeometry` + `SwitchJoinOrder`, `ferro.revit.join_not_sent`; save / load @agent-joins
      - accept: `cargo test -p ferro-io -- join wall_joins` and `cargo test -p ferro-revit joins_send`; the C# add-in builds in CI ✓ verified @lead (ferro-cli: butt corner 3.66 → 3.416 with the floor join, 2.34 for the stopped wall, disallowed ends 2.4 each, floor unchanged 9.6; screen: floor join notches the wall, end handles show)
    - [x] M5-5.2.3 App: Solid tools Join Geometry `JG`, Unjoin Geometry `UJ`, Switch Join Order `SJ`; wall end handles + Disallow / Allow join menu; MCP schema, Python SDK, corpus `joins.json` @agent-joins
      - accept: `cargo test -p ferro-app`; in the app: two walls in an L → mitre; right-click one → "Disallow join at end" → both ends square, "no join" at the handle; JG on floor then wall → wall top notched ✓ verified @lead (ferro-cli: butt corner 3.66 → 3.416 with the floor join, 2.34 for the stopped wall, disallowed ends 2.4 each, floor unchanged 9.6; screen: floor join notches the wall, end handles show)
  - [x] M5-5.3 `Cut`: a void element cuts walls / floors, non-destructive · branch `m5/cut` @agent-cut
    - [x] M5-5.3.1 Regeneration: `cut [cutter, cut]` rows applied through the injected kernel (`model::cut`, `generate::regenerate_with`): walls / floors in their geometry, Forms in a derived `cut_body`; order (no phase, then phase, then uid); no kernel → uncut + one `ferro.kernel.unavailable` warning; kernel error → row skipped + warning with its code; quantities from the cut body; freeze keeps the cut non-destructive; voids derived from the table (Foundation §3.8) @agent-cut
      - accept: `cargo test -p ferro-core cut` (stand-in kernel: exact clip volume, move / delete row / delete cutter, two cuts, no kernel, kernel error, undo / redo, Form target keeps source and face ids, freeze, opening refused, pinned allowed, change format) and `cargo test -p ferro-kernel --test cut` (real kernel: window volume, move and restore with same face ids, two cuts, flush and 0.005 / 0.01 / 0.02 mm, 30° and 5 km, empty result warning) ✓ verified @lead (ferro-cli: wall − cut row = 3.24 m³, unite 8+8−1 = 15 m³, check ok; screen: hole + orange dashed void, moving the void moves the hole)
    - [x] M5-5.3.2 Exports: IFC `IfcOpeningElement` + `IfcRelVoidsElement` for cut walls / slabs, voids not exported (IFC, OBJ / glTF, Revit); Revit Forms send the cut body, native walls / floors with cuts give `ferro.revit.cut_not_sent`; save / load keeps rows and cut bodies @agent-cut
      - accept: `cargo test -p ferro-io cut` (`cut_rows_on_walls_become_openings_and_voids_are_not_products`, `cut_rows_and_cut_bodies_survive_json_and_fro`) and `cargo test -p ferro-revit cuts_send_no_void_and_warn_for_native_walls` ✓ verified @lead (ferro-cli: wall − cut row = 3.24 m³, unite 8+8−1 = 15 m³, check ok; screen: hole + orange dashed void, moving the void moves the hole)
    - [x] M5-5.3.3 Commands `unite_forms` / `intersect_forms` (verbs `unite`, `intersect`, §5.5, ADR 0007 note) with MCP schema, scenario, Python SDK; corpus `cuts.json`, `unite.json` @agent-cut
      - accept: `cargo test -p ferro-core -- kernel_tests scenario` and `cargo test -p ferro-cli --test corpus` (cuts: wall 1.734 m³, floor 2.272 m³, block 3.808 m³, phased wall 1.98 m³; unite 3.5 m³, intersect 0.5 m³, two shells 2 m³) ✓ verified @lead (ferro-cli: wall − cut row = 3.24 m³, unite 8+8−1 = 15 m³, check ok; screen: hole + orange dashed void, moving the void moves the hole)
    - [x] M5-5.3.4 App: Solid group in the left panel and command palette: Subtract (`SU`), Unite (`UN`), Intersect (`IN`), Cut (keep cutter) (`CG`, Revit's Cut Geometry code); pick the target, then the other element; a refused operation shows its failure in the status line; voids drawn faint (translucent, dashed edges); a cut made while phasing is used takes the view phase @agent-cut
      - accept: `cargo test -p ferro-app` (keymap codes, solid tool picks, void chunks); in the app: wall + box, Cut (keep cutter): click wall then box → window in the wall, box faint orange; move the box → the window follows; Subtract on a wall (not a Form) → status line shows `ferro.model.not_a_form` ✓ verified @lead (ferro-cli: wall − cut row = 3.24 m³, unite 8+8−1 = 15 m³, check ok; screen: hole + orange dashed void, moving the void moves the hole)
  - [ ] M5-5.4 `Host` moves from `host_id` into the table (kept as a fast index)
  - [ ] M5-5.5 IFC: `IfcRelVoidsElement`, `IfcRelConnectsPathElements`
  - [x] M5-5.6 Design options keep cuts: `resolve` / `resolve_options` / `execute_in_option`, IFC export of a combination and the Revit plan regenerate with the session's kernel (found merging M5-5.3) · branch `m5/cut-followups` @agent-cutfix
    - accept: `cargo test -p ferro-core cut` (`a_resolved_option_keeps_the_cut_of_a_wall_it_changes`: option raising a cut wall to 4500 mm stays clipped at 2000 mm through `Session::resolve` and `resolve(.., kernel)`, uncut only with `None`; `editing_a_cut_wall_in_an_option_keeps_the_cut_in_the_edit`) and `cargo test -p ferro-io --test roundtrip ifc_of_a_combination_keeps_the_cut_of_a_wall_an_option_changes` (opening + cut wall body in the combination's IFC); corpus `cuts-options` passes `ferro-cli check` ✓ verified @lead (merged; core + IFC tests)
  - [x] M5-5.7 Cut cache: regeneration reuses each cut row's result while its cutter body, target source body, row and earlier rows are unchanged; session-level cache, not in the document · branch `m5/cut-followups` @agent-cutfix
    - accept: `cargo test -p ferro-core cut` (`the_cut_cache_calls_the_kernel_only_for_changed_rows`: 50 rows, unrelated wall edit = 0 kernel calls, one cutter moved = 1, moved back = 0, stored geometry equals an uncached regeneration; `cached_and_uncached_regeneration_agree_with_failures_and_order`); `ferro-cli bench tests/scripts/cuts-bench.json --repeat 3` ✓ verified @lead (merged; 50-row counting test)
- [ ] **M5-6 Revit: free-form elements as loadable families** (default for loadable categories; DirectShape as option). Revit system categories (Walls, Floors, Roofs, Ceilings, Stairs, Railings) cannot be loadable families, so Direct elements of those categories keep going as `DirectShape` (ADR 0004 note 2026-11-28; `docs/review/speckle-ifc-study.md` §7 on the interop branch)
  - [ ] M5-6.1 `RevitOp::FamilyInstance` with family geometry and category · interop · verify: qa-release
    - scope: `crates/ferro-revit` plan: a table of loadable categories in `ferro-revit`; a Direct element or Form of a loadable category (Generic Models, Furniture, Casework, Specialty Equipment, Mass…; structural columns / framing / foundations only after the Generic Model template is checked in Revit) → one `family_instance` op keeping its `Uid`; system categories (Walls, Floors, Roofs, Ceilings, Stairs, Railings) → `direct_shape` as today; option `direct_shape` keeps the old behaviour for all
    - accept: `cargo test -p ferro-revit` passes: an unclassified Form → one `family_instance` of Generic Models with its `Uid`; a Form classified as Furniture → `family_instance` of Furniture; a frozen (Direct) wall → still one `direct_shape` of Walls with its `Uid`, no `family_instance`; an empty body sends nothing; op order and signature stable over two plans
  - [ ] M5-6.2 Add-in: build the family document (FreeFormElement), load, place, keep `Uid`
- [ ] **M5-7 IFC body for direct elements** (`IfcFacetedBrep`)
- [ ] **M5-8 Body kinds and radial-edge topology** (ADR 0004 §4)
  - [ ] M5-8.1 `BodyKind` Solid / Sheet / Wire / General
  - [ ] M5-8.2 Radial-edge topology: loose edges, an edge shared by 3+ faces
- [ ] **M5-9 Curved geometry**
  - [ ] M5-9.1 Surface / curve types incl. Cone, Sphere, Torus, NURBS in data, file and writers
  - [x] M5-9.2 Kernel spike: truck / monstertruck vs OCCT, report with recommendation @agent-kernel · branch `m5/kernel-spike`
    - accept: `docs/review/kernel-spike.md` has per-experiment results for truck, monstertruck and solidcore (OCCT from docs), health / licence, integration options and a recommendation; `spikes/kernel-eval/` rebuilds and re-runs them
- [~] **M5-10 `ferro-scene`** (ADR 0004 §6) @agent-scene
  - [x] M5-10.1 Crate `ferro-scene`: `DisplayScene` with per-element `DrawRecord`s (mesh, offset, colour, bounds, revision), incremental `sync` by structural sharing, view state kept out @agent-scene
    - accept: `cargo test -p ferro-scene` passes (box, empty doc, element without geometry, open body, one-element change re-meshes only it, determinism, section cut)
  - [x] M5-10.2 Instancing of translated copies: meshes stored in local coordinates, shared by quantised content hash + verified match (`INSTANCE_TOL`) @agent-scene
    - accept: test `array_copies_share_one_mesh` (array of 5 → 1 mesh, 5 users; moved copy stays; edited copy leaves) and `rotated_copy_is_not_an_instance` pass
  - [x] M5-10.3 `ferro-app` builds its vertex lists from `ferro-scene`: per-element vertex chunks, rebuilt only on record / selection / style change; hidden and section never re-mesh @agent-scene
    - accept: `cargo test -p ferro-app scene` passes; in the app selection colours, X-ray, Wireframe, Hidden line, hidden elements / tags, section cut lines, hover face highlight, window / crossing selection all look as before
  - [x] M5-10.4 Benchmarks (ignored tests): 2,000 boxes full build, one element changed, selection change @agent-scene
    - accept: `cargo test -p ferro-scene --release -- --ignored --nocapture` and `cargo test -p ferro-app --release scene -- --ignored --nocapture` print timings
  - [ ] M5-10.5 GPU instancing: upload each shared mesh once plus per-record transforms / colours (renderer API change)
  - [ ] M5-10.6 Picking and snapping read the scene (`SnapScene` from `DisplayScene` instead of the document)
- [x] **M5-11 Commands and keymaps** (SketchUp / Revit / Ferro presets, command palette) @lead
  - accept: `cargo test -p ferro-app keymap` passes; in the app (Ferro preset) `S` `B` picks Floor, `W` `A` Wall, `L` Line, Ctrl+K opens the palette and Enter runs the first match; Edit > Keyboard shortcuts switches preset and writes `~/.ferro/keymap.json`
- [ ] **M5-12 Tooling for many contributors** (ADR 0003)
  - [x] M5-12.1 `scripts/ferro-check`: fmt, clippy, tests, glossary lint, layer lint, new-dependency check, task-tree check @lead
    - accept: `python3 scripts/lint.py` prints `lint: ok`; injecting `use crate::model` into `geom/` or a `pub struct WallManager` makes it fail
  - [x] M5-12.2 API map `docs/api/TREE.md`, generated, checked in CI @lead
    - accept: `python3 scripts/api_tree.py --check` exits 0; adding a pub item without regenerating fails `lint.py`
  - [x] M5-12.3 PR template; `AGENTS.md` points to the tree, the map and the check @lead
    - accept: `.github/pull_request_template.md` exists; `AGENTS.md` step 0 and "Every PR" mention them
  - [ ] M5-12.4 UI languages (`tr!`, `en.ftl`, `vi.ftl`)
  - [x] M5-12.5 Problem reports (local log, prefilled issue) @lead
    - accept: `cargo test -p ferro-app report` passes; Help > Report a problem shows the log (command names and codes only), Open GitHub issue opens a prefilled URL; a panic writes `~/.ferro/reports/crash-*.md` that is offered on the next start
- [ ] **M5-13 Code layout by discipline** (after M5-3 / M5-4 land): `model::bim` split into `model::architecture::{wall, floor, opening, …}`, room for `structure`, `mep`, `analysis`, `site`, like Revit's `DB.Architecture` / `DB.Structure`

- [~] **M5-16 Kernel seam crate `ferro-kernel`** (ADR 0007, D-78, approved 2026-11-24: solidcore): every Form geometry operation goes through one crate so the kernel can change without touching what is above (lesson from SolidCraft, `docs/review/2026-11-solidcraft-solidworks.md`) · branch `m5/kernel` @agent-kernel
  - [x] M5-16.1 `algo::Kernel` trait (`Send + Sync`): `boolean(BooleanOp, &Body, &Body) -> KernelResult { body, faces (FromA / FromB per output face), lineage }`, `KernelError` with `ferro.kernel.*` codes; shared result assembly (`assemble_kernel_result`: vertex merge, coplanar merge, ids of `a` kept) and pre-snap (`snap_body_to_body`) at D-06 tolerances @agent-kernel
    - accept: `cargo test -p ferro-core -- assemble snap` passes (coplanar union → 6 faces with A's ids, 0.004 mm merges / 0.02 mm does not, empty and NaN refused, deterministic) ✓ verified @lead (ferro-cli: wall − through opening at 30° / 5 km = 2.16 m³, 10 faces; 0.005 mm gap snaps to through = 0.64 m³; pocket via run_python = 7 m³, 11 faces; check ok)
  - [x] M5-16.2 `Session::with_kernel` / `set_kernel`, `Transaction::with_kernel` / `kernel()`: injected like `IdSource`; without a kernel, kernel commands fail with `ferro.kernel.unavailable` @agent-kernel
    - accept: `cargo test -p ferro-core kernel_tests` passes (unavailable + rollback, kernel reached, preview uses it) ✓ verified @lead (ferro-cli: wall − through opening at 30° / 5 km = 2.16 m³, 10 faces; 0.005 mm gap snaps to through = 0.64 m³; pocket via run_python = 7 m³, 11 faces; check ok)
  - [x] M5-16.3 Crate `ferro-kernel`: `SolidcoreKernel` for planar bodies (Body ↔ solidcore record, per-face history → lineage, D-06 snap / merge, deterministic); the only crate depending on solidcore @agent-kernel
    - accept: `cargo test -p ferro-kernel` passes (box − box hole / pocket / notch, coplanar union, intersection, disjoint, flush, 0.001 / 0.01 / 0.02 mm, 0° / 30° / 45°, 5 km, lineage, validate, determinism) ✓ verified @lead (ferro-cli: wall − through opening at 30° / 5 km = 2.16 m³, 10 faces; 0.005 mm gap snaps to through = 0.64 m³; pocket via run_python = 7 m³, 11 faces; check ok)
  - [x] M5-16.4 Command `subtract_forms {target, cutter, keep_cutter?}` (new verb `subtract`, ADR 0007 note): MCP schema, scenario, Python SDK; kernel wired into `ferro-app`, `ferro-mcp`, `ferro-cli`; corpus model `booleans.json` (pocket, through hole, flush cutter kept) @agent-kernel
    - accept: `cargo test -p ferro-cli subtract` runs a script with `subtract_forms` then `ferro-cli check` (ok, exact volume); in the app, two overlapping boxes → `subtract_forms` through Ferro Link / MCP leaves a pocket ✓ verified @lead (ferro-cli: wall − through opening at 30° / 5 km = 2.16 m³, 10 faces; 0.005 mm gap snaps to through = 0.64 m³; pocket via run_python = 7 m³, 11 faces; check ok)
  - [x] M5-16.5 Spec: glossary `Kernel`, `BooleanOp`, verb `subtract`; command and `ferro.kernel.*` codes in ch. 4 @agent-kernel
- [~] **M5-17 Model corpus**: sample models rebuilt in CI, checking topology ids, lineage, volumes and areas after every kernel change (SolidCraft's naming corpus), plus hand-computed oracle cases and a robustness fuzz with boolean identities @lead
  - [x] M5-17.1 `ferro-cli fingerprint [--expect F]` + corpus `crates/ferro-cli/tests/corpus/` (house, multi-level, push-pull, freeze, renovation, relationships, settings) with blessed fingerprints, rebuilt and checked in CI on three OSes; `FERRO_BLESS=1` to re-bless @lead
    - accept: `cargo test -p ferro-cli --test corpus` (2: every model builds, passes `check`, matches its fingerprint; oracles: pocket 7.5 m³, boss 5 m³, copies keep face ids, top face keeps id 5 through imprint + push, deleting a box drops its rows); a face id changed in a blessed file fails with the exact path
  - [ ] M5-17.2 Boolean-identity fuzz (A∪B = B∪A, A−B−C = A−(B∪C), vol(A∪B)+vol(A∩B) = vol A + vol B) once the kernel lands (M5-16)
  - [~] M5-17.3 Corpus scripts for every new modelling feature as they merge: views + design options done (`views-options`); kernel booleans when M5-16 lands; cuts and unite / intersect (`cuts`, `unite`, M5-5.3) @lead
- [ ] **M5-19 Problems panel** ("What's Wrong"): regeneration warnings and broken references listed, click selects, fix hints; references carry `exact` / `unverified`, and a lost reference is reported, never silently re-attached
- [ ] **M5-20 Model cache in `.fro`**: display meshes (and B-rep) cached so files open without regenerating; linked models load light (mesh + faces needed to snap / host) and resolve on edit
- [x] **M5-18 `ferro-cli`**: run commands and scripts without the UI (agents, CI, benchmarks) · branch `m5/cli` @agent-cli
  - [x] M5-18.1 Crate `ferro-cli` reusing the MCP tool host (`ferro-mcp` gains a lib target: `tools::Server::headless`, file errors carry `ferro.io.*` codes); `run` scripts with `$ref`, `--keep-going`, `--atomic`, `--in` / `--out` / `--ifc` / `--obj` / `--glb` @agent-cli
    - accept: `cargo run -q -p ferro-cli -- run crates/ferro-cli/tests/scripts/house.json --out /tmp/h.fro --ifc /tmp/h.ifc` prints 5 call lines + 2 output lines + `{"summary":{…,"elements":10,"ok":true}}` and exits 0; `cargo test -p ferro-cli` passes (`failing_script_exits_nonzero_with_the_failure_code`, `atomic_leaves_nothing_behind_on_failure`)
  - [x] M5-18.2 `call`, `tools [--names]`, `info` (counts by category, types, levels, bounding box, problems) @agent-cli
    - accept: `cargo run -q -p ferro-cli -- info /tmp/h.fro` equals `crates/ferro-cli/tests/scripts/house.info.json` (test `info_output_is_stable`); `tools --names` lists every MCP tool
  - [x] M5-18.3 `check`: open, regenerate (stale geometry), validate every body, `.fro.json` and in-memory `.fro` round trip, IFC / OBJ / GLB exported twice identical; exit 1 on any problem @agent-cli
    - accept: `cargo run -q -p ferro-cli -- check /tmp/h.fro` prints `"ok": true` and exits 0; test `check_finds_a_broken_body` (a moved vertex → `ferro.topo.non_planar_face`, exit 1)
  - [x] M5-18.4 `bench <script> --repeat N`: median / max ms per call (D-62) @agent-cli
    - accept: `cargo run -q -p ferro-cli -- bench crates/ferro-cli/tests/scripts/house.json --repeat 3` prints 5 calls with `median_ms` / `max_ms`
  - [x] M5-18.5 Clean errors (exit 2, `ferro.cli.*` / `ferro.io.*` code, never a panic); house + `check` in `scripts/ferro-check` and CI (ubuntu); README, AGENTS.md line, architecture table @agent-cli
    - accept: test `bad_input_gives_a_clean_error_never_a_panic` passes; `scripts/ferro-check` ends with `ferro-cli check: ok`
- [x] **M5-21 File versions and migrations** @lead: `format_version` bumped whenever saved data gains a shape older Ferro cannot read (quantities, material assets, definitions did); a migration chain from every old version, tested on saved samples of each milestone; newer files refused with a clear message
  - accept: `cargo test -p ferro-io migrate` (4 tests): an M4 house saved as format 1 (`crates/ferro-io/tests/fixtures/m4-house.v1.fro.json`, and the same as a format-1 `.fro`) opens unchanged and saves as format 2; format 0 / future versions fail with `ferro.io.version` and a clear message; version table in `crates/ferro-io/src/migrate.rs`
- [x] **M5-22 Views as elements** (D-33): `View3D` / `PlanView` / `SectionView` carry camera, section box / plane, style (X-ray, wireframe, hidden line), hidden elements and tag filters — today's view state (section, hide, styles) moves into them; saved, switchable, usable by agents @agent-views · branch `m5/views`
  - [x] M5-22.1 Model: category `Views`, `View` body (`ViewType` view_3d / plan_view / section_view, `ViewCamera`, `SectionPlane`, `SectionBox`, `ViewRange`, `DisplayStyle`, hidden elements / tags, phase, `PhaseFilter`, reserved `design_options`); refs in `visit_element_refs`; spec §3.11, glossary @agent-views
    - accept: `cargo test -p ferro-core model::view` passes (camera / range / box validation incl. tolerance edges, phase filter table, plan cut plane, stable JSON) ✓ verified @lead (screen: Views panel, view list / New 3D / Save camera; glyph fix by @lead)
  - [x] M5-22.2 Commands + MCP tools `create_view`, `set_view` (hide / unhide / unhide_all, phase, phase filter), `delete_view`; deleting an element cleans every view's hidden list in the same transaction; a level's plan views go with it; a phase used only by views is cleared on delete, moved on merge @agent-views
    - accept: `cargo test -p ferro-core view_tests` (8 tests: undo / redo, hidden list clean-up, level → plan views, phase rules, every documented failure code, tolerance edges, change-format diff / apply with hidden lists as uids) and `cargo test -p ferro-tools view_tools` pass; `valid_calls_cover_every_command` lists the 3 view commands ✓ verified @lead (screen: Views panel, view list / New 3D / Save camera; glyph fix by @lead)
  - [x] M5-22.3 Files: format 5 (no-op step), views round-trip with uids; IFC leaves views out; Revit plan skips views (not synced yet) @agent-views
    - accept: `cargo test -p ferro-io -- migrate views_are_not_exported` and `cargo test -p ferro-io --test roundtrip` pass (house with 3 views, hidden list and phase compared by uid) ✓ verified @lead (screen: Views panel, view list / New 3D / Save camera; glyph fix by @lead)
  - [x] M5-22.4 App: active view element (camera, style, hidden, tags, cut, phase, phase filter read from it; each change one `set_view` undo step; orbit never; camera saved by *Save camera* or on switching); Views panel (list, switch, rename, delete, New 3D / plan / section); a file without views shows an in-memory default 3D view until the first view change @agent-views
    - accept: `cargo test -p ferro-app views` passes; in the app: hide an element → Views panel shows "3D View", Ctrl+Z brings the element back and the list is empty again; New plan on L1 shows a cut at 1.2 m; switching back to the 3D view restores its camera, style and hidden elements; save, reopen: views and hidden elements are kept ✓ verified @lead (screen: Views panel, view list / New 3D / Save camera; glyph fix by @lead)
- [~] **M5-23 Design options and phases** @agent-phases (D-32, D-77, ADR 0006 accepted): phases Revit-style data (ordered list, created / demolished) with an ArchiCAD-style simple mode, status derived per view, phased cuts, quantities by status; design options as layers of changes over the shared model (add / remove / override without copying), combinations per view, accept = merge, options kept
  - [x] M5-23.1 Phase list: `Phase` elements (category `Phases`, Revit `OST_Phases`), `create_phase` / `set_phase` (rename, reorder, dates) / `delete_phase` (used phase only with `merge_into` a neighbour, else `ferro.model.phase_in_use`); element fields validated, `set_element_phase`; file format 3 · branch `m5/phases` @agent-phases
    - accept: `cargo test -p ferro-core phase` passes (status table, validation codes, undo, delete / merge rules); `cargo test -p ferro-io migrate` passes (formats 1 and 2 open, saves as 3); `delete_elements` on a used phase fails with `ferro.model.phase_in_use` ✓ verified @lead (15 core phase tests, migrate 2→3)
  - [x] M5-23.2 `PhaseStatus` per view phase (existing / new / demolished / temporary / future / past; no `phase_created` = existing in every phase) and the simple mode `set_renovation_status` (creates "Existing" / "New Construction" on first use) · branch `m5/phases` @agent-phases
    - accept: tests `status_table_covers_every_combination`, `new_documents_have_no_phases_until_the_simple_mode_is_used`, `simple_mode_maps_to_the_first_and_last_phase` pass ✓ verified @lead (renovation script via ferro-cli: demolish/existing/new)
  - [x] M5-23.3 Quantities by status: `PhaseQuantities`, MCP `get_phase_quantities {phase?}` (count, m³, m² per category and status) · branch `m5/phases` @agent-phases
    - accept: tests `quantities_are_split_by_status` (core) and `phase_tools_have_schemas_and_quantities_in_metres` (ferro-tools) pass; a 1 × 2 × 1 m box marked Demolish reports `forms.demolished.volume_m3 = 2.0` ✓ verified @lead (get_phase_quantities split 8 m³ each)
  - [x] M5-23.4 IFC `Pset_<Class>Common.Status` (NEW / EXISTING / DEMOLISH / TEMPORARY) for the export phase (last by default; future / past left out); Revit `phase` ops (find by name, else rename the phase at the same position) and Phase Created / Demolished by name · branch `m5/phases` @agent-phases
    - accept: `cargo test -p ferro-io renovation_status_is_written_for_the_export_phase` and `cargo test -p ferro-revit phases_and_element_phase_names_are_planned` pass; the C# add-in (`Applier.cs` `PhaseOp` / `Phases`) builds in CI ✓ verified @lead
  - [x] M5-23.5 App: view phase picker (Phases panel), Renovation toolbar group (Existing / Demolish / New on the selection), Phase created / demolished pickers in Properties, graphics per status (existing grey, demolished / temporary translucent red with dashed edges, future / past hidden); new elements get the view phase while phasing is used · branch `m5/phases` @agent-phases
    - accept: `cargo test -p ferro-app phase` passes (`phase_display_hides_future_and_marks_existing_and_demolished`, `phase_looks_grey_existing_and_dash_demolished_last`, `dashes_cover_the_edge_from_end_to_end`); in the app: draw 3 boxes, select one → Demolish (red, dashed, translucent), another → Existing (grey), third → New (normal); Phases panel View phase = Existing hides the new box; Properties shows Phase created / demolished combos and the status ✓ verified @lead (screen: red dashed demolished, grey existing; view phase Existing hides the new box)
  - [x] M5-23.6 Phased cuts: a `Cut` carries its phase; the removed part of an existing wall shows and counts as demolished (ADR 0006 §5) · branch `m5/cut` @agent-cut
    - accept: `cargo test -p ferro-core cut_tests::phase` and `cargo test -p ferro-kernel a_phased_cut_counts_the_removed_part_as_demolished` (phase 1 uncut 2.4 m³; phase 2 existing 2.112 m³ + demolished 0.288 m³; a wall new in the cut's phase has no demolished part); in the app the wall is uncut in the earlier phase and cut in the cut's phase
  - [ ] M5-23.7 Revit → Ferro: import phases and element Phase Created / Demolished
  - [x] M5-23.8 Phase filters / graphics per status from the view's style (D-49) once views are elements @agent-views · branch `m5/views`
    - accept: `cargo test -p ferro-core phase_filters_follow_revit` and `cargo test -p ferro-app phase_filters_hide_and_override_per_status` pass; in the app, Phases panel → Phase filter "Show Complete" hides the demolished box and draws the existing one normally; the filter is saved in the view (undoable). Colours stay fixed in the app until `RenderStyle` (D-49) exists ✓ verified @lead (merged with views; filter combo in Phases panel)
  - [x] M5-23.9 Design options: option sets, options as change layers, combinations per view, accept = merge (ADR 0006 §Design options) · branch `m5/design-options` @agent-options
    - [x] M5-23.9.1 Model: category `DesignOptions` (Revit `OST_DesignOptions`), `OptionSet` / `DesignOption` bodies (set = `host_id`), `OptionStatus` open / accepted / archived, one primary per set, option layers checked on write; `Combination`, `apply_layers`, `layer_from_edit`, `stale_layers`; `design_option` kept as a derived index; file format 5 · branch `m5/design-options` @agent-options
      - accept: `cargo test -p ferro-core design_option` passes (20 tests: resolve without options = shared model; add / remove / override in one option; two sets combined; conflicts reported; accept merges and archives; stale layer warned and repaired; relationships in a layer; undo / redo of every command; tolerance edge at 0.5 mm); `cargo test -p ferro-io` passes (format 4 opens, saves as 5; house with options round-trips) ✓ verified @lead (screen: Option 1 hides the pavilion, Big pavilion shows it, Accept → shared + archived, Undo restores; corpus `views-options`)
    - [x] M5-23.9.2 Commands + MCP tools `create_option_set`, `set_option_set`, `delete_option_set`, `create_design_option`, `set_design_option`, `delete_design_option`, `accept_design_option`; edit in option (`Session::execute_in_option`, MCP `in_design_option` on every command); queries `list_design_options`, `list_elements {combination}` · branch `m5/design-options` @agent-options
      - accept: `cargo test -p ferro-core scenario` (every command has a scenario, rollback codes, undo / redo) and `cargo test -p ferro-tools agents_edit_inside_design_options_and_diff_combinations` pass; Python SDK regenerated ✓ verified @lead (screen: Option 1 hides the pavilion, Big pavilion shows it, Accept → shared + archived, Undo restores; corpus `views-options`)
    - [x] M5-23.9.3 Exports: IFC writes the primary combination (`export_ifc_combination` for another); Revit plan sends the primary combination with a `warning` op when other open options exist (add-in shows it) · branch `m5/design-options` @agent-options
      - accept: `cargo test -p ferro-io ifc_exports_the_primary_combination` and `cargo test -p ferro-revit primary_design_options_are_planned_with_a_warning_for_the_others` pass; the C# add-in (`Applier.cs` case `warning`) builds in CI ✓ verified @lead (screen: Option 1 hides the pavilion, Big pavilion shows it, Accept → shared + archived, Undo restores; corpus `views-options`)
    - [x] M5-23.9.4 App: Design options panel (sets, options, shown option per set, (primary) / Make primary, Edit / Done, Accept, add / delete, stale layers with "Keep what still applies"), view shows the combination (other options' elements hidden), commands run inside the edited option, status line "Editing option: …" · branch `m5/design-options` @agent-options
      - accept: `cargo test -p ferro-app design_options` passes; in the app: Add option set → draw a box with Option 2 in Edit → Done: the box disappears (Option 1 shown); pick Option 2 → it appears; Accept Option 2 → the box is in the shared model and Option 1 shows "(archived)"; Ctrl+Z undoes each step ✓ verified @lead (screen: Option 1 hides the pavilion, Big pavilion shows it, Accept → shared + archived, Undo restores; corpus `views-options`)
  - [x] M5-23.10 App: draw the removed part of a phased cut (M5-23.6) as a red demolished solid in the cut's phase (`model::cut::removed_in_phase` gives the body) · branch `m5/cut-followups` @agent-cutfix
    - accept: `cargo test -p ferro-app phases` (`the_removed_part_follows_the_phase_filter_as_demolished`, `a_wall_new_in_the_cuts_phase_has_no_demolished_part`, `demolished_parts_are_drawn_red_dashed_and_hidden_with_their_element`); on screen: existing wall + box, Cut (keep cutter) in phase New Construction; view New Construction / Show All: hole plus a red translucent dashed block in it; Show Complete: hole only; No overrides: wall uncut; view Existing: wall uncut, no block; hide the wall: the block hides too ✓ verified @lead (screen: existing wall grey, removed part translucent red in New Construction; voids now hidden by default by @lead so the red part reads; selecting the wall reveals its void; voids left out of phase quantities)
- [~] **M5-24 Project settings** @lead: display units per project (mm / m, imperial), precision, Rsi / Rse choices, currency, location (latitude / longitude, time zone, EPW) — one place that UI, MCP and exports read
  - [x] M5-24.1 Data (`ProjectSettings` in `ProjectInfo`: `ProjectUnits`, `SiteLocation`, currency; omitted when default) and commands `set_project_units`, `set_site_location`, `set_project_currency` with MCP tools (degrees / lengths with units at the edge) @lead
    - accept: `cargo test -p ferro-core project_` (10 tests: formatting, decimals, `-0`, bad units, ranges incl. the poles, partial updates, undo, currency codes)
  - [x] M5-24.2 App: Project settings window; lengths / areas / volumes in the properties panel and value box shown in project units @agent-settings · branch `m5/settings`
    - accept: `cargo test -p ferro-app units` and `cargo test -p ferro-app settings_window` pass (3300 mm → `3.30 m` at 2 dp, areas / volumes / angles, `-0` → `0.00 m`, bare typed numbers in the project unit, UTC offsets); in the app, File → Project settings… → Length `m`, 2 dp: a wall's Length / Height / Thickness show `x.xx m`, the value box and Tape message show metres, typing `4` while drawing a wall makes a 4 m segment, Ctrl+Z restores mm ✓ verified @lead (screen: levels panel fixed to project units by @lead)
  - [x] M5-24.3 Exports read settings: IFC `IfcSite` RefLatitude / RefLongitude / RefElevation, Revit SiteLocation, cost currency @agent-settings · branch `m5/settings`
    - accept: `cargo test -p ferro-io -- site_location_fills_ifcsite compound_angles` (16.05° → `(16,3,0,0)`, 108.2° → `(108,12,0,0)`, −33.87° → `(-33,-52,-12,0)`, no location → `$`) and `cargo test -p ferro-revit site_location_op` (op first, radians / feet / hours, signature changes with latitude, never deleted) pass; the C# add-in (`Applier.SiteLocationOf`) builds in CI; type Cost shows `… VND/m²` and an orange `… USD/m² ≠ project VND` when the materials' currency differs ✓ verified @lead (IFCSITE (16,3,0,0),(108,12,0,0),5000.)
- [ ] **M5-25 Family and component definition format** (D-43, D-71): `.ffa` = parameters + formulas + geometry (Forms / profiles / sweeps) + type catalog; components are instances of a definition; what M6-4, M6-8–M6-10 build on
- [~] **M5-28 Open plugins** (ADR 0009, D-80): plugin folder + manifest + Python on the SDK, loader, template, hot reload, install screen @lead @agent-plugins · branch `m5/plugins`
  - [x] M5-28.1 `run_python` allowed for plugins (they commit like the user) @lead
    - accept: `cargo test -p ferro-mcp python` (decide: plugin → Commit with and without agent proposals) ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.2 Plugin format and loader: `~/.ferro/plugins/<folder>/plugin.json` (`FERRO_HOME` honoured), validation with one clear error per plugin (broken plugins listed, never a crash), duplicate ids, key assignment where built-ins win (`ferro_mcp::plugins`) @agent-plugins
    - accept: `cargo test -p ferro-mcp plugins::` (manifest good / missing fields / bad entry points / duplicate command ids; loader on a temp folder with one good and one broken plugin; duplicate plugin ids; key conflicts) ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.3 A plugin command runs through the `run_python` host (one undo step, all or nothing, cancellable, committed as the plugin with the user's rights); scripts reach app-only requests (`get_selection`) in the app @agent-plugins
    - accept: `cargo test -p ferro-mcp plugin_command` (creates a box headless, journal actor is the plugin; an exception rolls back; cancel stops it); `cargo test -p ferro-mcp a_paused_time_limit` ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.4 SDK: `ferro.ask(prompt, default)` (Ferro Link request `get_user_input`), `doc.selection()` (ids); headless defaults; spec §6.2 and ADR 0009 note @agent-plugins
    - accept: `python3 -m unittest discover -s python/tests` (test_plugins); `cargo test -p ferro-mcp headless_ask_and_selection` ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.5 App: plugin commands in the command palette, a Plugins menu, a Plugins group in the left panel and the keymap (built-in wins, warning shown); hot reload (folder polled once a second) and Plugins > Reload plugins @agent-plugins
    - accept: `cargo test -p ferro-mcp the_watch_sees_edits`; `cargo test -p ferro-app plugin`; on screen: a plugin dropped in `~/.ferro/plugins` appears in the palette, the menu and the left panel without restarting; its key runs it ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.6 Plugins > New plugin...: template (manifest, `main.py` with "Box at origin", README in Vietnamese and English), opens the folder; guide in `python/README.md` @agent-plugins
    - accept: `cargo test -p ferro-mcp template` and `python3 -m unittest discover -s python/tests` (the new plugin loads and its command makes a box); on screen: New plugin... then click "Box at origin" makes a box in one undo step ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.7 Install from file (folder or `.zip`, also dropped on the window) with a one-time screen naming the author and what it adds; zip-slip guarded; Plugins window lists plugins to enable, disable and remove @agent-plugins
    - accept: `cargo test -p ferro-mcp unzip`; `cargo test -p ferro-mcp install_from`; on screen: Install from file... shows the author and commands once, then the commands appear; disabling hides them ✓ verified @lead (plugin tests 13 + python 32 pass after merge; agent ran New plugin / run / hot reload / disable on screen; zip install screen not yet seen)
  - [x] M5-28.8 `docs/plugins/PROMOTE.md` (from plugin to built-in feature), glossary terms `Plugin`, `PluginManifest`, `PluginCommand` @agent-plugins
- [~] **M5-27 Pin** (ADR 0008, D-79, as Revit): `pinned` field, delete / move refused, auto-pin links (datums by setting), UI, Revit round trip @agent-pin · branch `m5/pin`
  - [x] M5-27.1 Core: `Element.pinned`; the `Transaction` refuses deleting and moving (`Element::pin_moved`) elements pinned when it began, deleting the host of a pinned element, and option layers that move / remove one, with `ferro.model.pinned`; copies are not pinned @agent-pin
    - accept: `cargo test -p ferro-core pin` (pin_tests, `model::element` rigid-motion tests, `scenario_tests::pinned_fixture_refuses_moves_and_deletes_only`: on the all-pinned fixture exactly the moving / deleting calls are refused, with rollback, and every other call passes without moving a pinned element) ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.2 `set_pinned {elements, pinned}` command + MCP tool; anyone who may edit may unpin (no special rule) @agent-pin
    - accept: `cargo test -p ferro-core -- anyone_who_may_edit_may_unpin undo_and_redo_of_set_pinned`; `cargo test -p ferro-tools pin_tools_through_mcp` ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.3 Auto-pin: datums created pinned while `ProjectSettings.auto_pin_datums` (default false, omitted when false); `set_project_name {auto_pin_datums}` and Project settings "Pin new levels" change it; linked models: when links exist @agent-pin
    - accept: `cargo test -p ferro-core -- auto_pin_follows_the_project_setting default_settings_are_not_written` ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.4 File format 7 (no-op step: format 6 readers would drop `pinned` silently) @agent-pin
    - accept: `cargo test -p ferro-io pinned`; a format-6 file loads with nothing pinned ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.5 App: "Pinned" row with toggle in Properties, Pin / Unpin in the viewport context menu, `PN` / `UP` keys, refused moves in the status line, "Pinned (locked)" markers on selected pinned elements @agent-pin
    - accept: `cargo test -p ferro-app pin_codes`; on screen: pin a wall (`PN`) → Properties "Pinned: yes (locked)", a "Pinned" marker; Move it → nothing moves, red "… is pinned: unpin it before moving it"; change its height → works; `UP` then Move works ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.6 Revit: `pinned` in the plan ops of synced elements; `Applier.cs` sets `Element.Pinned` (unpins while applying); snapshot reports `pinned`, import follows Revit's pins @agent-pin
    - accept: `cargo test -p ferro-revit -- pinned pins_follow_revit_on_import`; the add-in builds in CI ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
  - [x] M5-27.7 Corpus `pinned.json` and fingerprint; Python SDK regenerated; spec (glossary, §3.13, failure code) @agent-pin
    - accept: `cargo test -p ferro-cli --test corpus`; `python3 scripts/gen_python.py --check` ✓ verified @lead (ferro-cli: move/delete of a pinned wall → ferro.model.pinned, height edit allowed; screen: "Pinned: yes (locked)", Move refused with the red status line; label overlap fixed by @lead)
- [~] **M5-26 Change format for sync and branches** (D-34, D-55, F10): every property has a stable path; a change is a list of path edits; diff / merge / sync use it @lead
  - [x] M5-26.1 `model::change`: JSON-pointer paths keyed by element uid (`/elements/<uid>/params/<key>`), `diff` (sorted, property-level), `apply` (ids kept, new ids for new uids, refs as uids), `conflicts`; one reference walk shared with ferro-io @lead
    - accept: `cargo test -p ferro-core change` passes (6 tests: every kind of edit round-trips, refs as uids, bad edits fail with `ferro.change.*` and change nothing, per-property conflicts, dangling `element_ref` params kept, RFC 6901 escaping); `cargo test -p ferro-io` passes
  - [x] M5-26.2 MCP tools `diff_documents` / `apply_changes` (change lists as JSON), with schemas and scenarios · branch `m5/design-options` @agent-options
    - accept: `apply_changes` is a command (scenario, rollback with `ferro.change.*`, undo / redo); `diff_documents {from, to}` compares two combinations of the open document ("shared", [] = primary, or option ids); `cargo test -p ferro-tools agents_edit_inside_design_options_and_diff_combinations` passes (diff → apply_changes reproduces the option) ✓ verified @lead
  - [x] M5-26.3 Design-option layers store their changes in this format (M5-23 options) · branch `m5/design-options` @agent-options
    - accept: `DesignOption.changes: Vec<Change>`; `cargo test -p ferro-core design_option` passes ✓ verified @lead
- [ ] **M5-14 Python SDK** (ADR 0005)
  - [x] M5-14.1 `ferro-mcp --tools-json` prints the tool list (schemas) for generators @agent-python
    - accept: `cargo run -q -p ferro-mcp -- --tools-json` prints `{"tools": [...]}` equal to MCP `tools/list`; `cargo test -p ferro-mcp` passes (incl. `tools_json_matches_tools_list`, `python_sdk_snapshot_is_current`) ✓ verified @lead (52 tools, 8 tests)
  - [x] M5-14.2 Generated package `python/ferro/_tools.py`: one typed function per tool; generator script; CI freshness check @agent-python
    - accept: `python3 scripts/gen_python.py --check` exits 0 and `python3 scripts/lint.py` prints `lint: ok`; editing `python/ferro/tools.json` makes both fail ✓ verified @lead
  - [x] M5-14.3 Ferro Link client and object layer (`connect`, `Document`, element wrappers, `transaction`), tests against a fake link server @agent-python
    - accept: `python3 -m unittest discover -s python/tests` passes (14 tests) on Python ≥ 3.9 with no third-party packages ✓ verified @lead (14 OK; also live: created 4 walls in the running app, read volumes, error code mapping)
  - [x] M5-14.4 `run_python` MCP tool (ADR 0005 part 2, approved 2026-11-24) @agent-python · branch `m5/run-python`
    - [x] M5-14.4.1 Session: `SubTransaction` savepoints inside an open group; scripts recorded on the group's journal entry @agent-python
      - accept: `cargo test -p ferro-core -- sub_transaction scripts_reach_the_journal` passes (nested savepoints roll back inside the group and keep earlier work, one undo step / journal entry; a savepoint of a closed group changes nothing; `scripts` serialised only when present, old entries load, a no-op group records nothing) ✓ verified @lead (ferro-cli: 3 boxes in one undo step; exception → ferro.python.failed, nothing changed; timeout_s 2 → ferro.python.timeout in 2.0 s)
    - [x] M5-14.4.2 Host (`ferro-mcp`, headless, `ferro-cli`): `run_python` spawns `python3 -I`, one-time token, time limit, capped output, one group, nested / busy refusals @agent-python
      - accept: `cargo test -p ferro-mcp python` passes (14 tests: commit = one undo step with `result` / `changed` / journal script; exception → rollback and nothing changed; `timeout_s` 1.5 + `while True: pass` → `ferro.python.timeout`, grandchild process killed; missing interpreter → `ferro.python.unavailable`; 1 MB stdout capped at 64 KB; nested → `ferro.python.nested`; run inside an open group is a savepoint; token refused after the run; plugin → `ferro.python.not_allowed`; `in_design_option` changes only that option's layer, one undo step, rolled back on failure); `cargo test -p ferro-cli --test cli run_python` passes; tests skip with a message where no python3 ≥ 3.9 exists ✓ verified @lead (ferro-cli: 3 boxes in one undo step; exception → ferro.python.failed, nothing changed; timeout_s 2 → ferro.python.timeout in 2.0 s)
    - [x] M5-14.4.3 App: `run_python` over Ferro Link without blocking the UI; agents get one Proposal; other clients refused while a script runs @agent-python
      - accept: `cargo test -p ferro-app` passes (`the_run_token_is_accepted_only_while_set`, `other_clients_wait_only_for_changes`); on screen: with "Propose" autonomy an agent's `run_python` creating walls shows one proposal bar ("proposes 1 change(s)"), Reject removes all of them; a script with `while True: pass` and `timeout_s: 3` leaves the viewport responsive and ends with `ferro.python.timeout` ✓ verified @lead (ferro-cli: 3 boxes in one undo step; exception → ferro.python.failed, nothing changed; timeout_s 2 → ferro.python.timeout in 2.0 s)
    - [x] M5-14.4.4 SDK: run bootstrap, `connect()` inside a run, `doc.transaction(name)` as a savepoint of the run's group @agent-python
      - accept: `python3 -m unittest discover -s python/tests` passes (22 tests, 8 in `test_run.py`: result file, traceback from `<run_python>`, exit statuses, `connect()` inside a run, begin / commit / rollback requests, no group requests outside a run) ✓ verified @lead (ferro-cli: 3 boxes in one undo step; exception → ferro.python.failed, nothing changed; timeout_s 2 → ferro.python.timeout in 2.0 s)
    - [x] M5-14.4.5 Spec: tool in §6.2, `ferro.python.*` codes in §4.5, ADR 0005 implementation note @agent-python
      - accept: `docs/foundation/04-operations.md` §4.5 lists the six `ferro.python.*` codes matching `crates/ferro-mcp/src/python.rs`; §6.2 describes `run_python`; ADR 0005 has the implementation note (process, grouping, security, busy policy) ✓ verified @lead (ferro-cli: 3 boxes in one undo step; exception → ferro.python.failed, nothing changed; timeout_s 2 → ferro.python.timeout in 2.0 s)
  - [x] M5-14.5 Register the SDK's client error codes (`ferro.link.not_open`, `unreachable`, `invalid_token`, `timeout`, `protocol`, `ferro.tool.failed`) in the spec's failure-code list @lead
    - accept: `docs/foundation/04-operations.md` §4.5 lists the six client codes, matching the constants in `python/ferro/link.py`
  - [x] M5-14.6 `get_element` summary with a body kind field, so the SDK picks wrappers without guessing and `get(id)` needs one call @lead
    - accept: `cargo test -p ferro-tools summaries_name_the_body_kind_and_missing_elements_have_a_code` (every `list_elements` / `get_element` row has `body` = the file tag from `ElementBody::kind`; a missing element fails with `ferro.model.not_found`); `python3 -m unittest discover -s python/tests` (14 OK: `get(id)` is one `get_element` call, wrapper from `body`, fallback to the summary shape for older apps)
  - [x] M5-14.7 The user can always cancel a script, and the user's command has priority (owner's change to the busy policy) @agent-cancel · branch `m5/run-cancel`
    - accept: `cargo test -p ferro-mcp` passes, incl. `cancel_stops_a_busy_script_rolls_back_and_frees_the_session` (`cancel_python` from a second thread during `while True: pass` → `ferro.python.cancelled`, output so far kept, nothing changed, the next command runs), `only_the_user_or_the_starter_may_cancel` (other agent → `ferro.python.not_allowed`), `cancel_kills_a_script_that_ignores_sigterm_and_its_children` (sleeping child gone), `cancel_requests_do_not_wait_for_the_main_thread` (ferro-mcp stdin thread); `cargo test -p ferro-app app::python` (held actions never dropped, Esc twice within 1 s, stop / keep waiting plans); `python3 -m unittest discover -s python/tests` (Ctrl+C during `run_python` sends `cancel_python`); spec: `ferro.python.cancelled` in §4.5, `cancel_python` in §6.2, verb `cancel` in §5.5, ADR 0005 note. On screen: a script with `while True: pass` shows "Script running · N s" and Stop in the status bar; Stop (or Esc Esc) ends it with nothing changed; drawing a wall meanwhile opens "A script is running (N s). Stop it and do your action?" and "Stop script and continue" draws the wall ✓ verified @lead (screen: endless script via Ferro Link, "Script running · N s" + Stop, Add phase during the run → modal → Stop script and continue → client gets ferro.python.cancelled, nothing changed, Phase 1 created)
  - [x] M5-14.8 One target rule for design options: agent commands and scripts go into the option the user is editing unless they name one (`in_design_option` id, or `"shared"`) @agent-cancel · branch `m5/run-cancel`
    - accept: `cargo test -p ferro-tools -- the_default_design_option_applies_only_when_no_target_is_named shared_names_the_shared_model_in_a_command`, `cargo test -p ferro-mcp -- a_script_targets_shared_explicitly_or_follows_its_run a_run_reports_where_its_commands_landed`, `cargo test -p ferro-app the_proposal_bar_names_where_changes_land`; ADR 0005 / 0006 notes and §6.2 describe the rule. On screen: edit an option, an agent's `create_box` lands in it and the proposal bar says "into option: <name>"; with `in_design_option: "shared"` it says "shared model" ✓ verified @lead (owner approved the single rule)

- [~] **M5-15 Scenario test audit** @agent-tests
  - [x] M5-15.1 Every command through `from_tool` + `execute`: basic, degenerate, missing / wrong-kind ids, tolerance edges, rollback with the documented code, bad JSON arguments; fixes: offset past the middle → `offset_too_large`, no edge below `SHORT_CURVE_TOL` from any Form command @agent-tests
    - accept: `cargo test -p ferro-core scenario_tests` passes (20 tests, 2 ignored = M5-15.10); `valid_calls_cover_every_command` lists all 37 commands
  - [x] M5-15.2 Undo / redo of every command restores the exact serialised document; failures keep redo @agent-tests
    - accept: `cargo test -p ferro-core -- undo_and_redo_restore_exact_documents_for_every_command full_history_undo_redo_roundtrip failures_do_not_touch_redo` passes
  - [x] M5-15.3 `.fro` / `.fro.json` round trip of every element kind (with and without id gaps); IFC / OBJ / GLB exports deterministic @agent-tests
    - accept: `cargo test -p ferro-io --test roundtrip` passes (7 tests, 1 ignored = M5-15.9)
  - [x] M5-15.4 Push/pull + imprint stress at 0° / 30° / 45° and 5 km from the origin, bodies validated and volumes checked every step @agent-tests
    - accept: `cargo test -p ferro-core stress_tests` passes (6 tests, 2 ignored = M5-15.7, M5-15.8)
  - [x] M5-15.5 Seeded xorshift fuzzing of Form edits (3 × 200 steps) and random push/pull volume bookkeeping @agent-tests
    - accept: `cargo test -p ferro-core fuzz_tests` passes in under 10 s (debug)
  - [x] M5-15.6 Snapping: priority, occlusion, parallel / perpendicular, pixel tolerance, degenerate input; fix: coincident top / bottom corners prefer the nearer @agent-tests
    - accept: `cargo test -p ferro-snap --test scenarios` passes (13 tests)
  - [x] M5-15.7 Bug (medium): pulling a pocket floor back to flush or beyond fails with `ferro.algo.collapse` (SketchUp removes the pocket / makes a boss). Repro: box 4000×3000×2000, imprint 1000 mm square on top, push −800, push the same face +800 → collapse. Test `stress_tests::pocket_back_to_flush_and_beyond` (ignored) @agent-kernelfix · branch `m5/kernel-fixes`
    - fix: stretch merges moved corners that land within `VERTEX_TOL` of the far corners of the stretched faces, drops collapsed faces, and when the pulled face then fills a hole of a coplanar face with the same normal removes that hole and the face (one top face again; lineage: the pocket floor and walls in `deleted`, the top `kept`); past flush the walls turn and it is a boss. Also fixes a regression of the previous commit: half of a split top pushed down (prism + heal) now drops the spike corners instead of failing the exact simplicity test
    - accept: `cargo test -p ferro-core -- pocket_back_to_flush_and_beyond step_down_and_back_flush pocket_pulled step_pulled_back_flush` passes (+800 / +799.995 / +800.005 → healed, 6 faces, merged face `ferro.topo.not_found` afterwards; +1000 / +1200 → boss of 200 / 400; +799.98 → `ferro.geom.short_curve`; at 0° / 30° / 45° and 5 km out) ✓ verified @lead (0 ignored tests left; bow-tie reproduced via ferro-cli → ferro.geom.self_intersecting_profile)
    - limits: two coplanar faces separated by an imprinted line stay two faces (the line is kept, only filled holes heal)
  - [x] M5-15.8 Bug (high): a pocket pushed deeper than the solid is committed as a self-intersecting body with a wrong volume (`validate_solid` passes). Repro: same box, imprint square on top, push −2100 → accepted. Push/pull needs a check that the moved face stays inside / outside the solid. Test `stress_tests::pocket_deeper_than_the_box_is_refused` (ignored) @agent-kernelfix · branch `m5/kernel-fixes`
    - fix: `Body::validate()` (so `validate_solid`, every Transaction on changed Forms, `ferro-cli check` and the fuzz invariants) rejects faces that share no vertex but touch, with exact `predicates::triangles_intersect` (orient3d, D-53) on `Body::face_triangles`, after an x-sweep over face boxes and per-triangle boxes → `ferro.topo.self_intersecting`; push / pull keeps that code (other validation failures stay `ferro.algo.collapse`); push-through within `VERTEX_TOL` of the bottom unchanged; stretch drops spike-tip vertices left by a step pulled back below an old corner (found by the stricter exact `is_simple`)
    - accept: `cargo test -p ferro-core -- pocket_deeper_than_the_box_is_refused pocket_depth_tolerance_edges_against_the_bottom moving_a_pocket_floor_through_a_side_is_refused topo::body` passes (−1999.995 / −2000 / −2000.005 → `through` with exact volume, −2000.02 → `ferro.topo.self_intersecting`, −1999.4 → prism, at 0° / 30° / 45° and 5 km out) ✓ verified @lead (0 ignored tests left; bow-tie reproduced via ferro-cli → ferro.geom.self_intersecting_profile)
    - limits: faces that share a vertex are not compared (a pocket wall folding through its own top face is not caught here); curved (`Cylinder`) faces are skipped
  - [ ] M5-15.9 Bug (low): IFC `Name` of unnamed elements is `"walls #<local id>"`; ids are renumbered when a file with gaps is loaded, so the same model exports different names after save / load. Use a uid-based or stable label. Test `roundtrip::ifc_export_is_stable_across_a_round_trip` (ignored)
  - [x] M5-15.10 Bug (high): self-intersecting (bow-tie) outlines are accepted. Repro: `create_polygon` points (0,0) (3000,1000) (3000,0) (0,2000), or `create_floor` with the same outline → committed. Needs a simple-polygon check (`push_pull::is_simple` exists, private) for faces, floor outlines and holes. Tests `scenario_tests::self_intersecting_*` (ignored) @agent-kernelfix · branch `m5/kernel-fixes`
    - fix: exact `geom::predicates::{polygon_is_simple, segments_intersect, polygons_touch, points_are_collinear}` (D-53); `create_polygon`, `Profile::from_loops` (floors, wall profiles) and closed `imprint_face` curves fail with `ferro.geom.self_intersecting_profile` (the code named in 04-operations §4.5); holes outside / touching the outline / touching each other → `ferro.geom.invalid_profile`
    - accept: `cargo test -p ferro-core -- self_intersecting imprinting_a_bow_tie_is_refused collinear_outlines profile predicates` passes (bow-tie face, vertical bow-tie, figure eight, notch 1 mm short vs touching, bow-tie / outside / touching / overlapping floor holes) ✓ verified @lead (0 ignored tests left; bow-tie reproduced via ferro-cli → ferro.geom.self_intersecting_profile)
  - [x] M5-15.11 Spec mismatch: D-60 orders snaps "points > edges / faces > directions > grid", `ferro-snap` uses points > edges > directions > faces > ground. Decide and align spec or code @lead
    - decision (@lead): keep the code, D-60 wording changed to points > edges > directions > faces > grid / ground (SketchUp behaviour; the owner's direction is SketchUp parity for modelling)
    - note (@agent-kernelfix, for the lead; behaviour unchanged): recommend keeping the code and amending the D-60 wording to "points > edges > directions > faces > grid / ground". That is SketchUp's behaviour: a point or edge inference beats an axis lock, but an axis / parallel / perpendicular inference beats "On Face" — drawing along the red axis across a face stays on the axis. Faces cover most of the screen, so with faces above directions a direction inference could almost never win while hovering geometry. The spec's "edges / faces" grouping reads as a typo for this order; a one-line spec fix plus the existing `ferro-snap` scenario tests (priority cases) close it
  - [ ] M5-15.12 Low: `set_name` without `name` clears the name (schema says required; serde treats a missing `Option` as `null`); a journal loaded from a file with id gaps still names the old ids
    - [x] M5-15.12.1 `set_name` requires `name` (`null` still clears): `#[serde(deserialize_with = "Option::deserialize")]`, so a missing `name` is bad arguments @agent-kernelfix · branch `m5/kernel-fixes`
      - accept: `cargo test -p ferro-core bad_tool_arguments_are_clean_errors` passes with `{"element": 1}` and `{"element": 1, "name": 5}` rejected by `AnyCommand::from_tool`; the `"name": null` undo case still passes ✓ verified @lead (0 ignored tests left; bow-tie reproduced via ferro-cli → ferro.geom.self_intersecting_profile)
    - [x] M5-15.12.2 A collinear outline gives `ferro.geom.degenerate` from both `create_polygon` and `create_floor` (was `ferro.topo.degenerate_loop` for floors) @agent-kernelfix · branch `m5/kernel-fixes`
      - accept: `cargo test -p ferro-core -- collinear_outlines_fail_with_the_same_code every_command_rejects_degenerate` passes ✓ verified @lead (0 ignored tests left; bow-tie reproduced via ferro-cli → ferro.geom.self_intersecting_profile)
    - [ ] M5-15.12.3 A journal loaded from a file with id gaps still names the old ids (not kernel work; open)
- [ ] **M5-29 Reference matching on regeneration** ([ADR 0027](../decisions/0027-reference-matching-on-regeneration.md), D-96, accepted 2026-11-28); split into team leaves per ADR 0027 §Consequences when M5-16 is done; no hand-off yet (blocked: M5-16)
- [x] **M5-31 Spike: ezpz constraint solver** @core-geometry-agent ([ADR 0026](../decisions/0026-constraint-solver-ezpz.md), accepted 2026-11-29 on this spike plus CI run 46221513803 for Linux / Windows; owner 2026-11-28) · core-geometry · 53dc621 · verify: kernel ✓ verified @kernel (1590a24, docs/review/ezpz-spike-verify.md)
  - scope: a standalone Cargo project `spikes/ezpz-eval/` with its own `[workspace]` (no crate added to the root workspace, no `Cargo.toml` change outside the spike); ezpz pinned exactly, default features off; builds and runs on macOS arm64, Linux x86-64, Windows x86-64 and `wasm32-unknown-unknown` (run under a wasm runtime, e.g. `wasmtime` or Node); cases: rectangle (4 lines, coincident, horizontal / vertical, width and height), tangent arc between two lines (line–arc tangency, radius), dimension-driven profile (distances, angle, equal length, symmetric), an over-constrained and an under-constrained case, a 40-entity sketch and a 200-constraint sketch; bad input (NaN, zero-length line, contradictions) never panics
  - accept: `docs/review/ezpz-spike.md` has per-platform results (solved values, iterations, unsatisfied list, freedom analysis), the largest difference between platforms per case against `math::tol`, solve times against D-62 (< 16 ms for 200 constraints), build time and binary size added, licence check, and a recommendation (accept ADR 0026 / amend / take the alternative); `spikes/ezpz-eval/` rebuilds and re-runs every case with one command per platform
  ```
  Task: M5-31 ezpz spike   Team: core-geometry   Owner: @core-geometry-agent
  ADR / spec: ADR 0026 decision 6, D-54, D-62, D-19, D-35   New term/code/verb/format? no
  Scope (may touch): spikes/ezpz-eval/** (new; core-geometry adds it to its Owns), docs/review/ezpz-spike.md (new), docs/teams/core-geometry.md (Owns, lesson)
  Must not touch: root Cargo.toml, crates/**, Cargo.lock of the workspace
  Inputs from: none
  Outputs to: coordinator: recommendation for ADR 0026; kernel: review of the report
  Acceptance: see accept line
  Tests: each case on all four targets; the same input twice gives the same bits on one target
  Stable strings added: none
  ```
  - progress (@core-geometry-agent, branch `m7/core-geometry-ezpz-spike`): macOS arm64 and wasm32 run, bit-identical, 200 constraints 1.6 / 3.2 ms, 0 panics; report `docs/review/ezpz-spike.md` recommends accepting ADR 0026 with amendments (§8). **Linux x86-64 and Windows x86-64 not run** (no machine): run `spikes/ezpz-eval/run.sh` there, see report §7 — superseded: Linux and Windows ran in CI run 46221513803 (leaf header); the spike is verified
- [ ] **M5-32 `algo::region`: 2D region booleans on iOverlay** ([ADR 0025](../decisions/0025-polygon-booleans-ioverlay.md), D-94) · core-geometry · verify: kernel · not assigned yet
  - scope: `ferro-core` depends on `i_overlay` pinned exactly, default features off; `algo/region.rs` is the only file importing it; `region_boolean(RegionOp::{Unite, Subtract, Intersect, Xor}, a, b, plane) -> Result<RegionResult, GeomError>` on `Profile`s with per-edge lineage (`EdgeOverlay`); fixed integer scale 0.000 1 mm, integer width chosen from the 5 km cases and recorded in ADR 0025 Notes; fallible API only, NaN / infinite / out of range → `ferro.geom.degenerate`; empty result is valid; API map regenerated; no consumer yet (M6-6, rooms and floors use it in their own leaves)
  - accept: `cargo test -p ferro-core region` passes (unite of touching and overlapping rectangles, subtract making a hole, intersect empty, xor; coincident edges; a sliver thinner than `VERTEX_TOL`; holes touching the outer loop; 0° / 30° / 45° planes; 5 km from the origin; lineage names every output edge's input edge or marks it new; the same input twice gives identical output; property test: inside / outside of the output agrees with `geom::predicates`); the wasm32 check of `ferro-core` still passes; `scripts/ferro-check` green
  ```
  Task: M5-32 algo::region   Team: core-geometry   Owner: (not assigned)
  ADR / spec: ADR 0025, D-06, D-25, D-53, D-35, 07-architecture §7.2 rule 2   New term/code/verb/format? no (RegionOp / RegionResult are named by ADR 0025; no new failure code)
  Scope (may touch): crates/ferro-core/Cargo.toml (the one dependency), crates/ferro-core/src/algo/region.rs, algo/mod.rs (re-export), docs/api/TREE.md via scripts/api_tree.py (qa-release reviews), docs/teams/core-geometry.md (lesson), third-party licence notice for `i_overlay` (Apache-2.0 NOTICE; qa-release decides the file, none exists yet)
  Must not touch: other algo files, model/**, ops/**
  Inputs from: none
  Outputs to: viewport-render (M6-6 section fill), bim-model (rooms, floors) in later leaves
  Acceptance: see accept line
  Tests: basic, degenerate, tolerance edge as listed in accept
  Stable strings added: none
  ```

- [ ] **M5-33 `ferro-solver`: `ConstraintSolver` on ezpz** ([ADR 0026](../decisions/0026-constraint-solver-ezpz.md) with amendments 1–6, D-95, D-54) · core-geometry · verify: kernel · not assigned yet
  - scope: the trait `ConstraintSolver: Send + Sync` with `solve(&SolveRequest) -> Result<SolveResult, SolveError>` in `ferro-core` `algo` (Ferro types only: mm, radians, `GeometricConstraint` ids, priorities, previous solution as the guess; `SolveResult` = solved values, unsatisfied ids, `free_variables` mapped to entity ids, no DOF count); `Session` holds `Option<Arc<dyn ConstraintSolver>>`, none → `ferro.solver.unavailable`; new crate `crates/ferro-solver` (the only crate depending on ezpz, pinned `=0.2.29`, default features off) implements it: dense ids `0..n` owned by the adapter, validation before solving (NaN / infinite / out of range, direction lines shorter than `VERTEX_TOL` → `ferro.geom.degenerate`), convergence tolerance 1e-12, every result re-checked against `math::tol`, a dropped priority level → `ferro.solver.conflicting` with the dropped constraints listed first and no `free_variables`, no convergence → `ferro.solver.diverged`; no consumer yet (family editor and sketches use it in their own leaves); API map regenerated
  - accept: `cargo test -p ferro-solver` passes (the M5-31 spike cases moved over: rectangle, tangent arc, dimension-driven profile, over- and under-constrained, 40-entity sketch; a dropped priority level fails with the dropped ids; duplicate / sparse caller ids; lines shorter than `VERTEX_TOL`; tangency within `ANGLE_TOL`; a fuzz test with no panic; the same input twice gives the same bits; a mixed nonlinear 200-constraint benchmark under 16 ms); `cargo test -p ferro-core constraint_solver` passes (no solver → `ferro.solver.unavailable`); the wasm32 check of `ferro-core` still passes and `ferro-core` has no new dependency; `scripts/ferro-check` green
  ```
  Task: M5-33 ferro-solver   Team: core-geometry   Owner: (not assigned)
  ADR / spec: ADR 0026 (decisions 2–5, 8; amendments 1–6), D-95, D-54, D-19, D-35, D-62   New term/code/verb/format? no (GeometricConstraint and ferro.solver.* are in 05-naming; storing solved values in files comes with the first consumer)
  Scope (may touch): crates/ferro-solver/** (new), root Cargo.toml (workspace member), Cargo.lock, crates/ferro-core/src/algo/constraint_solver.rs (new: trait and Ferro types), algo/mod.rs (re-export), the Session field for the injected solver (bim-model reviews), docs/api/TREE.md via scripts/api_tree.py (qa-release reviews), docs/teams/core-geometry.md (Owns ferro-solver, lesson), third-party licence notice for ezpz (MIT; qa-release decides the file)
  Must not touch: ferro-kernel, model/** beyond the Session field, ops/**, ferro-app
  Inputs from: spikes/ezpz-eval (cases, checker, fuzz generator), docs/review/ezpz-spike.md
  Outputs to: families (family editor, M7-7.3.15), bim-model (sketches, M7-7.7.5) in later leaves
  Acceptance: see accept line
  Tests: basic, degenerate, tolerance edge as listed in accept
  Stable strings added: none (the ferro.solver.* codes are reserved by ADR 0026; first use here)
  ```

## M6-20 Business foundations (ADR 0036, D-105; written as ADR 0010 / D-81 on `main`, renumbered 2026-12-01; §1 superseded by ADR 0032)

- [~] **M6-20 Open core, services seam and marketplace clients** @lead
  - [x] M6-20.1 ADR 0036 (was 0010), service contract `docs/services/README.md`, CLA draft + `CLA` check (`scripts/cla_check.py`, `.github/workflows/cla.yml`), trademark draft, secrets lint @lead
    - accept: `python3 scripts/cla_check.py` passes for a maintainer and for a description with the CLA line, fails otherwise; `python3 scripts/lint.py` flags a `vnp_HashSecret = "<16+ chars>"` line
  - [x] M6-20.2 Service configuration (`services.json`, `FERRO_SERVICES_URL`, offline mode) and a small HTTP client with the `ferro.service.*` codes · branch `m6/services` @agent-services
    - accept: `cargo test -p ferro-services config http` (TLS rule: `http://` only for localhost; disabled / empty / broken `services.json` = offline; the env URL never re-enables) and `cargo test -p ferro-services --test e2e offline_mode_makes_no_network_attempt` (a live mock at the env URL + `enabled: false`: every call gives `ferro.service.offline`, the mock counts 0 requests) and `unreachable_server_is_unavailable` ✓ verified @lead (screen against ferro-services-mock: File > Sign in shows FERR-0123 and "never asks for your password", account "Mock User"; Marketplace lists free + paid; free install shows the install screen and lands in the Plugins menu; Buy → checkout URL → fake pay → "is yours", Install; "Paid hello" without "(Buy)" runs)
  - [x] M6-20.3 Account sign-in by device flow (RFC 8628), token storage, sign out; app "Sign in" UI · branch `m6/services` @agent-services
    - accept: `cargo test -p ferro-services account` (tokens never in `Debug`; `account.json` 0600) and the e2e tests `sign_in_browse_install_buy_refresh_and_run_the_paid_plugin` (slow_down, pending twice, signed in; refresh after an expired access token; revoke) and `cancelled_sign_in_stops_polling`; `cargo test -p ferro-app account` (no token in the session log or status line; no app source reads token text); in the app against the mock: File > Sign in… shows `FERR-0123` and opens the browser, then File shows `Account: Mock User…` and Sign out ✓ verified @lead (screen against ferro-services-mock: File > Sign in shows FERR-0123 and "never asks for your password", account "Mock User"; Marketplace lists free + paid; free install shows the install screen and lands in the Plugins menu; Buy → checkout URL → fake pay → "is yours", Install; "Paid hello" without "(Buy)" runs)
  - [x] M6-20.4 Licence tokens (Ed25519, key list with `kid`, grace period) and `Entitlements`; activation codes · branch `m6/services` @agent-services
    - accept: `cargo test -p ferro-services license` (tampered, other key, bad `v`, unknown `kid`: `ferro.license.invalid`; exp + 1 s: grace with 13 days left; exp + 14 days: still works; one second later: `ferro.license.expired`; DEVELOPMENT key only for localhost; cache merge) and e2e `tampered_and_expired_mock_tokens`; activation code `FERRO-TEST-CODE` gives `cloud.sync` ✓ verified @lead (screen against ferro-services-mock: File > Sign in shows FERR-0123 and "never asks for your password", account "Mock User"; Marketplace lists free + paid; free install shows the install screen and lands in the Plugins menu; Buy → checkout URL → fake pay → "is yours", Install; "Paid hello" without "(Buy)" runs)
  - [x] M6-20.5 Marketplace client: catalog, listing view, install with sha256 check, Buy (checkout URL + order polling); plugin manifest `publisher` / `price` / `entitlement`; paid plugin commands show Buy without the entitlement · branch `m6/services` @agent-services
    - accept: `cargo test -p ferro-services market`, e2e `wrong_sha256_is_refused_and_nothing_is_installed`, `cargo test -p ferro-mcp marketplace_fields_parse_and_paid_commands_need_their_entitlement`; e2e: the paid plugin installed without its licence gives `ferro.license.missing`, and after the fake payment and the licence refresh it runs (`mock-paid ok`); in the app: Plugins > Marketplace… lists both mock plugins, Install opens the install screen, Buy opens the fake payment page, then the paid command loses "(Buy)" ✓ verified @lead (screen against ferro-services-mock: File > Sign in shows FERR-0123 and "never asks for your password", account "Mock User"; Marketplace lists free + paid; free install shows the install screen and lands in the Plugins menu; Buy → checkout URL → fake pay → "is yours", Install; "Paid hello" without "(Buy)" runs)
  - [x] M6-20.6 A mock services server for tests and local development (open, fake payments) implementing the contract · branch `m6/services` @agent-services
    - accept: `cargo test -p ferro-services --test e2e` (7 tests); `cargo run -p ferro-services --bin ferro-services-mock` prints the `FERRO_SERVICES_URL` / `FERRO_DEV_LICENSE_KEY` line and listens on 127.0.0.1 only ✓ verified @lead (screen against ferro-services-mock: File > Sign in shows FERR-0123 and "never asks for your password", account "Mock User"; Marketplace lists free + paid; free install shows the install screen and lands in the Plugins menu; Buy → checkout URL → fake pay → "is yours", Install; "Paid hello" without "(Buy)" runs)
  - [ ] M6-20.7 Closed repository for the official services (VNPay checkout + IPN, ledger, payouts, licence signing) — outside this repo, owner's decision

## M6 SketchUp parity, rest (on Foundation 2)

- [ ] M6-1 Reference lines and points (Tape guides), snapping to them (ADR 0003) · model and commands in M7-24.10.1, snapping in M7-24.10.2, Tape tool in M7-24.10
- [ ] M6-2 Dimensions (ADR 0003)
- [ ] M6-3 Paint individual faces
- [ ] M6-4 Components (Form types with instances, D-71)
- [ ] M6-5 Zoom window, Shift+Z
- [ ] M6-6 Section fill (cut faces filled)
- [ ] M6-7 Temporary dimensions on selection, type to change (Revit / SolidWorks Instant3D)
- [ ] M6-8 Type catalog as a table, CSV import / export (SolidWorks design tables)
- [ ] M6-9 Parameter formulas with units (SolidWorks equations, Revit family formulas)
- [ ] M6-10 Structural members: profile swept along a path, corner trims, cut list (SolidWorks weldments)
- [ ] M6-11 Catalog wizards: doors / windows by TCVN sizes, stairs by code (Hole Wizard idea)
- [ ] M6-12 Instant cost and carbon estimate from material assets × quantities
- [ ] M6-13 Tool property panels generated from the command schema (xCAD property pages)
- [ ] M6-14 drawing-tools: object tracking (SketchUp inference points; idea from `docs/review/chili3d-study.md` §1.1, behaviour only, Chili3D is AGPL): resting on a snap point for about 0.5 s acquires it (at most 4, oldest dropped; resting again releases it); each acquired point casts rays along X / Y / Z and the inferred parallel / perpendicular; snaps at ray ∩ ray, ray ∩ edge, ray ∩ face; dashed rays in axis colours with a distance label; near-miss hint (nearest candidate outside 10 px shown, not snapped); a hovered arc's centre stays snappable until the tool ends; acquired points are cleared on Esc and when the tool ends · verify: qa-release
  - accept: `cargo test -p ferro-snap tracking` passes (acquire / release / oldest dropped; ray ∩ ray; ray ∩ edge; ray ∩ face; view almost edge-on to the draw plane; 5 km from the origin; occluded points never acquired; snap query with 4 tracked points < 2 ms in release); `scripts/ui-run qa/ui/object_tracking.json` (qa-release writes the script) shows a rectangle corner placed in line with two acquired corners and its screenshots; `docs/tools/README.md` Snap bullet no longer lists "hover tracking" as missing
  ```
  Task: M6-14 Object tracking   Team: drawing-tools   Owner: (claim)
  ADR / spec: D-60, ADR 0012 §3-4, docs/tools/README.md (Snap, Locks), docs/tools/curve-snaps.md   New term/code/verb/format? no (tracking snaps rank as directions; ray ∩ ray ranks as Intersection; if the D-60 order must change, stop and ask the coordinator for an ADR)
  Scope (may touch): crates/ferro-snap/**, crates/ferro-app/src/tools/** (dwell timer, acquired points per tool), docs/tools/README.md, docs/teams/drawing-tools.md (lesson)
  Must not touch: ui/viewport.rs drawing of the rays without viewport-render review; qa/ui/** (qa-release writes the script)
  Inputs from: none
  Outputs to: qa-release: ui script and on-screen verify; viewport-render: dashed ray overlay review
  Acceptance: see accept line; scripts/ferro-check
  Tests: dwell just under / over the threshold; two rays parallel (no intersection); acquired point deleted by undo mid-tool; locks (Shift, arrows) still win over tracking
  Stable strings added: none
  ```

## M7 Workspace UI: Revit + SketchUp shell (ADR 0010)

- [x] **M7-1 Shell** @lead
  - [x] M7-1.1 Split `app.rs` into `ui/` modules; `egui_dock` with Viewport, Properties, Type, Project Browser, Materials, AI Console, Messages; saved layout, View → Panels / Reset layout @lead
    - accept: drag Properties to the left, restart → still left; Reset layout restores the right column
  - [x] M7-1.2 Ribbon with File button, tabs Architecture / Massing / Modify / View / Manage / AI / Plugins and contextual *Modify | <Category>* @lead
  - [x] M7-1.3 Tool Strip (SketchUp): modify tools always on, drawing tools only with a Form being edited or no selection @lead
- [x] **M7-2 Logo and Start screen** @lead @agent-workspace-ui · branch `m7/workspace-ui`
  - [x] M7-2.1 Vector logo (`logo.rs`): window icon, ribbon, About, `packaging/Ferro.icns` (F-01 block with 26, ADR 0011) @lead
    - accept: `cargo test -p ferro-app logo` passes; the app window / Dock shows the green tile with the F-01 block and 26; `brand/make_icons.sh` leaves `git status` clean
  - [x] M7-2.2 Start screen: project templates, Open, recent projects; File → Home @agent-workspace-ui
    - note: no Windows `.ico` / Linux PNG yet; a template leaves one undo step
  - [x] M7-2.3 Theme (ADR 0011): `brand/tokens.json`, `ferro-app/src/theme`, egui visuals for light and dark, accent in ribbon / Tool Strip / icons; light mode by default @lead
    - accept: `cargo test -p ferro-app theme` passes (tokens equal, contrast ≥ 4.5); with macOS in dark mode the app still opens light
- [x] **M7-3 View Cube and orbit style** @agent-workspace-ui · branch `m7/workspace-ui`
  - [x] M7-3.1 Clickable faces / edges / corners with animation, home @agent-workspace-ui
  - [x] M7-3.2 `OrbitStyle` revit / sketchup and Perspective / Parallel from the cube's menu, saved @agent-workspace-ui
    - note: orbit style and Home are saved; Perspective / Parallel is camera state, not saved
- [x] **M7-4 Edit handles** (ArchiCAD pet palette) @agent-workspace-ui · branch `m7/workspace-ui`
  - [x] M7-4.1 Handle button + radial menu: Move, Copy, Rotate, Delete, Pin, category commands @agent-workspace-ui
    - note: Mirror enabled by M7-7.1; text bold / italic / case wait for a text element
  - [x] M7-4.2 Drag grips: wall ends, floor vertices / edge midpoints (add point), Form box faces, with live preview; one command on release @agent-workspace-ui
- [x] **M7-5 Type editing**: double-click → Form editing or type editing (Type panel with all types and counts, highlight instances, ghost the rest, banner) @agent-workspace-ui · branch `m7/workspace-ui`
  - note: Apply layers / Rename / Properties layer thickness edit the type in place with `set_wall_type` / `set_floor_type` (ADR 0018, branch `m7/w1-type-edit`); door / window types become family types edited with `set_family_type` (ADR 0013, M7-7.3.5)
- [x] **M7-6 AI Console** dock panel (terminal style, history, inline tool calls / proposals) @agent-workspace-ui · branch `m7/workspace-ui`
  - note: `/agents` lists agents that called Ferro Link this session, not live connections; history not kept across restarts
- [~] **M7-7 Core follow-ups (need their own ADR)** · note: Mirror / Align done (M7-7.1, M7-7.2); ADRs 0012–0018 accepted in wave 1 · elements: ADR 0015 (waves A / B / C; groups deferred, D-71) @agent-integrator
  - [x] M7-7.1 `mirror_elements` command + MCP tool ([ADR 0017](../decisions/0017-mirror-and-align.md)) @agent-mirror-align · branch `m7/w1-mirror-align`
    - accept: `cargo test -p ferro-core mirror_align` (exterior side, doors, joins, floor winding, Form ids, copy, pins, 0.005 / 0.01 / 0.02 mm axis, 30°, 5 km), scenario suite covers `mirror_elements` (undo / redo, pins), corpus `mirror-align`; in the app select a wall with a door, `MM`, click an edge or two axis points (Ctrl copies): the ghost shows the mirrored wall with its exterior on the mirrored side and the door at the mirror image
    - [x] M7-7.1.1 `mirror_elements` on every ADR 0015 body (columns, beams, grids, reference planes, stairs, railings, rooms, separation lines, ceilings, roofs, family instances, annotations, model curves), mixed selections, `mirrored` sections (ADR 0017 §1.6) @agent-core-gaps · branch `m7/w3-core-gaps`
      - accept: `cargo test -p ferro-core mirror_body` (L column and C beam are exact mirror images, mirroring twice is identity, stair keeps climbing and its railing changes side, copied railing follows its copied stair, spiral stair, rooms keep their area, grids renamed on copy, reference plane across a horizontal plane, pins, mixed selection at 30° and 5 km)
  - [x] M7-7.2 `align_elements` command + MCP tool (ADR 0017) @agent-mirror-align · branch `m7/w1-mirror-align`
    - accept: `cargo test -p ferro-core mirror_align` (faces, plan edges, 30°, offset, not parallel, lock refused, pins, 0.005 / 0.01 / 0.02 mm, 5 km, door slides on its wall) and `cargo test -p ferro-tools mirror_and_align`; in the app `AL`, click a face of one box, then the parallel face of another: the second box moves onto the plane; a non-parallel target shows `not_parallel`
  - [~] M7-7.3 Loadable families, packaged family library, family editor ([ADR 0013](../decisions/0013-loadable-families.md)) @agent-families
    - [x] M7-7.3.1 ADR 0013 accepted; glossary (`FamilyInstance`, `FamilyHost`, label, type catalog, family document, flex test, Form type, family library, verbs `load` / `place`) and spec pointers in chapters 3 and 6 · branch `m7/w1-families` @agent-families
      - accept: `python3 scripts/lint.py` passes; D-register entry D-82 added at the wave 1 merge
    - [x] M7-7.3.2 Bodies `Family`, `FamilyType`, `FamilyInstance` in `model/family*.rs`; loadable-category check; `.fro` format bump with round trip (families + interop) · branch `m7/w2-families` @agent-families
      - accept: `cargo test -p ferro-core family` (bodies, category check) and `cargo test -p ferro-io --test roundtrip` pass with a family, two types and three instances
    - [x] M7-7.3.3 `regenerate_family`: parameters, formulas (grammar shared with M6-9), label tree from origin planes, extrusion / blend / revolve / sweep / fixed forms, voids, detail levels, stable face ids, `FamilyCache` · branch `m7/w2-families` @agent-families
      - accept: tests for each `ferro.family.*` regeneration code (cycle, unknown reference, invalid profile, empty form, out of range, units); a tolerance-edge extrusion; same inputs give identical bodies; a cache hit does not change the result
    - [x] M7-7.3.4 `.ffa` reader / writer in `ferro-io` (format 1, `unsupported_version`, `invalid_definition`, unknown keys ignored, materials and preview) · branch `m7/w2-families` @agent-families
      - accept: every `library/**/*.ffa` reads and writes back byte-identical; a file with `format_version` 99 fails with `ferro.family.unsupported_version`
    - [x] M7-7.3.5 Commands `load_family` (load / reload, keep / overwrite values, `as_name`), `create_family_type`, `set_family_type`, `get_family`; MCP tools (with `path` / `library` at the edge) and Python SDK · branch `m7/w2-families` @agent-families
      - accept: scenario test: reload with a changed `version` keeps instance uids and drops a removed parameter with `ferro.family.parameter_dropped`; a failing reload rolls back; `python3 scripts/lint.py` (tools.json in sync)
    - [x] M7-7.3.6 `place_family_instance` and `set_family_instance`: hosts `level`, `work_plane`, `face`, `wall`, `floor`, `ceiling`, `roof`; flips; host follow and host-delete rules; `host_required`, `wrong_host`, `host_lost` · branch `m7/w2-families` @agent-families
      - accept: tests per host kind: moving the host moves the instance; deleting a wall deletes its instances; deleting a face host orphans with a warning
    - [x] M7-7.3.7 Host cuts: `rectangle` on straight walls without a kernel (reusing `ferro.opening.*` codes), `forms` through the `Kernel` · branch `m7/w2-families` @agent-families
      - accept: a door family cuts its wall with no kernel injected; a floor-drain family cuts a floor with the kernel; overlap fails with `ferro.opening.overlap`
    - [ ] M7-7.3.8 Form types (D-71): `create_family` from Forms and Make unique; save as `.ffa` (closes M6-4)
      - accept: two Forms become one instance with the same body within `VERTEX_TOL`; Make unique then editing the copy leaves the other instances unchanged
    - [~] M7-7.3.9 Migration: built-in Basic Door / Basic Window (in core and in `library/`, a test keeps them equal); `create_opening` / `set_opening` as wrappers; `Opening` to `FamilyInstance` file migration @agent-families
          - wave 5 (2026-11-28): `create_opening` / `set_opening` wrappers → M7-20.3 (bim-model); `Opening` → `FamilyInstance` file migration → M7-20.4 (interop)
      - accept: every corpus model with openings loads, migrates and keeps bodies within `VERTEX_TOL`; `cargo test -p ferro-cli --test corpus` passes
      - note: done on `m7/w2-families`: built-in Basic Door / Basic Window in `library/standard/` compiled into ferro-core with `include_str!` (one source, test `built_in_families_equal_the_library_files`); a Basic Door instance cuts its wall with the volume of an `Opening` (`ferro-kernel/tests/family.rs`). Open: `create_opening` / `set_opening` wrappers and the `Opening` to `FamilyInstance` file migration (they touch push / pull, `set_wall`, mirror, Revit plan / import, IFC openings, the app and about 100 test references; needs the migration step to add elements, see the families report)
    - [ ] M7-7.3.10 IFC export: class per category, `IfcTypeObject` per type, `Pset_<Class>Common` / `Pset_FerroFamily`, fills and voids for host cuts
      - accept: export of a model with a door, a window and a chair passes the existing IFC export checks and has one `IfcDoorType` per door type
    - [ ] M7-7.3.11 Revit link: mapped families (`revit.family_name`), built families (M5-6.2 path), import of `FamilyInstance`s as matched or `fixed` families (`source: revit`)
      - accept: plan test: a mapped door duplicates the Revit type per Ferro type; an unmapped chair plans one family build with one type per Ferro type
    - [x] M7-7.3.12 Library loading: bundled resources + `~/.ferro/families/`, index, precedence, `list_library_families` · commit a75484f · branch `w5/families` @agent-families · ✓ verified @agent-ai-agents
      - accept: a user family with the same uid overrides the bundled one in `list_library_families`; a higher library `version` reports *Update available* and never reloads by itself
      - verify (2026-11-28, @agent-ai-agents): `cargo test -p ferro-io library` 12/12; result keys match docs/families/README; MCP tool + Python `list_library_families` added on `w5/ai-agents` (returns `{families, failures}`; 409eeb0, test on a scratch library in the follow-up commit) · tool ✓ verified @agent-families. Non-blocking notes for families: compiled-in entries are added first, so a bundled `.ffa` with a `preview` and the same uid never shows its preview (matters for M7-7.3.13.2 once previews ship); every scan rewrites `.index.json` even when nothing changed; sorting uses the `Debug` name of `Category`, not its stable name
    - [ ] M7-7.3.13 Library dock panel and placement tool (free grammar, Space rotate, typed angle, Tab single / along wall / array / two points, type on the fly) (app-ui + drawing-tools)
      - accept: in the app, pick the 900 x 2200 door, hover a wall, click: one `place_family_instance`; typing `1200` picks or creates the 1200-wide type; Esc leaves
      - [ ] M7-7.3.13.1 drawing-tools: family placement tool: free grammar, Space rotate, typed angle, Tab single / along wall / array / two points, type on the fly (`1200` picks or creates the 1200-wide type) (blocked: M7-7.3.12, M7-7.13.8) · verify: families
        - accept: in the app, pick the 900 × 2200 door, hover a wall, click: one `place_family_instance`; typing `1200` picks or creates the 1200-wide type; Esc leaves
      - [ ] M7-7.3.13.2 app-ui: Library dock panel (search, categories, previews, Update available) from `list_library_families`; clicking a family starts the placement tool (blocked: M7-7.3.12) · verify: qa-release
    - [ ] M7-7.3.14 Family document: `new_document {kind: family, template}`, `open_document` / `save_document` of `.ffa`, family editor commands (`set_family_settings`, `*_family_parameter`, `*_family_plane`, `*_family_form`), Load into Project
      - accept: open a family, change a label, Load into Project: all instances regenerate in one transaction; open then save without edits gives a byte-identical `.ffa`
    - [ ] M7-7.3.15 Family editor UX: named dashed planes, dimension to label / New parameter, EQ glyph, padlock binding, semantic push / pull of form faces, drag a plane to flex, parameters panel and type catalog table
      - accept: build a parametric table (width, depth, height) from the generic template without typing JSON; editing its type table changes the preview
    - [ ] M7-7.3.16 Flex test panel: every type and each `min` / `max`, table of pass / `Failure` code, sliders
      - accept: a family whose profile self-intersects at `Width = min` shows `ferro.family.invalid_profile` on that row
  - [~] M7-7.4 Free 3D drawing grammar in the tool contract (Tab methods, ✓ / double-click, auto-close, Planar mode, level and host inference): [ADR 0012](../decisions/0012-free-3d-drawing-grammar.md), [catalog](../catalog/revit-elements.md#free-3d-drawing-grammar) @agent-free3d · branch `m7/w3-free3d`
    - accept: on screen: Tab / Shift+Tab cycle the methods (Options Bar menu and prompt show the method); ✓ next to the last pick, double-click and empty Enter finish; 3 tilted picks show the translucent Planar plane; `[x,y,z]` before the first pick starts there
    - done: `tools.rs` split into `tools/` (`method.rs` engine, `elements.rs` method tables), `ferro_snap::{vcb, level_infer, draw_plane}` with unit tests, ↓ parallel / perpendicular lock, last method per tool in app settings, refusals shown in the preview; tests `method_tests` (31), `ux_free3d_tab_finish_button_and_double_click`, scenario `free_3d_pick_on_a_box_top_infers_its_plane_and_level`; ADR 0012 amendment; open: Shift on a face (rule 2), amend-after-commit, `WorkPlane` elements under rule 3, on-screen check by a non-author
    - [~] M7-7.4.1 Interactive tools for the wave-2 elements, each with the Revit-classic method and a free 3D one: Level, Column, Beam, Grid, Reference Plane, Roof, Ceiling, Stair, Railing, Room, Text, Dimension; Ribbon buttons, icons, shortcuts, tool briefs @agent-free3d · branch `m7/w3-free3d`
          - wave 5 (2026-11-28): code and `method_tests` present on `m7/wave5`; only the on-screen check is open → M7-20.1
      - accept: on screen: each Ribbon button starts its tool; each Tab method ends in its existing `create_*` command; `3000 *4` in Level adds 4 levels; a window over two crossing grid pairs places 4 columns
  - [ ] M7-7.5 Free 3D methods: walls and wall-hosted ([catalog](../catalog/revit-elements.md#walls-and-wall-hosted))
    - [~] M7-7.5.1 Basic wall: free 3D methods 2–7 (free vertical, 3-point, 2 diagonal points, loops, pick edges, pick face) · wave A · ADR 0015 §5 @agent-free3d · branch `m7/w3-free3d`
          - wave 5 (2026-11-28): code and `method_tests` present on `m7/wave5`; only the on-screen check is open → M7-20.1 (9 wall methods)
      - accept: on screen: each Tab method ends in one `create_wall` / `create_walls`; a top snapped to a level sets `top = level`
    - [~] M7-7.5.2 Door / window: 2-point and centred methods, window array `*n` · wave A · ADR 0015 §5 @agent-free3d · branch `m7/w3-free3d`
          - wave 5 (2026-11-28): code and `method_tests` present on `m7/wave5`; only the on-screen check is open → M7-20.1
      - accept: on screen: two points on a wall face give width × height; `*3` makes 3 windows in one transaction
    - [ ] M7-7.5.3 Curtain wall: curtain `WallType` kind, grid layout, `set_curtain_grid`, `set_mullions`, `set_curtain_panels`, embed; categories `curtain_panels`, `curtain_wall_mullions` · wave B · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcCurtainWall` aggregates `IfcPlate` / `IfcMember`
    - [ ] M7-7.5.4 Stacked wall (`WallType` kind stacked) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.5.5 Wall profile edit, slanted / tapered cross-section · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.5.6 Curtain system (`curtain_systems`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.5.7 Wall sweep / reveal (`wall_sweeps`, `wall_reveals`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.5.8 Wall opening (`wall_openings`, `OpeningKind` `wall_rect`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcOpeningElement` voids the wall
  - [ ] M7-7.6 Free 3D methods: floors, ceilings, roofs, openings ([catalog](../catalog/revit-elements.md#floors-ceilings-roofs-openings))
    - [x] M7-7.6.1 Floor: free 3D methods and slope (`create_floor` / `set_floor` `slope`) · wave A · ADR 0015 §5 @agent-envelope
      - accept: 3 points at different Z give a floor sloped through them (`ferro.floor.slope_edge` on a bad edge); Revit gets `Floor.Create` with slope
      - done (core): `Slope` on floors, `Slope::through` (3D outline → slope, `ferro.floor.slope_edge` without a horizontal edge), Revit `floor` op `slope`; the free 3D floor tool that calls it is WP1
    - [x] M7-7.6.2 Ceiling (`create_ceiling`, `set_ceiling`, `create_ceiling_type`) · wave A · ADR 0015 §5 @agent-envelope
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; on screen: click in a room, `h=2700` ✓ → ceiling
      - done: core, MCP, Python, format 8, IFC `IfcCovering` `CEILING`, Revit `ceiling` op, corpus `envelope`; on screen: palette entry "Ceiling (2700)" (inside the level's walls); click-in-room method is WP1
    - [x] M7-7.6.3 Roof by footprint (`create_roof`, `set_roof`, `create_roof_type`; walls `attach`) · wave A · ADR 0015 §5 @agent-envelope
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; on screen: pick walls, `o=600 s=30°` ✓ → hip roof, Tab → gable; IFC `IfcRoof`
      - done: core (convex footprints; concave → `ferro.roof.concave_footprint` until a straight skeleton), walls `attach` (top follows the underside), MCP, Python, format 8, IFC `IfcRoof` + one `IfcSlab` `ROOF` per plane, Revit `footprint_roof` op and wall `attach_top_uid`, corpus `envelope`; on screen: palette entry "Roof (hip, 30°)" over the level's walls, `set_roof` `edges` turns hip ↔ gable; pick-walls method and Tab presets are WP1; add-in handlers are interop
    - [x] M7-7.6.4 Roof by extrusion (`RoofShape` extrusion) · wave A · ADR 0015 §5 @agent-envelope
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
      - done: `RoofShape::Extrusion` (open polyline profile in a vertical plane), IFC parts per segment, Revit `extrusion_roof` op, palette entry "Roof by extrusion (gable)"; curved profiles wait for ADR 0014 curve chains
    - [ ] M7-7.6.5 Slab edge (`slab_edges`) · wave B · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.6.6 Shaft opening (`shaft_openings`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; one shaft cuts every floor in its level range
    - [ ] M7-7.6.7 Floor / roof / ceiling / dormer openings (`floor_openings`, `roof_openings`, `ceiling_openings`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.6.8 Roof by face · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.6.9 Roof soffit / fascia / gutter · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
  - [ ] M7-7.7 Free 3D methods: circulation, loadable categories and spatial ([catalog](../catalog/revit-elements.md#circulation))
    - [x] M7-7.7.1 Stair by component (`create_stair`, `set_stair`, `create_stair_type`; runs, landings, supports as sub-parts) · wave A · ADR 0015 §5 @bim-model-wp6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; on screen: bottom then top click in 3D gives the riser count from ΔZ, `n=18` overrides; IFC `IfcStair` aggregates flights and landings
      - note: core, MCP, SDK, file, IFC (flights, landings, stringers aggregated), corpus `circulation`, palette entry done (branch `m7/w2-circulation`); the 3D drawing methods are WP1; Revit gets a DirectShape until the add-in can open a `StairsEditScope` outside its transaction
    - [x] M7-7.7.2 Railing (`create_railing`, `set_railing`, `create_railing_type`; hosted by stair / ramp / floor) · wave A · ADR 0015 §5 @bim-model-wp6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; a railing on a stair follows it after `set_stair`
      - note: hosted by stairs and floors (ramps when they exist, wave B); top rail is the core faceted sweep `algo::sweep_along_rail` (ADR 0014 §6.2); Revit DirectShape as for stairs; drawing methods are WP1
    - [x] M7-7.7.3 Room and room separation lines (`create_room`, `set_room`, `create_room_separation_lines`; derived bounds) · wave A · ADR 0015 §5 @bim-model-wp6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; moving a wall updates the room area; an open region warns `ferro.room.not_enclosed`
      - note: native Revit `NewRoom` / `NewRoomBoundaryLines` ops; IFC `IfcSpace` with derived `IfcRelSpaceBoundary`; drawing methods (click in region, place all) are WP1
    - [ ] M7-7.7.4 Ramp (`create_ramp`, `set_ramp`, `create_ramp_type`; Revit DirectShape) · wave B · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.7.5 Stair by sketch (run `sketch`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.7.6 Area and area boundary lines · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.7.7 Space (MEP) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.7.8 Loadable categories: casework, plumbing, equipment, entourage… (ADR 0015 §2 wave C rows; placement by ADR 0013) · wave C · ADR 0015 §5
      - accept: `Category::ALL` has them with Revit / IFC mapping tests; one library family of each places on its host
  - [ ] M7-7.8 Free 3D methods: structure ([catalog](../catalog/revit-elements.md#structure))
    - [x] M7-7.8.1 Profile types (`ProfileShape`: rectangle, circle, I, L, T, C, box, pipe, custom), shared by columns, beams, footings · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
      - accept: generator tests per shape incl. degenerate (zero flange) and tolerance edges
    - [~] M7-7.8.2 Architectural column (`create_column`, `set_column`, `create_column_type`) · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
          - wave 5 (2026-11-28): drawing methods and Ribbon done in M7-7.4.1; on-screen check → M7-20.1
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; on screen: click → base level, top next level; a window over grids places one per intersection
      - note: WP4 done: core (`Column`, `ColumnType`, `ProfileShape`), scenario / undo / pin tests, MCP + Python, file format 8, IFC `IfcColumn`, Revit (direct shape of `OST_Columns`), Properties rows, palette entry, corpus `structure.json` passes `ferro-cli check`; open: drawing methods (click → base / next level, window over grids), ribbon button, tool brief (drawing-tools / app-ui)
    - [~] M7-7.8.3 Structural column incl. slanted (category `structural_columns`) · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
          - wave 5 (2026-11-28): interactive tool → M7-20.1; Revit `StructuralType.Column` stays open (needs add-in profile families, .NET)
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcColumn`; Revit `StructuralType.Column`
      - note: WP4 done: `category: structural_columns`, slant (`ferro.column.slant_too_flat`), IFC `IfcColumn` `.COLUMN.`; open: Revit `NewFamilyInstance(..., StructuralType.Column)` needs the add-in's profile families (sent as a direct shape of `OST_StructuralColumns` until then), drawing methods
    - [~] M7-7.8.4 Beam (`create_beam`, `set_beam`, `create_beam_type`; category `structural_framing`) · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
          - wave 5 (2026-11-28): drawing methods done in M7-7.4.1, on-screen check → M7-20.1; Revit `StructuralType.Beam` stays open (add-in profile families)
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; two 3D points give a sloped beam; its ends `connect` to columns
      - note: WP4 done: core, sloped beams from two 3D points, ends `connect` to columns (test), IFC `IfcBeam` `.BEAM.` + `Qto_BeamBaseQuantities`, Revit direct shape of `OST_StructuralFraming`; open: `NewFamilyInstance(curve, ..., StructuralType.Beam)` (add-in profile families), drawing methods, ribbon, tool brief
    - [~] M7-7.8.5 Isolated foundation (`create_foundation` kind isolated; category `structural_foundation`) · wave B · ADR 0015 §5 @agent-core-gaps · branch `m7/w3-core-gaps`
          - wave 5 (2026-11-28): Ribbon entry is still default placement (`Create`); drawing methods → M7-20.6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcFooting` `PAD_FOOTING`
      - note: WP4 added category `structural_foundation` (ADR 0015 §2, `IfcFooting`); bodies, `FoundationKind` and commands remain
      - note (wave 3): core `Foundation` / `FoundationType` (ADR 0015 amendment), `create_foundation_type`, `set_foundation_type`, `create_foundation`, `set_foundation`, scenario / pin / undo tests (`cargo test -p ferro-core foundation`), MCP + SDK, format 9, IFC `IfcFooting` `.PAD_FOOTING.` (`ferro-io foundations_export_as_footings_and_base_slabs`), Revit direct shape, Properties rows, palette entry, corpus `foundations.json`; open: `attach` row to a column base, drawing methods (click under column, window over columns, at grids), ribbon button, native Revit footing family
    - [~] M7-7.8.6 Wall foundation (kind wall, hosted by its wall) · wave B · ADR 0015 §5 @agent-core-gaps · branch `m7/w3-core-gaps`
          - wave 5 (2026-11-28): Ribbon entry is still default placement (`Create`); drawing methods → M7-20.6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; moving the wall moves its foundation
      - note (wave 3): done in core with bearing (`width`) and retaining (`heel` / `toe`) types on straight, arc and NURBS walls; `wall_foundation_follows_its_wall_and_goes_with_it` (moving the wall moves it, deleting the wall deletes it); IFC `.STRIP_FOOTING.`; palette entry; open: pick-walls drawing method, ribbon, Revit `WallFoundation.Create`
    - [~] M7-7.8.7 Foundation slab (kind slab) · wave B · ADR 0015 §5 @agent-core-gaps · branch `m7/w3-core-gaps`
          - wave 5 (2026-11-28): Ribbon entry is still default placement (`Create`); drawing methods → M7-20.6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcSlab` `BASESLAB`
      - note (wave 3): done in core (outline, holes, layers, offset), IFC `.BASESLAB.`, palette entry; open: floor-sketch drawing method, ribbon, Revit `Floor.Create` with a foundation slab type
    - [ ] M7-7.8.8 Brace (`BeamUsage` brace) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; IFC `IfcMember` `BRACE`
    - [ ] M7-7.8.9 Beam system (`structural_beam_systems`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.8.10 Truss (`structural_trusses`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
  - [ ] M7-7.9 Free 3D methods: site ([catalog](../catalog/revit-elements.md#site))
    - [ ] M7-7.9.1 Toposolid (`create_toposolid`, `set_toposolid`, `create_toposolid_type`) · wave B · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; points keep their Z; IFC `IfcGeographicElement` `TERRAIN`
    - [ ] M7-7.9.2 Project base and survey point (`set_site_location` extended) · wave B · ADR 0015 §5
      - accept: IFC `IfcMapConversion` and Revit `ProjectLocation` round-trip tests
    - [ ] M7-7.9.3 Site / parking / planting categories and components (needs ADR 0013 placement) · wave B · ADR 0015 §5
      - accept: `site`, `parking`, `planting` in `Category::ALL`; a tree placed on a toposolid drapes to its surface
    - [ ] M7-7.9.4 Toposolid subdivision and excavation · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.9.5 Property line (`property_lines`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.9.6 Roads / hardscape (`roads`, `hardscape`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.9.7 Legacy topography and building pad imported as toposolid · wave C · ADR 0015 §5
      - accept: Revit and IFC import tests
  - [ ] M7-7.10 Free 3D methods: datums, annotation, massing and generic ([catalog](../catalog/revit-elements.md#datums-and-annotation))
    - [~] M7-7.10.1 Level: free 3D methods (click Z, typed, offset `*n`, pick face) · wave A · ADR 0015 §5 @agent-free3d · branch `m7/w3-free3d`
          - wave 5 (2026-11-28): code and `method_tests` present on `m7/wave5`; only the on-screen check is open → M7-20.1
      - accept: on screen: each Tab method ends in one `create_level`; `+3000 *4` makes 4 levels
    - [~] M7-7.10.2 Grid (`create_grid`, `set_grid`) · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
          - wave 5 (2026-11-28): drawing methods done (M7-7.4.1); viewport drawing check → M7-20.2
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; auto names 1, 2, 3 / A, B, C; a duplicate name fails `ferro.grid.name_taken`; IFC `IfcGrid`
      - note: WP4 done: core (`Grid`, chains and arcs, `GridExtent`), auto names, `ferro.grid.name_taken`, copies renamed, IFC `IfcGrid` + `IfcGridAxis`, Revit `grid` op + add-in handler (not compiled here: no .NET), corpus; open: drawing methods, ribbon, grid drawing in the viewport
    - [~] M7-7.10.3 Reference plane (`create_reference_plane`, `set_reference_plane`) · wave A · ADR 0015 §5 @agent-wp4 · branch `m7/w2-structure`
          - wave 5 (2026-11-28): drawing methods done (M7-7.4.1); viewport drawing → M7-20.2; tools snap to it → M7-20.6
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`; 3 points give a 3D plane; tools snap to it
      - note: WP4 done: core, 3 points give a 3D plane (test), not exported to IFC, Revit `reference_plane` op + add-in handler (not compiled here); open: tools snap to it (ferro-snap / drawing-tools), viewport drawing, ribbon
    - [ ] M7-7.10.4 Annotation elements: tracked under M7-7.13 (ADR 0016) · wave A–C
      - accept: every M7-7.13 leaf is done
    - [ ] M7-7.10.5 Masses (`masses`); `Forms` export to Revit as `OST_GenericModel` · wave C · ADR 0015 §5
      - accept: Revit plan tests for both mappings; release note
    - [ ] M7-7.10.6 Model line: tracked under M7-7.11.6 (`ModelCurve`, category `model_lines`, ADR 0014 §4)
      - accept: M7-7.11.6 is done
    - [ ] M7-7.10.7 Mass floor (`mass_floors`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.10.8 Model text: deferred (ADR 0016 §3.6, needs glyph outlines in core); names `create_model_text` / `set_model_text` reserved
      - accept: a model-text ADR is accepted before any code
    - [ ] M7-7.10.9 Adaptive component (needs an ADR 0013 amendment for adaptive points first) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
    - [ ] M7-7.10.10 Assemblies and parts (`assemblies`, `parts`) · wave C · ADR 0015 §5
      - accept: element recipe ([bim-model](../teams/bim-model.md#element-recipe)) done; `scripts/ferro-check` green; corpus script passes `ferro-cli check`
  - [ ] M7-7.11 Rhino P0 curve tools ([ADR 0014](../decisions/0014-curves-nurbs-and-curve-tools.md), [catalog](../catalog/rhino-curves.md))
    - [x] M7-7.11.1 `NurbsCurve` + `Curve::Nurbs` (tag `nurbs`), full D-09 interface for every variant (`tangent_at`, `derivatives_at`, `curvature_at`, `closest_param`, `split_at`, `bounding_box`, `to_nurbs`); `Curve` loses `Copy` across the workspace · core-geometry @agent-wp2-curves · branch `m7/w2-curves`
      - accept: `cargo test -p ferro-core geom::nurbs` passes, incl. a circle as rational NURBS equal to `Arc` within `VERTEX_TOL` at 0° / 30° / 45° and 5 km out, `ferro.geom.invalid_nurbs` for bad knots / weights / count, split → joined halves equal the curve; wasm32 build passes
      - note: `Curve` lost `Copy` in WP0 (branch `m7/wave1`); the `Nurbs` variant and the D-09 interface landed in WP2 (branch `m7/w2-curves`)
    - [x] M7-7.11.2 `CurveChain`, non-planar `CurveLoop`, `TessellationSpec` (display / facet presets); line / arc facets unchanged · core-geometry (blocked: M7-7.11.1) @agent-wp2-curves · branch `m7/w2-curves`
      - accept: corpus freeze fingerprint unchanged; a degree-3 NURBS facets with chord ≤ 0.1 mm (facet) and ≤ 0.5 mm (display) checked at segment midpoints
    - [x] M7-7.11.3 `algo::{interpolate, construct, divide}`: InterpCrv, control-point curve, handle curve, arc / circle variants, helix, `param_at_length` · core-geometry (blocked: M7-7.11.1) @agent-wp2-curves · branch `m7/w2-curves`
      - accept: interpolated curve passes through every input point within `VERTEX_TOL`; TTR circle tangent to both inputs within `ANGLE_TOL`; collinear / coincident inputs return a `GeomError`, never panic
    - [x] M7-7.11.4 `algo::{intersect, split, trim, extend, merge}` for curves · core-geometry (blocked: M7-7.11.1) @agent-wp2-curves · branch `m7/w2-curves`
      - accept: NURBS × NURBS intersections match solidcore within `VERTEX_TOL` in a `ferro-kernel` oracle test; tangent and overlapping cases return the documented enum variants
    - [x] M7-7.11.5 `algo::{fillet, chamfer, blend, offset, rebuild}` incl. `simplify_curve`, `fit_tol`, `ferro.geom.{fit_failed, no_intersection, fillet_too_large}` (reuses `not_planar`) · core-geometry (blocked: M7-7.11.4) @agent-wp2-curves · branch `m7/w2-curves`
      - accept: fillet arc tangent to both curves within `ANGLE_TOL`; G2 blend has matching curvature at both ends (relative 1e-6); NURBS offset deviates ≤ `fit_tol` from the true offset at 200 samples; too-large radius → `ferro.geom.fillet_too_large`
    - [x] M7-7.11.6 `ModelCurve` element (category `ModelLines` / `model_lines`, kind `model_curve`), `host` to a Form while editing; commands + MCP tools `create_model_curve`, `set_model_curve`; next format version with a no-op migration · bim-model, interop (blocked: M7-7.11.2) @agent-core-gaps · branch `m7/w3-core-gaps`
      - accept: `ferro-cli run` of a script creating an interpolated curve, save, reopen → identical curve; `ferro-cli check` clean; a v7 file loads unchanged
      - note (WP8): done for lines, arcs and degree-1 polylines (element, commands, MCP tools, SDK, format 8, IFC skip; `ferro-cli run` + `check` clean on such a script; v7 loads unchanged). Interpolated / control-point curves of degree ≥ 2 fail `ferro.model.nurbs_unsupported` until M7-7.11.1; the chain is stored as `curves` until `CurveChain` (M7-7.11.2)
      - note (wave 3, @agent-core-gaps, branch `m7/w3-core-gaps`): NURBS input done: `through_points` / `control_points` of degree ≥ 2 give one NURBS curve (closed control points: periodic, `algo::closed_curve_from_control_points`); `ferro.model.nurbs_unsupported` retired; tests `curve_edit_tests::interpolated_and_control_point_curves_are_nurbs`, `nurbs_input_tolerance_edges`; corpus `curve-edits.json` (interpolated curves saved, reopened and fingerprinted, `ferro-cli check` clean)
    - [x] M7-7.11.7 Curve edit commands + MCP tools `split_curves`, `trim_curves`, `extend_curves`, `merge_curves`, `fillet_curves`, `chamfer_curves`, `blend_curves`, `offset_curves`, `rebuild_curves`, `divide_curves`; Python SDK regenerated · bim-model, ai-agents (blocked: M7-7.11.5, M7-7.11.6) @agent-core-gaps · branch `m7/w3-core-gaps`
      - accept: each command has a scenario test and undo restores the document byte-equal; `python3 scripts/gen_python.py --check` passes
      - note: done on `m7/w3-core-gaps` @agent-core-gaps: `ops::curve_edit_commands`, `algo::merge_chains`, MCP schemas, SDK; `cargo test -p ferro-core curve_edit` (each command: basic, failures, 0.005 / 0.01 / 0.02 mm, 0°, 30° and 5 km, undo / redo byte-equal), scenario valid calls
    - [x] M7-7.11.8 Scene draws model curves at the display preset; selection / hover on curves · viewport-render (blocked: M7-7.11.6) @agent-w4-curve-tools · branch `m7/w4-curve-tools`
      - accept: a 50 m radius NURBS arc shows no visible facet at default zoom; 1 000 model curves keep the D-62 frame budget
      - note: `ferro-scene` records with edges only (`a_model_curve_is_drawn_as_edges_at_the_display_preset`: every segment of a 50 m arc within 0.5 mm; `deleting_or_editing_a_model_curve_updates_its_record`); hover highlight in the idle selection, window selection, grips on vertices / NURBS control points (`set_model_curve`). Budget: frames reuse meshes; a full build of 1 000 curves takes 260 ms in release, almost all NURBS display tessellation in core (0.25 ms per curve, `benchmark_one_thousand_model_curves`) — open for core-geometry
    - [x] M7-7.11.9 Snaps on curves: `Intersection` (incl. apparent), `Center`, `Quadrant`, `Knot`, `Tangent`, `Perpendicular` foot; End / Mid / OnEdge on NURBS · drawing-tools (blocked: M7-7.11.4) @agent-w4-curve-tools · branch `m7/w4-curve-tools`
      - accept: `cargo test -p ferro-snap` covers each kind on line, arc and NURBS; snap query on 1 000 curves < 2 ms in release
      - note: `ferro-snap` `curves.rs`, `tests/curve_scenarios.rs`; 0.54 ms per query on 1 000 curves (`benchmark_snap_on_one_thousand_curves`); rank in `docs/tools/curve-snaps.md`
    - [x] M7-7.11.10 Spline tool (Tab: interpolated / control points / handles / helix), Line → Polyline with arc mode, Arc and Circle Tab variants; `docs/tools/spline.md` · drawing-tools (blocked: M7-7.11.3, M7-7.11.6, M7-7.4) @agent-w4-curve-tools · branch `m7/w4-curve-tools`
      - accept: in the app, click 4 points in 3D, double-click → one `create_model_curve` in the journal; `d=5` during drawing gives degree 5; Tab keeps the picked points
      - note: @agent-w4-curve-tools · branch `m7/w4-curve-tools`: Model Line tool (`model_curve.*` methods: line, 3 arcs, 2 circles, interpolated, control points), `docs/tools/spline.md`; headless tests `four_points_in_3d_and_a_double_click_make_one_model_curve`, `typed_degree_gives_a_degree_five_curve_through_the_points`, `tab_keeps_the_picked_points`. Open: handle curve, helix, arc mode inside the polyline. On-screen check pending: the app ran on a file with model curves without error, but the display was black during the wave, so no screenshot
    - [x] M7-7.11.11 Curve edit tools: Trim, Split, Extend, Merge, Fillet, Chamfer, Blend, Offset (live drag + VCB), Rebuild; `docs/tools/curve-edit.md` · drawing-tools (blocked: M7-7.11.7) @agent-w4-curve-tools · branch `m7/w4-curve-tools`
      - accept: fillet two crossing model curves by dragging, type `500` → radius 500 mm, one undo step
      - note: @agent-w4-curve-tools · branch `m7/w4-curve-tools`: ten pick tools with Options Bar values (Divide too), `docs/tools/curve-edit.md`; `fillet_two_crossing_lines_with_a_typed_radius_in_one_step` and the other `tools::curves::tests`
    - [ ] M7-7.11.12 Control-point editing (edit points default, control points on Tab, insert / remove) and the Gumball (move / rotate / scale + VCB) · drawing-tools, app-ui (blocked: M7-7.11.6)
      - accept: drag a control point → one `set_model_curve` on release; Gumball rotate with typed `30` rotates the selection 30°
    - [ ] M7-7.11.13 Walls on NURBS location curves (offset body, exact length); `drive` relationship from a `ModelCurve`, `ferro.model.drive_removed` · bim-model (blocked: M7-7.11.5, M7-7.11.6)
      - accept: edit the driving curve → the wall regenerates in the same transaction; delete the curve → the wall stays; `Wall Length` equals the curve length within `VERTEX_TOL`
      - note (WP8): the `drive` relationship is done for line / arc model curves (`ferro.model.drive_removed`, `ferro.model.drive_unsupported`, pins); walls on NURBS location curves wait for M7-7.11.1 / M7-7.11.5
      - note (wave 3, @agent-core-gaps): walls on horizontal open NURBS location curves generate (offset faces within 0.01 mm, exact length) and follow a driving NURBS model curve; a tilted curve warns `ferro.model.drive_unsupported`, a closed NURBS wall fails `ferro.algo.unsupported`; test `a_horizontal_nurbs_curve_drives_a_wall_with_its_exact_length`. Open: openings in NURBS walls (as in arc walls), wall joins at NURBS ends, Revit / IFC export (M7-7.11.15)
    - [ ] M7-7.11.14 Curve analysis: live length in the status bar, Tape radius / curvature / distance to curve, gap `Failure` in region tools · drawing-tools, app-ui (blocked: M7-7.11.8)
      - accept: a region with a 0.5 mm gap shows a `Failure` naming the gap, never a silent close
    - [ ] M7-7.11.15 Interop: IFC `IfcBSplineCurveWithKnots` / rational; Revit `NurbSpline` for model curves, NURBS walls as joined arc walls within 1 mm with `ferro.revit.curve_approximated` · interop (blocked: M7-7.11.13)
      - accept: IFC export of a spline model curve validates; Revit plan of a spline wall lists arc walls whose max deviation ≤ 1 mm
    - [x] M7-7.11.16 Kernel phase 2: `sweep_profile_rail` (Roadlike), `pipe_rail`, `revolve_profile`, `loft_profiles`, `extrude_curve` on `Kernel`, faceted result with lineage; until then a core faceted sweep for rails · kernel (blocked: M7-7.11.2) @agent-kernel
      - accept: `cargo test -p ferro-kernel sweep` passes: a handrail swept on a helix is a valid solid within facet tolerance; without a kernel the call fails `ferro.kernel.unavailable`
    - note: phase 3 (exact curve edges and NURBS faces in `Body`) needs its own ADR amending D-39; railings / beams on rails wait for ADR 0015's elements
  - [ ] M7-7.12 Packaged starter family library (blocked: M7-7.3) ([plan](../families/README.md), ADR 0013 §12)
    - [ ] M7-7.12.1 `library/` layout, `pack.json` (CC0-1.0), index script, packaging copies it into app resources (blocked: M7-7.3.4)
      - accept: the index script regenerates `library/index.json` with no diff; the packaged app lists the bundled packs
    - [ ] M7-7.12.2 Family templates: generic level / face / work plane / wall, door, window, furniture, casework, plumbing fixture, column, structural framing (blocked: M7-7.3.14)
      - accept: File > New > Family offers each template and each passes flex all
    - [ ] M7-7.12.3 Doors starter set with types per the plan; sizes checked against the cited TCVN (blocked: M7-7.3.7)
      - accept: every door family places in a wall, cuts it and passes flex all
    - [ ] M7-7.12.4 Windows starter set (sill via `ferro.family.offset`; skylight waits for roof hosts) (blocked: M7-7.3.7)
      - accept: as M7-7.12.3, and the default sill is 900
    - [ ] M7-7.12.5 Furniture starter set (blocked: M7-7.3.6)
      - accept: every furniture family places on a floor face at the inferred level and passes flex all
    - [ ] M7-7.12.6 Casework starter set (blocked: ADR 0015 category)
      - accept: base cabinets place along a wall; `*n` fills a typed run length
    - [ ] M7-7.12.7 Plumbing fixtures starter set (blocked: ADR 0015 category)
      - accept: a wall-hung WC hosts on a wall, a floor WC on a floor; both pass flex all
    - [ ] M7-7.12.8 Columns and structural sections (blocked: ADR 0015 structural categories)
      - accept: each section type's area matches its section table within 1 %
    - [ ] M7-7.12.9 Site, planting, parking (blocked: ADR 0015 categories)
      - accept: a tree places on a toposolid or floor face; a parking stall arrays along an edge
    - [ ] M7-7.12.10 Annotation symbols (blocked: ADR 0016)
      - accept: per ADR 0016
    - [ ] M7-7.12.11 Library gate in CI: every shipped family loads, flexes all types and extremes without a `Failure`, has a preview, and maps to Revit and IFC (qa-release)
      - accept: the gate fails on a planted broken family and passes on `main`
    - [ ] M7-7.12.12 Vietnam region pack (D-67): TCVN sizes per group recorded in each family's `standards`
      - accept: every family in `library/vn/` names at least one standard and its types match it
  - [ ] M7-7.13 Annotation: text notes, dimensions, tags ([ADR 0016](../decisions/0016-annotation-text-notes-dimensions-tags.md))
    - [x] M7-7.13.1 ADR 0016, glossary terms @agent-annotation · branch `m7/w1-annotation`
    - [x] M7-7.13.2 bim-model: categories `TextNotes`, `Dimensions`, `AnnotationTags`; `AnnotationScope`; `TextNote` + `TextNoteType` bodies, `display_text`; `create_text_note`, `set_text_note`, type commands (ADR 0018); `annotation` failure codes; view / tagged-element deletion cascade; spec 03 §3.9, §3.11 and 04 (ADR 0016 §1–§4) @bim-model-wp7 · branch `m7/w2-annotation`
      - accept: `cargo test -p ferro-core text_note` passes (basic, empty / too long / zero frame, height at the limits, case of Vietnamese text)
    - [x] M7-7.13.3 bim-model: `Dimension` body with `DimensionKind`, `DimensionReference` (points, element anchors), `DimensionType`; `create_dimension` (back-compatible), `set_dimension`; `dimension_reference_lost` (ADR 0016 §5; supersedes the body of M6-2) @bim-model-wp7 · branch `m7/w2-annotation`
    - [x] M7-7.13.4 bim-model: `AnnotationTag` + `AnnotationTagType`, derived label, built-in Mark keys, `create_annotation_tag`, `create_annotation_tags`, `set_annotation_tag` (ADR 0016 §6) @bim-model-wp7 · branch `m7/w2-annotation`
    - [x] M7-7.13.5 ai-agents: MCP schemas for the commands of .2–.4, `gen_python` (blocked: M7-7.13.2) @bim-model-wp7 · branch `m7/w2-annotation`
    - [ ] M7-7.13.6 interop: format bump; Revit `TextNote` / `TextNoteType` / dimensions / tags; IFC `IfcAnnotation` with `IfcTextLiteralWithExtent` and `IfcTextStyle` (ADR 0016 §7) (blocked: M7-7.13.2)
    - [~] M7-7.13.7 viewport-render: annotation `DrawRecord`; egui overlay for text, leaders, dimension lines and tag frames; bundled font with bold / italic faces (ADR 0016 §8, wave 1) @bim-model-wp7 · branch `m7/w2-annotation` (records, overlay, fonts and the screen-size unit test done; the on-screen check is open)
          - wave 5 (2026-11-28): on-screen check and fixes → M7-20.2
      - accept: on screen: a paper text keeps its screen size while zooming; bold, italic, underline and UPPER show
    - [ ] M7-7.13.8 drawing-tools: Text tool, 4 methods with Tab, in-place editor (Enter new line, ✓ / Ctrl+Enter commit, Esc rule); dimension and tag tools; grips; tool briefs `text.md`, `dimension.md`, `tag.md` (ADR 0016 §9)
    - [ ] M7-7.13.9 drawing-tools + app-ui: radial menu Bold, Italic, Underline, Case, Size, Align, Leader, Edit text; double-click edits text; Annotate ribbon group, `TX` (ADR 0016 §9)
      - accept: on screen: select a text note → radial Bold → one undo step, text bold
    - [ ] M7-7.13.10 viewport-render: scene text for `plane` facing with `model` basis, depth tested (ADR 0016 §8, wave 2)
    - [ ] M7-7.13.11 qa-release: corpus script with text notes, dimensions and tags; `ferro-cli check`; verification by a non-author

- [x] **M7-8 Layout v2** (ADR 0010, 2026-11-24 amendment) @agent-layout · branch `m7/layout-v2`
  - [x] M7-8.1 Default dock layout: Properties / Type / Project Browser / Materials column on the left, AI Console full height on the right with Messages under it; `dock_layout_version` replaces an old saved layout once @agent-layout
    - accept: `cargo test -p ferro-app dock` passes; with a `settings.json` from the old default the app opens in the new layout
  - [x] M7-8.2 Ribbon rows as Revit: Quick Access row (logo, File, Open / Save / Undo / Redo / Measure / Section, project and view name centred), tab row, ribbon panel @agent-layout
    - accept: the app opens with the three rows; the Quick Access buttons work
    - note: Section left the Quick Access row in M7-9.1
  - [x] M7-8.3 Fixed ribbon height (145 pt in all; panel 92 pt); groups that do not fit scroll horizontally @agent-layout
    - accept: `cargo test -p ferro-app viewport_does_not_move_with_the_ribbon -- --ignored` passes (viewport rect equal with and without a selection at 1440 and 1024 wide)
    - note: groups scroll; collapsing them into dropdowns as Revit is not done
  - [x] M7-8.4 View tabs above the viewport: click activates the view, × closes, Project Browser adds or focuses, + creates a 3D view (`create_view`); open tabs are app state @agent-layout
    - accept: `cargo test -p ferro-app view_tabs_open_switch_and_close -- --ignored` passes
    - note: all tabs share one camera and renderer; switching restores the view's saved camera

- [x] **M7-9 Section visibility** (ADR 0010, 2026-11-24 amendment §5) @agent-fix-render · branch `m7/fix-render`
  - [x] M7-9.1 Section indicator in the View tab bar while the active 3D view has a section plane or box: Hide / Show (app state) and Clear (`set_view`, undoable); the section plane's outline and drag grip in the viewport; a status link "Clear section" when a new element lands on the cut-away side; Section removed from the Quick Access row @agent-fix-render
    - accept: `cargo test -p ferro-app section_indicator -- --ignored` passes; on screen, opening a file whose 3D view is cut shows "Section on" above the viewport, Clear brings back the hidden geometry, Ctrl+Z cuts again, and dragging the plane's arrow moves the cut

- [x] **M7-11 Command model, type-to-search, edit mode, section display** (ADR 0010, 2026-11-24 amendment §6) @agent-ux-commands · branch `m7/ux-commands`
  - [x] M7-11.1 Section plane drawn as SketchUp's section plane object (tinted rectangle and border in the scene, corner arrows, hover, select → Properties with Flip / Clear / Hide); section box drawn as Revit's (12 edges, faint faces, 6 face grips; drag = one `set_view`; cut in the shader with cut edges); View → Section Box toggle with a 5 % margin @agent-ux-commands
    - accept: `cargo test -p ferro-app ux_section_box_grip_drag_and_undo -- --ignored` passes; on screen, Section Box shows the box with six arrows, dragging one moves that face live, Ctrl+Z puts it back
  - [x] M7-11.2 Idle = selection: no Select button in the Tool Strip, *Modify* at the start of every Ribbon tab ends the command; commands end after one use unless Chain / Multiple; Esc / right-click Cancel end any command, Esc twice clears the selection @agent-ux-commands
    - accept: `cargo test -p ferro-app ux_commands_end_after_one_use_and_esc -- --ignored` passes; on screen, drawing one wall and pressing Enter returns to selecting
  - [x] M7-11.3 Options Bar under the Ribbon (fixed height; options declared per tool), prompt at the top of the viewport, everything unrelated dimmed while a command runs @agent-ux-commands
    - accept: `cargo test -p ferro-app ux_options_bar_is_fixed_and_dims_the_rest -- --ignored` passes; on screen, WA shows Type / Height / Location line / Offset / Chain and greys the Ribbon, the viewport does not move
  - [x] M7-11.4 Type-to-search (AutoCAD dynamic input): popup at the cursor and command line in the status bar, one catalogue with the palette (tools, commands, plugins, views, levels, elements, settings), fuzzy match, keymap keys and AutoCAD aliases; ↑ / ↓ / Enter / Space / Esc / Backspace; fast Revit codes still run at once; digits go to the value box during a command @agent-ux-commands
    - accept: `cargo test -p ferro-app ux_type_to_search -- --ignored` and `cargo test -p ferro-app command_search` pass; on screen, typing "wa" lists Wall first and "MI" lists Mirror and runs it (ADR 0017)
  - [x] M7-11.5 Double-click edits any element (Revit Edit Group): Form / Type / element editing, the rest ghosted, banner with Finish and Cancel, only the edited element pickable; the double-click is read before grips and never starts a window @agent-ux-commands
    - accept: `cargo test -p ferro-app ux_double_click_edits_any_element -- --ignored` passes; on screen, double-clicking a wall ghosts the rest and shows the banner, Esc leaves
  - [x] M7-11.6 Editing is free and direct (owner wave 3 item 2): the edited element emphasised (stronger tint, thick outline) above the type's other instances; tools pick faces / edges of the edited element only; Push/Pull in every editing state; banner *Edit freely* (`set_geometry_source` direct → Form editing) (ADR 0010 amendment §6 (g)) @agent-edit-ux · branch `m7/w3-edit-ux`
    - accept: `cargo test -p ferro-app ux_edited_element_is_emphasised_and_edits_freely -- --ignored` and `the_edited_element_is_tinted_more_than_the_selection` pass
  - [x] M7-11.7 Section Box remembers its extents (owner item 3): `View.section_box_active` (ADR 0021 §3, built ahead of M7-16.2 with the same name and meaning), toggle off keeps the box, on restores it, one `set_view` each @agent-edit-ux · branch `m7/w3-edit-ux`
    - accept: `cargo test -p ferro-core section_box` and `cargo test -p ferro-app ux_section_box_grip_drag_and_undo -- --ignored` pass
  - [x] M7-11.8 Align like Revit (owner item 4): hovered and picked faces / edges / corners highlighted; edge references aligned along the perpendicular from the target (work plane in plan / elevation), motion arrow (ADR 0017 amendment) @agent-edit-ux · branch `m7/w3-edit-ux`
    - accept: `cargo test -p ferro-app align_` passes; `ux_align_highlights_references_and_ghosts_the_result -- --ignored` passes
  - [x] M7-11.9 Ghost preview (owner item 4): Move, Rotate, Scale, Mirror, Align draw the result as a translucent ghost with the original in place; Mirror and Align wait for a confirming click or Enter, Esc goes back one pick (ADR 0017 amendment) @agent-edit-ux · branch `m7/w3-edit-ux`
    - accept: `cargo test -p ferro-app ux_mirror_shows_a_ghost_until_confirmed -- --ignored` passes (no document change before Enter)
  - [x] M7-11.10 Undo / redo like Revit (owner wave 4 item c; ADR 0010 2026-11-25 amendment "Undo and redo") @agent-app-ui · branch `m7/w4-undo`
    - [x] M7-11.10.1 Keys: Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y, Cmd on macOS and Ctrl there too, read from the key event; a focused text box keeps them; plain Z never undoes; "Cmd+Z" shown on macOS @agent-app-ui
      - accept: `cargo test -p ferro-app history::` and `cargo test -p ferro-app undo_ux_keys_on_mac_and_elsewhere undo_ux_text_box_keeps_ctrl_z -- --ignored` pass
    - [x] M7-11.10.2 Steps named for people ("Undo Move") in status and tooltips; Quick Access undo list / redo list (`undo_list`, `redo_list`) undo or redo to a chosen step @agent-app-ui
      - accept: `cargo test -p ferro-app undo_ux_step_names_are_readable undo_ux_list_undoes_to_a_chosen_step -- --ignored` and `cargo test -p ferro-app undo_list` pass
    - [x] M7-11.10.3 Undo takes back unfinished input first (drags, last point, pending input) @agent-app-ui
      - accept: `cargo test -p ferro-app undo_ux_unfinished_input_goes_first -- --ignored` passes
    - [x] M7-11.10.4 Edit modes: undo stops at the edit's start, Finish makes the edit one step (`Session::assimilate`), Cancel undoes exactly the edit's steps @agent-app-ui
      - accept: `cargo test -p ferro-core assimilate` and `cargo test -p ferro-app undo_ux_edit_mode_is_one_step -- --ignored` pass
    - [x] M7-11.10.5 Not undo steps: camera (view switch keeps it in app state; only Save camera writes it), a new project's template (`Session::clear_history`); "5x" amends only a Move-copy that is still the last step @agent-app-ui
      - accept: `cargo test -p ferro-app undo_ux_camera_is_not_an_undo_step undo_ux_template_is_not_undoable undo_ux_copy_amend_only_amends_the_copy -- --ignored` and `cargo test -p ferro-core clear_history` pass
    - verify: on screen, by a non-author: Cmd+Z on a Mac undoes the last edit, not the camera; the arrow beside Undo lists "Move", "Wall"…; Cmd+Z inside the Properties name box only undoes the typing

- [~] **M7-10 AI panel** (ADR 0010, second and third amendments): the AI Console becomes a chat @agent-ai-panel · branch `m7/ai-panel`
  - [x] M7-10.1 Chat view: bubbles (user right, Ferro AI left with the logo), Markdown subset, streaming, tool steps with JSON and element links, inline proposal Accept / Reject, Copy / Retry, times on hover, suggested prompts @agent-ai-panel
    - accept: `cargo test -p ferro-app ai_console_smoke -- --ignored` passes; on screen an answer streams, a step link selects and zooms to the element
  - [x] M7-10.2 Composer: multiline, Enter / Shift+Enter, history, `/` command popup, `@` mention popup (levels, views, elements; ids sent to the model) @agent-ai-panel
    - accept: `cargo test -p ferro-app composer` passes; typing `/c` lists /clear, /connect, /capture
  - [x] M7-10.3 Attachments: pick, paste, drop, Capture view; PNG / JPEG scaled to 1568 px and 5 MB, text files cut at 8000 characters, other types refused with a message; image content blocks for vision providers @agent-ai-panel
    - accept: `cargo test -p ferro-app attach` passes; on screen Capture view adds a thumbnail of the viewport
  - [x] M7-10.4 Streaming backend (SSE for Anthropic and OpenAI-compatible), Stop, usage, tool results cut at 12 000 characters, history kept valid after a failure @agent-ai-panel
    - accept: `cargo test -p ferro-app ai::` passes
  - [x] M7-10.5 Connect your AI: Claude Code / Claude Desktop / Codex CLI MCP registration (command or config shown first, run off the UI thread), API key settings with Anthropic / OpenAI / Ollama presets, Connected agents with live tool calls @agent-ai-panel
    - accept: `cargo test -p ferro-app connect` passes (commands and config patch built, never run); on screen *Add Ferro to Claude Code* registers the server and Claude's calls show under Connected agents
    - note: no consumer-subscription login inside Ferro (ADR 0010 second amendment §5)
  - [x] M7-10.6 One *AI* button on the Ribbon (tab row, right) replaces the *AI* tab; Start screen and command search open the AI Console; agent-change mode and advanced settings move to the status pill (ADR 0010 third amendment §1–2) @agent-ai-agents · branch `m7/w3-ai-onboard`
    - accept: `cargo test -p ferro-app ux_one_ai_button_opens_the_setup -- --ignored` passes; on screen the Ribbon has no AI tab and the AI button opens the panel
  - [x] M7-10.7 Guided setup in the chat: Use Claude / Use ChatGPT / Local AI / API key as Ferro messages with big buttons; detect, one click, test call, success; failures stay with Try again; details behind Advanced (ADR 0010 third amendment §3) @agent-ai-agents · branch `m7/w3-ai-onboard`
    - accept: `cargo test -p ferro-app setup` passes (state machine, initial step, pill, probe events); `cargo test -p ferro-app ai_console_smoke -- --ignored` draws every step
  - [x] M7-10.8 Local AI: pinned manifest (Qwen3.5 9B / 4B / 2B Q4_K_M, llama.cpp b12676) with sha256; memory / GPU / disk probe and recommendation; resumable verified downloads into `~/.ferro/models`; `llama-server` child process; Ollama detection (ADR 0010 third amendment §4) @agent-ai-agents · branch `m7/w3-ai-onboard`
    - accept: `cargo test -p ferro-app local_ai` passes: resume from a part, a dropped connection resumes, a source ignoring ranges restarts, a bad checksum deletes the part, no space refused, pause keeps the part, Range resume over a loopback HTTP server, install from `file://` sources; no outside network
  - [x] M7-10.9 Small-model chat: at most 16 tools per message from the user's words (English, Vietnamese), thinking off for the local server, Hermes / Qwen3-Coder text tool calls recovered, one-line test call (`ping`) @agent-ai-agents · branch `m7/w3-ai-onboard`
    - accept: `cargo test -p ferro-app ai::` passes (`small_models_get_relevant_tools`, `text_tool_calls_are_recovered`, `local_turns_send_few_tools_without_thinking_and_parse_text_calls`, `ping_checks_the_connection`)
  - [ ] M7-10.10 Golden tool-call prompts (about 20, English and Vietnamese) against the pinned llama.cpp build with Qwen3.5 4B and 9B; in-house Vietnamese check before the default is locked (ADR 0010 third amendment, consequences) @agent-ai-agents
    - accept: a script under `scripts/` runs the prompts against a local `llama-server` and reports the tool chosen per prompt; at least 18 of 20 correct on 9B
  - [x] M7-10.11 One-click Claude Code / Codex: login-shell `PATH` and install folders searched, old `ferro` entry replaced, absolute `ferro-mcp` with `FERRO_HOME`, `mcp get` must report it connected, then a Ferro Link check through the same server (ADR 0010 fourth amendment §1, §3) @agent-ai-agents · branch `m7/w4-ai-connect`
    - accept: `cargo test -p ferro-app connect` passes; `FERRO_E2E_HOME=<scratch home with .local/bin/claude> cargo test -p ferro-app one_click_claude_code_end_to_end -- --ignored` passes against the real CLI with `PATH=/usr/bin:/bin` (Waiting, "Claude Code lists Ferro, Ferro Link answers", `claude mcp get ferro` shows Connected and `FERRO_HOME`), and a second click replaces the entry
  - [x] M7-10.12 Claude Desktop in one click: merged config with `.bak`, read back and checked, link check, *Restart Claude Desktop*; offered without the CLI; detected by app or config folder (ADR 0010 fourth amendment §2) @agent-ai-agents · branch `m7/w4-ai-connect`
    - accept: `desktop_registration_writes_a_backup_and_checks_the_link` and `desktop_config_keeps_other_servers` pass; `subscription_flow_waits_for_the_first_call` covers Register(ClaudeDesktop) while the CLI is missing
  - [x] M7-10.13 Not installed: *Install …* opens the official page, the one-line command with Copy, *Get Claude Desktop instead*, automatic re-detect every 3 s (ADR 0010 fourth amendment §4) @agent-ai-agents · branch `m7/w4-ai-connect`
    - accept: `subscription_flow_waits_for_the_first_call` (Missing then Detected(true) moves to Found); `ai_console_smoke -- --ignored` draws Detecting, Missing and both Waiting steps
  - [x] M7-10.14 Local AI defaults to Qwen3.5 9B (GPU / unified ≥ 7 GB or RAM ≥ 16 GB), 4B under that; Windows RAM probe (ADR 0010 fourth amendment §6) @agent-ai-agents · branch `m7/w4-ai-connect`
    - accept: `recommendation_follows_memory` passes (16 GB CPU-only gives 9B, 16 GB − 1 byte gives 4B); `FERRO_HOME=<scratch> FERRO_E2E_LOCAL=qwen3.5-2b-q4km cargo test -p ferro-app local_ai_end_to_end -- --ignored` downloads, starts `llama-server` and runs a `create_level` tool call on a Ferro session
  - [ ] M7-10.15 Undo a chat turn and a context journal (idea from `docs/review/chili3d-study.md` §1.4, behaviour only, Chili3D is AGPL): each user message records the undo depth when it was sent; *Undo this turn* on the message undoes every journal entry the AI made since then, one undo step each (redo brings them back), and is refused with a message when the user (or another client) changed the model in between; the transcript after that message is kept but greyed; old turns cut from the context fold into a capped journal (built / changed / failed / asked, at most about 3 000 characters, reads dropped because they can be repeated) that is rebuilt when a saved chat is reopened · verify: qa-release (on screen), app-ui (panel review)
    - accept: `cargo test -p ferro-app ai::turn_undo` passes (three AI changes undone by one click and redone; refused when a user edit sits in between; refused for a turn with no AI change; agent runs through Ferro Link counted by journal actor); `cargo test -p ferro-app ai::journal` passes (cap kept with an "N earlier entries omitted" line; reads dropped; failures kept; rebuilt from a saved chat equals the live one; Vietnamese text not cut mid-character); on screen: ask "make a 4 × 3 m room", click *Undo this turn*, the walls are gone and the undo list shows them as redoable
    ```
    Task: M7-10.15 Turn undo and context journal   Team: ai-agents   Owner: (claim)
    ADR / spec: ADR 0010 second and third amendments (AI panel), D-17, D-29 (journal, actor)   New term/code/verb/format? no (UI only; uses the session undo and the journal actor; no new MCP tool)
    Scope (may touch): crates/ferro-app/src/{ai.rs,ui/ai/**}, docs/teams/ai-agents.md (rule: new tools are only appended to the tool list so the cached prompt prefix stays valid; lesson)
    Must not touch: crates/ferro-core/src/ops/session.rs (ask bim-model if an "undo to depth" helper is needed); ui/dock.rs layout without app-ui review
    Inputs from: none
    Outputs to: qa-release: on-screen verify; app-ui: review of the message action
    Acceptance: see accept line; scripts/ferro-check; qa/ui script run with screenshots (ADR 0023)
    Tests: turn with a failed tool call (nothing to undo for it); undo after save; two turns undone newest first; local small model context (cap respected)
    Stable strings added: none
    ```

- [ ] **M7-14 MEP** ([ADR 0019](../decisions/0019-mep-connectors-systems-pipes-ducts.md): connectors, connections, pipes, ducts, cable trays, conduits, flex, automatic fittings, systems; calculation, electrical circuits and auto-route stay out, §1)
  - [x] M7-14.1 ADR 0019, glossary terms, catalog § MEP, team ownership · coordinator @agent-mep · branch `m7/w3-mep`
    - accept: `python3 scripts/lint.py` passes; glossary has `Connector`, `MepCurve`, `MepSystem`, `FittingPartType` and the verb `connect`
  - [x] M7-14.2 Spec: Foundation 03 (§3.8 `connect` rows with `connectors`; MEP bodies), 04 §4.5 (`ferro.mep.*`, `ferro.family.mep_invalid`), 06 (IFC ports and systems, Revit MEP) · coordinator · @agent-mep · branch `m7/w3-mep-core`
    - note: done with the core: 03 §3.16, 04 §4.5 MEP row, 06 Revit and IFC rows, ADR 0019 amendment 1
    - accept: every code of ADR 0019 §9 is listed in 04 §4.5; `python3 scripts/lint.py` passes
  - [x] M7-14.3 bim-model: `Connector`, `ConnectorDomain`, `ConnectorShape`, `FlowDirection`, compatibility rule; `Relationship.connectors` with validation (`connector_in_use`, `cannot_connect`, `connection_broken`); categories `PipeCurves` … `ElectricalSystems` added with their first element (ADR 0019 §2, §3, §5) · bim-model · @agent-mep · branch `m7/w3-mep-core`
    - accept: `cargo test -p ferro-core mep::connector` passes: compatible pair at 0° / 30° / 45° and 5 km out; size off by `VERTEX_TOL` ± ε accepted / refused; rectangular with swapped axes accepted; a second row on one connector fails `ferro.mep.connector_in_use`; a non-MEP `connect` row without indices loads unchanged
  - [x] M7-14.4 families: `mep` block in family definitions (connectors bound to planes, `size` linked parameters, `part_type`, angle parameter), `ferro.family.mep_invalid`; connectors regenerate with the instance transform (ADR 0019 §4) · families · @agent-mep · branch `m7/w3-mep-core`
    - accept: `cargo test -p ferro-core family_connectors` passes: a 90° elbow family flexed to 30° moves `c2` onto the 30° direction within `ANGLE_TOL`; an elbow with 3 connectors fails `ferro.family.mep_invalid`; reload matches connectors by name
  - [x] M7-14.5 families: built-in fitting families per domain and part type (pipe, round and rectangular duct, tray, conduit: elbow, tee, tap, cross, transition, union, cap) compiled into core and mirrored in `library/` with the same `uid` (ADR 0019 §4) · families · @agent-mep · branch `m7/w3-mep-core`
    - note: tap waits for the junction-kind tools (amendment 1); the library files are the compiled-in files (`include_str!`), generated by `scripts/gen_mep_fittings.py --check`
    - accept: a test keeps the compiled and library copies identical; every built-in fitting passes flex all at its size range ends
  - [x] M7-14.6 bim-model: `MepCurve` + `MepCurveType` bodies (kinds `mep_curve`, `mep_curve_type`), segments and size rounding, routing preferences, effective ends, body generation (round, rectangular, oval, tray, conduit; coarse centre line), `ferro.mep.*` curve codes (ADR 0019 §7.1–§7.4) · bim-model · @agent-mep · branch `m7/w3-mep-core`
    - note: the coarse centre line is drawn by M7-14.15; `cargo test -p ferro-core mep_curve` passes
    - accept: `cargo test -p ferro-core mep_curve` passes: basic pipe body volume within `QUANTITY_REL_TOL`; zero-length and reversed effective ends fail `ferro.mep.curve_too_short`; DN 47 rounds up to DN 50 with `ferro.mep.size_rounded`; above the largest size fails `ferro.mep.size_out_of_range`; a non-line rigid curve fails `ferro.mep.invalid_curve`
  - [x] M7-14.7 bim-model: automatic fittings `model::mep::resolve_node` (elbow, transition, union, tee / tap, cross, split onto a curve body, no-fitting warning) and follow (ADR 0019 §7.5, §7.6) · bim-model · @agent-mep · branch `m7/w3-mep-core`
    - accept: `cargo test -p ferro-core mep::resolve_node` passes: an L of two DN 50 pipes gets one elbow at 90° and a 45° one at 45°; collinear DN 50 / DN 32 gets a transition; a T gets a tee, main = collinear pair; 5 curves at a node warn `ferro.mep.too_many_connections`; a type with no elbow rule warns `ferro.mep.no_fitting` and still commits; the same command twice gives the same fitting uids; moving the middle pipe of a U moves both elbows and stretches both legs in one undo step
  - [ ] M7-14.8 bim-model: commands `create_pipe` / `create_duct` / `create_cable_tray` / `create_conduit`, `set_…`, `create_flex_pipe` / `create_flex_duct` (+ `set_…`), the twelve type commands, `connect_mep`, `create_mep_caps`, `regenerate_mep_fittings`; `place_family_instance` `connect` argument (ADR 0019 §9, §12.3) · bim-model · @agent-mep · branch `m7/w3-mep-core`
    - note: done except the `place_family_instance` `connect` argument (§12.3); commands, scenario set, pinned fixture, slope and undo tests pass (`cargo test -p ferro-core mep_tests`, `scenario_tests`)
    - note: creating commands take the optional `workset` of ADR 0020 §2.5 if M7-15.1.1 landed first; otherwise M7-15.1.1 adds it here too
    - accept: every command is in `valid_calls_cover_every_command` and passes the full scenario set (lesson M5-15.1/.2) plus the pinned fixture; `create_pipe` with 4 points and `slope: 1%` down gives 3 pipes, 2 elbows and end z = start z − 1 % of the run length within `VERTEX_TOL`; undo restores the document byte-equal
  - [x] M7-14.9 bim-model: `MepSystem` + `MepSystemType` (kinds `mep_system`, `mep_system_type`), `SystemClassification`, derived membership walk, system warnings; `create_mep_system_type`, `set_mep_system_type`, `create_mep_system`, `set_mep_system` (ADR 0019 §6) · bim-model · @agent-mep · branch `m7/w3-mep-core`
    - accept: `cargo test -p ferro-core mep_system` passes: a sink + WC + pipes seeded as `sanitary` lists every connected pipe and fitting and stops at non-seed equipment; two systems reaching one pipe warn `ferro.mep.systems_overlap` and the lower uid wins; deleting all seeds warns `ferro.mep.system_empty`
  - [x] M7-14.10 ai-agents: MCP schemas for M7-14.8 / .9 (sizes and slopes converted at the edge), `tools.json`, `gen_python` · @agent-mep · branch `m7/w3-mep-core`
    - accept: `python3 scripts/gen_python.py --check` passes; an agent script creates a duct run from an AHU connector to two air terminals with `create_duct` + `connect_mep`
  - [x] M7-14.11 interop: format bump (`connectors` on rows, four body kinds, family `mep` block, Form `mep.connectors`) with a migration test · @agent-mep · branch `m7/w3-mep-core`
    - note: format 9; Form `mep.connectors` comes with freezing MEP curves (amendment 1, not yet); `cargo test -p ferro-io mep_model_round_trips_byte_equal` passes
    - accept: a v(n) file loads unchanged; a saved MEP model reopens byte-equal
  - [ ] M7-14.12 interop: IFC segments, fittings, `IfcDistributionPort` nested by `IfcRelNests`, `IfcRelConnectsPorts`, `IfcDistributionSystem` / `IfcDistributionCircuit`, insulation as `IfcCovering` (ADR 0019 §10) · @agent-mep · branch `m7/w3-mep-core`
    - note: done except insulation / lining as `IfcCovering`: `cargo test -p ferro-io ifc_mep` passes
    - accept: `cargo test -p ferro-io ifc_mep` passes; exporting twice is identical; port GlobalIds stay equal after an unrelated edit
  - [ ] M7-14.13 interop: Revit `RevitOp`s for pipes, ducts, trays, conduits, flex; fittings (mapped family or `New*Fitting` with `ferro.revit.fitting_substituted`); `Connector.ConnectTo`; system types and systems; insulation / lining; import with connectors and `PartType` (ADR 0019 §11) · @agent-mep · branch `m7/w3-mep-core`
    - note: plan done (`cargo test -p ferro-revit mep_plan` passes; C# Applier handlers and Revit import with connectors open; not checked on Revit)
    - accept: `cargo test -p ferro-revit mep_plan` passes; on Revit: an exported L-shaped pipe run shows one connected elbow and the system in the System Browser
  - [ ] M7-14.14 drawing-tools: Pipe, Duct, Cable Tray, Conduit tools with methods 1–6 in Tab order, VCB `d=`, `w=,h=`, `o=`, `s=`, `t=`; flex tools; connector `+` glyph snapping; accessory snap-into-curve; preview shows the fittings; tool briefs `docs/tools/pipe.md`, `duct.md`, `cable-tray.md`, `conduit.md` (ADR 0019 §12)
    - [x] M7-14.14.1 Pipe, Duct, Cable Tray, Conduit tools: `chain`, `points_3d`, `riser`, `from_connector`; Options Bar (type, system, size, middle elevation, slope, justification, inherit); VCB `d=`, `w=`, `h=`, `w,h`, `o=` (riser mid-run), `s=`, `t=`; approach along family connector axes, drop onto a body in plan, collinear merge; registry entries, icons, keymap `PI` `DT` `CT` `CN` (ADR 0019 amendment 2) @agent-w4-mep-tools · branch `m7/w4-mep-tools`
      - accept: `cargo test -p ferro-app mep_tests` passes (state machines, elbows at turns, tee on a body, connector start with inherited size, family-connector approach, slope, degenerate zero-length / collinear / turning back, tolerance edges, 5 km); `cargo test -p ferro-app ux_pipe_tool_riser_finish_and_connector -- --ignored` passes: two clicks, `o=3500`, two more, double-click → one `create_pipe` with 3 elbows; a click on an open end's `+` and Enter → an elbow there
    - [x] M7-14.14.2 Connector `+` glyphs and snapping in `ferro_snap::connector` (open connectors by domain, pixel tolerance, nearer the camera on a tie) @agent-w4-mep-tools · branch `m7/w4-mep-tools`
      - accept: `cargo test -p ferro-snap connector` passes (only open connectors, 12 px in / 13 px out, other domains ignored, 5 km)
    - [x] M7-14.14.3 Flex Pipe and Flex Duct tools: `flex_*.points`, tangent to start / end connectors; keymap `FP` `FD` @agent-w4-mep-tools · branch `m7/w4-mep-tools`
      - accept: `cargo test -p ferro-app flex_duct_from_a_duct_end_is_tangent_to_it` passes
    - [ ] M7-14.14.4 Methods 4–6 (`to_connector`, `pick_lines`, `parallel`), accessory snap-into-curve (§12.3), edit grips and `+` drags (§12.4) (blocked: M7-14.8 `connect` on `place_family_instance`)
      - accept: in the app, Connect Into from a selected pipe to a fixture connector gives one `create_pipe` with `start` and `end`; Parallel Pipes `*3 300` gives three runs
    - accept: in the app, Pipe tool: click a WC outlet `+`, two points in 3D, double-click → one `create_pipe` in the journal with 2 elbows previewed and committed; typing `o=3000` mid-run adds a riser
  - [ ] M7-14.15 viewport-render: MEP draw records: coarse centre lines with fitting symbols, medium / fine bodies, insulation shell, system colours, open-connector glyphs (ADR 0019 §7.1, §8) (blocked: M7-14.6)
    - accept: 2 000 pipe segments with fittings keep the D-62 frame budget; switching detail level never re-meshes
  - [ ] M7-14.16 app-ui: Systems ribbon tab (HVAC, Plumbing & Piping, Electrical), keymap codes `DT`, `PI`, `CT`, `CN`, `FD`, `FP`, `AT`, `ME`; Properties and Type panel for MEP curves with routing preferences editor; System Browser dock panel (ADR 0019 §13) (blocked: M7-14.9)
    - accept: on screen: select two fixtures → Create System → System Browser lists the system with its members; edit an elbow rule in the Type panel → one `set_pipe_type`
  - [ ] M7-14.17 families: MEP starter sets with connectors: valves and dampers, air terminals, sprinkler, AHU / fan coil, sink, WC, floor drain, lighting fixture, panel board; TCVN sizes where they apply (blocked: M7-14.5, M7-7.12.1)
    - accept: every family passes the library gate (M7-7.12.11) and each connector connects to a pipe or duct of its size
  - [ ] M7-14.18 qa-release: corpus script with a plumbing run, a duct run and a cable tray run, systems and fittings; `ferro-cli check`; verification by a non-author (blocked: M7-14.9)
    - accept: corpus fingerprint stable across two runs; `ferro-cli check` clean
  - note: later ADRs: MEP calculation (flow, velocity, pressure, sizing), electrical circuits and panels, Generate Layout, placeholders, fabrication parts (ADR 0019 §1)

- [ ] **M7-15 Worksharing** ([ADR 0020](../decisions/0020-worksharing.md)): phase 1 worksets (organisation and visibility, single user); phase 2 file-share central with strict ownership; phase 3 sync server
  - [x] M7-15.0 ADR 0020, glossary terms and verbs, catalog *Collaboration*, team docs @agent-worksharing · branch `m7/w3-worksharing`
  - [ ] M7-15.1 Phase 1: worksets (no multi-user)
    - [x] M7-15.1.1 @agent-w3-views · branch `m7/w3-views` bim-model: category `Worksets`, `Workset` body, `WorksetKind`, `WorksetRef`, `workset_of`; `Element.workset`; commands `create_workset` (first one assigns all), `set_workset`, `delete_workset {move_to}`, `set_element_workset`; optional `workset` on every creating command; `ferro.model.*workset*` codes (ADR 0020 §2.1–§2.4, §9)
      - accept: `cargo test -p ferro-core workset` passes (first workset assigns every model element and datum in one undo step; view-scoped annotation, types and views refused by `set_element_workset` with `workset_not_user`; delete moves elements then undoes; default cannot be deleted; names unique case-insensitively; copies take the given workset; invariant fails on an unassigned element)
    - [x] M7-15.1.2 @agent-w3-views · branch `m7/w3-views` bim-model: View fields `workset_visibility`, `worksharing_display` through `set_view`; `worksets` refused by `hide_categories` (`not_hideable`, ADR 0021 §3); spec 03 §3.14 *Worksets*, 04 §4.5 codes (ADR 0020 §2.6, §2.8) (blocked: M7-15.1.1, M7-16.2: one PR at a time on `View`)
      - accept: `cargo test -p ferro-core view` passes with a hidden workset round trip and undo
      - note: spec section is 03 §3.17 (§3.14 is annotation, §3.16 MEP)
    - [x] M7-15.1.3 @agent-w3-views · branch `m7/w3-views` ai-agents: MCP schemas for .1.1 / .1.2 and `list_worksets`; `with_default_workset` beside `with_default_design_option`; `gen_python`; Python `Workset` (blocked: M7-15.1.1)
      - accept: `cargo test -p ferro-tools workset` and `python3 scripts/gen_python.py --check` pass; an MCP `create_wall` without `workset` in a session with active workset W lands in W, with `workset` given lands there
      - note: the active workset goes through `Session::execute_in_workset` (ADR 0020 §11); no Python `Workset` class yet (the generated functions cover the tools)
    - [ ] M7-15.1.4 interop: format bump with migration fixture; `.fro.json` keys; Revit export / import of user worksets (`ferro.revit.worksets_not_sent`); IFC `IfcGroup` "Workset" + `IfcRelAssignsToGroup` (ADR 0020 §10) (blocked: M7-15.1.1)
      - accept: `cargo test -p ferro-io workset` (round trip, older file loads without worksets, newer refused) and `cargo test -p ferro-revit worksets` pass; IfcOpenShell validates an export with two worksets
      - status: format 9 with the round trip test done on `m7/w3-views` (`view_fields_and_worksets_round_trip_and_format_8_opens`); Revit and IFC mapping open
    - [ ] M7-15.1.5 viewport-render: `ferro-scene` filters hidden and closed worksets; worksharing display `worksets` colours per workset from the theme (blocked: M7-15.1.2)
      - accept: `cargo test -p ferro-scene workset` passes; on screen: hide a workset in the view → its elements vanish, other views unchanged
      - status: hidden worksets are filtered by the app's view hidden set (`ux_worksets_active_workset_and_visibility`); closed worksets and *Worksets* colours open
    - [ ] M7-15.1.6 app-ui: *Enable worksharing* (Workset1 + Shared Levels and Grids, datums moved: one undo step); Worksets dialog (new, rename, delete with move, visible by default, open / close); Properties › Workset combo; active-workset picker and worksharing-display menu in the View Control Bar (ADR 0021 §1 control 12, picker 16; wired through M7-16.13); V/G worksets tab (blocked: M7-15.1.3, M7-16.5)
      - accept: on screen: enable worksharing on the sample house → two worksets, levels in Shared Levels and Grids; set active workset "Facade", draw a wall → Properties shows Facade; display *Worksets* colours it
      - status: *Enable worksharing*, Properties › Workset combo, active-workset picker and worksharing-display menu done on `m7/w3-views`; Worksets dialog, V/G worksets tab and the colours open
    - [ ] M7-15.1.7 qa-release: corpus script `worksets.json` (enable, assign, hide per view, delete with move); fingerprint; verification by a non-author (blocked: M7-15.1.4)
      - accept: `cargo test -p ferro-cli --test corpus` passes; `ferro-cli check` on the saved file is ok
  - [ ] M7-15.2 Phase 2: file-share central with ownership (blocked: M7-15.1)
    - [ ] M7-15.2.1 bim-model: `OwnershipCheck` trait injected into `Transaction` commit; touched uids from the commit diff without derived data (MEP follow and fitting edits count, ADR 0020 §3.5); relationship rows need every linked element, deletes need hosted elements; offline *unconfirmed* marks (ADR 0020 §3.4–§3.6)
      - accept: `cargo test -p ferro-core ownership` passes with a stand-in check (refusal rolls back with the check's code; regenerated neighbours not asked; no check = granted; pin and ownership checked independently)
    - [ ] M7-15.2.2 interop: crate `ferro-worksharing`: central folder layout, `central.json`, change set format 1, temp + rename writes, exclusive-create seq / locks / `sync.lock`, unsupported-share detection (ADR 0020 §4.1, §5)
      - accept: `cargo test -p ferro-worksharing central` passes (two writers racing for one seq: exactly one wins; a killed write leaves no partial file; a planted broken change set gives `invalid_central`)
    - [ ] M7-15.2.3 interop: `create_central`, `create_local` (sync base, local copy uid, `worksharing` table in `.fro`), detach (ADR 0020 §4.2, §4.3, §4.9) (blocked: M7-15.2.2)
      - accept: `cargo test -p ferro-worksharing local` passes; a local copy opens with the central folder removed
    - [ ] M7-15.2.4 interop: `synchronize_central`, `reload_central` (pull, rebase with `change::conflicts`, regenerate with the kernel, write, relinquish options; all or nothing; undo cleared), compaction (ADR 0020 §4.4, §4.5, §4.8) (blocked: M7-15.2.3, M7-15.2.1)
      - accept: `cargo test -p ferro-worksharing sync` passes (two local copies edit different walls and both sync to the same state; same property offline → conflict list, nothing merged silently; sync killed between steps leaves central and local unchanged; an option layer broken by a pulled delete gets `option_layer_stale`; compaction gives the same document)
    - [ ] M7-15.2.5 interop: ownership implementation of `OwnershipCheck` (borrow if free and up to date, `owned_by_other`, `out_of_date`, workset editable, owner = user + local copy), `relinquish_elements`, `request_elements`, `set_editing_request` with expiry (ADR 0020 §3, §4.6, §4.7) (blocked: M7-15.2.4)
      - accept: `cargo test -p ferro-worksharing ownership` passes (A borrows a wall, B's edit fails with `owned_by_other` naming A; B requests, A grants, B edits; same user on two local copies are two owners; relinquish with unsynced changes refused)
    - [ ] M7-15.2.6 interop: history and blame from pulled and archived change sets: `get_element_history`, `get_blame` (ADR 0020 §6) (blocked: M7-15.2.4)
      - accept: `cargo test -p ferro-worksharing history` passes (three syncs by two users: blame names the right change set per path)
    - [ ] M7-15.2.7 ai-agents: MCP tools and Python for every worksharing tool and query of §8; agents use the user's ownership; proposals checked at accept (blocked: M7-15.2.5)
      - accept: `cargo test -p ferro-tools worksharing` passes; an agent proposal touching a wall owned by another user fails at accept with `owned_by_other`
    - [ ] M7-15.2.8 app-ui: Save as central, Create local, Synchronize with Central dialog (comment, relinquish checkboxes), Reload Latest, Relinquish All Mine, editing request notices, conflict list, offline-mode banner, element history panel; worksharing display `checkout_status`, `owners`, `model_updates` (with viewport-render) (blocked: M7-15.2.7)
      - accept: on screen, two app instances on one shared folder: A edits a wall, B's edit of it shows "owned by A" with *Request*; A grants; B edits and syncs; A reloads and sees it; *Owners* display colours by user
    - [ ] M7-15.2.9 qa-release: multi-client test harness on a temporary folder (concurrent syncs, killed sync, broken change set), CI job; verification by a non-author (blocked: M7-15.2.5)
      - accept: the CI job runs 100 random two-client sessions and every final central resolves to one document equal in both local copies
  - [ ] M7-15.3 Phase 3: Ferro sync server (blocked: M7-15.2)
    - [ ] M7-15.3.1 coordinator: server ADR (transport on Ferro Link, auth, roles Q-I4, hosting, Ferro Cloud), `ownership_mode` soft rules in detail
      - accept: ADR accepted by the owner
    - [ ] M7-15.3.2 interop: `ferro-sync-server` crate and binary: ordered change sets, locks, requests, live push; the `ferro-worksharing` client speaks it (blocked: M7-15.3.1)
      - accept: the M7-15.2.9 harness passes against the server
    - [ ] M7-15.3.3 interop + bim-model: soft ownership mode (soft locks while editing geometry, per-property server order, loser told) (blocked: M7-15.3.2)
      - accept: two clients edit different properties of one wall at once: both kept; same property: the later write wins and the other client gets a notice
    - [ ] M7-15.3.4 interop: move a folder central to a server with its history (blocked: M7-15.3.2)
      - accept: history and blame after the move equal those before

- [ ] **M7-16 View Control Bar** ([ADR 0021](../decisions/0021-view-control-bar.md); ADR 0010 amendment item 7)
  - [x] M7-16.1 ADR 0021, glossary terms (View Control Bar, view scale, `DetailLevel`, `CropRegion`, hidden categories, temporary hide / isolate, reveal hidden elements, temporary view properties), catalog section, team docs @agent-viewbar · branch `m7/w3-viewbar`
    - accept: `python3 scripts/lint.py` passes; ADR 0021 lists every control with its state kind (view / app)
  - [x] M7-16.2 @agent-w3-views · branch `m7/w3-views` bim-model: `View` fields `scale`, `detail_level` (`DetailLevel`), `crop_region` (`CropRegion`), `crop_view`, `show_crop_region`, `section_box_active` (view_3d), `hidden_categories`; `create_view` / `set_view` arguments incl. `hide_categories` / `unhide_categories`; validation (`invalid_view`, `not_hideable`); defaults for old files; spec 03 §3.11 and 04 (ADR 0021 §3)
    - accept: `cargo test -p ferro-core view` passes (scale 0 / 1 / 100 000 / 100 001; crop region zero width and at `SHORT_CURVE_TOL`; crop field on a 3D view refused; `crop_view` without a region refused; hiding `views`, `worksets` or `piping_systems` refused; an old view JSON reads with the defaults and `section_box_active: true`)
      - note: `piping_systems` is checked when ADR 0019 adds the category (`Category::is_hideable`)
  - [x] M7-16.3 @agent-w3-views · branch `m7/w3-views` interop: format decision for the new `View` fields (bump + migration test or additive note in Foundation 06) (blocked: M7-16.2)
    - note: M7-14.11, M7-15.1.4 and M7-16.3 each bump the format; interop numbers them in merge order (D-82) and may fold bumps that land in one release into one number
    - accept: a file saved before M7-16.2 opens unchanged; a round trip keeps every new field
  - [x] M7-16.4 @agent-w3-views · branch `m7/w3-views` ai-agents: `create_view` / `set_view` schemas with the new fields, `gen_python` (blocked: M7-16.2)
    - accept: `cargo test -p ferro-mcp` and `python3 scripts/gen_python.py --check` pass; an agent sets `detail_level: fine` and reads it back with `get_element`
  - [x] M7-16.5 @agent-w3-views · branch `m7/w3-views` app-ui: `ui/view_control_bar.rs`: the 24 pt bar at the bottom of the Viewport dock tab, controls 1–13 and pickers 14–16 in Revit order, per view type enable / disable with reasons (ADR 0021 §1, §8); display style shared with the ribbon
    - accept: `cargo test -p ferro-app view_control_bar` passes (each view type enables the §8 set; disabled controls have a reason); on screen: a plan view at 1:100, change to 1:50 → one undo step, the bar shows 1:50 after reopening the file
  - [x] M7-16.6 @agent-w3-views · branch `m7/w3-views` app-ui: icons of ADR 0021 §10 in `ui/icons.rs` (brand rules, no glyphs), with the icon sheet test
    - accept: `cargo test -p ferro-app icons` passes; on screen, checked by a non-author: every bar icon is readable at 22 pt in light and dark mode
  - [x] M7-16.7 @agent-w3-views · branch `m7/w3-views` app-ui + viewport-render: temporary hide / isolate per View tab (element / category, add up, isolate replaces, new elements join an isolate, *Reset*, *Apply to view* → one `set_view`), cyan frame and label; not pickable, not snapped, out of the selection; keys `HH` `HI` `HC` `HR`, permanent hide on `EH` / `VH`, new keymap targets (ADR 0021 §4, §9)
    - accept: `cargo test -p ferro-app temporary_hide` passes (isolate then create a wall: the wall shows; *Apply* writes one `set_view` and resets; no undo step before *Apply*; no re-mesh on hide); on screen: select a wall, `HI` → only it shows inside a cyan frame, `HR` → all back
  - [x] M7-16.8 @agent-w3-views · branch `m7/w3-views` app-ui + viewport-render: reveal hidden elements mode (magenta frame, hidden elements magenta and pickable, the rest ghosted; *Unhide element / category*, *Show tag*; phase-hidden and voids not revealed; leaves on Esc / tab switch), `RH` (ADR 0021 §5) (blocked: M7-16.2 for categories)
    - accept: `cargo test -p ferro-app reveal_hidden` passes; on screen: hide a door, `RH` → the door draws magenta, select it, *Unhide element* → one undo step, the door shows after leaving the mode
    - note: on-screen lines of .5–.8 wait for the non-author check (M7-16.14); *Show tag* is the same *Unhide element* action on a tag-hidden element
  - [ ] M7-16.9 app-ui: temporary view properties (copy edited without undo, purple frame, restore / apply with one `set_view`; *Temporarily apply template…* disabled with reason) (ADR 0021 §6)
    - accept: `cargo test -p ferro-app temporary_view_properties` passes (three changes in the mode make no undo step; *Apply* makes exactly one)
  - [ ] M7-16.10 viewport-render: crop region (clip with `crop_view`, frame and four edge grips with `show_crop_region`, auto region on first use) and section box (clip when active, frame and six face grips while selected or in the Section tool, auto box on first use; toggle keeps the box) (ADR 0021 §3, §9) (blocked: M7-16.2)
    - accept: `cargo test -p ferro-app -- crop_region section_box` passes (toggling the section box off and on restores the same extents; dragging a grip is one `set_view` on release); on screen, checked by a non-author: a plan cropped to one room shows nothing outside it
  - [ ] M7-16.11 viewport-render: `scale` drives paper-basis annotation (text, dimension ticks, tag frames) in plan, section and parallel 3D views; perspective keeps constant screen size; `detail_level` drives family detail visibility and layer drawing in cut (ADR 0021 §3, ADR 0016 §3.3) (blocked: M7-16.2, M7-7.13.7)
    - accept: on screen: a 2.5 mm paper text in a plan at 1:100 measures 250 mm in the model with Tape, at 1:50 measures 125 mm; coarse shows a wall cut as one outline, medium shows its layers
  - [ ] M7-16.12 app-ui: phase / phase filter and design option pickers at the bar's right; the combination moves from app state to `View.design_options`; *Edit option…* stays app state (ADR 0021 §1, §3) (blocked: M7-16.2)
    - accept: `cargo test -p ferro-app design_options` passes; on screen: pick option B in view "3D View", switch to another view and back → B still shown; save, reopen → B still shown
  - [x] M7-16.13 @agent-w3-views · branch `m7/w3-views` app-ui: worksharing display menu (one `set_view { worksharing_display }`, view state per ADR 0020 §2.8) and active workset picker (app state), disabled with reason until worksharing lands; phase 2 modes disabled until M7-15.2.8 (ADR 0021 §7) (blocked: M7-16.5, M7-15.1.2, M7-15.1.3)
    - accept: in a non-workshared document both are disabled with "This project is not workshared"; in a workshared one, *Worksets* display survives save and reopen and is one undo step
  - [ ] M7-16.14 qa-release: corpus file with every new `View` field; `ferro-cli check`; on-screen verification of .5–.12 by a non-author (blocked: M7-16.2–.12)
    - accept: the corpus gate passes and the verifier ticks each on-screen line

- [~] **M7-17 Command registry** ([ADR 0022](../decisions/0022-command-registry.md)): function and UI never separate @agent-app-ui · branch `m7/w3-registry`
  - [x] M7-17.1 ADR 0022, D-91, glossary (command registry, registry entry), AGENTS hard rule, app-ui team rule @agent-app-ui
  - [x] M7-17.2 app-ui: `ui/registry.rs` (entries, `RIBBON` tree, `TOOL_STRIP`, `QUICK_ACCESS`, `FILE_MENU`, `ELSEWHERE`); Ribbon, Tool Strip, Quick Access, File menu, palette and type-to-search generated from it; hand-written lists removed; new tabs Structure, Systems, Annotate, Collaborate; 34 new icons @agent-app-ui
    - accept: `cargo test -p ferro-app registry` (14 tests) passes; `cargo test -p ferro-app -- --ignored --test-threads=1` passes; on screen every tab shows its buttons with icons (Roof, Ceiling, Column, Stair, Railing, Room, Grid, Ref Plane, Door / Window Family on Architecture; Structural Column, Beam, Foundation (disabled with reason) on Structure; Dimension, Text, Tag on Annotate)
  - [x] M7-17.3 app-ui: audit of functions without UI; each got an entry and a placement, or an `ELSEWHERE` row (ADR 0022 Consequences) @agent-app-ui
  - [x] M7-17.4 app-ui: Properties rows for the ADR 0015 elements, openings, family instances, MEP curves / systems and worksets, generated by the property grid (`ui/property_grid.rs`, ADR 0022 amendment 2; `set_opening`, `set_column`, `set_beam`, `set_foundation`, `set_grid`, `set_reference_plane`, `set_roof`, `set_ceiling`, `set_stair`, `set_railing`, `set_room`, `set_text_note`, `set_dimension`, `set_annotation_tag`, `set_model_curve`, `set_family_instance`, `set_pipe` … `set_flex_duct`, `set_mep_system`, `set_workset`); their `Gap` rows removed @agent-app-ui · branch `m7/w4-props-gaps`
    - accept: `cargo test -p ferro-app property_grid` passes: `every_row_round_trips_through_its_command_as_one_undo_step` (every row of 32 body kinds edited through its command, value shown back, one undo restores the document), `keep_and_merge_arguments_preserve_the_rest_of_the_value`, `name_rows_replace_the_generic_name_row_only_where_the_command_renames` ✓ verified @agent-qa-release (on screen: door width 900 → 1000 → undo, column height 2000, grid rows; one undo step each)
  - [x] M7-17.5 app-ui + bim-model: *Type properties* edit and *Duplicate…* for column, beam, roof, ceiling, stair, railing, text note, dimension, annotation tag, foundation, family, MEP curve and MEP system types (ADR 0018); `set_stair_type`, `set_railing_type` added (ADR 0018 amendment 1); their `Gap` rows removed @agent-app-ui · branch `m7/w4-props-gaps`
    - accept: `every_edited_type_duplicates_with_the_same_values` (13 type kinds, same body and parameters, one undo step); `cargo test -p ferro-core -- set_stair_type set_railing_type valid_calls_cover_every_command pinned_fixture` passes ✓ verified @agent-qa-release (on screen: column Type properties Profile w 600 = `Set column type`; Duplicate… → "Rectangular 400 x 400 2" as one `Duplicate type` step)
  - [x] M7-17.6 app-ui: *Tag All Not Tagged* on the Annotate tab (`create_annotation_tags`, `tag_all` entry) @agent-app-ui · branch `m7/w4-props-gaps` ✓ verified @agent-qa-release (on screen: Tag All lists the categories present; Tag → 11 tags, one undo step)
  - [x] M7-17.7 app-ui + families: *Load Family* on the Architecture tab: standard families, library folders and the user's `families` folder with thumbnails, *Open file…* (`load_family`) @agent-app-ui · branch `m7/w4-props-gaps`
    - accept: `the_standard_library_loads_with_thumbnails`, `user_folder_families_are_found_once` ✓ verified @agent-qa-release (on screen: Load Family cards with thumbnails, Load → Basic Door loaded, button reads Reload)
  - [x] M7-17.8 app-ui: *Project Parameters* window on the Manage tab (`set_parameter_definition`) @agent-app-ui · branch `m7/w4-props-gaps`
    - accept: `project_parameters_round_trip_through_set_parameter_definition` ✓ verified @agent-qa-release (on screen: `acme.energy.rating` added, one undo step)
  - [x] M7-17.9 app-ui: Phases window rename, dates, reorder and delete with merge (`set_phase`, `delete_phase`) @agent-app-ui · branch `m7/w4-props-gaps`
    - accept: `phases_rename_reorder_and_delete_with_merge`; `cargo test -p ferro-app registry` passes with `MAX_GAPS` 68 → 6 ✓ verified @agent-qa-release (on screen: add two phases, rename, Down, Merge back; one undo step each; name fields truncated, bug to app-ui)
  - [~] M7-17.10 drawing-tools: interactive tools for the palette create entries (roof, ceiling, column, beam, grid, reference plane, stair, railing, room, text note, dimension, tag, model line) replacing the default-parameter placement behind their Ribbon buttons (ADR 0012) — roof by footprint, ceiling, column, beam, grid, reference plane, stair, railing, room, text and dimension done at the wave 3 merge; tag, model line, structural column, roof by extrusion, room separator open @agent-free3d
        - wave 5 (2026-11-28): model line is already a tool; structural column, roof by extrusion, room separator → M7-20.1; tag → M7-7.13.8; foundations → M7-20.6
  - [x] M7-17.11 integrator: wave 3 merged into the registry (ADR 0022 amendment 1): free 3D tools, Level tool, foundations menu, MEP runs and fittings group, curve edits menu, worksets, temporary hide / isolate targets, `TAB_ROW` (one AI button), `VIEW_CONTROL_BAR` with `Run::Bar`; AI tab entries removed @agent-integrator · branch `m7/wave3`
    - accept: `cargo test -p ferro-app registry` passes (every tool, target, palette entry, app command and MCP tool has an entry or an `ELSEWHERE` row; the bar draws every bar entry); `ui_smoke` and `ux_one_ai_button_opens_the_setup` pass
    - verify: a non-author opens the release build and sees Structure › Foundation menu, Systems runs, Modify › Curves and the bar tooltips
  - [x] M7-17.12 app-ui: Ribbon laid out like Revit (ADR 0022 amendment 2): control kinds large / split / stack / rows (small split, small menu, combo, check) / icon rows / separator, title bar with dialog launcher, groups collapse from the right instead of scrolling; tabs in Revit's order with Insert, Massing & Site and Add-ins (renamed from Plugins), Modify last; every tab rearranged panel by panel; 70 new entries (11 split and dropdown heads, Switch Windows, Close Inactive, 57 pending with reasons; the unused Foundation menu head removed), 40 new icons @agent-app-ui · branch `m7/w4-ribbon-revit`
    - accept: `cargo test -p ferro-app registry` passes (`menus_and_slots_are_well_formed`, `disabled_items_carry_a_reason_and_are_on_a_tab`, `tabs_follow_revit_order`, `collapse_plan_folds_the_last_groups_first`); `viewport_does_not_move_with_the_ribbon` passes with no tab overflowing at 1024 and 1440 pt and every disabled Ribbon entry giving a reason
    - verify: a non-author opens every tab at 1440 pt, opens the Wall and Roof split arrows, opens a collapsed group (Datum on Architecture) and the Manage › Settings launcher
  - [ ] M7-17.13 app-ui: slide-out panels (Revit) for rarely used rows, if the owner wants them
  - [ ] M7-17.14 app-ui: split buttons remember the last variant used (Revit), if the owner wants it
  - [x] M7-17.15 app-ui: on-screen check of the property grid, Type properties and the four windows by a non-author @agent-qa-release · db252dd (qa/ui/verify_properties_windows.json)
  - [x] M7-17.16 integrator: wave 4 merged into the Revit Ribbon (ADR 0022 amendment 4): Mode group (Finish), curve edit tools in `CURVES` with the *More* small menu, MEP routing tools and flex tools replace their `pending` rows, real Tag All / Load Family / Project Parameters replace theirs; one undo bookkeeping (`app/history.rs` depth, ghost-finish's Esc / FE on top); `MAX_GAPS` 3 @agent-integrator · branch `m7/wave4`
    - accept: `cargo test -p ferro-app registry` and `cargo test -p ferro-app -- --ignored --test-threads=1` pass; scenario3 plus a pipe run with three turns and a duct riser run, check and export IFC
    - verify: a non-author opens every Ribbon tab of the release build at 1440 pt, starts Pipe from Systems and Trim from Modify › Curves, and sees Finish appear in the Mode group

- [x] **M7-18 Viewport: ghost while zooming** @agent-viewport-render · branch `m7/w4-zoom-ghost`
  - [x] M7-18.1 the scene, overlays and view-projection use one origin, taken after navigation (`fc.origin`); `SceneCache::origin` records it @agent-viewport-render
    - accept: `cargo test -p ferro-app -- --ignored --test-threads=1 ux_zoom_across_an_origin_step_keeps_the_scene_on_the_frame_origin` passes (fails on the old code: scene origin 10 m off after the zoom); `scene::tests::update_records_the_origin_of_its_lists` passes
  - [x] M7-18.2 the editing outline is depth-tested: `scene::wide_lines` bands in the overlay faces replace the egui painter lines; `FrameCamera::mm_per_point` / `toward_eye` in `f64` @agent-viewport-render
    - accept: `scene::tests::wide_lines_are_bands_of_the_asked_width`, `wide_lines_skip_degenerate_segments`, `camera::tests::mm_per_point_scales_with_depth_and_projection` pass
    - verify: a non-author zooms a house with the wheel towards a far corner and sees no flash of the model elsewhere; double-clicks a wall behind another and its blue outline is hidden where the front wall covers it

- [~] **M7-19 Wave 4 drawing tools: ghost confirm, Finish / Cancel, Converted to Direct** (ADR 0017 amendment 2, ADR 0012 amendment 2) @agent-drawing-tools · branch `m7/w4-ghost-finish`
        - wave 5 (2026-11-28): all children `[x]`; non-author on-screen verification → M7-20.5
  - [x] M7-19.1 Move, Copy, Rotate and Scale: the result waits as a ghost preview; a click, Enter or FE commits; Esc goes back one step; a typed value commits at once @agent-drawing-tools
    - accept: `cargo test -p ferro-app -- move_waits rotate_and_scale` and `ux_move_rotate_scale_show_a_ghost_until_confirmed -- --ignored` pass (document unchanged until the confirmation)
    - verify: select a box, Move, click base and destination → the translucent copy stays, the box does not move; Esc → the copy follows the cursor again; click, then FE → the box moves (one undo step) ✓ verified @agent-qa-release (verify_ghost_finish.json: ghost waits, Esc follows the cursor, FE moves as one undo step, typed 1000 commits at once)
  - [x] M7-19.2 Finish: keymap target `FE`, registry entry `finish` in the Ribbon's *Mode* group, Enter leaves edit mode; Esc always cancels (edit mode undoes its steps, typed text is dropped) @agent-drawing-tools
    - accept: `cargo test -p ferro-app -- fe_finishes registry` and `ux_esc_cancels_while_fe_and_enter_finish -- --ignored` pass
    - verify: draw two wall segments, Esc → nothing drawn; draw three, type FE → walls; double-click a box, push a face, Esc → the push is undone; again, Enter → kept ✓ verified @agent-qa-release (two segments + Esc → 15 elements; three + `fe` → 2 walls; push in edit mode then Esc → undone, Enter → kept)
  - [x] M7-19.3 (merged with M7-11.10, keys in `app/history.rs`) Undo audit: Ctrl or Cmd + Z / Shift + Z and Ctrl+Y on every platform, not in text fields; one edit step per transaction; text note keys stay text @agent-drawing-tools
    - accept: `ux_undo_redo_with_ctrl_or_cmd_per_transaction -- --ignored` passes
    - verify: on a Mac press Ctrl+Z and Cmd+Z after two moves → each undoes one; Ctrl+Shift+Z redoes ✓ verified @agent-qa-release (after two moves Ctrl+Z and Cmd+Z each undo one; Ctrl+Shift+Z and Ctrl+Y redo)
  - [x] M7-19.4 Editing a parametric wall, floor, roof or ceiling: the first Line / Rectangle / Circle / Arc / Polygon / Push/Pull / Offset click on it converts it to Direct (one undo step, banner note) and the click continues on it @agent-drawing-tools
    - accept: `ux_editing_a_wall_converts_it_on_the_first_push -- --ignored` passes
    - verify: double-click a wall, Push/Pull, drag its face → the banner reads "Converted to Direct · Make parametric to revert" and the face moves; Ctrl+Z twice → a parametric wall again ✓ verified @agent-qa-release (Push/Pull click on the wall: banner "Converted to Direct · Make parametric to revert", 300 typed moves the face; Ctrl+Z twice → Geometry Parametric; press-drag does nothing, bug to drawing-tools)

- [ ] **M7-20 Wave 5: close M7 on screen** (coordinator plan 2026-11-28; integration branch `m7/wave5`). Order: 5a in parallel (≤ 6 agents) → 5b → 5c. Verifier is never the author. Agents never merge or push.
  - 5a (parallel; disjoint files, start now)
  - [x] M7-20.1 drawing-tools: close-out of the wave-3 element tools (M7-7.4.1, M7-7.5.1, M7-7.5.2, M7-7.10.1, M7-7.8.2, beam of M7-7.8.4) and the open M7-17.10 tools: structural column, roof by extrusion, room separator @agent-drawing-tools · branch `w5/drawing-tools` ✓ verified @agent-qa-release
    - done (49455d9): methods `column.structural`, `column.structural_at_grids`, `roof.extrusion`, `roof.extrusion_profile`, `room.separator`, `room.separator_rectangle`, `room.separator_3d`; the three Ribbon entries start the Column / Roof / Room tool on them (`tools::entry_method`, hook in `palette_create::run_create_entry`: app-ui reviews; `registry.rs` unchanged); `method_tests` 37 pass, `registry` 19 pass; `scripts/ui-run` draw_datums, draw_more_methods, draw_wall_methods and the new `draw_structure_roof_room` (qa-release reviews) PASS; open: the undo step of a structural column reads "Column" (`app/history.rs`, app-ui) → fixed in 8222abf (app-ui, branch `m7/app-ui-property-grid-tests`): `history::tool_step_label` reads the drawing method, so it reads "Structural Column"; review of the `palette_create::run_create_entry` hook in the app-ui report
    - accept: `cargo test -p ferro-app -- method_tests registry`; `scripts/ui-run qa/ui/draw_datums.json qa/ui/draw_more_methods.json qa/ui/draw_wall_methods.json` plus a new `qa/ui/draw_structure_roof_room.json`, screenshots attached; on screen: each accept line of the leaves above (Tab cycles methods; `3000 *4` adds 4 levels; a window over two crossing grid pairs places 4 columns; two points on a wall face give a door; `*3` gives 3 windows in one transaction); Structural Column, Roof by Extrusion and Room Separator start a tool, not a default placement
    - verify: qa-release
    ```
    Task: M7-20.1 Close-out of wave-3 element tools   Team: drawing-tools   Owner: @agent-drawing-tools
    ADR / spec: ADR 0012 (+ amendments), ADR 0015 §5, ADR 0022   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/tools/**, crates/ferro-snap/**, docs/tools/**, docs/teams/drawing-tools.md
    Must not touch: ui/registry.rs except the `run:` of structural_column / roof_extrusion / room_separation (app-ui reviews); qa/ui/** new script (qa-release reviews); no new ToolKind variant (avoids clashes with 5b)
    Inputs from: create_column (category structural_columns), create_roof (Extrusion), create_room_separation_lines: all exist
    Outputs to: qa-release: on-screen verification; coordinator: tick [x] on M7-7.4.1, .5.1, .5.2, .10.1, .8.2, M7-17.10 (except tag, foundations)
    Acceptance: see accept line; scripts/ferro-check
    Tests: one method test per new method (basic, degenerate pick, slanted at 0°/30°/45°)
    Stable strings added: method ids `column.structural*`, `roof.extrusion*`, `room.separator*` (never renamed once released)
    ```
  - [x] M7-20.2 viewport-render: on-screen check and fixes of the annotation overlay (M7-7.13.7) and of grid / reference plane drawing (M7-7.10.2, M7-7.10.3) @agent-viewport-render · branch `w5/viewport-render` · 45d63cd ✓ verified @agent-app-ui
    - accept: `cargo test -p ferro-scene` and `cargo test -p ferro-app -- annotation datum`; a new `qa/ui/view_annotation.json` run with screenshots: a paper text keeps its screen size while zooming; bold, italic, underline and UPPER show; grid bubbles and reference planes are drawn and pickable at 1:1 and after a 5 km pan
    - verify: app-ui
    ```
    Task: M7-20.2 Annotation and datum drawing on screen   Team: viewport-render   Owner: @agent-viewport-render
    ADR / spec: ADR 0016 §8 (wave 1), ADR 0015 §5   New term/code/verb/format? no
    Scope (may touch): crates/ferro-scene/**, ferro-app/src/{render.rs,scene.rs,camera.rs}, ui/viewport.rs, ui/annotation_overlay.rs + ui/datum_overlay.rs (app-ui reviews)
    Must not touch: tools/** (drawing-tools), registry.rs, qa/ui/** except the new script (qa-release reviews)
    Inputs from: TextNote / Dimension / AnnotationTag / Grid / ReferencePlane bodies (done)
    Outputs to: M7-7.13.8 (text tool previews use the same overlay); M7-16.11 (paper scale)
    Acceptance: see accept line; scripts/ferro-check
    Tests: zoom at the far-origin tolerance edge; empty text; 0°/30°/45° grid
    Stable strings added: none
    ```
  - [x] M7-20.3 bim-model: `create_opening` / `set_opening` become wrappers that place / edit a built-in Basic Door / Basic Window `FamilyInstance` (M7-7.3.9 first half) @agent-bim-model · b688227, 786c8df ✓ verified @agent-families
    - note: done on `w5/bim-model`. Doors and windows are read through `model::opening` (legacy `Opening` body or door / window `FamilyInstance`); offset written as `place_family_instance` does (not for a door with sill 0). Hand-offs, tests that still expect `Opening` bodies or the old element count: app-ui `ferro-app/src/ui/property_grid/tests.rs` (fixture: use the door's type instead of `load_family` types[0]; drop `"opening"` from the kinds lists); interop `ferro-io/src/ifc.rs` (voids loop: read `opening_size` so family doors get `IfcOpeningElement`; renovation test ids shift), `ferro-io/tests/roundtrip.rs:520`, `ferro-revit/src/import.rs` (changed check and tests read `opening_size`); qa-release `ferro-cli/tests/cli.rs` (element count 10 → 14: two families and two types)
    - accept: `cargo test -p ferro-core -- opening family`; `cargo test -p ferro-kernel --test family`; `cargo test -p ferro-cli --test corpus` (bodies within `VERTEX_TOL`; fingerprints updated by qa-release review)
    - verify: families
    ```
    Task: M7-20.3 create_opening / set_opening as family wrappers   Team: bim-model   Owner: @agent-bim-model
    ADR / spec: ADR 0013 (migration section), spec 03/04   New term/code/verb/format? no (command names and arguments unchanged)
    Scope (may touch): crates/ferro-core/src/ops/**, crates/ferro-core/src/model/** except family*.rs (families reviews), docs/foundation/03,04
    Must not touch: ferro-io migrate.rs (M7-20.4), ferro-tools schemas (arguments must not change), corpus files (qa-release)
    Inputs from: built-in families `library/standard/` compiled in core (M7-7.3.9 note)
    Outputs to: M7-20.4: the element written equals `place_family_instance` of the built-in family with the same width / height / sill
    Acceptance: see accept line; scripts/ferro-check
    Tests: door and window on straight wall; curved host → `ferro.opening.curved_host`; width at the wall-length edge; undo
    Stable strings added: none
    ```
  - [x] M7-20.4 interop: file migration `Opening` → `FamilyInstance` of Basic Door / Basic Window, format 9 → 10 (M7-7.3.9 second half) @agent-interop · 8899cd1 (branch `w5/interop`) ✓ verified @agent-families (re-verified after b60cd29)
    - accept: `cargo test -p ferro-io migrate`; a v9 fixture with doors and windows opens, migrates and keeps bodies within `VERTEX_TOL`; `cargo test -p ferro-cli --test corpus`
    - verify: families
    - note: `migrate_openings.rs`; option layers rewritten too; wall bodies of `tests/fixtures/openings.v9.fro.json` within `VERTEX_TOL` and `ferro-cli check` passes on it; a migrated instance equals `place_family_instance` of the same type with `offset` = sill; the offset is omitted only for a sill of 0 when the family default is 0 (doors), so a window with sill 0 keeps 0 (fix after the M7-20.3 report; matches its wrapper)
    ```
    Task: M7-20.4 Opening to FamilyInstance migration   Team: interop   Owner: @agent-interop
    ADR / spec: ADR 0013, format register   New term/code/verb/format? format bump 10 (ADR 0013 covers it)
    Scope (may touch): crates/ferro-io/src/{migrate.rs,fro.rs,json.rs}, ferro-io tests and fixtures, docs/teams/interop.md
    Must not touch: ferro-core ops (M7-20.3); library loading files (M7-7.3.12)
    Inputs from: `place_family_instance` JSON of the built-in families (exists; same contract as M7-20.3)
    Outputs to: qa-release: corpus fingerprints; M7-7.13.6 rebases its later bump on 10
    Acceptance: see accept line; scripts/ferro-check
    Tests: door, window, opening with phase / workset / design option kept; unknown opening kind → error not panic
    Stable strings added: format 10 keys only
    ```
  - lane → M7-7.3.12 families: library loading (leaf above, claim it there); owner families, reviewers ai-agents (tool) and qa-release (packaging)
    - verify: ai-agents
    ```
    Task: M7-7.3.12 Library loading   Team: families   Owner: @agent-families
    ADR / spec: ADR 0013 §12   New term/code/verb/format? no (`list_library_families` named in ADR 0013)
    Scope (may touch): library/**, crates/ferro-core/src/model/family*.rs, a new ferro-io library loader (IO stays out of core), docs/families/**
    Must not touch: ferro-tools/src/lib.rs and ferro-mcp (ai-agents reviews the new tool), packaging/** (qa-release reviews), migrate.rs (M7-20.4)
    Inputs from: `.ffa` reader (M5-25)
    Outputs to: M7-7.3.13.1 and .2: `list_library_families` result (uid, name, category, version, source, preview)
    Acceptance: user family with the same uid overrides the bundled one; higher `version` reports Update available and never reloads; `cargo test -p ferro-io library`; scripts/ferro-check
    Tests: empty / missing ~/.ferro/families, broken .ffa → Failure not panic, equal versions
    Stable strings added: `list_library_families`, result keys
    ```
  - [x] M7-20.5 qa-release: non-author on-screen verification of M7-19.1–.4 and the M7-17.15 check (property grid, Type properties, the four windows) @agent-qa-release · db252dd
    - accept: new `qa/ui/verify_ghost_finish.json` and `qa/ui/verify_properties_windows.json` runs with screenshots, following each `verify:` line; failures filed as bugs to the owning team, not fixed here; `✓ verified @agent-qa-release` added only on a pass
    - verify: viewport-render (re-runs the two scripts)
    ```
    Task: M7-20.5 On-screen verification sweep   Team: qa-release   Owner: @agent-qa-release
    ADR / spec: ADR 0023, ADR 0017 amendment 2, ADR 0022   New term/code/verb/format? no
    Scope (may touch): qa/ui/**, crates/ferro-app/src/ui_script/**, docs/tasks/TREE.md (✓ marks only)
    Must not touch: product code of other teams
    Inputs from: M7-19 merged on m7/wave5
    Outputs to: drawing-tools / app-ui: bug list with screenshots
    Acceptance: see accept line
    ```
  - [~] M7-20.7 app-ui: professional type and grid (owner 2026-11-28: "layout, font, sizes look amateur next to Visual Studio 2026 / Revit"): bundled Noto Sans regular + semibold and Noto Sans Mono, a six-step type scale and a 4-point grid in `theme/` mirrored in `brand/tokens.json`; outlined buttons, dock panels as cards, Ribbon panel merged with its shown tab, View tabs replace the viewport's duplicate dock tab bar; hard-coded font sizes in app-ui files replaced by roles; default dock layout version 3 (AI Console 86 % of its column) @agent-app-ui · branch `m7/ui-typography`
    - accept: `cargo test -p ferro-app -- theme logo units settings_window`, `registry`, `dock`, `ui_smoke -- --ignored`; `viewport_does_not_move_with_the_ribbon` passes with no tab overflowing at 1024 and 1440 pt; a `settings.json` with dock layout version 2 opens in version 3 once; every `qa/ui` script that passes on `m7/wave5` still passes (the viewport rect is unchanged at 1440 × 900); on screen: one face throughout, semibold headings, no text under 11 pt in app-ui panels, no "Viewport" tab above the View tabs
    - verify: qa-release (re-runs `qa/ui/*.json`, compares screenshots; reviews the Options Bar y coordinates moved by 13 pt in `qa/ui/mep_options_bar.json`); ai-agents reviews the scroll-to-end fix in `ui/ai/{mod,view}.rs`
    - coordinator review (2026-11-28): accepted as an app-ui leaf, no ADR (brand tokens and theme, no spec concept). Conditions: the Noto fonts (OFL-1.1) ship with their licence text in `brand/fonts/` and in the app bundle (qa-release reviews `packaging/**`); annotation text (ADR 0016 §8, M7-20.2) keeps its own bundled faces unless viewport-render agrees to share them; changes to `ui/viewport.rs` for the View tabs are reviewed by viewport-render; `app.rs` / `ribbon.rs` / `dock.rs` are hot integration files, so this PR rebases on `m7/wave5` after 5a and before any other app-ui leaf of 5b. M7-20.9 and M7-20.10 follow on the same branch. Update 2026-11-28 (owner): M7-20.7 is the owner's own request and has priority: where it conflicts with older changes on `m7/wave5` (layout, theme, fonts, dock, Ribbon, hard-coded sizes), M7-20.7's version is kept and the older change is dropped; other leaves rebase on it. Its uncommitted TREE text in the main repo is the same leaf: on rebase keep this version and drop that hunk.
  - 5a integration (coordinator check 2026-11-28, `git merge-tree`, nothing merged): all 5a leaves done and verified. Merge order into `m7/wave5`: `w5/drawing-tools`, `w5/viewport-render`, `w5/bim-model`, `w5/interop`, `w5/ai-agents` (contains `w5/families`), `w5/qa-release`: the first five are clean; `w5/qa-release` has one add/add conflict in `qa/ui/draw_structure_roof_room.json`: take the `w5/qa-release` side (drawing-tools' script plus the review's `element_count` asserts). Then M7-20.10–.12 land at once, since the tests they fix fail on the merged tree.
  - 5b (after 5a is merged into `m7/wave5`)
  - [ ] M7-20.8 drawing-tools: Push/Pull also by press, drag and release (SketchUp), besides click, move, click; the same for Converted to Direct (M7-19.4, whose `verify:` says "drag its face"); a drag shorter than the click tolerance stays a click (found by qa-release in M7-20.5); small, so it lands before M7-7.13.8 starts (same `tools/**` files) · verify: qa-release
    - note (2026-11-30): done inside M7-24.5 (commit on release, ADR 0030 §4, owner D2); claim M7-24.5, not this leaf
    - accept: `cargo test -p ferro-app method_tests`; a new `ux_push_pull_by_drag -- --ignored` (press on a box top, drag 500 mm, release → one `push_pull_face`, height +500; a 2-pixel drag still starts the click mode); `ux_editing_a_wall_converts_it_on_the_first_push -- --ignored` also passes by drag; on screen: the M7-19.4 `verify:` line done by dragging
    ```
    Task: M7-20.8 Push/Pull by drag   Team: drawing-tools   Owner: @agent-drawing-tools
    ADR / spec: ADR 0012 amendment 2, ADR 0017 amendment 2, docs/tools/push-pull.md   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/tools/**, docs/tools/push-pull.md, docs/teams/drawing-tools.md (lesson)
    Must not touch: ui/viewport.rs pointer dispatch without viewport-render review; qa/ui/** (qa-release reviews a new script)
    Inputs from: M7-20.5 bug report (qa-release worktree screenshots)
    Outputs to: qa-release: re-verify M7-19.4
    Acceptance: see accept line; scripts/ferro-check
    Tests: drag at the click tolerance edge; drag released off the model; Esc during the drag undoes nothing committed
    Stable strings added: none
    ```
  - [ ] M7-20.9 app-ui: Phases window columns Name / Start / End are cut to about 4 characters; columns size to their content with a minimum and the window resizes (found by qa-release in M7-20.5, screenshot `ui-out/verify_properties_windows/17.9-c-two-phases.png` in the qa-release worktree) (blocked: M7-20.7, same files `ui/manage_windows.rs`) · verify: qa-release
    - accept: `cargo test -p ferro-app manage_windows`; `scripts/ui-run qa/ui/verify_properties_windows.json` shows full phase names ("Existing", "New Construction") and Start / End at 1024 and 1440 pt
    ```
    Task: M7-20.9 Phases window column widths   Team: app-ui   Owner: @agent-app-ui
    ADR / spec: ADR 0010 (layout), M7-20.7 type scale   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/ui/manage_windows.rs and its tests, docs/teams/app-ui.md (lesson)
    Must not touch: qa/ui/** (qa-release owns verify_properties_windows.json), phase commands in ferro-core (bim-model)
    Inputs from: M7-20.7 fonts and type roles (column widths measured with them); M7-20.5 bug + screenshot 17.9-c-two-phases.png (qa-release worktree)
    Outputs to: qa-release: re-run verify_properties_windows.json and tick M7-17.15
    Acceptance: `cargo test -p ferro-app manage_windows`; `scripts/ui-run qa/ui/verify_properties_windows.json` shows "Existing", "New Construction" and Start / End in full at 1024 and 1440 pt; scripts/ferro-check
    Tests: empty phase list, a 60-character phase name (column grows to a maximum, then ellipsis with tooltip), window at minimum size
    Stable strings added: none
    Lessons hit / new lesson for team doc: table columns size to measured content, never a fixed width
    ```
  - cleanup after M7-20.3 (tests and readers that still expect `Opening` bodies; each lands right after `w5/bim-model` merges into `m7/wave5`)
  - [x] M7-20.10 app-ui: `ferro-app/src/ui/property_grid/tests.rs`: fixture uses the door's own type instead of `load_family` types[0]; `"opening"` dropped from the kinds lists (blocked: M7-20.3 merge, M7-20.7) @agent-app-ui · branch `m7/app-ui-property-grid-tests` · verify: bim-model · ✓ verified @bim-model (2026-12-01: on `m7/app-ui-property-grid-tests` d4d9f04 merged with `m7/interop-ifc-family-doors` 2a0c02c, `cargo test -p ferro-app property_grid` 6 pass, `properties_and_manage_windows_draw_headless -- --ignored` passes; fixture takes the door type from `create_opening`'s output, no `"opening"` kind left)
    - done (7b11180, merged into `m7/wave5`): door / window family instances get Position / Width / Height / Sill rows edited through `set_opening` (`property_grid.rs`, a real bug the tests showed); on `m7/wave5` (4f21179) `cargo test -p ferro-app property_grid` 6 pass + `properties_and_manage_windows_draw_headless -- --ignored` passes; `registry` 19, `theme` / `logo` / `units` / `settings_window`, `ui_smoke -- --ignored` pass
    - accept: `cargo test -p ferro-app property_grid`
    ```
    Task: M7-20.10 Property grid tests after family doors   Team: app-ui   Owner: @agent-app-ui
    ADR / spec: ADR 0013 (migration), M7-20.3 note   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/ui/property_grid/tests.rs (property_grid.rs only if a test shows a real bug)
    Must not touch: ferro-core (bim-model), the `opening` reader `model::opening`
    Inputs from: M7-20.3 (b688227): `create_opening` writes a Basic Door / Basic Window `FamilyInstance`; the door's type is the one `create_opening` made
    Outputs to: bim-model: verification
    Acceptance: `cargo test -p ferro-app property_grid`; scripts/ferro-check
    Tests: fixture takes the door's own type, not `load_family` types[0]; kinds lists without `"opening"`; a legacy `Opening` file still shows its rows
    Stable strings added: none
    ```
  - [x] M7-20.11 @agent-interop interop: readers of family doors and windows: `ferro-io/src/ifc.rs` voids loop reads `model::opening` / `opening_size` so a family door gets its `IfcOpeningElement` (renovation test ids updated); `ferro-io/tests/roundtrip.rs:520` expects `family_instance` not `Opening`; `ferro-revit/src/import.rs` changed check and tests read `opening_size` (blocked: M7-20.3 merge; rebase on M7-20.4) · done b2fa1b1, be7b7f0 · verify: families ✓ verified @agent-families
    - accept: `cargo test -p ferro-io` and `cargo test -p ferro-revit`; an IFC export of the corpus house has one `IfcOpeningElement` + `IfcRelVoidsElement` + `IfcRelFillsElement` per door and window
    ```
    Task: M7-20.11 IFC / round trip / Revit readers of family doors   Team: interop   Owner: @agent-interop
    ADR / spec: ADR 0013, ADR 0013 IFC mapping, M7-20.3 note   New term/code/verb/format? no (format 10 comes from M7-20.4)
    Scope (may touch): crates/ferro-io/src/ifc.rs (+ ifc/**), crates/ferro-io/tests/roundtrip.rs, crates/ferro-revit/src/import.rs and its tests, docs/teams/interop.md (lesson)
    Must not touch: ferro-core `model::opening` (bim-model reviews if a reader is missing), migrate.rs beyond what M7-20.4 merged
    Inputs from: M7-20.3: `model::opening` / `opening_size` read both the legacy `Opening` body and door / window `FamilyInstance`s; M7-20.4: format 10
    Outputs to: families: verification; M7-7.3.10 (IFC per category) builds on the voids loop
    Acceptance: `cargo test -p ferro-io` and `cargo test -p ferro-revit`; IFC export of the corpus house has one `IfcOpeningElement` + `IfcRelVoidsElement` + `IfcRelFillsElement` per door and window; renovation test ids updated; scripts/ferro-check
    Tests: family door, legacy `Opening` from a v9 file, door with sill 0 and window with sill, door on a demolished wall (renovation)
    Stable strings added: none
    ```
  - [x] M7-20.12 qa-release: `ferro-cli/tests/cli.rs` element counts 10 → 14 (two built-in families and two types) and corpus fingerprints regenerated for the family doors and windows @agent-qa-release · 4d553cf · verify: bim-model ✓ verified @agent-bim-model
    - accept: `cargo test -p ferro-cli`; `scripts/ferro-check`
    ```
    Task: M7-20.12 CLI counts and corpus fingerprints after family doors   Team: qa-release   Owner: @agent-qa-release
    ADR / spec: ADR 0013, M7-20.3 note   New term/code/verb/format? no
    Scope (may touch): crates/ferro-cli/tests/cli.rs, crates/ferro-cli/tests/corpus/* fingerprints, qa/ui/draw_structure_roof_room.json
    Must not touch: ferro-core, ferro-io
    Inputs from: M7-20.3: two built-in families and two family types added per model with a door and a window (10 → 14 elements); M7-20.4 format 10
    Outputs to: bim-model: verification; every team: a green corpus on m7/wave5
    Acceptance: `cargo test -p ferro-cli`; `ferro-cli run` + `ferro-cli check` on each corpus script; scripts/ferro-check
    Tests: counts 14 and 14 + 4 + 1 in the journal lines; a fingerprint diff limited to the door / window elements and their families; the `element_count` asserts of `qa/ui/draw_structure_roof_room.json` re-checked, since a window from `create_opening` now also adds its family and type
    Stable strings added: none
    ```
  - lane → M7-7.13.8 drawing-tools (blocked: M7-20.1, M7-20.2, M7-20.8; leaf above, claim it there); adds `ToolKind::Tag`; the in-place editor is drawn by the overlay (viewport-render reviews), Annotate Ribbon `run:` rows (app-ui reviews) · verify: qa-release
    ```
    Task: M7-7.13.8 Text, Dimension, Tag tools   Team: drawing-tools   Owner: @agent-drawing-tools
    ADR / spec: ADR 0016 §9, ADR 0012   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/tools/**, ui/handles.rs, docs/tools/{text,dimension,tag}.md
    Must not touch: annotation_overlay.rs / viewport.rs (viewport-render reviews), registry.rs (app-ui reviews)
    Inputs from: create_text_note, create_dimension, create_annotation_tag(s) (M7-7.13.2–.5); overlay (M7-20.2)
    Outputs to: M7-7.13.9 radial menu; M7-7.13.11 corpus
    Acceptance: `cargo test -p ferro-app method_tests`; ui-run script: Text 4 methods with Tab, Enter new line, ✓ / Ctrl+Enter commits, Esc rule; a dimension between two walls; a tag on a door; grips move them
    Tests: empty text, Vietnamese text, dimension of collinear points (degenerate)
    Stable strings added: method ids `text_note.*`, `dimension.*`, `tag.*`
    ```
  - lane → M7-7.3.13.2 app-ui: Library dock panel (blocked: M7-7.3.12; leaf under M7-7.3.13) · verify: qa-release
  - 5c (after 5b)
  - lane → M7-7.3.13.1 drawing-tools: family placement tool (blocked: M7-7.3.12, M7-7.13.8; leaf under M7-7.3.13) · verify: families
  - [ ] M7-20.6 drawing-tools: foundation drawing methods (isolated: click and at grid intersections; wall: pick walls; slab: sketch / pick walls), their Ribbon rows become tools (app-ui reviews); tools snap to reference planes (M7-7.10.3) (blocked: M7-7.3.13.1) · verify: qa-release
    - accept: `cargo test -p ferro-app method_tests`; ui-run: a window over grids places one isolated foundation per intersection; picking 4 walls gives 4 wall foundations; a line snaps to a reference plane

- [ ] **M7-21 Properties: "Flip hand" has no checkbox on doors and windows** (bug; "Flip facing" on the same instance shows one) · app-ui · verify: qa-release · not assigned yet
  - context: the `FAMILY_INSTANCE` rows in `crates/ferro-app/src/ui/property_grid.rs` declare both flips the same way (`RowValue::Bool`, edited through `set_family_instance`), see commit 7b11180 on branch `m7/app-ui-property-grid-tests` (door / window rows edited through `set_opening`); `FamilyInstance.flip_hand` skips serialising when false, like `flip_facing`
  - scope: find why the "Flip hand" row of a door or window family instance draws without a checkbox, fix it in the property grid, and add a test that pins both flip rows as checkboxes for a door and a window placed by `create_opening`; ticking it is one undo step and flips the instance's hand in the viewport
  - accept: `cargo test -p ferro-app property_grid` passes with the new test; ui-run (ADR 0023): select a door and a window, both "Flip facing" and "Flip hand" show checkboxes, ticking "Flip hand" swaps the hinge side on screen and Ctrl+Z restores it (screenshots attached)
  ```
  Task: M7-21 Flip hand checkbox   Team: app-ui   Owner: (not assigned)
  ADR / spec: ADR 0013 §4 (flip_hand), ADR 0022 (registry), ADR 0023 (ui-run)   New term/code/verb/format? no
  Scope (may touch): crates/ferro-app/src/ui/property_grid.rs, crates/ferro-app/src/ui/property_grid/tests.rs, qa/ui script for the check, docs/teams/app-ui.md (lesson)
  Must not touch: ferro-core (if the cause is in a command or the model, stop and ask the coordinator for a bim-model or families leaf)
  Inputs from: commit 7b11180 (branch m7/app-ui-property-grid-tests)
  Outputs to: qa-release (verify)
  Acceptance: see accept line
  Tests: both flips on door and window; one undo step
  Stable strings added: none
  ```

- [ ] **M7-22 View Cube parity and Perspective / Orthographic** ([ADR 0028](../decisions/0028-view-cube-and-projection.md), owner request 2026-11-30 items 1–2) · order: .1 → (.2 ∥ .3) → .4 → .5 → .6 · verifier never the author
  - [x] M7-22.1 coordinator: ADR 0028 accepted 2026-11-30 with the owner's decisions; D-97 and glossary terms *Orthographic*, *Orient to view*, *Orient to a plane*, *Orbit style switch*; leaves @coordinator · branch `m7/coord-owner-1130`
  - [ ] M7-22.2 viewport-render: the cube as a real 3D box (fixed perspective, shading, foreshortened labels, compass ring N/E/S/W, back faces culled); hit test and drawing share one projection (ADR 0028 §1) · may start before acceptance (bug fix) · verify: app-ui
    - scope: `crates/ferro-app/src/ui/view_cube.rs`, `docs/tools/view-cube.md`, `docs/teams/viewport-render.md` (lesson) · must not touch: `ui/registry.rs` (app-ui)
    - accept: `cargo test -p ferro-app view_cube` (new: vertical edges converge in a 30° pitch view; every sampled point of each of 26 regions hits that region; back faces never hit); ui-run screenshots at Home, Top, a corner and 0° / 30° / 45° orbits show a box, not a hexagon
  - [ ] M7-22.3 viewport-render: Revit command set: adjacent-face triangles and roll arrows face-on, ring drag and letters, right-click context menu with *Go Home*, *Save View*, *Lock to Selection*, *Perspective* / *Orthographic*, *Set Current View as Home*, *Set View as Front*, *Reset Front*, *Orient to View ▸*, *Orient to a Direction ▸*, *Orient to a Plane…*, *Show Compass*, *Options…* (ADR 0028 §2); orbit style switch under the ring (§3) · verify: drawing-tools
    - scope: `ui/view_cube.rs`, `camera.rs`, `ui/viewport.rs` (pick for *Orient to a Plane*; drawing-tools reviews) · registry entries handed to M7-22.4
    - accept: `cargo test -p ferro-app view_cube` (roll ±90°, triangles only face-on, orient to a 30° face and a vertical face 5 km from the origin looks straight at it); ui-run: right-click the cube, each entry works with screenshots
  - [ ] M7-22.4 app-ui: registry entries and keymap targets for every cube command (Type to Search synonym "Parallel Projection"); Ribbon View tab *Graphics* toggle Perspective / Orthographic; View Control Bar control runs the same entry; Settings → View Cube section (size, idle opacity, position, keep upright, snap to closest, fit on change) (blocked: M7-22.3) · verify: viewport-render
    - scope: `ui/registry.rs`, `ui/ribbon.rs`, `ui/view_control_bar.rs`, `settings_window.rs`, `app_settings.rs`, `keymap.rs`
    - accept: `cargo test -p ferro-app registry` (every cube command registered); ui-run: View tab toggle flips projection, Ctrl+Z restores it
  - [ ] M7-22.5 viewport-render + drawing-tools reviewer: projection as view state: toggle is one `set_view` of `camera.projection`; plan and section views orthographic only (perspective disabled with reason); new 3D views orthographic; switch keeps target and visible height; orthographic zoom to cursor, no near clip, picking and `ferro-snap` with parallel rays from one ray function (ADR 0028 §4) (blocked: M7-22.4) · verify: drawing-tools
    - scope: `camera.rs`, `render.rs`, `ui/viewport.rs`, `crates/ferro-app/src/app/views.rs` (app-ui reviews); `crates/ferro-snap/**` only through drawing-tools review
    - accept: `cargo test -p ferro-app camera` (switch keeps visible height; parallel ray pick on a face 5 km out); `cargo test -p ferro-snap`; ui-run: draw a wall endpoint snap in an orthographic 3D view
  - [ ] M7-22.6 qa-release: `qa/ui/verify_view_cube.json` (every ADR 0028 row, both projections, both orbit styles) by a non-author; corpus view with `projection: parallel`; `ferro-cli check` (blocked: M7-22.2–.5)
- [ ] **M7-23 Properties palette in Revit's layout** ([ADR 0029](../decisions/0029-properties-palette-revit-layout.md), owner request 2026-11-30 item 3) · order: .1 → .2 → (.3 ∥ .4 ∥ .5) → .6
  - [x] M7-23.1 coordinator: ADR 0029 accepted 2026-11-30 with the owner's decisions; D-98 and glossary *Properties palette*; leaves @coordinator · branch `m7/coord-owner-1130`
  - [x] M7-23.2 bim-model: `ParameterGroup` adds `Construction`, `Graphics`, `Phasing`, `Text`, `Mep`; `label()` (Revit UI names); built-in definitions regrouped (phases → Phasing); spec 03 @agent-bim-model · dcb87ef, da8998f · verify: interop ✓ verified @interop
    - scope: `crates/ferro-core/src/model/parameter_definition.rs`, `docs/foundation/03-*` · accept: `cargo test -p ferro-core parameter` (old JSON loads; every built-in key has a group; `label()` covers every variant)
  - [ ] M7-23.3 app-ui: property grid layout of ADR 0029 §1–§4: Type Selector, filter + *Edit Type*, grouped framed collapsible sections, indented two-column name | value, shared splitter, Revit labels per field, fixed rows of `properties.rs` moved into groups, references by name (blocked: M7-23.2) · verify: bim-model
    - scope: `ui/properties.rs`, `ui/property_grid.rs`, `ui/property_grid/**`, `ui/structure_props.rs`
    - accept: `cargo test -p ferro-app property_grid` (new `every_row_has_a_group_and_a_readable_label`, M7-17.4 round trip still green); ui-run: select a wall: Constraints first, "Base Constraint = Level 1", "Unconnected Height = 3000", groups collapse and stay collapsed
  - [ ] M7-23.4 app-ui: Material panel and material editor in Material Browser tabs (Identity · Graphics · Appearance · Physical · Thermal · Cost · Environmental), each a grouped grid (ADR 0029 §5) (blocked: M7-23.3) · verify: bim-model
    - scope: `material_editor.rs`, `ui/materials.rs` · accept: `cargo test -p ferro-app material`; ui-run: open a material, every tab shows named rows; editing λ still changes the wall type U-value
  - [ ] M7-23.5 interop: Revit add-in and IFC map the new groups (`Phasing`, `Construction`, `Graphics`, `Text`, `Mechanical`) (blocked: M7-23.2) · verify: bim-model
    - accept: `cargo test -p ferro-revit`, `cargo test -p ferro-io ifc`; C# builds in CI
  - [ ] M7-23.6 qa-release: `qa/ui/verify_properties_revit.json` on a wall, floor, door, column, room and a mixed selection, screenshots side by side with the Revit reference list in ADR 0029 §4 (blocked: M7-23.3–.5)
- [ ] **M7-24 Freeform editing on every element** ([ADR 0030](../decisions/0030-freeform-editing-on-every-element.md), owner request 2026-11-30 item 4) · order: .1 → (.2 ∥ .3) → (.4 ∥ .5 ∥ .6) → .7 → .8 → .9; tool gaps .10–.13 in the same wave (owner D4); family editing .15 → (.16 ∥ .17)
  - [x] M7-24.1 coordinator: ADR 0030 accepted 2026-11-30 with the owner's decisions; D-99, glossary *Sub-element*, *Shape handle*, *Family freeform editing*; verbs of §8 named; leaves @coordinator · branch `m7/coord-owner-1130`
  - [x] M7-24.2 drawing-tools: audit, no code: run each row of ADR 0030 §8 and owner item 4 a–d on a wall, floor, column and Form in the app; record works / partly / missing with screenshots in `docs/tools/` briefs; reports what M7-19.4 already covers · verify: qa-release @agent-drawing-tools · branch `m7/drawing-freeform-audit` · commit f723b16 ✓ verified @agent-qa-release (46cdffc; 4a–4d spot-checked on 4f21179; note: some `open` reopens in the audit runs failed "database is locked", a ui_script fixture-copy bug, so those cases ran on the previous case's state; results unaffected)
    - accept: a table per tool in the briefs, each line with a screenshot path under `ui-out/`; gaps filed back to the coordinator
    - result: `docs/tools/freeform-audit.md` on `m7/drawing-freeform-audit`; gaps decided in ADR 0030 amendment 1 (2026-12-01) and filed as M7-24.4 / .5 / .6.1 / .6.2 / .10 / .10.1–.10.2 / .18–.22
  - [x] M7-24.3 bim-model: `set_geometry_source` direct for columns, beams, foundations, stairs, railings (category and type kept, quantities from the solid); family instances go through M7-24.15–.17 (owner D1); MEP curves stay parametric @agent-bim-model · 97c5e4e · verify: core-geometry ✓ verified @core-geometry
    - scope: `crates/ferro-core/src/ops/geometry_source.rs`, tests · accept: `cargo test -p ferro-core geometry_source` (each new body converts and reverts in one undo step; a column's volume equals its solid)
  - [x] M7-24.4 drawing-tools: sub-element editing (ADR 0030 §2): pre-highlight vertex / edge / face, Tab cycling, click / Shift / Ctrl / box / double-click / triple-click selection, Move / Rotate / Scale on sub-selections, arrow-key axis locks and edge-parallel lock (rotate / scale of sub-elements wait for M7-24.7); **entry (ADR 0030 amendment 1 §1, §3):** double-click a wall / floor / roof / ceiling enters Element editing, not Type editing; *Edit Type* button on the banner opens Type editing; first sub-element edit converts through M7-19.4; Ctrl+click adds, Shift toggles, Ctrl+Shift removes · verify: core-geometry @agent-drawing-tools · branch `m7/drawing-subelement` · commit a8afa31, b69ffc2, 3beb9a8 (ui-run: the corner move stays a refusal; accept line "move a top corner 500 mm up" open until M7-24.7, decided by Brain 2026-12-01; top edge 500 mm up commits) · verify: viewport-render (app-ui reviews app.rs, type_edit.rs, handles.rs, ux_tests.rs)
    - scope: `crates/ferro-app/src/tools/**`, `crates/ferro-snap/**`, `ui/viewport.rs` pick dispatch (viewport-render reviews)
    - accept: `cargo test -p ferro-app tools::` (new `ux_tab_cycles_face_edge_vertex`, `ux_move_edge_along_its_own_axis`, `ux_arrow_locks_xyz`); ui-run: double-click a wall, Tab to a top corner, move it 500 mm up on Z; `ux_double_click_wall_enters_element_editing`, `ux_edit_type_button_enters_type_editing`, `ux_ctrl_click_adds_sub_element`
  - [~] M7-24.5 drawing-tools: drags commit on release (ADR 0030 §4, owner D2) for Push/Pull, Move, shape handles, Rotate, Scale: ghost only while held, full snapping and inference, typing while held fixes the exact value, release commits one transaction, Esc while held cancels; click-move-click kept; Ctrl new starting face; double-click repeats the last distance; **shape tools stay active after a commit** (ADR 0030 amendment 1 §2), Esc / Space back to Select; includes M7-20.8 (ui-run acceptance blocked: M7-24.18) · verify: qa-release @agent-drawing-tools · branch `m7/drawing-drag-commit`
    - accept: `cargo test -p ferro-app method_tests`; `ux_push_pull_by_drag` (press on a box top, drag 500 mm, release → one `push_pull_face`, height +500; 2-pixel drag stays a click), `ux_typed_value_while_held_commits_exactly_on_release`, `ux_document_unchanged_during_drag`, `ux_esc_while_held_commits_nothing`, `ux_drag_snaps_to_endpoint_of_another_element`, `ux_push_pull_stays_active_and_double_click_repeats`; ui-run with `press` / `move` / `text` / `release` (M7-24.18)
    - [ ] M7-24.5.1 core-geometry: `algo::push_pull` with "new starting face" (ADR 0030 amendment 1 §10): the face's boundary stays as a ring, new side faces are created, pushed face keeps its id; lineage reports the created faces · may start now · reviewer: kernel · verify: drawing-tools
      - scope: `algo/push_pull.rs`, `ops/form_commands.rs` tests · accept: `cargo test -p ferro-core push_pull` (box top pushed 500 with the flag → 6 + 4 faces, volume +, the old top boundary still an edge ring; without the flag unchanged behaviour; push inward with the flag makes a pocket step; 0° / 30° / 45°, 5 km, distance at `VERTEX_TOL`)
    - [ ] M7-24.5.2 bim-model: `push_pull_face` argument `new_start_face: bool` (default false, skipped when false) passed to `algo::push_pull`; refused with `ferro.model.wrong_type` on the semantic path; journal and change format carry it (blocked: M7-24.5.1) · verify: drawing-tools
      - scope: `ops/commands.rs` (`PushPullFace`), scenario tests · accept: `cargo test -p ferro-core scenario` (old journals without the field replay unchanged; flag on a parametric wall refused; undo / redo)
    - [ ] M7-24.5.3 ai-agents: `push_pull_face` MCP schema and `gen_python` gain `new_start_face` (blocked: M7-24.5.2) · verify: drawing-tools
      - scope: `crates/ferro-tools/**`, `python/**` · accept: `cargo test -p ferro-tools` schema snapshot; Python stub regenerated
  - [ ] M7-24.6 drawing-tools + core-geometry: draw on a face splits it for every Line / Arc variant / Rectangle / Circle / Polygon on Direct elements and Forms; arcs stay one curve edge (ADR 0030 §5); the audit confirmed arc imprint is missing (ADR 0030 amendment 1 §4), so the work is two PRs · verify: kernel
    - scope: drawing-tools `tools/**`; core-geometry `algo/imprint.rs`, `ops/form_commands.rs` (split as two PRs if both change)
    - accept: `cargo test -p ferro-core imprint` (edge-to-edge arc splits a face; 0° / 30° / 45° faces; 5 km); ui-run: arc across a wall face, Push/Pull one half 300 mm
    - [x] M7-24.6.1 core-geometry: `CurveEdge` (ADR 0030 amendment 2): `Body.curve_edges` (file key `curve_edges`, additive), `algo::imprint_curves` (lines + arcs), `imprint_face` optional `curves: CurveChain` (exactly one of `points` / `curves`), rebuild / split / validate rules, `Lineage` for split curve edges; spec 02 / 03 note @core-geometry · branch `m7/core-arc-imprint` · reviewers: interop (format: `FORMAT_VERSION` 10 → 11, no-op `v10_to_v11` in `migrate.rs` committed by interop on the same branch), kernel; qa-release updates corpus fingerprints that print the format number · done 2d67970, format 11 in 61982b5 · verify: kernel
      - scope: `topo/body.rs`, `algo/imprint.rs`, `ops/form_commands.rs`, tests · accept: `cargo test -p ferro-core -- imprint curve_edge` (edge-to-edge arc on a face → two faces sharing one `CurveEdge`; a second imprint across it splits it into two with lineage; validate fails on a moved facet vertex; old files load; round trip keeps `curve_edges`; a format-10 file migrates; the format-11 fixture loads and `FORMAT_VERSION` is 11; 0° / 30° / 45° faces; 5 km; arc tangent to an edge; radius at `SHORT_CURVE_TOL`)
      - ✓ verified @kernel (49f1d5e: `imprint curve_edge` 24 ok, `form_tests` 10 ok, ferro-kernel 47 ok, `ferro-core kernel` 27 ok; ferro-cli box 4×3×1 m + half-disc arc edge to edge on the top + push_pull 300 → 12.47 m³, one curve edge saved under `curve_edges`, check ok 6/6; sweep.rs `..Default::default()` correct: fresh body, no curve edges. MCP schema has no `curves` yet: M7-24.6.3); re-verified @kernel at 61982b5 (format 11, check ok 6/6)
    - [ ] M7-24.6.3 ai-agents: `imprint_face` MCP schema and `gen_python` gain `curves` (blocked: M7-24.6.1) · verify: core-geometry
    - [x] M7-24.6.4 kernel: `snap_body` snaps to the exact curve of a `CurveEdge`; kernel results keep `curve_edges` through booleans where the edges survive @kernel · branch `m7/kernel-curve-edge-snap` (from `m7/drawing-arcs` e6a1208) · done 1e9018c · verify: drawing-tools (owner, 2026-12-01)
      - accept: `cargo test -p ferro-kernel --test curve_edge` (6: arc away from the tool keeps its id, a cut reports `curve_edges_deleted`, the tool's surviving arc is added, snapped by 0.004 / −0.009 it moves exactly, 0.02 stays, deterministic; 0°/30°, 0 and 5 km); `cargo test -p ferro-core snap_body` (4 new: onto the arc, 0.02 beyond, kept on a facet plane, no curve edges unchanged)
    - [x] M7-24.6.5 core-geometry @core-geometry: Push/Pull and Move carry `CurveEdge`s to the new face (ADR 0030 amendment 2 §3): when a face whose boundary holds (part of) a `CurveEdge` is pushed / pulled or moved, the copied boundary on the new face is one `CurveEdge` with the curve translated along the pull vector; the original stays (or is dropped where its edges go); `Lineage.curve_edges_created` records the new one with the source as parent; "Move" = the `move_vertices` / face-move path in core · branch `m7/core-push-pull-curves` (from `m7/core-arc-imprint`) · no new term, file key or format change (reuses `curve_edges`, format 11) · same file as M7-24.5.1 (`algo/push_pull.rs`): land one after the other (blocked: M7-24.6.1) · done 763381d · verify: kernel
      - scope: `algo/push_pull.rs`, `topo/body.rs` if needed · accept: `cargo test -p ferro-core -- push_pull curve_edge` (basic; degenerate: pull to zero, a partial arc on the face boundary, a closed circle face; tolerance edges at `VERTEX_TOL`; 0° / 30° / 45°, 5 km); `ferro-cli run` + `ferro-cli check` on a script that imprints an arc and pushes the half 300 mm (new top boundary is one `CurveEdge`)
      ✓ verified @kernel (8d37321: `push_pull curve_edge` 34 ok; ferro-cli box 4×3×1 m + half-disc `curves` + push_pull 300 → curve_edges_created [[390,165]], 165 at z 1000 and 390 at z 1300, r 1000, 24 facets each, 12.47 m³, check 6/6; extra: pushed back flush → curve_edges_deleted [390], pocket −200 → [[618,165]], 11.687 m³, check ok; scripts/ferro-check: structure, python, fmt, clippy ok; `cargo test --workspace --no-fail-fast` fails only ferro-io `ifc::tests::{house_exports_spatial_structure_and_elements, renovation_status_is_written_for_the_export_phase}` (known, M7-20.11) and `roundtrip::every_element_kind_is_present` (family count; fails the same on base 61982b5))
    - [x] M7-24.6.2 drawing-tools: Arc / Line / Rectangle / Circle / Polygon on Direct elements and Forms send curve segments, not `arc_points` polylines; Arc variants 2-Point, 3-Point, Pie in Tab order (blocked: M7-24.6.1) · verify: core-geometry @agent-drawing-tools · branch `m7/drawing-arcs` (merges `m7/core-arc-imprint`)
      - accept: `cargo test -p ferro-app tools::` (`ux_arc_on_face_is_one_edge`); ui-run: arc across a wall face, Push/Pull one half 300 mm, edge count of the split = 1 arc
  - [ ] M7-24.7 core-geometry: `rotate_geometry`, `scale_geometry` (sub-element transforms) and auto-fold of bent faces into soft triangles (owner D3); failure code for a fold that would self-intersect · verify: kernel
    - scope: `ops/form_commands.rs`, `ops/form_tests.rs`, `topo/**` · accept: `cargo test -p ferro-core form` (vertex move on a box top folds into two triangles; fold refused cleanly when it would self-intersect)
  - [ ] M7-24.8 drawing-tools: shape handles on every planar face, along the face normal, moving the face with `move_geometry` (adjacent faces stretch), replacing the FormFace bounding-box grips (ADR 0030 §3) (blocked: M7-24.5) · verify: qa-release
    - scope: `ui/handles.rs`, `tools/**` · accept: `cargo test -p ferro-app handles`; ui-run: drag a 30° face handle of a Form 200 mm, face count unchanged
  - [ ] M7-24.9 app-ui: Ribbon creates BIM elements, Tool Strip holds shape tools (ADR 0030 §7); registry test that no shape tool sits in a Ribbon create panel · verify: drawing-tools
    - scope: `ui/ribbon.rs`, `ui/tool_strip.rs` (layout), `ui/registry/**` · accept: `cargo test -p ferro-app registry`; ui-run screenshots of each Ribbon tab and the Tool Strip
  - [~] M7-24.10 drawing-tools: tool gaps without new kernel work: Freehand, Rotated Rectangle, Flip Along, Protractor, Axes, Tape guides and rescale, Paint modifiers, **Circle segment count (`12s`, today `segments: None`) and N-sided Polygon inscribed / circumscribed (`6s`)** (ADR 0030 §8, amendment 1 §7); Tape guides and Protractor create `ReferenceLine` / `ReferencePoint` elements (ADR 0003 §1, no new term: `create_guide` is withdrawn, ADR 0030 amendment 1 §8) through M7-24.10.1; Axes through M7-24.10.2 (blocked: M7-24.4, M7-24.10.1 for guides and Protractor, M7-24.10.2 for Axes) · verify: qa-release @agent-drawing-tools · branch `m7/drawing-tool-gaps` · commit 4bc8885, 407845a, 5cd3294, 70a2da2 (open until its child M7-24.10.2 is done; Axes in M7-24.10.2; Paint Ctrl+Shift connected waits for per-face paint M6-3; Tape MCP list waits for the ai-agents schemas)
    - [x] M7-24.10.1 bim-model: `ReferenceLine` and `ReferencePoint` (ADR 0003 §1: category `ReferencePlanes`, saved, selectable, no body, not in IFC, to Revit as vertical reference planes on request) with `create_reference_line` (point + direction, or two points) and `create_reference_point`; move / erase through existing commands; ai-agents adds the MCP schemas and `gen_python` in the same wave; closes the model part of M6-1 @agent-bim-model · a91f9f8, c0eb0c9 · verify: drawing-tools · ✓ verified @drawing-tools (2026-12-01: `cargo test -p ferro-core reference` 17 passed; ferro-cli run of both line forms, a named point, move / rotate / copy / delete: ok, `ferro-cli check` ok; refusals: zero direction and same points `ferro.geom.degenerate`, both / neither / 3 points `ferro.model.invalid_location`, 20 km `ferro.model.out_of_extent` for line and point. Nit: `create_reference_point` without `point` fails at parse (`ferro.cli.tool_error`), not `invalid_location`, since the field has no serde default)
      - scope: `crates/ferro-core/src/model/**`, `ops/**`, spec 03; ai-agents `crates/ferro-tools/**` · accept: `cargo test -p ferro-core reference_line` (create, move, erase, undo; zero-length direction refused with `ferro.geom.degenerate`; 5 km from the origin; old files load); `cargo test -p ferro-tools` schema snapshot
    - [ ] M7-24.10.2 drawing-tools: `ferro-snap` axis frame: the red / green / blue axis inference and the arrow locks use a frame (`Plane`: origin, X, Y) instead of fixed model X / Y / Z; snapping to `ReferenceLine` / `ReferencePoint` and their intersections (ADR 0003 §1.3); the *Axes* tool sets the active view's frame (app state per view, not saved, like `DrawPlane`; *Reset Axes* back to model); Axes picks origin, red, green, or *Align to face* · verify: core-geometry
      - scope: `crates/ferro-snap/**`, `crates/ferro-app/src/tools/**` · accept: `cargo test -p ferro-snap frame` (axis inference along a 30° frame; reset; reference line snaps and intersections); `cargo test -p ferro-app tools::` (`ux_axes_rotated_then_rectangle_aligns`)
    - [ ] M7-24.10.3 viewport-render: draw `ReferenceLine` / `ReferencePoint` (saved since M7-24.10.1, invisible today, so Tape and Protractor results cannot be seen): an overlay like `ui/datum_overlay.rs` in a new `ui/reference_overlay.rs`: a reference line as a thin dashed line clipped to the viewport (infinite), a reference point as a small cross; hover and selection highlight, hit test for picking and window selection; hidden with the `reference_planes` category (Visibility / Hidden categories) and in perspective / orthographic alike (blocked: M7-24.10.1, M7-22.2, M7-22.3 — same viewport files) · reviewer: drawing-tools · verify: drawing-tools
      - scope: `crates/ferro-app/src/ui/reference_overlay.rs` (new), its hook next to `datum_overlay` in `ui/viewport.rs` · accept: `cargo test -p ferro-app reference_overlay` (a line through the view is clipped to the viewport rect at 0°, 30°, 45°; a line parallel to the view direction draws as a point cross; hit test within 4 px; hidden category draws nothing); ui-run: Tape a guide and a Protractor guide on a box, screenshot shows both dashed lines and the guide point
  - [ ] M7-24.11 kernel → bim-model → drawing-tools → ai-agents: Follow Me, Intersect Faces, Outer Shell, Trim, Split, thicken, 3D edge fillet / chamfer (`follow_me`, `intersect_faces`, `outer_shell`, `trim_forms`, `split_forms`, `thicken_faces`, `fillet_edges`, `chamfer_edges`); one child leaf per verb, kernel first for each (kernel may start now on the algorithms; bim-model registers each verb after its kernel PR; drawing-tools after M7-24.4) · verify: core-geometry
  - [ ] M7-24.12 drawing-tools + bim-model: soften / smooth / hide edges (`soften_edges`, Eraser Ctrl / Shift), 3D Text into a Form, *Clean up* (merge coplanar faces), faces from closed edges (soft edges reuse M7-24.7) · verify: qa-release
  - [ ] M7-24.13 viewport-render + drawing-tools: Zoom Window, Previous view, Position Camera, Walk, Look Around; select by type / material in editing (selection part after M7-24.4) · verify: app-ui
  - [ ] M7-24.15 families: family freeform editing (ADR 0030 §1, owner D1): a `Family`'s geometry can become Direct, geometry-driving parameters dropped (identity / data kept), every instance regenerated from it in one undo step, the family link kept; instance count for the warning · verify: bim-model
    - scope: `crates/ferro-core/src/model/family*.rs`, `docs/families/**`; `ops/**` changes reviewed by bim-model · accept: `cargo test -p ferro-core family` (a door family made Direct and pushed 50 mm: both instances change, still `FamilyInstance`s of the same family, one undo restores; data parameters kept)
  - [ ] M7-24.16 drawing-tools + app-ui: double-click a family instance → one-time warning dialog ("Parametric parameters of this family will be lost, and every other instance of this family and its types will change shape too", with the count; *Continue* / *Cancel*), then editing with every freeform tool; Finish saves to the family (blocked: M7-24.15) · drawing-tools owns the entry in `tools/**`, app-ui the dialog in `ui/**` · verify: families
    - accept: `cargo test -p ferro-app` (new `ux_family_edit_warns_once_then_edits`, `ux_cancel_on_warning_changes_nothing`); ui-run: double-click a door, Continue, Push/Pull its panel, both doors change
  - [ ] M7-24.17 interop: Revit add-in writes a Direct family's geometry as family free-form solids so it round-trips; IFC exports the instances with the edited shape (blocked: M7-24.15) · verify: families
    - accept: `cargo test -p ferro-revit`, `cargo test -p ferro-io ifc`; C# builds in CI; a round trip of a freely edited door keeps its family and type names
  - [x] M7-24.18 qa-release: UI driver press / hold / release (ADR 0023 amendment 2; step kinds, no new term): `press` (`at`, `button`, `modifiers`) and `release` (`at`, `button`); a `move` between them drags with the button held; `key` / `text` / `assert` / `screenshot` run while held; `wait_idle` does not wait on a drag the script holds; a script ending with a button held fails; doc in `docs/teams/qa-release.md` · estimate 0.5 day · blocks the ui-run acceptance of M7-24.5 and M7-24.14 · verify: drawing-tools @agent-qa-release · branch `m7/qa-ui-driver` · 6580ba8, 53b906a
    - scope: `crates/ferro-app/src/ui_script/**`, `qa/ui/**`, `docs/teams/qa-release.md` · accept: `cargo test -p ferro-app ui_script` (press + move + release gives the same events as `drag`; hold across steps; held-at-end fails); `qa/ui/hold_grip.json` passes (wall end grip: press, move, assert undo label unchanged while held, release, assert one new undo step) · ✓ verified @drawing-tools (2026-12-01, re-checked on 53b906a: `cargo test -p ferro-app ui_script` 24 passed; `qa/ui/hold_grip.json` PASS 30 steps; `press` with `modifiers`, `release` with `at` work; `mark` is rejected; negative cases fail as specified: held at end, click / open while held, release unheld or wrong button, unknown field. Debug runs exit 101 on quit until M7-24.23 merges)
  - [ ] M7-24.19 app-ui: Properties *Edit free* (and the banner's *Edit freely*) enabled only when the element can convert (one query from bim-model, the same rule as `set_geometry_source`); otherwise disabled with the reason (ADR 0030 amendment 1 §5); since M7-24.3 (97c5e4e) columns, beams, foundations, stairs and railings convert, so the button is enabled for them; family instances (until M7-24.15) and MEP curves show the reason, e.g. "Pipes can't be edited freely" · verify: drawing-tools
    - accept: `cargo test -p ferro-app registry` (enabled on a column, disabled with a reason on a pipe); ui-run: select a column → *Edit free* converts it; select a pipe, hover *Edit free*, reason shown
  - [ ] M7-24.20 drawing-tools: bug (found by M7-24.2): File › Open keeps the running tool (Move stayed active on the reopened file); opening or creating a document ends any tool and edit mode · verify: qa-release
    - accept: `cargo test -p ferro-app tools::` (`ux_open_document_ends_running_tool`)
  - [ ] M7-24.21 app-ui: bug (found by M7-24.2): in type-to-search a Space runs the top match, so a two-word search ("rotated rectangle") starts a command; Space types a space while the search box has text, Enter runs · verify: qa-release
    - accept: `cargo test -p ferro-app search` (two-word query keeps the box open); ui-run screenshot
  - [x] M7-24.22 qa-release: bug (found by M7-24.2, 9 failures in 6 audit runs): ui_script `open` copies the fixture over `<out>/<name>.fro`, the SQLite file the app has open, so a reopen intermittently fails "database is locked" and the case runs on the previous state; copy each `open` to a fresh name (`<stem>-<n>.fro`); lesson in `docs/teams/qa-release.md` · estimate 1 h · verify: ai-agents (reassigned by Brain) @agent-qa-release · branch `m7/qa-ui-driver` · 6f92cea
    - scope: `crates/ferro-app/src/ui_script/**`, `docs/teams/qa-release.md` · accept: `cargo test -p ferro-app ui_script` (opening the same fixture twice in one script reopens cleanly with the fixture's state) ✓ verified @ai-agents (547b77c)
  - [x] M7-24.23 qa-release: bug: DEBUG builds panic on quit after any UI script ("Time shouldn't move backwards"): `ui_script::raw_input` stops adding the script clock once the script has finished, so egui's time jumps back; keep the clock after finish; lesson in `docs/teams/qa-release.md` @qa-release · branch `m7/qa-ui-clock` · verify: drawing-tools · e8f6fc5 · ✓ verified @drawing-tools (2026-12-01: `cargo test -p ferro-app ui_script` 20 passed incl. `time_never_goes_back_after_the_last_step`; debug build `qa/ui/smoke.json` PASS 30 steps exit 0 and `undo_redo.json` PASS exit 0, no panic)
    - scope: `crates/ferro-app/src/ui_script/**`, `docs/teams/qa-release.md` · accept: `scripts/ui-run --debug qa/ui/smoke.json` exits 0; `cargo test -p ferro-app ui_script` (time after the last step never decreases)
  - [ ] M7-24.14 qa-release: `qa/ui/verify_freeform.json` covering owner items 4a–4d and 4f on a wall, floor, column and Form, by a non-author; corpus script with Direct columns, folded faces and a freely edited family; `ferro-cli check` (blocked: M7-24.3–.13, M7-24.15–.23)
- [ ] **M7-25 AI: Claude connection that stays working, local AI by default** ([ADR 0031](../decisions/0031-local-ai-by-default.md), owner request 2026-11-30 item 5, priority) · order: (.1 ∥ .2) now → .3 → (.4 ∥ .5) → .6 → .7
  - [x] M7-25.1 coordinator: ADR 0031 accepted 2026-11-30 with the owner's decisions; D-100 and glossary *AI status*; leaves @coordinator · branch `m7/coord-owner-1130`
  - [x] M7-25.2 ai-agents: bug "connecting Claude does not work": reproduce on a clean macOS account and on the owner's Mac, confirm the root cause (evidence in ADR 0031 Context: Claude Desktop entry points at a dev `ferro-mcp` with a deleted ui-run scratch `FERRO_HOME`), fix: no registration from test runs (§1.1), config health check and *Repair* (§1.2), success only after a real agent call (§1.4); lesson in `docs/teams/ai-agents.md` · may start now (bug, §1.1–§1.2 do not wait for acceptance) · verify: qa-release @agent-ai-agents (2bf7faa) ✓ verified @agent-qa-release
    ```
    Task: M7-25.2 Claude connection root cause and repair   Team: ai-agents   Owner: @agent-ai-agents
    ADR / spec: ADR 0031 §1, ADR 0010 fourth amendment §1–§2   New term/code/verb/format? no
    Scope (may touch): crates/ferro-app/src/ui/ai/**, crates/ferro-app/src/link.rs, crates/ferro-mcp/**, docs/teams/ai-agents.md
    Must not touch: scripts/ui-run (qa-release, M7-25.3), ui/status.rs layout (app-ui reviews)
    Inputs from: owner's Mac state 2026-11-30 (claude_desktop_config.json modified 22:47, .bak of 2026-11-28 kept)
    Outputs to: qa-release: clean-account test (M7-25.7); app-ui: status chip data (M7-25.5)
    Acceptance: cargo test -p ferro-app connect (new: registration_refused_in_test_runs, stale_desktop_entry_is_detected, repair_rewrites_and_keeps_bak); on screen on the owner's Mac: AI panel shows "Claude Desktop · needs repair", Repair, restart Claude Desktop, ask "list Ferro levels" → answer from the open model
    Tests: entry with missing binary; missing FERRO_HOME; other servers kept; Claude Code CLI absent
    Stable strings added: none
    Lessons hit / new lesson for team doc: a test run of the app wrote the user's real agent config
    ```
  - [x] M7-25.3 qa-release: `scripts/ui-run` runs with a scratch `HOME` (and `APPDATA` on Windows) so no agent config is touched; lesson in `docs/teams/qa-release.md` · may start now · verify: ai-agents @agent-qa-release · branch `m7/qa-ui-run-home` · 00ed468 · ✓ verified @ai-agents
    - accept: `scripts/ui-run qa/ui/<any>.json` leaves `~/Library/Application Support/Claude/` and `~/.claude.json` unchanged (checksum before / after in the script's log)
  - [ ] M7-25.4 ai-agents: local AI by default (ADR 0031 §2): first-run background download of the recommended model from Hugging Face with the pinned mirror fallback (same sha256), notice with *Pause* / *Choose another* / *Don't use local AI*, local preferred for the AI Console when ready, default model in Settings → AI, licences in the manifest and *About models* · verify: qa-release
    - scope: `crates/ferro-app/src/local_ai/**`, `ui/ai/**`, `ai.rs` · accept: `cargo test -p ferro-app local_ai` (first-run state machine: probe → download → verify → start; pause / resume across restarts; "don't use" persists; three Hugging Face failures continue the `.part` from the mirror)
  - [ ] M7-25.5 ai-agents + app-ui: AI status chip in the status bar and status card with the automatic test message, latency, *Test again*, *Restart local AI*, per-agent lines including "needs repair" (ADR 0031 §3) (blocked: M7-25.2, M7-25.4) · ai-agents owns the state and card, app-ui the chip in `ui/status.rs` · verify: qa-release
    - accept: `cargo test -p ferro-app ai::status`; ui-run: fresh `FERRO_HOME` with the 2B model pre-seeded → chip "ready", card "Tested · OK"
  - [ ] M7-25.6 qa-release: packaging: `llama-server` per platform in the installer (owner D1), llama.cpp licence in notices, `ferro.mcpb` Desktop Extension built and signed with the app · verify: ai-agents
    - scope: `packaging/**`, `.github/**` · accept: CI artefacts contain `llama-server` and `ferro.mcpb`; installer size reported in the PR
  - [ ] M7-25.7 qa-release: clean-account end to end: install → first run downloads (2B under `FERRO_E2E_LOCAL`) → chip ready → test message OK; Claude Code and Claude Desktop connected in one click each and a tool call creates a wall; by a non-author (blocked: M7-25.2–.6)

## M8 Closed core, project setup, site and analysis (owner requests 2026-11-30 #2 and C)

Order: M7-25 first (priority), then M7-22..M7-24 close; M8-1 (the cut, after M7 closes and after the owner approves execution) before any M8-2..M8-5 code so the new algorithms are never public (ADR 0032 D5a). Research and spikes (M8-3.2, M8-4.2) may run earlier: they write docs and `spikes/` only. Verifier is never the author. ADR 0032 is accepted; nothing on GitHub changes before the owner approves the execution step (M8-1.9).

- [ ] **M8-1 Closed core, open extensions** ([ADR 0032](../decisions/0032-closed-core-open-extensions.md), **Accepted** 2026-12-01: Option B; `ferro-format`, Revit add-in, `ferro-mcp` open; cut after M7, before M8; freemium with the free-forever list) · **every cut leaf is blocked until M7 closes on `main`; nothing changes on GitHub (no visibility change, no new repository, no push of the cut) until the owner approves the execution step (M8-1.9)** · order: (.2 ∥ .8 now) → M7 closes → (.3 ∥ .4 ∥ .5 ∥ .7) → .6 → .9 → .10
  - [x] M8-1.1 coordinator: ADR 0032 (options A–D, Option B chosen, D rejected in alternatives), Free forever, OpenBIM commitment, Trademark; D-101 @coordinator · branch `m7/coord-owner-1130` · verify: qa-release
  - [ ] M8-1.2 qa-release: licence audit of every dependency for closed distribution (`cargo deny` licences; `solidcore` git dependency checked explicitly; NOTICE file for MIT / Apache crates) · may start now (report only) · verify: kernel
    - accept: `cargo deny check licenses` config in the PR; a table of every non-MIT / Apache / BSD licence with its crate and the decision
  - [ ] M8-1.3 qa-release: export script and CI guard: `scripts/export_open.py` (allow-list of the open paths of ADR 0032 Option B, deterministic, dry-run mode that writes the exported tree to a local folder), CI guard failing when a closed path, a closed crate name or a secret pattern would be exported; private-repository plan (name for the owner, settings, branch protection) and `last-mpl-core` tag plan written, not executed (blocked: M7 closes on `main`) · verify: coordinator
    - accept: `python3 scripts/export_open.py --dry-run <dir>` produces only allow-listed paths; tests with a planted closed file and a planted fake secret fail the guard; the open dry-run tree builds `ferro-format`, `ferro-tools`, `ferro-mcp` alone (after .4, .5)
  - [ ] M8-1.4 interop: `ferro-format` crate (serde types of `.fro` and the change format, no algorithms) split from `ferro-core::model` (D2 open) (blocked: M7 closes on `main`) · verify: bim-model
    - accept: `cargo test -p ferro-format` (every corpus file reads and writes back byte-equal); `ferro-core` uses `ferro-format` types; no algorithm in the crate
  - [ ] M8-1.5 ai-agents: `ferro-mcp` as a thin Ferro Link client buildable without the closed crates (D4 open); Python SDK tests against a binary Ferro (blocked: M7 closes on `main`) · verify: qa-release
  - [ ] M8-1.6 qa-release: licence headers and fields: SPDX headers (`MPL-2.0` on open files, `LicenseRef-Ferro-EULA` on closed files), `Cargo.toml` `license` / `publish = false` on closed crates, NOTICE for third-party licences from M8-1.2; public CI on the open subset against binary releases; private CI unchanged (blocked: M8-1.2–.5) · verify: ai-agents
    - accept: a CI check fails on a file with no or the wrong header for its path; `cargo deny` green
  - [ ] M8-1.7 coordinator: docs for the cut, on a branch: README (closed core, open extensions; `last-mpl-core` notice; trademark line), CONTRIBUTING, AGENTS.md ("open-source" → closed core, open extensions), team docs (paths marked exported or not), tool briefs, `ARCHITECTURE-PUBLIC.md`; ADR number clash resolved 2026-12-01 (main's open-core ADR is now `0036-open-core-and-marketplace.md`, D-105); other teams' files still saying "ADR 0010" for services are fixed in M8-1.11; drafts for the owner and a lawyer: `docs/legal/EULA.md` (freemium, D6) and `docs/legal/FREE-TIER.md` (the free-forever list, ADR 0032 §Free forever) (blocked: M7 closes on `main`) · verify: qa-release
  - [ ] M8-1.11 qa-release + ai-agents + interop + app-ui: references to the services ADR say "ADR 0036" instead of "ADR 0010" (renumbered at the 2026-12-01 merge): `docs/services/README.md`, `docs/legal/CLA.md`, `CONTRIBUTING.md`, `docs/foundation/04-operations.md`, `docs/foundation/07-architecture.md`, `python/README.md`, doc comments in `crates/ferro-services/**`, `crates/ferro-app/src/app/{account,marketplace}.rs`, `crates/ferro-mcp/src/plugins.rs`; API map regenerated · each team its own files, one PR each, no behaviour change · may start now · verify: coordinator
  - [ ] M8-1.8 coordinator + owner: trademark (ADR 0032 §Trademark): clearance-search brief and filing brief for the IP attorney (Vietnam IP Office, then Madrid Protocol, classes 9 and 42; word mark and logo), `docs/legal/TRADEMARKS.md` policy draft; owner files · may start now (brief and draft only; no filing without the owner) · verify: app-ui (logo files in `brand/**`)
  - [ ] M8-1.9 owner + qa-release: **execution step** (blocked: owner approval of execution, M8-1.3–.7 verified): owner creates the private repository; push of the full history there; tag `last-mpl-core` on the public repo; first export commit with the new README; licence files switched; team worktrees re-pointed to the private remote; the owner signs off each GitHub action
  - [ ] M8-1.10 qa-release: after the cut, by a non-author: the public repo holds only allow-listed paths and no secret (guard re-run on the real remote), public CI green against the latest binary release, private CI runs the full `scripts/ferro-check`; M8 code may start (blocked: M8-1.9)
- [ ] **M8-6 OpenBIM commitment** (ADR 0032 §OpenBIM commitment; each item needs its ADR before code) · order: .1 → (.2 ∥ .3 ∥ .4) → .5
  - [ ] M8-6.1 coordinator: ADRs for IFC 4.3 import (concept mapping to Ferro elements, failure codes), BCF 3.0 (issues, viewpoints, GUIDs) and IDS 1.0 checking (report shape, `ferro-cli check` integration)
  - [ ] M8-6.2 interop: IFC 4.3 export alongside today's IFC4 (schema switch, IFC 4.3 entities for site / infrastructure where used), validated with buildingSMART's validation service; certification gap list (blocked: M8-6.1) · verify: bim-model
  - [ ] M8-6.3 interop + bim-model: IFC import (IFC4 and 4.3) to native elements where mapped, `Form` in its IFC category otherwise (blocked: M8-6.1) · verify: qa-release
  - [ ] M8-6.4 interop + app-ui: BCF 3.0 file import / export, issue list panel, viewpoint restore (blocked: M8-6.1) · verify: qa-release
  - [ ] M8-6.5 interop + qa-release: IDS 1.0 checker in the app and `ferro-cli check --ids` (blocked: M8-6.1) · verify: bim-model
  - [ ] M8-6.6 qa-release: buildingSMART certification submission when M8-6.2 passes the validation service (owner approves fees) (blocked: M8-6.2)
- [ ] **M8-7 Student contributions (GitHub org `tad-ferro`, owner approved 2026-12-01)** · about 20 BIM students (architects, mostly non-coders). Leaves tagged **`student`** are sized for one student in 1–2 weeks, need no Rust, and each has a reviewing team (`review:`) that verifies (the student never verifies their own leaf). Brain turns each into a GitHub issue; the Vietnamese line is the issue summary. `repo: open` = a path exported to the public SDK repository after the ADR 0032 cut; `repo: private` = a closed path (owner decision S2 below). (blocked for merging: M8-7.0)
  - [ ] M8-7.0 owner: before the first student pull request is merged: a lawyer reviews `docs/legal/CLA.md` (draft v0.1, not binding, D-28 note), the CLA check runs in CI on the student repositories, and the owner decides S1 (which repository students work in) and S2 (access to closed paths: contributor agreement / NDA, or open paths only) · verify: coordinator
  - [ ] M8-7.1 `student` families: door size table: Revit's default door types plus common Vietnamese sizes (cite the TCVN standard and clause where one exists, else "practice") as `docs/families/data/doors.csv` (name, width, height, leaf, frame, source) · VI: Lập bảng kích thước cửa đi (Revit mặc định + kích thước thông dụng ở Việt Nam, ghi rõ nguồn TCVN) · repo: open · review: families
  - [ ] M8-7.2 `student` families: window size table, same columns plus sill height, `docs/families/data/windows.csv` · VI: Lập bảng kích thước cửa sổ kèm cao độ bậu cửa, ghi rõ nguồn · repo: open · review: families
  - [ ] M8-7.3 `student` families: furniture and casework size table for Vietnamese housing (beds, wardrobes, tables, sofas, kitchen cabinets, altar cabinet), with a plan sketch per item, `docs/families/data/furniture.csv` (input for M7-7.12) · VI: Lập bảng kích thước đồ nội thất nhà ở Việt Nam (giường, tủ, bàn, sofa, tủ bếp, tủ thờ) kèm phác mặt bằng · repo: open · review: families
  - [ ] M8-7.4 `student` families: plumbing fixture size table (WC, lavatory, sink, shower, floor drain) with clearances, `docs/families/data/plumbing.csv` (input for M7-14.17) · VI: Lập bảng kích thước thiết bị vệ sinh và khoảng trống sử dụng · repo: open · review: families
  - [ ] M8-7.5 `student` families: add the types of M8-7.1 to `library/standard/doors/basic_door.ffa` (type entries only, copy an existing type and change values); prove in the app that each type places in a wall and flexes without a warning (screenshots) (blocked: M8-7.1) · VI: Thêm các loại (type) kích thước vào family cửa đi Basic Door và kiểm tra từng loại trong app · repo: open · review: families
  - [ ] M8-7.6 `student` families: the same for `library/standard/windows/basic_window.ffa` from M8-7.2 (blocked: M8-7.2) · VI: Thêm các loại kích thước vào family cửa sổ Basic Window và kiểm tra trong app · repo: open · review: families
  - [ ] M8-7.7 `student` drawing-tools: Revit parity check, walls and wall-hosted ([catalog](../catalog/revit-elements.md#walls-and-wall-hosted)): for every row, do it in Revit and in Ferro, mark works / partly / missing with screenshots in `docs/review/parity/walls.md`; drawing-tools updates the catalog from it · VI: Đối chiếu Revit ↔ Ferro cho tường và cửa: làm thử từng cách tạo, ghi chạy được / một phần / thiếu, kèm ảnh · repo: private · review: drawing-tools
  - [ ] M8-7.8 `student` drawing-tools: parity check, floors, ceilings, roofs, openings, `docs/review/parity/floors-roofs.md` · VI: Đối chiếu Revit ↔ Ferro cho sàn, trần, mái, lỗ mở, kèm ảnh · repo: private · review: drawing-tools
  - [ ] M8-7.9 `student` drawing-tools: parity check, circulation and loadable categories (stairs, railings, ramps, furniture), `docs/review/parity/circulation.md` · VI: Đối chiếu Revit ↔ Ferro cho cầu thang, lan can, ram dốc, đồ đạc · repo: private · review: drawing-tools
  - [ ] M8-7.10 `student` drawing-tools: parity check, structure (columns, beams, foundations), `docs/review/parity/structure.md` · VI: Đối chiếu Revit ↔ Ferro cho cột, dầm, móng · repo: private · review: drawing-tools
  - [ ] M8-7.11 `student` drawing-tools: parity check, datums and annotation (levels, grids, reference planes, dimensions, text, tags), `docs/review/parity/datums-annotation.md` · VI: Đối chiếu Revit ↔ Ferro cho cao độ, lưới trục, mặt phẳng tham chiếu, kích thước, ghi chú, tag · repo: private · review: drawing-tools
  - [ ] M8-7.12 `student` app-ui: Revit keyboard shortcuts compared with Ferro's keymap (Revit's default list, Ferro's key, same / different / missing), `docs/review/parity/shortcuts.md` · VI: So sánh phím tắt mặc định của Revit với phím tắt của Ferro · repo: private · review: app-ui
  - [ ] M8-7.13 `student` qa-release: UI script that draws a small house from the student's own plan (levels, walls, doors, windows, floor, roof) by copying `qa/ui/draw_building.json`, run with `scripts/ui-run`, screenshots attached; one file per student is allowed (`qa/ui/student_house_<name>.json`) · VI: Viết kịch bản UI (JSON) vẽ một ngôi nhà nhỏ theo mặt bằng của mình, chạy và đính kèm ảnh · repo: private · review: qa-release
  - [ ] M8-7.14 `student` qa-release: UI script for phases and renovation status (new, existing, demolished; phase filter in a view), `qa/ui/student_phases.json` · VI: Viết kịch bản UI kiểm tra giai đoạn (phase) và trạng thái cải tạo · repo: private · review: qa-release
  - [ ] M8-7.15 `student` qa-release: UI script placing every door and window type of the library along a wall, `qa/ui/student_family_types.json` (blocked: M8-7.5, M8-7.6) · VI: Viết kịch bản UI đặt mọi loại cửa đi, cửa sổ của thư viện lên tường · repo: private · review: qa-release
  - [ ] M8-7.16 `student` qa-release: manual test charter, drawing and modify tools: two hours per tester, every bug filed as a GitHub issue with steps, expected / actual and a screenshot; summary in `docs/review/student-testing/draw-modify.md` · VI: Kiểm thử thủ công công cụ vẽ và chỉnh sửa trong 2 giờ, báo lỗi trên GitHub có các bước tái hiện và ảnh · repo: private · review: qa-release
  - [ ] M8-7.17 `student` qa-release: manual test charter, views, sections, annotation and properties, `docs/review/student-testing/views.md` · VI: Kiểm thử thủ công khung nhìn, mặt cắt, ghi chú và bảng thuộc tính, báo lỗi trên GitHub · repo: private · review: qa-release
  - [ ] M8-7.18 `student` app-ui: first-hour study: a Revit user models a small house with no manual and writes down every moment of confusion (what they tried, what they expected from Revit or SketchUp, what happened), `docs/review/student-testing/first-hour.md` · VI: Người dùng Revit tự dựng nhà nhỏ trong 1 giờ không cần hướng dẫn, ghi lại mọi chỗ bối rối so với Revit / SketchUp · repo: private · review: app-ui
  - [ ] M8-7.19 `student` app-ui: Vietnamese UI glossary: every Ribbon label and common message in English with the Vietnamese term Revit users in Vietnam actually use (and alternatives), `docs/vi/glossary.md`, input for `vi.ftl` (M5-12.4) · VI: Lập bảng thuật ngữ giao diện Anh ↔ Việt theo cách dân Revit ở Việt Nam thực sự gọi · repo: open · review: app-ui
  - [ ] M8-7.20 `student` app-ui: Vietnamese tutorial "Dựng nhà phố 3 tầng đầu tiên" with screenshots, `docs/vi/tutorials/nha-pho.md` · VI: Viết hướng dẫn tiếng Việt có ảnh: dựng nhà phố 3 tầng đầu tiên trong Ferro · repo: open · review: app-ui
  - [ ] M8-7.21 `student` app-ui: Vietnamese tutorial for families: place, change type, edit a family from the library, `docs/vi/tutorials/family.md` · VI: Viết hướng dẫn tiếng Việt về family: đặt, đổi loại, chỉnh sửa family từ thư viện · repo: open · review: families
  - [ ] M8-7.22 `student` ai-agents: Python examples for modelling (grid of columns from a table, walls from a list of points, levels from a floor-to-floor list), commented in English and Vietnamese, `python/examples/modelling/` with a test that runs them headless · VI: Viết ví dụ Python dựng mô hình: lưới cột từ bảng, tường từ danh sách điểm, cao độ tầng từ danh sách · repo: open · review: ai-agents
  - [ ] M8-7.23 `student` ai-agents: Python examples for data (room list to CSV, rename levels and views in batch, door count per level), `python/examples/data/` · VI: Viết ví dụ Python xử lý dữ liệu: xuất danh sách phòng ra CSV, đổi tên hàng loạt, đếm cửa theo tầng · repo: open · review: ai-agents
  - [ ] M8-7.24 `student` ai-agents: AI prompt set in Vietnamese: 20 everyday requests an architect would type in the AI Console, each with the expected result, `docs/vi/ai-prompts.md` (input for M7-10.10) · VI: Soạn 20 câu lệnh tiếng Việt kiến trúc sư hay gõ cho trợ lý AI, kèm kết quả mong đợi · repo: open · review: ai-agents
- [ ] **M8-2 New Project wizard** ([ADR 0033](../decisions/0033-new-project-wizard.md), Proposed) · order: .1 → .2 → (.3 ∥ .4) → .5 → .6
  - [~] M8-2.1 coordinator: ADR 0033; on acceptance D-102, glossary *New Project wizard*, *Project information* @coordinator · branch `m7/coord-owner-1130`
  - [ ] M8-2.2 bim-model: `ProjectInfo` fields of ADR 0033 §2 and `set_project_info` (one undo step), spec 03 (blocked: ADR 0033 accepted) · verify: interop
    - accept: `cargo test -p ferro-core project_info` (old files load; every field round-trips; undo restores)
  - [ ] M8-2.3 interop: format note or bump; IFC `IfcProject` / `IfcBuilding` / `IfcPostalAddress`; Revit `ProjectInfo` built-ins (blocked: M8-2.2) · verify: bim-model
  - [ ] M8-2.4 ai-agents: `set_project_info` schema and `gen_python` (blocked: M8-2.2) · verify: bim-model
  - [ ] M8-2.5 app-ui: the four-page wizard (template and units, levels table with the ceiling-level note, project information, site page placeholder until M8-3.5), Project Information window on the Manage tab; one undo group on *Create* (blocked: M8-2.2) · verify: qa-release
    - accept: `cargo test -p ferro-app wizard` (5 levels named Level 1…5 at 3300 mm steps; *Create now* on page 1 gives the template only; one undo empties the document); ui-run screenshots of each page
  - [ ] M8-2.6 qa-release: `qa/ui/verify_new_project.json` by a non-author; corpus file with project info (blocked: M8-2.3–.5)
- [ ] **M8-3 Site: map, geolocation, site boundary, context** ([ADR 0034](../decisions/0034-site-geolocation-and-context.md), Proposed) · needs M7-7.9.1 Toposolid, M7-7.9.2 base / survey point, M7-7.9.3 planting, M7-7.9.5 property line, M5-4.5 image textures · order: .1 → (.2 ∥ prerequisites) → .3 → (.4 ∥ .5 ∥ .6) → .7 → .8
  - [~] M8-3.1 coordinator: ADR 0034; on acceptance D-103, glossary *Site map*, *Site boundary*, *Geolocation*, *Context*, *Context building*, *Geodata source*, *Attribution*; dependency ADR for `ferro-geo` crates when M8-3.2 names them @coordinator
  - [ ] M8-3.2 interop: research, no product code: compare keyless imagery, DEM, building (with heights) and tree sources for Vietnam and 3 other regions against tad-sitemap's set; licence and terms for desktop use; accuracy and freshness samples; a source table proposal · may start now (docs and `spikes/geo-sources/` only) · verify: coordinator
    - accept: `docs/review/geo-sources.md` with a table per data kind (source, licence, attribution text, keyless?, max zoom / resolution, date, terms allow desktop app?, sample screenshots for 4 sites)
  - [ ] M8-3.3 interop: `ferro-geo` crate: tile fetch and cache, DEM decode and ground filter (port of `SiteCompute`), buildings from OSM / Overture with heights and merge, canopy trees, geocoding, local tangent plane projection; recorded fixtures, no network in tests (blocked: ADR 0034 accepted, M8-3.2, ADR 0032 D5) · verify: core-geometry
    - accept: `cargo test -p ferro-geo` (projection error < 0.1 m at 2 km; Terrarium decode; building height from `building:levels`; centroid de-duplication; offline fixtures)
  - [ ] M8-3.4 bim-model: context building command (`create_context_buildings`: footprints + heights → Forms in `Forms` with `source`, `source_id`, phase Existing), *Refresh* / *Remove context* as one undo group (blocked: M8-3.3, M7-7.9.1) · verify: interop
  - [ ] M8-3.5 app-ui: site map page (wizard page 4 and Manage → *Site*): slippy map, search, pin, north, attribution always visible, *Skip*; radius picker and *Bring context* (blocked: M8-3.3) · verify: qa-release
  - [ ] M8-3.6 drawing-tools: property-line tools as Revit (sketch lines / arcs / pick, closed-loop check; distances and bearings table with misclose) (blocked: M7-7.9.5) · verify: bim-model
  - [ ] M8-3.7 ai-agents: schemas for the new commands; `bring_site_context` agent flow (blocked: M8-3.4) · verify: qa-release
  - [ ] M8-3.8 qa-release: end to end on recorded fixtures: wizard → Da Nang pin → boundary by bearings → context in < 30 s; screenshots; by a non-author (blocked: M8-3.3–.7)
- [ ] **M8-4 Analysis: sun, wind, walkthrough, point cloud** ([ADR 0035](../decisions/0035-analysis-and-tad-tools-port.md), Proposed) · order: .1 → .2 spike → sun (.3, .4) → wind (.5, .6) → walkthrough .7 → point cloud (.8, .9) → .10
  - [~] M8-4.1 coordinator: ADR 0035; on acceptance D-104, glossary *Sun study*, *Sun hours*, *Wind analysis*, *Analysis grid*, *Analysis result*, *Walkthrough*, *Point cloud*; team for `ferro-analysis` (owner decision) @coordinator
  - [ ] M8-4.2 viewport-render: spike `spikes/lbm-wgpu/`: port the D3Q19 LBM-LES step to WGSL compute, cube benchmark Cp against tad-windflow's result, MLUPS on the owner's Mac · may start now (spike, own workspace) · verify: core-geometry
  - [ ] M8-4.3 analysis team: `ferro-analysis` sun: NOAA position, ASHRAE sky, Tregenza SVF, analysis grid on faces, CPU sun hours (blocked: ADR 0035 accepted, ADR 0032 D5) · verify: core-geometry
    - accept: sun position within 0.3° of NOAA tables for Hanoi, Da Nang, Ho Chi Minh City, Oslo on 4 dates; sun hours of a flat open grid = day length ± 10 min
  - [ ] M8-4.4 viewport-render + app-ui: live shadows, sun path, date / time in the View Control Bar, sun hours / irradiance overlays with legend, shadow video (blocked: M8-4.3) · verify: qa-release
  - [ ] M8-4.5 analysis team + viewport-render: wind urban mode in `ferro-analysis::gpu` from the spike; voxelisation of model + context; outputs particles, slices, Lawson comfort, facade Cp (blocked: M8-4.2, M8-3.4) · verify: core-geometry
  - [ ] M8-4.6 wind indoor mode (ports, fans, heat) (blocked: M8-4.5) · verify: qa-release
  - [ ] M8-4.7 viewport-render: walkthrough mode (gravity, step-up, eye height), sky and IBL; shared with M7-24.13 *Walk* / *Look Around* · verify: drawing-tools
  - [ ] M8-4.8 interop: `ferro-pointcloud`: LAS / LAZ into an octree cache (E57 later), dependency ADR first · verify: viewport-render
  - [ ] M8-4.9 viewport-render + drawing-tools: EDL point rendering; plane and cylinder fit tools creating walls, floors, columns, pipes (blocked: M8-4.8) · verify: bim-model
  - [ ] M8-4.10 qa-release: UI scripts and corpus for sun, wind, walkthrough and point cloud by a non-author (blocked: M8-4.3–.9)
- [ ] **M8-5 tad-tools productivity tools** (ADR 0035 §7) · one child leaf per tool when started, team per row · after M8-4.3
  - [ ] M8-5.1 app-ui: annotation align / distribute / untangle (tags, text notes) · verify: drawing-tools
  - [ ] M8-5.2 app-ui + ai-agents: text tools (case, numbering, find and replace, join) on text notes and parameters · verify: bim-model
  - [ ] M8-5.3 core-geometry: BoundaryFill (planar arrangement, click inside → region) for floors, ceilings and filled regions when they exist · verify: kernel
  - [ ] M8-5.4 bim-model: split floors / ceilings by lines, walls / columns by level, beams by grids · verify: core-geometry
  - [ ] M8-5.5 drawing-tools: scatter on curves, faces and terrain; face tiling patterns (rectangle, rhomboid, hexagon, octagon, triangle, zig, arrows) and roof tiling · verify: families
  - [ ] M8-5.6 qa-release: model doctor checks (duplicate marks, wall gaps, wrong levels, off-axis, overlapping lines) in `ferro-cli check` · verify: bim-model
  - [ ] M8-5.7 interop: CAD (DWG / DXF) to BIM by layers (walls, doors, columns, grids…), dependency ADR for a DXF / DWG reader first · verify: bim-model
  - note: later, when sheets exist: sheets, printing, PDF tools, shop drawings, revision clouds; not ported: KeyLockCeiling, Revit-only fixes, TaD Assistant

## Later (from the foundation review)

- [ ] Reality data: point clouds (E57, LAS / LAZ → COPC), splats, scan-to-BIM (F7)
- [ ] Rooms, space boundaries, energy model export (Honeybee / OpenStudio, gbXML) (F8)
- [ ] Time axis, physics, `AnalysisResult` (F9)
- [ ] Layered opinions: options as variants, overrides, sync (F10)

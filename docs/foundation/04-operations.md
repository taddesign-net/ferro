# 4. Operations: commands, transactions, regeneration, failures

This chapter defines **how the model changes**. It is the part most likely to
become technical debt if every contributor invents their own approach, so the
rules are strict.

## 4.1 The one rule (D-17)

> **Nothing mutates a `Document` except a `Command` executing inside a
> `Transaction`.**

UI tools, MCP tools, the Revit bridge, scripts and tests all go through the same
path. This gives undo / redo, validation, AI access, macro recording and a future
collaboration log for free.

## 4.2 Commands

A `Command` is a **serialisable description of an intent**:

```rust
pub trait Command: Serialize + DeserializeOwned {
    const NAME: &'static str;               // "create_rectangle", same as the MCP tool name
    type Output: Serialize;                 // e.g. created ElementIds
    fn execute(&self, tx: &mut Transaction) -> Result<Self::Output, CommandError>;
}
```

Rules:

1. A command name is `verb_noun` in snake_case (chapter 5), and is **identical**
   to its MCP tool name. One command = one MCP tool. No MCP-only logic.
2. Command arguments are plain data (numbers with explicit units, ids as
   `ElementId` or `Uid`, enums). No closures, no references.
3. Commands are **deterministic**: same document + same command = same result.
   (Needed for replay, tests and collaboration.)
4. Commands compose: a command may call other commands inside the same
   transaction.

Form commands on a family instance (ADR 0030 amendment 3 §11, M7-24.25):
`push_pull_face`, `offset_face`, `move_geometry`, `imprint_face`,
`erase_edges` and `erase_faces` (and `rotate_geometry` /
`scale_geometry` once M7-24.25.5 lands) take an instance of a Direct
family as `element`. Face, edge and vertex
ids are the family form's; points and vectors are mapped into the
family's frame; the family's Direct form is edited and every instance of
the family regenerates, in one undo step per command (so amend-after-commit,
ADR 0012 §5, replaces it as one step). Lineage is in the form's id space,
and the output adds `family`. A family that is not Direct fails with
`ferro.family.not_direct`, except that `push_pull_face` still resizes a
parametric door or window through its parameters (width, height, sill).

Level of level-hosted elements (Revit Base Constraint / Level, M7-23.7):
`set_wall`, `set_floor`, `set_column`, `set_beam`, `set_roof`,
`set_ceiling`, `set_stair`, `set_foundation`, `set_railing` and `set_room`
take `level?`, the same key as their `create_*`. The element moves to the
new level with its offsets kept, so it moves by the difference in
elevation; a top constraint (`top_level`) stays. A hosted railing or wall
foundation takes its level from its host and refuses `level`
(`ferro.model.level_from_host`). Unknown ids fail with
`ferro.model.not_found`, other elements with `ferro.model.not_a_level`.

## 4.3 Transactions

Revit's transaction model, simplified:

| Concept | Meaning | Revit |
|---|---|---|
| `Transaction` | An atomic unit of change with a user-visible name. Commit or roll back as a whole. One undo step | `Transaction` |
| `TransactionGroup` | Several transactions merged into one undo step (e.g. a drag gesture) | `TransactionGroup` |
| `SubTransaction` | A nested attempt that can roll back without aborting the parent | `SubTransaction` |

Lifecycle:

```
start("Push/Pull")  →  commands mutate a working copy
                    →  regenerate dependents (4.4)
                    →  collect failures (4.5)
                    →  Error?  roll back everything, report
                    →  else    commit, push undo step, emit DocumentChanged (4.6)
```

Rules:

1. Only one open transaction per document at a time.
2. Reading the document is always allowed; writing only through `&mut Transaction`.
3. Interactive gestures (dragging push-pull) use a `TransactionGroup` so the
   whole drag is **one undo step**, with live preview via repeated
   start / rollback of inner transactions.
4. A command that commits and leaves the document exactly as it was (for
   example `merge_coplanar_faces` with nothing to merge) pushes no undo step
   and writes no journal entry; inside a group it is part of the group.
5. **Ownership** (ADR 0020 §3.4–§3.6). A session may carry an injected
   `OwnershipCheck`, like the kernel. When the commit has no other
   failure, the check is asked about the uids the commands stored. Those
   are the changed elements, each with its workset; the changed
   relationship rows, with every element they link; and for a delete, the
   elements it hosted. A change to the document-level settings asks one
   more fixed key, `project_settings` (ADR 0020 §12). Those settings are
   the project's units and information, and the phases and worksets
   tables. Data that regeneration derives is never asked for,
   but MEP *follow* and fitting edits are, since commands store them.
   A refusal (`ferro.worksharing.*`) rolls the transaction back. Pins are
   judged first and on their own, so owning an element never unpins it.
   With no check, everything is granted. The uids that the check reports
   as committed offline come back in the outcome as `unconfirmed`. None of
   this is document data. Previews and design-option resolution do not
   ask: an edit in an option is asked through its `set_design_option`.
   Undo and redo do not ask either: their uids were granted when they
   first committed, and a sync clears the undo stack.

## 4.4 Regeneration (D-18)

After commands run and before commit, the document **regenerates**:

1. The dependency graph lists, for each element, what it depends on (level,
   host, type, joined elements, referenced datums).
2. Every element whose inputs changed is rebuilt in dependency order (topological
   sort). Cycles are an Error.
3. Computed parameters (area, volume, length) are updated.
4. Regeneration is part of the transaction: if it fails, the transaction rolls
   back.

Revit equivalent: `Document.Regenerate()` and the internal element dependency
graph.

**Milestone 2 implementation** (ADR 0001): walls, floors and openings store
parameters plus a derived `geometry` cache. When a transaction touches a level,
type, wall, floor or opening, `model::generate::regenerate` rebuilds every BIM
element and writes only those whose geometry changed. Straight walls sharing an
end point are mitred; openings cut their host. The dependency graph replaces
this global pass when models grow.

Wave 1 (ADR 0015 §5): stairs, then railings (a hosted railing reads its
stair or floor), then rooms and room separation lines regenerate in the same
pass, rooms last since they read the new bodies of the elements that bound
them. A problem of an element placed in the transaction is an error, except
`ferro.stair.too_steep`, `ferro.room.not_enclosed` and
`ferro.room.redundant`, which stay warnings as in Revit
(`generate::stays_warning`). Deleting a level keeps stairs, rooms and free
railings in place, as walls: a base on it becomes an offset, a top on it a
height.

## 4.5 Failures

Commands and regeneration report problems as `Failure`s, not panics:

| Severity | Effect | Example | Revit |
|---|---|---|---|
| `Warning` | Commit allowed; shown to the user / agent | "Wall overlaps another wall" | Warning |
| `Error` | Transaction rolls back | "Profile is self-intersecting" | Error |

Each failure has a stable `code` (`ferro.geom.self_intersecting_profile`), a
human message, and the affected `ElementId`s. MCP returns failures to the agent
so it can correct itself.

Rules:

1. **No `panic!`, `unwrap()` or `expect()` on user / agent input paths.** Panics
   are for broken invariants only.
2. Failure codes are stable and documented; agents rely on them.

Client codes. Clients of Ferro Link (the Python SDK, ADR 0005) raise these
when the problem is in reaching Ferro, not in a command. They are stable too:

| Code | Meaning |
|---|---|
| `ferro.link.not_open` | No link file: the app is not running |
| `ferro.link.unreachable` | The link file exists but nobody answers on its port |
| `ferro.link.invalid_token` | The app refused the token |
| `ferro.link.timeout` | No answer within the timeout |
| `ferro.link.protocol` | The answer was not one JSON line `{ok, body}` |
| `ferro.tool.failed` | The tool refused without a failure code of its own |

`get_element` on a missing id fails with `ferro.model.not_found`.

Pin code (ADR 0008, chapter 3 §3.13):

| Code | Meaning |
|---|---|
| `ferro.model.pinned` | The transaction would move or delete a pinned element, delete the host of a pinned hosted element, or move / remove a pinned element in an option layer; the first element of the failure is the pinned one. Nothing changed |
| `ferro.model.level_from_host` | `level` was given to an element that takes its level from its host (a hosted railing, a wall foundation); move the host |

Wave 1 element codes (ADRs 0013–0016). Each element's PR adds its codes
to the table of its area, as the ADR proposes them:

| Area | Codes |
|---|---|
| Curves (ADR 0014) | `ferro.geom.invalid_nurbs`, `ferro.geom.fit_failed`, `ferro.geom.no_intersection`, `ferro.geom.fillet_too_large` |
| Families (ADR 0013) | Regeneration (errors: a command that makes a type or instance fail rolls back): `ferro.family.formula_syntax`, `ferro.family.formula_units`, `ferro.family.formula_invalid`, `ferro.family.parameter_cycle`, `ferro.family.plane_cycle`, `ferro.family.unknown_reference`, `ferro.family.invalid_profile`, `ferro.family.empty_form`, `ferro.family.value_out_of_range`, `ferro.family.invalid_definition`. Commands: `ferro.family.category_not_loadable`, `ferro.family.name_conflict`, `ferro.family.duplicate_type_name`, `ferro.family.not_a_family`, `ferro.family.host_required`, `ferro.family.wrong_host` (also `set_family_instance` onto itself or an instance it hosts: a hosting cycle; `set_element_type` to a family whose host kind does not take the instance's host, M7-7.12.41). Warnings: `ferro.family.wrong_host` (a hosting cycle read from a file; regeneration still ends), `ferro.family.host_lost` (face host gone: orphaned in place; work plane gone: back to its level), `ferro.family.parameter_dropped` (reload removed a parameter with values; `set_element_type` to another family without that instance parameter), `ferro.family.not_direct` (a Form command on an instance of a family that is not Direct, ADR 0030 amendment 3 §11). Files (`.ffa`): `ferro.family.unsupported_version`, `ferro.family.invalid_definition`. Rectangle host cuts reuse `ferro.opening.outside_host`, `too_small`, `too_tall`, `overlap`, `curved_host`; `forms` host cuts and family voids without a kernel warn `ferro.kernel.unavailable` |
| Structure and datums (ADR 0015 §5) | `ferro.column.no_height`, `ferro.column.slant_too_flat`, `ferro.beam.too_short`, `ferro.beam.curve_unsupported`, `ferro.grid.too_short`, `ferro.grid.name_taken`, `ferro.reference_plane.degenerate`; profiles reuse `ferro.geom.degenerate` / `ferro.geom.invalid_profile` |
| Work planes (ADR 0037) | `create_work_plane {host: {level} \| {reference_plane} \| {face: {element, face}} \| {plane: {origin, x_axis, y_axis}} \| {points: [a, b, c]}, offset?, name?, view?}` (with `view`, the same step sets that view's work plane), `set_work_plane {work_plane, name?, host?, offset?}`, `set_view` key `work_plane` (`null` clears); deleted with `delete_elements`, which clears the views that point at it. Errors: `ferro.work_plane.degenerate` (collinear or coincident points, a zero or parallel axis), `ferro.work_plane.host_not_planar` (a curved face), `ferro.work_plane.name_taken`; `ferro.reference.invalid` (a face that is not in the element's current body, ADR 0027 §7) |
| References (ADR 0027 §7) | Warning `ferro.reference.lost`: no candidate, the last geometry is kept (a work plane's face host today; `unverified` and `ambiguous` come with M5-29) |
| Foundations (ADR 0015 §5) | `ferro.foundation.zero_size` (a thickness, width or pad under 0.5 mm, a negative heel / toe), `ferro.foundation.no_host` (a wall foundation without a wall), `ferro.foundation.invalid_input` (no kind, inputs missing or belonging to another kind); slabs reuse `ferro.floor.thin` |
| Envelope: floors, roofs, ceilings (ADR 0015 §5) | `ferro.floor.slope_edge` (the slope edge does not exist or is shorter than 0.5 mm; `Slope::through`: no horizontal outline edge), `ferro.roof.open_footprint` (under 3 points, no area, or edge settings not one per edge), `ferro.roof.self_intersecting`, `ferro.roof.concave_footprint` (until a straight skeleton lands), `ferro.roof.no_slope` (a slope-defining edge outside 0°–89°), `ferro.roof.profile_closed`, `ferro.roof.zero_depth`, `ferro.roof.thin`, `ferro.ceiling.open_outline`, `ferro.ceiling.slope_edge`, `ferro.ceiling.thin`, `ferro.model.not_a_roof`, `ferro.model.not_a_ceiling`, `ferro.wall.attach_outside` (warning: a wall attached to a roof is not under it everywhere and keeps its own top). Reused: `ferro.geom.degenerate` (slope steeper than 89°, negative overhang, `cut_off` not above the base, both or neither of `points` / `profile`), `ferro.geom.short_curve` (an edge under 0.5 mm, also where roof planes would meet in one), `ferro.geom.not_planar`, `ferro.geom.self_intersecting_profile`, `ferro.geom.offset_too_large` (thickness folds an extrusion profile) |
| Circulation and rooms (ADR 0015 §5) | `ferro.stair.no_height` (top not above base), `ferro.stair.too_steep` (warning: riser above the type's max or tread below its min), `ferro.stair.run_overlap` (runs overlap in plan with under 2000 mm headroom), `ferro.stair.invalid_run` (no run, run under 0.5 mm long or wide, more landings than gaps, landing outline under 3 points), `ferro.stair.too_few_risers` (fewer risers than runs), `ferro.railing.too_short` (rail under 0.5 mm or 2 points), `ferro.railing.no_host` (the host is gone or cannot host a railing; a warning at regeneration), `ferro.room.not_enclosed` (warning), `ferro.room.redundant` (warning), `ferro.model.not_a_stair`, `ferro.model.not_a_railing`, `ferro.model.not_a_room`; room separation lines use `ferro.geom.short_curve` |
| Annotation (ADR 0016) | `ferro.annotation.empty_text`, `text_too_long` (over 4096 characters), `invalid_text_height` (paper 0.5–100 mm, model 1 mm–100 m), `invalid_text_width` (a wrap width of `VERTEX_TOL` or less), `invalid_text_frame` (`x_dir` / `up` zero or parallel), `leader_too_short` (a leader point within `VERTEX_TOL` of the text or its elbow), `too_many_leaders` (over 16), `not_a_text_note`, `not_taggable` (types, materials, phases, views, design options, levels, annotation; a tag type of another category; no head and no geometry; a blank label key), `invalid_dimension` (too few or too many references for the kind, consecutive points within `VERTEX_TOL`, zero normal, linear without a direction in the plane, a direction on another kind, an unknown or unplaceable anchor, a negative witness gap or extension), `dimension_reference_lost` (warning: an anchor is gone or its element deleted; the last point is kept); plus `ferro.model.not_a_view`, `wrong_type`, `not_found`, `out_of_extent`, `pinned` |
| Form sub-element edits (ADR 0030 §6, M7-24.7) | `move_geometry`, `rotate_geometry`, `scale_geometry`: a planar face bent out of its plane folds into flat pieces joined by soft edges (one smooth group). Refused: `ferro.ops.nothing_selected` (no vertices, edges or faces), `ferro.topo.not_found`, `ferro.model.not_a_form`, `ferro.geom.degenerate` (a face would collapse; a rotation axis without length or an angle that is not a number), `ferro.geom.not_planar` (a bent face with holes, or a curved face bent), `ferro.topo.self_intersecting` (the fold or stretch would make the solid cross itself), `ferro.algo.collapse` (the solid turns inside out), `ferro.ops.invalid_scale` (`scale_geometry` and `scale_elements`: neither `factor` nor `factors`, or a factor zero or not finite) |
| Model curves (ADR 0014 §4) | `ferro.model.invalid_curve_input` (not exactly one of `curves`, `through_points`, `control_points`), `ferro.model.nurbs_unsupported` (retired: no longer raised since NURBS input landed; kept as a stable string), `ferro.model.not_a_model_curve`; warnings `ferro.model.drive_removed` (a driven wall's curve was edited directly; the row is removed), `ferro.model.drive_unsupported` (the driving chain cannot be a wall's location curve; the wall keeps its last curve) |
| MEP (ADR 0019 §9) | Errors: `ferro.mep.invalid_curve` (fewer than two points, a rigid curve that is not a line, a size or type shape that does not fit), `ferro.mep.curve_too_short`, `ferro.mep.size_out_of_range`, `ferro.mep.cannot_connect` (the message names the failing rule), `ferro.mep.connector_in_use`, `ferro.mep.routing_invalid` (a rule naming a family type that is not a fitting of the matching part type), `ferro.mep.not_a_connector`, `ferro.mep.domain_mismatch` (a system type of another domain, a system type on a tray or conduit, seeds without a connector of the domain), `ferro.mep.fitting_not_changeable` (`upgrade_fitting` / `downgrade_fitting`: not an elbow / tee, a tee whose open connectors are not exactly one run end, no rule for the size, or a family that cannot make it; never falls back to a direct connection; gap: the built-in tee takes a branch only at 90° within `ANGLE_TOL`, so `upgrade_fitting` refuses a tilted branch with this code until angled tees exist). A later re-resolve of the node (§7.6: `set_<curve>` on a joined curve, a move with follow, `regenerate_mep_fittings`) keeps a tee whose only open connector is a run end, with its id. Warnings: `ferro.mep.size_rounded`, `ferro.mep.no_fitting`, `ferro.mep.too_many_connections`, `ferro.mep.connection_broken`, `ferro.mep.flow_conflict`, `ferro.mep.systems_overlap`, `ferro.mep.classification_mismatch`, `ferro.mep.system_empty`; MEP warnings stay warnings on elements created in the same transaction. `place_family_instance` with `connect` (§12.3) fails with the `connect_mep` codes of any pair and places nothing; two of its connectors targeting the body of a line curve (no target connector) split the curve, drop the piece between and join each half to its nearer connector, the far half keeping the old far-end rows (amendment 6); a flex curve, a point off the axis, one within `SHORT_CURVE_TOL` of an end, or a single connector on the body fail `ferro.mep.cannot_connect`. Its optional `up` (model coordinates, normalised) tilts a hostless work-plane instance, for a fitting on a sloped run, and regeneration keeps it (amendment 7; an `up` along +Z is stored as none, so the instance keeps following its level); a zero or non-finite `up`, one given with a `host`, or one on a family that is not work-plane hosted fail `ferro.model.invalid_parameter_value`. Families: `ferro.family.mep_invalid` (connector or part type rules of ADR 0019 §4) |
| Views (ADR 0021 §3) | `ferro.model.invalid_view` also for a scale outside 1 to 100 000, a crop region without area (`min < max` by more than `SHORT_CURVE_TOL`), crop on without a region, crop / section box fields on a view type without them, and `design_options` naming something that is not an open design option or two options of one set (nothing changed); `ferro.model.not_hideable` for `hide_categories` of materials, phases, views, design options or worksets |
| Worksets (ADR 0020 §2, §9) | `ferro.model.invalid_workset` (not a workset; an element naming a missing workset at commit; unsetting the default), `ferro.model.workset_name_taken` (names are unique ignoring case and surrounding spaces), `ferro.model.workset_in_use` (deleting a workset with elements and no `move_to`, the default while others exist, or the last one while elements need it), `ferro.model.workset_not_user` (`set_element_workset` on a view, view annotation, family, type, material, phase, option set or workset) |

Script codes. `run_python` (ADR 0005 part 2, §6.2) reports these as the
first failure; failures of the script's last failed tool call follow:

| Code | Meaning |
|---|---|
| `ferro.python.unavailable` | No Python 3.9+ could be started (not installed, wrong `FERRO_PYTHON`, too old) |
| `ferro.python.timeout` | The script ran past `timeout_s`; its process tree was killed, nothing changed |
| `ferro.python.failed` | Uncaught exception or non-zero exit; nothing changed, traceback in `stderr` |
| `ferro.python.nested` | A script tried to start `run_python` itself |
| `ferro.python.busy` | Another script is running; changes from other clients wait (read-only tools work) |
| `ferro.python.not_allowed` | The caller may not cancel this run (`cancel_python`: only the user and the client that started it) |
| `ferro.python.cancelled` | The script was stopped (`cancel_python`, the app's Stop button or Esc twice); its process tree was killed, nothing changed, output so far in `stdout` / `stderr` |

Services codes (ADR 0010, contract `docs/services/README.md` §7). The
services client (`ferro-services`) and the app report these; a paid
plugin's command refused for lack of its entitlement gives
`ferro.license.missing` with the plugin id:

| Code | Meaning |
|---|---|
| `ferro.service.offline` | Services are switched off (`services.json`); no network was touched |
| `ferro.service.unavailable` | The server did not answer (connection, DNS, timeout) or answered 5xx |
| `ferro.service.unauthorized` | Not signed in, or the token expired and could not be refreshed |
| `ferro.service.protocol` | The answer did not follow the contract, a URL was refused (https only, except localhost), or the sign-in was refused / expired |
| `ferro.license.invalid` | A licence token failed verification (format, `v`, `kid`, signature) |
| `ferro.license.expired` | A licence token is past its 14-day grace period |
| `ferro.license.missing` | The entitlement for this plugin or feature is not owned |
| `ferro.market.checksum` | A downloaded plugin does not match its `sha256`; it was deleted, nothing installed |

A script's changes are one `TransactionGroup` (§4.3, `Session` groups):
commit = one undo step and one journal entry naming the script; failure =
the whole group rolls back. When a group is already open (an agent's
Proposal), the script is a `SubTransaction` savepoint in it, and its
`doc.transaction(name)` blocks are nested savepoints.

## 4.6 Events

After a successful commit the document emits:

```rust
DocumentChanged { transaction_name, added: Vec<ElementId>, modified: Vec<ElementId>, deleted: Vec<ElementId> }
```

The UI, the renderer, the MCP server and the Revit live link subscribe to this.
Nobody polls the document. Revit equivalent: `DocumentChanged` event.

## 4.7 Undo / redo

- One committed `Transaction` (or `TransactionGroup`) = one undo step.
- Undo restores the previous document state exactly (ids included).
- Committed steps may be merged afterwards into one step
  (`Session::assimilate`, Revit `TransactionGroup.Assimilate`): finishing an
  edit mode in the app makes the whole edit one undo step. The journal is
  not rewritten; it keeps one entry per committed transaction.
- The app names steps for people ("Move", not `move_elements`) and never
  makes undo steps of the camera or of other app state (§4.8; ADR 0010,
  2026-11-25 amendment).
- Implementation (snapshot vs inverse operations) is internal; the contract above
  is not.

## 4.8 Selection is not a mutation

Selection, camera, active tool and hover state live in the **app**, not in the
`Document`, and never go through transactions. (Revit: `UIDocument.Selection`
vs `Document`.)

## 4.9 The geometry kernel (D-78, ADR 0007)

Booleans, sweeps, pipes, revolves, lofts and curve extrusions (and later
blends and offsets) go through the
`Kernel` trait (`ferro_core::algo`). `ferro-core` only defines it; the
`ferro-kernel` crate implements it on solidcore and is the only crate that
depends on solidcore.

- **Injection.** A `Session` receives its kernel like its `IdSource`:
  `Session::new(doc, ids).with_kernel(Arc::new(SolidcoreKernel::new()))`
  (or `set_kernel`). Each `Transaction` carries the session's kernel, and a
  command reaches it with `tx.kernel()?`. The app, the MCP server and
  `ferro-cli` attach `SolidcoreKernel`; core tests and minimal builds have
  none.
- **Operations.** `boolean(op, a, b)` with `BooleanOp::{Union, Difference,
  Intersection}` on closed solids with flat faces (mm), inner voids
  included (M7-24.11.8). The result
  (`KernelResult`) is a `Body` in `a`'s id space: a face of `a` that survives
  keeps its id (the largest piece when it is split), and so do surviving
  vertices and edges; `faces` maps every result face to its input faces
  (`FromA` / `FromB`, none for a new face); `lineage` says what happened to
  `a`'s faces (D-25).
- **Outer shell (SketchUp Outer Shell, M7-24.11.1).** `outer_shell(a, b)` is
  the union of the operands' outer shells (so an operand with a void is
  taken) followed by `KernelResult::keep_outer_shells`: shells facing
  inward (voids) and solids lying inside a void are dropped with their
  faces, which move to `lineage.deleted`. `algo::outer_shell_of(a)` does the
  same for one multi-shell body without a kernel. Planar only; `a`'s ids
  kept as for `boolean`.
- **Split (SketchUp Split / Trim, M7-24.11.2).** `split(a, b)` gives the
  pieces `[a − b, a ∩ b, b − a]` from three `boolean` calls: the first two
  in `a`'s id space, the last in `b`'s; an empty piece is `None`, not
  `ferro.kernel.empty_result` (`split_forms`, ADR 0030; SketchUp Trim is
  `subtract_forms` keeping the cutter).
- **Phase 2 operations (ADR 0014 §5, M7-7.11.16).** `sweep_profile_rail(profile,
  rail)` (Sweep1, Roadlike frame: the profile's up axis stays in the
  vertical plane through the rail tangent; a vertical rail is
  `ferro.kernel.unsupported`), `pipe_rail(rail, radius)`,
  `revolve_profile(profile, origin, axis, angle)` (angle in (0, 2π]),
  `loft_profiles(profiles)` (two or more single-loop profiles, degree up to
  3) and `extrude_curve(profile, direction)` (straight, may lean). Rails are
  line / arc chains whose ends meet within `VERTEX_TOL`. solidcore builds
  the exact B-rep; the result is a closed `Body` faceted at the facet preset
  (chord 0.1 mm, 7.5°), the facets of one curved face sharing a
  `smooth_group`, every face new in `lineage`. A kernel that does not
  implement one answers `ferro.kernel.unsupported` (the trait default).
- **Tolerances (D-06).** Before the call, faces of `b` within `VERTEX_TOL`
  of a plane of `a` are snapped onto it (a 0.001 mm gap, step or skin is
  nothing). After it, result points within `VERTEX_TOL` are one vertex
  (taking `a`'s vertex where there is one), and neighbouring faces in one
  plane are one face. A union of solids that are apart is one body of
  several shells.
- **Determinism.** The same operands give the same result on every call and
  thread.

Commands using the kernel:

| Command | What |
|---|---|
| `subtract_forms {target, cutter, keep_cutter?: false}` | The target Form's body becomes target − cutter in one transaction; the cutter is deleted unless `keep_cutter`. Output: `element`, `cutter_deleted`, `lineage`, `faces` |
| `unite_forms {target, other, keep_other?: false}` | The target Form's body becomes target ∪ other (several shells when apart); `other` is deleted unless `keep_other`. Output: `element`, `other_deleted`, `lineage`, `faces` |
| `intersect_forms {target, other, keep_other?: false}` | The target Form's body becomes target ∩ other (`ferro.kernel.empty_result` when they do not overlap); `other` is deleted unless `keep_other`. Output as `unite_forms` |
| `outer_shell {target, other?, keep_other?: false}` | SketchUp Outer Shell (ADR 0030): the target Form's body becomes the outer shell of target ∪ other, or of the target alone without `other` (needs no kernel); void shells and solids inside a void are dropped, the target's surviving faces keep their ids; `other` is deleted unless `keep_other`. Output as `unite_forms` |
| `split_forms {target, other}` | SketchUp Split (ADR 0030 amendment 3): the target Form becomes target − other, the other becomes other − target, and a new Form holds target ∩ other (the target's category, level, phase, workset, design option and material); a side piece that comes out empty deletes its element; no overlap: `ferro.kernel.empty_result`. Output: `element`, `other`, `common`, `deleted`, `lineage` (`element`, `common`, `other`; `null` for a deleted piece) |
| `intersect_faces {target, other}` | SketchUp Intersect Faces (ADR 0030 amendment 3): the lines where the two Forms' faces cross are imprinted on both, each in its own id space; no volume change, not a boolean (that is `intersect_forms`); no crossing: `ferro.kernel.empty_result`. Output: `element`, `other`, `edges` (`element`, `other`: the imprinted edges only, not the pieces of split edges), `lineage` (`element`, `other`) |
| `chamfer_edges {element, edges, distance}` | SketchUp / Revit chamfer on solid edges of one Form (ADR 0030 amendment 3): each edge becomes a planar face `distance` (mm, > `VERTEX_TOL`) back along both of its faces; corners where chamfered edges meet are bevelled; faces cut back keep their ids, chamfer faces are new. No edges or a bad distance: `ferro.model.invalid_parameter_value`; an edge not in the body or a distance the faces have no room for: `ferro.kernel.failed`. `second_distance` (unequal distances) is refused with `ferro.model.invalid_parameter_value` until the kernel takes two. Output: `element`, `lineage`, `faces` (the chamfer faces) |
| `fillet_edges {element, edges, radius}` | SketchUp / Revit fillet on solid edges of one Form (ADR 0030 amendment 3): each edge becomes a round of `radius` (mm, > `VERTEX_TOL`) between its two faces, faceted at the facet preset with its facets one smooth group; where rounds meet the corner is filled as one more smooth group; faces cut back keep their ids, round and corner facets are new. No edges or a bad radius: `ferro.model.invalid_parameter_value`; an edge not in the body, a radius too small for its facets (about 1.2 mm) or one the faces have no room for: `ferro.kernel.failed`. Output: `element`, `lineage`, `faces` (the round and corner facets) |
| `thicken_faces {element, faces, distance}` | SketchUp Joint Push Pull on one Form (ADR 0030 amendment 3): the faces move together along their normals by `distance` (mm, signed, + outward, more than `VERTEX_TOL` either way) as one joined set; the faces around the set are extended or trimmed to meet it; every face that survives keeps its id. No faces or a bad distance: `ferro.model.invalid_parameter_value`; a face not in the body, or a distance moving faces in past the material behind them: `ferro.kernel.failed`. Output: `element`, `lineage`, `faces` (new faces, if any) |
| `follow_me {element, face, path}` | SketchUp Follow Me on one Form (ADR 0030 amendment 3): the face's loops (a flat face) are the profile, carried along `path`, which is `{edges: [...]}` (edges of the same Form, end to end in any order, open or closed; followed from the end nearest the face) or `{curve: id}` (a model curve, as drawn); the result is united into the same Form. A path of lines gives an exact solid mitred at each corner; a curved path goes through the kernel's sweep. A face not in the Form or not flat, no path edges, an edge not in the Form or given twice, a path that branches or falls apart: `ferro.model.invalid_parameter_value`; a path curve that is not a model curve: `ferro.model.wrong_type`; a path turning too tightly for the profile or a profile lying along it: `ferro.kernel.failed`. Output: `element`, `lineage`, `faces` (the new faces) |
| `create_relationship {kind: "cut", elements: [cutter, cut], phase?}` | The non-destructive cut (M5-5.3, Foundation §3.8): regenerated through the kernel; kernel problems are warnings, never errors |

Kernel failure codes:

| Code | Meaning |
|---|---|
| `ferro.kernel.unavailable` | The session has no kernel |
| `ferro.kernel.not_solid` | An operand is not a closed, valid solid |
| `ferro.kernel.unsupported` | Geometry the seam does not carry yet: curved faces |
| `ferro.kernel.empty_result` | Nothing is left (an intersection of solids that are apart, a difference that removes everything) |
| `ferro.kernel.non_manifold_result` | The solids touch only along an edge or at a vertex |
| `ferro.kernel.invalid_result` | The result fails `Body::validate_solid` |
| `ferro.kernel.failed` | The kernel refused or failed (its message says why) |
| `ferro.ops.same_element` | `subtract_forms`, `unite_forms`, `intersect_forms`, `outer_shell`, `split_forms` or `intersect_faces` was given the same Form twice |

### Soft and hidden edges, Clean up, Make Faces (ADR 0030 amendment 4)

A Form body keeps two sets of edge ids, `soft_edges` and `hidden_edges` (an
edge is in at most one). A soft edge is drawn only in editing and wireframe;
the faces joined through soft edges form one smooth group, derived after every
change (numbered by the group's lowest face id). A hidden edge is drawn only in
editing and stays pickable there. A command that keeps an edge id keeps its
flag; an edge a rebuild makes anew (a new vertex pair) is neither, except a new
edge between two faces given one smooth group (fold, extrude, curved faces),
which is soft. None of these commands needs a kernel.

| Command | What |
|---|---|
| `soften_edges {element, edges, soft?: true}` | Eraser + Ctrl (SketchUp soften and smooth). Adds the edges to `soft_edges` (`soft: false` removes them); softening a hidden edge shows it. Output: `element`, `edges`, and with `soft: false` `still_soft`: the edges made hard whose two faces stay one smooth group through other soft edges (drawn; shading stays smooth) |
| `hide_edges {element, edges, hidden?: true}` | Eraser + Shift (SketchUp Hide on an edge; not the view hiding of ADR 0021). Adds the edges to `hidden_edges` (`hidden: false` shows them); hiding a soft edge makes it hard. The edges stay in every count and boolean. Output: `element`, `edges` |
| `merge_coplanar_faces {element, faces?}` | *Clean up* (SketchUp CleanUp). Every edge between two faces in one plane (normals within `ANGLE_TOL`, vertices within `VERTEX_TOL`) is erased, only among `faces` when given; vertices left with exactly two collinear edges are dropped (those edge pieces become one new edge). The merged face keeps the id of its largest piece; the others go to `lineage.deleted`. Edges with a face on one side only stay. A region whose boundary touches itself at a vertex is left as it is. Nothing to merge changes nothing (no undo step, §4.3 rule 4). Output: `element`, `faces` (the merged-into ids), `lineage` |
| `create_faces {element, edges?}` | *Make Faces* (SketchUp Make Faces). Each closed planar loop (within `VERTEX_TOL`) of open edges (a face on one side only), only of `edges` when given, gets a planar face facing as its neighbours do; a loop inside a new face in the same plane becomes its hole. A loop whose face would lie back on the face across its edges (a lone sheet's boundary) is no loop. Loops that are not planar are skipped and listed (nothing changes when every loop is skipped). Output: `element`, `faces` (new ids), `skipped` (the edges of each skipped loop) |

| Code | Meaning |
|---|---|
| `ferro.topo.not_found` | An edge (or with `faces`, a face) that the Form does not have |
| `ferro.model.invalid_parameter_value` | No edges; `soften_edges` on an edge without a different face on each side; `create_faces` given an edge with a face on each side |
| `ferro.kernel.empty_result` | `create_faces` found no closed loop (an open chain, or no open edge at all) |
| `ferro.topo.*` | `merge_coplanar_faces` or `create_faces` would leave an invalid body (a solid that is no longer a valid solid); nothing changes |
| `ferro.model.not_a_form` | The element is not a Form |

## 4.10 Mirror and align (ADR 0017)

| Command | What |
|---|---|
| `mirror_elements {elements, axis: {start, end} \| plane: {point, normal}, copy?: false}` | Reflect elements across a plane (an `axis` in plan is a vertical plane through it). Walls are reversed so the exterior lands on the mirrored side (joins swap, hosted doors / windows get `length − position`); floors keep their loop winding; Forms keep outward faces and their ids; columns and beams toggle `mirrored`, stairs keep climbing and their railings change side, grids, rooms, separation lines, ceilings, roofs, family instances, annotations and model curves reflect their points (ADR 0017 §1.6). `copy` mirrors copies (copied grids take the next name). Output: `elements` |
| `align_elements {elements, reference, target_reference, offset?: 0, lock?: false}` | Translate elements along the reference plane's normal so the target lies on it (+ `offset`). A reference is `{point, normal}` (face, datum) or `{point, direction}` (edge: the vertical plane through it); the target may also be `{point}`. A distance within `VERTEX_TOL` changes nothing. Output: `elements`, `vector`, `distance` |

Both move elements, so a pinned element refuses them (`ferro.model.pinned`,
§4.5), except `mirror_elements` with `copy`.

| Code | Meaning |
|---|---|
| `ferro.ops.invalid_mirror_plane` | Neither or both of `plane` / `axis`, a zero normal, or an axis shorter than `VERTEX_TOL` in plan |
| `ferro.ops.mirror_plane_not_vertical` | A mirror plane that is not vertical and an element other than a Form, model curve, reference plane or annotation |
| `ferro.ops.invalid_reference` | An align reference with both or neither of `normal` / `direction`, a zero vector, or a vertical reference edge |
| `ferro.ops.not_parallel` | The align target face or edge is not parallel to the reference plane (`ANGLE_TOL`) |
| `ferro.ops.lock_not_supported` | `align_elements` with `lock: true` (no constraints yet) |
| `ferro.ops.nothing_selected` | `elements` is empty |

## 4.11 Annotation (ADR 0016)

| Command | What |
|---|---|
| `create_text_note {content, scope, origin, text_note_type?, facing?, align?, width?, leaders?, format?, height?, name?}` | A text note. Output: `element` |
| `set_text_note {text_note, ...}` | Any field of `create_text_note`; `null` clears `width`, `height` and each `format` field. Output: `element` |
| `create_text_note_type {name, height, size_basis?, font?, format?, leader_arrowhead?, background?}` / `set_text_note_type {text_note_type, ...}` | System type, edited in place per ADR 0018. Output: `element` (+ `instances`) |
| `create_dimension {references \| start + end, kind?, scope?: model, normal?, direction?, offset?, dimension_type?, text_override?, prefix?, suffix?, format?, height?}` | A dimension; `start` + `end` is the ADR 0003 form. Output: `element`, `values` |
| `set_dimension {dimension, ...}` | `null` clears `direction`, `text_override`, `height`, `format` fields. Output: `element`, `values` |
| `create_dimension_type` / `set_dimension_type {dimension_type, ...}` | Text settings, `tick_mark`, `witness_gap`, `witness_extension` |
| `create_annotation_tag {tagged, scope, head?, facing?, leader?, end?, elbow?, annotation_tag_type?, format?, height?}` | One tag; `head` defaults to the centre of the tagged element. Output: `element` |
| `create_annotation_tags {view, categories, leader?}` | Revit *Tag All*: every untagged, visible element with geometry of the categories in the view, one transaction. Output: `elements` |
| `set_annotation_tag {annotation_tag, ...}` | `null` clears `end`, `elbow`, `height`, `format` fields |
| `create_annotation_tag_type {name, tagged_category, label?, height?, size_basis?, font?, format?, frame?}` / `set_annotation_tag_type {annotation_tag_type, ...}` | The tagged category never changes |

`move_elements`, `rotate_elements` and `copy_elements` move origins, leader
points, heads and point references (a `plane` facing turns; element
references follow their elements). `mirror_elements` mirrors positions and
keeps text readable (the baseline is reversed). `delete_elements` of a view
deletes its view annotation, of a tagged element its tags.

Foundation commands (ADR 0015 §5): `create_foundation_type {name, kind,
profile?, thickness?, width? | heel?, toe?, layers?, material?}`,
`set_foundation_type {foundation_type, …}` (in place, ADR 0018),
`create_foundation {kind? | foundation_type?, location? + rotation?
(isolated) | wall? (wall) | outline? + holes? (slab), level?, offset?,
name?}` and `set_foundation {foundation, location?, rotation?, wall?,
outline?, holes?, offset?}`. Output: `element` (type edits also
`instances`).

## 4.12 Model curves (ADR 0014 §4, §7)

| Command | What |
|---|---|
| `create_model_curve {curves? \| through_points? \| control_points?, degree?: 3, closed?: false, level?, host?, name?}` | Create a `ModelCurve` (§3.8). `curves`: exact curves end to end, each `{start, end}` (a line) or `{start, mid, end}` (the arc through `mid`). `through_points` (interpolated) / `control_points` with `degree`: degree 1 is the polyline through the points (`closed` adds the closing segment); degree 2 and up give one NURBS curve (interpolated, or control points; `closed` control points give a periodic curve), the degree lowered to fit few points. Points are 3D, mm. `host`: the Form being edited (`ferro.model.not_a_form` otherwise). Output: `element`, `length_mm` |
| `set_model_curve {model_curve, curves? \| through_points? \| control_points?, degree?, closed?, reverse?: false}` | Replace the chain (as `create_model_curve`) and / or reverse it. Walls it drives follow in the same transaction. Output: `element`, `length_mm` |

Chains fail with `ferro.geom.loop_not_connected` (a joint farther apart
than `VERTEX_TOL`), `ferro.geom.short_curve` (a curve shorter than
`SHORT_CURVE_TOL`) and `ferro.geom.degenerate` (no curve, collinear arc
points, a degree outside 1 to 11, too few points, consecutive points
within `VERTEX_TOL`, beyond 10 km).

Curve edits (ADR 0014 §7, M7-7.11.7) act on model curves. A command that
cuts a curve keeps the element for the first piece (its relationships
stay) and copies it for each other piece. Positions along a chain are
fractions of its length or the nearest point to a given point.

| Command | What |
|---|---|
| `split_curves {curves, params?, points?, cutters?}` | Split at fractions of the length, at the nearest points, or where cutter model curves meet them; with none of these, explode each chain into its curves. A closed curve cut k times gives k pieces. Output: `elements` |
| `trim_curves {picks: [{curve, point}], cutters}` | Remove the part of each picked curve nearest its point, the parts bounded by the cutters. A curve left with nothing is deleted. Output: `elements`, `deleted` |
| `extend_curves {curves, curve_end: start \| end, length? \| boundaries?, style?: smooth}` | Extend at one end by a length or to the first boundary curve met; `style` `line`, `arc` or `smooth`. Output: `elements` |
| `merge_curves {curves}` | Combine curves whose ends meet within `VERTEX_TOL` into chains (Rhino Join); each chain keeps its first element, the others are deleted. Output: `elements`, `deleted` |
| `fillet_curves {curves, radius, picks?, plane?, join?: false}` | Two curves: trim and add a tangent arc at the corner nearest the picks (default the curves' middles); one curve: fillet every sharp corner. `join` makes one curve. Output: `elements`, `deleted` |
| `chamfer_curves {curves, distance, second_distance?, picks?, join?: false}` | As fillet, with a line `distance` / `second_distance` along the curves from the corner. Output: `elements`, `deleted` |
| `blend_curves {first: {curve, end}, second: {curve, end}, continuity?: g2, bulges?: [1, 1]}` | A new model curve from one curve end to another, G1 (cubic) or G2 (quintic). Output: `element`, `length_mm` |
| `offset_curves {curves, distance, plane?, both_sides?, cap?, corners?: sharp, fit_tol?: 0.01}` | New model curves offset on a plane (default: the curve's own, normal towards +Z; horizontal for a straight curve); positive is to the left. Output: `elements` |
| `rebuild_curves {curves, point_count?, degree?: 3, simplify?: false, fit_tol?: 0.01}` | Each curve rebuilt as a NURBS curve with `point_count` control points, or simplified to an exact line or arc within `fit_tol`. Output: `elements`, `deviation_mm` |
| `divide_curves {curves, count? \| length?, split?: false}` | Division points by count (ends included) or every `length`; `split` also splits there. Output: `points` (one list per curve), `elements` with `split` |

They fail with `ferro.model.invalid_curve_input` (wrong argument
combination), `ferro.model.not_a_model_curve`, `ferro.ops.nothing_selected`
and the `ferro.geom.*` codes of the algorithms (`no_intersection`,
`fillet_too_large`, `offset_too_large`, `fit_failed`, `not_planar`,
`invalid_nurbs`, `short_curve`, `degenerate`).

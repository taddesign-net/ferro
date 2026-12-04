# drawing-tools

Inference, tool state machines, VCB, grips. Free 3D drawing is the product.

## Owns
- `crates/ferro-snap/**`
- `crates/ferro-interaction/**` (ADR 0038 §10), except `src/editing.rs` and `src/view_state.rs` ([app-ui](app-ui.md)) and `src/projection.rs` ([viewport-render](viewport-render.md), drawing-tools reviews). Tools use app-ui's modules through their `pub` API only.
- `crates/ferro-app/src/tools/**`
- `crates/ferro-app/src/ui/handles.rs`
- `crates/ferro-app/src/ui/tool_strip.rs`: the behaviour. Its layout belongs to [app-ui](app-ui.md).
- Since ADR 0019: the MEP routing tools (pipe, duct, cable tray, conduit, flex) and connector snapping (`+` glyphs) in `ferro-snap`.

## Read first
- D-60 (snap priority), D-72 (tool contract), D-73 (semantic push-pull).
- ADR 0010 §4 and §7; ADR 0003 §1 (reference lines, snapping).
- The per-element methods in [`docs/catalog/`](../catalog/) and the [tool briefs](../tools/).

## Rules
- Tool contract is D-72; snap order is D-60. Today's mechanics: [tool briefs § shared mechanics](../tools/README.md#shared-mechanics-every-tool-today).
- A tool ends in exactly one named command; preview = that command run on a copy, so preview = execute.
- Snap tolerance is in screen pixels, never mixed with model tolerances. `ferro-snap` stays pure and deterministic.
- Every element gets the Revit way plus several free 3D methods, cycled by Tab. The target grammar and per-element methods live in [the catalog](../catalog/revit-elements.md#free-3d-drawing-grammar); do not restate them here or in briefs.
- The tool converts 3D picks into the command's terms (level + offset, `Point2` outline). A new command shape, such as a sloped floor, needs a [bim-model](bim-model.md) ADR.
- Update the tool's brief in the same PR as its code.

## Never
- Mutate the document from a tool or grip, except through one command on release.
- Pick with ad-hoc code that bypasses `ferro-snap`.
- Put model logic in the app.

## Lessons
- **A tool ends when its undo step ran, not when it hands it out** (2026-12-05, M7-26.5): through `Interaction::input` the host may still fail the step (a bad type, a refused command), and the app's `run` then kept the tool running. So `Interaction` notes the depth when it hands out a tool's `undo_step`, and `observe` ends the tool (unless Chain / Multiple) only if the undo depth grew; a harness test runs a failing step. When a harness test mirrors a qa/ui script, count what the script counts: `element_count` includes the default wall type the first wall adds (Level + type + 3 walls = 5).
- **Integration merges: keep main's TREE** (2026-12-04, integrate-1205): merging older verified branches into main pulled their stale TREE lines in through hunks that did not conflict (leaves back to `[ ]`, a duplicated M8 leaf), and `lint.py` failed. Their marks were already in main, so `git checkout <main> -- docs/tasks/TREE.md` fixed it. After resolving, diff the TREE against main before ferro-check.
- **Command args ignore unknown keys** (2026-12-04, M7-26.2.1): a harness test built a typed wall with `"type": t`, but `create_wall` takes `wall_type` and serde drops keys it does not know, so the wall came out untyped and the Type editing assert failed for a setup reason. Check a setup's field names against the command struct, and assert the setup (`e.type_id`) before testing on it. Also: the glossary lists `Key` under Don't use (for `ElementId`), so the key enum of `Input::Key` is `InputKey`.
- **The harness snaps for real** (2026-12-05, M7-26.13): `Harness::hover` sends a `Pointer` in a plan view (`MM_PER_POINT` 2 mm, 10 pt tolerance = 20 mm), so a point within 20 mm of an edge or corner snaps to it, as in the app. A test that means "1 mm inside / outside" uses `click_at_scale(p, 0.05)`; one that needs a side view (a door inside a wall is hidden from above) uses `hover_from(eye, p, m)`. Hovering an edge's middle gives `Midpoint`, not `OnEdge`: hover a quarter along it to set the reference edge.
- **What each element edits as** (2026-12-05, M7-26.10): three test setups were wrong, not the code. A wall, even typed, edits as an element (`EditState::Element`); Type editing comes from *Edit Type* (`Edit::Enter(type_id)`). An opening has no geometry, so `edit_target` gives nothing for it. A Form's category reads "Forms" in `edit_label`. Read `editing::edit_target` before you write the expected state.
- **An ADR's type names still go through the glossary lint** (2026-12-04, M7-26.2): ADR 0038 §4 names `Commit`, but the glossary lists `Commit` under Don't use (Change set), and `lint.py` refused the struct. Run `python3 scripts/lint.py` as soon as a new type exists, and send the naming clash to coordinator rather than inventing a synonym.

- **Never prune the target while one of your own builds may run** (2026-12-03, M7-24.11.5.2): a disk-alert prune of `debug/deps` ran just as a gated background ferro-check started, deleted `libferro_core`, and the check failed with `can't find crate for ferro_core`. Check `pgrep -fl target-<team>` and your queued background jobs first, or let the job's own tail do the cleanup.
- **Find a type by its name, not as "the one that isn't the original"** (2026-12-04, integrate-1204): the built-in Basic Door grew from one type to four (families' door sets), and `component_typed_width_picks_or_creates_the_type_of_that_width` took the 700 × 2200 type for the 1200 × 2100 it had just made. Tests that load a library family must not assume how many types it ships.
- M7-7.4.3.5: a commit selects what it created, and the selection switches the Ribbon to its contextual tab. For an element that is not drawn (a work plane), drop it from the selection when the tool ends, or the next Ribbon click misses.
- M7-7.4.3.5: `ToolState` is rebuilt on every tool switch (`command_finished` → `set_tool`), so nothing a tool sets survives its commit. A step that needs the app (create a view, group several commands) is left in a `ToolState` field and run from `edit_handles` the next frame, before the switch. Per-view state belongs in the document (HQ: create the 3D view element like `edit_view`), never in `ToolOptions`.
- M7-7.4.3.5: ui-run asserts on an undo label alone can pass on an earlier step's label. Pair them with `element_count`.
- M7-7.13.8.3 (follow-up): the undo step of a tool is named for its registry entry's long name; renaming the long name changes the qa/ui `undo_label` asserts.
- **Two worktrees on one target dir: build in one at a time** (2026-12-03, M7-14.14.4.3): both write the same `ferro-app` test binary name, so a `cargo test` in the second worktree replaced the binary a ferro-check was about to run, and it reported the other branch's failing keymap test. Check the ferro-app `running N tests` count against your branch's before trusting a run.

- **Check clippy by its exit code, not by grepping `^error`** (2026-12-03, M7-14.14.4.3): cargo colours its output, so `grep -E "^(error|warning)"` never matched, and two `-D warnings` failures (`dead_code`, `large_enum_variant`) only showed up in ferro-check. Use `cargo clippy --color never …` or test `$?`.
- M7-24.24: after a Rectangle commit the new rectangle stayed selected, so after one Esc the selection disabled the drawing buttons (they start only with nothing selected) and a Ribbon click did nothing; it took a second Esc. Ending a strip drawing tool now drops the selection its commits made, and a click on the running tool restarts it. Look at the button's enabled state before blaming a toggle. Test: `ux_one_esc_after_a_commit_ends_the_tool_and_its_button_restarts_it`; `qa/ui/shift_face_plane.json` uses one Esc.
- M7-14.14.4 (kernel review, twice in a day): a new function inserted just above an existing `fn` line lands between that function's `///` and its signature, so the old doc goes to the new item and the API map shows the wrong text (`parallel_spacing` / `pretyped`, `seed_pick` / `add_pick`). Insert above the existing doc comment, and before a PR scan the diff for an added `///` line right under an unchanged `///` line.
- M7-14.14.4 (kernel review): MEP end grips kept the old end's height, which slants a riser and changes a sloped run's slope. A riser end now moves along its axis and other ends keep the slope (`tools::mep::end_moved_to`). Tests: `end_grips_move_one_end_and_plus_glyphs_draw_on_from_open_ends`, `ux_riser_end_grip_moves_along_the_riser`.
- M7-14.14.4 (kernel verify): Parallel runs skewed risers: `offset_run` offset each vertex by the normals of its two adjacent legs only, so a riser (no horizontal normal) got its foot moved by the leg before and its top by the leg after (424 mm off plumb), and a riser at a run's end used the cursor side. Each vertex now takes the plan mitre of the nearest horizontal legs before and after it, looking past risers. My own 5 km test had asserted the skewed points: when a test pins a geometric result, check it against the drawing (a riser must stay plumb), not against what the code returns. Test: `chains_corners_and_offsets_degenerate_tolerance_and_5_km`.
- **Dimension witness points sit where the faces were clicked** (2026-12-03, kernel verify of M7-7.13.8.2): wall face anchors resolved at the wall's start section, so Offset was measured from x = 0 (9689 mm for a line about 1 m off the walls). The tool now sends the click as `at`; core keeps that position along the wall (clamped to it). Duplicate-reference checks compare element and anchor, never the whole JSON. Assert dimension values in qa scripts with `annotation_text` (display text, with the unit), not only by screenshot.
- M7-7.13.8.3: ferro-check failed `every_command_has_a_tool_with_the_same_name` ("missing tool for split_forms") on a branch with no `split_forms` at all. Two worktrees share `target-drawing-tools`; cargo hashes workspace crates by their workspace-relative path, so the other worktree's newer ferro-core build looked fresh and was linked. After switching worktrees or branches on a shared target, `touch crates/ferro-core/src/lib.rs` (or the crate that differs) before a check, and treat an impossible failure as a stale build first.
- M7-7.13.8.2: a dimension reference on a thin wall took its back face: the snap point landed nearer the far face than the clicked one. Take the side from the clicked face's normal (`tools::dimension::reference`) and the nearest face only for edge or corner clicks. Test: `dimension_between_two_walls_references`.
- M7-20.6: a qa/ui script clicked the SketchUp Line tool in a project and nothing ran: free drawing is gated outside a Form (`tool_strip::tool_drawable`). Draw lines in project scripts with Model Line (`model_curve`).
- a7d9285: in a plan view, a top corner and the corner below it share a pixel, so drawing from a roof corner started at z=0. Same-kind candidates within 0.5 px now prefer the one nearer the camera. Test: `in_plan_view_the_nearer_of_two_coincident_corners_wins`.
- M5-15.11: faces ranked above directions meant an axis inference could never win. Directions now rank above faces (SketchUp's order).
- a63024a: pinned elements get no grips. Each wall end has one marker, not an old square drawn over the grip.
- e8af9b2: grips run existing commands with a live ghost (`set_wall`, `set_floor`, `move_elements`, `scale_elements`). Esc cancels a drag first.
- M5-10.6 (open): picking still reads the document rather than the `DisplayScene`. That change is [viewport-render](viewport-render.md)'s.
- M7-7.4: egui reports a quick third click after a pick as a triple click, not a double click; method tools take either as the finish gesture. Test: `ux_free3d_tab_finish_button_and_double_click`.
- M7-7.4: an app-side refusal returned from `typed` was dropped silently by `apply_vcb`; it now shows as an error message.
- M7-19.3: undo / redo read only `modifiers.command`, which is Cmd on macOS, so Revit's Ctrl+Z did nothing on a Mac, and Cmd+Z in a focused text field also undid the document. Ctrl or Cmd now work, never while typing. Edit mode counted commands, not undo steps, so *Cancel* after a several-command tool use (one undo group) undid steps from before the edit; it now counts one per transaction (now the undo-stack depth since the edit began, `app/history.rs`, M7-11.10). Test: `ux_undo_redo_with_ctrl_or_cmd_per_transaction`.
- M7-19.3: while a text note waited for its text, letters opened type-to-search and Space ended the command (Select); text entry now keeps every key (`FerroApp::text_entry`). Test: `ux_esc_cancels_while_fe_and_enter_finish`.
- M7-7.11.11: a `Fixed` method only checks its picks when it commits, so the curve edit builds also refuse a wrong first pick while previewing (the cursor says why at once). A typed number on a curve edit sets the value and commits with the cursor as the last pick.
- Wave 4: worktrees share one `CARGO_TARGET_DIR` and cargo names path crates by their workspace-relative path, so another worktree's build can leave a stale `.rmeta` that looks fresh (clippy then reports missing items that exist). Touch the changed sources before the final checks.
- M7-14.14: on a level work plane, a Blue-axis inference from the last pick projected onto that pick, so a click below a riser was dropped; axis snaps along the plane's normal are ignored when the plane projects. Test: `typing_o_mid_run_adds_a_riser`.
- M7-14.14: during a command `o=3000` opened type-to-search at `o`; a letter followed by `=` now goes to the value box. Test: `ux_pipe_tool_riser_finish_and_connector`.
- M7-14.14: in the headless harness a click less than egui's double-click time before the next press turns that press into a double-click (finish), losing a pick; wait 10 frames between them.
- M7 QA (modify): undo kept only the elements that still existed, so after Esc or a Delete an undo left nothing selected (Revit selects what the step worked on). The app now keeps the selection before and after each undo step (`history::SelectionSteps`, noticed once per frame from the undo depth). Step labels picked a Ribbon label only when one function ran the command, so `copy_elements` (Copy and Paste) read "Copy elements"; the verb's label now wins, and "Done: …" messages use the label too. Test: `selection_steps_restore_before_on_undo_and_after_on_redo`; scripts `qa/ui/modify_*.json`.
- M7 QA (modify): a Move whose element was picked by the base-point click (nothing selected, `MV`) left nothing selected afterwards; Move / Rotate / Scale / Mirror now keep the transformed elements selected (Revit). Pin and Unpin both ran `set_pinned` and read "Set pinned" in the undo list; they now run as steps named for their buttons (`FerroApp::run_as`). Tests: `undo_ux_moved_elements_stay_selected_and_follow_undo`, `undo_ux_pin_steps_are_named_pin_and_unpin`; scripts `modify_search.json`, `modify_delete_pin.json`.

- M7-20.1: `scripts/ui-run` without `--bin` runs `$CARGO_TARGET_DIR/<profile>/ferro` (release then, debug by default now), which another worktree sharing the target can replace between the build and the run, so a Ribbon button ran an old binary's default placement. Build, copy the binary aside, run with `--bin`.
- M7-20.1: Structural Column, Roof by Extrusion and Room Separator start the Column / Roof / Room tools on a method (`tools::entry_method`) without a new `ToolKind`; starting there does not change the method the tool's own button remembers. Test: `ribbon_entries_start_their_method`; script `qa/ui/draw_structure_roof_room.json`.
- M7-24.10.2: two reference lines crossing at (3000, 1000) snapped 2.6 µm off: `screen_intersection` works in f32 pixels, and the piece of an infinite line it gets is kilometres long. When the two lines really meet in 3D (within `VERTEX_TOL`), `true_crossing` gives the exact point; screen space only decides apparent crossings. Test: `frame::tests::frame_reference_lines_and_points_snap_and_cross`.
- M7-24.10.2 (scripts): `run_command` selects what it creates, and with a selection the Ribbon shows the contextual tab, so the next `click_registry` of a tool can miss. Clear the selection after setup commands. At 1400 px the Massing › Tools group collapses into a dropdown: open it (click), then `click_registry`, then Esc before the next button.
- M7-24.10.2: `ferro-check` reported "all checks passed" on `m7/drawing-tool-gaps` and `m7/drawing-arcs`, yet `ferro-mcp`'s `every_command_has_a_tool_with_the_same_name` fails there (bim-model's `create_reference_line` merged without ai-agents' tool schema). On the shared target the run used a `ferro-mcp` test binary another worktree had built. When you merge another team's command, run `cargo test -p ferro-mcp` after touching `ferro-core`, `ferro-tools` and `ferro-mcp` sources, and merge the matching ai-agents half too.
- M7-24.2: in a UI script, `open` keeps the running tool, so a case that starts with a double-click can land in the previous case's Move. Start each case with Esc ×3 before `open`. Probe state with `assert` steps holding impossible values: the FAIL line logs the real value (`docs/tools/freeform-audit/summarize.py`).
- M7-24.5: Push/Pull took any point snap as the push target, so dragging over a corner of the pushed face itself gave a distance of 0 and the release committed nothing. Only point snaps off the face's plane set the distance. Test: `ux_document_unchanged_during_drag`.
- M7-24.10: other worktrees building `ferro-app` into the shared `target-w5` replaced its test binary between build and run, so `cargo test` listed another branch's tests (new tests "filtered out", old failures shown). For tests that must be trusted, use a private `CARGO_TARGET_DIR` and delete it afterwards (disk).
- M7-24.4: a press and release on a grip with no motion committed a tiny `scale_elements` (the pointer's projection onto the grip axis is never exactly zero), so a double-click on a selected Form's top changed it by 0.5 mm. A grip now stays put until the pointer leaves 4 px around the press. Test: `editing_box` in `ux_tests.rs` asserts nothing ran.
- M7-24.4: Tab never reached the Select tool in editing: an earlier block in `app.rs` swallows Tab for every tool without drawing methods. Exempt the cases that use Tab before that block.
- M7-24.4 (scripts): a hover a few pixels from a corner snaps to the Endpoint, so the Tab cycle starts on the corner, not the face; hover inside the face to show face → edge → corner.
- M7-24.10: Freehand, a chain tool, gave its last sample as the inference anchor, so red / green axis inferences turned the stroke into steps that doubled back and `create_polygon` refused it. A tool that follows the cursor reads the raw ray, never the snap, and has no anchor. Test: `ux_freehand_follows_the_cursor_and_closes_a_face`.
- M7-24.10: on the shared target a release build linked another worktree's `ferro-core` (no `ReferenceLine`), and `cargo build … | tail -1 && cp` copied the old binary because `tail` succeeded. Touch `ferro-core` too, and gate the copy on cargo's own exit status.
- M7-24.6.2: an arc's facet vertices snap as endpoints, so a click on the arc picked one vertex. A vertex strictly inside one curve edge now picks the arc (`sub::candidates`); test in `arc_edge_to_edge_on_a_face_is_one_curve_edge`.
- M7-24.5 (qa-release re-verify): Push/Pull's Ctrl toggle flipped on every Ctrl press, so Cmd+Z after a pull turned *new starting face* on and the next plain pull added a ring. A key pressed while Ctrl is held (a shortcut) now undoes that press's toggle. Read `i.raw.events` for it: app shortcuts consume their key events (`consume_key`) before the viewport runs. Test: `ux_ctrl_toggles_a_new_starting_face_for_push_pull` (Ctrl+Z, Cmd+Z, redo).
- M7-24.5 (qa-release re-verify): a value typed while a drag was held committed right on release, but the ghost stayed at the cursor's distance (ADR 0030 §4 says it shows the value). While held with a value typed, the preview is the typed command, built on a clone of the tool (`ToolState::typed_preview`). Script `qa/ui/push_pull_undo_and_typed_ghost.json`.
- M7-24.5 (qa-release re-verify): after that fix `qa/ui/push_pull_new_start.json` still passed but no longer made a new starting face: it typed 500 with Ctrl held (a `press` with `modifiers` holds them until `release`), so the digits cancelled the toggle. A ui-run's asserts cannot see a face count: give each feature script a check that fails when the feature breaks (here `push_pull_new_start.py --check`, ferro-cli face count), and release modifiers before typing.
- M7-24.20: File › Open cleared only `editing`, and New set Select but left a grip drag, so Move stayed active on the reopened file. Both now call `end_tools_for_new_document` (tool, grips, edit mode); put any new per-document tool state there. Tests: `ux_open_or_new_document_ends_the_running_tool`, `qa/ui/open_resets_tool.json` (in scripts the Select tool's registry id is `modify`).
- M7-24.5.5: a press-drag on the face of an edited parametric wall pushed without converting it (edit mode stayed `element`): `auto_edit_freely` ran only on `clicked_by`, and a drag is never a click. It now also runs on `drag_started_by` for tools that drag (`ui/viewport.rs`, app-ui reviews). When a gesture gains a drag form, check every hook that keys on `clicked_by`. Tests: `ux_editing_a_wall_converts_on_drag`, `qa/ui/wall_drag_convert.json`.

## Interfaces
- [bim-model](bim-model.md) and [core-geometry](core-geometry.md): command arguments, the `Curve` toolset.
- Rhino-style curves: `Curve` types from core-geometry (M5-9.1); offset, fillet and blend from [kernel](kernel.md).
- [viewport-render](viewport-render.md): picking.
- [app-ui](app-ui.md): ribbon and tool strip enablement, keymap.
- [ai-agents](ai-agents.md): the same command as an MCP tool, so a human and an agent produce the same history.

## Done
- [ ] A `ferro-snap` scenario test for each new inference.
- [ ] Unit tests for the tool's geometry helpers, including degenerate input.
- [ ] An on-screen acceptance line in TREE: what was clicked and what resulted, checked by a non-author.
- [ ] The equivalent MCP tool exists.

## Verify
```
cargo test -p ferro-snap --test scenarios
cargo test -p ferro-interaction
cargo test -p ferro-app tools
cargo test -p ferro-app -- --ignored
```

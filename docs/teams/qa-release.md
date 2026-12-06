# qa-release

Check, corpus, CI, toolchain, packaging, the API map.

## Owns
- `crates/ferro-cli/**`, including `tests/corpus/*.json` and the fingerprints
- `scripts/{ferro-check,lint.py,api_tree.py,ui-run}`
- `qa/ui/**` (UI scripts and their fixtures) and `crates/ferro-app/src/ui_script/**` (ADR 0023)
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
  - lint: glossary, layers, core deps, task tree, API map, Python freshness, library index, stray library families (every `.ffa` under `library/standard/` comes from a `scripts/gen_*.py` list or `HAND_WRITTEN_FAMILIES`; tests in `scripts/test_lint.py`), secrets;
  - the Python tests;
  - fmt, and clippy with `-D warnings`;
  - the workspace tests;
  - the headless house plus `check`.
- CI runs on 3 OSes, plus the wasm32 core build and the add-in build.
- Agents never merge. A maintainer approves.
- Corpus fingerprints are re-blessed (`FERRO_BLESS=1`) only when the PR states why the change is intended.
- Verification is done by a non-author.
- `ferro-cli` errors exit with status 2 and a code. Never a panic.
- Dev builds carry `debug = "line-tables-only"` (root `Cargo.toml`): backtraces keep file:line, but a debugger shows no variables. For one debugging session: `CARGO_PROFILE_DEV_DEBUG=true cargo build -p <crate>`; never commit full debug back.
- The comment rule (AGENTS.md Hard rules) is enforced in review. A future comment lint (`TODO`, `M\d-`) may only warn.

## Verifying UI (ADR 0023)
Agents drive the real windowed app with a *UI script*: no Accessibility or
Screen Recording permission is needed, because the input is injected inside
the app and screenshots come from the GPU frame.

```
scripts/ui-run qa/ui/smoke.json          # builds debug, runs, prints the out dir
scripts/ui-run --release --out /tmp/ui qa/ui/zoom.json
```

- Debug is the default build: one target per team, not a second ~4 GB release one.
  A script that needs release timings asks for it with a top-level
  `"profile": "release"` (`perf_house.json`, `perf_stress.json`); `--debug` / `--release`
  override the script. A long script sets its own whole-run limit with a top-level
  `"timeout_s": N` (`ribbon_exercise.json`: 900); `FERRO_UI_TIMEOUT` overrides it, and a
  debug run with neither gets 1500.

- The out dir (default `ui-out/<script>/`) holds `log.txt` (one line per step,
  then `PASS` or `FAIL`) and one PNG per `screenshot` step. Exit status 0 means
  every step and assert passed. **Read the PNGs**: a passing log is not a
  correct screen.
- Under the hood: `FERRO_UI_SCRIPT=<script.json> FERRO_UI_OUT=<dir> ferro`, with a
  scratch `FERRO_HOME` and a scratch `HOME` (`APPDATA`, `LOCALAPPDATA`, `XDG_CONFIG_HOME`),
  so no agent config is written; the log ends with the checksums of the real Claude Desktop,
  Claude Code and Codex configs before and after. Never run the app for a test without
  `ui-run` (or the same scratch variables). `FERRO_UI_TIMEOUT` (s, default 180; `ui-run` sets 1500 for debug) fails a hung run.
- A script is `{"steps": [{"do": "<kind>", ...}]}`. Kinds: `wait_frames n`,
  `wait_idle [timeout_s]` (until no script, AI request, AI setup job, drag,
  scroll or View Cube animation runs, a drag the script holds excepted;
  `timeout_s` for downloads and local models), `move at [frames]`,
  `press at [button] [modifiers]` / `release [at] [button]` (ADR 0023
  amendment 2: the button stays held between them, `move` drags and `release
  at` drags there first; `key` / `text` / `assert` / `screenshot` run while
  held; a click, drag, hover or open fails; a script that ends held fails at
  the `press` step; `button` `primary` / `secondary` / `middle` or `left` /
  `right`; check that nothing commits while held with `undo_label`),
  `hold mods` / `unhold` (modifier keys held across steps: every later click,
  press, key and move carries them, a step's own `mods` add to them; a script
  that ends with keys held fails at the `hold` step; example
  `qa/ui/hold_keys.json`), `click at [button] [mods]`, `double_click at`,
  `drag from to [button] [mods]`, `scroll dy [dx] at [settle] [trackpad] [frames]`
  (`trackpad: true`: two-finger scrolling split over `frames` frames),
  `pinch factor at [frames] [settle]` (trackpad pinch, > 1 zooms in), `key name [mods]`,
  `text "..."` (`\n` is Enter), `click_registry id` (a registry id such as
  `wall`, a place-prefixed copy `ribbon:wall` / `tool_strip:move` /
  `quick_access:undo`, a split head `walls` or its arrow `walls:arrow`, a
  collapsed group `group:curves`, or a Ribbon tab `tab:structure`; with
  `unless_shown id2` it does nothing when `id2` is drawn and not covered; fails when
  a window covers it), `click_label label`, `hover id` (rests for the tooltip
  delay in real time), `select category` (every placed element of a stable
  category name, `""` clears), `resize size [w, h]`, `exercise place [skip]
  [select] [shots]` (clicks every entry of `tab:<name>`, `tab:contextual`,
  `tool_strip` or `quick_access`: an enabled one must run, a disabled one is
  hovered for its reason and must not), `run_command command` (an
  `AnyCommand` object), `open path` (relative to the script; each `open`
  opens a fresh copy in the out dir: `name`, then `name-2`, `name-3`, ...), `screenshot name`, `assert` with any of `selection_count`,
  `element_count`, `undo_label`, `redo_label` (the name people read, "Move",
  as in the status bar), `tool_active`, `edit_state` (`none`, `form`, `type`,
  `element`), `invoked` (the registry entry the latest click ran),
  `no_panic: true`, `perf_start`, `perf_report label [max_ms]` (frame times
  since `perf_start`, also in `<out>/perf.txt`; fails when p95 build ms is
  above `max_ms`), and `quit`. AI Console widgets are recorded by label
  (`Use Claude`, `Advanced`, `Download local AI`, `AI input`, `Accept`,
  `New chat`, ...) for `click_label`.
- Performance regression suite: `qa/ui/perf_house.json` and
  `qa/ui/perf_stress.json` (orbit, wheel zoom, pinch, pan, select, search,
  wall preview, delete + undo; p95 build budget 50 ms, on the stress model
  80 ms for the wall preview and 100 ms for delete + undo). The stress
  fixture (2000 walls, 500 pipe segments, 48 MB) is not committed: build it
  with the commands in `qa/ui/fixtures/gen_stress.py` first. Both scripts carry
  `"profile": "release"`: frame budgets mean nothing on a debug build.
- Positions are window points `[x, y]`, `{"viewport": [fx, fy]}` (fractions of
  the viewport) or `{"drawn": id, "offset": [dx, dy]}` (the centre of a drawn
  widget such as `section:box_grip:z_max`, moved by `offset` points). Mods: `cmd` (Command on macOS, Ctrl elsewhere), `ctrl`,
  `shift`, `alt`.
- Prefer `click_registry` and viewport fractions over window points: they
  survive layout changes. Draw in the Top view (`tab:view`, `view_top`) when
  screen directions must be axis directions.
- Examples: `qa/ui/smoke.json` (every Ribbon tab), `draw_wall_floor.json`
  (typed wall lengths, floor by points), `undo_redo.json` (Cmd+Z / Cmd+Shift+Z
  labels after a move), `zoom.json` (wheel zoom, settled and mid-animation). Held drags:
  `hold_grip.json` (wall end grip in Top view: press, move, undo label unchanged
  while held, release, one new *Set wall* step).
  View suite: `view_zoom_ghost.json` / `view_zoom_frames.json` (frames during
  wheel, trackpad, pinch, View Cube animation, Move ghost, after Esc, section
  box), `view_zoom_close.json` (no grid lines through a floor up close),
  `view_section.json` (box grips, chip, plane tool and grip),
  `view_control_bar.json` (`vcb:<id>`, menu lines `vcb:item:<slug>`),
  `view_cube.json` (`view_cube:<cell>`, `view_cube:home`, `view_cube:menu`,
  `view_cube:item:<label>`; orbit styles, projection), `view_tabs.json`
  (`view_tab:<label>`, `view_tab:new`; temporary isolate stays per view),
  `ribbon_*.json` (every tab at 1440 and 1024, every entry clicked, the
  contextual tabs, the Mode group).
  Non-author verify sweeps: `verify_ghost_finish.json` (M7-19: ghost Move,
  Esc / FE / Enter, Ctrl or Cmd + Z, Converted to Direct),
  `verify_properties_windows.json` (property grid, Type properties and
  Duplicate, Phases, Project Parameters, Load Family, Tag All).
  Fixtures live in `qa/ui/fixtures/`.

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
- M7 QA (modify): egui popups (type-to-search, the undo list) fade in over egui's animation time, and a script's frames are a few ms each, so a screenshot 5 or 30 frames after opening one shows it almost transparent. Wait about 200 frames before a popup screenshot. `undo_label` / `redo_label` compare the name people read ("Move"), not the command id.
- M7-20.5 (verify sweep): Push/Pull picks the face under the last hover, so `move` to the face and wait a few frames before the `click`, or the click lands on whatever was hovered before (a wall edge). Its sequence is click, move, click (or a typed value): a `drag` does nothing. The Manage windows (Phases, Project Parameters, Load Family, Tag All) record no drawn ids, so scripts click them by window points at the default window size; keep the script at that size. Create commands read as short names in `undo_label` (`create_grid` → "Grid").
- M7-20.12: M7-20.3 (bim-model) listed a qa-release hand-off in its leaf note (`ferro-cli/tests/cli.rs` element count 10 → 14). It sat unclaimed, and the 3 failing `ferro-cli` tests showed up in other teams' `ferro-check` runs (app-ui first blamed a stale shared target). Claim a hand-off to qa-release as soon as it appears in another team's leaf, and before blaming a stale target, rebuild clean on the base branch (`cargo clean -p ferro-cli && cargo test -p ferro-cli`).
- M7-20.1 re-verify: (1) M7-20.3 made the first door or window also load its family and create its type (2 more elements), so the absolute `element_count` asserts in `draw_structure_roof_room.json` broke without any change to M7-20.1. When a placement command changes, grep `qa/ui/*.json` for `element_count` after that placement. (2) Every `--debug` ui-run exited 101 after `PASS`: the driver stopped adding its click clock to egui's time once the script was finished, so time went back and egui's debug assert panicked on the next frame. The offset now stays after the end. A non-zero exit after `PASS` means a panic after `quit`: read stderr. (3) A debug binary needs `FERRO_UI_TIMEOUT=1500` for the long draw scripts.
- PR #13 (CI flake, ubuntu): `app::account::tests::tokens_never_reach_the_session_log_or_the_status_line` failed twice on a PR with no Rust change while `main` passed. `report.rs` keeps one 200-line session log for the whole process; `report::tests::log_keeps_the_last_lines_only` records 205 lines, and on the ubuntu runner the account test is slow enough (about 0.6 s) to overlap it, so its "account signed in" line is evicted. Locally: 4 failures in 300 full-suite runs, 0 in 600 with that test skipped. A test that asserts on process-global state is flaky under parallel tests, whatever the PR changes: reproduce by looping the test binary (`target/debug/deps/<crate>-<hash> -q`, full suite, default threads), then `--skip` suspects to find the culprit. Fix handed to app-ui (a per-test-thread log under `cfg(test)`).
- PR #13 follow-up: the app-ui fix put a `#[cfg(test)] fn log()` mid-file, and `scripts/api_tree.py` treated every `#[cfg(test)]` as the start of the test module, dropping the ten public fns after it from `docs/api/TREE.md` (lint: "out of date"). Never regenerate the map to silence that lint before reading its diff: removed items mean the generator is wrong. `#[cfg(test)]` now skips only the next item (`scripts/test_api_tree.py`).
- M7-25.3: a UI run with only a scratch `FERRO_HOME` still found agent configs through the real `HOME`, and `qa/ui/ai_connect_claude.json` (Add Ferro to Claude Code / Claude Desktop) can write the real `claude_desktop_config.json` and Claude Code user config; the owner's Claude Desktop config was rewritten on 2026-11-30. `scripts/ui-run` now gives the app a scratch `HOME`, `APPDATA`, `LOCALAPPDATA` and `XDG_CONFIG_HOME` and logs the real configs' checksums. Any test that starts the app or `ferro-mcp` registration isolates every directory the app derives from the environment, not only `FERRO_HOME`.
- M7-24.22: the `open` step copied the fixture over `<out>/<name>`, the project the app still had open (its store keeps a SQLite connection for autosave), so in long scripts a reopen failed "database is locked" and the case silently ran on the previous case's state (3 of 19 reopens in the M7-24.2 audit's form script). Each `open` now gets its own copy (`copy_name`). Never write a file the app may hold open; read every `open: FAIL` in a log before trusting the steps after it.
- M7-24.18: ADR 0023 amendment 2 was rewritten after the first build (`modifiers`, `release at`, no new asserts): re-read the leaf and the ADR on the coordinator branch right before marking a leaf done. Wall grips record no drawn id, so `hold_grip.json` presses window points at the default window size (it resizes to 1440 × 900 first). A value typed while a grip is held goes to type-to-search until the tool takes typed values (M7-24.5).
- M7-24.23: every `--debug` ui-run exited 101 right after `PASS`: `raw_input` returned before adding the script's click clock once the script was finished, so egui's time jumped back ("Time shouldn't move backwards", a debug assert). The clock now applies after the end too, tested by `time_never_goes_back_after_the_last_step`. A non-zero exit after `PASS` means a panic after `quit`: read stderr. Release-only runs hide debug asserts, so run a `--debug` smoke after driver changes.
- PR #38 (Windows CI): CRLF checkouts broke byte-for-byte tests one at a time (brand SVGs, then `ffa::tests::every_library_family_reads_and_writes_back_byte_identical` on `basic_door.ffa`), because only a few generated files had `eol=lf`. The root `.gitattributes` now sets `* text=auto eol=lf` and marks binaries (png, ttf, icns, fro, ...); `brand/.gitattributes` was folded into it. Fix line endings repo-wide, not per failing file. To check without Windows: `git -c core.autocrlf=true -c core.eol=crlf checkout-index -a --prefix=<tmp>/`, then `grep -rlI $'\r' <tmp>` must find nothing. Python generators write with `newline="\n"`. Add new binary types to `.gitattributes`.
- M7-20.15 (disk): on macOS, dev builds leave their debug info in loose `debug/deps/*.rcgu.o` (split-debuginfo `unpacked`), and each rebuild adds a new set, up to 17.6 of 20 GB in one team's target. Deleting them keeps builds passing but loses file:line in backtraces until the next rebuild. `debug = "line-tables-only"` on a clean `cargo build -p ferro-app`: `.rcgu.o` 0.99 → 0.53 GiB, target 4.18 → 3.34 GiB, cargo time 2 min 26 s → 1 min 38 s. `packed` (dsymutil after every link) and `off` (no file:line on macOS) were rejected.
- 2026-12-03 disk alerts: `ui-run` built release by default, so every team kept a second ~4 GB target next to its debug one and the shared disk fell under 15 GB again. Debug is now the default; only scripts that measure time (`perf_*`) ask for release with `"profile": "release"`. A new build profile or target in a shared script costs every team's disk: default to the one the team already builds.
- 2026-12-03 app-ui `ribbon_exercise.json`: in debug it was cut at the 180 s default (step 711 of 745), and it failed now and then with "`ribbon:grid` is not on screen" right after Level. A folded Ribbon group's button toggles its slide-out; when the slide-out was still open after the previous entry, the driver's group click closed it. The exercise now clicks a folded group with `unless_shown` (skipped when the entry is already drawn), and long scripts carry `"timeout_s"`. A step that toggles UI state must check that state first, not assume it.
- M7-20.14 (full qa/ui run, 26 failing): (1) `qa/ui/fixtures/house.fro` had saved its 3D View with wall 3 hidden, so its door looked unhosted and scripts that clicked "the box" at (760, 415) went through the hidden wall; once the app honoured the view's hidden list those clicks hit the wall. A fixture's view state (hidden elements, isolate, crop) is part of the fixture: check it with `ferro-cli fingerprint` when a click lands somewhere else. (2) `unless_shown` counted a slide-out that was fading out after Escape as shown (egui keeps drawing a closing popup), so the next click found nothing; it now also requires the id not to be covered. (3) My ui-run debug default (`FERRO_UI_TIMEOUT=1500`) was guarded by `-z "$bin"` after the build had set `$bin`, so debug runs kept the driver's 180 s; test a runner default by reading the timeout the app actually reports. (4) `stress.fro` is gitignored and nothing built it, so `perf_stress` failed on every fresh checkout; ui-run now builds a missing fixture from `qa/ui/fixtures/gen_<name>.py`. (5) At 1440 × 900 the Ribbon folds groups (Modify, View, Solid, Tools, Edit): click entries in them after a guarded `{"do": "click_registry", "id": "group:<caption>", "unless_shown": "<entry>"}`, never by window point.
- M7-7.13.11 (annotation corpus): the fingerprint listed no annotation data at all, so a text note, dimension or tag corpus would have passed with any text, value or label. It now records each note's shown text, each dimension's references, values and labels, and each tag's label. Two traps in oracles: `check` and `fingerprint` read the saved model, whose local ids are compacted (the run output's ids are not the fingerprint's), and `elements` keys sort as strings (`"10"` before `"2"`). Find elements by name, category or body, and sort by the parsed id.
- M7-15.2.9 (worksharing harness): (1) two harness bugs looked like product bugs. A `Session` built with `SequentialIds` mints uids from its counter, so two copies restarted at the same start make the same uid (`UNIQUE constraint failed: elements.uid` on save); a multi-client test uses `ferro_io::SystemIds` as the app does. Core commands take `[x, y, z]` (the MCP layer fills z). (2) The random sessions found two real interop bugs within 100 seeds, now ignored repros with this leaf's id: two offline deletes of one element stop the merge (`ferro.change.missing`), and a fresh `.claim` from a dead sync lets the next writer skip sets it never pulled (lost update). Give every random test a seed that is printed and replayable (`FERRO_WS_SEED`, `FERRO_WS_TRACE`), and turn each failing seed into a small named test before narrowing the generator.
- M7-14.18 (MEP corpus): two cross-domain calls returned `ok` and did nothing: `create_pipe` with `start` on a duct connector made a free pipe, and `connect_mep` between a pipe end and a duct end at one point wrote no row and no fitting (only the on-demand fitting families were added). Both tool descriptions promise `ferro.mep.cannot_connect` / `domain_mismatch`; handed to bim-model. A corpus or refusal script never trusts `ok` alone for a connection: follow it with `list_relationships`, or read the fingerprint's connect rows (they carry `connectors`).
- M7-22.6 (view cube verify): (1) TREE had M7-22.4 `[x]` with every part verified, but none of its five commits were in `main`; the verifier found it only because the Ribbon entry still read *Parallel*. Before a verify on `main`, check each `done <hash>` of the blocking leaves with `git merge-base --is-ancestor <hash> main`. (2) In Modify, Escape clears the selection: closing a cube menu with Escape after `select` left *Lock to Selection* nothing to frame, and the step still passed. Select after the menu is closed, and read the Properties header in the screenshot. (3) A pick tool that hits empty space keeps waiting and the script still passes: zoom so the pick point lands on the model, and check the status bar line in the screenshot. (4) The *Save View* name field opens pre-filled: send Cmd+A before `text`, or the slug no longer matches. (5) Close the *View Cube Options* window with `{"do": "hover", "id": "view_cube:options"}` then `{"do": "key", "name": "Escape"}` (its drawn id and Escape since M7-22.7), never by a window point, or it covers the later screenshots.
- M7-22.8 (folded Navigate): M7-22.4 grew the View tab until *Navigate* folds into a dropdown at 1440 px, and 39 scripts that `click_registry` `zoom_extents`, `view_top` and the like failed "is not on screen" on `main`; nobody saw it because each team ran only its own scripts. `click_registry` now opens the folded group of the shown tab that holds the entry (`group:<caption>`), then clicks the entry; the step says `<id> via group:<caption>`. A Ribbon layout change can move any entry into a dropdown: after one, sweep `qa/ui` for its ids, and run one script per moved entry, not just the changed tab's own scripts.
- 2026-12-06 (HQ DISK reports): twice in one day qa-release sent Brain clean-up figures typed from expectation, not from the `cargo clean` output, and had to correct them. Every number in an hq message comes from output captured in the same step: pipe the command to a file and put `$(cat file)` or a shell variable in the message.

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
cargo test -p ferro-app ui_script
scripts/ui-run qa/ui/smoke.json
python3 scripts/api_tree.py --check
```
- `hold` / `unhold` (drawing-tools' ADR 0012 rule 2, Shift held over a face): egui keeps `i.modifiers` from the last `ModifiersChanged`, so a held key is one event at `hold`, one at `unhold`, and the held modifiers merged into every injected button, key and modifier event in between (`Hold::with_keys` in `push`); a key step's own `ModifiersChanged(NONE)` would otherwise let go of Shift. Unit variants of the internally tagged `Step` enum accept unknown fields despite `deny_unknown_fields`: write a new field-less kind as `Unhold {}`. The first `hold_keys.json` run passed but `ui-run` exited 1: under `set -e` a failed `rm -rf` of the scratch home in the EXIT trap ("Directory not empty", something still writing right after quit) replaced the app's status. The trap now retries once and warns, never changing the status.
- M7-14.34 (core-geometry's nit on M7-14.31): `expect_error` checked "nothing changed" with the undo depth and the element count, and `bench` only the code. A refusal that undid one step and made another leaves both the same, and so does the document version (an undo lowers it). `run` and `bench` now compare `script::Snapshot` (undo depth, version and the whole fingerprint) before and after each refused step; `script::tests::a_half_applied_refusal_fails_the_check` is the fixture. Compare content, not counters, when a check means "unchanged".

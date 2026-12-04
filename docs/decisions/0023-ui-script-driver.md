# 0023. UI script driver

- **Status:** Accepted (2026-11-25, owner asked for it; dev and QA only)
- **Amended by:** ADR 0038 §8 (tool, selection and view-state behaviour is tested in the `ferro-interaction` harness; UI scripts stay for visuals and the egui adapter)
- **Date:** 2026-11-25
- **Affects:** D-92 (this ADR), ADR 0022 (the registry draws the buttons the
  driver clicks), team docs qa-release and app-ui

## Context

UI bugs (ghost images while zooming, wrong undo labels, overlapping labels)
are seen only on screen. Agents cannot see the screen: driving the window from
outside needs macOS Accessibility and Screen Recording permissions, which an
agent session does not have. The headless `ui_smoke` test runs the UI without
a GPU, so the viewport shows its fallback and no pixels are produced.

## Decision

1. **Env var.** When `FERRO_UI_SCRIPT=<path.json>` is set, the app replays
   that *UI script*; unset, nothing changes. `FERRO_UI_OUT` (default
   `./ui-out`) receives `log.txt` and the screenshots. `FERRO_UI_TIMEOUT`
   (seconds, default 180) fails a script that hangs.
2. **Input.** The driver works inside the app: `eframe::App::raw_input_hook`
   drops the OS's input events and injects the script's egui events
   (pointer, buttons, wheel, keys, text, modifiers) one batch per frame. Any
   window position works, focused or not, and the user's mouse cannot
   disturb a run.
3. **Steps.** A script is a JSON array of `{"do": "<kind>", ...}` (or
   `{"steps": [...]}`): `wait_frames`, `wait_idle`, `move`, `click`,
   `double_click`, `drag`, `scroll` (wheel, or `trackpad: true` over
   `frames` frames), `pinch`, `key`, `text`, `click_registry`,
   `click_label`, `run_command`, `open`, `screenshot`, `assert`, `perf_start`, `perf_report`, `quit`.
   Positions are window points `[x, y]`, `{"viewport": [fx, fy]}`, a
   fraction of the viewport, or `{"drawn": id, "offset": [dx, dy]}`, the
   centre of a recorded widget (a section grip) moved by `offset` points. `cmd` is Command on macOS and Ctrl elsewhere.
   `wait_idle` waits for scripts, AI requests and AI setup jobs
   (detecting, registering, downloading, starting a local model); its
   optional `timeout_s` replaces the 600-frame limit for long jobs.
   Unknown kinds and fields are errors (exit code 2 before the window opens).
4. **Clicking by id.** The Ribbon, Tool Strip, Quick Access and tab row record
   the on-screen rect of every registry button they draw (`ui/drawn.rs`),
   keyed by registry id; Ribbon tabs as `tab:<name>`, the arrow part of a
   split button as `<head>:arrow` (the main part is `<head>`), a group
   collapsed for width as `group:<caption>`, an Options Bar control as
   `opt:<label>` (`opt:multiple`, `opt:angle`, `opt:apply_angle`, no label
   for `click_label`). `click_registry` clicks
   the centre of a rect drawn in the last two passes; `click_label` clicks the
   one recorded widget with that label and fails when there are none or
   several. Viewport widgets record themselves too: View Control Bar
   `vcb:<id>` and its menu lines `vcb:item:<slug>`, View Cube cells
   `view_cube:<cell>` (`top`, `top_front_right`), `view_cube:home`,
   `view_cube:menu`, `view_cube:item:<label>`, section grips
   `section:plane_grip` / `section:box_grip:<face>`, the section chip's
   `section:toggle` / `section:clear`, view tabs `view_tab:<label>`,
   `view_tab:new`. Other widgets are clicked by position.
5. **Screenshots.** `screenshot` sends `ViewportCommand::Screenshot`; the
   integration returns the composited frame, wgpu viewport included, which
   is saved as PNG (physical pixels).
6. **Timing.** The app repaints continuously while a script runs. An input
   step is followed by two settle frames (30 after a wheel event, so smooth
   scrolling ends) before the next step; `screenshot` waits for its image.
   `wait_idle` also waits for View Cube animations, and for at least 10 s
   before failing: frames are much shorter than a millisecond when the
   window is hidden.
7. **Setup.** `open` copies the file into the out folder first, so autosave
   never writes a fixture. `run_command` runs an `AnyCommand` through the
   same path as a button (one undo step).
8. **Frame times.** `perf_start` starts recording; `perf_report label
   [max_ms]` logs, under `label`, the frames since: build ms (start of the
   frame's input to the end of the UI pass, viewport scene included) and the
   interval between frames, mean / p95 / max, also appended to
   `<out>/perf.txt`. It fails when the p95 build time exceeds `max_ms`.
   `pinch factor at [frames]` sends `frames` trackpad zoom events.
9. **Result.** One line per step in `log.txt`, then `PASS` or `FAIL`. The
   process exits 0 only when every step and assert passed.
10. **Tooling.** `scripts/ui-run` builds the app (debug by default;
   `--release`, or a top-level `"profile": "release"` in the script, as the
   `perf_*` scripts have, for a release build), runs a script with a scratch
   `FERRO_HOME` and prints the out folder. Example scripts live in `qa/ui/`,
   fixtures in `qa/ui/fixtures/`.

## Alternatives considered

- **OS automation** (AppleScript, `cliclick`, `screencapture`): needs the
  permissions agents lack; flaky with window position and focus.
- **egui_kittest**: renders through its own wgpu harness, not the app's
  window, and needs a dev dependency per test; it remains an option for unit
  UI tests.
- **AccessKit lookup** for `click_label`: eframe is built without the
  `accesskit` feature; turning it on for a QA aid adds a dependency tree to
  every build.

## Consequences

- UI changes can be proven by agents with a script run and its screenshots.
- Clicking by id depends on the registry renderers calling `drawn::note`; a
  button drawn elsewhere must be clicked by position.
- A script holds window positions; a layout change can move targets. Prefer
  `click_registry` and viewport fractions.

## Amendment (2026-11-25, Ribbon QA)

- **More steps.** `hover id` moves the pointer over a recorded widget and
  holds the next step for egui's tooltip delay plus 0.3 s of real time
  (frames run unthrottled while the window is hidden, so frame counts are no
  clock). `select category` selects every placed element of a stable
  category name (types left out; `""` clears). `resize size [w, h]` sets the
  window's inner size. `exercise place` expands, when it runs, into one
  step per entry of a Ribbon tab (`tab:<name>`, `tab:contextual`), the Tool
  Strip or the Quick Access Toolbar: an enabled entry is clicked and must
  run (and start its tool), a disabled one is hovered for its reason and
  clicked and must not run, a widget is opened; Esc follows each. `skip`
  leaves entries out (native dialogs), `select` re-selects a category before
  each entry, `shots` screenshots disabled reasons and widgets.
- **`invoked` check.** `assert invoked` compares the registry entry the
  latest `click_registry` ran (`registry::invoke`), `""` for none.
- **Place-prefixed keys.** An entry drawn in several places is also recorded
  as `ribbon:<id>`, `tool_strip:<id>` or `quick_access:<id>`.
- **Covered targets.** `click_registry` fails when another window or popup
  is drawn over the centre of its target, instead of clicking that window.

## Amendment 2 (2026-12-01, press / hold / release)

For commit-on-release drags (ADR 0030 §4) a script must hold a button across steps. Step
kinds only, no new term:

- `press` (`at`: a position, `button`: `primary` default / `secondary` / `middle`,
  `modifiers` optional) moves the pointer to `at` and presses the button; it stays held.
- `move` while a button is held drags with the button down; `key`, `text`, `assert` and
  `screenshot` run while held (typed values and Esc reach the tool).
- `release` (`at`, `button`) moves to `at` and releases.
- `press` + `move` + `release` produce the same events as `drag`.
- `wait_idle` does not wait on a drag the script itself holds.
- A script that ends with a button still held fails with the step number.
- "Nothing committed while held" is checked with the existing undo-label `assert`.

## Amendment 3 (2026-12-03, hold modifier keys)

ADR 0012 rule 2 (Shift held over a face) needs a modifier key held across steps, as
amendment 2 holds a button. Step kinds only, no new term:

- `hold` (`mods`: a non-empty list, e.g. `["shift"]`) presses those modifier keys; they stay
  down until `unhold`. Every later button, key and modifier event carries them, merged with
  the step's own `modifiers`, so a step never lets go of them.
- `unhold` lets go of the held keys; a button held by `press` keeps its own modifiers.
- `hold` while keys are held, `hold` without `mods`, and `unhold` with nothing held fail at
  that step.
- A script that ends with keys held fails with the number of its `hold` step, as a held
  button does.

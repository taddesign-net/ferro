# 0038. Headless interaction layer

- **Status:** Proposed (coordinator, 2026-12-04; director-approved request 2026-12-03, TREE M7-26.1)
- **Date:** 2026-12-04
- **Affects:** D-107 (this ADR); amends D-72 (where the tool state machines live) and
  ADR 0022 (`Run::ToolMethod`, HQ todo #25, folded in here); ADR 0023 (what UI scripts
  are for); chapter 7 §7.2 (new crate); glossary (`Interaction`, interaction input,
  interaction output); team docs drawing-tools, app-ui, viewport-render, ai-agents,
  qa-release
- **Reviewers:** drawing-tools, app-ui, ai-agents, viewport-render. The director accepts.

## Context

D-72 makes every tool "an app-side state machine". The state machine itself is already
almost free of the window: `ToolState` in `ferro-app/src/tools/` takes a `ToolCtx`
(document, snap, ray, selection, level, editing, sub-picks, axis frame) and returns a
`ToolEvent` (commit, select, section, axes, message). `tools/method_tests.rs` already
drives it headless with clicks and typed values.

The rest of the interaction is spread through `FerroApp` and the egui code:

- `ui/viewport.rs` reads egui pointer state, calls `click`, `double_click` and `confirm`,
  and applies each `ToolEvent`: it runs commands, edits `FerroApp.selection` and
  `sub_sel`, and enters or leaves editing.
- `app.rs` applies typed values (`typed`) and the Options Bar values.
- `ui/type_edit.rs` owns `EditState` (Form, Element and Type editing).
- `app/views.rs` owns the active view and the open View tabs.
- `app/view_control.rs` owns temporary hide / isolate (`TemporaryView`) and the active
  workset.

So any test of "click here, then type 3000, then Tab" that goes past one `ToolState`
needs the whole app. In practice, that means a qa/ui script (ADR 0023): a debug build, a
window, and a time budget of 180 s, or 1500 s in debug, per script. The M7-20.14 full run
is 113 scripts, and most failures it fixed were behaviour (moved Ribbon entries, renamed
undo steps, hide rules), not pixels. Agents also cannot use a
tool the way a user does: MCP has the commands (`create_wall`), but not "start Wall,
method `wall.chain`, pick these points, Tab, type 3000". So an agent cannot reproduce a
user's bug, or show a ghost before it commits.

The director asked (2026-12-03) for the interaction to move out of `ferro-app` into a
headless part, driven by abstract input events and returning commands plus state, with
no window or GPU. It covers the tool state machines, selection, the active view, edit
modes and temporary hide. The goals are fast `cargo test` coverage instead of ui-run, and
AI / MCP driving tools as a user does.

## Decision

### 1. Name

- **`Interaction`** is the headless state and logic between user input and commands. It
  holds:
  - the running tool with its drawing method, options and picks;
  - the selection and sub-selection;
  - the editing state;
  - per open view: the active view, temporary hide / isolate, the axis frame and the
    section-indicator hide;
  - the active level, the active workset and the current material.
- The glossary already calls each of these pieces "app state" (rows *Temporary hide /
  isolate*, *Type editing*, *Element editing*, `DrawPlane`, *Active workset*). That phrase
  stays the plain-language word for them. `Interaction` is the one type that owns the
  headless part of app state. App state that stays in `ferro-app` (dock, Ribbon tab,
  chat, settings, camera, scene) is not part of it.
- **Interaction input** (`ferro_interaction::Input`) is one abstract user event.
  **Interaction output** (`ferro_interaction::Output`) is what one input produces (§4).
- **Don't use:** Controller, Editor (taken by the family and material editors),
  Workspace (taken by ADR 0010), InputManager, ToolManager, Session (taken by
  `ferro_core::Session`), Mode (for the whole thing).

### 2. Crate and layer direction

- A new crate, **`ferro-interaction`**, depends on `ferro-core` and `ferro-snap` only. It
  does not depend on `egui`, `eframe`, `wgpu`, `ferro-scene`, `ferro-tools`, `ferro-mcp`,
  `ferro-io` or the clock.
- It is deterministic: the same document plus the same inputs give the same outputs.
  Double-click and drag thresholds are decided by the host, which sends `DoubleClick`
  and `Drag*` inputs; the crate never reads time.
- Direction:

  ```
  ferro-core → ferro-snap → ferro-interaction → { ferro-app, ferro-mcp (tool host), ferro-cli }
  ```

  `ferro-core` never depends on it. It builds for `wasm32-unknown-unknown` like
  `ferro-core`.
- §7.2 gets the row: *`ferro-interaction` | `ferro-core`, `ferro-snap` | Tools (D-72 state
  machines), selection, editing, per-view app state; abstract input → commands plus
  state; pure, no window, no GPU*.
- The `ferro-app` row becomes: *the egui shell: input translation into `Input`, drawing of
  `Output` (ghosts, prompts, marks), panels, dock, Ribbon, camera, rendering, Ferro Link
  server, AI chat, account and Marketplace*.
- The hard rule holds: `Interaction` never mutates a `Document`. It returns commands, and
  the host runs them through `Session` in one transaction or group (§4).

### 3. Input (`Input`)

Each input is a plain serde enum, so tests, MCP and replay logs share one form:

| Input | Carries |
|---|---|
| `Pointer` | The cursor as a `Ray` (world, mm) plus the cursor position and a `Projection` (§3.1), for snapping. |
| `Click` / `DoubleClick` | The button and the modifiers (`shift`, `ctrl`, `alt`). |
| `DragStart` / `DragTo` / `DragEnd` | The button and the modifiers. Position comes from the last `Pointer`. |
| `Key` | `Tab`, `Esc`, `Enter`, `Backspace`, arrow locks, `Delete`, plus the modifiers. |
| `Text` | Typed VCB text (`"3000"`, `"3m"`, `"*4"`). Units are converted at this edge, as today. |
| `StartTool` | `{ tool, method }`: a tool kind plus an optional `DrawingMethod` key (`wall.chain`). This is what Ribbon, Tool Strip, keymap and MCP send. |
| `SetOption` | `{ option, value }`: an Options Bar value (`chain`, `height`, `type`, `multiple`…). |
| `Select` | Set / toggle / clear by `ElementId`s; for the Project Browser, schedules and MCP. |
| `Edit` | Enter or leave Form, Element or Type editing (`Finish`, `Cancel`). |
| `View` | Activate, open or close a view; temporary hide / isolate / reset; reveal hidden. |

#### 3.1 `Projection`

- `Projection` is a small value type: a 4×4 view-projection matrix and the viewport size
  in points. It implements `ferro_snap::Projector`.
- The host builds it from its camera, which stays viewport-render's. Tests and MCP build
  it from a fixed plan or iso camera through `Projection::plan(level, mm_per_px)` and
  `Projection::looking(eye, target, …)`.
- `Pointer::at(point, projection)` aims a ray through a world point, so an agent can
  "click at (3000, 0, 0)" and still get the user's snapping.

### 4. Output (`Output`)

One `Interaction::input(&mut self, doc: &Document, input: Input) -> Output`, where
`Output` holds:

- **`commit`**: `Option<Commit { commands: Vec<AnyCommand>, label }>`. These are the
  commands that finish the step. The host runs them as one undo step named `label`; this
  is today's `Commit` / `CommitAll`.
- **`preview`**: `Option<AnyCommand>`. This is the command the host evaluates on a copy
  for the ghost, as now (D-72 preview by start / rollback). Rendering stays with the
  host.
- **`changes`**: what changed in the interaction state this step: selection, editing,
  active view, temporary hide, section, axis frame, material, active workset. The host
  redraws from these and never keeps its own copy.
- **`status`**: the prompt, the hint, the measurement, the value label, the reference
  marks and the rubber band. Each is today's `ToolState` method (`prompt`, `hint`,
  `measurement`, `marks`, `rubber_band`) as data.
- **`message`**: `Option<Message>`, for the status bar and the Messages panel.
- **`refusal`**: `Option<Failure>`. This is an input that is not valid now (an unknown
  method, or text that does not parse), with a stable code (§7).

The host loop is three steps: translate the event, call `input`, run `commit` through
`Session`, and draw from `Output` plus `Interaction`'s read accessors.

### 5. What moves, and what stays

**Moves into `ferro-interaction`:**

- `tools/**` except the `impl FerroApp` blocks: `ToolState`, `ToolKind`, `ToolOptions`,
  `DrawingMethod`, `DrawPlane`, `sub`, `axes`, `geometry` and the per-tool modules;
- `EditState` (from `ui/type_edit.rs`);
- `selection` and `sub_sel`;
- the active view id, the open View tabs and the section-indicator hide (from
  `app/views.rs`);
- `TemporaryView` and the active workset (from `app/view_control.rs`);
- the active level, the axis frames and the current material.

**Stays in `ferro-app`:**

- egui input reading and translation;
- every widget, including the Options Bar's drawing (it reads `ToolOptions` from
  `Interaction`);
- the camera and the view cube;
- the scene, ghosts and rendering;
- the dock, the Ribbon, the registry's placement data, chat, settings, plugins and the
  Ferro Link server.

### 6. Command registry (`Run::ToolMethod`, folds in HQ todo #25)

ADR 0022 gets `Run::ToolMethod(ToolKind, &'static str)`: a registry entry that starts a
tool on one drawing method. It sends `Input::StartTool { tool, method: Some(key) }`.

- It replaces the hand table `tools::entry_method` (Structural Column → `column.structural`,
  Roof by Extrusion → `roof.extrusion`, Room Separator → `room.separator`). Those three
  entries become `Run::ToolMethod` rows.
- The registry test checks that every `ToolMethod` key is one of that tool's
  `DrawingMethod` keys.
- This is the whole of #25. No separate ADR 0022 amendment is written; ADR 0022 gets a
  one-line pointer to this section when this ADR is accepted.

### 7. AI and MCP

Three MCP tools drive an `Interaction` as a user does:

- `start_tool`: `{tool, method?, options?}`;
- `send_tool_input`: `{inputs: [...]}`, the §3 enum with points in the MCP units, e.g.
  `{"click_at": [3000, 0, 0]}` or `{"text": "3000"}`, plus `{"key": "tab"}`;
- `get_tool_state`: the prompt, the picks, a preview summary, the selection, the editing
  state and the active view.

How they run:

- **Linked** (Ferro Link to the open app): they drive the app's live `Interaction`, so
  the user sees the ghost, and commits are recorded with the agent's client name as now.
- **Headless** (`ferro-mcp` tool host, `ferro-cli run`): they drive an `Interaction` owned
  by the tool host, on its `Session`.
- Plain commands (`create_wall` …) stay the main path for agents. Tool driving is for
  reproducing user steps, demos and tests.

New stable strings (proposed, never renamed once released):

- the tool names `start_tool`, `send_tool_input`, `get_tool_state`;
- the codes `ferro.interaction.unknown_tool`, `ferro.interaction.unknown_method`,
  `ferro.interaction.bad_input` (text that does not parse, or an input with no meaning in
  the current step);
- the serde tags of `Input`.

### 8. Tests and UI scripts

- `ferro-interaction` has a test harness: a `Session` with levels, plus `click_at`,
  `text`, `key`, `start_tool` and `assert_committed`. It replaces `tools/method_tests.rs`
  (which moves with the tools), and runs in plain `cargo test` with no window.
- A behaviour check (what is committed, what is selected, what is hidden, which undo
  label) belongs in the harness.
- qa/ui scripts (ADR 0023) keep what only pixels show: layout, overflow, ghosts on
  screen, icons, screenshots for review.
- As each step of §9 lands, qa-release removes the script steps it covers, so the qa/ui
  run gets shorter instead of longer.

### 9. Migration, one tool at a time

Each step is one PR that leaves the app working. The ADR recommends **Select first, then
Wall**:

- Select is the smallest tool, but it carries selection, sub-selection and editing,
  which every other tool reads. Moving it first proves the input / output contract on
  the state that matters most.
- Wall then proves a drawing tool: methods, Tab, VCB, chain, the level and work-plane
  rule, and a commit.

| Step | Team | What |
|---|---|---|
| 1 | drawing-tools | Crate skeleton: `Interaction`, `Input`, `Output`, `Projection`, the harness. Mechanical move of `tools/**`, without the `impl FerroApp` blocks, plus `EditState` (app-ui reviews) and selection. Select through `Interaction::input`; the other tools keep their current call path inside the crate. Tests: Select set / toggle / box / double-click into editing / Esc out. |
| 2 | app-ui | `ferro-app` adapter: egui → `Input`, `Output` → run / ghost / status / messages. `Run::ToolMethod` (§6). `entry_method` removed. Every existing ui test and qa/ui script still passes. |
| 3 | viewport-render | `Projection` from the camera, `Pointer` from the cursor, ghosts from `Output.preview`. No camera code in the crate. |
| 4 | drawing-tools | Wall through `Interaction::input`, with harness tests for every Wall method (basic, degenerate, a 0° / 30° / 45° edge, 5 km). qa-release then drops the covered steps of the Wall scripts. |
| 5 | app-ui | Active view, View tabs and temporary hide / isolate into `Interaction` (`views.rs`, `view_control.rs` state), with harness tests. |
| 6 | ai-agents | `start_tool`, `send_tool_input`, `get_tool_state` (§7), linked and headless, plus `gen_python`. |
| 7 | qa-release | CI runs the crate's tests on every PR. Script steps covered by steps 1–6 are removed. The ADR 0023 team rule says behaviour goes to the harness. |
| 8+ | drawing-tools | The remaining tools, one tool family per PR (shapes, curves, solid, MEP, annotation…), each with harness tests. Filed as leaves once step 4 lands. |

Order:

- Step 1 blocks the rest.
- Steps 2 and 3 follow step 1, in parallel.
- Steps 4 and 5 follow step 2.
- Step 6 follows steps 4 and 5.
- Step 7 runs alongside steps 4–6.

### 10. Ownership

| Path | Owner |
|---|---|
| `crates/ferro-interaction/**` (default) | drawing-tools |
| `crates/ferro-interaction/src/editing.rs`, `src/view_state.rs` (editing, active view, View tabs, temporary hide) | app-ui |
| `Projection` (`src/projection.rs`) | viewport-render; drawing-tools reviews |
| MCP surface (§7) in `ferro-tools` / `ferro-mcp` | ai-agents |
| The `ferro-app` adapter | app-ui (`ui/**`, `app.rs`); viewport-render (`ui/viewport.rs`) |

The team docs get these globs when this ADR is accepted.

## Alternatives considered

- **Keep the interaction in `ferro-app` and test through `ui_smoke` / qa/ui.** That is
  today's path: slow, needs a window, flaky under occlusion (M7-20.14's
  `properties_base_constraint`), and gives agents nothing. Rejected; this ADR exists to
  replace it.
- **A module inside `ferro-app` instead of a crate.** It is cheaper to start. But
  `ferro-app` pulls in `eframe` / `wgpu`, so `cargo test` still builds the GPU stack, and
  `ferro-mcp` / `ferro-cli` cannot depend on it. Rejected.
- **Put it in `ferro-core` (`ops` or a new layer).** `ferro-core` decides *what the model
  is*; tools decide *how a user gets there* (D-81: level, top and host are inferred in
  the tool, never in core). Rejected; it keeps core small (§7.2 rule 1).
- **Move everything at once.** `tools/mod.rs` alone is 3,178 lines. A big-bang move
  would block every drawing-tools and app-ui leaf for its duration. Rejected for §9.
- **Wall first.** It proves a drawing tool sooner, but it would move before selection
  and editing exist in the crate, so it would need temporary bridges back into
  `ferro-app`. Kept as the second step.
- **Keep #25 as its own ADR 0022 amendment.** It would be the same code path twice.
  Folded into §6.

## Consequences

- **Easier:**
  - behaviour tests run in `cargo test` in seconds, and qa/ui runs shrink to visuals;
  - agents can reproduce a user's exact steps, and show a ghost before committing;
  - replay of a recorded `Input` log gives deterministic bug reports;
  - the registry starts a tool on a method by data (#25).
- **Harder:**
  - for one migration period, tools exist in two call paths. Step 1 moves them
    mechanically and keeps behaviour, and every step keeps the full suite green;
  - one more crate in the workspace.
- **Spec work when accepted:**
  - D-107 in the register;
  - D-72 reworded ("a `ferro-interaction` state machine" instead of "app-side");
  - the §7.2 rows;
  - three glossary rows;
  - an ADR 0022 pointer;
  - an ADR 0023 note on what scripts are for;
  - the team-doc globs;
  - AGENTS.md team map (drawing-tools: + `ferro-interaction`).
- **Stable strings:** §7's three tool names, three codes and the `Input` serde tags.
- **Open questions for the reviewers:**
  - (a) drawing-tools: is the crate-level split by module (§10) workable, or should app-ui's
    modules be a second crate?
  - (b) viewport-render: is a matrix plus viewport size enough for `Projector`, or does
    snapping need more of the camera?
  - (c) ai-agents: are the tool names and the linked / headless split right, and should
    `send_tool_input` return an `Output` per input or only the last?
  - (d) app-ui: does the Options Bar read `ToolOptions` from `Interaction` cleanly, or must
    some options stay app-side?

# 0038. Headless interaction layer

- **Status:** Accepted (director, 2026-12-04: "đồng ý ADR 0038, cho làm bước đầu luôn");
  drafted by coordinator (TREE M7-26.1), reviewed by drawing-tools, app-ui, ai-agents and
  viewport-render (2026-12-04), all findings folded in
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

- A new crate, **`ferro-interaction`**, has normal dependencies on `ferro-core` and
  `ferro-snap` only (dev-dependencies may add `ferro-kernel` for the solid-tool tests). It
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
| `Pointer` | `{ cursor, projection, modifiers }`: the cursor position in points (the space of `projection.rect`), the view's `Projection` (§3.1) and the held modifiers; the picking `Ray` is derived (`projection.ray(cursor)`), not carried (as built in M7-26.13, 2026-12-05). Modifiers: (`shift` locks the inferred direction, `ctrl` copies while moving; the host maps macOS Cmd to `ctrl`), so a held key changes the preview before any click. |
| `Click` / `DoubleClick` | The button and the modifiers (`shift`, `ctrl`, `alt`). |
| `DragStart` / `DragTo` / `DragEnd` | The button and the modifiers. Position comes from the last `Pointer`. |
| `Key` | An `InputKey` (`Tab`, `Esc`, `Enter`, `Backspace`, arrow locks, `Delete`) plus the modifiers. The value type is `InputKey`, not `Key`, because *Key* is a forbidden word in the glossary (the `ElementId` row) (M7-26.2.1, 2026-12-04). |
| `Text` | Typed VCB text (`"3000"`, `"3m"`, `"*4"`). Units are converted at this edge, as today. |
| `StartTool` | `{ tool, method }`: a tool kind plus an optional `DrawingMethod` key (`wall.chain`). This is what Ribbon, Tool Strip, keymap and MCP send. |
| `SetOptions` | The whole typed `ToolOptions` (type ids, mm values, `chain`, `multiple`, curve, MEP and family options), as `apply_tool_options` takes it today; no string keys (app-ui review, 2026-12-04). |
| `Select` | Set / toggle / clear by `ElementId`s; for the Project Browser, schedules and MCP, and for box select: the host computes the box hits (it needs the scene meshes, the hidden set and the annotation overlay rects) and sends them as `Select { ids, op }`. A sub-pick box needs only `Projection` and stays inside. `Select { ids, op, from }` with `from: SelectFrom`: `ById` (Project Browser, search, schedules, System Browser, MCP; kept while editing, a list pick is not a pick in the view; the default, also in serde: a journal entry or an agent's `Select` without `from` is `ById` and keeps its ids while editing) or `Viewport` (box select; while editing only what is edited is picked) (as built in M7-26.10, 2026-12-05). |
| `Edit` | Enter or leave Form, Element or Type editing (`Finish`, `Cancel`). |
| `View` | Activate, open or close a view; temporary hide / isolate / reset; reveal hidden. |
| `Answer` | `{ choice }`: the user's answer to the last `Output.ask` (§4). |
| `Undone` / `Redone` | `{ step }`: the host ran undo or redo on its `Session`; `Interaction` restores the selection around that step and cancels a running tool. |

*Interim `Pointer` (2026-12-04, from M7-26.2.1):* until step 3, `Pointer` is
`{ ray, snap, modifiers }`, where `snap` is the host's `ferro_snap::SnapResult` under the
cursor. Step 3 (M7-26.4, crate side M7-26.13, done 2026-12-05) replaced it with the cursor
position and a `Projection`, so `Interaction` runs the snap itself (§5). `Input` gets no serde derive and no MCP shape
while `snap` is there, so the interim field never becomes a stable string.

#### 3.1 `Projection`

- `Projection` is a small value type: `{ origin: Point3 (f64), view_proj, rect }`.
  - `view_proj` is relative to `origin`, as `FrameCamera` keeps it (D-05), so a 5 km
    model keeps sub-millimetre picks. A plain f32 world matrix gives ~0.5 mm steps at 5 km.
  - `rect` is `[x, y, w, h]` of the viewport in **points**, not pixels. The cursor,
    `tolerance_px` and `near_first_px` are in the same points; `pixels_per_point` stays
    host-side.
  - It implements `ferro_snap::Projector`. A matrix plus rect is enough: ortho vs
    perspective and the near plane are in the matrix (viewport-render review, 2026-12-04).
- Derived methods: `ray(cursor)`, `mm_per_point(p)`, `is_parallel()`.
  `Pointer::at(point, projection)` uses `ray()`, so headless and app rays match, and an
  agent can "click at (3000, 0, 0)" and still get the user's snapping.
- The host builds it from its camera, which stays viewport-render's. Tests and MCP build
  it with `Projection::plan(centre, mm_per_point, rect)`, a plan view down onto the
  horizontal plane through `centre` (a `Point3`; for a level, its `z` is the level
  elevation), screen up along +Y, or `Projection::looking(eye, target, up, fov_y, parallel,
  rect)`, perspective with the vertical field of view `fov_y` (radians) or, with
  `parallel`, the parallel view framed as the perspective one at the target. Both return
  `None` on degenerate input. `view_proj` is f64, because an f32 inverse loses depth
  precision (wording as built in M7-26.4, 2026-12-05).

### 4. Output (`Output`)

One `Interaction::input(&mut self, doc: &Document, input: Input) -> Output`, where
`Output` holds:

- **`undo_step`**: `Option<UndoStep { commands: Vec<AnyCommand>, label }>`. These are the
  commands that finish the step. The host runs them as one undo step named `label`; this
  is today's `ToolEvent::Commit` / `CommitAll`. (Not `Commit`: the glossary keeps that
  word out, amendment 2026-12-04.)
- **`preview`**: `Option<AnyCommand>`. This is the command the host evaluates on a copy
  for the ghost, as now (D-72 preview by start / rollback). Rendering stays with the
  host.
- **`changes`**: what changed in the interaction state this step: selection, editing,
  active view, temporary hide, section, axis frame, material, active workset. The host
  redraws from these and never keeps its own copy.
- **`status`**: the prompt, the hint, the measurement, the value label, the reference
  marks, the rubber band, the hovered face (the face highlight), the live section box and
  the push / pull direction arrow. Each is today's `ToolState` method (`prompt`, `hint`,
  `measurement`, `marks`, `rubber_band`, `hover_face`, `section_preview`, `align_arrow`)
  as data. That is everything `ui/viewport.rs` draws from the tool today.
- **`message`**: `Option<Message>`, for the status bar and the Messages panel.
- **`refusal`**: `Option<Failure>`. This is an input that is not valid now (an unknown
  method, or text that does not parse), with a stable code (§7).
- **`ask`**: `Option<Question { code, choices }>`. A step that needs the user's
  confirmation, e.g. "Edit family freely?" on double-clicking a parametric family instance
  (M7-24.16, `FamilyEditWarning`). The host shows its modal and sends `Input::Answer`; the
  harness and MCP answer it directly, so an agent sees the question instead of a silent
  no-op.
- **`panel`**: `Option<Panel>` (`Properties` for Element editing, `Type` for Type editing):
  the panel the host shows when editing starts.
- **`text_edit`**: `Option<ElementId>`: a text note whose text the host edits in place
  (ADR 0016 §9), e.g. after a double-click on it.
- The edit base (where the current edit started, for Finish / Cancel) lives only in
  `Interaction`; the host reads it with `Interaction::edit_base()` and keeps no copy
  (`panel`, `text_edit` and the one edit base as built in M7-26.10, 2026-12-05).

The host loop is three steps: translate the event, call `input`, run `undo_step` through
`Session`, and draw from `Output` plus `Interaction`'s read accessors.

### 5. What moves, and what stays

**Moves into `ferro-interaction`:**

- `tools/**` except the `impl FerroApp` blocks: `ToolState`, `ToolKind`, `ToolOptions`,
  `DrawingMethod`, `DrawPlane`, `sub`, `axes`, `geometry` and the per-tool modules;
- `EditState` (from `ui/type_edit.rs`), the Esc ladder (ADR 0030 amendment 1 §2: Esc →
  Select, a second Esc leaves editing) and `converted_direct` (the banner's "converted to
  Direct while editing" note), so the banner keeps no copy of its own. The 1.9k lines of
  the Type panel stay as widgets;
- `selection` and `sub_sel`, with the selection history (`app/history.rs`
  `SelectionSteps`) that restores the selection around each undo step;
- from `app/views.rs` `ViewState`, only `active`, `open` (the View tabs) and
  `section_hidden`. `cameras` (per-view camera memory, viewport-render's), `loaded` (the
  last view applied to the screen) and `rename` (the tab's text buffer) stay in
  `ferro-app`;
- `TemporaryView` and the `is_hideable` rule (datums included, M7-20.14.1), so VH / HH are
  tested headless, and the active workset as a value (from `app/view_control.rs`; the
  worksets window stays);
- the active level, the axis frames and the current material;
- the snap inputs, so a headless `click_at` snaps exactly as the app does
  (viewport-render review, 2026-12-04): the `SnapScene` cache (excluding moving elements,
  rebuilt per document), the last hovered edge direction (`ref_dir`), the axis,
  Shift and edge locks (`axis_lock`, `shift_lock`, `edge_lock`), the connector snap and the editing filter on a pressed pick (today in
  `ui/viewport.rs` and `app.rs`). `Interaction` runs `ferro_snap::snap` and the lock
  projection itself from `Pointer`. This lands in step 3, before Wall (step 4);
- the parse / format half of `units.rs` (`parse_length`, `parse_lengths`, `parse_angle`,
  length and angle formatting), which the tools call. `units.rs` is app-ui's and imports
  `eframe` for its drag widget, so only the parse / format half moves, in step 1a; the
  widget stays;
- the grip-drag logic of `ui/handles.rs` (drawing-tools), in its own step after Wall; the
  grip widgets stay in the app.

**Stays in `ferro-app`:**

- egui input reading and translation;
- every widget, including the Options Bar's drawing: it reads `ToolOptions`, the tool,
  editing, the active view and `converted_direct` from `Interaction`, and writes through
  `SetOptions`, `StartTool { method }` and `Text`. The live VCB text buffer while typing,
  display-unit conversion and the bar's layout rect stay app-side;
- the camera and the view cube;
- the scene, ghosts and rendering: preview evaluation (start / rollback on a copy) and its
  tessellation into the ghost mesh stay in `scene.rs`, so `ferro-interaction` never
  depends on `ferro-scene`;
- the Select overlay pick of datums and annotation (levels, grids, reference planes, text
  notes, dimensions, tags), which needs the overlay's screen rects: the host does it and
  sends the hit as `Select`, so a headless hover never picks a datum or a tag
  (viewport-render review of M7-26.13, 2026-12-05);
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

Three MCP tools drive an `Interaction` as a user does. These are query / drive tools,
not Commands: their commits run existing commands, so undo and the journal stay per
command. `ferro-mcp`'s parity test (`every_command_has_a_tool_with_the_same_name`) checks command
→ tool only, as for
`get_element`, `list_elements`, `link_status` and `run_python`.

- `start_tool`: `{tool, method?, options?}`. Its description says "a Ferro tool (Ribbon /
  Tool Strip), not an MCP tool".
- `send_interaction_input`: `{inputs: [...], projection?}`, the §3 enum with points in
  the MCP form (`[x, y, z]` in mm, or strings with units, as `point()`), e.g.
  `{"click_at": [3000, 0, 0]}`, `{"text": "3000"}`, `{"key": "tab"}`. It also carries
  `select`, `edit`, `view`, `set_options` and `answer`.
- `get_interaction_state`: the prompt, the picks, a preview summary, the selection, the
  editing state and the active view.

The `interaction` names follow the glossary term: these tools carry selection, editing
and view inputs as well as tool inputs (ai-agents review, 2026-12-04).

**Result of `send_interaction_input`.** One compact entry per input: `{index, undo_step?:
{label, created}, refusal?, message?, prompt}`.

- It stops at the first refusal and returns the entries so far plus the refusal with its
  input index. Inputs before it keep their commits, each its own undo step, as in the UI.
- The full preview summary and the state come only on the last entry (or from
  `get_interaction_state`), to keep payloads small.

**Projection.**

- The default is `Projection::plan(active level, fixed mm_per_point, fixed rect)`, in linked and
  headless mode alike, so a run is reproducible.
- An optional `projection`, `{"plan": {...}}` or `{"looking": {eye, target}}`, lets a
  run reproduce a user's view.
- The live app camera is never used implicitly, so snaps do not change with the user's
  zoom.

How they run:

- **Linked** (Ferro Link to the open app): they drive the app's live `Interaction`, so
  the user sees the ghost, and commits are recorded with the agent's client name as now.
  - `start_tool` cancels the user's running tool, as if the user pressed Esc and then the
    Ribbon button, and posts a status message that the agent took over.
  - A `send_interaction_input` batch runs whole on the UI thread in one frame
    (`link.rs`), so user input never interleaves with it.
- **Headless** (`ferro-mcp` tool host, `ferro-cli run`): the tool host keeps one
  `Interaction` per `Session`.
  - `new_document` and `open_document` reset it.
  - `undo` / `redo` while a tool runs cancel the tool first, as in the app.
- Plain commands (`create_wall` …) stay the main path for agents. Tool driving is for
  reproducing user steps, demos and tests.
- The command registry (ADR 0022) gets `ELSEWHERE` rows for the three tools (not
  `Gaps`), so `every_user_verb_mcp_tool_has_an_entry_or_a_documented_place` passes;
  app-ui adds them in step 6.

New stable strings (proposed, never renamed once released):

- the tool names `start_tool`, `send_interaction_input`, `get_interaction_state`;
- the codes `ferro.interaction.unknown_tool`, `ferro.interaction.unknown_method`,
  `ferro.interaction.bad_input` (text that does not parse, or an input with no meaning in
  the current step);
- the serde tags of `Input` (incl. `SelectFrom`'s `by_id` / `viewport`, M7-26.10);
- the `Output.ask` question code `ferro.interaction.edit_family_freely` ("Edit family
  freely?", §4) and its `Answer` choices `continue` (go ahead) and `cancel` (change
  nothing) (added 2026-12-04, from M7-26.2.1).

### 8. Tests and UI scripts

- `ferro-interaction` has a test harness: a `Session` with levels, plus `click_at`,
  `text`, `key`, `start_tool` and `assert_undo_step`. It replaces `tools/method_tests.rs`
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
| 1a | drawing-tools | Crate skeleton (`Interaction`, `Input`, `Output`, `Projection`) and the pure move of `tools/**`, about 16.3k lines, without the two `impl FerroApp` blocks (`tools/mod.rs`, `family_edit.rs`), plus the parse / format half of `units.rs` (app-ui reviews). No behaviour change; the diff is mostly renames. `tools/tests.rs` (egui and `ferro-io`) stays in `ferro-app`. A short freeze of `tools/**` is announced while it lands, since every open branch touching it conflicts. |
| 1b | drawing-tools | `EditState` (app-ui reviews), selection and sub-selection, Select through `Interaction::input`, the harness. Tests: click select, Shift toggle, box hits from the host, double-click into editing, Esc out. |
| 2 | app-ui | `ferro-app` adapter: egui → `Input`, `Output` → run / ghost / status / messages. `Run::ToolMethod` (§6). `entry_method` removed. Every existing ui test and qa/ui script still passes. |
| 3 | viewport-render | `Projection` from the camera (`camera.rs`: `Projection::from(FrameCamera)`, or `FrameCamera` wraps one), `Pointer` from the cursor (`ui/viewport.rs`), ghosts from `Output.preview` (`scene.rs`). The snap pipeline (§5) moves with drawing-tools writing the crate side. No camera code in the crate. `section_grip.rs` and `view_cube.rs` keep `FrameCamera`; they are not interaction. |
| 4 | drawing-tools | Wall through `Interaction::input`, with harness tests for every Wall method (basic, degenerate, a 0° / 30° / 45° edge, 5 km). qa-release then drops the covered steps of the Wall scripts. |
| 5 | app-ui | Active view, View tabs and temporary hide / isolate into `Interaction` (`views.rs`, `view_control.rs` state), with harness tests. |
| 6 | ai-agents | `start_tool`, `send_interaction_input`, `get_interaction_state` (§7), linked and headless, plus `gen_python`; app-ui adds the three `ELSEWHERE` registry rows. |
| 4b | drawing-tools | Grip drags: the drag logic of `ui/handles.rs` through `Interaction::input`; the grip widgets stay in the app. |
| 7 | qa-release | CI runs the crate's tests on every PR. Script steps covered by steps 1–6 are removed. The ADR 0023 team rule says behaviour goes to the harness. |
| 8+ | drawing-tools | The remaining tools, one tool family per PR (shapes, curves, solid, MEP, annotation…), each with harness tests. Filed as leaves once step 4 lands. |

Order:

- Step 1a blocks the rest; 1b follows 1a.
- Steps 2 and 3 follow step 1b, in parallel.
- Steps 4 and 5 follow steps 2 and 3 (Wall needs the snap pipeline from step 3); 4b follows 4.
- Step 6 follows steps 4 and 5.
- Step 7 runs alongside steps 4–6.

*Interim host bridge (Brain, 2026-12-04, for step 2):* from step 2, `Interaction` is the
single owner of the tool, the selection and the editing state; `ferro-app` keeps no copy.
Code not yet moved (the snap and locks in `ui/viewport.rs`, grips in `ui/handles.rs`, the
tools of steps 4 and 8+) reaches that state through a host bridge on `Interaction`:
`tool_mut`, `tool_parts_mut`, `selection_mut`, `sub_selection_mut`, `set_editing` and
`set_converted_direct` (as built in M7-26.3), plus `locks_mut` (M7-26.14: the direction locks, for the
host's click and Esc paths not yet sent as inputs; goes with steps 4 and 8+). `Select`, `Edit::Enter` / `DoubleClick` and
`Answer` also stay on the bridge until M7-26.10 / M7-26.11, because routing them through
`input()` changes behaviour today. The bridge is not part of `Input` /
`Output`, has no MCP shape and no stable strings, and each part goes when its step moves
the caller in (steps 3, 4 and 8+); it is removed with the last of them.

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
- **Reviewers' questions** (all four answered 2026-12-04; nothing left open for the
  director except acceptance):
  - (a) drawing-tools: answered 2026-12-04: one crate (tools read editing and sub-picks on the
    hot path; a second crate would force a trait boundary there), on condition that the
    team-doc globs give `editing.rs` and `view_state.rs` to app-ui and tools use only their
    pub API. Their other findings are folded into §2, §3, §5 and §9 (modifiers on
    `Pointer`, the snap pipeline and locks, box hits from the host, grip drags, the units
    split, steps 1a / 1b and the freeze).
  - (b) viewport-render: answered 2026-12-04 and folded into §3.1, §4, §5 and §9 step 3
    (origin-relative matrix and rect in points; snap inputs move; three more status
    items; ghost evaluation stays in `scene.rs`).
  - (c) ai-agents: answered 2026-12-04 and folded into §7 (no hard-rule conflict;
    registry rows; linked concurrency; MCP projection; headless lifetime; `interaction`
    names; one result entry per input).
  - (d) app-ui: answered 2026-12-04 and folded into §3, §4 and §5 (the `ViewState` split,
    selection history with `Undone` / `Redone`, `Output.ask` with `Answer`, the Esc ladder
    and `converted_direct`, `is_hideable`, typed `SetOptions`; the Options Bar reads and
    writes `Interaction` cleanly). On (a), app-ui agrees: one crate with clear globs.

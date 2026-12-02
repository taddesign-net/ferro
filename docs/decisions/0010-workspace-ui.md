# 0010. Workspace UI: Revit + SketchUp shell

- **Status:** Accepted (2026-11-24, owner decision)
- **Date:** 2026-11-24
- **Affects:** chapter 5 (glossary), chapter 7 (`ferro-app`), D-60 (orbit)

## Context

The app grew as a menu bar, a fixed left tool column, one long right panel and
floating windows (AI chat, material editor). The owner wants the workspace to
combine Revit (ribbon, Modify tab, dockable panels, View Cube, Project
Browser, type editing) with SketchUp (vertical tool strip, direct modelling)
and ArchiCAD (edit handles next to the element). Everything carries the Ferro
logo. All of it is app-only: no change to `ferro-core`, documents or MCP.

## Decision

1. **Logo.** One vector logo (`ferro-app/src/logo.rs`, drawn with egui shapes,
   no image dependency) used for the window / Dock icon, the Start screen, the
   About window and the top-left of the Ribbon. `packaging/Ferro.icns` is
   generated from the same drawing.
2. **Start screen** (Revit Home / SketchUp Welcome). The app opens on it
   unless a file was passed. It shows: *New from template* (Architectural,
   Structural, Interior, Massing / SketchUp-style, Empty — each a recipe of
   commands run on a new `Document`, e.g. levels, wall / floor types), *Open…*,
   and *Recent projects* (last 12 paths with time, from the app settings).
   `File → Home` returns to it.
3. **Ribbon** (Revit). A tabbed band under the title: *Architecture* (Wall,
   Floor, Door, Window, Level, Roof / Column / Stair shown disabled until they
   exist), *Massing* (SketchUp tools: Line … Section; they create or edit a
   `Form`), *Modify* (always active on the selection: Move, Copy, Rotate,
   Mirror, Align, Scale, Offset, Delete, Pin, Join / Cut / Boolean group),
   *View* (display styles, section, View Cube / orbit settings, panels),
   *Manage* (project settings, materials, phases, design options, keymap),
   *Plugins* (the *AI* tab was replaced by one *AI* button, third AI
   amendment below; the tabs were rearranged in Revit's order, *Massing*
   became *Massing & Site* and *Plugins* became *Add-ins* in ADR 0022
   amendment 2). When the selection
   is non-empty a contextual tab *Modify | <Category>* is added and selected.
   The menu bar is folded into a File (application) button at the left of
   the ribbon.
4. **Tool Strip** (SketchUp). A vertical strip of icon buttons at the left
   of the viewport. Modify tools (Select, Move, Rotate, Scale, Mirror, Align,
   Offset, Eraser, Paint, Tape) are always enabled; drawing tools (Line,
   Rectangle, Circle, Arc, Polygon, Push/Pull) are enabled when a `Form` is
   being edited or nothing is selected (drawing then creates a Form), as in
   Revit's in-place mass editor.
5. **Dock** (Revit / Visual Studio). Panels are tabs of a dock tree
   (`egui_dock`): any panel can be dragged to any side, stacked as tabs,
   split, floated or closed and reopened from *View → Panels*. The layout is
   saved in the app settings (`dock_layout`) and *View → Reset layout*
   restores the default: viewport centre; right column with two tab stacks
   (top: *Properties* | *Type*; bottom: *Project Browser* | *Materials*),
   like Premiere's narrow panel column; bottom: *AI Console* collapsed into a
   tab beside *Messages*. Panels: Viewport, Properties, Project Browser
   (project, levels, views, phases, design options, tags), Materials,
   AI Console, Messages.
6. **View Cube** (Revit). Top-right of the viewport: faces, edges and corners
   are clickable (animate to that view), a home button, and a small menu with
   *Orbit style*: `Revit` (Shift + middle drag orbits around the selection
   or the point under the cursor, middle drag pans, wheel zooms to cursor) or
   `SketchUp` (middle drag orbits, Shift + middle pans), plus Perspective /
   Parallel. The choice is saved in the app settings.
7. **Edit handles** (ArchiCAD pet palette + Revit grips). On a selected
   element the viewport draws, in screen space: a small handle button at its
   first corner — clicking it opens a radial menu (Move, Copy, Rotate,
   Mirror, Delete, Pin and category commands: floor *Add point on edge*,
   wall *Flip*, *Disallow join*); drag grips (wall ends, floor vertices and
   edge midpoints, Form bounding-box faces) that run existing commands
   (`set_wall`, `set_floor`, `move_elements`, `scale_elements`) on release
   with a live preview. All changes go through commands; nothing else
   mutates the document.
8. **Type editing** (Revit Edit Type, made visual; entry amended by ADR 0030 amendment 1:
   double-click now enters Element editing, Type editing opens from *Edit Type*). Double-clicking an
   element edits it: a `Form` enters Form editing (drawing tools enabled);
   a typed element (walls, floors, openings) enters *type editing*: the
   *Type* panel lists every `FamilyType` of that category in the project
   with instance counts, the elements of the edited type are highlighted,
   every other element is drawn ghosted (translucent, desaturated), and a
   banner reads "Editing type <name> — changes apply to N elements".
   *Finish* (FE, Enter) leaves; Esc cancels (ADR 0012 amendment 2). Changes are `set_*_type` / `set_element_type`
   commands.
9. **AI Console** (replaced by the second amendment below). The floating chat window becomes a dock panel styled
   like a terminal (monospace, prompt line, history with ↑ / ↓, tool calls
   and proposals inline). It uses the existing chat backend and Ferro Link.
10. **Not in this ADR** (need core work and their own ADR): loadable
    families and a family editor, the `mirror_elements` and `align_elements`
    commands. Until they exist the Mirror / Align buttons are shown disabled
    with "Needs mirror_elements (ADR pending)". *Update: the commands
    landed with ADR 0017 and the buttons are enabled; families are ADR
    0013.*

## Alternatives considered

- *Keep the menu + left column and only add a ribbon.* Rejected: the owner
  asked for dockable, rearrangeable panels.
- *`egui_tiles`* instead of `egui_dock`: comparable; `egui_dock` has the
  Visual Studio-style drop targets and floating windows the owner asked for.

## Consequences

- New dependency `egui_dock` (MIT, egui 0.37) in `ferro-app` only.
- `app.rs` is split: `ui/ribbon.rs`, `ui/tool_strip.rs`, `ui/dock.rs`,
  `ui/start.rs`, `ui/view_cube.rs`, `ui/handles.rs`, `ui/type_edit.rs`,
  `ui/ai/` (was `ui/ai_console.rs`), `logo.rs`.
- App settings gain `dock_layout`, `recent_projects`, `orbit_style`
  (and `dock_layout_version`, 2026-11-24 amendment).

## 2026-11-24 amendment

Owner's layout changes (M7-8 *Layout v2*). They replace the matching parts
of §3 and §5.

1. **Default dock layout.** *Properties* | *Type* over *Project Browser* |
   *Materials* move to a column on the **left** of the viewport. The *AI
   Console* moves from the bottom to a full-height column on the **right**,
   with *Messages* as a small tab stack under it. App settings gain
   `dock_layout_version`; a layout saved from another version of the
   default is replaced by the current default once, so users are not kept
   in the old layout.
2. **Ribbon rows as Revit, top to bottom.** (a) A slim *Quick Access* row:
   the logo at the far left, the File (application) button, the Quick
   Access Toolbar (Open, Save, Undo, Redo, Measure; Section left it in §5), the project /
   file name and the active view centred, the workspace picker at the
   right; (b) the ribbon tab row; (c) the ribbon panel of groups.
3. **Fixed ribbon height.** The ribbon panel has a fixed height (72 pt of
   buttons, 16 pt of captions, 92 pt with padding; the whole Ribbon is
   145 pt). The contextual *Modify | <Category>* tab never makes it taller,
   so the viewport does not move when the selection changes. Groups that do
   not fit the window width scroll horizontally (mouse wheel or the scroll
   bar); they never wrap or grow vertically. Collapsing groups into
   dropdown buttons, as Revit does, may come later. (Done in ADR 0022
   amendment 2: groups collapse from the right; the scroll bar is only the
   last resort.)
4. **View tabs** (glossary). Above the viewport, inside the *Viewport* dock
   tab, a tab bar shows one View tab per open View (3D, plan, section), as
   Revit's document tabs. A click activates the view (camera, cut, display
   style, phase, hidden elements); × closes the tab (the last one stays);
   opening a view from the Project Browser adds or focuses its tab; + creates
   a 3D view through the `create_view` command. The list of open tabs is
   app state only, never part of the document. All View tabs share the one
   viewport camera and renderer: leaving a view stores its camera in it as
   before (one `set_view` step, only if the camera moved).
5. **Section visibility** (M7-9). A section plane or section box kept in a
   3D view used to cut the model with no sign on screen. Now: (a) while the
   active 3D view has one, the *section indicator* at the right end of the
   View tab bar reads "Section on" with *Hide* / *Show* (draws the view
   uncut for now; app state, never saved, reset when the view or its cut
   changes) and *Clear* (removes plane and box with one `set_view` step,
   undoable); (b) the viewport draws the section plane as a faint outline
   over the model's bounds with a *section grip* at its centre: clicking
   selects it, dragging the grip's arrow moves the plane along its normal,
   one `set_view` step on release, Esc cancels; (c) when a new element lies
   entirely on the cut-away side, the status bar says so with a *Clear
   section* link; (d) Section leaves the Quick Access Toolbar (it was easy
   to click by mistake) and stays in the View and Massing ribbon tabs.
6. **Command model, type-to-search, edit mode, section display** (M7-11).
   The owner found tools that stay "held", a cut that hides like a cat, and
   no visible double-click editing. Now:
   (a) **Idle is selection.** There is no sticky Select tool: when no
   command runs the viewport selects (click, window, crossing, Shift). The
   Tool Strip loses its Select button; every Ribbon tab starts with a
   *Select* group whose *Modify* button ends the running command (Revit).
   (b) **Command lifecycle.** A command ends after one finished use and the
   app goes back to selecting, unless its *Chain* (Wall, Line) or
   *Multiple* (Move, Rotate, Scale, Offset, Push/Pull, Door, Window,
   Eraser, Paint, Tape) option is ticked. Esc, right-click → *Cancel*, the
   Options Bar's *Cancel* or *Modify* end any command; a second Esc clears
   the selection.
   (c) **Options Bar** (glossary). A row of fixed height (30 pt) directly
   under the Ribbon, always reserved so the viewport never moves. While a
   command runs it shows *Modify | <command>*, the options the tool
   declares (`ToolKind::options`: Wall type / height / location line /
   offset / chain; Floor type / offset from level; Move copy / constrain /
   multiple; Rotate angle / centre at selection; Offset distance), *Finish*
   for chains and *Cancel*; when idle it says how selection works. Option
   values are app state, kept between commands, never saved.
   (d) **Prompt.** A pill at the top of the viewport says what to do next
   and which keys apply ("Click the start of the wall… · Esc: cancel"),
   updated per step.
   (e) **Dimming.** While a command runs every other Ribbon panel button,
   the Quick Access buttons except Undo, every Tool Strip button but the
   running one and the Properties, Type, Project Browser and Materials
   panels are drawn disabled. The viewport, navigation, View tabs, the View
   Cube, Undo, the Options Bar, the AI Console, Messages and Esc stay live.
   (f) **Type-to-search** (AutoCAD dynamic input). With no text field
   focused, a typed letter opens a list next to the cursor and a command
   line in the status bar. It searches one catalogue, shared with the
   command palette (Ctrl+K): tools, Ribbon commands, plugin commands,
   views, levels, elements (by name or `#id`) and settings, matched by
   name (prefix, word, substring, fuzzy subsequence), by keymap key and by
   AutoCAD alias (L, PL, POL, C, A, REC, M, CO, RO, MI, MM, AL, SC, O, E, DI,
   EXT, SU, UNI, IN, Z, U, LA; TR, EX and F have no Ferro tool). ↑ / ↓
   pick, Enter or Space runs, Esc closes, Backspace edits. Single letters
   no longer start a tool at once: the letter's binding is listed first
   and Enter / Space runs it. A Revit two-letter code typed within 0.8 s
   still runs at once when no other command's name starts with those
   letters (`WA` runs Wall, `RE` waits because of Rectangle). While a
   command runs, digits, and letters typed after a digit (`4m`), go to the
   value box; Space, Delete and Shift+letter bindings act at once.
   (g) **Edit mode on double-click** (Revit Edit Group). A double-click on
   any element while no command runs enters editing: a Form → Form
   editing (drawing tools on it); a typed wall / floor → Type editing with
   the element selected (grips, Type panel); anything else → *element
   editing* (selected, grips, Properties). The edited element (or the
   type's instances) is drawn normally, everything else ghosted. A banner
   names it with *Finish* (check mark, FE, Enter) and *Cancel* (Esc; also undoes every
   step made while editing). Only the edited element can be picked. The
   double-click is read from the raw pointer before edit handles and
   section grips, so they cannot swallow it, and it never starts a
   selection window.
   *Wave 3 addition (owner feedback):* the edited element (the Form, the
   element, or in Type editing the instance double-clicked) is drawn with
   a stronger accent tint and a thick accent outline, so it stands out
   from the type's other instances (lighter tint). Faces and edges of
   elements outside the edit are not picked (their points still snap), so
   tools act on the edited element only. Push/Pull works in every editing
   state (semantic push / pull resizes a wall, floor or opening). For a
   parametric wall or floor the banner offers *Edit freely*
   (`set_geometry_source` direct, D-76), which switches to Form editing of
   the same element, where every drawing tool works; *Cancel* undoes the
   freeze with the rest of the edit.
   (h) **Section display.** The section plane is drawn as SketchUp's
   section plane object: a translucent accent rectangle and border in the
   scene (depth-tested), a faint border on top, four corner arrows
   pointing to the kept side; hover highlights it, a click selects it and
   the Properties panel shows it with Flip / Clear / Hide. A 3D view's
   `SectionBox` is drawn as Revit's: its 12 edges in the scene, faint
   faces, and a triangle grip on each face; dragging a grip moves that face
   live and writes one `set_view` on release (Esc cancels). Elements are
   cut by the box in the shader and show cut edges like the plane. View →
   *Section Box* adds a box around the selection (or the model) with a
   5 % margin; pressed again it turns the box off and keeps it, and on
   again restores it (`View.section_box_active`, ADR 0021 §3); *Clear
   section* removes plane and box. No new command: only `set_view`.
7. **View Control Bar** (owner direction 2026-11-24). Revit's View Control
   Bar sits at the bottom of the *Viewport* dock tab, under the viewport: scale, detail level, display
   style, crop, temporary hide / isolate, reveal hidden elements, section
   box, worksharing display, and the phase, design option and active
   workset pickers. It adds view concepts (new `View` fields), so it is
   specified in [ADR 0021](0021-view-control-bar.md).

## AI panel (2026-11-24, second amendment)

Owner's request (M7-10). It replaces §9: the AI Console stays the same dock
panel (`DockPanel::AiConsole`, so saved layouts keep working) but becomes a
chat instead of a terminal.

1. **Chat.** The user's messages are bubbles on the right; Ferro AI's are
   on the left with the small logo, drawn from a Markdown subset (bold,
   italic, inline code, code blocks, lists, tables) and streamed as they
   arrive. Tool calls are a collapsible list of steps (status, name,
   argument summary, the JSON on demand, and links that select and zoom to
   the elements a step names). The open proposal is a card with *Accept* /
   *Reject* (the existing `accept_proposal` / `reject_proposal`). Answers
   have Copy and, on the last turn, Retry; times show on hover. An empty
   conversation shows suggested prompts. Colours come from the Theme
   (ADR 0011): user bubbles in a primary tint, answers on `surface`, the
   proposal and the send button in the accent.
2. **Composer.** A multiline input: Enter sends, Shift+Enter is a new line,
   Up / Down recall history. `/` opens a popup of console commands
   (`/help`, `/clear`, `/model`, `/connect`, `/capture`, `/agents`,
   `/settings`); `@` opens a popup of levels, views and elements, and the
   model receives the ids of what was mentioned.
3. **Attachments.** PNG and JPEG images (picked, pasted, dropped on the
   panel, or *Capture view*: a screenshot of the window cropped to the
   viewport) and small text files. Images are scaled to at most 1568 px and
   5 MB and sent as image content blocks to providers that take them; other
   files are refused with a message. Work happens off the UI thread.
4. **Connect your AI.** A card with three choices. *Use my Claude
   subscription* registers Ferro's MCP server in Claude Code (`claude mcp
   add --scope user ferro -- <ferro-mcp>`) or Claude Desktop (its config is
   shown before it is written, and the old file is kept as `.bak`); *Use my
   ChatGPT subscription* does the same with the Codex CLI (`codex mcp add`);
   *API key* opens Chat settings (Anthropic, OpenAI-compatible, local
   Ollama). (Replaced by the guided setup of the third amendment.) The user then chats in Claude or Codex, which drives the open
   Ferro through Ferro Link; the panel lists them under *Connected agents*
   with their latest tool calls.
5. **Not done, by rule.** Ferro does not sign in to claude.ai or ChatGPT,
   does not capture or reuse their consumer OAuth tokens, and does not run
   `claude -p` / `codex exec` as its own chat backend: Anthropic's and
   OpenAI's terms do not let third-party apps offer consumer-subscription
   login. Subscriptions are used only by the vendors' own apps through MCP.

Consequences: `ferro-app` gains the `image` (PNG, JPEG) and `base64`
crates (both already in the build through `eframe` and `ureq`) and the
`eframe` features `clipboard` (system copy / paste, image paste) and
`system_fonts` (fallback for glyphs the built-in fonts lack, such as
Vietnamese). The chat backend streams (server-sent events) and cuts tool
results at 12 000 characters.

## AI panel (2026-11-24, third amendment): one AI button, guided setup, Local AI

Owner's request (M7 wave 3, item 5): "no visible Connect button; setup is
cluttered with unnecessary info; no AI settings on the Ribbon, one AI button
that opens the dock; setup lives in the chat and guides the user until it
works; research a local AI light and smart enough, weights downloaded after
install". It replaces §4 of the second amendment and the *AI* Ribbon tab.

1. **One AI button.** The *AI* Ribbon tab (Console, Chat settings, Connect
   agent, Propose / Apply directly, Accept / Reject) is removed. The tab row
   ends with one *AI* button on the right, on every tab; it opens or focuses
   the AI Console and puts the cursor in its input. The Start screen's
   *Connect an AI…* and the command search's *AI: connect and chat* do the
   same. Accept / Reject stay on the proposal card in the chat and on the
   proposal bar; how agent changes apply (*Wait for my review* / *Apply
   directly*) moves into the status pill's menu.
2. **Status pill.** The chat header shows the connection as a pill
   ("Qwen3.5 9B · local", "Claude · connected", "Set up AI"). A click opens
   *Change AI…*, the agent-change mode, *Advanced settings…* (the former
   Chat settings window) and *Manual MCP setup…*. The composer no longer
   shows the model name.
3. **Guided setup.** While nothing is connected (or after *Change AI*), the
   chat shows Ferro's messages with four big choices: *Use Claude*, *Use
   ChatGPT*, *Local AI (free, offline)*, *API key*. The user's pick shows as
   their own bubble, and each route goes step by step:
   - *Claude / ChatGPT*: detect the CLI (and Claude Desktop's config), then
     one click runs `claude mcp add` / `codex mcp add` (Claude Desktop: the
     config is written in one click and checked, fourth amendment), then "ask Claude
     something" and wait; done when the agent's first call reaches Ferro
     Link. The subscription rule of the second amendment §5 is unchanged.
   - *Local AI*: probe memory, GPU and disk; recommend a model with its
     download size; one click downloads; verify; start the server; test
     call; done. A running Ollama with a usable model is offered as *Use my
     Ollama*.
   - *API key*: Anthropic / OpenAI and a key field; *Connect* sends a
     one-line test call; done, or the provider's error and the form again.
   Every failure stays on its step with *Try again*; *← Other ways to
   connect* goes back. Model names, commands, endpoints and file paths are
   behind *Advanced* folds. The state machine is a pure function
   (`ui::ai::setup::next`), tested without a window.
4. **Local AI.** A small open model runs on the user's computer through
   llama.cpp's `llama-server` (MIT), started by Ferro as a child process on
   127.0.0.1 with a free port, `--jinja` (the model's own tool-call template)
   and a 16k context; the chat talks to its OpenAI-compatible endpoint. A
   crash there cannot take Ferro down; the process ends with the app.
   - Models (all Apache-2.0, GGUF Q4_K_M): **Qwen3.5 9B** (5.7 GB) with at
     least 7 GB of GPU or unified memory (Apple Silicon: 70 % of RAM), or
     16 GB of RAM (fourth amendment §6);
     **Qwen3.5 4B** (2.7 GB) with 4 GB of GPU memory or 8 GB of RAM (with a
     "slow on the processor" note when there is no GPU); **Qwen3.5 2B**
     (1.3 GB) with 6 GB of RAM, with a warning; below that the setup says
     the computer is too weak and points to the cloud routes or Ollama. The
     user can pick another model under *Advanced*.
   - Nothing ships with the app (+0 MB). Weights and the runtime are
     downloaded after install, from the setup, into `~/.ferro/models`
     (`$FERRO_HOME/models`). Every file is pinned in a manifest compiled into
     the app (`local_ai::manifest`): an immutable URL (Hugging Face
     `resolve/<commit>`, GitHub release `b12676`), its exact size and
     sha256. Downloads resume with HTTP `Range` from `<file>.part`, retry a
     dropped connection three times, check free space first (size + 1 GB),
     can be paused, and are verified before use; a mismatch deletes the part
     and is never loaded. A verified file gets a `<file>.sha256` marker so
     later starts do not hash it again. The runtime archive is unpacked with
     the system `tar` after its checksum passes.
   - Runtimes: macOS arm64 / x64 (Metal), Linux x64 / arm64 (Vulkan),
     Windows x64 (Vulkan), Windows arm64 (CPU).
   - Small models get at most 16 tools per message, chosen from the user's
     words (English and a Vietnamese word list) plus a core set (look,
     select, delete, undo); tools the model already called stay. Thinking
     is off for the local server (`chat_template_kwargs.enable_thinking`).
     Tool calls a model writes as text (Hermes JSON `<tool_call>` or
     Qwen3-Coder XML) are recovered, and `<think>` blocks are removed.
     Their tool schemas leave out optional id arguments (the tools'
     defaults apply; they guessed them), temperature is 0.3, and the
     system prompt asks them to act with defaults (origin, +X) instead of
     asking. For every model, the same failing call (name and arguments)
     is flagged the second time and ends the turn the third time.
   - Ollama is detected (`/api/tags`), never installed or required; a Qwen
     3.x model is preferred, embedding models are skipped.
5. **Settings.** `settings.json` key `ai` gains `route` (`claude`, `codex`,
   `local`, `ollama`, `api_key`: stable strings) and `local_model` (a
   manifest id, stable). Files without them load as before; an API key set
   earlier counts as the `api_key` route. The local server's URL is never
   saved (the port changes).

Alternatives considered: embedding llama.cpp with the `llama-cpp-2` crate
(cmake and per-GPU builds, a bigger binary, a crash takes the app down);
Ollama as the default (intrusive to install, open tool-call bugs with
Qwen3.5); MLX (no Rust path); sending all ~140 tool schemas to a small model
(15–30k tokens a turn and worse tool choice).

Consequences: `ferro-app` gains `ring` (sha256; already in the build
through rustls) and, on Unix, `libc` (memory and disk probes; already in
the build). The manifest is updated by hand when the model or llama.cpp
build changes; each update needs the golden-prompt check below. Open: a
smoke test of about 20 English and Vietnamese tool-call prompts against the
pinned build and models, and an in-house Vietnamese evaluation of 4B vs 9B,
before the default is locked (M7-10.10).

## Undo and redo (2026-11-25 amendment)

Owner feedback (wave 4, item c): "Ctrl+Z undo / Ctrl+Shift+Z redo like
Revit, per transaction; currently wrong, maybe wrong on Mac." An audit
found: Ctrl+Z in a text box undid the model as well as the text; Ctrl+Z
on macOS did nothing (egui's command key is Cmd there); switching View tabs
wrote the camera as a `set_view` step, so Ctrl+Z after looking around
undid the camera instead of the last edit; Cancel of an edit mode counted
a several-command commit (`run_all`) as several steps and undid steps from
before the edit; "5x" after a Move-copy undid whatever step was last, even
after the copy was undone; a new project could undo its template; status
and tooltips showed command names (`move_elements`). This amendment
replaces the matching parts of §6 (g) and the views rules of chapter 3.11.

1. **Keys.** Undo: Ctrl+Z. Redo: Ctrl+Shift+Z or Ctrl+Y. On macOS Cmd
   takes the place of Ctrl, and Ctrl works too (people coming from Revit).
   The keys are read from the key event's own modifiers. While a text box
   has the keyboard they belong to the text box and never undo the model.
   Plain Z stays Zoom extents / type-to-search. Menus and tooltips write
   "Cmd+Z" on macOS.
2. **One action, one step, named for people.** Status ("Undo Move"),
   Undo / Redo tooltips and the lists below use the label of the Ribbon
   function that runs the command when exactly one does (when several do,
   the one named for the command's verb: Copy, not Paste, for
   `copy_elements`), else the command in words ("Set view"); names already
   in words ("AI proposal (Wall)") are kept. "Done: Move" messages too.
  A drawing tool names its step when the command alone cannot: Door and
  Window both run `create_opening`, and a sketch tool drawing on a face runs
  `imprint_face` ("Rectangle"). Widgets (Wall joins) never name a step.
3. **Unfinished input first.** Undo first cancels a handle or section
   grip drag, then takes the last point of a drawing tool (chain or
   drawing method) or drops other unfinished tool input; only then does it
   undo a committed step. The command keeps running.
4. **Edit modes.** While editing (Form, Type or element editing) undo
   stops at the edit's start and redo does not bring back steps from
   before it. *Finish* merges the edit's steps into one step named for it
   ("Edit Form Box", "Edit type Generic 200", "Edit Door 1") with
   `Session::assimilate` (chapter 4.7); *Cancel* undoes exactly the edit's
   steps, counted on the undo stack, not per command.
5. **Not undo steps.** Camera moves, including switching View tabs (the
   view left keeps its camera in app state for the session; *Save camera*
   is the one explicit, undoable camera write); a new project's template
   (`Session::clear_history` after it is applied).
6. **Move-copy amendment** (ADR 0012): "5x" or "/5" amends the copy only
   while `copy_elements` is the last step; undo and redo forget it; if the
   array fails the copy comes back.
7. **Undo list / redo list** (glossary). Registry entries `undo_list` and
   `redo_list` (`Run::Widget`, Quick Access after Undo and Redo): an arrow
   opens the steps by name, most recent first (at most 30); pointing at a
   row marks it and every newer one, a click undoes (or redoes) them in one
   go, redrawn and autosaved once. The undo list stays live while a command
   runs, like Undo.
8. **Selection follows the step** (QA, M7): undo selects what was selected
   before the step, redo what was selected after it (undoing a Delete
   selects the elements again), minus elements that no longer exist. The
   app keeps these selections beside the undo stack (`SelectionSteps`);
   a step it did not see keeps the current selection.

Alternatives considered: a document change outside the undo stack for the
camera (undo snapshots would revert it, and chapter 4.8 keeps the camera
out of the document); a `TransactionGroup` open for the whole edit mode
(undo inside the edit would be impossible and autosave would stop);
rewriting journal entries when assimilating (the journal is already
autosaved and replayed).

Consequences: `Session` gains `undo_names`, `redo_names`, `undo_depth`,
`redo_depth`, `assimilate` and `clear_history`; the app gains
`app/history.rs` and `ui/undo_list.rs`; headless tests
`cargo test -p ferro-app undo_ux -- --ignored --test-threads=1`.
## AI panel (2026-11-25, fourth amendment): one-click connections that work

Owner's request (M7 wave 4, item d): "Connecting Claude Code needs a
terminal? It doesn't work. Claude Desktop needs copying something? We need
one click and it just works!" and "local AI default model 9B". It amends §3
(*Claude / ChatGPT*) and §4 (model choice) of the third amendment.

Root causes found on a real Mac (Claude Code 2.1): a second click failed or
kept a stale path (`claude mcp add` refuses an existing `ferro` entry, and
Ferro treated "already exists" as success, so an entry pointing at a moved
or deleted Ferro stayed); nothing checked that the registered `ferro-mcp`
exists or starts; a Ferro running with `FERRO_HOME` registered a server
that looked for `link.json` in `~/.ferro`; detection read only the app's own
`PATH`, which apps started from the Finder do not share with the shell; and
the setup said "added" without any check.

1. **One click, checked.** *Add Ferro to Claude Code* / *Codex* runs, off
   the UI thread: `mcp remove ferro` (a missing entry is fine), `mcp add`
   with the absolute `ferro-mcp` path next to the app (refused with a clear
   message when the file is missing) and `--env FERRO_HOME=…` when Ferro
   runs with one, then `mcp get ferro`; Claude Code starts the server there
   and must report it connected. Last, Ferro starts the same `ferro-mcp`
   with the same environment, as MCP client `ferro-setup-check`, and calls
   `link_status`; it must answer `linked: true` (the server reaches this
   window through Ferro Link). Only then does the step say "Ferro is in
   Claude Code. Open Claude Code and say: "list Ferro levels"", with the
   checks listed under it. Any failure stays on the step with the agent
   app's own reason.
2. **Claude Desktop without copy-paste.** *Add Ferro to Claude Desktop* is
   one click: the config is merged (other servers and keys kept, `ferro`
   replaced, `env.FERRO_HOME` when set), the old file kept as `.bak`, read
   back and checked, then the same link check. The step then offers
   *Restart Claude Desktop* (macOS: quit through AppleScript, wait, `open
   -a`; Windows: `taskkill`, then `%LOCALAPPDATA%\AnthropicClaude\claude.exe`).
   This replaces "the config is still shown before it is written" of §3;
   the commands and paths stay behind *Advanced*. Claude Desktop is offered
   even when the `claude` CLI is missing, and is detected by its app
   (`/Applications/Claude.app`, `~/Applications`, the Windows install
   folder) as well as its config folder.
3. **Finding the CLI.** The search path is the app's `PATH`, then the login
   shell's `PATH` (`$SHELL -l -i -c 'echo __FERRO_PATH__=$PATH'`, read once
   per run, killed after 4 s, greetings skipped by the marker), then
   `~/.claude/local`, `~/.local/bin`, `~/.npm-global/bin`, `~/.bun/bin`,
   `~/.volta/bin`, `~/.cargo/bin`, pnpm folders, `~/.nvm/versions/node/*/bin`
   (newest first), `%APPDATA%\npm`, `/opt/homebrew/bin`, `/usr/local/bin`.
   The CLI runs with that `PATH` so npm CLIs find `node`.
4. **Not installed.** The step shows *Install Claude Code* (or Codex),
   which opens the vendor's official install page, and the official one-line
   command with *Copy*; Claude adds *Get Claude Desktop instead (no
   Terminal)*. While the app is missing the panel looks again every 3 s, so
   the step moves on by itself once it is installed. Ferro does not run the
   vendors' install scripts itself.
5. **Connected.** The chat header pill says "Claude · connected" (or
   "ChatGPT · connected") once an external agent calls Ferro Link; an agent
   that calls in before the setup finishes completes it. Ferro's own link
   check (`ferro-setup-check`) is never listed as an agent.
6. **9B by default.** Qwen3.5 9B is recommended with at least 7 GB of GPU or
   unified memory, or at least 16 GB of RAM without a GPU (then with the
   "slow on the processor" note); under that the 4B, then the 2B as before.
   Unknown memory still picks the 4B; Windows now reads its RAM
   (`Win32_ComputerSystem.TotalPhysicalMemory` through PowerShell).

Unchanged: §5 of the second amendment (no consumer-subscription login, no
`claude -p` / `codex exec` backend) and the stable server name `ferro`.

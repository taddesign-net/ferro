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
   *AI* (console, connect an agent, proposals), *Plugins*. When the selection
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
8. **Type editing** (Revit Edit Type, made visual). Double-clicking an
   element edits it: a `Form` enters Form editing (drawing tools enabled);
   a typed element (walls, floors, openings) enters *type editing*: the
   *Type* panel lists every `FamilyType` of that category in the project
   with instance counts, the elements of the edited type are highlighted,
   every other element is drawn ghosted (translucent, desaturated), and a
   banner reads "Editing type <name> — changes apply to N elements".
   Esc or *Finish* leaves. Changes are `set_*_type` / `set_element_type`
   commands.
9. **AI Console** (replaced by the second amendment below). The floating chat window becomes a dock panel styled
   like a terminal (monospace, prompt line, history with ↑ / ↓, tool calls
   and proposals inline). It uses the existing chat backend and Ferro Link.
10. **Not in this ADR** (need core work and their own ADR): loadable
    families and a family editor, the `mirror_elements` and `align_elements`
    commands. Until they exist the Mirror / Align buttons are shown disabled
    with "Needs mirror_elements (ADR pending)".

## Alternatives considered

- *Keep the menu + left column and only add a ribbon.* Rejected: the owner
  asked for dockable, rearrangeable panels.
- *`egui_tiles`* instead of `egui_dock`: comparable; `egui_dock` has the
  Visual Studio-style drop targets and floating windows the owner asked for.

## Consequences

- New dependency `egui_dock` (MIT, egui 0.37) in `ferro-app` only.
- `app.rs` is split: `ui/ribbon.rs`, `ui/tool_strip.rs`, `ui/dock.rs`,
  `ui/start.rs`, `ui/view_cube.rs`, `ui/handles.rs`, `ui/type_edit.rs`,
  `ui/ai_console.rs`, `logo.rs`.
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
   Access Toolbar (Open, Save, Undo, Redo, Measure, Section), the project /
   file name and the active view centred, the workspace picker at the
   right; (b) the ribbon tab row; (c) the ribbon panel of groups.
3. **Fixed ribbon height.** The ribbon panel has a fixed height (72 pt of
   buttons, 16 pt of captions, 92 pt with padding; the whole Ribbon is
   145 pt). The contextual *Modify | <Category>* tab never makes it taller,
   so the viewport does not move when the selection changes. Groups that do
   not fit the window width scroll horizontally (mouse wheel or the scroll
   bar); they never wrap or grow vertically. Collapsing groups into
   dropdown buttons, as Revit does, may come later.
4. **View tabs** (glossary). Above the viewport, inside the *Viewport* dock
   tab, a tab bar shows one View tab per open View (3D, plan, section), as
   Revit's document tabs. A click activates the view (camera, cut, display
   style, phase, hidden elements); × closes the tab (the last one stays);
   opening a view from the Project Browser adds or focuses its tab; + creates
   a 3D view through the `create_view` command. The list of open tabs is
   app state only, never part of the document. All View tabs share the one
   viewport camera and renderer: leaving a view stores its camera in it as
   before (one `set_view` step, only if the camera moved).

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
   Ollama). The user then chats in Claude or Codex, which drives the open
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

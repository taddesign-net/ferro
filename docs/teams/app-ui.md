# app-ui

Shell, dock, ribbon, panels, theme, brand, settings. Integrator of `app.rs`.

## Owns
- `crates/ferro-app/src/{app.rs,app/{design_options,joins,phases,pins,views}.rs,ui/**}`, except the files owned by [drawing-tools](drawing-tools.md), [viewport-render](viewport-render.md) and [ai-agents](ai-agents.md)
- `crates/ferro-app/src/{theme/**,logo.rs,material_editor.rs,settings_window.rs,app_settings.rs,units.rs,keymap.rs,report.rs,main.rs}`
- `brand/**`, `packaging/Ferro.icns`

## Read first
- D-26, D-27, D-68, D-74.
- ADR 0003 §3 and §4 (`tr!`, problem reports).
- [ADR 0020](../decisions/0020-worksharing.md) §2.5–§2.8, §4, §7 (Worksets dialog, active workset, Synchronize with Central, editing requests).
- [ADR 0010](../decisions/0010-workspace-ui.md), [ADR 0011](../decisions/0011-brand-and-theme.md), [`brand/README.md`](../../brand/README.md).
- [ADR 0022](../decisions/0022-command-registry.md) (command registry: one entry per user function, generated Ribbon, enforcement tests).
- [ADR 0021](../decisions/0021-view-control-bar.md) (View Control Bar: `ui/view_control_bar.rs`, temporary hide / isolate and reveal hidden state, keymap defaults).

## Rules
- Function and UI never separate (ADR 0022). Every user-facing function is one entry in `ui/registry.rs` with an icon and a Ribbon placement; the Ribbon, Tool Strip, Quick Access, File menu, palette and type-to-search are drawn from it. To add a function:
  1. add the `RegistryEntry` (id, label, icon, tip, run, aliases, MCP tools);
  2. add its id to a group of `RIBBON` (and `TOOL_STRIP` / `QUICK_ACCESS` if it belongs there);
  3. draw a new icon in `ui/icons.rs` when no existing one fits, and add it to `icons::ALL`;
  4. run `cargo test -p ferro-app registry`.
  A new MCP tool that is not a button (a query, agent plumbing, a panel edit) goes in `registry::ELSEWHERE` with where it lives. A `Gap` row is debt: the count may only go down.
- Dock panel bodies are built from the panel template `ui/panel.rs` (Revit's palettes): `header`, `section` (collapsible group bar with an optional detail), `table` (two columns, fixed label column, divider, outline, rows 22 pt, cells truncate instead of wrapping), `list_row` (full-width tree / list row with swatch or badge, detail and trailing actions; the current row is a primary tint with a primary bar), `icon_button`, `toolbar` and `empty`. A panel never draws its own section header, grid or list row, and never uses `CollapsingHeader`, `selectable_label` lists or a bare `egui::Grid` for properties.
- Properties rows of an element body are a schema in `ui/property_grid.rs` (value pointer, kind, `set_<noun>` argument), never hand-written widgets; its type gets *Type properties* and *Duplicate* there too (ADR 0022 amendment 3). A new body or `set_<noun>` argument adds its schema row, and `every_row_round_trips_through_its_command_as_one_undo_step` must cover it.
- Registry renderers record each drawn control's rect with `ui::drawn::note` (ADR 0023), so UI scripts can click it by id: every Ribbon control kind (large, small, icon, menu head, split main and `<head>:arrow`, combo, check box, collapsed group `group:<caption>`), the Mode group, Tool Strip, Quick Access, tab row and the Options Bar toggles and Angle field (`opt:<label>`).
- Never draw a Ribbon or Tool Strip button by hand; a widget that needs its own control (a dropdown, a live list) is a `Run::Widget` entry.
- Ribbon controls are Revit's kinds (ADR 0022 amendment 2): `Large`, `Stack` (1–3 small), `Split` (head + variants, top runs the first), `Menu`, `Rows` (small button, small split, small menu, combo box, check box), `Icons` (rows of icon-only buttons) and `Separator`; a group may name a dialog launcher. Place a new function where Revit has it; a Revit function Ferro lacks is a `pending` entry with its reason, on its tab.
- The UI talks to the core only through commands, queries and events. Each edit is one undo step.
- Colour changes go in this order:
  1. `brand/tokens.json`;
  2. `theme/mod.rs`, where a test checks they match and that contrast is at least 4.5;
  3. run `brand/make_icons.sh`.
- Light mode is the default. The primary and accent roles are set in ADR 0011 §4.
- Type and spacing come from `theme::typography` and `theme::spacing` (mirrored in `brand/tokens.json` → `type`, `space`; see `brand/README.md` *Type and grid*). A label picks a role (`caption`, `body`, `strong`, `heading`, `title`, `display`, `mono`); a gap or height uses a grid constant. Headings are semibold, not `.strong()` (which only darkens the colour).
- `egui_dock` is a dependency of the app only.
- An unavailable feature is shown disabled with its reason, e.g. "Needs a model-text ADR".
- Stable strings (command names, codes, keys) are never translated.
- Displayed values use project units (M5-24.2).
- Settings live in `~/.ferro/settings.json` and honour `FERRO_HOME`.
- Labels use glossary wording.
- View state goes through `set_view`; app state of a View tab (temporary hide / isolate, reveal hidden elements, temporary view properties, active workset) never writes the document (ADR 0021 §2); the worksharing display is view state (ADR 0020 §2.8).

## Never
- Write a colour inline.
- Write a font size (`FontId::proportional(13.0)`, `.size(11.5)`) or a one-off gap in a panel.
- Use `expect` or `unwrap` in a panel; use let-else.
- Use a glyph that the UI font may lack.
- Grow `app.rs` back into a monolith. The `ui/` split exists since M7-1.
- Put model logic in a panel.

## Lessons
- M7-15.1.8: the first Worksets swatches were lighter than the boxes they stand for: they converted the scene's palette as linear colour, but the viewport writes scene colour channels to the screen as they are. A UI swatch of a scene colour goes through `worksets_window::display_color`; check one pixel of the shaded face against the swatch in the screenshot.
- M7-7.13.9.2: an editor drawn over the viewport must not need a hook in `ui/viewport.rs` (viewport-render) or `tools.rs` (drawing-tools). The double-click already reaches `type_edit::on_double_click`; the overlay that lays the note out (`annotation_overlay.rs`) writes its screen box into egui memory, and `windows()` draws the editor as a foreground `Area`. Esc goes first through `escape_closes_dialog`, so it cancels the editor and nothing else. Check a commit with `preview_here` before running it, so a refusal shows its code in the editor and adds no undo step.
- M7-14.16 review: `assert_eq!` on a struct or `Option` that holds an `f64` (a `RoutingRule`, `Some(15.0)`) is an `==` on floats and breaks the hard rule. Unwrap and use `math::tol` (`is_some_and(|v| tol::eq_len(v, 15.0))`), and compare ids, not whole rules.
- M7-14.16: a new dock panel goes into `default_layout` without bumping `LAYOUT_VERSION`. A bump replaces every saved layout once, which wipes users' arrangements for one tab; existing layouts open the panel from its Ribbon entry or *View → Panels* instead. Labels for unnamed elements in a panel come from `category_label` / the family name ("Pipes #7", "Basin #4"), never `Element::label`, which prints the stable key (`pipe_curves #7`).
- M7-16.18: every new view's undo / status label read "New 3D view": `step_label` names a step from the one registry entry carrying the command (`create_view` → the 3D View entry), whatever its arguments. When a command's arguments change what was done, name the step from them where the app runs it (`history::command_step_label`, the `create_view_from_screen` group). Before reporting a reproduction, check the fixture: `qa/ui/fixtures/house.fro` holds a view and 17 elements now (`ferro-cli info`).
- M7-16.16 (found by viewport-render): the first crop region padded the model's x / y bounds for every view, so a section view got a plan-shaped region. A region lives in its view's frame: build it with `ferro_scene::crop::CropFrame::of(view, level_elevation)?.region_round(..)`, and test one view of each type.
- M7-21: "Flip hand has no checkbox" did not reproduce on integrate-1203 (both flips draw checkboxes since 7b11180 / 33e2a71), but Bool cells were the only property-grid values without a `prop:<label>` drawn id, so a ui-run script could not find or tick them. Every value cell notes its drawn id; `property_grid_door_and_window_flip_rows_are_checkboxes` pins both flips for a door and a window. The built-in Basic Door is a centred slab, so a hand flip shows nothing on screen until the family draws a hinge side.
- Wave 4 (owner): "tool layout exactly like Revit, from big icons to stacked icons". The Ribbon is laid out panel by panel in Revit's order with Ferro's own names and icons (no Autodesk assets); narrow windows collapse groups instead of scrolling.
- M7-17: roof, column, stair, grid, text, dimension, tag and more were built but had no Ribbon button (only the palette), and the Ribbon still said "arrives in milestone 3". Six hand-written lists drifted apart; the command registry (ADR 0022) replaced them and its test fails the build on a function without UI.
- 4643a7a, af2249d: the UI font lacks some glyphs, which render as boxes. Use a word such as "Edit".
- a63024a: three `expect()` calls in Properties were found in review and replaced with let-else.
- a63024a: labels use glossary terms ("AI Console", not "in-app AI chat").
- a63024a: dead scripts go with their feature. `packaging/make-icns.sh` was left calling a test of the old logo.
- M5-27.5, M5-24.2: overlapping pin labels and mm shown instead of project units were caught only on screen. Every UI task needs an on-screen check by a non-author.
- M5-12.4 (open): `tr!` and the `.ftl` files are not built, so UI strings are still literals.
- M7 wave 4 (undo audit): shortcuts that run before the UI must read the key event's own modifiers and skip a focused text box (`ctx.text_edit_focused()`), and must accept Ctrl on macOS too; a view switch must never write the document (it made camera undo steps). Count edit-mode steps on the undo stack, never per `run` (a `run_all` group is one step).
- M7 QA (modify): the command prompt at the top of the viewport was laid out on the viewport width and ran under the View Cube and its Home button with long hints (Align's). It now wraps to stay clear of `view_cube::cube_box` while it is beside the cube. The "Pinned (locked): …" note sat at the top right under the cube too; it is now above the bottom-right view label. Scripts: `qa/ui/modify_align.json`, `modify_delete_pin.json`.
- M7 QA (integration): Door and Window both run `create_opening`, and a sketch tool drawing on a face runs `imprint_face`, so their undo steps and "Done:" messages read the running tool ("Door", "Window", "Rectangle"; `history::tool_step_label`). A widget entry (Wall joins) no longer names `set_wall` steps. The Project Browser's no-level radio reads "No level (0 mm)" once the model has levels; "Ground (0 mm)" beside a level called Ground read as a second level.
- m7/wave5 (HQ report, property grid tests): b688227 made `create_opening` place a Basic Door / Basic Window family instance (it loads the built-in family itself), so a later `load_family` of the same family returned `"types": []` and a new door's Properties lost Position / Width / Height / Sill (only Flip rows were left). The grid now adds those rows for any family instance that `model::opening::opening_size` reads, edited through `set_opening`. When a core command changes which body it creates, check the grid schema (`property_grid::schema`) and the test project in `property_grid/tests.rs` in the same wave; read ids from the creating command's own output, not from a second load.
- M7-20.1 (open item, undo name): Structural Column starts the Column tool on `column.structural` (`tools::entry_method`), so its undo step and "Done:" message read the tool's label "Column". A step name that comes from the running tool must also read its drawing method: `history::tool_step_label` now takes the method key, and the function that starts the tool on that method (or on a key that extends it, `column.structural_at_grids`) names the step ("Structural Column", "Roof by Extrusion"). When a Ribbon entry starts an existing tool on a method instead of its own tool, check its undo name. Tests: `a_tool_started_by_a_function_on_its_method_names_the_step_for_it`, `undo_ux_structural_column_step_is_named_for_its_function -- --ignored`.
- PR #13 (CI flake, found by qa-release): `report::log()` was one process-global 200-line buffer, so `log_keeps_the_last_lines_only` (205 lines) evicted another test's line when they ran in parallel and `app::account::tests::tokens_never_reach_the_session_log_or_the_status_line` failed about 1 in 75 runs. Under `cfg(test)` the session log is now per test thread (9ceb763 on `m7/qa-student-onboarding`). Process-global state that tests read back must be per test thread, or the test must not depend on what other tests write.
- m7/integrate-1201 (merge of `origin/main` M6-20): the merge kept wave 5's registry-drawn shell, and the hand-written File-menu call `account_menu` and the `account_window` / `marketplace_window` calls of main's `app.rs` were lost with no conflict; only clippy's dead-code errors showed it. Account is now the `account` File-menu widget entry, Marketplace an `AppCommand::Marketplace` entry on Add-ins, both windows are drawn in `ui/windows.rs` and close with Esc. When merging a branch that adds UI outside the registry, grep its `app.rs` calls and give each one a registry entry. Script: `qa/ui/account_marketplace.json` (File menu entries now record their drawn rects; the File button is `file`).
- PR #38 (Windows CI only): `logo::tests::brand_files_are_current` failed with "ferro-light.svg is stale" because git's `core.autocrlf` on the Windows runner checked `brand/logo/*.svg` out with CRLF while `logo::svg` writes LF. `brand/.gitattributes` now pins `*.svg`, `*.json` and `*.sh` to `eol=lf`. Any file a test compares byte for byte with generated text needs `text eol=lf` in a `.gitattributes`; if a test passes on macOS/Linux and fails only on Windows, check line endings first.
- m7/integrate-1202 (669a526): M7-24.5 added a `ToolCtx { .. }` literal in `ui/ux_tests.rs` and M7-24.10.2 added the field `ToolCtx::frame`; each branch built, the merge had no text conflict, and the test build failed (E0063). The fix is `frame: None`. After merging two branches that both touch a struct used in test literals, build the tests (`cargo clippy --all-targets`), not only the bin.
- M7-24.19: Properties *Edit freely* and the banner's button were offered by a hand-written body list (wall, floor, roof, ceiling) that drifted from what `set_geometry_source` accepts (columns, beams, stairs convert since M7-24.3; pipes and family instances never did). Both now ask bim-model's `can_convert_to_direct` through `type_edit::edit_free_state`, disabled with the command's own refusal as the tooltip. A UI enable rule copies no model rule: ask core's query. Script: `qa/ui/edit_free_enabled.json`.
- M7-24.19 follow-up: the disabled reason showed ferro-core's message with the category key ("pipe_curves #21 cannot be edited freely"), and the Geometry row's button was cut to "Edit fre" in a fixed-width horizontal row. Reword core failures with `category_label` before showing them, and lay out a label + button in a value cell with `horizontal_wrapped`. Worktrees sharing one `CARGO_TARGET_DIR` reuse each other's `ferro-core` build when it is newer than the local sources ("cannot find function" for code that is in the tree): `touch crates/ferro-core/src/lib.rs` before trusting a build after switching worktrees.
- M7-24.21 (found by M7-24.2): type-to-search ran the top match on Space, so a two-word search ("rotated rectangle") started "rotated"'s command. egui sends a Space press as both `Key::Space` and `Text(" ")`; the key now does nothing in the open search and the text adds one space (never first, never doubled); only Enter runs. Search keys are a `SearchState::key` method so a unit test covers them without a window. Script: `qa/ui/search_two_words.json`.
- M7-20.9 (found by qa-release in M7-20.5): the Phases window's Name / Start / End boxes were cut to about 4 characters. In an `egui::Grid` a `TextEdit`'s `desired_width` is clamped to the column width of the previous frame, so fixed widths never take hold. Table columns are sized to their measured content (`phase_column_widths`: header, content and hint measured with the body font, clamped to a min / max) and drawn with `add_sized`; a cut name shows in a tooltip, and the window has no fixed default width so it fits its rows.

- M7-20.7 (owner): "layout, type and grid look amateur next to Visual Studio 2026 or Revit". The theme only set colours: egui's default Ubuntu Light face and about 70 hand-picked font sizes (8 to 30 pt) gave no hierarchy. Fixed with one bundled face in two weights, a six-step type scale and a 4-point grid in the theme, cards for dock panels, and the viewport's duplicate "Viewport" tab bar hidden behind the View tabs. Keep the viewport rect stable when changing chrome heights: many `qa/ui` scripts click the viewport by coordinates (the chrome was balanced so it stays at 314–1137 × 225–848 in a 1440 × 900 window).
- M7-20.7: a taller, readable AI setup screen exposed that leaving the choices kept the chat scrolled to the top, so the next screen's buttons were off screen (`qa/ui/ai_setup_screens.json`). The chat now scrolls to its end when the setup leaves *Choose*, and the default layout (version 3) gives the AI Console 86 % of its column. egui_dock's `separator.extra` (175 pt by default) silently clamps every split, so a default fraction beyond it is ignored; ours is 96.
- M7-20.7 (owner): "the docks are hard to read; every dock must follow one shared template, rows and columns like Revit". Each panel drew its own headers (`CollapsingHeader`), grids and `selectable_label` lists, so Project Browser, Materials, Properties and Type looked like four apps. The panel template (`ui/panel.rs`) replaced them. Properties gets 60 % of the left column (Revit's palette is the taller one) so a wall's rows still fit at 1440 × 900.
- M7-20.7: `cargo build … | grep "^error"` hid compile errors behind ANSI colour codes, and stale binaries were screenshot as if new. Pipe cargo with `--color never`.
- M7-20.7: `qa/ui/mep_options_bar.json` clicks the Options Bar by coordinates; a taller Ribbon moved it 13 pt down. A chrome height change updates such scripts in the same PR (qa-release reviews).
- M7-23.3 (ADR 0029): the Properties palette was hand-written fixed rows then a flat generated grid, so groups could not be drawn in Revit's order. Rows are now data first (`property_grid::palette::entries`: group, Revit name, read-only value / grid row / widget), then drawn group by group; a test fails on a raw key label or an out-of-order group. Script ids (`prop:<id>`) are kept apart from labels (`note`), so renaming a label to Revit's name ("Height Offset From Level") does not break qa scripts; scripts should click ids, never pixels, in panels whose layout changes. Script: `qa/ui/properties_revit_groups.json`.
- M7-23.9 / M7-23.7 verify: a `grep "^error"` over cargo output matched nothing because cargo colours its output (`\e[1m\e[91merror`), so builds and clippy runs that failed read as clean, and a bim-model commit that broke ferro-app's build (new field, struct literals in `joins.rs` / `handles.rs`) was first marked verified from its ferro-core test alone. Filter cargo output only with `CARGO_TERM_COLOR=never`, read the exit status, and build every crate that uses a changed command struct before marking a core change verified. Script: `qa/ui/properties_base_constraint.json`.
- M7-23.10 (bim-model's verify of M7-23.3): "a short Properties dock cuts off Identity Data". The dock did scroll, but the theme's floating scroll bar is invisible until hovered and our inactive widget fill is transparent, so egui's handle drew nothing and the palette looked clipped. A first repro script also "proved" it did not scroll: a ui_script `scroll` with positive `dy` is an egui wheel delta and moves the view *up*; use negative `dy` to reach the end. Properties now has its own always-visible solid scroll bar painted in the text colour (`ui/dock.rs`). Script: `qa/ui/properties_short_dock.json`.
- PR #40 (kernel's M7-23.9 verify): five app-ui `qa/ui` scripts had no `quit`, so ui-run waited until the caller's timeout and read as FAIL though every step passed. Every script ends with `{"do":"assert","no_panic":true}` and `{"do":"quit"}`. Re-running them showed `edit_free_enabled.json` broken since M7-23.3: the *Edit freely* button wrapped under "Parametric" in a narrow dock, the grid row did not grow, and the button sat on the Pinned row (a click pinned the element). A control that may not fit next to a value gets its own grid row, never `horizontal_wrapped` inside a grid cell; scripts scroll Properties before using rows in its lower groups.

## Interfaces
- All teams. This team integrates `app.rs`.
- [drawing-tools](drawing-tools.md): the tool strip.
- [viewport-render](viewport-render.md): the viewport.

## Done
- [ ] No inline colours, and the theme test passes.
- [ ] Disabled states carry a reason.
- [ ] On-screen acceptance line in TREE, checked by a non-author.

## Verify
```
cargo test -p ferro-app theme
cargo test -p ferro-app logo
cargo test -p ferro-app units
cargo test -p ferro-app settings_window
cargo test -p ferro-app registry
cargo test -p ferro-app ui_smoke -- --ignored
```

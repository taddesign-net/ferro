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
- [ADR 0021](../decisions/0021-view-control-bar.md) (View Control Bar: `ui/view_control_bar.rs`, temporary hide / isolate and reveal hidden state, keymap defaults).

## Rules
- The UI talks to the core only through commands, queries and events. Each edit is one undo step.
- Colour changes go in this order:
  1. `brand/tokens.json`;
  2. `theme/mod.rs`, where a test checks they match and that contrast is at least 4.5;
  3. run `brand/make_icons.sh`.
- Light mode is the default. The primary and accent roles are set in ADR 0011 §4.
- `egui_dock` is a dependency of the app only.
- An unavailable feature is shown disabled with its reason, e.g. "Needs a model-text ADR".
- Stable strings (command names, codes, keys) are never translated.
- Displayed values use project units (M5-24.2).
- Settings live in `~/.ferro/settings.json` and honour `FERRO_HOME`.
- Labels use glossary wording.
- View state goes through `set_view`; app state of a View tab (temporary hide / isolate, reveal hidden elements, temporary view properties, active workset) never writes the document (ADR 0021 §2); the worksharing display is view state (ADR 0020 §2.8).

## Never
- Write a colour inline.
- Use `expect` or `unwrap` in a panel; use let-else.
- Use a glyph that the UI font may lack.
- Grow `app.rs` back into a monolith. The `ui/` split exists since M7-1.
- Put model logic in a panel.

## Lessons
- 4643a7a, af2249d: the UI font lacks some glyphs, which render as boxes. Use a word such as "Edit".
- a63024a: three `expect()` calls in Properties were found in review and replaced with let-else.
- a63024a: labels use glossary terms ("AI Console", not "in-app AI chat").
- a63024a: dead scripts go with their feature. `packaging/make-icns.sh` was left calling a test of the old logo.
- M5-27.5, M5-24.2: overlapping pin labels and mm shown instead of project units were caught only on screen. Every UI task needs an on-screen check by a non-author.
- M5-12.4 (open): `tr!` and the `.ftl` files are not built, so UI strings are still literals.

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
cargo test -p ferro-app theme logo units settings_window
cargo test -p ferro-app ui_smoke -- --ignored
```

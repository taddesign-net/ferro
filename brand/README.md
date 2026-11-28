# Ferro brand

Logo and colours of Ferro (ADR 0011). Everything here comes from one drawing
and one colour file; don't edit the generated files by hand.

| File | What | Made by |
|---|---|---|
| `tokens.json` | Theme colours (light / dark), logo inks, type scale and layout grid: **the source** | edited by hand |
| `logo/ferro-light.svg`, `ferro-dark.svg` | Logo on a light / dark background (full detail) | `make_icons.sh` |
| `logo/ferro-app.svg`, `ferro-app-1024.png` | App icon: logo on the green tile | `make_icons.sh` |
| `logo/ferro-light-32.svg`, `*-16.svg` | Small marks (fewer details, not just scaled) | `make_icons.sh` |
| `../packaging/Ferro.icns` | macOS app icon | `make_icons.sh` (macOS) |

The drawing lives in `crates/ferro-app/src/logo.rs`; the app constants in
`crates/ferro-app/src/theme/mod.rs`. Tests fail when either drifts from this
folder. After a change run:

```bash
brand/make_icons.sh
```

## The logo: F-01 block with 26

The isometric block of option F-01 (30°, flat, no outlines, like the TaD
mark): an **F** cut out of the front (left) face, light top face, dark
right face, and one **rust spot** on the right face, the only accent.
The atomic number of iron, **26**, sits small in the back corner of the
top face, in that face's plane, drawn in cells of a 20 × 20 grid.

Detail by size: the 26 is drawn from 48 px; below that the mark is the
block, the F and the spot.

## Colours: 60 : 30 : 10

| Part | Role | Light | Dark |
|---|---|---|---|
| 60 | Background: viewport, panels, dialogs, text | `#FFFFFF` / `#F4F6F5` | `#121614` / `#1A201E` |
| 30 | Primary, TaD Sage: ribbon, active tab, icon blocks, headings, File button | `#3F5E57` | `#8FB3A8` |
| 10 | Accent, rust: primary button, active tool, selection, contextual tab, logo spot | `#B84E24` | `#E9774A` |

Rules:

- Keep the accent rare. If a screen has more than one or two rust things,
  most of them should be primary instead.
- Error, warning, delete / demolish and the X / Y / Z axis colours are
  semantic. They are not the accent and stay outside the theme.
- Accent text needs ≥ 4.5 : 1 on its background. Both modes pass (5.1 and
  6.3); a test checks it.
- The primary green is TaD's (`tad-tools/Branding`). TaD's peach is only for
  its own logo's dot, not for Ferro.

The app opens in **light mode** by default (white background); dark mode is
the same tokens' `dark` column.

## Icons (Ribbon, Tool Strip)

Same rules as the logo, on a 24 × 24 grid:

- **Draw the thing as a small 3D block** (30° isometric, flat faces) when the
  command makes or edits an element: wall, floor, form, push/pull. Easy to
  picture beats abstract glyphs.
- **Block faces** use primary shades: `top` light, `left` mid, `right` dark.
  Where green is hard to read (tiny details, thin parts), use the
  grey-black `line` colour instead, like Revit.
- **Modify actions are orange** (`modify` = the accent), the way SketchUp
  draws them red: the arrow of Move, the arc of Rotate, the pull of
  Push/Pull, the cut of Split. One orange part per icon, never the whole
  icon.
- **New geometry or a snap point** may use `new` (primary) as a second
  highlight. Green and orange together only when the icon needs both.
- **60 : 30 : 10 inside one icon:** about 60% empty space and grey-black
  lines, 30% green block, 10% orange action.
- Delete / demolish stay semantic red; doors / materials may keep their
  material colours.

| Token (`tokens.json` → `icon`) | Light | Dark |
|---|---|---|
| `line` (outlines, small parts) | `#2B3330` | `#C9D2CE` |
| `top` / `left` / `right` (block faces) | `#DCE6E2` / `#8FAAA2` / `#5E7C74` | `#5E7C74` / `#3F5E57` / `#2C4540` |
| `new` (created geometry, snap) | `#3F5E57` | `#8FB3A8` |
| `modify` (the action) | `#B84E24` | `#E9774A` |

The `icon` section is mirrored as `IconInks` (`ICON_LIGHT`, `ICON_DARK`) in
`theme/mod.rs`; the token test keeps them equal.

## Type and grid

One UI face, two weights, one mono face; every label picks a role, no
panel writes its own font size. The fonts are bundled (SIL OFL, in
`crates/ferro-app/assets/fonts/`), so the app looks the same on every OS
and reads Vietnamese.

| Role (`tokens.json` → `type`) | Size (pt) | Face | Used for |
|---|---|---|---|
| `caption` | 11 | Noto Sans | Ribbon group names, status bar, badges, hints |
| `body` | 12 | Noto Sans | Labels, buttons, tabs, tree rows, fields, menus |
| `body` semibold | 12 | Noto Sans SemiBold | Selected tab, section labels, emphasis |
| `heading` | 13 | Noto Sans SemiBold | Panel section headings |
| `title` | 16 | Noto Sans SemiBold | Dialog and page titles |
| `display` | 26 | Noto Sans SemiBold | The Start screen's name |
| `mono` | 11.5 | Noto Sans Mono | Logs, the command line, shortcuts |

Layout (`tokens.json` → `space`), points: a 4-point grid; controls and
rows are 22 high, tab bars 32, the status bar 26; 8 between controls,
4 between rows; corner radius 3 on controls, 6 on menus and windows.

The shell is layered like Revit and Visual Studio: chrome (title row, tab
row, status bar, gutters) on `surface`; working areas (the Ribbon panel,
dock cards, fields, buttons) on `bg` with a 1-point `line` border; the
shown Ribbon tab and dock tab merge into the area below them. Weight and
size carry hierarchy, never colour alone.

Mirrored in `theme/typography.rs` and `theme/spacing.rs`; the token test
keeps them equal.

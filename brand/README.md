# Ferro brand

Logo and colours of Ferro (ADR 0011). Everything here comes from one drawing
and one colour file; don't edit the generated files by hand.

| File | What | Made by |
|---|---|---|
| `tokens.json` | Theme colours (light / dark) and logo inks: **the source** | edited by hand |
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

## The logo: iron ingot Fe 26

An iron ingot in 30° isometric view (flat, no outlines, like the TaD mark)
whose wide front face is the element tile of iron: **Fe** cut out of the
front face, a small **26** (atomic number) in the back-left corner of the
top face, drawn in that face's plane, and one rust square in the front
face's top-right corner, the only accent. Detail by size:

- **≥ 48 px:** Fe, 26, rust square.
- **25–47 px:** Fe, rust square.
- **≤ 24 px:** bold F and a large rust square.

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

The `icon` section is not mirrored in `theme/mod.rs` yet: the icon work adds
an `IconInks` constant there (and to the token test) when it uses them.

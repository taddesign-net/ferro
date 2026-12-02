# 0011. Brand: Fe 26 logo and the 60 : 30 : 10 theme

- **Status:** Accepted (2026-11-24, owner decision)
- **Date:** 2026-11-24
- **Affects:** ADR 0010 §1 (logo), chapter 5 (glossary: Theme), chapter 7 (`ferro-app`)

## Context

ADR 0010 asked for one vector logo, but the placeholder was an orange
square with an F, and colours were written inline across `ferro-app` (a
Revit blue accent, a green contextual tab). Ferro is a TaD project, and TaD
has a fixed identity (Sage green `#3F5E57`, an isometric block mark). The
owner wants a small brand folder and a 60 : 30 : 10 colour split: 60
background (white / black), 30 primary (TaD green), 10 accent.

## Decision

1. **Logo.** The isometric block of option F-01 (F cut out of the front
   face, rust spot on the right face) with the atomic number of iron,
   **26**, small in the corner of the top face, in cells of a 20 × 20 grid
   in that face's plane; the 26 shows from 48 px. It is a list of marks in
   a 64-unit box in `ferro-app/src/logo.rs`, painted with egui, rasterised
   for the window / Dock icon and written to `brand/logo/*.svg` and
   `packaging/Ferro.icns` by `brand/make_icons.sh`.
2. **Accent: rust** (`#B84E24` light, `#E9774A` dark). It is what *ferro*
   (iron) turns into, sits opposite the green on the colour wheel, and
   reads as text on both backgrounds (5.1 and 6.3 : 1). Yellow was
   rejected (2.9 : 1 on white, and it means *warning* in CAD); red was
   rejected (error / delete / X axis, and red–green colour blindness).
3. **Theme.** `brand/tokens.json` is the source of the colours. The app
   mirrors it in `ferro-app/src/theme` (`Theme` light / dark, logo inks)
   and installs egui visuals for both modes. The app opens in **light
   mode** whatever the system setting.
   A test keeps the constants equal to the file and checks contrast.
4. **Roles.** Primary: ribbon tab underline, File button, hover, links.
   Accent: active tool, selected ribbon button, contextual tab, text
   selection, icon highlights. Semantic colours (errors, warnings, axes,
   snap markers, demolished parts) are not part of the theme.
5. **Icons** follow the logo: small isometric blocks in primary shades
   (grey-black where green is hard to read, as in Revit), and the accent
   only for the modify action (as SketchUp uses red). Their colours are the
   `icon` section of `brand/tokens.json`; rules in `brand/README.md`.

## Alternatives considered

- Section-hatch F, push/pull F, element tile, rebar mesh F (shown to the
  owner side by side). The block was picked because it belongs with the TaD
  mark; the owner then asked for F-04's element tile on it, so it says
  *iron* without a story. Rejected on the way: F and e on two faces (hard
  to read), a wide ingot with drawn letters (lost the F-01 shape), pixel
  letters off the face grid (cells of different sizes).
- A TOML token file: `serde_json` is already a dependency, TOML is not.

## Consequences

- Colours change in `brand/tokens.json` first, then in `theme/mod.rs` (the
  test fails until both agree), then `brand/make_icons.sh`.
- The viewport's 3D selection colour (`scene::SELECT`, blue) and the
  selection rectangle are not changed yet; moving them to the accent is a
  follow-up that needs a check against the renderer's edge colours.
- Windows `.ico` is not produced yet (no Windows icon resource today).

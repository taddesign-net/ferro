# UI fonts

The app's UI faces (see `../README.md`, *Type and grid*). They are compiled
into the binary from `crates/ferro-app/assets/fonts/`; this folder carries
their licence for the brand kit and the app bundle.

| Face | File | Source |
|---|---|---|
| Noto Sans Regular | `NotoSans-Regular.ttf` | notofonts/latin-greek-cyrillic |
| Noto Sans SemiBold | `NotoSans-SemiBold.ttf` | notofonts/latin-greek-cyrillic (hinted TTF) |
| Noto Sans Mono Regular | `NotoSansMono-Regular.ttf` | notofonts/latin-greek-cyrillic (hinted TTF) |

Licence: SIL Open Font License 1.1 (`OFL.txt`), Copyright 2022 The Noto
Project Authors. The licence text must ship with every copy of the app:
the release workflow copies `brand/fonts/OFL.txt` into each bundle's
resources (qa-release, `.github/workflows/release.yml`).

Annotation text (ADR 0016 §8) keeps its own bundled faces in the same
assets folder; it does not use the UI faces.

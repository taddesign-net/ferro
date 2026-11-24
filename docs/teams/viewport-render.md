# viewport-render

Scene, renderer, camera, view cube.

## Owns
- `crates/ferro-scene/**`
- `crates/ferro-app/src/{render.rs,shader.wgsl,scene.rs,camera.rs}`
- `crates/ferro-app/src/ui/{viewport.rs,view_cube.rs,section_grip.rs}`

## Read first
- D-05 (camera-relative rendering), D-33, D-48, D-49, D-62 (performance budgets), D-69.
- ADR 0004 §6, ADR 0006 §5 (phase graphics), ADR 0010 §6, ADR 0011 §4, ADR 0020 §2.6–§2.8 (workset visibility, worksharing display).
- ADR 0021 §5 and §9: view frames (cyan, magenta, purple: semantic colours), reveal hidden drawing, crop and section box clipping and grips, paper × scale.

## Rules
- The scene is derived from a document snapshot by an incremental `sync` with structural sharing. View state stays out of the scene.
- Hiding elements and changing sections never re-mesh.
- Instancing shares meshes by a quantised hash plus a verified match within `INSTANCE_TOL`.
- Semantic colours (axes, snap markers, demolished parts, errors) are not theme colours.
- Agents read the document, not the scene.
- Budgets (D-62): 60 fps for a house of about 2k elements; tool feedback under 16 ms.

## Never
- Write to the document. Orbiting never writes (M5-22.4).
- Put GPU types in `ferro-scene`; it stays pure.
- Break the D-62 budgets.

## Lessons
- M5-23.6/.10: demolished parts are display-only. They are not in the document and not selectable.
- 8e981ed: a void is hidden once it cuts. It shows when it or its target is selected, or with View > Show voids.
- ADR 0011 (open): `scene::SELECT` is still blue. Moving it to the accent needs a check against the edge colours.
- Open: GPU instancing (M5-10.5) and scene-based picking (M5-10.6).
- M7-9: a section plane saved in a view hid a new box with no sign on screen. Any state that hides geometry needs a visible indicator and a one-click way back (the section indicator, the plane outline and grip, the "hidden by the section plane" status link).

## Interfaces
- [app-ui](app-ui.md): the dock viewport, the theme.
- [drawing-tools](drawing-tools.md): picking.
- [bim-model](bim-model.md): representations (M5-2.3).

## Done
- [ ] No re-mesh on hide or section change (test).
- [ ] Benchmarks within D-62.
- [ ] On-screen acceptance line in TREE, checked by a non-author.

## Verify
```
cargo test -p ferro-scene
cargo test -p ferro-scene -- --ignored
cargo test -p ferro-app scene
```

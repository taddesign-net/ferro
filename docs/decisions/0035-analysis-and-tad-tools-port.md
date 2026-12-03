# 0035. Analysis (sun, wind, walkthrough, point cloud) and the tad-tools port

- **Status:** Accepted (2026-12-02, director: yes to every owner question, see §Acceptance)
- **Date:** 2026-11-30
- **Affects:** D-104 (this ADR); 05-naming (*Sun study*, *Sun hours*, *Wind analysis*,
  *Analysis grid*, *Analysis result*, *Walkthrough*, *Point cloud*); new crates
  `ferro-analysis`, `ferro-pointcloud`; ADR 0032; TREE M8-4, M8-5

## Context

Owner request #2 item 2: sun study and shadows, wind flow (port the LBM sim), plus the
other good parts of tad-tools (walkthrough, point cloud, productivity tools), as far as
they fit Ferro's concepts. Owner answer A: tad-tools is the owner's code, port freely.

Inventory of `~/Projects/tad-tools` (2026-11-30, read-only):

- **Sun** (`tad-windflow-ui/src/sun`, ~1.6k LOC JS): simplified NOAA sun position
  (< 0.3°), ASHRAE clear sky with a sunshine fraction, Tregenza 145-patch sky view factor,
  4096 shadow map per sun sample with PCF, accumulated per grid point (≤ 400k points);
  outputs: direct sun hours, irradiance kWh/m², SVF, live shadows with day / year
  scrubbers, sun path 3D and stereographic chart, facade rose, louvre sizing, rooftop PV,
  % ground with ≥ 2 h / ≥ 4 h of sun; room mode with daylight lux and SHGC.
- **Wind** (~9.7k LOC JS, WebGL2): 3D **D3Q19 lattice Boltzmann with LES Smagorinsky**,
  grid budget 160k–720k cells by GPU tier (1.5–0.75 m), bounce-back buildings, slip ground,
  power-law inflow with synthetic turbulence, pressure outlet with sponge, porous trees;
  indoor variant with ports, fans and Boussinesq heat; outputs: particles, slices, Lawson
  comfort, speed-up, facade Cp, ventilation ΔP; validated on a cube benchmark.
- **Walkthrough** (`tad-camwalk-ui`, ~4.2k LOC): gravity, step-up, jump, crouch, Preetham
  sky to IBL, light pool, procedural trees, minimap.
- **Point cloud** (`tad-pointcloud-ui` + TaD.Core): EDL splat rendering; wall / plane fit
  by region growing and PCA, RANSAC + Levenberg-Marquardt cylinder fit, click-to-build;
  it reads no files itself (Revit .rcp / .rcs streamed in).
- **Productivity** (`03 Tools`, ~140k LOC C#, mostly Revit API plumbing): alignment and
  distribution of annotations, text case / numbering / find-replace, BoundaryFill (pure
  2D planar arrangement), AutoDim, split floors / walls / columns by level or lines, force
  move with phase, scatter on curves / faces / terrain, roof and face tiling patterns,
  CleanEdges, model doctor checks, CAD-to-BIM by layers, kitchen layouts, sheets and
  printing, PDF tools.

## Decision

1. **Port strategy: reimplement in Rust, behaviour and algorithms from tad-tools; no web
   view.** JS shaders become WGSL compute shaders on Ferro's `wgpu` device; C# geometry
   code becomes Rust in the right layer. tad-tools stays the reference and its demo
   scenes the validation cases.
2. **Layers.**
   - Deterministic, CPU, pure algorithms (sun position, sky model, analysis grids on faces,
     BoundaryFill, plane / cylinder fits, tiling patterns, AutoDim placement) go in a new
     crate **`ferro-analysis`** that depends on `ferro-core` and does no IO; the parts that
     are plain geometry (BoundaryFill regions, tiling, scatter points) go in `ferro-core`
     `algo` where they fit the layer rules.
   - GPU solvers (shadow accumulation, LBM) live in `ferro-analysis::gpu`, taking a
     `wgpu::Device`; the app owns the device; a CPU fallback for sun hours exists for tests
     and headless `ferro-cli`.
   - Results are **analysis results**: grids of values on faces or slices, kept as app
     data per view, cached in `$FERRO_HOME/analysis/<doc-uid>/`, never in the document; an
     explicit *Save results* writes a sidecar file next to the `.fro` (format in a later ADR).
     Inputs (site location, wind settings, analysis settings) are document data saved in
     `ProjectSettings`.
3. **Sun study** (first): sun path and live shadows in the viewport for a date / time
   (viewport-render shadow maps; date / time and *Sun settings* in the View Control Bar
   like Revit's Sun Path and Shadows toggles), sun hours and irradiance grids, sun path
   chart, shadow video export. Location from `SiteLocation`.
4. **Wind analysis**: urban mode first (context buildings and terrain of ADR 0034 +
   the model), voxelised on the GPU; indoor mode second. Settings: speed at 10 m,
   direction (from, true north), terrain class, presets (Vietnam monsoon kept as presets
   in data, not code). Outputs as in tad-tools.
5. **Walkthrough**: a camera mode of viewport-render (walk with gravity and step-up,
   look, eye height 1600 mm) merged with SketchUp *Walk* / *Look Around* of ADR 0030 §8
   (M7-24.13). Sky and IBL improvements are a viewport-render leaf.
6. **Point cloud**: `ferro-pointcloud` reads LAS / LAZ (and E57 in a second step) into an
   octree cache; viewport-render draws it with EDL; the fit tools create walls, floors,
   columns and pipes through existing commands. Revit `.rcp` stays out (proprietary format).
7. **Productivity tools**: each becomes a command or tool only where Ferro has the concept;
   the mapping table is in TREE M8-5 (port now: alignment / distribution, text tools,
   BoundaryFill (with filled regions when they exist), split by level / lines, scatter,
   face tiling, CleanEdges as a *Clean up* step of ADR 0030 §8, model doctor checks into
   `ferro-cli check`; later, when sheets exist: sheets, printing, PDF, shop drawings; not
   ported: KeyLockCeiling (vendor product), Revit-only fixes, the AI assistant (Ferro has
   its own, ADR 0010)).
8. **Closed or open, free or paid** (ADR 0032, accepted): `ferro-analysis` and
   `ferro-pointcloud` are closed. Analysis that runs on the user's machine is **free**;
   cloud runs of large wind cases or large point clouds, if ever offered, are paid services.

## Alternatives considered

- Embed the three.js pages in a web view. Rejected: a second renderer, data copied
  between two GPUs contexts, and the owner wants one app.
- Store results in the document. Rejected: large, derived, and they go stale on every
  edit; inputs are stored, results are recomputed or saved as a sidecar.

## Consequences

- New crates and their dependency ADRs (`las` / `laz` for point clouds when added).
- viewport-render: shadow maps, sky, EDL, walk mode, result overlays and legends.
- tad-tools facts for the port: no unit tests (use its demo scenes as fixtures); its
  `iTextSharp` (AGPL) PDF code is not ported; its repo history holds old secrets (owner
  to rotate, outside Ferro).

## Acceptance (2026-12-02)

The director accepted this ADR in full and said yes to each owner question:

- Order: sun study, then wind, then walkthrough, then point cloud.
- Analysis results stay out of the document: an app cache, plus an optional sidecar file written by *Save results*.
- Analysis that runs on the user's machine is free; only possible future cloud runs are paid.
- Revit `.rcp` / `.rcs` point clouds are not supported (proprietary format).
- Owner record: rotating the old secrets in the tad-tools repository history is the owner's own task, outside Ferro. It **blocks any port of tad-tools code** (this ADR and ADR 0034's tad-sitemap): no leaf copies or translates tad-tools code until the owner confirms the rotation. Reading the inventory, research, and spikes that do not copy its code are not blocked. **Lifted by the director 2026-12-03:** tad-tools code may be read and ported; secrets and keys (Google API key, ECDSA private key, VNPay hash secret, tokens) are never copied, fetched or committed, and every port leaf says so. `iTextSharp` (AGPL) is still never ported.

Team ownership (director, 2026-12-03): core-geometry owns the CPU part of `ferro-analysis`, and viewport-render owns `ferro-analysis::gpu`. TREE M8-4 names the teams on each leaf.

# 0025. 2D region booleans with iOverlay behind `algo::region`

- **Status:** Accepted (2026-11-28, owner approval)
- **Date:** 2026-11-28
- **Affects:** D-94 (this ADR), D-06, D-19, D-25, D-35, D-53; 07-architecture §7.2 rule 2;
  M6-6 (section fill), rooms (M7-7.7.6–.7, F8), floors / ceilings / roofs outlines

## Context

Several features need robust booleans on planar regions (outer loops with
holes):

- **Section fill (M6-6).** Each element cut by the section plane gives cut
  regions. Regions of the same material (joined walls, walls with floors) are
  united so the fill and the outline draw once. Fills are clipped by the crop
  region.
- **Rooms and areas.** The boundary is the room-bounding region (walls, room
  separation lines) minus columns and shafts.
- **Floors, ceilings, roofs.** Sketches with overlapping loops, openings that
  cross the edge, offsets.

Today `ferro-core` has exact predicates (`geom::predicates`, D-53),
`earcutr` triangulation, `algo::bounded_area` and imprint for single faces.
It has no general union / difference / intersection / xor of many regions with
holes, and no handling of overlapping or touching inputs.

**iOverlay 9.2.1** (checked 2026-11-28, crates.io and the crate source, read
only):

| Point | Finding |
|---|---|
| Licence | Crate `MIT OR Apache-2.0`; repository Apache-2.0. Both are compatible with MPL-2.0. We take it under Apache-2.0 and keep the NOTICE |
| Scope | Union, difference, inverse difference, intersection, xor; even-odd / non-zero / positive / negative fill rules; hole hierarchy; OGC-valid output option; polyline slice and clip; buffering (offset); spatial predicates; **`EdgeOverlay` keeps a user payload per input edge** through splits and merges |
| Engine | Coordinates snap to an integer grid (`i16` / `i32` / `i64`), then exact integer arithmetic. Same input gives the same output. The float API maps to that grid, with a fixed-scale variant that returns errors instead of panicking |
| Maturity | Widely used: it is the polygon boolean engine inside `geo`; about 13 M downloads; active (release 2026-11-27). **Majors move often** (9.0.0 in 2026-09) and **a minor release changed rounding** (9.2.0: intersections near a grid node round to it, which can change thin results). MSRV 1.88 |
| Dependencies | Only its own family: `i_float`, `i_shape`, `i_tree`, `i_key_sort`. `rayon` only behind `allow_multithreading` (off) |
| Purity, wasm32 | `#![no_std]`, no IO, no global state; pure Rust, so it builds for `wasm32-unknown-unknown` |
| Panics | The "infallible" float APIs panic on invalid bounds (NaN, infinite, out of range). Ferro must use the fixed-scale fallible API and check its inputs first |

## Decision

1. **`ferro-core` depends on `i_overlay`** (07-architecture §7.2 rule 2: this
   ADR). Pinned exactly (`=9.2.1`), default features off, no
   `allow_multithreading`, so the core stays single-threaded and deterministic.
2. **The seam is the module `algo::region`** (core-geometry). It is the only
   file that imports `i_overlay`. Its API speaks Ferro types only:
   - `region_boolean(op: RegionOp, a: &[Profile], b: &[Profile], plane: &Plane) -> Result<RegionResult, GeomError>`
     with `RegionOp::{Unite, Subtract, Intersect, Xor}`. The verbs follow 05-naming
     §5.5, the same names as the solid booleans in ADR 0007.
   - `RegionResult { profiles, lineage }`: every output edge is mapped to its
     input edge ids (from `EdgeOverlay`) or marked new (D-25).
   - Later, through the same module only: `clip_polyline` and `offset_region`.

   Swapping the engine (hand-written, Clipper2, a future solidcore planar op)
   changes this one file.
3. **Grid and tolerance.** Coordinates go to the plane's 2D frame in mm, then to
   a fixed integer scale of **1 unit = 0.000 1 mm**: 1/100 of `VERTEX_TOL`
   (D-06), so snapping never merges what Ferro keeps apart. With `i64` there is
   no practical size limit; with `i32` the limit would be about ±214 km. The
   spike picks the integer width from the 5 km corpus cases. Output vertices
   within `VERTEX_TOL` are merged by our own snap, as for kernel results.
4. **Failures, never panics.** NaN, infinite or out-of-range input →
   `ferro.geom.degenerate` (existing code). An empty result is a valid empty
   `RegionResult`, not an error. New failure codes need a note here.
5. **Exactness (D-53).** Topological decisions inside `algo::region` are made
   on the integer grid, which is exact. Our own predicates stay the reference
   for everything else; property tests check that both agree on inside / outside
   for the output.
6. **Upgrade rule.** A bump of `i_overlay` (major or minor) is a PR of its own.
   It reruns the region tests and the corpus fingerprints (M5-17), and records
   any changed result in the PR.

## Alternatives considered

- **Hand-written Weiler–Atherton / Martinez–Rueda on our predicates.** Full
  control and no dependency, but robust overlay with touching edges,
  coincident edges and holes is months of work, and the bugs are exactly the
  ones iOverlay has already fixed.
- **`geo` (`BooleanOps`).** Uses iOverlay inside, but adds the whole GeoRust
  type stack (`geo-types`, `num-traits`, `rstar`…) and GIS semantics. It also
  has no edge provenance in its public boolean API. Same engine, more weight.
- **Clipper2 (C++ via bindings, or a Rust port).** Proven, but C++ breaks the
  pure-Rust / wasm32 story; the Rust ports are young and float-based.
- **solidcore planar booleans (extrude, boolean, slice).** Possible through
  `Kernel`, but a round trip on the kernel thread for every room or fill
  redraw is too slow for D-62 tool feedback, and it would make section fills
  depend on the kernel being present.
- **`kurbo` / `lyon`.** Path tools for drawing; no robust region booleans.

## Consequences

- Section fill, room boundaries and complex floor sketches share one tested
  region engine with lineage, so a room boundary can name the walls it came
  from.
- `ferro-core` gains five small `no_std` crates. Build time and size impact is
  small; D-35 is unaffected.
- The integer grid means output vertices move by at most half a grid unit
  (0.000 05 mm). That is far below `VERTEX_TOL`, but the corpus fingerprints
  must be generated after this lands, not before.
- Frequent upstream majors cost a deliberate bump PR now and then.

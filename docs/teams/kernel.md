# kernel

The solidcore seam: booleans, cuts, curved geometry.

## Owns
- `crates/ferro-kernel/**`
- `crates/ferro-core/src/algo/{kernel,kernel_result,snap_body}.rs`
- `crates/ferro-core/src/ops/kernel_tests.rs`
- `spikes/kernel-eval/**`, `docs/review/kernel-spike.md`

## Read first
- [ADR 0007](../decisions/0007-kernel-solidcore.md), including its notes.
- Foundation 04 §4.9.
- D-25, D-30, D-53, D-78.
- [Review: SolidCraft and SolidWorks](../review/2026-11-solidcraft-solidworks.md) §6.1.

## Rules
- solidcore is a dependency of `ferro-kernel` only, pinned to a git revision.
- `ferro-core` sees only `trait Kernel` (`Send + Sync`), injected as `Option<Arc<dyn Kernel>>`.
- With no kernel, kernel commands fail with `ferro.kernel.unavailable`, and cut regeneration gives a warning. Never an error or a panic.
- Results map per-face history to Ferro persistent ids. Pre-snap and merge use the D-06 tolerances. Output is deterministic.
- OCCT may be used only as a test oracle.
- Boolean verbs are `subtract`, `unite` and `intersect`. `cut` and `join` are `RelationshipKind`s, not booleans.

## Never
- Call solidcore from any other crate.
- Store kernel caches in the `Document`.
- Use truck or monstertruck: they failed the coplanar, flush and 0.001 mm cases and give no history (spike).
- Guess lineage from geometry.

## Lessons
- M5-5.6, eab2de2: every transaction a session builds must get the kernel. Option edits, previews and resolved combinations had lost their cuts.
- M5-5.7: `CutCache` is session state. A document regenerated with or without the cache must be identical.
- M5-19 (SolidCraft): lineage comes from the kernel's history. A lost reference is reported, never silently re-attached.
- M7-24.6.4: `Body::move_vertices` leaves a `CurveEdge`'s curve in place when its vertices move by `VERTEX_TOL` or less, so a tool snapped 0.004 mm kept its arc 0.004 mm off. `keep_tool_curve_edges` moves the curve by the common snap shift itself. Skip a zero shift: translating an arc by zero changes its plane axes by one ulp.
- M7-24.6.4: with a shared `CARGO_TARGET_DIR`, `cargo test -p ferro-core` once ran another worktree's build (764 tests instead of 770, no error). Touch your changed sources in the same command and check the test count or names.
- M7-24.11.1, 6acff3c: the seam refuses a boolean operand with an inner void (`record.rs`), so `outer_shell` on a hollowed Form failed. A verb whose result ignores voids drops them (`outer_shell_of`) before it calls the kernel; test every verb with a hollow operand.
- M7-24.11.8: a body with voids is one solidcore region per shell, not one per shell side by side: a material region lists its outer shell then the voids directly inside it, a void region (`void: true`) its shell then the solids inside it, and the infinite region the top-level shells. Shells go in the order they first appear walking the regions (breadth first), or the record is out of canonical order. Faces keep Ferro's outward normal with `forward: true`; solidcore writes void faces flipped with `forward: false`, which reads the same.
- M7-24.11.4: solidcore's chamfer writes straight edges as splines or plane-plane intersection curves, not `Line`s, so `record_faces` takes an edge as straight when its control points lie on the segment between its vertices (within `VERTEX_TOL`) or it is the intersection of two planes. Past the faces' room a chamfer becomes a plane cut that removes faces, so `chamfer_edges` refuses any result that deletes a face. A warped face never reaches the kernel's curved-face check: `validate_solid` refuses it first (`not_solid`).
- M7-24.11.5: a faceted round is only as small as `assemble_kernel_result` lets it be: a facet's far corner stands r·θ² off its neighbour's plane, and neighbours closer than `VERTEX_TOL` join into one bent face (non-planar, invalid). At the 7.5° preset that is r ≈ 0.58 mm, so `fillet_edges` refuses radii under 2·VERTEX_TOL/θ² ≈ 1.17 mm. To give each curved record face its own smooth group through `assemble_kernel_result`, tag its facets with a `FromB` source (never an id source), set the groups, then drop the tags. The 1.17 mm figure is for a 90° edge: on a shallow edge (a 4-10° ridge) a 1.2-2 mm round turns through so little that its facets join into one flat face, which is within tolerance.
- M7-24.11.6: `Body::from_record(rec, false)` runs solidcore's healer, which widens edge tolerances (9.9e-5 against the body's 2e-5); `offset_faces` and `shell` then refuse the body as not an outward solid (`Argument`), even solidcore's own `make_box` after a round trip. Ferro records are validated and toleranced by `body_to_record`, so offsets read them trusted (`true`). solidcore also refuses offsets 5 km out as having no room, so `thicken_faces` offsets a copy moved to the origin by whole metres and moves the result back.
- M5-17.2: random fuzz finds what hand cases miss. A sphere standing on a box's floor touches it only at its pole, so `A − B` is pinched at one vertex: not manifold, refused (M5-17.4 decides handle or `non_manifold_result`). Keep each fuzz mode honest about which shapes can meet face to face, and pin each limit with a test instead of filtering it out.
- M7-24.12.9: `face_specs()` carries each face's derived `smooth_group`, so passing every spec's group to `soften_spec_groups` (empty kept set) re-softened a hard seam between two kept faces of one existing group. Pass groups only for the faces the producer itself grouped (`None` for the rest). (M7-24.11.9 lifted the origin-only limit there.)
- M7-24.11.9: solidcore's blend failed an internal assert (status 1005, `SM_ERR_ASSERT_FAILURE`) when rounding an octagonal tube's outer vertical edge 5 km out, though the same fillet works at the origin and the chamfer works at both. Like the offsets (M7-24.11.6), `fillet_edges` now rounds a copy moved near the origin by whole metres (`near_origin`, shared with `thicken_faces`) and moves the result back. A solidcore status in the 1000s is an internal check, not a refusal of the input: rerun the case at the origin before reporting it as a limit, and add the 5 km place to its test instead of leaving it out.
- M7-24.12.8: `assemble_kernel_result` rebuilds on a clone of `a`, so an `a` edge whose vertex pair survives keeps its soft flag even when a cut puts a new face beside it, and every split piece or tool edge loses it. A boolean therefore sets the whole soft set afterwards (`KernelResult::keep_operand_soft_edges`): soft exactly when the edge's two faces come from an operand soft edge's two faces and it lies on that edge. Copying a source face's `smooth_group` into the spec does nothing since `rebuild` derives groups from soft edges; it was dropped.

## Interfaces
- [core-geometry](core-geometry.md): the `Body` and `Surface` types.
- [bim-model](bim-model.md): `model::cut`, `model::join`, `generate::regenerate_with`.
- [qa-release](qa-release.md): the corpus scripts `booleans`, `cuts` and `unite`.

## Done
- [ ] Corpus fingerprints are unchanged, or re-blessed with the reason stated in the PR.
- [ ] Basic, degenerate and tolerance-edge tests (0.001 / 0.01 / 0.02 mm, 30°, 5 km).
- [ ] The boolean-identity fuzz passes once M5-17.2 exists.

## Verify
```
cargo test -p ferro-kernel
cargo test -p ferro-core kernel
cargo test -p ferro-cli --test corpus
```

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
- Worksets (ADR 0020 §2.6–§2.8): `ferro_scene::workset` is the rule. A workset hidden in the view leaves its elements out (*Reveal hidden elements* shows them). A closed workset (`SceneCache::closed_worksets`, per-user app state the Worksets dialog writes) leaves them out of every view and of picking, and reveal does not show them. Worksharing display *Worksets* replaces each element's colour with its workset's `WORKSET_PALETTE` entry (position in `Document::worksets`), through `SceneCache::tint`. Derived worksets keep their own colours.
- Scene text (ADR 0016 §8 wave 2): `plane` facing `model` basis text (`ferro_scene::annotation::is_scene_text`) is laid out with egui's fonts at `SCENE_TEXT_POINTS`, its galley mesh mapped onto the text plane, and drawn in the 3D pass from egui's glyph atlas: depth tested, pulled 0.1 % towards the camera like overlay faces, cut by sections. Its leaders and marks stay overlay; a tag frame (box, circle, ellipse) is drawn on the text plane with it (`frame_outline`). The atlas is re-sent when the glyph uvs used change, because egui rebuilds its atlas at the same size when fonts are added.
- Budgets (D-62): 60 fps for a house of about 2k elements; tool feedback under 16 ms.
- View scale (ADR 0021 §3, ADR 0016 §3.3): paper-basis annotation (text, arrowheads, ticks, dots, tag frame margin) is paper mm × the view's scale in parallel views (plan, section, parallel 3D; the default 3D view counts as 1 : 100) and a constant screen size in perspective. The rule is `ferro_scene::annotation::paper_scale`; the overlay turns it into points per paper mm at each anchor.
- Layers in cut (ADR 0021 §3 `detail_level`): coarse cuts show the outline only; medium and fine add each layered wall's and floor's layer boundaries (`DisplayScene::layer_segments`: a ribbon per boundary, cut, then kept inside the element's own cut outline, so joins, slopes and openings trim it). Bodies stay one solid; the flag is `SceneCache::layers_in_cut` and is part of the cut cache key.
- Crop region and section box (ADR 0021 §3, §9): both clip in the shader (crop: four planes from `ferro_scene::crop::CropFrame`, a plan's x / y or a section's right / up). Cut outlines go through the unclipped overlay pass, so the crop trims them on the CPU (`clip_lines`). The crop frame and its four edge grips draw while `show_crop_region` is on. The section box always clips, but its frame and six face grips draw only while it is selected (click where an edge runs; turning it on selects it) or the Section tool is active. A grip drag writes one `set_view` on release.
- Work planes (ADR 0037 §1): a selected `WorkPlane` element draws its frame (square outline round the plane's origin, red / green axes, name) as a screen overlay, picked like reference lines so hovering it highlights it; unselected ones draw nothing. The active view's plane draws as a grid only with *Show Work Plane*. Frames come from `ferro_scene::work_plane::work_plane_frames`, read from the document each frame, so they follow a moved host.

- Show Work Plane (ADR 0037 §1, M7-7.4.3.8): the active open view's toggle (`SceneCache::show_work_plane`, app state, never saved) draws its `work_plane`'s 1 000 mm grid (`ferro_scene::work_plane`) each frame as guide overlay lines over what the view's corners and centre see (capped at 200 lines per direction), pushed behind the model like the ground grid. It is never a draw record, so never picked or snapped.
- The View Cube's size, corner and idle opacity come from `ViewCubeSettings` through one `Layout` (`ui/view_cube.rs`); `cube_box(rect, settings)` is the box other overlays keep clear of. The idle opacity is clamped on read. *Keep scene upright* off lets only cube drags tumble (`OrbitCamera::tumble`); viewport orbit keeps its clamp. *Snap to closest view* never fits; *Fit to view on view change* fits clicks and Home (`framed`).

- Soft and hidden edges (ADR 0030 amendment 4 §4, M7-24.12.4): the rule is `ferro_scene::EdgeKind::drawn` / `pickable` (`edge_kind`, `drawn_edges`, `pick_edges`). Shaded, X-ray and hidden line draw hard edges only (`visible_edges`); wireframe adds soft edges dashed; the edited element (`SceneCache::emphasis`) adds soft and hidden edges dashed in any style. A hidden edge is a pick target only in editing. `SharedMesh` keeps the three sets apart (`edges`, `soft_edges`, `hidden_edges`), and the instancing hash and match count each set, so two same-shaped bodies with different sets never share a mesh. Proof: `qa/ui/soft_hidden_edges.json`.

- Symbolic lines (ADR 0013 amendment *symbolic lines* §5, M7-7.12.22): `ferro_scene::symbolic` is the rule. `SymbolicLines` keeps every family instance's placed lines at the view's detail level and regenerates an instance only when it, its type, family or host changed. `SymbolicView::of` gives a plan (`plan` lines of instances whose local Z is vertical within `ANGLE_TOL` and whose body reaches the view range, flattened to the cut height) or a section (`front` lines of instances whose local Y is along the section normal, either sense, on the kept side, projected onto the plane); 3D gives none. The viewport syncs them only in plan and section views; `SceneCache::update_cut` adds them to the cut lines (drawn over the instance, not depth tested, cropped like cut outlines), dashed when the line says so, in the selection colour when the instance is selected. Picking: `symbolic_hits` gives an `OverlayHit` per instance from last frame's segments, so a click on a swing selects the door. Proof: `qa/ui/symbolic_lines.json` (fixtures `gen_symbolic_lines.py`).
- Family instances draw at the view's detail level: `DisplayScene::prepare_detail` meshes, once per level, only instances whose family `varies_by_detail`, through `instance_body_at`; records keep the stored (`Fine`) geometry and `records_at(level)` swaps in the level's mesh. A change to the instance, its type or its family drops its level meshes. Picks and snaps keep the stored body (its face ids are the document's). One `FamilyCache` lives in the scene across frames.

## Never
- Write to the document. Orbiting never writes (M5-22.4).
- Put GPU types in `ferro-scene`; it stays pure.
- Break the D-62 budgets.

## Lessons
- M7-7.13.10: scene text first drew garbled glyphs. The atlas was sent once, keyed on its size, then egui rebuilt it at the same size after the annotation fonts were added, so the uvs pointed at other glyphs. Key the upload on the uvs actually drawn.
- M5-23.6/.10: demolished parts are display-only. They are not in the document and not selectable.
- 8e981ed: a void is hidden once it cuts. It shows when it or its target is selected, or with View > Show voids.
- ADR 0011 (open): `scene::SELECT` is still blue. Moving it to the accent needs a check against the edge colours.
- Open: GPU instancing (M5-10.5) and scene-based picking (M5-10.6).
- M7-9: a section plane saved in a view hid a new box with no sign on screen. Any state that hides geometry needs a visible indicator and a one-click way back (the section indicator, the plane outline and grip, the "hidden by the section plane" status link).
- M7 wave 4 (zoom ghost): the viewport read the view origin before navigation, then zoomed. When the zoom moved the camera target across a 10 m step, the scene lists were built on the old origin and the view-projection on the new one, so the model flashed 10 m off: the "ghost from the old position". Take the origin from the frame camera after navigation (`fc.origin`); `SceneCache::origin` records what the lists were built on (`ux_zoom_across_an_origin_step_keeps_the_scene_on_the_frame_origin`).
- M7 QA (stray lines on a floor up close): the ground grid lies at z = 0, exactly on a floor's top face, and was depth-tested with no offset, so the two z-fought and grid lines showed through the floor when zoomed in. Grid / guide vertices (`guide_vertex`, normal.x = -1) are pushed 0.15 % away from the eye in `vs_line`; overlay faces (`vs_overlay`) are pulled 0.1 % towards it, still behind edges (0.15 %). Proof: `qa/ui/view_zoom_close.json`.
- M7 QA (zoom ghost, owner report): not reproduced after the wave 4 fix. Frame-by-frame screenshots during wheel, trackpad and pinch zoom, a View Cube animation, a Move ghost, after Esc and with a section box are clean (`qa/ui/view_zoom_ghost.json`, `view_zoom_frames.json`). The screenshot is the composited frame, so a ghost that only the display shows (frame persistence) would not appear in them.
- M7 wave 4: screen-space (egui painter) outlines have no depth and show through the model. The editing outline is now a depth-tested band in the overlay faces (`scene::wide_lines`, sized by `FrameCamera::mm_per_point`). Screen sizes come from the camera in `f64`; the `f32` inverse view-projection is a few per cent off at depth.
- M7 QA (modify): a Move / Rotate / Align ghost also shows elements a join changes (the wall joined to the moved one), coplanar with their originals; the overlay (xray) pipeline had no depth bias, so they z-fought in blocks along the triangulation (a checkerboard on the wall when zoomed in). The overlay faces now get a depth bias toward the camera. Script: `qa/ui/modify_ghost_zoom.json`.

- M7-20.2 (datums and annotation on screen): grids, reference planes and annotation have no mesh and are not in the snap scene, so clicks and window selection never found them, and Zoom Extents ignored them. The overlays now return their screen shapes (`viewport::OverlayHit`: segments, bubbles, text boxes); the Select tool picks them before the model (5 pt), window / crossing selection tests them, and `scene::doc_bounds` takes `ferro_scene::datum` records and annotation anchors. Overlay lines must go through `FrameCamera::clip_segment` before dashing: projecting whole lines dropped a datum when one end was behind the eye, and zoomed close a 12 m dashed line became millions of dashes. Proof: `qa/ui/view_annotation.json` (1:1, zoom, 5 km).
- M7-20.2 (tooling): worktrees sharing one `CARGO_TARGET_DIR` share the fingerprints of workspace crates (paths are workspace-relative), so a build from another worktree looks fresh and tests run stale code. Touch your changed sources right before each cargo command, and check that the test names you expect appear in the output.
- M7-22.2/.3 (View Cube parity, ADR 0028): the cube was drawn with the camera's rotation only (orthographic), so it read as a hexagon. It now has its own fixed perspective, and the hit test inverts that same projection (eye ray to face plane), so the 26 sampled regions always hit what is drawn. Camera axes live in one place, `OrbitCamera::axes` (with `roll`): render, pan, the cube and `camera_to_view` use it; a second copy of the up rule drifts. UI scripts can only click cube regions that are visible (N is behind the cube from Home). Proof: `qa/ui/view_cube_parity.json`.

- M7-24.10.3 (reference lines and points on screen): a reference line is infinite, so the overlay clips a ±100 km piece of it. `FrameCamera::clip_segment` cut it at 1 mm in front of the eye, then clipped on screen in `f32`: the cut point projected to huge screen coordinates and the visible piece came out several points off (picks missed). It now clips in homogeneous clip space in `f64` (near plane and the grown viewport as five planes), so the endpoints never leave the viewport before the divide. Reference lines / points hide with `reference_planes` (their category), take the accent on hover and selection, and an infinite line never fits a selection window. Proof: `qa/ui/view_reference_overlay.json`.
- M7-24.10.3 verify (drawing-tools): a reference line along the view direction clipped to one zero-length segment, so nothing was drawn and it could not be picked. Under 1 point on screen it is now a cross at its projected point (still never inside a selection window). Test every overlay shape seen end-on, not only at an angle.
- M7-22.5 (projection as view state): the toggle writes the view's camera with `set_view`. Without a saved view, the first toggle creates "3D View" in the same undo step, so undoing it deleted the view and left the camera orthographic. When the last view goes away, the camera now returns to the in-memory default (perspective) (`ux_projection_toggle_is_one_view_change`). Picking rays now come from the camera in `f64` (`FrameCamera::ray`: from the eye in perspective, from `far` behind the eye in parallel, so there is no near clip), not from the inverse of the `f32` view-projection; picking, snapping and the edit handles all use it (`parallel_rays_pick_a_face_5_km_out_and_behind_the_eye`).
- M7-7.12.13 verify: family content (forms, sizes) changes element geometry, so the ferro-cli corpus fingerprints move. I ran only the named tests and passed it; the stale fingerprints surfaced later in the M7-7.12.15 ferro-check. When verifying content or geometry changes, also run `cargo test -p ferro-cli --test corpus`; a stale fingerprint is re-blessed by the team that changed the content, reviewed by qa-release.
- Z-axis colour report (M7-16.9 verify): a 1-px blue axis looked dark grey in a scaled-down screenshot, and I reported the bug as reproduced. The PNG pixels were (38, 77, 229) blue in every shot. Judge colours from pixel values at full size, never from a scaled preview.
- Stale coarse mesh (M7-7.12.15, found by families): a type or family edit that changes only a `Coarse` / `Medium` form leaves the instance the same element (its stored body is `Fine`), so dropping level meshes only when the instance changes kept the old one. A per-level mesh depends on the instance, its type and its family: sync drops it when any of the three is not `same_element`, and counts that as a change so the next `prepare_detail` runs.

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

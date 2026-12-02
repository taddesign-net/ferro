# Freeform editing audit (M7-24.2, ADR 0030)

Audit only, no code. Each row of ADR 0030 §8 and owner item 4 a–d was run in
the real windowed app on a wall, a floor, a column and a Form. Result per row:
**works**, **partly** or **missing**. Team: drawing-tools, 2026-12-01.
Verifier: qa-release.

## What was run

- App: `m7/wave5` at `4f21179` (the newest integrated build; `main` is still at M5
  and has no element editing). Release build, 1400 × 900 window, ADR 0023 UI
  scripts through `scripts/ui-run --bin`.
- Fixtures: one element each, made with `ferro-cli run` and passed by
  `ferro-cli check`: a 5 m × 3 m generic wall, a 5 × 4 m floor, a 600 × 600 ×
  3000 mm column (type `C600`), a 3 × 3 × 2 m Form (`create_box`).
- Every case reopens its fixture. State was read with `assert` probes (edit
  state, active tool, undo label) and screenshots. Scripts:
  [`freeform-audit/`](freeform-audit/), reproduce steps at the end.
- Screenshots are under `ui-out/audit/<run>/<name>.png` (git-ignored; rerun the
  scripts to get them again). The image names below leave out `ui-out/audit/`.
- Owner item 4 (confirmed by Brain 2026-12-01): **4a** a line or arc drawn on a
  face splits it, then each part is Push/Pulled (§5); **4b** double-click enters
  editing, pick edge / vertex / face, Tab cycles, move along global axes or the
  edge's own axis (§2); **4c** a triangle shape handle on every face moves it,
  Push/Pull extrudes, kept separate (§3); **4d** controlled drags commit on release
  (§4, D2); **4e** the SketchUp toolset and add-ins (§8); **4f** Ribbon creates BIM
  elements, the Tool Strip edits shape (§7). Which elements are free (§1) is
  checked first, since 4a–4d run on each of them.

## §1: which elements can be edited freely

| Check | Wall | Floor | Column | Form |
|---|---|---|---|---|
| Double-click enters | **partly**: *Type* editing ("Editing type Generic - 200mm, changes apply to 1 element", *Edit freely* button), not Element editing `wall/w01-double-click`, `wall/w04-push-pull-drag` | **partly**: Type editing, as the wall `floor/f01-double-click` | Element editing ("grips and Properties act on it") `column/c01-double-click` | **works**: Form editing `extra/x04-hover-face` |
| First Push/Pull click converts to Direct (M7-19.4) | **works**: *Set geometry source*, then Push/Pull 300 `wall/w03a-push-pull-ghost`, `wall/w03-push-pull-300` | **works** `floor/f03a-push-pull-ghost`, `floor/f03-push-pull-300` | **missing**: "push/pull on this face is not supported: element kind" `column/c03-push-pull-300` | n/a (always free); Push/Pull **works** `form/f22-push-pull-typed-500` |
| First Rectangle click on a face converts and imprints | **works** `wall/w05-rectangle-on-face` | **works** `floor/f05-rectangle-on-face` | **missing**: nothing happens `column/c05-rectangle-on-face` | **works** `form/f29-rect-top-face` |
| *Edit freely* / *Edit free* | **works** (banner button) | **works** `floor2/f10-edit-free-button` | **missing**: Properties *Edit free* says "nothing to freeze" `column2/c10-properties-edit-free` | n/a |
| Move on a sub-element | **works** after conversion (top edge up 500) `wall/w06-move-edge-z-500` | **works** (front top edge up 500) `floor2/f06-move-edge-z-500` | **missing**: Move moved the whole column `column/c06-move-edge-z-500` | **works** (see 4b) |

M7-19.4 covers walls and floors (and, by its leaf, roofs and ceilings, not run
here): the first Push/Pull, Rectangle, Line or Arc click converts and the click
goes on. The conversion is its own undo step (*Set geometry source*, then the
tool's step); *Cancel* undoes both. Columns, beams, foundations, stairs and
railings wait for M7-24.3. Family instances wait for M7-24.15–.17.

## 4b: sub-element editing (§2), on the Form and on converted walls / floors

| Check | Result | Evidence |
|---|---|---|
| Pre-highlight vertex / edge / face under the cursor | **partly**: only the snap glyph and the status label (*Endpoint*, *On Edge*, *On Face*); the sub-element itself is not highlighted | `extra/x02-hover-vertex`, `extra/x03-hover-edge`, `extra/x04-hover-face` |
| Tab cycles face → edge → vertex | **missing**: Tab does nothing in Select | `form/f05-tab-once`, `form/f05b-tab-twice`, `wall/w06b-tab` |
| Click selects | **works** (selected face drawn brighter) | `form/f06-click-face` |
| Shift+click adds / removes | **works** | `form/f07-shift-click-adds` |
| Ctrl+click adds | **missing**: Ctrl+click replaces the sub-selection | `extra/x08-ctrl-click` |
| Drag-box (window / crossing) in editing | **missing**: nothing is selected | `form/f09-box-select` |
| Ctrl+A selects all of the element | **missing**: selects the element, no sub-elements | `form/f10-cmd-a` |
| Double-click a face selects it and its edges | **missing** | `form/f11-double-click-face` |
| Triple-click selects connected | **missing** | `form/f11b-triple-click-face` |
| Move a face (`move_geometry`) | **works**: top face up 500 | `form/f16-move-top-face-500` |
| Move an edge | **works** | `form/f15a-move-edge-ghost`, `form/f15-move-edge-500` |
| Move a vertex | **partly**: ghost works; commit refused "this move would bend a face; move whole faces or edges in their plane" (no auto-fold, §6) | `form/f13-move-vertex-z-lock-ghost`, `form/f14-move-vertex-500`, `floor2/f11-move-vertex-z-300` |
| Arrow locks → ← ↑ (X / Y / Z) | **works**: ↑ shows *On Blue Axis*; → and ← share the code (`app.rs` arrow-key loop) | `form/f13-move-vertex-z-lock-ghost` |
| ↓ locks parallel to the hovered edge | **works**: magenta *Parallel to Edge* | `form/f17-arrow-down-edge-lock` |
| Shift with the magenta inference locks it | not run | — |
| Rotate on a sub-selection | **missing**: Rotate runs the element rotate ("Click a reference direction") | `form/f18-rotate-face-selected` |
| Scale on a sub-selection | **missing**: Scale runs the element scale | `form/f19-scale-face-selected` |
| Delete erases selected edges / faces | not run; code: `delete_selection` runs `erase_edges` / `erase_faces` | — |

## 4c: shape handles move faces, Push/Pull extrudes (§3)

| Check | Result | Evidence |
|---|---|---|
| A shape handle on every planar face along its normal | **missing**: a selected Form shows the six bounding-box triangles (`GripKind::FormFace`) only | `form/f34-form-selected-handles` |
| Dragging a handle moves the face (`move_geometry`) | **missing**: dragging the top grip runs *Scale* on the Form (today's FormFace behaviour) | `form2/f35-handle-drag-top` |
| Moving a face along its normal is possible | **works** through Move on a face (the command M7-24.8 needs exists) | `form/f16-move-top-face-500` |
| Push/Pull extrudes a new volume | **works** | `form/f22-push-pull-typed-500` |
| Ctrl: new starting face | **missing**: the top face moves, no edge stays at the old height | `form/f24-push-pull-ctrl` |
| Double-click repeats the last distance | **missing in use**: Push/Pull returns to Modify after each commit; after picking it again a double-click starts a new push at 0 mm, although the hint promises the repeat | `form/f22-push-pull-typed-500`, `form2/f23-double-click-repeat-tool-active` |
| Wall / floor / column grips | their own grips only (wall ends, floor vertices / edges, column), no shape handles | `wall/w02-selected-grips`, `floor/f02-selected-grips`, `column/c02-selected-grips` |

## 4d: drags commit on release (§4)

| Check | Result | Evidence |
|---|---|---|
| Push/Pull by press, drag, release | **missing**: no ghost, no commit, the tool waits for a click (Form, wall, floor) | `form/f20-push-pull-drag-released`, `form/f20b-after-release-move`, `form2/f20c-push-pull-long-drag`, `wall/w04-push-pull-drag`, `floor/f04-push-pull-drag` |
| Grip drags commit on release | **works** (existing: `set_wall`, `set_floor`, FormFace *Scale*) | `form2/f35-handle-drag-top` |
| Move / Rotate / Scale by drag | **missing**: click-move-click only | `wall/w07-move-element-ghost` |
| Click-move-click Push/Pull | **works** (ghost, then typed 500) | `form/f21-push-pull-ghost`, `form/f22-push-pull-typed-500` |
| Typing while held, Esc while held | **not testable**: the drag is ignored, and the UI driver (ADR 0023) has no press / hold / release step | — |
| A typed value amends the last commit | not run | — |

## 4a: draw on a face splits it (§5); §6 non-planar results

| Check | Result | Evidence |
|---|---|---|
| Line edge to edge splits a face | **works**: Form, wall, floor; the new piece is selectable | `form2/f25-line-edge-to-edge-top`, `form2/f25b-line-piece-selected`, `wall/w09-line-on-face`, `floor2/f09-line-on-face` |
| Arc edge to edge splits a face | **works**: Form, wall, floor; each piece is selectable | `form/f27-arc-front-face`, `form/f28-arc-piece-selected`, `wall/w08-arc-on-face`, `floor2/f08-arc-on-face` |
| Arc stays one curve edge | **missing**: the tool sends `imprint_face` a polyline (`draw_plane::arc_points`), so the arc becomes many straight edges; it looks smooth only because the segments are short. Arc imprint in core-geometry is needed (M7-24.6) | `extra/x28-arc-hover`, `form/f28b-arc-edge-click` |
| Rectangle inside a face makes an inner face; Push/Pull it | **works** | `form/f29-rect-top-face`, `form/f30-push-pull-inner-piece` |
| Circle inside a face | **works** | `form/f31-circle-top-face` |
| Polygon inside a face | **works** as a free polygon by points | `form2/f32-polygon-top-face` |
| Offset a face | **works** | `form/f33-offset-top-face` |
| Bent face auto-folds into soft triangles | **missing**: refused with a hint (see vertex move) | `form/f13-move-vertex-z-lock-ghost` |

## 4e: SketchUp tool rows (§8)

Tool presence is read from the registry (`ui/registry.rs` tool entries) and
checked with type-to-search (`gaps/g-<word>`). The search popup is still fading
in when the screenshot is taken, so the registry list is the firm evidence.

| SketchUp tool | Ferro today | Result | Evidence / note |
|---|---|---|---|
| Select (Ctrl / Shift / Ctrl+Shift, triple-click) | Select | **partly** | 4b: click and Shift work; Ctrl, box, Ctrl+A, double- and triple-click, Tab missing |
| Line | Line | **works** on faces | §5 |
| Freehand | — | **missing** | `gaps/g-freehand` |
| Arc, 2-Point Arc, 3-Point Arc, Pie | Arc | **partly**: one method (start, end, bulge); Tab does nothing; not one curve edge | `form/f26-arc-tab` |
| Rectangle, Rotated Rectangle | Rectangle | **partly**: axis rectangle works; no Rotated Rectangle (Tab does nothing) | `form/f29a-rect-tab`, `gaps/g-rotated` |
| Circle, Polygon | Circle, Polygon | **partly**: circle centre + radius works; no segment count (`12s`: the tool sends `segments: None`); Polygon is a free polygon by points, no N-sided inscribed / circumscribed | `form/f31a-circle-tab`, `form2/f32a-polygon-tab` |
| Push/Pull | Push/Pull | **partly**: click-move-click and typed value work; drag, Ctrl new face, double-click repeat missing | 4c, 4d |
| Follow Me | — | **missing** | `gaps/g-follow` |
| Offset | Offset | **works** on faces; on edges not run | `form/f33-offset-top-face` |
| Move (Ctrl copy, arrow locks, Alt auto-fold) | Move | **partly**: faces / edges, arrow and edge locks work; Ctrl copy is in the hint; auto-fold missing | 4b |
| Rotate | Rotate | **partly**: elements only, no sub-elements | `form/f18-rotate-face-selected` |
| Scale (grips, Ctrl centre, Shift uniform) | Scale, FormFace grips | **partly**: elements and Form box grips; no sub-elements | `form/f19-scale-face-selected`, `form2/f35-handle-drag-top` |
| Flip Along | Mirror | **missing**: Mirror by an axis edge or two points; no red / green / blue entry | `gaps/g-flip` |
| Tape Measure (guides, rescale) | Tape | **partly**: measures only; no guide lines / points, no rescale (M6-1 open) | `gaps/g-guide` |
| Protractor | — | **missing** | `gaps/g-protractor` |
| Dimension, Text, 3D Text | Dimension, Text Note | **partly**: 3D Text missing | `gaps/g-3dtext` |
| Axes | — | **missing** | `gaps/g-axes` |
| Section Plane | Section | **works** (not re-run; ADR says ok) | — |
| Eraser (Shift hide, Ctrl soften) | Eraser | **partly**: deletes elements ("Click an element to delete it"); no hide / soften | `gaps/g-soften` |
| Paint Bucket (Alt sample, Ctrl connected, Shift all) | Paint | **partly**: paints an element with the current material; no modifiers | — |
| Solid tools: Outer Shell, Intersect, Union, Subtract, Trim, Split | Unite, Subtract, Intersect | **partly**: Outer Shell, Trim, Split missing | `gaps/g-shell` |
| Intersect Faces | — | **missing** | — |
| Orbit, Pan, Zoom, Zoom Window, Zoom Extents, Previous | partial | **partly**: Zoom Window, Previous missing | `gaps/g-zoomwindow`, `gaps/g-previous` |
| Position Camera, Walk, Look Around | — | **missing** (typing `walk` starts Wall by its shortcut) | `gaps/g-walk`, `gaps/g-lookaround` |
| Sandbox tools | — | later (ADR) | — |
| Make Group / Component | Form, families | unchanged (ADR) | — |

Tool Strip as shipped: `gaps/g00-tool-strip` (input for M7-24.9).

## Gaps filed to the coordinator

1. **Wall and floor double-click enter Type editing**, not Element editing (§2
   says one double-click, Element editing). M7-24.4 must change the entry, or the
   ADR must say Type editing is the entry for system families. The column already
   enters Element editing.
2. **Arc imprint is a polyline.** The core-geometry half of M7-24.6 is needed
   (arc imprint keeping one curve edge).
3. **Push/Pull drops back to Modify after each commit**, so the double-click
   repeat in its hint cannot be reached. Belongs to M7-24.5 (keep the tool
   active, as SketchUp).
4. **Ctrl+click replaces the sub-selection.** M7-24.4.
5. **UI driver has no press / hold / release step.** M7-24.5's acceptance
   (typing while held, Esc while held, document unchanged during the drag)
   cannot be scripted. Needs a qa-release leaf (ADR 0023 step), before M7-24.14.
6. **Circle segment count and N-sided Polygon (inscribed / circumscribed)** are
   §8 "verify" rows with no TREE leaf. Proposed: add them to M7-24.10.
7. **Column Properties *Edit free*** answers "nothing to freeze". It should
   either convert (after M7-24.3) or be disabled with the reason.
8. Side findings, other owners: File › Open keeps the running tool (Move stayed
   active on the reopened file); in type-to-search a Space runs the top match,
   so a two-word search starts a command. Both seen while scripting.

## For the gated leaves

- **M7-24.4**: the Form already has click, Shift+click, face / edge Move and the
  arrow / edge locks. Still to do: pre-highlight of the sub-element, Tab, Ctrl,
  box, Ctrl+A, double- and triple-click, sub-element Rotate / Scale, the entry
  (gap 1), and the column (after M7-24.3).
- **M7-24.5**: no drag handling exists in Push/Pull, Move, Rotate or Scale; grips
  already commit on release and can serve as the pattern (lesson e8af9b2).
- **M7-24.6**: Line, Arc, Rectangle, Circle, Polygon and Offset already imprint on
  Forms, walls and floors. Missing: arc as one curve edge (core-geometry), arc
  variants, Freehand.
- **M7-24.7**: confirmed needed: the vertex move is refused.
- **M7-24.8**: `move_geometry` on a face already works through Move; the handles
  are the work.

## Reproduce

```sh
git worktree add --detach ../audit-w5 4f21179 && cd ../audit-w5
cargo build --release -p ferro-app -p ferro-cli
cp "$CARGO_TARGET_DIR/release/ferro" /tmp/ferro-audit   # another worktree may replace it
cp -R <this branch>/docs/tools/freeform-audit qa/ui/audit && cd qa/ui/audit
for f in wall floor column form; do "$CARGO_TARGET_DIR/release/ferro-cli" run $f.json --out $f.fro; done
for g in form_cases form2_cases bim_cases floor2_cases extra_cases gaps; do python3 $g.py; done
for n in form form2 wall floor column floor2 extra column2 gaps; do
  ../../../scripts/ui-run --bin /tmp/ferro-audit --out ../../../ui-out/audit/$n audit_$n.json
  python3 summarize.py ../../../ui-out/audit/$n/log.txt
done
```

The probes are `assert` steps with impossible values (`"?"`, `999`): each one
logs a FAIL line with the real value, which `summarize.py` prints per screenshot.
A run therefore always ends in FAIL; read the table, not the exit code. Step 7
of every run (`click_registry modify` before the first open) fails harmlessly
because the Start screen is showing.

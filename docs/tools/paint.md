# Paint

Purpose: set an element's `Material`. Team: drawing-tools. Shortcut: B, PT.
Status: partial. Code: `ferro-app/src/tools/mod.rs` (`ToolKind::Paint`),
`ui/materials.rs`. Shared mechanics:
[README](README.md#shared-mechanics-every-tool-today).

## Input methods (Tab cycle)
One method. No Tab.

## Click sequence
Pick a material in the Materials panel, then click an element.

## Typed values (VCB)
None.

## Modifiers
None.

## Snaps / inference
Element under the cursor.

## Commands emitted
`set_parameter`, key `keys::MATERIAL` = `ElementRef(material)`.

## Failures surfaced
`ferro.model.invalid_parameter_value`, `parameter_type_mismatch`,
`read_only_parameter`.

## Preview / feedback
None.

## Never / pitfalls
- With no material chosen a click does nothing **silently**: say so in the
  hint / status line.

## Lessons
- Per-face paint needs core work (M6-3); do not store face colours in the app.

## Tests / acceptance
None at tool level.

## Gaps vs free-3D principle
1. Per-face paint (M6-3); Alt sampler; Ctrl fill connected; Shift replace
   all.
2. Texture rendering (M5-4.5).

## Audit 2026-12-01 (M7-24.2)

Run in the app (`m7/wave5` 4f21179); full tables and method in
[freeform-audit](freeform-audit.md). Screenshots under `ui-out/audit/`.

| Check | Result | Screenshot |
|---|---|---|
| Alt sample, Ctrl connected, Shift all | missing: element material only | — |

## Modifiers (M7-24.10)
- Shift+click: the current material on every element that has the clicked
  element's material (one undo step); only the clicked one if it has none.
- Ctrl / Cmd+click: sample the clicked element's material as the current one
  (SketchUp's Alt sampler; Alt is taken by navigation here).
- Ctrl+Shift (connected faces) waits for per-face paint (M6-3).
Test: `gap_tests::paint_shift_replaces_a_material_everywhere_and_ctrl_samples_it`.

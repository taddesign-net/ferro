# Duct

Purpose: draw a run of `MepCurve`s of category `DuctCurves` with its
fittings (Revit *Duct*). Team: drawing-tools. Shortcut: DT. Status: partial.
Code: `ferro-app/src/tools/mep.rs` (`DUCT` methods); Ribbon *Systems ›
HVAC*. It works as the [Pipe](pipe.md) tool; this brief lists only what
differs. Rules: [ADR 0019 §12 and amendment 2](../decisions/0019-mep-connectors-systems-pipes-ducts.md).
Flex Duct (FD) shares this brief: one spline method `flex_duct.points`,
command `create_flex_duct`.

## Input methods (Tab cycle)
`duct.chain`, `duct.points_3d`, `duct.riser`, `duct.from_connector`,
`duct.to_connector`, `duct.pick_lines`, `duct.parallel` (as
[Pipe](pipe.md#input-methods-tab-cycle)).

## Options Bar
Type, System, Size (type default, Ø for a round type, width × height for a
rectangular one), Middle elevation, Slope, Justification, Inherit size,
Inherit elevation.

## Typed values (VCB)
As Pipe, plus `w=` / `h=` and a bare pair `600,300` for a rectangular size;
`d=` makes the size round (the default round duct type is used).

## Commands emitted
`create_duct`; a rectangular section keeps its width axis through risers
(ADR 0019 amendment 1).

## Tests / acceptance
`cargo test -p ferro-app mep_tests` (`typed_sizes_types_and_pairs`,
`cable_tray_conduit_and_duct_runs`, `flex_duct_from_a_duct_end_is_tangent_to_it`).

## Gaps vs free-3D principle
As Pipe; roll of a rectangular section is not in the Options Bar.

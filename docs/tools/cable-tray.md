# Cable Tray

Purpose: draw a run of `MepCurve`s of category `CableTrays` with its
fittings (Revit *Cable Tray*). Team: drawing-tools. Shortcut: CT. Status:
partial. Code: `ferro-app/src/tools/mep.rs` (`CABLE_TRAY` methods); Ribbon
*Systems › Electrical*. It works as the [Pipe](pipe.md) tool; this brief
lists only what differs. Rules: [ADR 0019 §12 and amendment 2](../decisions/0019-mep-connectors-systems-pipes-ducts.md).

## Input methods (Tab cycle)
`cable_tray.chain`, `cable_tray.points_3d`, `cable_tray.riser`,
`cable_tray.from_connector`, `cable_tray.to_connector`,
`cable_tray.pick_lines`, `cable_tray.parallel` (as
[Pipe](pipe.md#connect-into-pick-lines-parallel-runs)).

## Options Bar
Type, Size (width × height), Middle elevation, Justification, Inherit size,
Inherit elevation. No system type and no slope (Revit trays carry neither).

## Typed values (VCB)
`w=`, `h=` or a pair `300,100`, `o=`, `t=`; `s=` is refused.

## Commands emitted
`create_cable_tray`.

## Tests / acceptance
`cargo test -p ferro-app mep_tests` (`cable_tray_conduit_and_duct_runs`,
`slope_down_and_typed_slopes`).

## Gaps vs free-3D principle
As Pipe; tray fittings by shape (ladder, channel) come from the type's
routing preferences only.

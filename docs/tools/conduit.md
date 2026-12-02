# Conduit

Purpose: draw a run of `MepCurve`s of category `Conduits` with its bends
(Revit *Conduit*). Team: drawing-tools. Shortcut: CN. Status: partial.
Code: `ferro-app/src/tools/mep.rs` (`CONDUIT` methods); Ribbon *Systems ›
Electrical*. It works as the [Pipe](pipe.md) tool; this brief lists only
what differs. Rules: [ADR 0019 §12 and amendment 2](../decisions/0019-mep-connectors-systems-pipes-ducts.md).

## Input methods (Tab cycle)
`conduit.chain`, `conduit.points_3d`, `conduit.riser`,
`conduit.from_connector`, `conduit.to_connector`, `conduit.pick_lines`,
`conduit.parallel` (*Parallel Conduits*; as
[Pipe](pipe.md#connect-into-pick-lines-parallel-runs)).

## Options Bar
Type, Size (type default or Ø), Middle elevation, Justification, Inherit
size, Inherit elevation. No system type and no slope.

## Typed values (VCB)
`d=`, `o=`, `t=`; `s=` is refused.

## Commands emitted
`create_conduit`.

## Tests / acceptance
`cargo test -p ferro-app mep_tests` (`cable_tray_conduit_and_duct_runs`,
`connector_picks_ignore_other_domains_and_typed_points_are_plain`).

## Gaps vs free-3D principle
As Pipe.

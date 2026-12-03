# Pipe

Purpose: draw a run of `MepCurve`s of category `PipeCurves` with its
fittings (Revit *Pipe*). Team: drawing-tools. Shortcut: PI. Status: partial.
Code: `ferro-app/src/tools/mep.rs` (`PIPE` methods, routing rules, typed
fields), engine in `tools/method.rs`, connector snapping in
`ferro_snap::connector`; Ribbon *Systems › Plumbing & Piping*. Shared
mechanics: [README](README.md#shared-mechanics-every-tool-today). Rules:
[ADR 0019 §12 and amendment 2](../decisions/0019-mep-connectors-systems-pipes-ducts.md).
Flex Pipe (FP) shares this brief: one spline method `flex_pipe.points`,
command `create_flex_pipe`, tangent to the connectors it starts or ends on.

## Input methods (Tab cycle)
`pipe.chain` (plan at the middle elevation, Revit), `pipe.points_3d` (every
pick keeps its height), `pipe.riser` (a foot, then the top by a click,
`o=` or a length), `pipe.from_connector` (the first pick must be an open `+`
connector), `pipe.to_connector` (*Connect into*: a `+` connector or a curve,
then the `+` connector or curve to end on), `pipe.pick_lines` (straight
edges or model lines, multi-pick, then finish), `pipe.parallel` (*Parallel
Pipes*: a run, then its side).

## Connect into, Pick lines, Parallel runs
- Connect into: the run goes across at the start's height, then up or down
  onto the target; a family connector at either end is left along its axis
  as far as the other end (the stub at least). It ends in one `create_pipe`
  with `start` and `end`; a curve body is split with a tee met square.
  Tab cycles the methods, so the route has no flip key (ADR 0019 §12 says
  "Tab flips"; to settle with coordinator).
- Pick lines: each chain of picked segments that touch end to end (in any
  order) is one `create_pipe` at the segments' height; arcs are refused
  ("draw along an arc with Flex").
- Parallel runs: the first pick takes the run through the picked pipe (the
  pipes joined end to end through elbows or couplings; a tee stops it).
  The second pick sets the side and the spacing (its distance across the
  picked leg; in plan for a riser), or type the spacing (across the leg,
  on the cursor's side); `*n` typed first makes n copies (at most 100), one
  `create_pipe` each in one undo step. Corners are mitred; both ends of a
  riser take the mitre of the horizontal legs before and after it, so it
  stays plumb (a riser at a run's end moves with the leg next to it). The
  copies keep the run's type, size, system type, justification and roll,
  and connect to nothing.

## Edit grips (selected pipe)
A selected straight pipe shows a square grip at each end and a `+` 24 points
beyond each open end (ADR 0019 §12.4; also ducts, cable trays, conduits).
Dragging an end grip moves that end (snaps; one `set_pipe`, connected
fittings follow): a riser's end along the riser, so it gets longer or
shorter and stays plumb; any other end in plan, its height keeping the
pipe's slope (a level pipe stays level). A drag that would leave the pipe
shorter than `SHORT_CURVE_TOL`, or pull a riser end through its foot,
changes nothing. Clicking or dragging a
`+` starts Pipe on `pipe.from_connector` with that end picked: click on
and finish as usual. Grips live in `ui/handles.rs` (`GripKind::MepEnd`,
`MepPlus`); the commands come from `tools/mep.rs` (`end_moved`,
`from_open_end`).

## Click sequence
Click the points of the run; finish with Enter, the ✓, a double-click or
FE (the Finish code, from the edit-UX wave); Esc cancels the run and ends
the command, never finishes it. After a finish the tool stays for the next
run (Revit). One run is one `create_pipe`, one undo step with
all its curves and fittings.

## Options Bar
Type, System, Size (type default or Ø), Middle elevation, Slope (Off / Up /
Down and %), Justification (horizontal, vertical), Inherit size, Inherit
elevation.

## Typed values (VCB)
Points as in ADR 0012 §5, plus `d=` diameter, `o=` middle elevation (mid-run
it adds a riser at the last pick), `s=` slope (`1%`, `1:100`, `0.5°`; a
negative value slopes up, `0` turns it off), `t=` type by name. Typed fields
change the Options Bar values. A field name typed during a command goes to
the value box, not type-to-search.

## Snaps / inference
Open connectors of the piping domain show a `+`; within 12 px the cursor
snaps to one (ringed, "Connector"), unless Shift or an arrow locks a
direction. Hovering a pipe picks the nearest point of its centre line: a
run ending there splits it with a tee; a run starting there branches.
In `pipe.chain` the work plane is the last pick's height while *Inherit
elevation* is on, else the level plus the middle elevation; a vertical axis
inference never pins the cursor to the last pick.

## Routing rules (tool side)
- A run leaving or entering a family connector (fitting, equipment,
  fixture) goes along the connector's axis first (at least 1.5 × the size,
  150 mm minimum), then turns.
- In plan, a pipe body at another height is reached by a vertical drop.
- Collinear picks merge into one curve; a pick that turns the run back on
  itself is refused, as is a segment shorter than `SHORT_CURVE_TOL`.

## Commands emitted
`create_pipe` (`points`, `size`, `type`, `system_type`, `slope`,
`slope_direction`, justification, `start` / `end` connector references).
Fittings come from the command (ADR 0019 §7.5), so preview = execute.

## Failures surfaced
Preview refusals in red: Start on an open + connector, The run turns back
on itself, Too short, Move up or down (riser); command failures such as
`ferro.mep.cannot_connect`, `ferro.mep.curve_too_short`; warnings
`ferro.mep.no_fitting`, `ferro.mep.size_rounded`.

## Preview / feedback
The run's command on a copy each frame: curves and fittings as they will be
committed; `+` glyphs on open connectors.

## Never / pitfalls
- Never place fittings from the tool: the command resolves every node.
- Never connect a family connector off its axis; the approach rule exists
  because `connect` refuses it.

## Lessons
- M7-14.14: on a level work plane a Blue-axis inference from the last pick
  projected onto that pick, so a click below a riser was dropped. Axis snaps
  along the plane's normal are now ignored when the plane projects. Test:
  `typing_o_mid_run_adds_a_riser`.

## Tests / acceptance
`cargo test -p ferro-app mep_tests`; `cargo test -p ferro-snap connector`;
`cargo test -p ferro-app ux_pipe_tool_riser_finish_and_connector -- --ignored`;
`cargo test -p ferro-app ux_parallel_pipes_and_connect_into -- --ignored`
(`*3`, `300` → three copies in one step; Connect into → `start` and `end`);
`qa/ui/mep_parallel_connect.json` (the same on screen, with screenshots);
`cargo test -p ferro-app ux_pipe_end_grip_and_plus_glyph -- --ignored`;
`qa/ui/mep_grips.json` (end grip drag, `+` click, run drawn on).

## Gaps vs free-3D principle
Accessory snap-into-curve (§12.3, blocked on `place_family_instance`
`connect`, M7-14.8); the `+` / `−` glyphs that turn an elbow into a tee and back
(§12.4: needs a core command, none yet); the ghost of `*n` parallel runs shows the first copy
only (method previews show their first command; the commit makes all); a sloped run ending on a connector keeps its slope and may
be refused.

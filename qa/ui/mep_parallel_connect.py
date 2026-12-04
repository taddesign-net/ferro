import json, sys
# Generates qa/ui/mep_parallel_connect.json (M7-14.14.4, ADR 0019 §12
# methods 4 and 6):
#   python3 qa/ui/mep_parallel_connect.py qa/ui/mep_parallel_connect.json
# An L pipe run and a short riser. Parallel Pipes: *3, click the run, the
# cursor on the inside of the L, type 300: three copies in one step.
# Connect into: the run's open start, then the riser's top: one pipe.
# Counts: 16 at the start, +6 pipes +3 elbows, then +2 pipes +2 elbows.
PIPE, SIDE, START, TOP = [780, 489], [800, 430], [653, 458], [479, 578]
def W(n=8): return {"do": "wait_frames", "n": n}
def pipe(pts): return {"do": "run_command", "command": {"command": "create_pipe", "points": pts, "size": {"diameter": 100}}}
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     pipe([[0, 0, 2700], [4000, 0, 2700], [4000, 3000, 2700]]),
     pipe([[-2000, -2000, 0], [-2000, -2000, 1000]]), {"do": "wait_idle"},
     {"do": "key", "name": "Escape"}, W(2),
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(12),
     {"do": "screenshot", "name": "00-setup"}, {"do": "assert", "element_count": 16}]
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S += [{"do": "click_registry", "id": "tab:systems"}, W(4), {"do": "click_registry", "id": "pipe"}, W(6),
      {"do": "assert", "tool_active": "pipe"}]
S += [{"do": "key", "name": "Tab"}, W(3)] * 6
S += [{"do": "text", "text": "*3\n"}, W(4), {"do": "move", "at": PIPE}, W(6), {"do": "click", "at": PIPE}, W(10),
      {"do": "move", "at": SIDE}, W(8)] + shot("01-parallel-ghost")
S += [{"do": "text", "text": "300\n"}, {"do": "wait_idle"}] + shot("02-three-parallel-copies") + [{"do": "assert", "element_count": 25, "undo_label": "Pipe", "tool_active": "pipe"}]
S += [{"do": "key", "name": "Tab"}, W(3)] * 5
S += [{"do": "move", "at": START}, W(8), {"do": "click", "at": START}, W(10), {"do": "move", "at": TOP}, W(8)] + shot("03-connect-into-ghost")
S += [{"do": "click", "at": TOP}, {"do": "wait_idle"}] + shot("04-connected-into-the-riser") + [{"do": "assert", "element_count": 29, "undo_label": "Pipe"}]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

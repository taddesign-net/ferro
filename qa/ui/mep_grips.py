import json, sys
# Generates qa/ui/mep_grips.json (M7-14.14.4, ADR 0019 §12.4):
#   python3 qa/ui/mep_grips.py qa/ui/mep_grips.json
# An L pipe run. Click the first pipe: end grips and a + on its open start.
# Drag the start grip (set_pipe, the elbow stays); click the + beyond it:
# Pipe on From connector, one more click and Enter draw on (create_pipe).
LEG, START, DROP, PLUS, NEXT = [780, 489], [653, 458], [560, 430], [536, 429], [520, 520]
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_pipe", "points": [[0, 0, 2700], [4000, 0, 2700], [4000, 3000, 2700]], "size": {"diameter": 100}}},
     {"do": "run_command", "command": {"command": "create_pipe", "points": [[-2000, -2000, 0], [-2000, -2000, 1000]], "size": {"diameter": 100}}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(12),
     {"do": "click", "at": LEG}, W(10), {"do": "assert", "selection_count": 1}] + shot("01-pipe-grips-and-plus")
S += [{"do": "drag", "from": START, "to": DROP}, {"do": "wait_idle"}] + shot("02-start-dragged")
S += [{"do": "assert", "undo_label": "Set pipe", "element_count": 16}]
S += [{"do": "move", "at": PLUS}, W(6)] + shot("02b-plus-hover") + [{"do": "click", "at": PLUS}, W(10), {"do": "assert", "tool_active": "pipe"},
      {"do": "move", "at": NEXT}, W(8)] + shot("03-plus-draws-on")
S += [{"do": "click", "at": NEXT}, W(10), {"do": "key", "name": "Enter"}, {"do": "wait_idle"}] + shot("04-run-from-the-open-end")
S += [{"do": "assert", "undo_label": "Pipe", "element_count": 18}]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

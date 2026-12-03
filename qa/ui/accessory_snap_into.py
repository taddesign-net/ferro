import json, sys
# Generates qa/ui/accessory_snap_into.json (M7-14.14.4.3, ADR 0019 §12.3):
#   python3 qa/ui/accessory_snap_into.py qa/ui/accessory_snap_into.json
# A 6 m DN 50 pipe 1 m up and an inline valve (the packaged union as a
# pipe accessory, connectors 300 mm apart). Component, click the pipe: the
# valve sits on the axis and the pipe splits in two, one undo step.
U = json.load(open("library/standard/mep/pipe/union.ffa"))
f = U["family"]
f.update({"host": "level", "category": "pipe_accessories", "name": "Valve", "uid": "01934d2c-0000-7000-8000-0000000a1b2c"})
f["mep"].pop("part_type", None)
f["mep"]["connectors"][0]["origin"] = [-150.0, 0.0, 0.0]
f["mep"]["connectors"][1]["origin"] = [150.0, 0.0, 0.0]
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "load_family", "family": U}},
     {"do": "run_command", "command": {"command": "create_pipe", "points": [[0, 0, 1000], [6000, 0, 1000]], "size": {"diameter": 50}}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2), {"do": "assert", "element_count": 5}] + shot("00-pipe")
S += [{"do": "click_registry", "id": "tab:architecture"}, W(4), {"do": "click_registry", "id": "components"}, W(4),
      {"do": "click_registry", "id": "family_place"}, W(6), {"do": "assert", "tool_active": "family_place"}]
S += [{"do": "move", "at": [727, 549]}, W(6)] + shot("01-hover") + [
      {"do": "click", "at": [727, 549]}, {"do": "wait_idle"},
      {"do": "assert", "undo_label": "Component"}, {"do": "assert", "element_count": 7}] + shot("02-valve-split")
S += [{"do": "key", "name": "Escape"}, W(4), {"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

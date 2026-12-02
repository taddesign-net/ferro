# Generates qa/ui/sub_element_wall.json (M7-24.4, ADR 0030 §2):
#   python3 qa/ui/sub_element_wall.py qa/ui/sub_element_wall.json
import json, sys
FACE, CORNER, EDGE = [685, 525], [955, 437], [713, 370]
def W(n=6): return {"do": "wait_frames", "n": n}
def setup():
    return [{"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
            {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
            {"do": "run_command", "command": {"command": "create_wall", "start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 5000, "y": 0, "z": 0}}},
            {"do": "select", "category": ""}, {"do": "pinch", "factor": 2.6, "at": [686, 525]}, {"do": "wait_idle"},
            {"do": "double_click", "at": FACE}, {"do": "wait_idle"}, W(30),
            {"do": "assert", "edit_state": "element"}]
def shot(n, **a): return [W(4), {"do": "screenshot", "name": n}] + ([dict({"do": "assert"}, **a)] if a else [])
def mv(p): return [{"do": "move", "at": p}, W(6)]
S = [{"do": "resize", "size": [1400, 900]}]
S += setup() + mv(CORNER) + shot("01-element-editing-hover-face", tool_active="modify")
S += [{"do": "key", "name": "Tab"}, W(4)] + shot("02-tab-edge")
S += [{"do": "key", "name": "Tab"}, W(4)] + shot("03-tab-corner")
S += [{"do": "click", "at": CORNER}, W(30)] + shot("04-corner-picked")
S += [{"do": "click_registry", "id": "move"}, W(30), {"do": "click", "at": CORNER}, W(10),
      {"do": "key", "name": "ArrowUp"}] + mv([972, 300]) + shot("05-corner-up-ghost", edit_state="form", undo_label="Set geometry source")
S += [{"do": "text", "text": "500\n"}, {"do": "wait_idle"}] + shot("06-corner-refused-until-fold", undo_label="Set geometry source")
S += setup() + mv(EDGE) + shot("07-hover-top-edge")
S += [{"do": "click", "at": EDGE}, W(30), {"do": "click_registry", "id": "move"}, W(30), {"do": "click", "at": EDGE}, W(10),
      {"do": "key", "name": "ArrowUp"}] + mv([713, 250]) + [{"do": "text", "text": "500\n"}, {"do": "wait_idle"}] + shot("08-top-edge-up-500", undo_label="Move", edit_state="form")
S += setup() + [{"do": "drag", "from": [400, 280], "to": [1010, 760]}, {"do": "wait_idle"}] + shot("09-box-select-in-editing", edit_state="element")
S += setup() + [{"do": "click_registry", "id": "edit:type"}, {"do": "wait_idle"}] + shot("10-edit-type", edit_state="type")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

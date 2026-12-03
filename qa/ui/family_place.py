import json, sys
# Generates qa/ui/family_place.json (M7-7.3.13.1, ADR 0013 §12):
#   python3 qa/ui/family_place.py qa/ui/family_place.json
# A wall and the Basic Door loaded. Architecture › Component › Component:
# click the wall: one place_family_instance (900 × 2100). Type 1200, Enter,
# click again: the 1200 × 2100 type is created and placed in one step.
# Tab, Tab: Array; 900 *2, click two points on the wall: 2 doors in one step.
# The tool stays armed; Esc leaves.
DOOR = json.load(open("library/standard/doors/basic_door.ffa"))
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_wall", "start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000}},
     {"do": "run_command", "command": {"command": "load_family", "family": DOOR}}, {"do": "wait_idle"},
     {"do": "key", "name": "Escape"}, W(2)]
S += [{"do": "click_registry", "id": "tab:architecture"}, W(4), {"do": "click_registry", "id": "components"}, W(4), {"do": "click_registry", "id": "family_place"}, W(6),
      {"do": "assert", "tool_active": "family_place"}]
S += [{"do": "move", "at": [700, 540]}, W(4), {"do": "click", "at": [700, 540]}, {"do": "wait_idle"}, {"do": "assert", "undo_label": "Component"},
      {"do": "assert", "tool_active": "family_place"}] + shot("01-door-900")
S += [{"do": "text", "text": "1200"}, {"do": "key", "name": "Enter"}, W(4),
      {"do": "move", "at": [640, 565]}, W(4), {"do": "click", "at": [640, 565]}, {"do": "wait_idle"}, {"do": "assert", "undo_label": "Create family type"},
      {"do": "assert", "tool_active": "family_place"}] + shot("02-door-1200")
S += [{"do": "key", "name": "Tab"}, W(2), {"do": "key", "name": "Tab"}, W(4),
      {"do": "text", "text": "900 *2"}, {"do": "key", "name": "Enter"}, W(4),
      {"do": "click", "at": [765, 562]}, W(4), {"do": "move", "at": [815, 580]}, W(4), {"do": "click", "at": [815, 580]}, {"do": "wait_idle"},
      {"do": "assert", "undo_label": "Component"}] + shot("03-array-2")
S += [{"do": "key", "name": "Escape"}, W(4), {"do": "assert", "tool_active": "modify"}, {"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

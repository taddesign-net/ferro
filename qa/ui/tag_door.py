import json, sys
# Generates qa/ui/tag_door.json (M7-7.13.8.3, ADR 0016 §6):
#   python3 qa/ui/tag_door.py qa/ui/tag_door.json
# A wall with a door. Tag (TG): click the door, one create_annotation_tag
# showing its mark (D01); Tab: with a leader, the door, then the head.
CAL = len(sys.argv) > 2
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_wall", "start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000}},
     {"do": "run_command", "command": {"command": "create_opening", "wall": 3, "kind": "door", "position": 3000}},
     {"do": "run_command", "command": {"command": "set_parameter", "element": 5, "key": "ferro.common.mark", "value": {"type": "text", "value": "D01"}}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2)] + shot("00-door")
if not CAL:
    DOOR, HEAD = [718, 540], [560, 700]
    START = [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "tags"}, W(6),
             {"do": "assert", "tool_active": "annotation_tag"}]
    S += START + [{"do": "click", "at": DOOR}, {"do": "wait_idle"}, {"do": "assert", "undo_label": "Tag by Category"}] + shot("01-tag-on-door")
    S += START + [{"do": "key", "name": "Tab"}, W(4), {"do": "click", "at": DOOR}, W(4), {"do": "click", "at": HEAD}, {"do": "wait_idle"},
                  {"do": "assert", "undo_label": "Tag by Category"}] + shot("02-tag-with-leader")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

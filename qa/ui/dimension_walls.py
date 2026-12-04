import json, sys
# Generates qa/ui/dimension_walls.json (M7-7.13.8.2, ADR 0016 §5):
#   python3 qa/ui/dimension_walls.py qa/ui/dimension_walls.json
# Two parallel walls 4 m apart. Dimension (Pick walls and openings): click
# a face of each, then off them where the line goes, Enter: one linear
# create_dimension between the two near faces (4000). Moving the far
# wall 500 mm updates it (4500).
CAL = len(sys.argv) > 2
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
WALL = lambda y: {"do": "run_command", "command": {"command": "create_wall", "start": [0, y, 0], "end": [6000, y, 0], "height": 3000}}
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"}, WALL(0), WALL(4000), {"do": "wait_idle"},
     {"do": "key", "name": "Escape"}, W(2)] + shot("00-walls")
if not CAL:
    A, B, PLACE = [720, 530], [870, 450], [1010, 640]
    S += [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "dimensions"}, W(6),
          {"do": "assert", "tool_active": "dimension"},
          {"do": "click", "at": A}, W(4), {"do": "click", "at": B}, W(4), {"do": "move", "at": PLACE}, W(6)] + shot("01-ghost")
    S += [{"do": "click", "at": PLACE}, W(4), {"do": "key", "name": "Enter"}, {"do": "wait_idle"},
          {"do": "assert", "undo_label": "Dimension"}, {"do": "assert", "annotation_text": "4000 mm"}] + shot("02-dimension-4000")
    S += [{"do": "key", "name": "Escape"}, W(2),
          {"do": "run_command", "command": {"command": "move_elements", "elements": [4], "vector": [0, 500, 0]}}, {"do": "wait_idle"},
          {"do": "assert", "annotation_text": "4500 mm"}] + shot("03-wall-moved-4500")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

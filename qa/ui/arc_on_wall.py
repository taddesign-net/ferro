# Generates qa/ui/arc_on_wall.json (M7-24.6.2, ADR 0030 §5, owner item 4a):
#   python3 qa/ui/arc_on_wall.py qa/ui/arc_on_wall.json
import json, sys
FACE, START, END, BULGE, LEFT = [685, 525], [640, 356], [760, 688], [610, 540], [520, 470]
def W(n=8): return {"do": "wait_frames", "n": n}
def setup():
    return [{"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
            {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
            {"do": "run_command", "command": {"command": "create_wall", "start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 5000, "y": 0, "z": 0}}},
            {"do": "select", "category": ""}, {"do": "pinch", "factor": 2.6, "at": [686, 525]}, {"do": "wait_idle"},
            {"do": "double_click", "at": FACE}, {"do": "wait_idle"}, W(30), {"do": "assert", "edit_state": "element"}]
def clk(p): return [{"do": "move", "at": p}, W(6), {"do": "click", "at": p}, W(20)]
def shot(n, **a): return [W(6), {"do": "screenshot", "name": n}] + ([dict({"do": "assert"}, **a)] if a else [])
S = [{"do": "resize", "size": [1400, 900]}]
S += setup() + [{"do": "click_registry", "id": "arc"}, W(20)] + clk(START) + clk(END) + [{"do": "move", "at": BULGE}, W(8)]
S += shot("01-arc-ghost", edit_state="form", undo_label="Set geometry source")
S += clk(BULGE) + shot("02-arc-splits-wall-face", undo_label="Arc", tool_active="arc")
S += [{"do": "key", "name": "Escape"}, W(6), {"do": "move", "at": [597, 457]}, W(8)] + shot("03-hover-arc-one-edge")
S += [{"do": "click", "at": [597, 457]}, W(20), {"do": "move", "at": [900, 300]}, W(8)] + shot("03b-arc-selected-whole")
S += [{"do": "click_registry", "id": "push_pull"}, W(20)] + clk(LEFT) + [{"do": "move", "at": [500, 520]}, W(6), {"do": "text", "text": "300\n"}, {"do": "wait_idle"}]
S += shot("04-push-pull-left-half-300", undo_label="Push/Pull")
# Finish the edit so the saved model holds the arc (its CurveEdge).
S += [{"do": "key", "name": "Escape"}, W(6), {"do": "click_registry", "id": "edit:finish"}, {"do": "wait_idle"}] + shot("04b-finished", edit_state="none")
S += setup() + [{"do": "click_registry", "id": "arc"}, W(10), {"do": "key", "name": "Tab"}, W(4), {"do": "key", "name": "Tab"}, W(4)] + shot("05-arc-tab-pie", tool_active="arc")
S += clk([700, 520]) + clk([800, 540]) + clk([700, 430]) + shot("06-pie-on-wall", undo_label="Arc")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

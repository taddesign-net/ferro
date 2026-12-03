# Generates qa/ui/tool_gaps.json (M7-24.10, ADR 0030 §8):
#   python3 qa/ui/tool_gaps.py qa/ui/tool_gaps.json [probe]
import json, sys
PROBE = len(sys.argv) > 2 and sys.argv[2] == "probe"
TOP, TL_EDGE, BR_EDGE = [675, 470], [647, 490], [709, 451]
CORNER_F, CORNER_R = [700, 500], [758, 462]
def W(n=8): return {"do": "wait_frames", "n": n}
def setup():
    return [{"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
            {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
            {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0}, "width": 3000, "depth": 3000, "height": 2000}},
            {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 5000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 3000}},
            {"do": "run_command", "command": {"command": "set_project_name", "name": "Gaps"}},
            {"do": "select", "category": ""}, {"do": "wait_idle"}]
# Tool Strip flyouts (ADR 0030 §7): a member is picked from its head's list.
FLY = {"circle": "shapes", "polygon": "shapes", "protractor": "construction", "flip_red": "flip_along"}
def reg(i):
    if i in FLY:
        return [{"do": "click_registry", "id": FLY[i] + ":arrow"}, W(20), {"do": "click_registry", "id": "tool_strip:" + i}, W(20)]
    return [{"do": "click_registry", "id": i}, W(20)]
def clk(p): return [{"do": "move", "at": p}, W(6), {"do": "click", "at": p}, W(20)]
def mv(p): return [{"do": "move", "at": p}, W(6)]
def shot(n, undo): return [W(6), {"do": "screenshot", "name": n},
                           {"do": "assert", "undo_label": "?" if PROBE else undo}]
S = [{"do": "resize", "size": [1400, 900]}]
import math
ARC = [[int(500 + 80 * math.cos(math.radians(a))), int(730 + 45 * math.sin(math.radians(a)))] for a in range(20, 260, 20)]
S += setup() + reg("freehand") + clk([580, 730]) + sum((mv(p) for p in ARC), []) + clk([515, 686]) + shot("01-freehand-ground", "Freehand")
S += setup() + reg("freehand") + clk(TL_EDGE) + sum((mv(p) for p in [[660, 478], [668, 468], [685, 470], [696, 458]]), []) + clk(BR_EDGE) + shot("02-freehand-splits-top", "Freehand")
S += setup() + reg("rectangle") + [{"do": "key", "name": "Tab"}, W(6)] + clk([420, 700]) + clk([540, 760]) + mv([500, 800]) + shot("03a-rotated-rect-ghost", "Set project name") + clk([500, 800]) + shot("03-rotated-rectangle", "Rectangle")
S += setup() + reg("polygon") + [{"do": "key", "name": "Tab"}, W(6), {"do": "text", "text": "8s\n"}, W(10)] + clk([480, 730]) + clk([550, 730]) + shot("04-regular-octagon", "Polygon")
S += setup() + reg("circle") + [{"do": "text", "text": "12s\n"}, W(10)] + clk([480, 730]) + clk([550, 730]) + shot("05-circle-12-segments", "Circle")
S += setup() + clk(TOP) + shot("06a-box-selected", "Set project name") + reg("flip_red") + shot("06-flip-along-red", "Flip Along Red")
S += setup() + reg("tape") + clk(TL_EDGE) + mv([600, 600]) + clk([600, 600]) + shot("07-tape-guide-line-from-edge", "Tape Measure")
S += setup() + reg("protractor") + clk([480, 730]) + clk([570, 730]) + mv([540, 660]) + shot("08a-protractor-ghost", "Set project name") + clk([540, 660]) + shot("08-protractor-guide", "Protractor")
S += setup() + clk(TOP) + reg("tape") + clk(CORNER_F) + clk(CORNER_R) + [{"do": "text", "text": "6000\n"}, {"do": "wait_idle"}] + shot("09-tape-rescale-x2", "Scale")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

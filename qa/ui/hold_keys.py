# Generates qa/ui/hold_keys.json (the `hold` / `unhold` steps of the UI driver):
#   python3 qa/ui/hold_keys.py qa/ui/hold_keys.json
# Three boxes in a row. Click A; hold Shift; click B and C (Shift adds them);
# unhold; a plain click on A selects A alone. A script that ends with keys
# held fails at its `hold` step.
import json, sys
A, B, C = [540, 500], [635, 525], [740, 555]
def W(n=6): return {"do": "wait_frames", "n": n}
def box(x): return {"do": "run_command", "command": {"command": "create_box", "origin": {"x": x, "y": 0, "z": 0}, "width": 1500, "depth": 1500, "height": 1500}}
def clk(p): return [{"do": "move", "at": p}, W(4), {"do": "click", "at": p}, W(10)]
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     box(-3000), box(0), box(3000), {"do": "select", "category": ""}, {"do": "wait_idle"},
     {"do": "screenshot", "name": "00-three-boxes"}]
S += clk(A) + [{"do": "assert", "selection_count": 1}]
S += [{"do": "hold", "mods": ["shift"]}, W(2)] + clk(B) + clk(C)
S += [{"do": "assert", "selection_count": 3}, {"do": "screenshot", "name": "01-shift-held-three-selected"}]
S += [{"do": "unhold"}, W(2)] + clk(A) + [{"do": "assert", "selection_count": 1}, {"do": "screenshot", "name": "02-unheld-click-one"}]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

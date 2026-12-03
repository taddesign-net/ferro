import json, subprocess, sys
# Generates qa/ui/follow_me.json (M7-24.11.7.2):
#   python3 qa/ui/follow_me.py qa/ui/follow_me.json '{"face":[x,y],"curve":[x,y]}'
# and checks the saved model (the 1 m cube's front face swept along a 2 m + 2 m L curve):
#   python3 qa/ui/follow_me.py --check ui-out/<out>/empty.fro
# Tool Strip › Follow Me. Click the cube's front face (marked), then the L
# model curve: one follow_me sweeps the face along it, mitred at the corner.
P = json.loads(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[1] != "--check" else None
def W(n=6): return {"do": "wait_frames", "n": n}
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}},
     {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_model_curve", "curves": [
         {"start": [500, 0, 500], "end": [500, -2000, 500]}, {"start": [500, -2000, 500], "end": [2500, -2000, 500]}]}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "assert", "element_count": 3}, {"do": "screenshot", "name": "01-cube-and-path"}]
if P:
    S += [{"do": "click_registry", "id": "tool_strip:follow_me"}, W(6),
          {"do": "assert", "tool_active": "follow_me"},
          {"do": "move", "at": P["face"]}, W(4), {"do": "click", "at": P["face"]}, W(6),
          {"do": "move", "at": P["curve"]}, W(8), {"do": "screenshot", "name": "02-face-marked-curve-preview"},
          {"do": "click", "at": P["curve"]}, W(10),
          {"do": "assert", "undo_label": "Follow Me"},
          {"do": "move", "at": [1200, 800]}, W(4),
          {"do": "click_registry", "id": "zoom_extents"}, W(10), {"do": "screenshot", "name": "03-swept"},
          {"do": "key", "name": "Escape"}, W(4)]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
if sys.argv[1] == "--check":
    out = subprocess.run(["cargo", "run", "-q", "-p", "ferro-cli", "--", "call", "get_element", '{"element":2}', "--in", sys.argv[2]], capture_output=True, text=True, check=True).stdout
    r = json.loads(out)["result"]
    print(f"faces {len(r['faces'])}, volume {r['volume_m3']} m3, box {r['bounding_box_mm']}")
    assert abs(r["volume_m3"] - 5.0) < 1e-6, "1 m2 x 4 m centre line + the 1 m3 cube"
    print("check: ok")
else:
    json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

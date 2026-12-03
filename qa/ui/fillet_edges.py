import json, subprocess, sys
# Generates qa/ui/fillet_edges.json (M7-24.11.5.2):
#   python3 qa/ui/fillet_edges.py qa/ui/fillet_edges.json '[[x,y],[x,y]]'
# and checks the saved model (two top edges rounded to 100 mm on a 1 m cube):
#   python3 qa/ui/fillet_edges.py --check ui-out/<out>/empty.fro
# Fillet Edges: click two parallel top edges (both marked), type 100, Enter.
EDGES = json.loads(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[1] != "--check" else None
def W(n=6): return {"do": "wait_frames", "n": n}
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "assert", "element_count": 2}, {"do": "screenshot", "name": "01-cube"}]
if EDGES:
    S += [{"do": "click_registry", "id": "tab:modify"}, W(4),
          {"do": "click_registry", "id": "fillet_edges"}, W(4),
          {"do": "assert", "tool_active": "fillet_edges"}]
    for p in EDGES:
        S += [{"do": "move", "at": p}, W(4), {"do": "click", "at": p}, W(6)]
    S += [{"do": "screenshot", "name": "02-two-edges-marked-prompt-radius"},
          {"do": "text", "text": "100"}, W(4), {"do": "key", "name": "Enter"}, W(10),
          {"do": "assert", "undo_label": "Fillet Edges", "element_count": 2},
          {"do": "move", "at": [1200, 800]}, W(4), {"do": "screenshot", "name": "03-filleted"},
          {"do": "key", "name": "Escape"}, W(4)]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
if sys.argv[1] == "--check":
    out = subprocess.run(["cargo", "run", "-q", "-p", "ferro-cli", "--", "call", "get_element", '{"element":2}', "--in", sys.argv[2]], capture_output=True, text=True, check=True).stdout
    r = json.loads(out)["result"]
    print(f"faces {len(r['faces'])}, volume {r['volume_m3']} m3")
    assert len(r["faces"]) > 6, "the rounds add faces"
    cut = 2 * (1 - 3.141592653589793 / 4) * 0.1 * 0.1 * 1.0
    assert abs(r["volume_m3"] - (1.0 - cut)) < 0.01 * cut + 1e-3, "1 m3 less two quarter rounds of 100 mm (faceted)"
    print("check: ok")
else:
    json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

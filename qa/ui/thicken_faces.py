import json, subprocess, sys
# Generates qa/ui/thicken_faces.json (M7-24.11.6.2):
#   python3 qa/ui/thicken_faces.py qa/ui/thicken_faces.json '{"top":[x,y],"side":[x,y],"top2":[x,y],"in":[x,y]}'
# and checks the saved model (a 1 m cube: top and a side out 200, then the top in 300 by drag):
#   python3 qa/ui/thicken_faces.py --check ui-out/<out>/empty.fro
# Tool Strip › Push/Pull flyout › Thicken Faces. Click the top, Shift+click a
# side (both marked), type 200, Enter. Then click the top and move the
# cursor down inside the cube: the ghost pushes it in; type -300, Enter.
P = json.loads(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[1] != "--check" else None
def W(n=6): return {"do": "wait_frames", "n": n}
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "assert", "element_count": 2}, {"do": "screenshot", "name": "01-cube"}]
if P:
    S += [{"do": "click_registry", "id": "push_pull_tools:arrow"}, W(20),
          {"do": "screenshot", "name": "02-push-pull-flyout"},
          {"do": "click_registry", "id": "tool_strip:thicken_faces"}, W(6),
          {"do": "assert", "tool_active": "thicken_faces"},
          {"do": "move", "at": P["top"]}, W(4), {"do": "click", "at": P["top"]}, W(6),
          {"do": "move", "at": P["side"]}, W(4), {"do": "click", "at": P["side"], "mods": ["shift"]}, W(6),
          {"do": "screenshot", "name": "03-top-and-side-marked"},
          {"do": "text", "text": "200"}, W(4), {"do": "key", "name": "Enter"}, W(10),
          {"do": "assert", "undo_label": "Thicken Faces", "element_count": 2, "tool_active": "thicken_faces"},
          {"do": "move", "at": [1200, 800]}, W(4), {"do": "screenshot", "name": "04-thickened-out"},
          {"do": "move", "at": P["top2"]}, W(4), {"do": "click", "at": P["top2"]}, W(6),
          {"do": "move", "at": P["in"]}, W(6), {"do": "screenshot", "name": "05-dragged-in-ghost"},
          {"do": "text", "text": "-300"}, W(4), {"do": "key", "name": "Enter"}, W(10),
          {"do": "assert", "undo_label": "Thicken Faces"},
          {"do": "move", "at": [1200, 800]}, W(4), {"do": "screenshot", "name": "06-top-in"},
          {"do": "key", "name": "Escape"}, W(4)]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
if sys.argv[1] == "--check":
    out = subprocess.run(["cargo", "run", "-q", "-p", "ferro-cli", "--", "call", "get_element", '{"element":2}', "--in", sys.argv[2]], capture_output=True, text=True, check=True).stdout
    r = json.loads(out)["result"]
    print(f"faces {len(r['faces'])}, volume {r['volume_m3']} m3, box {r['bounding_box_mm']}")
    assert abs(r["volume_m3"] - 1.2 * 1.0 * 0.9) < 1e-9, "1.2 x 1 x (1.2 - 0.3) m"
    print("check: ok")
else:
    json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

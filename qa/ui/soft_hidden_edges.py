import json, sys
# Generates qa/ui/soft_hidden_edges.json (M7-24.12.4, ADR 0030 amendment 4 §4):
#   python3 qa/ui/soft_hidden_edges.py qa/ui/soft_hidden_edges.json
# A 2 × 1 × 1.5 m box; edge 50 (front right, vertical) made soft, edge 53
# (front top) hidden. Shaded and hidden line draw neither; wireframe draws
# the soft edge dashed; editing the box draws both dashed.
def W(n=6): return {"do": "wait_frames", "n": n}
def style(item): return [{"do": "click_registry", "id": "vcb:display_style"}, W(3),
                         {"do": "click_registry", "id": "vcb:item:" + item}, W(6)]
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0},
                                       "width": 2000, "depth": 1000, "height": 1500}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2),
     {"do": "assert", "element_count": 2}, {"do": "screenshot", "name": "01-before-shaded-12-edges"}]
S += style("wireframe") + [{"do": "screenshot", "name": "02-before-wireframe"}] + style("shaded")
S += [{"do": "run_command", "command": {"command": "soften_edges", "element": 2, "edges": [50]}}, {"do": "wait_idle"},
      {"do": "assert", "undo_label": "Soften edges"},
      {"do": "run_command", "command": {"command": "hide_edges", "element": 2, "edges": [53]}}, {"do": "wait_idle"},
      {"do": "assert", "undo_label": "Hide edges"}, W(4),
      {"do": "screenshot", "name": "03-after-shaded-neither-drawn"}]
S += style("hidden_line") + [{"do": "screenshot", "name": "04-after-hidden-line-neither-drawn"}]
S += style("wireframe") + [{"do": "screenshot", "name": "05-after-wireframe-soft-dashed"}]
S += style("shaded")
S += [{"do": "double_click", "at": {"viewport": [0.5, 0.5]}}, {"do": "wait_idle"}, W(6),
      {"do": "assert", "edit_state": "form"},
      {"do": "screenshot", "name": "06-editing-soft-and-hidden-dashed"},
      {"do": "key", "name": "Escape"}, W(4), {"do": "key", "name": "Escape"}, W(4),
      {"do": "screenshot", "name": "07-after-editing-shaded-again"},
      {"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

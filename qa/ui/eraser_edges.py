import json, sys
# Generates qa/ui/eraser_edges.json (M7-24.12.5, ADR 0030 amendment 4 §5):
#   python3 qa/ui/eraser_edges.py qa/ui/eraser_edges.json
# The 2 × 1 × 1.5 m box of soft_hidden_edges.json, same view. Eraser:
# Ctrl softens, Ctrl + Shift un-softens, Shift hides; a Ctrl stroke over
# two edges is one undo step; a hidden edge is a target only while the box
# is edited, where Shift shows it again; a plain click deletes the box.
def W(n=6): return {"do": "wait_frames", "n": n}
def shot(name, **a): return [W(4), {"do": "screenshot", "name": name}] + ([dict(do="assert", **a)] if a else [])
VERTICAL = [859, 631]      # front right, vertical
FRONT_TOP = [572, 414]     # a quarter along the front top edge
TOP_RIGHT = [913, 443]
BACK_TOP = [685, 356]
FACE = [700, 600]          # the front face
S = [{"do": "resize", "size": [1400, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": {"x": 0, "y": 0, "z": 0},
                                       "width": 2000, "depth": 1000, "height": 1500}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2),
     {"do": "click_registry", "id": "eraser"}, W(4), {"do": "assert", "tool_active": "eraser"}]
S += shot("01-eraser-on-the-box", element_count=2)
S += [{"do": "click", "at": VERTICAL, "mods": ["cmd"]}, {"do": "wait_idle"}]
S += shot("02-ctrl-softens-the-vertical-edge", undo_label="Soften edges", element_count=2)
S += [{"do": "click", "at": VERTICAL, "mods": ["cmd", "shift"]}, {"do": "wait_idle"}]
S += shot("03-ctrl-shift-makes-it-hard-again", undo_label="Soften edges")
S += [{"do": "click", "at": FRONT_TOP, "mods": ["shift"]}, {"do": "wait_idle"}]
S += shot("04-shift-hides-the-front-top-edge", undo_label="Hide edges")
S += [{"do": "drag", "from": TOP_RIGHT, "to": BACK_TOP, "mods": ["cmd"]}, {"do": "wait_idle"}]
S += shot("05-ctrl-stroke-softens-two-edges", undo_label="Soften edges")
# One undo step per stroke: one undo goes back to the hide.
S += [{"do": "key", "name": "Z", "mods": ["cmd"]}, {"do": "wait_idle"}, W(2),
      {"do": "assert", "undo_label": "Hide edges"},
      {"do": "key", "name": "Z", "mods": ["cmd", "shift"]}, {"do": "wait_idle"}, W(2),
      {"do": "assert", "undo_label": "Soften edges"}]
# Not edited: the hidden edge is no target; Shift there makes no step.
S += [{"do": "click", "at": FRONT_TOP, "mods": ["shift"]}, {"do": "wait_idle"},
      {"do": "assert", "undo_label": "Soften edges"}]
# Edited: the hidden edge is drawn dashed and Shift shows it again.
S += [{"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
      {"do": "double_click", "at": FACE}, {"do": "wait_idle"}, W(6), {"do": "assert", "edit_state": "form"}]
S += shot("06-editing-draws-the-hidden-edge-dashed")
S += [{"do": "click_registry", "id": "eraser"}, W(4),
      {"do": "click", "at": FRONT_TOP, "mods": ["shift"]}, {"do": "wait_idle"}]
S += shot("07-editing-shift-shows-it-again", undo_label="Hide edges", edit_state="form")
S += [{"do": "key", "name": "Escape"}, W(2), {"do": "click_registry", "id": "finish"}, {"do": "wait_idle"}, W(4),
      {"do": "click_registry", "id": "eraser"}, W(4),
      {"do": "click", "at": FACE}, {"do": "wait_idle"}]
S += shot("08-a-plain-click-deletes-the-box", element_count=1)
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

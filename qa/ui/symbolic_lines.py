import json, sys
# Generates qa/ui/symbolic_lines.json (M7-7.12.22, ADR 0013 amendment
# *symbolic lines* §5):  python3 qa/ui/symbolic_lines.py qa/ui/symbolic_lines.json [x y]
# Fixture: qa/ui/fixtures/gen_symbolic_lines.py. 3D draws no symbolic lines;
# the plan draws the three doors' swings / arrow at the cut height; the
# section north draws the casement (dashed) and sliding window marks.
# With x y (a point on a door swing in the plan), clicking it selects the door.
PICK = [float(sys.argv[2]), float(sys.argv[3])] if len(sys.argv) > 3 else None
def W(n=6): return {"do": "wait_frames", "n": n}
def fit(): return [{"do": "click_registry", "id": "tab:view"}, W(3),
                  {"do": "click_label", "label": "Navigate"}, W(3),
                  {"do": "click_registry", "id": "zoom_extents"}, W(10),
                  {"do": "key", "name": "Escape"}, W(3)]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "open", "path": "fixtures/symbolic_lines.fro"},
     {"do": "wait_idle"}, W(4)] + fit()
S += [{"do": "screenshot", "name": "01-plan-on-open"},
      {"do": "click_registry", "id": "views_3d"}, {"do": "wait_idle"}, W(6)] + fit()
S += [{"do": "screenshot", "name": "01b-3d-no-symbolic-lines"}]
S += [{"do": "click_label", "label": "Plan Ground"}, {"do": "wait_idle"}, W(4)] + fit()
S += [{"do": "screenshot", "name": "02-plan-door-swings-and-arrow"}]
if PICK:
    S += [{"do": "move", "at": PICK}, W(4), {"do": "click", "at": PICK}, {"do": "wait_idle"}, W(4),
          {"do": "assert", "selection_count": 1},
          {"do": "screenshot", "name": "03-plan-click-on-swing-selects-the-door"},
          {"do": "key", "name": "Escape"}, W(3)]
S += [{"do": "scroll", "dy": 600, "at": [875, 636]}, W(10),
      {"do": "screenshot", "name": "03b-plan-zoomed-sliding-door-arrow"}]
S += fit()
S += [{"do": "click_registry", "id": "vcb:detail_level"}, W(3),
      {"do": "click_registry", "id": "vcb:item:coarse"}, W(6),
      {"do": "screenshot", "name": "04-plan-coarse-still-shows-swings"}]
S += [{"do": "open", "path": "fixtures/symbolic_lines_section.fro"}, {"do": "wait_idle"}, W(4)] + fit()
S += [{"do": "screenshot", "name": "05-section-north-window-marks"}]
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

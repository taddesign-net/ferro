import json, math, sys
# Generates qa/ui/work_plane_tool.json (M7-7.4.3.5, ADR 0037 §5):
#   python3 qa/ui/work_plane_tool.py qa/ui/work_plane_tool.json
# A floor sloped 30°. Set Work Plane (WP), Tab twice to Face, click its top
# face; Floor › Sketch then draws a floor in that face's plane. Clear: the
# next sketch lies on the level again. A Right view shows both. The first
# Set in a document without views also creates "3D View" (one undo step).
CAL = len(sys.argv) > 2
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
def P(x, y): return {"x": x, "y": y}
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_floor", "points": [P(0, 0), P(6000, 0), P(6000, 4000), P(0, 4000)],
                                       "slope": {"edge": 0, "angle": math.radians(30)}}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2)] + shot("00-sloped-floor")
if CAL:
    S += [{"do": "key", "name": "Escape"}, W(2), {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "view_right"}, W(20)] + shot("00b-right")
if not CAL:
    # The first sketch edge follows the red axis: it stays level on the slope.
    FACE, SKETCH, FLAT = [760, 520], [[650, 540], [822, 600], [870, 495], [700, 440]], [[430, 650], [540, 700], [500, 760], [400, 720]]
    GROUP = {"do": "click", "at": [1360, 110]}
    N = 3  # elements after the sloped floor
    S += [GROUP, W(6), {"do": "click_registry", "id": "work_plane_set"}, W(4), {"do": "assert", "tool_active": "work_plane_set"},
          {"do": "key", "name": "Tab"}, W(2), {"do": "key", "name": "Tab"}, W(4),
          {"do": "click", "at": FACE}, {"do": "wait_idle"}, W(4),
          {"do": "assert", "undo_label": "Set Work Plane", "element_count": N + 2}] + shot("01-work-plane-on-face")
    def sketch(pts, tab, count):
        s = [{"do": "key", "name": "Escape"}, W(2), {"do": "click_registry", "id": "tab:architecture"}, W(4),
             {"do": "click_registry", "id": "floors"}, W(4)] + ([{"do": "key", "name": "Tab"}, W(4)] if tab else [])
        for p in pts:
            s += [{"do": "click", "at": p}, W(4)]
        return s + [{"do": "key", "name": "Enter"}, {"do": "wait_idle"}, {"do": "assert", "undo_label": "Floor", "element_count": count}]
    # Floor remembers its method: Tab once to Sketch the first time only.
    S += sketch(SKETCH, True, N + 3) + shot("02-floor-on-the-work-plane")
    S += [{"do": "key", "name": "Escape"}, W(2), {"do": "click_registry", "id": "tab:architecture"}, W(4),
          GROUP, W(6), {"do": "click_registry", "id": "work_plane_clear"}, W(4)] + sketch(FLAT, False, N + 4) + shot("03-cleared-floor-on-the-level")
    S += [{"do": "key", "name": "Escape"}, W(2), {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "view_right"}, W(20)] + shot("04-right-floors-in-their-planes")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

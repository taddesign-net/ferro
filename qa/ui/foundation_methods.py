#!/usr/bin/env python3
"""Generate foundation_methods.json (M7-20.6): isolated footings at grid
intersections, wall foundations by picking 4 walls, a foundation slab
sketch, and a line snapping to a reference plane."""
import json, os

S = []
def do(**k): S.append(k)
def shot(name): do(do="wait_frames", n=1); do(do="screenshot", name=name)
def typed(*pts):
    for p in pts: do(do="text", text=f"[{p[0]},{p[1]},{p[2]}]\n")
def cmd(c): do(do="run_command", command=c); do(do="wait_frames", n=10)
def entry(i):
    do(do="click_registry", id="tab:structure")
    do(do="click_registry", id=i)
    do(do="assert", tool_active="foundation")

do(do="open", path="fixtures/empty.fro")
do(do="wait_idle")
for a, b in [((0, -2000), (0, 9000)), ((6000, -2000), (6000, 9000)),
             ((-2000, 0), (8000, 0)), ((-2000, 7000), (8000, 7000))]:
    cmd({"command": "create_grid", "start": {"x": a[0], "y": a[1], "z": 0},
         "end": {"x": b[0], "y": b[1], "z": 0}})
do(do="assert", element_count=5)  # the fixture has its level
do(do="click_registry", id="tab:view"); do(do="click_registry", id="view_iso")
do(do="wait_frames", n=10); do(do="click_registry", id="zoom_extents"); do(do="wait_frames", n=20)
entry("foundation"); shot("00-ribbon-foundation-group")
do(do="key", name="Escape")
# Isolated: Tab to "at grids", a window over the 4 intersections.
entry("foundation_isolated")
do(do="key", name="Tab"); do(do="wait_frames", n=5)
typed((-1000, -1000, 0), (7000, 8000, 0))
do(do="wait_frames", n=10)
do(do="assert", element_count=10)  # 4 footings + their type
shot("01-isolated-footings-at-grid-intersections")
do(do="key", name="Escape")
# Wall: 4 walls, then pick each in plan and finish.
cmd({"command": "create_walls", "closed": True, "height": 3000, "points": [
    {"x": 12000, "y": 0, "z": 0}, {"x": 18000, "y": 0, "z": 0},
    {"x": 18000, "y": 4000, "z": 0}, {"x": 12000, "y": 4000, "z": 0}]})
do(do="assert", element_count=15)
do(do="click_registry", id="tab:view"); do(do="click_registry", id="view_top")
do(do="wait_frames", n=10); do(do="click_registry", id="zoom_extents"); do(do="wait_frames", n=20)
entry("foundation_wall")
# Window points of the 4 walls in plan after zoom extents (1440 x 900).
for f in [[814, 571], [951, 571], [887, 524], [887, 617]]:
    do(do="move", at=f); do(do="wait_frames", n=3)
    do(do="click", at=f); do(do="wait_frames", n=3)
shot("02-four-walls-picked")
do(do="key", name="Enter"); do(do="wait_frames", n=10)
do(do="assert", element_count=20)  # 4 wall foundations + their type
shot("03-four-wall-foundations")
do(do="key", name="Escape")
# Slab: sketch on the level.
entry("foundation_slab")
typed((-2000, 10000, 0), (8000, 10000, 0), (8000, 14000, 0), (-2000, 14000, 0))
do(do="key", name="Enter"); do(do="wait_frames", n=10)
do(do="assert", element_count=22)  # slab + its type
do(do="key", name="Escape")
# A model line snaps to a reference plane.
cmd({"command": "create_reference_plane", "origin": {"x": 3000, "y": -4000, "z": 0},
     "normal": {"x": 0, "y": 1, "z": 0}, "x_dir": {"x": 1, "y": 0, "z": 0}})
do(do="assert", element_count=23)
do(do="click_registry", id="tab:view"); do(do="click_registry", id="zoom_extents"); do(do="wait_frames", n=20)
do(do="click_registry", id="tab:massing"); do(do="wait_frames", n=5)
do(do="click_registry", id="model_curve"); do(do="wait_frames", n=20)
do(do="assert", tool_active="model_curve")
# Window points after zoom extents: the plane's line (y = -4000) is at
# y 705; x 760 is past its drawn rectangle (the line is infinite).
do(do="move", at=[760, 600]); do(do="wait_frames", n=3)
do(do="click", at=[760, 600]); do(do="wait_frames", n=3)
do(do="move", at=[760, 708]); do(do="wait_frames", n=5)
shot("04-line-snaps-on-reference-plane")
do(do="click", at=[760, 708]); do(do="wait_frames", n=5)
do(do="key", name="Enter"); do(do="wait_frames", n=10)
do(do="assert", element_count=24)
shot("05-line-ends-on-reference-plane")
do(do="assert", no_panic=True)
do(do="quit")

json.dump({"steps": S}, open(os.path.join(os.path.dirname(__file__), "foundation_methods.json"), "w"), indent=1)

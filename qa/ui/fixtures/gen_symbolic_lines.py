import json, os, subprocess, sys
# Builds qa/ui/fixtures/symbolic_lines{,_section}.json and .fro (M7-7.12.22):
#   python3 qa/ui/fixtures/gen_symbolic_lines.py
# A 14 x 6 m room: Basic, Double Swing and Sliding Door in the south wall
# (y = 0), Casement and Sliding Window in the north wall (y = 6 m); a plan
# of the ground level and a section looking north at the windows.
here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "..", "..", ".."))
lib = os.path.join(root, "library", "standard")
def ffa(kind, name): return json.load(open(os.path.join(lib, kind, name + ".ffa")))
def p(x, y, z=0): return {"x": x, "y": y, "z": z}
def ref(s): return {"$ref": s}
S = [{"id": "l1", "tool": "create_level", "args": {"name": "Ground", "elevation": 0}},
     {"id": "walls", "tool": "create_walls", "args": {
         "points": [[0, 0], [0, 6000], [14000, 6000], [14000, 0]], "closed": True,
         "height": 3000, "level": ref("l1.result.element")}}]
# create_walls goes clockwise from (0,0): 0 west, 1 north, 2 east, 3 south.
items = [("doors", "basic_door", 3, 2500, 0), ("doors", "double_swing_door", 3, 7000, 0),
         ("doors", "sliding_door", 3, 11500, 0),
         ("windows", "casement_window", 1, 4000, 900), ("windows", "sliding_window", 1, 10000, 900)]
for kind, name, wall, x, z in items:
    y = 0 if wall == 3 else 6000
    S.append({"id": name, "tool": "load_family", "args": {"family": ffa(kind, name)}})
    S.append({"tool": "place_family_instance", "args": {
        "type": ref(name + ".result.types.0"), "point": p(x, y, z),
        "host": {"element": ref("walls.result.elements.%d" % wall)}}})
plan = {"tool": "create_view", "args": {"name": "Plan Ground", "view_type": "plan_view",
                                       "level": ref("l1.result.element")}}
section = {"tool": "create_view", "args": {"name": "Section North", "view_type": "section_view",
           "section_plane": {"point": [7000, 3000, 0], "normal": [0, -1, 0]}}}
# A file opens in its first view: symbolic_lines.fro in the plan,
# symbolic_lines_section.fro (no plan) in the section.
code = 0
for name, views in [("symbolic_lines", [plan, section]), ("symbolic_lines_section", [section])]:
    js = os.path.join(here, name + ".json")
    json.dump(S + views, open(js, "w"), indent=1)
    out = os.path.join(here, name + ".fro")
    if os.path.exists(out): os.remove(out)
    r = subprocess.run(["cargo", "run", "-q", "-p", "ferro-cli", "--", "run", js, "--out", out],
                       cwd=root, capture_output=True, text=True)
    print(name, r.stdout.strip().splitlines()[-1] if r.stdout.strip() else r.stderr[-2000:])
    code |= r.returncode
sys.exit(code)

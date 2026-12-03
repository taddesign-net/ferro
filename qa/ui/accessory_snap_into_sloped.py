import json, subprocess, sys
# Generates qa/ui/accessory_snap_into_sloped.json (M7-14.14.4.4, ADR 0019 amendment 7):
#   python3 qa/ui/accessory_snap_into_sloped.py qa/ui/accessory_snap_into_sloped.json [x,y]
# and checks the saved model (valve on the sloped axis, tilted, both halves joined):
#   python3 qa/ui/accessory_snap_into_sloped.py --check ui-out/<out>/empty.fro
# A 6 m DN 50 drain from 3 m falling 2 % and a work-plane valve (the packaged
# union as a pipe accessory, connectors 300 mm apart). Component, click the
# pipe: the valve sits tilted on the axis and splits it, one undo step; the
# view zooms in on it.
AT = json.loads(sys.argv[2]) if len(sys.argv) > 2 and sys.argv[1] != "--check" else None
def at(u): return [u, 0.0, 3000.0 - 0.02 * u]
if sys.argv[1] == "--check":
    def cli(*a):
        return json.loads(subprocess.run(["cargo", "run", "-q", "-p", "ferro-cli", "--", *a], capture_output=True, text=True, check=True).stdout)
    els = cli("call", "list_elements", "{}", "--in", sys.argv[2])["result"]["elements"]
    (v,) = [e for e in els if e["body"] == "family_instance"]
    a, b = at(0), at(6000)
    d = [q - p for p, q in zip(a, b)]
    n = sum(x * x for x in d) ** 0.5
    d = [x / n for x in d]
    def off_axis(p):
        w = [x - y for x, y in zip(p, a)]
        t = sum(x * y for x, y in zip(w, d))
        return sum((x - t * y) ** 2 for x, y in zip(w, d)) ** 0.5, t
    cs = v["connectors"]
    assert len(cs) == 2, cs
    ts = []
    for c in cs:
        o = c.get("origin_mm") or c.get("origin")
        dist, t = off_axis(o)
        print(f"connector {c['index']}: {o}, {dist:.4f} mm off the axis, {t:.1f} mm along it, joined to {c['connected_to']}")
        assert dist < 0.01, "connector off the sloped axis"
        assert len(c["connected_to"]) == 1, "connector not joined to a pipe half"
        ts.append(t)
    assert abs(abs(ts[1] - ts[0]) - 300.0) < 0.01 and 150.0 < min(ts) and max(ts) < n - 150.0, ts
    print("check: ok")
    sys.exit(0)
U = json.load(open("library/standard/mep/pipe/union.ffa"))
f = U["family"]
f.update({"host": "work_plane", "category": "pipe_accessories", "name": "Valve WP", "uid": "01934d2c-0000-7000-8000-0000000a1b2d"})
f["mep"].pop("part_type", None)
f["mep"]["connectors"][0]["origin"] = [-150.0, 0.0, 0.0]
f["mep"]["connectors"][1]["origin"] = [150.0, 0.0, 0.0]
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "load_family", "family": U}},
     {"do": "run_command", "command": {"command": "create_pipe", "points": [at(0), at(6000)], "size": {"diameter": 50}}},
     {"do": "wait_idle"},
     {"do": "click_registry", "id": "tab:view"}, W(4), {"do": "click_registry", "id": "zoom_extents"}, W(10),
     {"do": "key", "name": "Escape"}, W(2), {"do": "assert", "element_count": 5}] + shot("00-sloped-pipe")
if AT:
    S += [{"do": "click_registry", "id": "tab:architecture"}, W(4), {"do": "click_registry", "id": "components"}, W(4),
          {"do": "click_registry", "id": "family_place"}, W(6), {"do": "assert", "tool_active": "family_place"}]
    S += [{"do": "move", "at": AT}, W(6)] + shot("01-hover") + [
          {"do": "click", "at": AT}, {"do": "wait_idle"},
          {"do": "assert", "undo_label": "Component"}, {"do": "assert", "element_count": 7}] + shot("02-valve-split")
    S += [{"do": "key", "name": "Escape"}, W(4)]
    S += [{"do": "scroll", "dy": 600.0, "at": AT}, W(10)] + shot("03-zoomed-on-valve")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)

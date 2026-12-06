#!/usr/bin/env python3
"""Write the bundled living room decor (ADR 0040 wave 5, plan row 6).

Bottle, globe, cylinder, trumpet and amphora vases, a floor vase, round and
square plant pots, a picture frame, rectangular, round and arched wall
mirrors, a wall clock and a table mirror into
library/standard/decor/<name>.ffa.

    python3 scripts/gen_decor.py           # write the files
    python3 scripts/gen_decor.py --check   # fail if a file is stale

Hosts (ADR 0040 §6): decor is `face` hosted, so it sits on a table top, a
shelf or a wall face and follows it. Its origin is the placement point on
the face and local z the face normal.
- Table-top decor (vases, pots, the table mirror): centred on x and y,
  z up from the face; the front is +y, as in the furniture frame.
- Wall decor (the picture frame, the mirrors, the clock): Width on x and
  Height on y, both centred, the back on the face at z = 0 and Depth out
  along z; +y is the top of the picture.
- The Floor Vase is a level family in the furniture frame (its centre at
  y = Diameter / 2, so its back edge is on the point).

Round objects are `revolve` forms (ADR 0040 §5): the profile lies in the
plane through the axis, the axis is the line where two planes meet
(`center_lr` and `center_fb`, the vertical through the origin, or a plane
at y = Diameter / 2 for the Floor Vase). A revolve profile may not touch
its axis, so a vase's inner floor and a solid body stop 1 mm off it (a
2 mm drain hole). Coarse is one simple solid, medium the main body
(a solid vase, the pot and saucer, the frame and glass, the clock case and
dial), fine the details (the hollow vase and its lip, soil, rims and feet,
matte, glass and back boards, beads, clock ticks, hands and hub; the clock
is open-faced, so its hands show).
Parts stand 1 mm apart, curved neighbours 5 mm plus 2 % of the radius.
Each form names a material parameter of the existing set: Material
(ferro.family.material) for ceramic bodies, pictures and boards, Frame
material for frames, stands and clock hands, Glass material for glass and
mirrors, Front material for soil and the matte. Types are common nominal
sizes in mm named by size, not checked against a standard; every size has
a min and max for flex all. Each family's uid is
Uid::from_name("ferro.family.decor.<name>"). Files are written in
ferro-io's canonical form; a file's `preview` is kept.
"""

import json
import math
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402
from gen_furniture import length  # noqa: E402
from gen_seating import coef, lin  # noqa: E402
from gen_storage import xform  # noqa: E402
from gen_tables import (  # noqa: E402
    COARSE, FINE, FRAME, FRONT, GLASS, MAT, MATERIAL_KEYS, MEDIUM, MEDIUM_FINE, box, disc, form,
    material_param, minus, plus, times)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "decor"
VERSION = 1

W, D, H, DIA = "Width", "Depth", "Height", "Diameter"
L, R = "-Width / 2", "Width / 2"
RAD = "Diameter / 2"
AXIS = ["center_lr", "center_fb"]
HOLE = "1mm"

WIDTH = ("Width", "ferro.family.width")
DIAMETER = ("Diameter", "ferro.family.width")
DEPTH = ("Depth", "ferro.family.depth")
HEIGHT = ("Height", "ferro.family.height")


# ------------------------------------------------------------- helpers

def k(c, e):
    """`c` times `e`, or `e` itself when `c` is 1."""
    return e if abs(c - 1.0) < 1e-9 else times(coef(c), e)


def mn(*es):
    """The smallest of `es`, as nested `min` calls."""
    out = es[0]
    for e in es[1:]:
        out = f"min({out}, {e})"
    return out


def revolve(name, profile, levels, material, normal="y", axis=None):
    """A full turn of `profile` (in the plane of `normal` through the axis)
    about `axis` (two planes), by default the vertical through the origin."""
    return {"name": name, "kind": "revolve", "normal": normal, "profile": profile,
            "axis": axis or AXIS, "material": material, "detail": levels}


def blend(name, bottom, top, z0, z1, levels, material):
    return {"name": name, "kind": "blend", "normal": "z", "profile": bottom, "top_profile": top,
            "start": z0, "end": z1, "material": material, "detail": levels}


def rect(hx, hy):
    """A rectangle centred on the origin, half sizes `hx` and `hy`."""
    return [[minus(0.0, hx), minus(0.0, hy)], [hx, minus(0.0, hy)], [hx, hy],
            [minus(0.0, hx), hy]]


def radial(name, r0, r1, w, deg, z0, z1, levels, mat):
    """A bar `2 w` wide from radius `r0` to `r1` (negative: behind the
    centre) about the origin at `deg` degrees from +x, `z0` up to `z1`."""
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))

    def pt(rc, r, side):
        return [lin(0.0, [(c * rc, r), (-side * s, w)]), lin(0.0, [(s * rc, r), (side * c, w)])]

    (c0, e0), (c1, e1) = r0, r1
    return form(name, [pt(c0, e0, -1), pt(c1, e1, -1), pt(c1, e1, 1), pt(c0, e0, 1)], z0, z1,
                levels, mat)


def frame_bars(prefix, hx, hy, fw, z0, z1, levels, mat):
    """A rectangular frame of four bars `fw` wide inside half sizes `hx`
    and `hy`: full-width top and bottom, the sides between them 1 mm clear."""
    sx, sy = minus(hx, fw), minus(hy, fw)
    in_y = minus(sy, "1mm")
    return [
        box(f"{prefix}_top", minus(0.0, hx), hx, sy, hy, z0, z1, levels, mat),
        box(f"{prefix}_bottom", minus(0.0, hx), hx, minus(0.0, hy), minus(0.0, sy), z0, z1,
            levels, mat),
        box(f"{prefix}_left", minus(0.0, hx), minus(0.0, sx), minus(0.0, in_y), in_y, z0, z1,
            levels, mat),
        box(f"{prefix}_right", sx, hx, minus(0.0, in_y), in_y, z0, z1, levels, mat),
    ]


def package(name, label, host, sizes, forms, types, planes=None):
    """`sizes`: (name, key, lo, hi, default) per size parameter; `types`:
    (label, {name: mm})."""
    base = f"ferro.family.decor.{name}"
    params = [length(n, key, base, d, lo=lo, hi=hi) for n, key, lo, hi, d in sizes]
    params.append(length("Offset", "ferro.family.offset", base, 0, scope="instance"))
    used = {f["material"] for f in forms}
    params += [material_param(m, base) for m in MATERIAL_KEYS if m in used]
    family = {
        "uid": uid(base),
        "name": label,
        "category": "furniture",
        "kind": "model",
        "host": host,
        "version": VERSION,
        "parameters": params,
    }
    if planes:
        family["reference_planes"] = planes
    family["forms"] = forms
    out_types = [{"name": t, "values": {n: float(v) for n, v in sorted(vals.items())}}
                 for t, vals in types]
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": family,
        "types": out_types,
    }


# ------------------------------------------------------------- vases

def vase_profiles(points, cx=None):
    """The solid and hollow revolve profiles of a vase whose outer outline
    is `points`: (radius / (Diameter / 2), z / Height), z rising from 0 to 1.
    `cx` shifts the radii (the Floor Vase's axis at y = Diameter / 2)."""
    wall = mn("4mm", "0.04 * Diameter")
    floor = 0.06

    def r(f):
        e = k(f / 2.0, DIA)
        return plus(cx, e) if cx else e

    def at(f):
        return plus(cx, f) if cx else f

    def z(f):
        return 0.0 if f == 0 else k(f, H)

    outer = [[r(rf), z(zf)] for rf, zf in points]
    top = points[-1]
    solid = [[at(HOLE), 0.0]] + outer + [[at(HOLE), H]]
    # The outer radius where the inner floor meets the wall.
    for (r0, z0), (r1, z1) in zip(points, points[1:]):
        if z0 <= floor <= z1:
            rb = r0 + (r1 - r0) * (floor - z0) / (z1 - z0)
            break
    inner = [[minus(r(top[0]), wall), H]]
    inner += [[minus(r(rf), wall), z(zf)] for rf, zf in reversed(points[:-1]) if zf > floor]
    inner += [[minus(r(rb), wall), z(floor)], [at(HOLE), z(floor)]]
    hollow = [[at(HOLE), 0.0]] + outer + inner
    return solid, hollow


def vase(name, label, points, sizes, types, material=MAT):
    solid, hollow = vase_profiles(points)
    forms = [
        disc("body", 0.0, 0.0, RAD, 0.0, H, COARSE, material),
        revolve("vase", solid, MEDIUM, material),
        revolve("vase_hollow", hollow, FINE, material),
    ]
    (d0, d1, dd), (h0, h1, hd) = sizes
    return package(name, label, "face",
                   [(*DIAMETER, d0, d1, dd), (*HEIGHT, h0, h1, hd)], forms,
                   [(f"Ø{d} × {h}", {"Diameter": d, "Height": h}) for d, h in types])


def bottle_vase():
    pts = [(0.8, 0.0), (1.0, 0.08), (1.0, 0.45), (0.85, 0.58), (0.55, 0.66), (0.3, 0.74),
           (0.28, 0.92), (0.36, 1.0)]
    return vase("bottle_vase", "Bottle Vase", pts, ((60, 250, 120), (150, 600, 300)),
                [(100, 250), (120, 300), (150, 400), (180, 450)])


def globe_vase():
    pts = [(0.45, 0.0), (0.75, 0.08), (0.95, 0.25), (1.0, 0.45), (0.93, 0.65), (0.72, 0.82),
           (0.38, 0.92), (0.42, 1.0)]
    return vase("globe_vase", "Globe Vase", pts, ((80, 400, 200), (80, 400, 200)),
                [(150, 150), (200, 200), (250, 240), (300, 300)])


def cylinder_vase():
    pts = [(1.0, 0.0), (1.0, 1.0)]
    return vase("cylinder_vase", "Cylinder Vase", pts, ((60, 300, 120), (100, 800, 300)),
                [(100, 200), (120, 300), (150, 400), (200, 500)], material=GLASS)


def trumpet_vase():
    pts = [(0.55, 0.0), (0.45, 0.05), (0.28, 0.15), (0.3, 0.45), (0.45, 0.7), (0.7, 0.88),
           (1.0, 1.0)]
    return vase("trumpet_vase", "Trumpet Vase", pts, ((80, 350, 200), (150, 700, 400)),
                [(150, 300), (200, 400), (250, 500)])


def amphora_vase():
    pts = [(0.4, 0.0), (0.45, 0.04), (0.7, 0.2), (0.95, 0.45), (1.0, 0.55), (0.85, 0.7),
           (0.5, 0.82), (0.35, 0.88), (0.33, 0.95), (0.45, 1.0)]
    return vase("amphora_vase", "Amphora Vase", pts, ((100, 400, 250), (200, 800, 500)),
                [(200, 400), (250, 500), (300, 600)])


def floor_vase():
    pts = [(0.6, 0.0), (0.85, 0.15), (1.0, 0.4), (0.9, 0.65), (0.55, 0.85), (0.5, 0.95),
           (0.6, 1.0)]
    solid, hollow = vase_profiles(pts, cx=RAD)
    axis = ["center_lr", "vase_axis"]
    forms = [
        disc("body", 0.0, RAD, RAD, 0.0, H, COARSE, MAT),
        revolve("vase", solid, MEDIUM, MAT, normal="x", axis=axis),
        revolve("vase_hollow", hollow, FINE, MAT, normal="x", axis=axis),
    ]
    planes = [{"name": "vase_axis", "normal": "y", "from": "center_fb", "value": RAD}]
    return package("floor_vase", "Floor Vase", "level",
                   [(*DIAMETER, 200, 500, 350), (*HEIGHT, 500, 1500, 1000)], forms,
                   [(f"Ø{d} × {h}", {"Diameter": d, "Height": h})
                    for d, h in [(300, 800), (350, 1000), (400, 1200)]], planes)


# ------------------------------------------------------------- plant pots

def plant_pot_round():
    wall = mn("6mm", "0.03 * Diameter")
    rs, rsi, rb, rr = "0.4 * Diameter", "0.38 * Diameter", "0.31 * Diameter", "0.46 * Diameter"
    sh, sf = "0.08 * Height", "0.025 * Height"
    z0, zr, pf = plus(sf, "1mm"), "0.9 * Height", plus(sf, "1mm + 0.05 * Height")
    saucer = [[HOLE, 0.0], [rs, 0.0], [rs, sh], [rsi, sh], [rsi, sf], [HOLE, sf]]
    solid = [[HOLE, z0], [rb, z0], [rr, zr], [RAD, zr], [RAD, H], [HOLE, H]]
    ledge = plus(zr, wall)
    hollow = [[HOLE, z0], [rb, z0], [rr, zr], [RAD, zr], [RAD, H], [minus(RAD, wall), H],
              [minus(RAD, wall), ledge], [minus(rr, wall), ledge], [minus(rb, wall), pf],
              [HOLE, pf]]
    soil_r = minus(minus("0.42 * Diameter", wall), "5mm")
    forms = [
        disc("body", 0.0, 0.0, RAD, 0.0, H, COARSE, MAT),
        revolve("saucer", saucer, MEDIUM_FINE, MAT),
        revolve("pot", solid, MEDIUM, MAT),
        revolve("pot_hollow", hollow, FINE, MAT),
        disc("soil", 0.0, 0.0, soil_r, "0.8 * Height", "0.85 * Height", FINE, FRONT),
    ]
    return package("plant_pot_round", "Round Plant Pot with Saucer", "face",
                   [(*DIAMETER, 100, 500, 200), (*HEIGHT, 90, 500, 180)], forms,
                   [(f"Ø{d} × {h}", {"Diameter": d, "Height": h})
                    for d, h in [(120, 110), (150, 140), (200, 180), (250, 230), (300, 280)]])


def plant_pot_square():
    hx, hy = "Width / 2", "Depth / 2"
    rim = mn("15mm", "0.06 * Width", "0.06 * Depth")
    zf, zb, zr, zs = "0.05 * Height", "0.05 * Height + 1mm", "0.9 * Height", "0.97 * Height"
    body_top = minus(zr, "1mm")
    bars = frame_bars("rim", hx, hy, rim, zr, H, FINE, MAT)
    feet = []
    for sx, sy, tag in ((1, 1, "fr"), (-1, 1, "fl"), (1, -1, "br"), (-1, -1, "bl")):
        x0, x1 = (k(0.2, W), k(0.35, W)) if sx > 0 else (k(-0.35, W), k(-0.2, W))
        y0, y1 = (k(0.2, D), k(0.35, D)) if sy > 0 else (k(-0.35, D), k(-0.2, D))
        feet.append(box(f"foot_{tag}", x0, x1, y0, y1, 0.0, zf, FINE, MAT))
    inner = plus(rim, "1mm")
    forms = [
        box("body", L, R, minus(0.0, hy), hy, 0.0, H, COARSE, MAT),
        box("plinth", k(-0.35, W), k(0.35, W), k(-0.35, D), k(0.35, D), 0.0, zf, MEDIUM, MAT),
        blend("pot", rect(k(0.38125, W), k(0.38125, D)), rect(hx, hy), zb, H, MEDIUM, MAT),
        *feet,
        blend("pot_body", rect(k(0.38125, W), k(0.38125, D)), rect(k(0.4875, W), k(0.4875, D)),
              zb, body_top, FINE, MAT),
        *bars,
        box("soil", minus(0.0, minus(hx, inner)), minus(hx, inner), minus(0.0, minus(hy, inner)),
            minus(hy, inner), zr, zs, FINE, FRONT),
    ]
    return package("plant_pot_square", "Square Plant Pot", "face",
                   [(*WIDTH, 100, 800, 200), (*DEPTH, 100, 500, 200), (*HEIGHT, 90, 600, 180)],
                   forms,
                   [(f"{w} × {d} × {h}", {"Width": w, "Depth": d, "Height": h})
                    for w, d, h in [(150, 150, 140), (200, 200, 180), (250, 250, 230),
                                    (300, 300, 280), (600, 200, 180)]])


# ------------------------------------------------------------- wall decor

HX, HY = "Width / 2", "Height / 2"


def wall_sizes(w, h, d):
    return [(*WIDTH, *w), (*HEIGHT, *h), (*DEPTH, *d)]


def wall_types(sizes, depth):
    return [(f"{w} × {h}", {"Width": w, "Height": h, "Depth": depth}) for w, h in sizes]


def picture_frame():
    fw = mn("40mm", "0.08 * Width", "0.08 * Height")
    ox, oy = minus(HX, plus(fw, "1mm")), minus(HY, plus(fw, "1mm"))
    mb = times("1.5", fw)
    z_back, z_m0, z_m1 = "0.15 * Depth", "0.15 * Depth + 1mm", "0.25 * Depth + 1mm"
    z_a0, z_a1 = "0.25 * Depth + 2mm", "0.3 * Depth + 2mm"
    z_g0, z_g1 = "0.3 * Depth + 3mm", "0.4 * Depth + 3mm"
    forms = [
        box("body", L, R, minus(0.0, HY), HY, 0.0, D, COARSE, FRAME),
        *frame_bars("frame", HX, HY, fw, 0.0, D, MEDIUM_FINE, FRAME),
        form("picture", rect(ox, oy), 0.0, z_a1, MEDIUM, MAT),
        form("back", rect(ox, oy), 0.0, z_back, FINE, MAT),
        form("matte", rect(ox, oy), z_m0, z_m1, FINE, FRONT),
        form("art", rect(minus(ox, mb), minus(oy, mb)), z_a0, z_a1, FINE, MAT),
        form("glass", rect(ox, oy), z_g0, z_g1, FINE, GLASS),
    ]
    sizes = [(200, 250), (300, 400), (400, 500), (500, 700), (250, 200), (400, 300), (700, 500),
             (300, 300), (500, 500)]
    return package("picture_frame", "Picture Frame", "face",
                   wall_sizes((130, 1200, 400), (130, 1200, 500), (15, 60, 25)), forms,
                   wall_types(sizes, 25))


def wall_mirror():
    fw = mn("60mm", "0.08 * Width", "0.08 * Height")
    bw = times("0.25", fw)
    ox, oy = minus(HX, plus(fw, "1mm")), minus(HY, plus(fw, "1mm"))
    bx, by = minus(HX, plus(fw, "1mm")), minus(HY, plus(fw, "1mm"))
    gx, gy = minus(bx, plus(bw, "1mm")), minus(by, plus(bw, "1mm"))
    zg0, zg1 = "0.3 * Depth", "0.3 * Depth + 4mm"
    forms = [
        box("body", L, R, minus(0.0, HY), HY, 0.0, D, COARSE, FRAME),
        *frame_bars("frame", HX, HY, fw, 0.0, D, MEDIUM_FINE, FRAME),
        form("glass", rect(ox, oy), zg0, zg1, MEDIUM, GLASS),
        *frame_bars("bead", bx, by, bw, 0.0, "0.8 * Depth", FINE, FRAME),
        form("glass_inset", rect(gx, gy), zg0, zg1, FINE, GLASS),
        form("back", rect(gx, gy), 0.0, minus(zg0, "1mm"), FINE, MAT),
    ]
    sizes = [(400, 600), (500, 700), (600, 900), (800, 1000), (900, 1200), (600, 1600),
             (1200, 800)]
    return package("wall_mirror", "Wall Mirror", "face",
                   wall_sizes((300, 1500, 600), (300, 2000, 900), (15, 60, 25)), forms,
                   wall_types(sizes, 25))


def round_wall_mirror():
    fw = mn("60mm", "0.08 * Diameter")
    ro, rm, ri = RAD, minus(RAD, times("0.4", fw)), minus(RAD, fw)
    rg = minus(rm, "5mm + 0.02 * Diameter / 2")
    zg0, zg1, zl = "0.2 * Depth", "0.2 * Depth + 4mm", "0.2 * Depth + 5mm"
    ring = [[rm, 0.0], [ro, 0.0], [ro, D], [ri, D], [ri, zl], [rm, zl]]
    moulded = [[rm, 0.0], [ro, 0.0], [ro, "0.8 * Depth"], [minus(ro, times("0.15", fw)), D],
               [plus(ri, times("0.1", fw)), D], [ri, "0.85 * Depth"], [ri, zl], [rm, zl]]
    forms = [
        disc("body", 0.0, 0.0, RAD, 0.0, D, COARSE, FRAME),
        revolve("frame", ring, MEDIUM, FRAME),
        revolve("frame_moulded", moulded, FINE, FRAME),
        disc("glass", 0.0, 0.0, rg, zg0, zg1, MEDIUM_FINE, GLASS),
        disc("back", 0.0, 0.0, rg, 0.0, minus(zg0, "1mm"), FINE, MAT),
    ]
    return package("round_wall_mirror", "Round Wall Mirror", "face",
                   [(*DIAMETER, 300, 1500, 600), (*DEPTH, 20, 80, 30)], forms,
                   [(f"Ø{d}", {"Diameter": d, "Depth": 30})
                    for d in (400, 500, 600, 800, 900, 1000)])


def arched_wall_mirror():
    fw = mn("60mm", "0.08 * Width")
    ri = minus(HX, fw)
    yc = minus(HY, HX)
    yb = plus(minus(0.0, HY), fw)
    rg = minus(ri, "5mm")
    zg0, zg1 = "0.3 * Depth", "0.3 * Depth + 4mm"

    def arched(hx, y0):
        return [[minus(0.0, hx), y0], [hx, y0],
                {"at": [hx, yc], "through": [0.0, plus(yc, hx)]}, [minus(0.0, hx), yc]]

    glass = arched(rg, plus(yb, "1mm"))
    forms = [
        form("body", arched(HX, minus(0.0, HY)), 0.0, D, COARSE, FRAME),
        form("arch", [{"at": [HX, yc], "through": [0.0, HY]}, [L, yc],
                      {"at": [minus(0.0, ri), yc], "through": [0.0, plus(yc, ri)]}, [ri, yc]],
             0.0, D, MEDIUM_FINE, FRAME),
        box("stile_left", L, minus(0.0, ri), plus(yb, "1mm"), minus(yc, "1mm"), 0.0, D,
            MEDIUM_FINE, FRAME),
        box("stile_right", ri, R, plus(yb, "1mm"), minus(yc, "1mm"), 0.0, D, MEDIUM_FINE, FRAME),
        box("rail", L, R, minus(0.0, HY), yb, 0.0, D, MEDIUM_FINE, FRAME),
        form("glass", glass, zg0, zg1, MEDIUM_FINE, GLASS),
        form("back", glass, 0.0, minus(zg0, "1mm"), FINE, MAT),
    ]
    sizes = [(500, 900), (600, 1000), (800, 1200), (900, 1600), (600, 1800)]
    return package("arched_wall_mirror", "Arched Wall Mirror", "face",
                   wall_sizes((400, 1200, 600), (700, 2200, 1000), (15, 60, 25)), forms,
                   wall_types(sizes, 25))


def wall_clock():
    rim = mn("25mm", "0.08 * Diameter")
    rin = minus(RAD, rim)
    rd = minus(rin, "5mm + 0.02 * Diameter / 2")
    bt = "0.15 * Depth"
    zd0, zd1 = plus(bt, "1mm"), plus(bt, "3mm")
    z = lambda mm: plus(bt, f"{mm}mm")  # noqa: E731
    case = [[HOLE, 0.0], [RAD, 0.0], [RAD, D], [rin, D], [rin, bt], [HOLE, bt]]
    w_tick, w_hand = mn("3mm", "0.01 * Diameter"), mn("4mm", "0.012 * Diameter")
    ticks = [radial(f"tick_{h if h else 12}", (0.8, rd), (0.92, rd),
                    times("1.6", w_tick) if h % 3 == 0 else w_tick, 90 - 30 * h, z(4), z(5),
                    FINE, FRAME)
             for h in range(12)]
    forms = [
        disc("body", 0.0, 0.0, RAD, 0.0, D, COARSE, FRAME),
        revolve("case", case, MEDIUM_FINE, FRAME),
        disc("dial", 0.0, 0.0, rd, zd0, zd1, MEDIUM_FINE, MAT),
        *ticks,
        radial("hour_hand", (-0.12, rd), (0.5, rd), w_hand, 145, z(4), z(5), FINE, FRAME),
        radial("minute_hand", (-0.15, rd), (0.75, rd), times("0.7", w_hand), 30, z(6), z(7),
               FINE, FRAME),
        disc("hub", 0.0, 0.0, mn("8mm", "0.03 * Diameter"), z(8), z(10), FINE, FRAME),
    ]
    return package("wall_clock", "Wall Clock", "face",
                   [(*DIAMETER, 200, 900, 300), (*DEPTH, 25, 80, 40)], forms,
                   [(f"Ø{d}", {"Diameter": d, "Depth": 40}) for d in (250, 300, 350, 400, 500, 600)])


# ------------------------------------------------------------- table mirror

def table_mirror():
    hx, hy = "Width / 2", "Depth / 2"
    bt = mn("20mm", "0.06 * Height")
    pw, pd = mn("15mm", "0.06 * Width"), mn("15mm", "0.4 * Depth")
    mt = mn("20mm", "0.3 * Depth")
    post_top, m0 = "0.6 * Height", "0.2 * Height"
    mx = minus(hx, plus(pw, "1mm"))
    inset = mn("15mm", "0.06 * Width")
    gx = minus(mx, inset)
    front = times("0.5", mt)
    knob_r = mn("10mm", times("0.4", pd))
    knob_z = "0.5 * Height"
    forms = [
        box("body", L, R, minus(0.0, hy), hy, 0.0, H, COARSE, FRAME),
        box("base", L, R, minus(0.0, hy), hy, 0.0, bt, MEDIUM_FINE, FRAME),
        box("post_left", L, plus(L, pw), minus(0.0, times("0.5", pd)), times("0.5", pd),
            plus(bt, "1mm"), post_top, MEDIUM_FINE, FRAME),
        box("post_right", minus(R, pw), R, minus(0.0, times("0.5", pd)), times("0.5", pd),
            plus(bt, "1mm"), post_top, MEDIUM_FINE, FRAME),
        box("mirror", minus(0.0, mx), mx, minus(0.0, front), front, m0, H, MEDIUM, GLASS),
        box("mirror_back", minus(0.0, mx), mx, minus(0.0, front), front, m0, H, FINE, FRAME),
        box("glass", minus(0.0, gx), gx, plus(front, "1mm"), plus(front, "3mm"),
            plus(m0, inset), minus(H, inset), FINE, GLASS),
        xform("knob_left", disc_yz(knob_r, knob_z), minus(L, "11mm"), minus(L, "1mm"), FINE,
              FRAME),
        xform("knob_right", disc_yz(knob_r, knob_z), plus(R, "1mm"), plus(R, "11mm"), FINE,
              FRAME),
    ]
    return package("table_mirror", "Table Mirror", "face",
                   [(*WIDTH, 150, 600, 250), (*DEPTH, 100, 300, 150), (*HEIGHT, 250, 800, 400)],
                   forms,
                   [(f"{w} × {d} × {h}", {"Width": w, "Depth": d, "Height": h})
                    for w, d, h in [(200, 120, 350), (250, 150, 400), (300, 180, 450),
                                    (400, 200, 550)]])


def disc_yz(r, cz):
    """Four quarter arcs of radius `r` about (y = 0, z = `cz`)."""
    c = times("0.70710678", r)
    return [
        {"at": [0.0, minus(cz, r)], "through": [c, minus(cz, c)]},
        {"at": [r, cz], "through": [c, plus(cz, c)]},
        {"at": [0.0, plus(cz, r)], "through": [minus(0.0, c), plus(cz, c)]},
        {"at": [minus(0.0, r), cz], "through": [minus(0.0, c), minus(cz, c)]},
    ]


FAMILIES = [
    ("bottle_vase", bottle_vase),
    ("globe_vase", globe_vase),
    ("cylinder_vase", cylinder_vase),
    ("trumpet_vase", trumpet_vase),
    ("amphora_vase", amphora_vase),
    ("floor_vase", floor_vase),
    ("plant_pot_round", plant_pot_round),
    ("plant_pot_square", plant_pot_square),
    ("picture_frame", picture_frame),
    ("wall_mirror", wall_mirror),
    ("round_wall_mirror", round_wall_mirror),
    ("arched_wall_mirror", arched_wall_mirror),
    ("wall_clock", wall_clock),
    ("table_mirror", table_mirror),
]


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for name, make in FAMILIES:
        path = OUT / f"{name}.ffa"
        doc = make()
        if path.exists():
            try:
                kept = json.loads(path.read_text(encoding="utf-8")).get("preview")
            except ValueError:
                kept = None
            if kept is not None:
                doc["preview"] = kept
        text = json.dumps(doc, indent=2, ensure_ascii=False) + "\n"
        if check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                stale.append(str(path.relative_to(ROOT)))
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(text.encode("utf-8"))  # LF on every OS (.gitattributes)
    if stale:
        print("stale bundled decor (run scripts/gen_decor.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

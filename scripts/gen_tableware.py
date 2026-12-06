#!/usr/bin/env python3
"""Write the bundled kitchen and dining tableware (ADR 0040 wave 5, plan row 7).

Plates, bowls, a mug, a cup and saucer, drinking, wine, beer and cocktail
glasses, a carafe, a pitcher, a teapot, a kettle, a cooking pot, a frying
pan, a baking dish, a cutting board, a knife block, a serving tray, a
storage jar, a food container, a dish rack, a paper towel holder, a napkin
holder and a placemat into library/standard/decor/<name>.ffa.

    python3 scripts/gen_tableware.py           # write the files
    python3 scripts/gen_tableware.py --check   # fail if a file is stale

Tableware is table-top decor (scripts/gen_decor.py): `face` hosted, its
origin the point on the face, centred on x and y, z up from the face and
the front at +y. Round objects are revolves about the vertical through the
origin (`center_lr` × `center_fb`, normal-y profile); the teapot, kettle and
frying pan take Width (overall, spout or handle included) × Depth (the
body's diameter) and the kettle's and pan's bodies turn about a plane at
x = -Width / 2 + Depth / 2. A revolve profile keeps 1 mm off its axis.
Coarse is one cylinder or box, medium the solid body (with the lid, spout
and long handles that make up the size), fine the hollow body with its rim
and foot, short loop handles (at most 25 mm proud, 1 mm clear of the body),
lid knobs, feet, tines and napkins. Each form names a material parameter
of the existing set: Material for ceramic, wooden and plastic bodies, Glass
material for glasses, the carafe and the jar, Frame material for metal
pots, pans, kettles and racks, Handle material for handles and knobs, Front
material for lids of plastic boxes, paper and drip trays, Fabric material
for napkins and placemats. Types are common nominal sizes in mm named by
size, not checked against a standard; every size has a min and max for flex
all. Each family's uid is Uid::from_name("ferro.family.decor.<name>").
Files are written in ferro-io's canonical form; a file's `preview` is kept.
"""

import json
import math
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from gen_decor import (  # noqa: E402
    AXIS, DEPTH, DIA, DIAMETER, H, HEIGHT, HOLE, RAD, WIDTH, D, L, R, W, blend, frame_bars, k,
    mn, package, rect, revolve)
from gen_seating import coef, lin  # noqa: E402
from gen_storage import xform  # noqa: E402
from gen_tables import (  # noqa: E402
    COARSE, FABRIC, FINE, FRAME, FRONT, GLASS, HANDLE, MAT, MEDIUM, MEDIUM_FINE, box, disc, form,
    minus, plus, times)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "decor"


# ------------------------------------------------------------- helpers

def rr(f, dia=DIA, cx=None):
    """Radius `f` (a fraction of `dia` / 2, or an expression), about `cx`."""
    e = f if isinstance(f, str) else (HOLE if f == 0 else k(f / 2.0, dia))
    return plus(cx, e) if cx else e


def zz(f):
    """Height `f` (a fraction of Height, or an expression)."""
    if isinstance(f, str):
        return f
    return 0.0 if f == 0 else k(f, H)


def solid_of(outline, top, cx=None):
    """A solid revolve profile: up the axis side of `outline` (r, z
    expressions from z = 0 to `top`) and back along the axis, 1 mm off it."""
    hole = rr(HOLE, cx=cx)
    return [[hole, 0.0]] + outline + [[hole, top]]


def shell(outline, w, t, top=H, cx=None):
    """A hollow revolve profile of wall `w` and floor `t` under `outline`,
    whose radius and height never fall (r, z expressions from z = 0); its
    last point is the rim at z = `top` - `t`, closed at `top`. The inside is
    the outline moved in by `w` and up by `t`, so near-flat parts (a plate's
    rim) keep `t` and steep walls keep `w`."""
    hole = rr(HOLE, cx=cx)
    rn, _ = outline[-1]
    inner = [[minus(rn, w), top]]
    inner += [[minus(r, w), plus(z, t) if z != 0.0 else t] for r, z in reversed(outline[:-1])]
    return [[hole, 0.0]] + outline + [[rn, top]] + inner + [[hole, t]]


def vessel(points, wall, floor, dia=DIA, cx=None):
    """The solid and hollow revolve profiles of a vessel whose outer
    outline is `points`: (radius / (dia / 2), z / Height), z rising from 0.
    The hollow one has a wall `wall` measured across and a floor at
    `floor` × Height."""
    r = lambda f: rr(f, dia, cx)  # noqa: E731
    hole = rr(HOLE, cx=cx)
    outer = [[r(rf), zz(zf)] for rf, zf in points]
    top_r, top_z = points[-1]
    solid = [[hole, 0.0]] + outer + [[hole, zz(top_z)]]
    for (r0, z0), (r1, z1) in zip(points, points[1:]):
        if z0 <= floor <= z1:
            rb = r0 + (r1 - r0) * (floor - z0) / (z1 - z0)
            break
    inner = [[minus(r(top_r), wall), zz(top_z)]]
    inner += [[minus(r(rf), wall), zz(zf)] for rf, zf in reversed(points[:-1]) if zf > floor]
    inner += [[minus(r(rb), wall), zz(floor)], [hole, zz(floor)]]
    return solid, [[hole, 0.0]] + outer + inner


def loop_handle(name, x0, z0, z1, reach, t, hw, levels, mat, side=1):
    """A D-shaped loop handle in the x-z plane, `2 hw` thick in y: its ends
    on the plane x = `x0` (1 mm clear of the body) from `z0` to `z1`, its
    back `reach` out along `side` × x and its bar `t` thick. Its round end
    is at most a half circle, so it never leaves `z0` to `z1`."""
    s = (lambda e: e) if side > 0 else (lambda e: minus(0.0, e))
    zc = times("0.5", plus(z0, z1))
    xo = plus(x0, reach)
    xm = minus(xo, mn(times("0.55", reach), times("0.45", minus(z1, z0))))
    x0n, xon, xmn, xin = s(x0), s(xo), s(xm), s(minus(xo, t))
    prof = [[x0n, z0], {"at": [xmn, z0], "through": [xon, zc]}, [xmn, z1], [x0n, z1],
            [x0n, minus(z1, t)], {"at": [xmn, minus(z1, t)], "through": [xin, zc]},
            [xmn, plus(z0, t)], [x0n, plus(z0, t)]]
    return {"name": name, "kind": "extrusion", "normal": "y", "profile": prof,
            "start": minus(0.0, hw), "end": hw, "material": mat, "detail": levels}


def octagon(cy, cz, r):
    """Eight points of a circle of radius `r` about (y `cy`, z `cz`)."""
    out = []
    for i in range(8):
        a = math.radians(22.5 + 45 * i)
        out.append([lin(cy, [(math.cos(a), r)]), lin(cz, [(math.sin(a), r)])])
    return out


def spout(name, x0, x1, zc0, r0, zc1, r1, levels, mat):
    """A tapered spout: a blend along x from a circle (`zc0`, `r0`) at `x0`
    to a circle (`zc1`, `r1`) at `x1`."""
    return {"name": name, "kind": "blend", "normal": "x", "profile": octagon(0.0, zc0, r0),
            "top_profile": octagon(0.0, zc1, r1), "start": x0, "end": x1, "material": mat,
            "detail": levels}


def round_family(name, label, forms, d, h, types, planes=None):
    """A round family: Diameter (`d` = lo, hi, default) × Height (`h`)."""
    return package(name, label, "face", [(*DIAMETER, *d), (*HEIGHT, *h)], forms,
                   [(f"Ø{a} × {b}", {"Diameter": a, "Height": b}) for a, b in types], planes)


def box_family(name, label, forms, w, d, h, types, planes=None):
    """A Width (`w` = lo, hi, default) × Depth × Height family."""
    return package(name, label, "face", [(*WIDTH, *w), (*DEPTH, *d), (*HEIGHT, *h)], forms,
                   [(f"{a} × {b} × {c}", {"Width": a, "Depth": b, "Height": c})
                    for a, b, c in types], planes)


def cylinder(levels=COARSE, mat=MAT):
    return disc("body", 0.0, 0.0, RAD, 0.0, H, levels, mat)


def block(levels=COARSE, mat=MAT):
    return box("body", L, R, minus(0.0, "Depth / 2"), "Depth / 2", 0.0, H, levels, mat)


HY = "Depth / 2"


# ------------------------------------------------------------- plates and bowls

def plate():
    t = mn("4mm", "0.15 * Height")
    w = mn("4mm", "0.03 * Diameter")
    fh = mn("3mm", "0.12 * Height")
    medium = shell([[rr(0.6), 0.0], [rr(0.72), zz(0.5)], [RAD, minus(H, t)]], w, t)
    fine = [[HOLE, fh], [rr(0.48), fh], [rr(0.5), 0.0], [rr(0.58), 0.0], [rr(0.6), fh],
            [rr(0.72), plus(zz(0.5), fh)], [RAD, minus(H, t)], [RAD, H], [rr(0.92), H],
            [rr(0.9), minus(H, times("0.3", t))], [minus(rr(0.72), w), plus(zz(0.5), plus(fh, t))],
            [minus(rr(0.6), w), plus(fh, t)], [HOLE, plus(fh, t)]]
    forms = [cylinder(), revolve("plate", medium, MEDIUM, MAT),
             revolve("plate_fine", fine, FINE, MAT)]
    return round_family("plate", "Plate", forms, (120, 350, 270), (12, 50, 25),
                        [(160, 18), (200, 20), (230, 22), (270, 25), (300, 28)])


def soup_plate():
    t = mn("4mm", "0.1 * Height")
    w = mn("4mm", "0.03 * Diameter")
    out = [[rr(0.4), 0.0], [rr(0.5), zz(0.45)], [rr(0.6), zz(0.62)], [RAD, minus(H, t)]]
    fh = mn("3mm", "0.06 * Height")
    fine = [[rr(0.38), 0.0], [rr(0.4), fh], [rr(0.5), zz(0.45)],
            [rr(0.6), zz(0.62)], [rr(0.9), zz(0.78)], [RAD, minus(H, t)]]
    forms = [cylinder(), revolve("plate", solid_of(out[:-1] + [[RAD, H]], H), MEDIUM, MAT),
             revolve("plate_hollow", shell(fine, w, t), FINE, MAT)]
    return round_family("soup_plate", "Soup Plate", forms, (150, 320, 230), (25, 80, 45),
                        [(200, 40), (230, 45), (250, 50), (220, 60)])


def bowl():
    t = mn("5mm", "0.08 * Height")
    w = mn("4mm", "0.03 * Diameter")
    pts = [[rr(0.55), 0.0], [rr(0.78), zz(0.25)], [rr(0.93), zz(0.6)], [RAD, minus(H, t)]]
    forms = [cylinder(), revolve("bowl", solid_of(pts[:-1] + [[RAD, H]], H), MEDIUM, MAT),
             revolve("bowl_hollow", shell(pts, w, t), FINE, MAT)]
    return round_family("bowl", "Bowl", forms, (100, 220, 150), (40, 110, 70),
                        [(130, 60), (150, 70), (160, 75), (180, 85)])


def serving_bowl():
    t = mn("6mm", "0.08 * Height")
    w = mn("5mm", "0.025 * Diameter")
    fh = "0.08 * Height"
    pts = [[rr(0.42), 0.0], [rr(0.42), fh], [rr(0.5), zz(0.12)], [rr(0.82), zz(0.45)],
           [rr(0.97), zz(0.8)], [RAD, minus(H, t)]]
    forms = [cylinder(), revolve("bowl", solid_of([[rr(0.42), 0.0], [rr(0.5), zz(0.12)],
                                                   [rr(0.82), zz(0.45)], [rr(0.97), zz(0.8)],
                                                   [RAD, H]], H), MEDIUM, MAT),
             revolve("bowl_hollow", shell(pts, w, t), FINE, MAT)]
    return round_family("serving_bowl", "Serving Bowl", forms, (160, 400, 250), (60, 180, 100),
                        [(220, 90), (250, 100), (300, 120), (350, 140)])


def salad_bowl():
    t = mn("6mm", "0.08 * Height")
    w = mn("5mm", "0.025 * Diameter")
    pts = [[rr(0.45), 0.0], [rr(0.5), zz(0.06)], [RAD, minus(H, t)]]
    forms = [cylinder(), revolve("bowl", solid_of([[rr(0.45), 0.0], [RAD, H]], H), MEDIUM, MAT),
             revolve("bowl_hollow", shell(pts, w, t), FINE, MAT)]
    return round_family("salad_bowl", "Salad Bowl", forms, (200, 400, 280), (60, 160, 90),
                        [(240, 80), (280, 90), (320, 110)])


# ------------------------------------------------------------- cups and glasses

def mug():
    t = mn("6mm", "0.08 * Height")
    w = mn("4mm", "0.05 * Diameter")
    pts = [[rr(0.94), 0.0], [rr(0.97), "2mm"], [RAD, minus(H, t)]]
    reach = mn("23mm", "0.3 * Diameter")
    forms = [cylinder(), revolve("mug", solid_of([[rr(0.94), 0.0], [RAD, H]], H), MEDIUM, MAT),
             revolve("mug_hollow", shell(pts, w, t), FINE, MAT),
             loop_handle("handle", plus(RAD, "1mm"), zz(0.2), zz(0.82), reach,
                         mn("9mm", times("0.4", reach)), mn("6mm", "0.07 * Diameter"), FINE, MAT)]
    return round_family("mug", "Mug", forms, (60, 120, 85), (70, 150, 100),
                        [(80, 95), (85, 100), (90, 110), (100, 90)])


def cup_and_saucer():
    hs, ts = mn("18mm", "0.2 * Height"), mn("5mm", "0.06 * Height")
    zw = ts
    w = mn("3mm", "0.02 * Diameter")
    d = lambda f: k(f, DIA)  # noqa: E731
    saucer = [[d(0.2), 0.0], [d(0.5), minus(hs, ts)], [d(0.5), hs], [d(0.24), zw],
              [d(0.15), zw], [d(0.24), zz(0.55)], [d(0.3), H]]
    zf = plus(zw, mn("6mm", "0.1 * Height"))
    hollow = ([[HOLE, 0.0]] + saucer
              + [[minus(d(0.3), w), H], [minus(d(0.24), w), zz(0.55)], [minus(d(0.15), w), zf],
                 [HOLE, zf]])
    reach = times("0.13", DIA)
    forms = [cylinder(), revolve("cup_and_saucer", solid_of(saucer, H), MEDIUM, MAT),
             revolve("cup_and_saucer_hollow", hollow, FINE, MAT),
             loop_handle("handle", plus(d(0.3), "1mm"), zz(0.45), zz(0.85), reach,
                         mn(times("0.35", reach), "0.15 * Height"), mn("5mm", "0.03 * Diameter"),
                         FINE, MAT)]
    return round_family("cup_and_saucer", "Cup and Saucer", forms, (100, 200, 150), (50, 120, 80),
                        [(120, 60), (150, 80), (160, 85)])


def drinking_glass():
    pts = [(0.84, 0.0), (0.86, 0.02), (1.0, 1.0)]
    solid, hollow = vessel(pts, mn("2.5mm", "0.04 * Diameter"), 0.1)
    forms = [cylinder(mat=GLASS), revolve("glass", solid, MEDIUM, GLASS),
             revolve("glass_hollow", hollow, FINE, GLASS)]
    return round_family("drinking_glass", "Drinking Glass", forms, (50, 110, 75), (60, 200, 100),
                        [(75, 90), (80, 100), (85, 85), (70, 150), (65, 160)])


def stemmed(bowl, rf, foot_r, wall, zb):
    """The solid and hollow profiles of a stemmed glass: a foot of radius
    `foot_r` (fraction), a stem `rf` (expression) up to `zb`, then `bowl`
    (radius fraction, z fraction) to the rim at Height."""
    ft = mn("3mm", "0.02 * Height")
    base = [[HOLE, 0.0], [rr(foot_r), 0.0], [rr(foot_r), ft], [rf, plus(ft, "3mm")], [rf, zz(zb)]]
    outer = [[rr(a), zz(b)] for a, b in bowl]
    solid = base + outer + [[HOLE, H]]
    zi = zz(bowl[0][1])
    inner = [[minus(rr(a), wall), zz(b)] for a, b in reversed(bowl) if b > bowl[0][1]]
    return solid, base + outer + inner + [[HOLE, plus(zi, "2mm")]]


def wine_glass():
    stem = mn("4mm", "0.06 * Diameter")
    bowl = [(0.25, 0.5), (0.7, 0.56), (0.95, 0.66), (1.0, 0.74), (0.92, 0.88), (0.8, 1.0)]
    solid, hollow = stemmed(bowl, stem, 0.85, mn("2mm", "0.025 * Diameter"), 0.45)
    forms = [cylinder(mat=GLASS), revolve("glass", solid, MEDIUM, GLASS),
             revolve("glass_hollow", hollow, FINE, GLASS)]
    return round_family("wine_glass", "Wine Glass", forms, (60, 120, 90), (150, 260, 210),
                        [(80, 200), (90, 220), (100, 235), (70, 180)])


def cocktail_glass():
    stem = mn("4mm", "0.04 * Diameter")
    bowl = [(0.1, 0.55), (1.0, 1.0)]
    solid, hollow = stemmed(bowl, stem, 0.62, mn("2mm", "0.02 * Diameter"), 0.5)
    forms = [cylinder(mat=GLASS), revolve("glass", solid, MEDIUM, GLASS),
             revolve("glass_hollow", hollow, FINE, GLASS)]
    return round_family("cocktail_glass", "Cocktail Glass", forms, (80, 150, 115),
                        (120, 220, 175), [(110, 170), (120, 180), (100, 160)])


def beer_glass():
    pts = [(0.72, 0.0), (0.74, 0.02), (0.92, 0.76), (1.0, 0.84), (0.95, 0.9), (0.97, 1.0)]
    solid, hollow = vessel(pts, mn("3mm", "0.035 * Diameter"), 0.08)
    forms = [cylinder(mat=GLASS), revolve("glass", solid, MEDIUM, GLASS),
             revolve("glass_hollow", hollow, FINE, GLASS)]
    return round_family("beer_glass", "Beer Glass", forms, (70, 110, 90), (120, 200, 160),
                        [(85, 150), (90, 160), (95, 175)])


# ------------------------------------------------------------- jugs and pots

def carafe():
    pts = [(0.9, 0.0), (1.0, 0.04), (0.97, 0.22), (0.6, 0.48), (0.32, 0.64), (0.29, 0.92),
           (0.38, 1.0)]
    solid, hollow = vessel(pts, mn("3mm", "0.03 * Diameter"), 0.05)
    forms = [cylinder(mat=GLASS), revolve("carafe", solid, MEDIUM, GLASS),
             revolve("carafe_hollow", hollow, FINE, GLASS)]
    return round_family("carafe", "Carafe", forms, (80, 180, 120), (180, 350, 260),
                        [(100, 220), (120, 260), (140, 300)])


def pitcher():
    pts = [(0.82, 0.0), (0.92, 0.12), (1.0, 0.42), (0.86, 0.8), (0.9, 1.0)]
    solid, hollow = vessel(pts, mn("4mm", "0.035 * Diameter"), 0.06)
    reach = mn("23mm", "0.25 * Diameter")
    forms = [cylinder(), revolve("pitcher", solid, MEDIUM, MAT),
             revolve("pitcher_hollow", hollow, FINE, MAT),
             loop_handle("handle", plus(RAD, "1mm"), zz(0.3), zz(0.88), reach,
                         mn("10mm", times("0.4", reach)), mn("7mm", "0.06 * Diameter"), FINE,
                         MAT)]
    return round_family("pitcher", "Pitcher", forms, (90, 180, 130), (150, 300, 220),
                        [(110, 180), (130, 220), (150, 250)])


def storage_jar():
    zb = 0.84
    pts = [(0.95, 0.0), (1.0, 0.04), (1.0, 0.7), (0.84, 0.78), (0.8, zb)]
    solid, hollow = vessel(pts, mn("3mm", "0.03 * Diameter"), 0.05)
    zl = plus(zz(zb), "1mm")
    lid = [[HOLE, zl], [rr(0.86), zl], [rr(0.86), H], [HOLE, H]]
    lt = times("0.55", minus(H, zl))
    lid_fine = [[HOLE, zl], [rr(0.86), zl], [rr(0.86), plus(zl, lt)], [rr(0.3), plus(zl, lt)],
                [rr(0.24), H], [HOLE, H]]
    forms = [cylinder(mat=GLASS), revolve("jar", solid, MEDIUM, GLASS),
             revolve("jar_hollow", hollow, FINE, GLASS),
             revolve("lid", lid, MEDIUM, MAT), revolve("lid_knob", lid_fine, FINE, MAT)]
    return round_family("storage_jar", "Storage Jar with Lid", forms, (70, 200, 120),
                        (80, 350, 180), [(100, 150), (120, 180), (140, 250), (90, 120)])


def cooking_pot():
    zb = 0.7
    t, w = mn("5mm", "0.04 * Height"), mn("3mm", "0.02 * Diameter")
    body = [[rr(0.95), 0.0], [RAD, mn("6mm", "0.05 * Height")], [RAD, minus(zz(zb), t)]]
    zl = plus(zz(zb), "1mm")
    lt = mn("6mm", "0.05 * Height")
    zk = plus(zl, times("0.45", minus(H, zl)))
    lid = [[HOLE, zl], [RAD, zl], [RAD, plus(zl, lt)], [rr(0.16), zk], [rr(0.1), zk],
           [rr(0.1), H], [HOLE, H]]
    lid_fine = [[HOLE, zl], [minus(RAD, "2mm"), zl], [RAD, plus(zl, "2mm")], [RAD, plus(zl, lt)],
                [rr(0.85), plus(zl, times("1.5", lt))], [rr(0.16), zk], [rr(0.08), zk],
                [rr(0.08), plus(zk, times("0.4", minus(H, zk)))], [rr(0.14), H], [HOLE, H]]
    reach = mn("23mm", "0.12 * Diameter")
    zh0, zh1 = zz(zb - 0.25), zz(zb - 0.08)
    hw = mn("12mm", "0.06 * Diameter")
    handle = lambda n, side: loop_handle(n, plus(RAD, "1mm"), zh0, zh1, reach,  # noqa: E731
                                         mn("5mm", times("0.3", reach)), hw, FINE, HANDLE, side)
    forms = [cylinder(mat=FRAME),
             revolve("pot", solid_of(body[:-1] + [[RAD, zz(zb)]], zz(zb)), MEDIUM, FRAME),
             revolve("pot_hollow", shell(body, w, t, zz(zb)), FINE, FRAME),
             revolve("lid", lid, MEDIUM, FRAME), revolve("lid_fine", lid_fine, FINE, FRAME),
             handle("handle_right", 1), handle("handle_left", -1)]
    return round_family("cooking_pot", "Cooking Pot with Lid", forms, (120, 360, 220),
                        (100, 320, 180), [(160, 140), (200, 170), (240, 200), (280, 240)])


def teapot():
    rd = lambda f: rr(f, D)  # noqa: E731
    zt = 0.7
    pts = [(0.62, 0.0), (0.68, 0.03), (0.92, 0.15), (1.0, 0.36), (0.9, 0.58), (0.56, zt)]
    solid, hollow = vessel(pts, mn("4mm", "0.03 * Depth"), 0.06, dia=D)
    zl = plus(zz(zt), "1mm")
    zk = plus(zl, times("0.4", minus(H, zl)))
    lid = [[HOLE, zl], [rd(0.62), zl], [rd(0.12), zk], [rd(0.12), H], [HOLE, H]]
    lid_fine = [[HOLE, zl], [rd(0.62), zl], [rd(0.62), plus(zl, "2mm")], [rd(0.3), zk],
                [rd(0.08), zk], [rd(0.14), plus(zk, times("0.5", minus(H, zk)))], [rd(0.06), H],
                [HOLE, H]]
    reach = "(Width - Depth) / 2 - 1mm"
    x0 = "Depth / 2 + 1mm"
    sp = spout("spout", x0, R, zz(0.3), "0.11 * Depth", zz(0.62), "0.04 * Depth", MEDIUM_FINE,
               MAT)
    forms = [block(), revolve("teapot", solid, MEDIUM, MAT),
             revolve("teapot_hollow", hollow, FINE, MAT),
             revolve("lid", lid, MEDIUM, MAT), revolve("lid_fine", lid_fine, FINE, MAT), sp,
             loop_handle("handle", x0, zz(0.18), zz(0.64), reach,
                         mn("10mm", times("0.3", reach), "0.1 * Height"),
                         mn("7mm", "0.05 * Depth"), MEDIUM_FINE, MAT, side=-1)]
    return box_family("teapot", "Teapot", forms, (220, 420, 260), (100, 200, 150),
                      (100, 220, 150), [(220, 130, 130), (260, 150, 150), (290, 170, 170)])


def kettle():
    cx = "-Width / 2 + Depth / 2"
    planes = [{"name": "body_axis", "normal": "x", "from": "center_lr", "value": cx}]
    axis = ["body_axis", "center_fb"]
    zt = 0.62
    pts = [(0.96, 0.0), (1.0, 0.04), (0.98, 0.25), (0.8, 0.48), (0.45, zt)]
    solid, hollow = vessel(pts, mn("3mm", "0.02 * Depth"), 0.05, dia=D, cx=cx)
    zl = plus(zz(zt), "1mm")
    lid = [[plus(cx, HOLE), zl], [plus(cx, rr(0.47, D)), zl], [plus(cx, rr(0.1, D)),
                                                                plus(zl, "0.06 * Height")],
           [plus(cx, HOLE), plus(zl, "0.06 * Height")]]
    knob = [[plus(cx, HOLE), plus(zl, "0.06 * Height + 1mm")],
            [plus(cx, rr(0.12, D)), plus(zl, "0.06 * Height + 1mm")],
            [plus(cx, rr(0.08, D)), plus(zl, "0.12 * Height")],
            [plus(cx, HOLE), plus(zl, "0.12 * Height")]]
    a, t = times("0.36", D), mn("12mm", "0.06 * Height")
    zb = plus(zz(zt), "1mm + 0.14 * Height")
    arch = [{"at": [minus(cx, a), zb], "through": [cx, H]}, [plus(cx, a), zb],
            {"at": [plus(cx, minus(a, t)), zb], "through": [cx, minus(H, t)]},
            [minus(cx, minus(a, t)), zb]]
    handle = {"name": "handle", "kind": "extrusion", "normal": "y", "profile": arch,
              "start": minus(0.0, mn("10mm", "0.05 * Depth")), "end": mn("10mm", "0.05 * Depth"),
              "material": HANDLE, "detail": MEDIUM_FINE}
    x0 = plus(cx, "Depth / 2 + 1mm")
    forms = [block(mat=FRAME), revolve("kettle", solid, MEDIUM, FRAME, axis=axis),
             revolve("kettle_hollow", hollow, FINE, FRAME, axis=axis),
             revolve("lid", lid, MEDIUM_FINE, FRAME, axis=axis),
             revolve("knob", knob, FINE, HANDLE, axis=axis),
             spout("spout", x0, R, zz(0.2), "0.08 * Depth", zz(0.5), "0.035 * Depth",
                   MEDIUM_FINE, FRAME),
             handle]
    return box_family("kettle", "Kettle", forms, (260, 400, 290), (140, 220, 200),
                      (160, 300, 240), [(260, 180, 220), (290, 200, 240), (320, 220, 260)],
                      planes)


def frying_pan():
    cx = "-Width / 2 + Depth / 2"
    planes = [{"name": "pan_axis", "normal": "x", "from": "center_lr", "value": cx}]
    axis = ["pan_axis", "center_fb"]
    t, w = mn("4mm", "0.08 * Height"), mn("3mm", "0.015 * Depth")
    r = lambda f: plus(cx, rr(f, D))  # noqa: E731
    out = [[r(0.78), 0.0], [r(0.84), "0.15 * Height"], [plus(cx, "Depth / 2"), minus(H, t)]]
    solid = solid_of([[r(0.78), 0.0], [plus(cx, "Depth / 2"), H]], H, cx=cx)
    x0, x1 = plus(cx, "Depth / 2 + 1mm"), R
    hw0, hw1 = mn("12mm", "0.05 * Depth"), mn("16mm", "0.07 * Depth")
    grip = mn("120mm", "0.6 * (Width - Depth)")
    xg = minus(x1, grip)
    neck = {"name": "handle", "kind": "blend", "normal": "x",
            "profile": rect_yz(hw0, "0.6 * Height", "0.8 * Height"),
            "top_profile": rect_yz(hw1, "0.75 * Height", H),
            "start": x0, "end": x1, "material": HANDLE, "detail": MEDIUM}
    neck_fine = {"name": "handle_neck", "kind": "blend", "normal": "x",
                 "profile": rect_yz(times("0.6", hw0), "0.62 * Height", "0.76 * Height"),
                 "top_profile": rect_yz(times("0.6", hw0), lerp_z(0.62, 0.75, x0, xg, x1),
                                        lerp_z(0.76, 0.89, x0, xg, x1)),
                 "start": x0, "end": minus(xg, "1mm"), "material": FRAME, "detail": FINE}
    grip_fine = {"name": "handle_grip", "kind": "blend", "normal": "x",
                 "profile": rect_yz(hw0, lerp_z(0.6, 0.75, x0, xg, x1),
                                    lerp_z(0.8, 1.0, x0, xg, x1)),
                 "top_profile": rect_yz(hw1, "0.75 * Height", H),
                 "start": xg, "end": x1, "material": HANDLE, "detail": FINE}
    forms = [block(mat=FRAME), revolve("pan", solid, MEDIUM, FRAME, axis=axis),
             revolve("pan_hollow", shell(out, w, t, cx=cx), FINE, FRAME, axis=axis),
             neck, neck_fine, grip_fine]
    return box_family("frying_pan", "Frying Pan", forms, (380, 620, 460), (160, 320, 260),
                      (30, 80, 50), [(380, 200, 40), (440, 240, 45), (500, 280, 50),
                                     (560, 320, 55)], planes)


def rect_yz(hw, z0, z1):
    """A rectangle in (y, z): `2 hw` wide about y = 0, `z0` to `z1`."""
    return [[minus(0.0, hw), z0], [hw, z0], [hw, z1], [minus(0.0, hw), z1]]


def lerp_z(a, b, x0, xg, x1):
    """The height (a fraction of Height) at `xg` on a line from `a` × Height
    at `x0` to `b` × Height at `x1`."""
    return f"({coef(a)} + {coef(b - a)} * ({xg} - ({x0})) / ({x1} - ({x0}))) * Height"


# ------------------------------------------------------------- dishes and boards

def baking_dish():
    tp, w = mn("10mm", "0.12 * Height"), mn("6mm", "0.08 * Height", "0.03 * Depth")
    t = mn("6mm", "0.1 * Height")
    rc = mn("15mm", "0.1 * Depth")
    hx, hy = "Width / 2", HY
    bx, by = minus(hx, tp), minus(hy, tp)
    xin = minus(bx, plus(w, "1mm"))
    u = [[minus(0.0, by), 0.0], [by, 0.0], [hy, H], [minus(hy, w), H], [minus(by, w), t],
         [minus(0.0, minus(by, w)), t], [minus(0.0, minus(hy, w)), H], [minus(0.0, hy), H]]
    lug_y = mn("60mm", "0.3 * Depth")
    lz0 = minus(H, mn("12mm", "0.25 * Height"))

    def end(n, s):
        x_in = plus(xin, "1mm")
        if s > 0:
            bot = [[x_in, minus(0.0, by)], [bx, minus(0.0, by)], [bx, by], [x_in, by]]
            top = [[x_in, minus(0.0, hy)], [hx, minus(0.0, hy)], [hx, hy], [x_in, hy]]
        else:
            bot = [[minus(0.0, bx), minus(0.0, by)], [minus(0.0, x_in), minus(0.0, by)],
                   [minus(0.0, x_in), by], [minus(0.0, bx), by]]
            top = [[L, minus(0.0, hy)], [minus(0.0, x_in), minus(0.0, hy)],
                   [minus(0.0, x_in), hy], [L, hy]]
        return blend(n, bot, top, 0.0, H, FINE, MAT)

    forms = [block(), blend("dish", chamfered(bx, by, rc), chamfered(hx, hy, rc), 0.0, H, MEDIUM, MAT),
             xform("dish_sides", u, minus(0.0, xin), xin, FINE, MAT),
             end("dish_end_right", 1), end("dish_end_left", -1),
             box("lug_right", plus(R, "1mm"), plus(R, "18mm"), minus(0.0, lug_y), lug_y, lz0, H,
                 FINE, MAT),
             box("lug_left", minus(L, "18mm"), minus(L, "1mm"), minus(0.0, lug_y), lug_y, lz0, H,
                 FINE, MAT)]
    return box_family("baking_dish", "Baking Dish", forms, (200, 450, 350), (150, 320, 250),
                      (40, 90, 65), [(300, 200, 60), (350, 250, 65), (400, 280, 70),
                                     (250, 250, 60)])


def chamfered(hx, hy, c):
    """A rectangle of half sizes `hx`, `hy` about the origin, its corners cut by `c`."""
    x0, y0 = minus(0.0, hx), minus(0.0, hy)
    return [[plus(x0, c), y0], [minus(hx, c), y0], [hx, plus(y0, c)], [hx, minus(hy, c)],
            [minus(hx, c), hy], [plus(x0, c), hy], [x0, minus(hy, c)], [x0, plus(y0, c)]]


def rounded(hx, hy, rc, cx=0.0, cy=0.0):
    """A rectangle of half sizes `hx`, `hy` about (`cx`, `cy`) with corner arcs of radius `rc`."""
    c = times("0.29289322", rc)
    x0, x1 = minus(cx, hx), plus(cx, hx)
    y0, y1 = minus(cy, hy), plus(cy, hy)
    return [
        [plus(x0, rc), y0], {"at": [minus(x1, rc), y0], "through": [minus(x1, c), plus(y0, c)]},
        [x1, plus(y0, rc)], {"at": [x1, minus(y1, rc)], "through": [minus(x1, c), minus(y1, c)]},
        [minus(x1, rc), y1], {"at": [plus(x0, rc), y1], "through": [plus(x0, c), minus(y1, c)]},
        [x0, minus(y1, rc)], {"at": [x0, plus(y0, rc)], "through": [plus(x0, c), plus(y0, c)]},
    ]


def cutting_board():
    rc = mn("20mm", "0.1 * Depth")
    fh = mn("3mm", "0.2 * Height")
    fr = mn("8mm", "0.04 * Depth")
    feet = []
    for sx, sy, tag in ((1, 1, "fr"), (-1, 1, "fl"), (1, -1, "br"), (-1, -1, "bl")):
        feet.append(disc(f"foot_{tag}", k(0.38 * sx, W), k(0.36 * sy, D), fr, 0.0, fh, FINE,
                         FRAME))
    forms = [block(), form("board", rounded("Width / 2", HY, rc), 0.0, H, MEDIUM, MAT),
             form("board_fine", rounded("Width / 2", HY, rc), plus(fh, "1mm"), H, FINE, MAT),
             *feet]
    return box_family("cutting_board", "Cutting Board", forms, (200, 600, 380), (150, 400, 250),
                      (12, 50, 25), [(300, 200, 20), (380, 250, 25), (450, 300, 30),
                                     (500, 350, 40)])


def knife_block():
    # Profile in (y, z): the front (+y) is low, the slope rises to a flat top at the back.
    hy = HY
    prof = [[minus(0.0, hy), 0.0], [hy, 0.0], [hy, zz(0.55)], [k(-0.4, D), H], [minus(0.0, hy), H]]
    hh = mn("20mm", "0.15 * Height")
    tw = mn("6mm", "0.05 * Width")
    handles = []
    rows = [(-0.3, (-0.35, -0.1)), (-0.1, (-0.2, 0.05)), (0.1, (-0.35, -0.1)),
            (0.3, (-0.2, 0.05))]
    for i, (fx, (f0, f1)) in enumerate(rows):
        s0, s1 = 0.8 - 0.5 * f0, 0.8 - 0.5 * f1
        z0, z1 = plus(zz(s0), "1mm"), plus(zz(s1), "1mm")
        p = [[k(f0, D), z0], [k(f1, D), z1], [k(f1, D), plus(z1, hh)], [k(f0, D), plus(z0, hh)]]
        xc = k(fx, W)
        handles.append(xform(f"knife_{i + 1}", p, minus(xc, tw), plus(xc, tw), FINE, HANDLE))
    forms = [block(), xform("block", prof, L, R, MEDIUM_FINE, MAT), *handles]
    return box_family("knife_block", "Knife Block", forms, (100, 250, 150), (120, 250, 200),
                      (180, 320, 250), [(110, 170, 230), (150, 200, 250), (200, 200, 260)])


def serving_tray():
    rw = mn("12mm", "0.04 * Depth")
    bt = mn("8mm", "0.2 * Height")
    hx, hy = "Width / 2", HY
    inner = plus(rw, "1mm")
    grip_y = mn("60mm", "0.2 * Depth")
    gz0 = minus(H, mn("20mm", "0.5 * Height"))
    forms = [block(),
             box("base", minus(0.0, minus(hx, inner)), minus(hx, inner),
                 minus(0.0, minus(hy, inner)), minus(hy, inner), 0.0, bt, MEDIUM_FINE, MAT),
             *frame_bars("rim", hx, hy, rw, 0.0, H, MEDIUM_FINE, MAT),
             box("grip_right", plus(R, "1mm"), plus(R, "18mm"), minus(0.0, grip_y), grip_y, gz0, H,
                 FINE, HANDLE),
             box("grip_left", minus(L, "18mm"), minus(L, "1mm"), minus(0.0, grip_y), grip_y, gz0, H,
                 FINE, HANDLE)]
    return box_family("serving_tray", "Serving Tray", forms, (250, 700, 450), (200, 500, 300),
                      (20, 80, 45), [(350, 250, 40), (450, 300, 45), (500, 350, 50),
                                     (600, 400, 50)])


def food_container():
    lh = mn("12mm", "0.15 * Height")
    zb = minus(H, plus(lh, "1mm"))
    ins = mn("8mm", "0.05 * Depth")
    tap = mn("6mm", "0.04 * Depth")
    hx, hy = "Width / 2", HY
    body_top = rect(minus(hx, ins), minus(hy, ins))
    body_bot = rect(minus(hx, plus(ins, tap)), minus(hy, plus(ins, tap)))
    tab_w = mn("20mm", "0.15 * Width")
    tz0 = minus(zb, mn("15mm", "0.15 * Height"))
    tabs = [
        box("clip_front", minus(0.0, tab_w), tab_w, plus(hy, "1mm"), plus(hy, "4mm"), tz0, H,
            FINE, FRONT),
        box("clip_back", minus(0.0, tab_w), tab_w, minus(0.0, plus(hy, "4mm")),
            minus(0.0, plus(hy, "1mm")), tz0, H, FINE, FRONT),
        box("clip_right", plus(hx, "1mm"), plus(hx, "4mm"), minus(0.0, tab_w), tab_w, tz0, H,
            FINE, FRONT),
        box("clip_left", minus(0.0, plus(hx, "4mm")), minus(0.0, plus(hx, "1mm")),
            minus(0.0, tab_w), tab_w, tz0, H, FINE, FRONT),
    ]
    pan = mn("4mm", "0.05 * Height")
    forms = [block(),
             blend("container", body_bot, body_top, 0.0, zb, MEDIUM_FINE, MAT),
             box("lid", L, R, minus(0.0, hy), hy, plus(zb, "1mm"), H, MEDIUM, FRONT),
             box("lid_fine", L, R, minus(0.0, hy), hy, plus(zb, "1mm"), minus(H, plus(pan, "1mm")),
                 FINE, FRONT),
             form("lid_panel", rounded(minus(hx, plus(ins, "10mm")), minus(hy, plus(ins, "10mm")),
                                       mn("10mm", "0.05 * Depth")),
                  minus(H, pan), H, FINE, FRONT),
             *tabs]
    return box_family("food_container", "Food Container with Lid", forms, (100, 400, 200),
                      (80, 300, 150), (40, 200, 80),
                      [(150, 100, 60), (200, 150, 80), (250, 180, 100), (300, 200, 120)])


# ------------------------------------------------------------- racks and holders

def dish_rack():
    hx, hy = "Width / 2", HY
    tz = mn("25mm", "0.15 * Height")
    wire = mn("6mm", "0.03 * Height")
    fz0, fz1 = plus(tz, "1mm"), plus(tz, plus("1mm", wire))
    rz0 = minus(H, wire)
    pw = wire
    posts = []
    for sx, sy, tag in ((1, 1, "fr"), (-1, 1, "fl"), (1, -1, "br"), (-1, -1, "bl")):
        x0, x1 = (minus(hx, pw), hx) if sx > 0 else (L, minus(pw, hx))
        y0, y1 = (minus(hy, pw), hy) if sy > 0 else (minus(0.0, hy), minus(pw, hy))
        posts.append(box(f"post_{tag}", x0, x1, y0, y1, plus(fz1, "1mm"), minus(rz0, "1mm"),
                         MEDIUM_FINE, FRAME))
    # Cross bars between the frame's front and back bars, tines on them.
    n = 7
    bars, dividers = [], []
    inner_y = minus(hy, plus(wire, "1mm"))
    for i in range(n):
        xc = k(-0.36 + 0.72 * i / (n - 1), W)
        x0, x1 = minus(xc, "1.5mm"), plus(xc, "1.5mm")
        bars.append(box(f"cross_bar_{i + 1}", x0, x1, minus(0.0, inner_y), inner_y, fz0, fz1,
                        FINE, FRAME))
        dividers.append(box(f"divider_{i + 1}", x0, x1, k(-0.3, D), k(0.3, D), plus(fz1, "1mm"),
                            zz(0.7), FINE, FRAME))
    forms = [block(mat=FRONT),
             box("drip_tray", L, R, minus(0.0, hy), hy, 0.0, tz, MEDIUM_FINE, FRONT),
             *frame_bars("frame", hx, hy, wire, fz0, fz1, MEDIUM_FINE, FRAME),
             *posts,
             *frame_bars("rim", hx, hy, wire, rz0, H, MEDIUM_FINE, FRAME),
             *bars, *dividers]
    return box_family("dish_rack", "Dish Drying Rack", forms, (300, 600, 450), (250, 400, 320),
                      (120, 300, 160), [(400, 300, 150), (450, 320, 160), (500, 350, 180)])


def paper_towel_holder():
    bt = mn("15mm", "0.06 * Height")
    rc = mn("22mm", "0.3 * Diameter / 2")
    rp = mn("8mm", "0.08 * Diameter / 2")
    zr0, zr1 = plus(bt, "1mm"), minus(H, mn("20mm", "0.08 * Height"))
    base = [[HOLE, 0.0], [RAD, 0.0], [RAD, times("0.5", bt)], [rr(0.9), bt], [HOLE, bt]]
    base_med = [[HOLE, 0.0], [RAD, 0.0], [RAD, bt], [HOLE, bt]]
    roll = [[rc, zr0], [rr(0.9), zr0], [rr(0.9), zr1], [rc, zr1]]
    core = [[minus(rc, "4mm"), zr0], [minus(rc, "1mm"), zr0], [minus(rc, "1mm"), plus(zr1, "3mm")],
            [minus(rc, "4mm"), plus(zr1, "3mm")]]
    post = [[HOLE, zr0], [rp, zr0], [rp, H], [HOLE, H]]
    zk = minus(H, times("2.5", rp))
    post_fine = [[HOLE, zr0], [times("0.7", rp), zr0], [times("0.7", rp), zk], [rp, zk],
                 [times("1.6", rp), minus(H, rp)], [rp, H], [HOLE, H]]
    forms = [cylinder(mat=FRAME),
             revolve("base", base_med, MEDIUM, FRAME), revolve("base_fine", base, FINE, FRAME),
             revolve("roll", roll, MEDIUM_FINE, FRONT), revolve("core", core, FINE, FRONT),
             revolve("post", post, MEDIUM, FRAME), revolve("post_fine", post_fine, FINE, FRAME)]
    return round_family("paper_towel_holder", "Paper Towel Holder", forms, (100, 200, 150),
                        (250, 400, 330), [(150, 300), (160, 330), (170, 350)])


def napkin_holder():
    hx, hy = "Width / 2", HY
    bt = mn("12mm", "0.1 * Height")
    pt = mn("6mm", "0.1 * Depth")
    zs = zz(0.7)

    def plate_(n, y0, y1):
        prof = [[L, plus(bt, "1mm")], [R, plus(bt, "1mm")],
                {"at": [R, zs], "through": [0.0, H]}, [L, zs]]
        return {"name": n, "kind": "extrusion", "normal": "y", "profile": prof, "start": y0,
                "end": y1, "material": MAT, "detail": MEDIUM_FINE}

    gap = minus(hy, plus(pt, "1mm"))
    forms = [block(),
             box("base", L, R, minus(0.0, hy), hy, 0.0, bt, MEDIUM_FINE, MAT),
             plate_("side_front", minus(hy, pt), hy),
             plate_("side_back", minus(0.0, hy), minus(pt, hy)),
             box("napkins", k(-0.42, W), k(0.42, W), minus(0.0, gap), gap, plus(bt, "1mm"),
                 zz(0.8), FINE, FABRIC)]
    return box_family("napkin_holder", "Napkin Holder", forms, (120, 250, 180), (50, 120, 80),
                      (80, 200, 130), [(150, 70, 120), (180, 80, 130), (200, 90, 150)])


def placemat():
    rc = mn("20mm", "0.08 * Depth")
    n = 8
    strips = []
    for i in range(n):
        y0 = k(-0.5 + i / n, D) if i else minus(0.0, HY)
        y1 = minus(k(-0.5 + (i + 1) / n, D), "1mm") if i < n - 1 else HY
        strips.append(box(f"strip_{i + 1}", L, R, y0, y1, 0.0, H, FINE, FABRIC))
    forms = [block(mat=FABRIC), form("mat", rounded("Width / 2", HY, rc), 0.0, H, MEDIUM, FABRIC),
             *strips]
    return box_family("placemat", "Placemat", forms, (300, 500, 450), (250, 380, 300),
                      (2, 8, 3), [(450, 300, 3), (400, 300, 3), (450, 330, 4)])


FAMILIES = [
    ("plate", plate),
    ("soup_plate", soup_plate),
    ("bowl", bowl),
    ("serving_bowl", serving_bowl),
    ("salad_bowl", salad_bowl),
    ("mug", mug),
    ("cup_and_saucer", cup_and_saucer),
    ("drinking_glass", drinking_glass),
    ("wine_glass", wine_glass),
    ("beer_glass", beer_glass),
    ("cocktail_glass", cocktail_glass),
    ("carafe", carafe),
    ("pitcher", pitcher),
    ("teapot", teapot),
    ("kettle", kettle),
    ("cooking_pot", cooking_pot),
    ("frying_pan", frying_pan),
    ("baking_dish", baking_dish),
    ("cutting_board", cutting_board),
    ("knife_block", knife_block),
    ("serving_tray", serving_tray),
    ("storage_jar", storage_jar),
    ("food_container", food_container),
    ("dish_rack", dish_rack),
    ("paper_towel_holder", paper_towel_holder),
    ("napkin_holder", napkin_holder),
    ("placemat", placemat),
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
        print("stale bundled tableware (run scripts/gen_tableware.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

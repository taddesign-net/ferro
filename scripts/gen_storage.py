#!/usr/bin/env python3
"""Write the bundled storage furniture (ADR 0040 wave 3, ADR 0013 §12).

Ladder bookcase, cube storage, three-door and sliding-door wardrobes,
dresser, tall chest, TV stand, entertainment centre, sideboard, display,
file, lateral file, storage and pantry cabinets, kitchen cart, jewellery
armoire, hall tree, shoe rack, coat stand, makeup vanity, toy storage and
planter box into library/standard/furniture/<name>.ffa. The wardrobe and
the bookcase are scripts/gen_furniture.py's; kitchen cabinets are
scripts/gen_casework.py's.

    python3 scripts/gen_storage.py           # write the files
    python3 scripts/gen_storage.py --check   # fail if a file is stale

The furniture frame and helpers of scripts/gen_tables.py: level families,
x the width centred, the back at y = 0 and the depth to +y, z up from the
floor; the Coat Stand is round (Diameter, centre at y = Diameter / 2).
Coarse is one box, medium the carcass, plinth or legs, top, doors, drawer
fronts and shelves, fine the handles, knobs, hinges, castors, plinth kick
boards, slats and mirror glass; a medium part that fine splits shows at
medium only. Handles stand 1 mm proud of the fronts, outside Depth. Parts
stand 1 mm apart. Material is the carcass and shelves, Frame material the
legs, posts and castors, Front material the doors, drawer fronts and bins,
Handle material the handles, knobs, hinges and hooks, Glass material the
glass doors, glass shelves and mirrors. The Cube Storage Unit's columns
and rows and the file cabinets' drawers follow the size (yes / no
parameters with a formula). Types are common nominal sizes in mm named by
size, not checked against a standard; Width, Depth (or Diameter) and
Height have a min and max for flex all.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402
from gen_tables import (  # noqa: E402
    COARSE, D, FINE, FRAME, FRONT, GLASS, H, HANDLE, L, MAT, MEDIUM, MEDIUM_FINE, R, box, disc,
    g, minus, outline, package, plus, times, zero)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"


# ------------------------------------------------------------- helpers

def xform(name, profile, x0, x1, levels, material):
    """An extrusion along x: `profile` in (y, z), from `x0` to `x1`."""
    return {"name": name, "kind": "extrusion", "normal": "x", "profile": profile,
            "start": x0, "end": x1, "material": material, "detail": levels}


def shown(form, by):
    """`form` shown only while the yes / no parameter `by` is true."""
    levels = form.pop("detail")
    form["visible"] = by
    form["detail"] = levels
    return form


def yes_no(name, key, formula):
    """A yes / no parameter `(name, key, formula)` for `make`."""
    return (name, key, formula)


def make(name, label, sizes, defaults, forms, types, switches=()):
    """`package` with the yes / no parameters `switches` appended."""
    doc = package(name, label, sizes, defaults, forms, types)
    base = f"ferro.family.furniture.{name}"
    for p_name, key, formula in switches:
        doc["family"]["parameters"].append({"name": p_name, "key": key, "uid": uid(f"{base}.{key}"),
                                            "scope": "type", "data_type": "bool", "formula": formula})
    return doc


def split(a, b, n, k, gap="2mm"):
    """The `k`-th of `n` equal parts of `a`..`b`, `gap` between parts."""
    step = f"({b} + {gap}) / {n}" if zero(a) else f"({b} - {g(a)} + {gap}) / {n}"
    lo = a if k == 0 else (f"{k} * {step}" if zero(a) else f"{a} + {k} * {step}")
    hi = b if k == n - 1 else (f"{k + 1} * {step} - {gap}" if zero(a) else f"{a} + {k + 1} * {step} - {gap}")
    return lo, hi


def mid(a, b):
    return f"({a} + {g(b)}) / 2"


def bar(name, cx, cz, half="50mm"):
    """A horizontal bar handle 1 mm proud of a front at y = Depth."""
    return box(name, minus(cx, half), plus(cx, half), f"{D} + 1mm", f"{D} + 20mm",
               f"{g(cz)} - 8mm", f"{g(cz)} + 8mm", FINE, HANDLE)


def pull(name, cx, z0, z1, y=D):
    """A vertical pull 1 mm proud of a front whose face is at `y`."""
    return box(name, minus(cx, "8mm"), plus(cx, "8mm"), f"{y} + 1mm", f"{y} + 20mm", z0, z1, FINE, HANDLE)


def knob(name, cx, cz, y=D):
    """A small square knob 1 mm proud of a front whose face is at `y`."""
    return box(name, minus(cx, "12mm"), plus(cx, "12mm"), f"{y} + 1mm", f"{y} + 21mm",
               f"{g(cz)} - 12mm", f"{g(cz)} + 12mm", FINE, HANDLE)


def plinth(x0, x1, y0, y1, h):
    """A plinth block (medium) that fine splits into a core and a kick board
    at its front face."""
    return [box("plinth", x0, x1, y0, y1, 0.0, h, MEDIUM, MAT),
            box("plinth_core", x0, x1, y0, f"{y1} - 19mm", 0.0, h, FINE, MAT),
            box("kick_board", x0, x1, f"{y1} - 18mm", y1, 0.0, h, FINE, MAT)]


def legs(x_in, y0, y1, s, z1, levels=MEDIUM_FINE, mat=FRAME):
    """Four square legs `s` wide, `x_in` in from the sides, between `y0`
    and `y1` front to back, from the floor to `z1`."""
    out = []
    xs = [(f"{L} + {x_in}", f"{L} + {x_in} + {s}"), (f"{R} - {x_in} - {s}", f"{R} - {x_in}")]
    ys = [(y0, plus(y0, s)), (minus(y1, s), y1)]
    n = 0
    for ya, yb in ys:
        for xa, xb in xs:
            n += 1
            out.append(box(f"leg_{n}", xa, xb, ya, yb, 0.0, z1, levels, mat))
    return out


def doors_row(prefix, x0, x1, z0, z1, n, mat=FRONT, levels=MEDIUM_FINE, y0=f"{D} - 20mm", y1=D):
    """`n` doors or drawer fronts side by side, 2 mm apart."""
    out = []
    for k in range(n):
        a, b = split(x0, x1, n, k)
        out.append(box(f"{prefix}_{k + 1}", a, b, y0, y1, z0, z1, levels, mat))
    return out


def carcass(z0, z1, front=f"{D} - 21mm"):
    return box("carcass", L, R, 0.0, front, z0, z1, MEDIUM_FINE, MAT)


def top(t, y1=D):
    return box("top", L, R, 0.0, y1, f"{H} - {t}", H, MEDIUM_FINE, MAT)


# ------------------------------------------------------------ shelving

def ladder_bookcase():
    """Two leaning stiles (the top on the wall, the foot out at Depth) and
    shelves between them from the wall to the stiles' front edge, so they
    get shallower towards the top; fine adds a lip on each shelf."""
    s = "40mm"
    stile = [[f"{D} - {s}", 0.0], [D, 0.0], [s, H], [0.0, H]]
    forms = [outline(),
             xform("stile_left", stile, L, f"{L} + 35mm", MEDIUM_FINE, FRAME),
             xform("stile_right", stile, f"{R} - 35mm", R, MEDIUM_FINE, FRAME)]
    shelves = 5
    for k in range(shelves):
        z0 = f"150mm + {k} * (Height - 400mm) / {shelves - 1}"
        z1 = f"{z0} + 20mm"
        y0 = "10mm"
        y1 = f"Depth - (Depth - {s}) * ({z0}) / Height - 1mm"
        x0, x1 = f"{L} + 36mm", f"{R} - 36mm"
        forms += [
            box(f"shelf_{k + 1}", x0, x1, y0, y1, z0, z1, MEDIUM_FINE, MAT),
            box(f"lip_{k + 1}", x0, x1, f"{g(y1)} - 15mm", y1, f"{z1} + 1mm", f"{z1} + 31mm", FINE, MAT),
        ]
    return make("ladder_bookcase", "Ladder Bookcase", ((450, 1000), (300, 500), (1500, 2200)),
                (600, 350, 1800), forms,
                [(600, 350, 1800), (800, 400, 1800), (600, 350, 2000), (800, 450, 2000)])


def grid_pitch(size, base, cuts):
    """`(size - base) / n` with n = 2, 3, 4 by the two `cuts` (mm) of `size`."""
    a, b = cuts
    span = f"({size} - {base})"
    return f"if({size} < {a}mm, {span} / 2, if({size} < {b}mm, {span} / 3, {span} / 4))"


def cube_storage():
    """A frame on feet, open cubes 2 to 4 wide and high (by Width and
    Height), a back panel; fine adds a fabric bin in each bottom cube."""
    t = "18mm"
    p = grid_pitch("Width", t, (950, 1330))
    q = grid_pitch("Height", "49mm", (950, 1330))
    bx = lambda k: f"{L} + 9mm + {k} * {g(p)}" if k else f"{L} + 9mm"
    bz = lambda j: f"40mm + {j} * {g(q)}" if j else "40mm"
    col = {2: "Third column", 3: "Fourth column"}
    row = {2: "Third row", 3: "Fourth row"}
    forms = [outline()]
    for n, (x, y) in enumerate([(f"{L} + 40mm", "47mm"), (f"{R} - 40mm", "47mm"),
                                (f"{L} + 40mm", f"{D} - 40mm"), (f"{R} - 40mm", f"{D} - 40mm")]):
        forms.append(disc(f"foot_{n + 1}", x, y, "20mm", 0.0, "30mm", MEDIUM_FINE, FRAME))
    forms += [
        box("back_panel", L, R, 0.0, "6mm", "31mm", H, MEDIUM_FINE, MAT),
        box("bottom", L, R, "7mm", D, "31mm", "49mm", MEDIUM_FINE, MAT),
        box("top", L, R, "7mm", D, f"{H} - {t}", H, MEDIUM_FINE, MAT),
        box("side_left", L, f"{L} + {t}", "7mm", D, "50mm", f"{H} - 19mm", MEDIUM_FINE, MAT),
        box("side_right", f"{R} - {t}", R, "7mm", D, "50mm", f"{H} - 19mm", MEDIUM_FINE, MAT),
    ]
    for k in range(1, 4):
        f = box(f"divider_{k}", f"{bx(k)} - 9mm", f"{bx(k)} + 9mm", "7mm", D, "50mm", f"{H} - 19mm",
                MEDIUM_FINE, MAT)
        forms.append(shown(f, col[k]) if k in col else f)
    for c in range(4):
        for j in range(1, 4):
            f = box(f"shelf_{c + 1}_{j}", f"{bx(c)} + 10mm", f"{bx(c + 1)} - 10mm", "7mm", D,
                    f"{bz(j)} - 9mm", f"{bz(j)} + 9mm", MEDIUM_FINE, MAT)
            need = [n for n in (col.get(c), row.get(j)) if n]
            if len(need) == 2:
                need = [f"{col[c]} {row[j].lower()}"]
            forms.append(shown(f, need[0]) if need else f)
        f = box(f"bin_{c + 1}", f"{bx(c)} + 12mm", f"{bx(c + 1)} - 12mm", "27mm", f"{D} - 5mm", "50mm",
                f"{bz(1)} - 60mm", FINE, FRONT)
        forms.append(shown(f, col[c]) if c in col else f)
    switches = [
        yes_no("Third column", "family.third_column", "not (Width < 950mm)"),
        yes_no("Fourth column", "family.fourth_column", "not (Width < 1330mm)"),
        yes_no("Third row", "family.third_row", "not (Height < 950mm)"),
        yes_no("Fourth row", "family.fourth_row", "not (Height < 1330mm)"),
    ]
    for cn, cf in (("Third column", "not (Width < 950mm)"), ("Fourth column", "not (Width < 1330mm)")):
        for rn, rf in (("Third row", "not (Height < 950mm)"), ("Fourth row", "not (Height < 1330mm)")):
            key = f"family.{cn.lower().replace(' ', '_')}_{rn.lower().replace(' ', '_')}"
            switches.append(yes_no(f"{cn} {rn.lower()}", key, f"{cf} and {rf}"))
    return make("cube_storage", "Cube Storage Unit", ((700, 1500), (300, 450), (700, 1500)),
                (1130, 390, 1130), forms,
                [(770, 390, 770), (770, 390, 1470), (1130, 390, 1130), (1470, 390, 770),
                 (1470, 390, 1470)], switches)


def shoe_rack():
    """Ladder ends (posts and rails at fine, a panel at medium) and three
    tiers, boards at medium and slats at fine."""
    forms = [outline()]
    tiers = [("60mm", "78mm"), (f"{H} / 2 - 9mm", f"{H} / 2 + 9mm"), (f"{H} - 18mm", H)]
    for side, (x0, x1) in (("left", (L, f"{L} + 30mm")), ("right", (f"{R} - 30mm", R))):
        forms.append(box(f"end_{side}", x0, x1, 0.0, D, 0.0, H, MEDIUM, FRAME))
        forms += [box(f"post_{side}_back", x0, x1, 0.0, "30mm", 0.0, H, FINE, FRAME),
                  box(f"post_{side}_front", x0, x1, f"{D} - 30mm", D, 0.0, H, FINE, FRAME)]
        for k, (z0, z1) in enumerate(tiers):
            forms.append(box(f"rail_{side}_{k + 1}", x0, x1, "31mm", f"{D} - 31mm", z0, z1, FINE, FRAME))
    slats = 3
    for k, (z0, z1) in enumerate(tiers):
        x0, x1 = f"{L} + 31mm", f"{R} - 31mm"
        forms.append(box(f"tier_{k + 1}", x0, x1, 0.0, D, z0, z1, MEDIUM, MAT))
        for s in range(slats):
            y0, y1 = split(0.0, D, slats, s, gap="15mm")
            forms.append(box(f"slat_{k + 1}_{s + 1}", x0, x1, y0, y1, z0, z1, FINE, MAT))
    return make("shoe_rack", "Shoe Rack", ((500, 1200), (250, 400), (400, 1000)), (800, 300, 500), forms,
                [(600, 300, 500), (800, 300, 500), (800, 300, 800), (1000, 350, 800)])


# ------------------------------------------------------------ wardrobes

def three_door_wardrobe():
    forms = [outline(), *plinth(f"{L} + 30mm", f"{R} - 30mm", "30mm", f"{D} - 71mm", "80mm"),
             carcass("81mm", f"{H} - 41mm"), top("40mm"),
             *doors_row("door", f"{L} + 2mm", f"{R} - 2mm", "83mm", f"{H} - 43mm", 3)]
    zs = (f"{H} / 2 - 150mm", f"{H} / 2 + 250mm")
    for k, x in enumerate([f"{R} - (Width - 2mm) * 2 / 3 - 40mm", f"{R} - (Width - 2mm) / 3 - 40mm",
                           f"{R} - (Width - 2mm) / 3 + 40mm"]):
        forms.append(pull(f"pull_{k + 1}", x, *zs))
    return make("three_door_wardrobe", "Three-Door Wardrobe", ((1200, 2000), (550, 650), (1800, 2400)),
                (1500, 600, 2100), forms,
                [(1350, 600, 2000), (1500, 600, 2100), (1500, 600, 2200), (1800, 600, 2200),
                 (2000, 600, 2400)])


def sliding_wardrobe():
    """A carcass between a base and a header; two sliding doors on two
    tracks overlap 100 mm at the middle; fine adds pulls and a mirror on
    the front door."""
    forms = [
        outline(),
        box("base", L, R, 0.0, D, 0.0, "40mm", MEDIUM_FINE, MAT),
        box("header", L, R, 0.0, D, f"{H} - 40mm", H, MEDIUM_FINE, MAT),
        box("carcass", L, R, 0.0, f"{D} - 61mm", "41mm", f"{H} - 41mm", MEDIUM_FINE, MAT),
        box("jamb_left", L, f"{L} + 19mm", f"{D} - 60mm", D, "41mm", f"{H} - 41mm", MEDIUM_FINE, MAT),
        box("jamb_right", f"{R} - 19mm", R, f"{D} - 60mm", D, "41mm", f"{H} - 41mm", MEDIUM_FINE, MAT),
        box("door_back", f"{L} + 20mm", "50mm", f"{D} - 60mm", f"{D} - 41mm", "42mm", f"{H} - 42mm",
            MEDIUM_FINE, FRONT),
        box("door_front", "-50mm", f"{R} - 20mm", f"{D} - 39mm", f"{D} - 20mm", "42mm", f"{H} - 42mm",
            MEDIUM_FINE, FRONT),
        box("mirror", "-20mm", f"{R} - 80mm", f"{D} - 19mm", f"{D} - 14mm", "200mm", f"{H} - 200mm", FINE,
            GLASS),
        pull("pull_back", f"{L} + 50mm", f"{H} / 2 - 200mm", f"{H} / 2 + 200mm", y=f"{D} - 41mm"),
        pull("pull_front", f"{R} - 50mm", f"{H} / 2 - 200mm", f"{H} / 2 + 200mm", y=f"{D} - 20mm"),
    ]
    return make("sliding_wardrobe", "Sliding-Door Wardrobe", ((1200, 2400), (600, 700), (2000, 2400)),
                (1800, 650, 2200), forms,
                [(1500, 650, 2100), (1800, 650, 2200), (2000, 650, 2200), (2400, 650, 2400)])


# ------------------------------------------------------------ chests

def drawer_stack(z0, z1, rows, split_top=True, handle=bar):
    """Drawer fronts in `rows` rows from `z0` to `z1`, the top row split in
    two when `split_top`; one handle on each narrow front, two on a wide
    one."""
    out = []
    x0, x1 = f"{L} + 2mm", f"{R} - 2mm"
    for j in range(rows):
        a, b = split(z0, z1, rows, j)
        cz = mid(a, b)
        if split_top and j == rows - 1:
            out += doors_row(f"drawer_{j + 1}", x0, x1, a, b, 2)
            out += [handle(f"handle_{j + 1}_1", "-Width / 4", cz), handle(f"handle_{j + 1}_2", "Width / 4", cz)]
        else:
            out.append(box(f"drawer_{j + 1}", x0, x1, f"{D} - 20mm", D, a, b, MEDIUM_FINE, FRONT))
            out += [handle(f"handle_{j + 1}_1", "-Width / 4", cz), handle(f"handle_{j + 1}_2", "Width / 4", cz)]
    return out


def dresser():
    forms = [outline(), top("25mm"), carcass("101mm", f"{H} - 26mm"),
             *legs("20mm", "20mm", f"{D} - 41mm", "40mm", "100mm"),
             *drawer_stack("103mm", f"{H} - 28mm", 4)]
    return make("dresser", "Dresser", ((900, 1800), (400, 550), (700, 1000)), (1200, 500, 800), forms,
                [(1000, 450, 800), (1200, 500, 800), (1400, 500, 850), (1600, 500, 900)])


def tall_chest():
    forms = [outline(), top("25mm"), carcass("81mm", f"{H} - 26mm"),
             *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 41mm", "80mm"),
             *drawer_stack("83mm", f"{H} - 28mm", 5, handle=knob)]
    return make("tall_chest", "Tall Chest of Drawers", ((500, 1000), (400, 550), (1000, 1600)),
                (800, 450, 1200), forms,
                [(600, 450, 1200), (800, 450, 1200), (800, 500, 1400), (900, 500, 1500)])


def sideboard():
    dz = f"{H} - 178mm"
    forms = [outline(), top("25mm"), carcass("151mm", f"{H} - 26mm"),
             *legs("30mm", "30mm", f"{D} - 51mm", "40mm", "150mm"),
             *doors_row("drawer", f"{L} + 2mm", f"{R} - 2mm", dz, f"{H} - 28mm", 3),
             *doors_row("door", f"{L} + 2mm", f"{R} - 2mm", "153mm", f"{dz} - 2mm", 3)]
    for k in range(3):
        a, b = split(f"{L} + 2mm", f"{R} - 2mm", 3, k)
        forms.append(bar(f"drawer_handle_{k + 1}", mid(a, b), f"{H} - 103mm"))
        forms.append(bar(f"door_handle_{k + 1}", mid(a, b), f"{dz} - 60mm", half="40mm"))
    return make("sideboard", "Sideboard", ((1200, 2200), (400, 550), (750, 950)), (1600, 450, 850), forms,
                [(1400, 450, 800), (1600, 450, 850), (1800, 500, 850), (2000, 500, 900)])


# ------------------------------------------------------------ media

def tv_stand():
    """A low carcass on legs: doors left and right, an open shelf between
    them behind a back panel."""
    t = "18mm"
    third = "Width / 6"
    yi = f"{D} - 21mm"
    forms = [
        outline(),
        *legs("30mm", "30mm", f"{D} - 51mm", "40mm", "120mm"),
        box("bottom", L, R, 0.0, yi, "121mm", "139mm", MEDIUM_FINE, MAT),
        top(t),
        box("side_left", L, f"{L} + {t}", 0.0, yi, "140mm", f"{H} - 19mm", MEDIUM_FINE, MAT),
        box("side_right", f"{R} - {t}", R, 0.0, yi, "140mm", f"{H} - 19mm", MEDIUM_FINE, MAT),
        box("divider_left", f"-{third} - 9mm", f"-{third} + 9mm", 0.0, yi, "140mm", f"{H} - 19mm",
            MEDIUM_FINE, MAT),
        box("divider_right", f"{third} - 9mm", f"{third} + 9mm", 0.0, yi, "140mm", f"{H} - 19mm",
            MEDIUM_FINE, MAT),
        box("back_panel", f"-{third} + 10mm", f"{third} - 10mm", 0.0, "6mm", "140mm", f"{H} - 19mm",
            MEDIUM_FINE, MAT),
        box("shelf", f"-{third} + 10mm", f"{third} - 10mm", "7mm", yi, f"(Height + 121mm) / 2 - 9mm",
            f"(Height + 121mm) / 2 + 9mm", MEDIUM_FINE, MAT),
        box("door_left", f"{L} + 2mm", f"-{third} - 1mm", f"{D} - 20mm", D, "123mm", f"{H} - 20mm",
            MEDIUM_FINE, FRONT),
        box("door_right", f"{third} + 1mm", f"{R} - 2mm", f"{D} - 20mm", D, "123mm", f"{H} - 20mm",
            MEDIUM_FINE, FRONT),
        bar("handle_left", f"-{third} - 60mm", f"{H} - 60mm", half="8mm"),
        bar("handle_right", f"{third} + 60mm", f"{H} - 60mm", half="8mm"),
    ]
    return make("tv_stand", "TV Stand", ((1000, 2400), (350, 500), (400, 650)), (1500, 400, 500), forms,
                [(1200, 400, 500), (1500, 400, 500), (1800, 450, 500), (2000, 450, 550)])


def entertainment_center():
    """A base console across the width, a tower with a door at each end,
    a bridge shelf between the towers' tops and a back panel for the TV."""
    tw = "0.2 * Width"
    cz = "500mm"
    yt = f"{D} - 121mm"
    forms = [
        outline(),
        *plinth(f"{L} + 30mm", f"{R} - 30mm", "30mm", f"{D} - 71mm", "80mm"),
        box("console", L, R, 0.0, f"{D} - 21mm", "81mm", cz, MEDIUM_FINE, MAT),
        *doors_row("console_front", f"{L} + 2mm", f"{R} - 2mm", "83mm", f"{cz} - 2mm", 4),
        box("tower_left", L, f"{L} + {tw}", 0.0, yt, f"{cz} + 1mm", H, MEDIUM_FINE, MAT),
        box("tower_right", f"{R} - {tw}", R, 0.0, yt, f"{cz} + 1mm", H, MEDIUM_FINE, MAT),
        box("tower_door_left", f"{L} + 2mm", f"{L} + {tw} - 2mm", f"{D} - 120mm", f"{D} - 100mm",
            f"{cz} + 3mm", f"{H} - 2mm", MEDIUM_FINE, FRONT),
        box("tower_door_right", f"{R} - {tw} + 2mm", f"{R} - 2mm", f"{D} - 120mm", f"{D} - 100mm",
            f"{cz} + 3mm", f"{H} - 2mm", MEDIUM_FINE, FRONT),
        box("bridge", f"{L} + {tw} + 1mm", f"{R} - {tw} - 1mm", 0.0, f"{D} - 150mm", f"{H} - 250mm", H,
            MEDIUM_FINE, MAT),
        box("back_panel", f"{L} + {tw} + 1mm", f"{R} - {tw} - 1mm", 0.0, "18mm", f"{cz} + 1mm",
            f"{H} - 251mm", MEDIUM_FINE, MAT),
        box("media_shelf", f"{L} + {tw} + 101mm", f"{R} - {tw} - 101mm", "19mm", "300mm", f"{cz} + 300mm",
            f"{cz} + 318mm", FINE, MAT),
        pull("tower_pull_left", f"{L} + {tw} - 40mm", f"{cz} + 600mm", f"{cz} + 900mm", y=f"{D} - 100mm"),
        pull("tower_pull_right", f"{R} - {tw} + 40mm", f"{cz} + 600mm", f"{cz} + 900mm", y=f"{D} - 100mm"),
    ]
    for k in range(4):
        a, b = split(f"{L} + 2mm", f"{R} - 2mm", 4, k)
        forms.append(bar(f"console_handle_{k + 1}", mid(a, b), f"{cz} - 60mm"))
    return make("entertainment_center", "Entertainment Centre", ((2000, 3600), (400, 550), (1800, 2400)),
                (2600, 450, 2000), forms,
                [(2200, 450, 2000), (2600, 450, 2000), (3000, 500, 2200), (3400, 500, 2200)])


# ------------------------------------------------------------ cabinets

def glass_door(name, x0, x1, z0, z1, y0, y1):
    """A glass door: one glass panel at medium; a frame of four rails and
    an inset pane at fine."""
    w = "50mm"
    return [
        box(name, x0, x1, y0, y1, z0, z1, MEDIUM, GLASS),
        box(f"{name}_stile_a", x0, f"{g(x0)} + {w}", y0, y1, z0, z1, FINE, FRONT),
        box(f"{name}_stile_b", f"{g(x1)} - {w}", x1, y0, y1, z0, z1, FINE, FRONT),
        box(f"{name}_rail_bottom", f"{g(x0)} + 51mm", f"{g(x1)} - 51mm", y0, y1, z0, f"{g(z0)} + {w}", FINE,
            FRONT),
        box(f"{name}_rail_top", f"{g(x0)} + 51mm", f"{g(x1)} - 51mm", y0, y1, f"{g(z1)} - {w}", z1, FINE,
            FRONT),
        box(f"{name}_pane", f"{g(x0)} + 51mm", f"{g(x1)} - 51mm", f"{g(y0)} + 6mm", f"{g(y1)} - 6mm",
            f"{g(z0)} + 51mm", f"{g(z1)} - 51mm", FINE, GLASS),
    ]


def display_cabinet():
    yi = f"{D} - 21mm"
    zt = f"{H} - 31mm"
    forms = [
        outline(),
        *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 41mm", "80mm"),
        box("bottom", L, R, 0.0, yi, "81mm", "119mm", MEDIUM_FINE, MAT),
        top("30mm"),
        box("side_left", L, f"{L} + 20mm", 0.0, yi, "120mm", zt, MEDIUM_FINE, MAT),
        box("side_right", f"{R} - 20mm", R, 0.0, yi, "120mm", zt, MEDIUM_FINE, MAT),
        box("back_panel", f"{L} + 21mm", f"{R} - 21mm", 0.0, "10mm", "120mm", zt, MEDIUM_FINE, MAT),
    ]
    for k in range(1, 4):
        z = f"120mm + {k} * (Height - 151mm) / 4"
        forms.append(box(f"glass_shelf_{k}", f"{L} + 21mm", f"{R} - 21mm", "11mm", f"{D} - 22mm", f"{z} - 4mm",
                         f"{z} + 4mm", MEDIUM_FINE, GLASS))
    for k, side in enumerate(("left", "right")):
        a, b = split(f"{L} + 2mm", f"{R} - 2mm", 2, k)
        forms += glass_door(f"door_{side}", a, b, "83mm", f"{H} - 33mm", f"{D} - 20mm", D)
    forms += [knob("knob_left", "-30mm", f"{H} / 2"), knob("knob_right", "30mm", f"{H} / 2")]
    return make("display_cabinet", "Display Cabinet", ((600, 1200), (350, 500), (1600, 2100)),
                (1000, 400, 1800), forms,
                [(800, 400, 1800), (1000, 400, 1800), (1000, 450, 2000), (1200, 450, 2000)])


def file_drawers(base, wide):
    """2, 3 or 4 drawer fronts by Height (from `base` up), each with a
    handle and a label holder; the third and fourth shown by a yes / no."""
    pitch = grid_pitch("Height", base, (870, 1180))
    out = []
    shows = {2: "Third drawer", 3: "Fourth drawer"}
    for k in range(4):
        z0 = f"{base} + {k} * {g(pitch)}" if k else base
        z1 = f"{base} + {k + 1} * {g(pitch)} - 2mm"
        parts = [
            box(f"drawer_{k + 1}", f"{L} + 2mm", f"{R} - 2mm", f"{D} - 20mm", D, f"{z0} + 2mm", z1, MEDIUM_FINE,
                FRONT),
            bar(f"handle_{k + 1}", 0.0, f"{z0} + 0.65 * {g(pitch)}", half="150mm" if wide else "80mm"),
            box(f"label_{k + 1}", "-40mm", "40mm", f"{D} + 1mm", f"{D} + 4mm", f"{z0} + 0.65 * {g(pitch)} + 20mm",
                f"{z0} + 0.65 * {g(pitch)} + 45mm", FINE, HANDLE),
        ]
        out += [shown(p, shows[k]) if k in shows else p for p in parts]
    out.append(box("lock", f"{R} - 50mm", f"{R} - 30mm", f"{D} + 1mm", f"{D} + 11mm", f"{H} - 50mm",
                   f"{H} - 30mm", FINE, HANDLE))
    return out


FILE_SWITCHES = [yes_no("Third drawer", "family.third_drawer", "not (Height < 870mm)"),
                 yes_no("Fourth drawer", "family.fourth_drawer", "not (Height < 1180mm)")]


def file_cabinet():
    forms = [outline(), *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 41mm", "30mm"),
             carcass("31mm", H), *file_drawers("31mm", False)]
    return make("file_cabinet", "Vertical File Cabinet", ((380, 500), (450, 700), (650, 1450)),
                (400, 620, 1020), forms,
                [(400, 620, 710), (400, 620, 1020), (400, 620, 1330), (470, 620, 710), (470, 620, 1330)],
                FILE_SWITCHES)


def lateral_file_cabinet():
    forms = [outline(), *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 41mm", "30mm"),
             carcass("31mm", H), *file_drawers("31mm", True)]
    return make("lateral_file_cabinet", "Lateral File Cabinet", ((750, 1200), (400, 500), (650, 1450)),
                (900, 460, 1020), forms,
                [(800, 460, 710), (900, 460, 1020), (900, 460, 1330), (1050, 460, 1020)], FILE_SWITCHES)


def hinges(prefix, x, z0, z1):
    """Two hinge knuckles 1 mm proud of a door at its edge `x`."""
    return [box(f"{prefix}_{n + 1}", f"{g(x)} - 6mm", f"{g(x)} + 6mm", f"{D} + 1mm", f"{D} + 13mm", a, b, FINE,
                HANDLE) for n, (a, b) in enumerate([(f"{z0} + 100mm", f"{z0} + 180mm"),
                                                    (f"{z1} - 180mm", f"{z1} - 100mm")])]


def storage_cabinet():
    z0, z1 = "62mm", f"{H} - 2mm"
    forms = [outline(), *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 41mm", "60mm"),
             carcass("61mm", H), *doors_row("door", f"{L} + 2mm", f"{R} - 2mm", z0, z1, 2),
             pull("pull_left", "-30mm", f"{H} / 2 - 150mm", f"{H} / 2 + 150mm"),
             pull("pull_right", "30mm", f"{H} / 2 - 150mm", f"{H} / 2 + 150mm"),
             box("lock", "-6mm", "6mm", f"{D} + 1mm", f"{D} + 11mm", f"{H} / 2 + 180mm", f"{H} / 2 + 200mm", FINE,
                 HANDLE),
             *hinges("hinge_left", f"{L} + 15mm", z0, z1), *hinges("hinge_right", f"{R} - 15mm", z0, z1)]
    return make("storage_cabinet", "Tall Storage Cabinet", ((600, 1200), (400, 600), (1500, 2100)),
                (900, 450, 1950), forms,
                [(800, 400, 1800), (900, 450, 1800), (900, 450, 1950), (1000, 450, 1950), (1200, 500, 2000)])


def pantry_cabinet():
    """Tall doors above and short doors below, two each, on a plinth."""
    cut = "0.45 * Height"
    forms = [outline(), *plinth(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 71mm", "100mm"),
             carcass("101mm", H),
             *doors_row("door_lower", f"{L} + 2mm", f"{R} - 2mm", "103mm", f"{cut} - 1mm", 2),
             *doors_row("door_upper", f"{L} + 2mm", f"{R} - 2mm", f"{cut} + 1mm", f"{H} - 2mm", 2),
             pull("pull_lower_left", "-30mm", f"{cut} - 250mm", f"{cut} - 50mm"),
             pull("pull_lower_right", "30mm", f"{cut} - 250mm", f"{cut} - 50mm"),
             pull("pull_upper_left", "-30mm", f"{cut} + 50mm", f"{cut} + 250mm"),
             pull("pull_upper_right", "30mm", f"{cut} + 50mm", f"{cut} + 250mm")]
    return make("pantry_cabinet", "Pantry Cabinet", ((400, 900), (400, 650), (1800, 2400)), (600, 580, 2100),
                forms, [(450, 580, 2100), (600, 580, 2100), (600, 580, 2250), (800, 580, 2250)])


# ------------------------------------------------------------ small storage

def wheel(name, cx, cy, r, half):
    """A castor wheel: a disc of radius `r` about a horizontal axis along x
    at (`cy`, `r`), `half` each side of `cx`."""
    k = times("0.70710678", r)
    cz = r
    profile = [
        {"at": [cy, 0.0], "through": [plus(cy, k), minus(cz, k)]},
        {"at": [plus(cy, r), cz], "through": [plus(cy, k), plus(cz, k)]},
        {"at": [cy, f"2 * {g(r)}"], "through": [minus(cy, k), plus(cz, k)]},
        {"at": [minus(cy, r), cz], "through": [minus(cy, k), minus(cz, k)]},
    ]
    return xform(name, profile, f"{g(cx)} - {half}", f"{g(cx)} + {half}", FINE, FRAME)


def castors(xs, ys, top):
    """A castor under each (x, y): a block at medium, a wheel and a fork
    at fine; the castor stands from the floor to `top`."""
    out = []
    n = 0
    for y in ys:
        for x in xs:
            n += 1
            out += [box(f"castor_{n}", f"{g(x)} - 15mm", f"{g(x)} + 15mm", f"{g(y)} - 35mm", f"{g(y)} + 35mm", 0.0,
                        top, MEDIUM, FRAME),
                    wheel(f"wheel_{n}", x, y, "35mm", "12mm"),
                    box(f"fork_{n}", f"{g(x)} - 15mm", f"{g(x)} + 15mm", f"{g(y)} - 20mm", f"{g(y)} + 20mm",
                        "71mm", top, FINE, FRAME)]
    return out


def kitchen_cart():
    """A worktop over four posts on castors, a drawer under the top, two
    shelves and a towel bar on the right."""
    p0 = "101mm"
    xa, xb = f"{L} + 40mm", f"{R} - 80mm"
    ya, yb = "40mm", f"{D} - 80mm"
    forms = [outline(), top("30mm"),
             *castors([f"{L} + 60mm", f"{R} - 60mm"], ["60mm", f"{D} - 60mm"], "100mm")]
    n = 0
    for y in (ya, yb):
        for x in (xa, xb):
            n += 1
            forms.append(box(f"post_{n}", x, f"{x} + 40mm", y, f"{y} + 40mm", p0, f"{H} - 31mm", MEDIUM_FINE,
                             FRAME))
    xi0, xi1 = f"{L} + 81mm", f"{R} - 81mm"
    forms += [
        box("shelf_lower", xi0, xi1, "40mm", f"{D} - 40mm", "200mm", "218mm", MEDIUM_FINE, MAT),
        box("shelf_middle", xi0, xi1, "40mm", f"{D} - 40mm", f"{H} / 2 - 9mm", f"{H} / 2 + 9mm", MEDIUM_FINE,
            MAT),
        box("drawer_box", xi0, xi1, "40mm", f"{D} - 21mm", f"{H} - 160mm", f"{H} - 31mm", MEDIUM_FINE, MAT),
        box("drawer_front", f"{L} + 82mm", f"{R} - 82mm", f"{D} - 20mm", D, f"{H} - 158mm", f"{H} - 33mm",
            MEDIUM_FINE, FRONT),
        bar("drawer_handle", 0.0, f"{H} - 95mm"),
        box("towel_bar", f"{R} - 30mm", f"{R} - 14mm", "81mm", f"{D} - 81mm", f"{H} - 100mm", f"{H} - 84mm",
            FINE, HANDLE),
        box("towel_bracket_back", f"{R} - 39mm", f"{R} - 31mm", "60mm", "80mm", f"{H} - 100mm", f"{H} - 84mm",
            FINE, HANDLE),
        box("towel_bracket_front", f"{R} - 39mm", f"{R} - 31mm", f"{D} - 80mm", f"{D} - 60mm", f"{H} - 100mm",
            f"{H} - 84mm", FINE, HANDLE),
    ]
    return make("kitchen_cart", "Kitchen Cart", ((600, 1200), (400, 600), (850, 950)), (800, 500, 900), forms,
                [(600, 400, 900), (800, 500, 900), (1000, 500, 900), (1200, 600, 900)])


def jewellery_armoire():
    """A tall narrow chest on legs: a stack of small drawers, a swing door
    on each side and a lift-up lid; fine adds knobs and the lid's top."""
    zl = f"{H} - 80mm"
    forms = [
        outline(),
        *legs("25mm", "25mm", f"{D} - 46mm", "30mm", "150mm"),
        box("carcass", f"{L} + 21mm", f"{R} - 21mm", 0.0, f"{D} - 21mm", "151mm", f"{zl} - 1mm", MEDIUM_FINE,
            MAT),
        box("side_door_left", L, f"{L} + 20mm", "20mm", f"{D} - 41mm", "153mm", f"{zl} - 3mm", MEDIUM_FINE,
            FRONT),
        box("side_door_right", f"{R} - 20mm", R, "20mm", f"{D} - 41mm", "153mm", f"{zl} - 3mm", MEDIUM_FINE,
            FRONT),
        box("lid", L, R, 0.0, D, zl, H, MEDIUM, MAT),
        box("lid_base", L, R, 0.0, D, zl, f"{H} - 21mm", FINE, MAT),
        box("lid_top", f"{L} + 10mm", f"{R} - 10mm", "10mm", f"{D} - 10mm", f"{H} - 20mm", H, FINE, MAT),
        box("side_knob_left", f"{L} - 15mm", f"{L} - 1mm", f"{D} - 81mm", f"{D} - 61mm", f"{H} / 2 - 10mm",
            f"{H} / 2 + 10mm", FINE, HANDLE),
        box("side_knob_right", f"{R} + 1mm", f"{R} + 15mm", f"{D} - 81mm", f"{D} - 61mm", f"{H} / 2 - 10mm",
            f"{H} / 2 + 10mm", FINE, HANDLE),
    ]
    rows = 6
    for j in range(rows):
        a, b = split("153mm", f"{zl} - 3mm", rows, j)
        forms += [box(f"drawer_{j + 1}", f"{L} + 23mm", f"{R} - 23mm", f"{D} - 20mm", D, a, b, MEDIUM_FINE,
                      FRONT),
                  knob(f"knob_{j + 1}", 0.0, mid(a, b))]
    return make("jewellery_armoire", "Jewellery Armoire", ((350, 600), (300, 450), (1000, 1500)),
                (450, 350, 1200), forms, [(400, 350, 1050), (450, 350, 1200), (500, 400, 1300)])


def hall_tree():
    """Side panels full depth up to the seat and narrow above, a bench with
    drawers and an open shoe shelf, a back panel with a mirror, and a top
    shelf; fine adds hooks above the mirror and drawer knobs."""
    seat = "500mm"
    side = [[0.0, 0.0], [D, 0.0], [D, seat], ["150mm", seat], ["150mm", f"{H} - 61mm"], [0.0, f"{H} - 61mm"]]
    xi0, xi1 = f"{L} + 26mm", f"{R} - 26mm"
    forms = [
        outline(),
        xform("side_left", side, L, f"{L} + 25mm", MEDIUM_FINE, MAT),
        xform("side_right", side, f"{R} - 25mm", R, MEDIUM_FINE, MAT),
        box("shoe_shelf", xi0, xi1, 0.0, D, "80mm", "98mm", MEDIUM_FINE, MAT),
        box("drawer_box", xi0, xi1, 0.0, f"{D} - 21mm", "340mm", f"{seat} - 41mm", MEDIUM_FINE, MAT),
        box("seat", xi0, xi1, 0.0, D, f"{seat} - 40mm", seat, MEDIUM_FINE, MAT),
        *doors_row("drawer", f"{L} + 27mm", f"{R} - 27mm", "342mm", f"{seat} - 43mm", 2),
        box("back_panel", xi0, xi1, 0.0, "18mm", f"{seat} + 1mm", f"{H} - 61mm", MEDIUM_FINE, MAT),
        box("top_shelf", L, R, 0.0, "250mm", f"{H} - 60mm", H, MEDIUM_FINE, MAT),
        box("mirror", "-Width / 4", "Width / 4", "19mm", "25mm", f"0.55 * {H}", f"{H} - 250mm", MEDIUM_FINE,
            GLASS),
        knob("knob_1", "-Width / 4", "400mm"),
        knob("knob_2", "Width / 4", "400mm"),
    ]
    for k in range(1, 5):
        x = f"{L} + {k} * Width / 5"
        forms += [box(f"hook_{k}", f"{x} - 8mm", f"{x} + 8mm", "19mm", "90mm", f"{H} - 220mm", f"{H} - 200mm",
                      FINE, HANDLE),
                  box(f"hook_tip_{k}", f"{x} - 8mm", f"{x} + 8mm", "70mm", "90mm", f"{H} - 199mm", f"{H} - 160mm",
                      FINE, HANDLE)]
    return make("hall_tree", "Hall Tree", ((600, 1200), (350, 450), (1700, 2000)), (900, 400, 1850), forms,
                [(700, 400, 1800), (900, 400, 1850), (1000, 450, 1900), (1200, 450, 1950)])


def coat_stand():
    """A round base, a pole and a top knob; fine splits the pole at a hub
    carrying four hooks."""
    rad, cy = "Diameter / 2", "Diameter / 2"
    hub0, hub1 = f"{H} - 400mm", f"{H} - 340mm"
    forms = [
        disc("body", 0.0, cy, rad, 0.0, H, COARSE, MAT),
        disc("base", 0.0, cy, rad, 0.0, "30mm", MEDIUM_FINE, FRAME),
        disc("pole", 0.0, cy, "20mm", "31mm", f"{H} - 31mm", MEDIUM, MAT),
        disc("pole_lower", 0.0, cy, "20mm", "31mm", f"{hub0} - 1mm", FINE, MAT),
        disc("hub", 0.0, cy, "35mm", hub0, hub1, FINE, MAT),
        disc("pole_upper", 0.0, cy, "20mm", f"{hub1} + 1mm", f"{H} - 31mm", FINE, MAT),
        disc("knob", 0.0, cy, "30mm", f"{H} - 30mm", H, MEDIUM_FINE, MAT),
    ]
    arms = {"right": ("36mm", "150mm", f"{cy} - 8mm", f"{cy} + 8mm"),
            "left": ("-150mm", "-36mm", f"{cy} - 8mm", f"{cy} + 8mm"),
            "back": ("-8mm", "8mm", f"{cy} + 36mm", f"{cy} + 150mm"),
            "front": ("-8mm", "8mm", f"{cy} - 150mm", f"{cy} - 36mm")}
    tips = {"right": ("131mm", "150mm", f"{cy} - 8mm", f"{cy} + 8mm"),
            "left": ("-150mm", "-131mm", f"{cy} - 8mm", f"{cy} + 8mm"),
            "back": ("-8mm", "8mm", f"{cy} + 131mm", f"{cy} + 150mm"),
            "front": ("-8mm", "8mm", f"{cy} - 150mm", f"{cy} - 131mm")}
    for side, (x0, x1, y0, y1) in arms.items():
        forms.append(box(f"hook_{side}", x0, x1, y0, y1, f"{hub0} + 10mm", f"{hub0} + 30mm", FINE, HANDLE))
        a, b, c, d = tips[side]
        forms.append(box(f"hook_tip_{side}", a, b, c, d, f"{hub0} + 31mm", f"{hub0} + 80mm", FINE, HANDLE))
    return make("coat_stand", "Coat Stand", ((350, 600), (1650, 1950)), (450, 1800), forms,
                [(400, 1750), (450, 1800), (500, 1800), (500, 1900)])


def makeup_vanity():
    """A table with a drawer box and three fronts, and a framed mirror on
    the back of the top; fine splits the frame round a glass pane."""
    zt = "750mm"
    under = f"{zt} - 26mm"
    m0, m1 = f"{zt} + 1mm", H
    mx = "0.3 * Width"
    forms = [
        outline(),
        box("top", L, R, 0.0, D, f"{zt} - 25mm", zt, MEDIUM_FINE, MAT),
        *legs("0mm", 0.0, D, "40mm", under),
        box("drawer_box", f"{L} + 41mm", f"{R} - 41mm", "20mm", f"{D} - 41mm", "600mm", f"{under} - 1mm",
            MEDIUM_FINE, MAT),
        *doors_row("drawer", f"{L} + 43mm", f"{R} - 43mm", "602mm", f"{under} - 3mm", 3,
                   y0=f"{D} - 40mm", y1=f"{D} - 22mm"),
        box("mirror_frame", f"-{mx}", mx, 0.0, "30mm", m0, m1, MEDIUM, MAT),
        box("frame_left", f"-{mx}", f"-{mx} + 40mm", 0.0, "30mm", m0, m1, FINE, MAT),
        box("frame_right", f"{mx} - 40mm", mx, 0.0, "30mm", m0, m1, FINE, MAT),
        box("frame_bottom", f"-{mx} + 41mm", f"{mx} - 41mm", 0.0, "30mm", m0, f"{m0} + 40mm", FINE, MAT),
        box("frame_top", f"-{mx} + 41mm", f"{mx} - 41mm", 0.0, "30mm", f"{H} - 40mm", m1, FINE, MAT),
        box("mirror", f"-{mx} + 41mm", f"{mx} - 41mm", "10mm", "16mm", f"{m0} + 41mm", f"{H} - 41mm", FINE, GLASS),
    ]
    for k in range(3):
        a, b = split(f"{L} + 43mm", f"{R} - 43mm", 3, k)
        forms.append(knob(f"knob_{k + 1}", mid(a, b), f"{under} - 63mm", y=f"{D} - 22mm"))
    return make("makeup_vanity", "Makeup Vanity with Mirror", ((800, 1400), (400, 550), (1300, 1700)),
                (1000, 450, 1450), forms, [(900, 450, 1400), (1000, 450, 1450), (1200, 500, 1500)])


def toy_storage():
    """Two end panels, a centre panel and a top shelf; three rows of bins
    tilted to the front in two columns; fine adds a grip on each bin."""
    ends = [("left", L, f"{L} + 25mm"), ("right", f"{R} - 25mm", R)]
    forms = [outline()]
    for side, x0, x1 in ends:
        forms.append(box(f"end_{side}", x0, x1, 0.0, D, 0.0, f"{H} - 21mm", MEDIUM_FINE, MAT))
    forms += [box("centre_panel", "-9mm", "9mm", 0.0, D, 0.0, f"{H} - 21mm", MEDIUM_FINE, MAT),
              box("top_shelf", L, R, 0.0, D, f"{H} - 20mm", H, MEDIUM_FINE, MAT),
              box("back_rail", f"{L} + 26mm", "-10mm", 0.0, "18mm", f"{H} - 120mm", f"{H} - 21mm", FINE, MAT),
              box("back_rail_right", "10mm", f"{R} - 26mm", 0.0, "18mm", f"{H} - 120mm", f"{H} - 21mm", FINE,
                  MAT)]
    pitch = "(Height - 160mm) / 3"
    cols = [("left", f"{L} + 31mm", "-15mm"), ("right", "15mm", f"{R} - 31mm")]
    for r in range(3):
        z0 = f"40mm + {r} * {pitch}" if r else "40mm"
        hb = f"{pitch} - 60mm"
        prof = [["20mm", f"{z0} + 30mm"], [f"{D} - 10mm", z0], [f"{D} - 10mm", f"{z0} + {g(hb)}"],
                ["20mm", f"{z0} + {g(hb)} + 30mm"]]
        for side, x0, x1 in cols:
            forms.append(xform(f"bin_{side}_{r + 1}", prof, x0, x1, MEDIUM_FINE, FRONT))
            forms.append(box(f"grip_{side}_{r + 1}", f"{mid(x0, x1)} - 40mm", f"{mid(x0, x1)} + 40mm",
                             f"{D} - 9mm", D, f"{z0} + {g(hb)} - 40mm", f"{z0} + {g(hb)} - 20mm", FINE, HANDLE))
    return make("toy_storage", "Children's Toy Storage", ((600, 1200), (300, 450), (500, 1000)),
                (850, 300, 600), forms, [(650, 300, 600), (850, 300, 600), (850, 300, 900), (1100, 400, 900)])


def planter_box():
    """Corner posts, four walls (boards at medium, three slats each at
    fine), soil inside and post caps at fine."""
    s = "50mm"
    zw0, zw1 = "30mm", f"{H} - 25mm"
    forms = [outline()]
    corners = [(L, 0.0), (f"{R} - {s}", 0.0), (L, f"{D} - {s}"), (f"{R} - {s}", f"{D} - {s}")]
    for n, (x, y) in enumerate(corners):
        x1, y1 = plus(x, s), plus(y, s)
        forms += [box(f"post_{n + 1}", x, x1, y, y1, 0.0, H, MEDIUM, FRAME),
                  box(f"post_{n + 1}_shaft", x, x1, y, y1, 0.0, f"{H} - 21mm", FINE, FRAME),
                  box(f"cap_{n + 1}", x, x1, y, y1, f"{H} - 20mm", H, FINE, FRAME)]
    walls = {
        "back": (f"{L} + 51mm", f"{R} - 51mm", "5mm", "25mm"),
        "front": (f"{L} + 51mm", f"{R} - 51mm", f"{D} - 25mm", f"{D} - 5mm"),
        "left": (f"{L} + 5mm", f"{L} + 25mm", "51mm", f"{D} - 51mm"),
        "right": (f"{R} - 25mm", f"{R} - 5mm", "51mm", f"{D} - 51mm"),
    }
    for side, (x0, x1, y0, y1) in walls.items():
        forms.append(box(f"wall_{side}", x0, x1, y0, y1, zw0, zw1, MEDIUM, MAT))
        for k in range(3):
            a, b = split(zw0, zw1, 3, k, gap="6mm")
            forms.append(box(f"slat_{side}_{k + 1}", x0, x1, y0, y1, a, b, FINE, MAT))
    soil0, soil1 = f"{H} - 130mm", f"{H} - 80mm"
    forms += [box("soil", f"{L} + 51mm", f"{R} - 51mm", "26mm", f"{D} - 26mm", soil0, soil1, MEDIUM_FINE, MAT),
              box("soil_left", f"{L} + 26mm", f"{L} + 50mm", "51mm", f"{D} - 51mm", soil0, soil1, MEDIUM_FINE, MAT),
              box("soil_right", f"{R} - 50mm", f"{R} - 26mm", "51mm", f"{D} - 51mm", soil0, soil1, MEDIUM_FINE,
                  MAT)]
    return make("planter_box", "Planter Box", ((400, 2000), (300, 800), (300, 900)), (800, 400, 450), forms,
                [(600, 400, 400), (800, 400, 450), (1000, 500, 500), (1200, 500, 800)])


FAMILIES = [
    ("ladder_bookcase", ladder_bookcase),
    ("cube_storage", cube_storage),
    ("shoe_rack", shoe_rack),
    ("three_door_wardrobe", three_door_wardrobe),
    ("sliding_wardrobe", sliding_wardrobe),
    ("dresser", dresser),
    ("tall_chest", tall_chest),
    ("sideboard", sideboard),
    ("tv_stand", tv_stand),
    ("entertainment_center", entertainment_center),
    ("display_cabinet", display_cabinet),
    ("file_cabinet", file_cabinet),
    ("lateral_file_cabinet", lateral_file_cabinet),
    ("storage_cabinet", storage_cabinet),
    ("pantry_cabinet", pantry_cabinet),
    ("kitchen_cart", kitchen_cart),
    ("jewellery_armoire", jewellery_armoire),
    ("hall_tree", hall_tree),
    ("coat_stand", coat_stand),
    ("makeup_vanity", makeup_vanity),
    ("toy_storage", toy_storage),
    ("planter_box", planter_box),
]


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for name, make_family in FAMILIES:
        path = OUT / f"{name}.ffa"
        doc = make_family()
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
        print("stale bundled storage furniture (run scripts/gen_storage.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Write the bundled tables and desks (ADR 0040 wave 1, ADR 0013 §12).

Pedestal, trestle, coffee, side, conference, outdoor, bistro, children's,
changing and display tables, nightstands, a writing desk and an L desk into
library/standard/furniture/<name>.ffa. The dining table and the desk are
scripts/gen_furniture.py's.

    python3 scripts/gen_tables.py           # write the files
    python3 scripts/gen_tables.py --check   # fail if a file is stale

The frame of scripts/gen_furniture.py: level families, x the width centred,
the back at y = 0 and the depth to +y, z up from the floor. A round family
has a Diameter (key ferro.family.width) and no Depth; its centre is at
y = Diameter / 2. Coarse is one outline solid, medium the main parts (top,
legs, pedestal, carcass), fine the small ones (aprons, stretchers, shelves,
drawer fronts, handles, slats); a medium part that fine splits shows at
medium only. Parts stand 1 mm apart (a family body is not unioned). Round
parts are extrusions of four quarter arcs. Each form names a material
parameter (`material`): Material (ferro.family.material) for tops and
bodies, Frame material for legs and bases, Front, Handle and Glass material
where a family has them (Fabric material is the beds'). Types are common nominal sizes in mm named by size,
not checked against a standard; Width, Depth (or Diameter) and Height have
a min and max for flex all. Each family's uid is
Uid::from_name("ferro.family.furniture.<name>"). Files are written in
ferro-io's canonical form; a file's `preview` is kept.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402
from gen_furniture import length  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"
VERSION = 1

L, R, D, H = "-Width / 2", "Width / 2", "Depth", "Height"
COARSE, MEDIUM, MEDIUM_FINE, FINE = ["coarse"], ["medium"], ["medium", "fine"], ["fine"]
MAT, FRAME, FRONT, HANDLE, GLASS, FABRIC = (
    "Material", "Frame material", "Front material", "Handle material", "Glass material",
    "Fabric material")
MATERIAL_KEYS = {
    MAT: "ferro.family.material",
    FRAME: "family.frame_material",
    FRONT: "family.front_material",
    HANDLE: "family.handle_material",
    GLASS: "family.glass_material",
    FABRIC: "family.fabric_material",
}
K45 = "0.70710678"


def g(e):
    """`e` in parentheses when it is compound, so splicing keeps its meaning."""
    return f"({e})" if isinstance(e, str) and " " in e else e


def zero(e):
    return e in (0, 0.0, "0mm")


def plus(a, b):
    return b if zero(a) else f"{a} + {g(b)}"


def minus(a, b):
    return f"-{g(b)}" if zero(a) else f"{a} - {g(b)}"


def times(k, e):
    return f"{k} * {g(e)}"


def form(name, profile, z0, z1, levels, material):
    return {"name": name, "kind": "extrusion", "normal": "z", "profile": profile,
            "start": z0, "end": z1, "material": material, "detail": levels}


def box(name, x0, x1, y0, y1, z0, z1, levels, material):
    """A box: x and y in plan, z from `z0` up to `z1`."""
    return form(name, [[x0, y0], [x1, y0], [x1, y1], [x0, y1]], z0, z1, levels, material)


def disc(name, cx, cy, r, z0, z1, levels, material):
    """A cylinder of radius `r` about (`cx`, `cy`): four quarter arcs."""
    k = times(K45, r)
    profile = [
        {"at": [cx, minus(cy, r)], "through": [plus(cx, k), minus(cy, k)]},
        {"at": [plus(cx, r), cy], "through": [plus(cx, k), plus(cy, k)]},
        {"at": [cx, plus(cy, r)], "through": [minus(cx, k), plus(cy, k)]},
        {"at": [minus(cx, r), cy], "through": [minus(cx, k), minus(cy, k)]},
    ]
    return form(name, profile, z0, z1, levels, material)


def material_param(name, base):
    key = MATERIAL_KEYS[name]
    p = {"name": name, "key": key}
    if not key.startswith("ferro."):
        p["uid"] = uid(f"{base}.{key}")
    p["scope"] = "type"
    p["data_type"] = "element_ref"
    return p


def package(name, label, sizes, defaults, forms, types):
    """`sizes`: (lo, hi) of Width, Depth, Height, or of Diameter and Height
    for a round family; `defaults` and each type likewise."""
    base = f"ferro.family.furniture.{name}"
    round_ = len(sizes) == 2
    if round_:
        (w0, w1), (h0, h1) = sizes
        w, h = defaults
        params = [length("Diameter", "ferro.family.width", base, w, lo=w0, hi=w1)]
    else:
        (w0, w1), (d0, d1), (h0, h1) = sizes
        w, d, h = defaults
        params = [length("Width", "ferro.family.width", base, w, lo=w0, hi=w1),
                  length("Depth", "ferro.family.depth", base, d, lo=d0, hi=d1)]
    params += [
        length("Height", "ferro.family.height", base, h, lo=h0, hi=h1),
        length("Offset", "ferro.family.offset", base, 0, scope="instance"),
    ]
    used = {f["material"] for f in forms}
    params += [material_param(m, base) for m in MATERIAL_KEYS if m in used]
    out_types = []
    for t in types:
        if round_:
            values = {"Diameter": float(t[0]), "Height": float(t[1])}
            label_t = f"Ø{t[0]} × {t[1]}"
        else:
            values = {"Depth": float(t[1]), "Height": float(t[2]), "Width": float(t[0])}
            label_t = " × ".join(str(v) for v in t)
        out_types.append({"name": label_t, "values": dict(sorted(values.items()))})
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": {
            "uid": uid(base),
            "name": label,
            "category": "furniture",
            "kind": "model",
            "host": "level",
            "version": VERSION,
            "parameters": params,
            "forms": forms,
        },
        "types": out_types,
    }


def outline():
    return box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT)


# ------------------------------------------------------------- round tables

RAD, CY = "Diameter / 2", "Diameter / 2"


def round_outline():
    return disc("body", 0.0, CY, RAD, 0.0, H, COARSE, MAT)


def pedestal(top_t, base_r, base_t, col_r, plate_r):
    """Top, column and base disc; fine splits the column under a top plate."""
    top0, col1 = f"{H} - {top_t}", f"{H} - {top_t} - 1mm"
    plate0 = f"{H} - {top_t} - 61mm"
    col0 = f"{base_t} + 1mm"
    return [
        round_outline(),
        disc("top", 0.0, CY, RAD, top0, H, MEDIUM_FINE, MAT),
        disc("base", 0.0, CY, base_r, 0.0, base_t, MEDIUM_FINE, FRAME),
        disc("column", 0.0, CY, col_r, col0, col1, MEDIUM, FRAME),
        disc("column_lower", 0.0, CY, col_r, col0, f"{plate0} - 1mm", FINE, FRAME),
        disc("top_plate", 0.0, CY, plate_r, plate0, col1, FINE, FRAME),
    ]


def round_dining_table():
    forms = pedestal("30mm", "0.25 * Diameter", "40mm", "60mm", "0.2 * Diameter")
    return package("round_dining_table", "Round Dining Table", ((700, 1800), (700, 800)), (1000, 750),
                   forms, [(800, 750), (900, 750), (1000, 750), (1200, 750), (1400, 750), (1500, 750)])


def side_table_round():
    forms = pedestal("20mm", "0.35 * Diameter", "20mm", "25mm", "0.25 * Diameter")
    return package("side_table_round", "Round Side Table", ((350, 700), (450, 750)), (450, 550),
                   forms, [(400, 550), (450, 550), (450, 600), (500, 550), (600, 500)])


def bistro_table():
    forms = pedestal("25mm", "0.3 * Diameter", "25mm", "35mm", "0.25 * Diameter")
    return package("bistro_table", "Bistro Table", ((500, 800), (700, 1100)), (600, 750),
                   forms, [(600, 750), (700, 750), (800, 750), (600, 1050), (700, 1050)])


def coffee_table_round():
    top0, leg1 = f"{H} - 25mm", f"{H} - 26mm"
    a = "0.25 * Diameter"
    corners = [(minus(0, a), minus(CY, a)), (a, minus(CY, a)), (a, plus(CY, a)), (minus(0, a), plus(CY, a))]
    legs = [disc(f"leg_{k + 1}", x, y, "20mm", 0.0, leg1, MEDIUM_FINE, FRAME)
            for k, (x, y) in enumerate(corners)]
    forms = [
        round_outline(),
        disc("top", 0.0, CY, RAD, top0, H, MEDIUM_FINE, MAT),
        *legs,
        disc("shelf", 0.0, CY, "0.3 * Diameter - 25mm", "100mm", "118mm", FINE, MAT),
    ]
    return package("coffee_table_round", "Round Coffee Table", ((600, 1200), (350, 500)), (800, 400),
                   forms, [(600, 450), (700, 450), (800, 400), (900, 400), (1000, 400), (1200, 380)])


def conference_table_round():
    top0, col1 = f"{H} - 30mm", f"{H} - 31mm"
    plate0 = f"{H} - 91mm"
    reach = "0.35 * Diameter"
    arms = [
        box("arm_right", "101mm", reach, f"{CY} - 40mm", f"{CY} + 40mm", 0.0, "50mm", MEDIUM_FINE, FRAME),
        box("arm_left", f"-{g(reach)}", "-101mm", f"{CY} - 40mm", f"{CY} + 40mm", 0.0, "50mm", MEDIUM_FINE,
            FRAME),
        box("arm_back", "-40mm", "40mm", f"{CY} + 101mm", plus(CY, reach), 0.0, "50mm", MEDIUM_FINE, FRAME),
        box("arm_front", "-40mm", "40mm", minus(CY, reach), f"{CY} - 101mm", 0.0, "50mm", MEDIUM_FINE,
            FRAME),
    ]
    forms = [
        round_outline(),
        disc("top", 0.0, CY, RAD, top0, H, MEDIUM_FINE, MAT),
        disc("hub", 0.0, CY, "100mm", 0.0, "100mm", MEDIUM_FINE, FRAME),
        *arms,
        disc("column", 0.0, CY, "60mm", "101mm", col1, MEDIUM, FRAME),
        disc("column_lower", 0.0, CY, "60mm", "101mm", f"{plate0} - 1mm", FINE, FRAME),
        disc("top_plate", 0.0, CY, "0.2 * Diameter", plate0, col1, FINE, FRAME),
    ]
    return package("conference_table_round", "Round Conference Table", ((1000, 1800), (720, 780)),
                   (1200, 750), forms,
                   [(1050, 750), (1200, 750), (1350, 750), (1500, 750), (1800, 750)])


# ------------------------------------------------------- tables with legs

def legs_and_aprons(top_t, leg, inset, apron_h, leg_levels, apron_levels, round_legs=False):
    """Four corner legs under a top `top_t` thick and an apron between each
    pair; the apron sits inside the legs' line, 1 mm off them."""
    under = f"{H} - {top_t} - 1mm"
    xl0, xl1 = f"{L} + {inset}", f"{L} + {inset} + {leg}"
    xr0, xr1 = f"{R} - {inset} - {leg}", f"{R} - {inset}"
    yf0, yf1 = inset, f"{inset} + {leg}"
    yb0, yb1 = f"{D} - {inset} - {leg}", f"{D} - {inset}"
    if round_legs:
        r = times("0.5", leg)
        leg_at = lambda n, x0, y0: disc(n, plus(x0, r), plus(y0, r), r, 0.0, under, leg_levels, FRAME)
    else:
        leg_at = lambda n, x0, y0: box(n, x0, plus(x0, leg), y0, plus(y0, leg), 0.0, under, leg_levels,
                                       FRAME)
    a0 = f"{H} - {top_t} - 1mm - {apron_h}"
    apron = lambda n, x0, x1, y0, y1: box(n, x0, x1, y0, y1, a0, under, apron_levels, FRAME)
    return [
        leg_at("leg_1", xl0, yf0), leg_at("leg_2", xr0, yf0),
        leg_at("leg_3", xl0, yb0), leg_at("leg_4", xr0, yb0),
        apron("apron_back", f"{xl1} + 1mm", f"{xr0} - 1mm", f"{inset} + 5mm", f"{inset} + 25mm"),
        apron("apron_front", f"{xl1} + 1mm", f"{xr0} - 1mm", f"{yb1} - 25mm", f"{yb1} - 5mm"),
        apron("apron_left", f"{xl0} + 5mm", f"{xl0} + 25mm", f"{yf1} + 1mm", f"{yb0} - 1mm"),
        apron("apron_right", f"{xr1} - 25mm", f"{xr1} - 5mm", f"{yf1} + 1mm", f"{yb0} - 1mm"),
    ]


def shelf_between_legs(leg, inset, z0, levels):
    """A lower shelf between the legs, 1 mm off them, `z0` up 18 mm."""
    return box("shelf", f"{L} + {inset} + {leg} + 1mm", f"{R} - {inset} - {leg} - 1mm", inset,
               f"{D} - {inset}", z0, f"{z0} + 18mm", levels, MAT)


def top(t):
    return box("top", L, R, 0.0, D, f"{H} - {t}", H, MEDIUM_FINE, MAT)


def coffee_table():
    forms = [outline(), top("25mm"), *legs_and_aprons("25mm", "45mm", "20mm", "80mm", MEDIUM_FINE, FINE)]
    return package("coffee_table", "Coffee Table", ((800, 1600), (400, 900), (350, 500)), (1200, 600, 400),
                   forms, [(900, 500, 450), (1000, 600, 450), (1100, 600, 400), (1200, 600, 400),
                           (1200, 700, 400), (1400, 700, 380)])


def coffee_table_shelf():
    forms = [outline(), top("25mm"), *legs_and_aprons("25mm", "40mm", "0mm", "60mm", MEDIUM_FINE, FINE),
             shelf_between_legs("40mm", "0mm", "120mm", MEDIUM_FINE)]
    return package("coffee_table_shelf", "Coffee Table with Shelf", ((800, 1600), (400, 900), (350, 500)),
                   (1100, 600, 450), forms,
                   [(900, 500, 450), (1000, 550, 450), (1100, 600, 450), (1200, 600, 420), (1300, 700, 400)])


def side_table():
    forms = [outline(), top("20mm"), *legs_and_aprons("20mm", "35mm", "15mm", "70mm", MEDIUM_FINE, FINE),
             shelf_between_legs("35mm", "15mm", "150mm", FINE)]
    return package("side_table", "Side Table", ((350, 700), (350, 700), (450, 700)), (450, 450, 550),
                   forms, [(400, 400, 550), (450, 450, 550), (500, 500, 550), (550, 400, 600), (600, 600, 500)])


def childrens_table():
    forms = [outline(), top("25mm"),
             *legs_and_aprons("25mm", "50mm", "30mm", "60mm", MEDIUM_FINE, FINE, round_legs=True)]
    return package("childrens_table", "Children's Table", ((500, 1200), (450, 800), (400, 600)),
                   (800, 600, 520), forms,
                   [(600, 600, 460), (800, 600, 520), (1000, 600, 520), (1200, 700, 580)])


def trestle_table():
    top0 = f"{H} - 40mm"
    cx = lambda side: f"{L} + 250mm" if side == "left" else f"{R} - 250mm"
    forms = [outline(), top("40mm")]
    for side in ("left", "right"):
        c = cx(side)
        x0, x1 = f"{c} - 40mm", f"{c} + 40mm"
        forms += [
            box(f"foot_{side}", x0, x1, "60mm", f"{D} - 60mm", 0.0, "60mm", MEDIUM_FINE, FRAME),
            box(f"post_{side}", x0, x1, f"{D} / 2 - 50mm", f"{D} / 2 + 50mm", "61mm", f"{top0} - 1mm",
                MEDIUM, FRAME),
            box(f"post_{side}_lower", x0, x1, f"{D} / 2 - 50mm", f"{D} / 2 + 50mm", "61mm",
                f"{top0} - 41mm", FINE, FRAME),
            box(f"cleat_{side}", x0, x1, "60mm", f"{D} - 60mm", f"{top0} - 40mm", f"{top0} - 1mm", FINE,
                FRAME),
        ]
    forms.append(box("stretcher", f"{L} + 291mm", f"{R} - 291mm", f"{D} / 2 - 20mm", f"{D} / 2 + 20mm",
                     "300mm", "380mm", FINE, FRAME))
    return package("trestle_table", "Trestle Dining Table", ((1400, 3000), (700, 1100), (720, 780)),
                   (1800, 900, 750), forms,
                   [(1600, 900, 750), (1800, 900, 750), (2000, 1000, 750), (2200, 1000, 750),
                    (2400, 1000, 750)])


def outdoor_table():
    forms = [outline(), box("top", L, R, 0.0, D, f"{H} - 30mm", H, MEDIUM, MAT),
             *legs_and_aprons("30mm", "50mm", "40mm", "0mm", MEDIUM_FINE, FINE)[:4]]
    pitch = "(Depth + 8mm) / 7"
    for k in range(7):
        y0 = 0.0 if k == 0 else f"{k} * {pitch}"
        y1 = D if k == 6 else f"{k + 1} * {pitch} - 8mm"
        forms.append(box(f"slat_{k + 1}", L, R, y0, y1, f"{H} - 30mm", H, FINE, MAT))
    for side, (x0, x1) in (("left", (f"{L} + 100mm", f"{L} + 140mm")),
                           ("right", (f"{R} - 140mm", f"{R} - 100mm"))):
        forms.append(box(f"bearer_{side}", x0, x1, "40mm", f"{D} - 40mm", f"{H} - 71mm", f"{H} - 31mm",
                         FINE, FRAME))
    for side, (y0, y1) in (("back", ("55mm", "75mm")), ("front", (f"{D} - 75mm", f"{D} - 55mm"))):
        forms.append(box(f"stretcher_{side}", f"{L} + 91mm", f"{R} - 91mm", y0, y1, "150mm", "190mm",
                         FINE, FRAME))
    return package("outdoor_table", "Outdoor Slatted Table", ((1200, 2400), (700, 1000), (720, 760)),
                   (1500, 900, 740), forms,
                   [(1200, 800, 740), (1500, 900, 740), (1800, 900, 740), (2000, 1000, 740)])


def display_table():
    tray0 = f"{H} - 150mm"
    forms = [
        outline(),
        box("glass_top", L, R, 0.0, D, f"{H} - 10mm", H, MEDIUM_FINE, GLASS),
        box("tray", L, R, 0.0, D, tray0, f"{H} - 11mm", MEDIUM, MAT),
        box("tray_bottom", L, R, 0.0, D, tray0, f"{H} - 132mm", FINE, MAT),
        box("rim_back", L, R, 0.0, "18mm", f"{H} - 131mm", f"{H} - 11mm", FINE, MAT),
        box("rim_front", L, R, f"{D} - 18mm", D, f"{H} - 131mm", f"{H} - 11mm", FINE, MAT),
        box("rim_left", L, f"{L} + 18mm", "19mm", f"{D} - 19mm", f"{H} - 131mm", f"{H} - 11mm", FINE, MAT),
        box("rim_right", f"{R} - 18mm", R, "19mm", f"{D} - 19mm", f"{H} - 131mm", f"{H} - 11mm", FINE, MAT),
    ]
    under = f"{tray0} - 1mm"
    for n, (x0, y0) in enumerate([(L, 0.0), (f"{R} - 40mm", 0.0), (L, f"{D} - 40mm"),
                                  (f"{R} - 40mm", f"{D} - 40mm")]):
        forms.append(box(f"leg_{n + 1}", x0, plus(x0, "40mm"), y0, plus(y0, "40mm"), 0.0, under,
                         MEDIUM_FINE, FRAME))
    for side, (y0, y1) in (("back", ("10mm", "30mm")), ("front", (f"{D} - 30mm", f"{D} - 10mm"))):
        forms.append(box(f"stretcher_{side}", f"{L} + 41mm", f"{R} - 41mm", y0, y1, "100mm", "130mm",
                         FINE, FRAME))
    return package("display_table", "Display Table", ((800, 2000), (500, 1000), (750, 950)),
                   (1200, 600, 900), forms,
                   [(1000, 600, 900), (1200, 600, 900), (1500, 800, 900), (1800, 900, 900)])


# ---------------------------------------------------------- conference

def conference_table():
    top0 = f"{H} - 30mm"
    under = f"{top0} - 1mm"
    forms = [outline(), top("30mm")]
    for side, (x0, x1) in (("left", (f"{L} + 100mm", f"{L} + 150mm")),
                           ("right", (f"{R} - 150mm", f"{R} - 100mm"))):
        forms += [
            box(f"panel_{side}", x0, x1, "100mm", f"{D} - 100mm", 0.0, under, MEDIUM, FRAME),
            box(f"panel_{side}_upper", x0, x1, "100mm", f"{D} - 100mm", "41mm", under, FINE, FRAME),
            box(f"foot_{side}", f"{x0} - 20mm", f"{x1} + 20mm", "80mm", f"{D} - 80mm", 0.0, "40mm", FINE,
                FRAME),
        ]
    forms += [
        box("beam", f"{L} + 151mm", f"{R} - 151mm", f"{D} / 2 - 40mm", f"{D} / 2 + 40mm",
            f"{top0} - 101mm", under, MEDIUM_FINE, FRAME),
        box("cable_tray", "-300mm", "300mm", f"{D} / 2 + 41mm", f"{D} / 2 + 201mm", f"{top0} - 81mm", under,
            FINE, FRAME),
    ]
    return package("conference_table", "Conference Table", ((1800, 4800), (900, 1600), (720, 780)),
                   (2400, 1200, 750), forms,
                   [(1800, 900, 750), (2400, 1200, 750), (3000, 1200, 750), (3600, 1400, 750),
                    (4200, 1400, 750), (4800, 1500, 750)])


def conference_table_racetrack():
    half = f"{D} / 2"
    xa, xb = f"{L} + {half}", f"{R} - {half}"
    track = [[xa, 0.0], {"at": [xb, 0.0], "through": [R, half]}, [xb, D], {"at": [xa, D], "through": [L, half]}]
    top0 = f"{H} - 30mm"
    col1 = f"{top0} - 1mm"
    plate0 = f"{top0} - 61mm"
    forms = [
        form("body", track, 0.0, H, COARSE, MAT),
        form("top", track, top0, H, MEDIUM_FINE, MAT),
    ]
    base_r, plate_r = "0.3 * Depth", "0.2 * Depth"
    for side, cx in (("left", "-Width / 4"), ("right", "Width / 4")):
        forms += [
            disc(f"base_{side}", cx, half, base_r, 0.0, "40mm", MEDIUM_FINE, FRAME),
            disc(f"column_{side}", cx, half, "80mm", "41mm", col1, MEDIUM, FRAME),
            disc(f"column_{side}_lower", cx, half, "80mm", "41mm", f"{plate0} - 1mm", FINE, FRAME),
            disc(f"top_plate_{side}", cx, half, plate_r, plate0, col1, FINE, FRAME),
        ]
    forms.append(box("beam", f"-Width / 4 + {g(plate_r)} + 1mm", f"Width / 4 - {g(plate_r)} - 1mm",
                     f"{half} - 40mm", f"{half} + 40mm", plate0, col1, FINE, FRAME))
    return package("conference_table_racetrack", "Racetrack Conference Table",
                   ((2000, 5000), (1000, 1500), (720, 780)), (3000, 1200, 750), forms,
                   [(2400, 1200, 750), (3000, 1200, 750), (3600, 1400, 750), (4200, 1400, 750),
                    (4800, 1500, 750)])


# ------------------------------------------------------------ desks

def writing_desk():
    top0 = f"{H} - 25mm"
    under = f"{top0} - 1mm"
    box0 = f"{H} - 176mm"
    forms = [outline(), top("25mm")]
    for n, (x0, y0) in enumerate([(L, 0.0), (f"{R} - 50mm", 0.0), (L, f"{D} - 50mm"),
                                  (f"{R} - 50mm", f"{D} - 50mm")]):
        forms.append(box(f"leg_{n + 1}", x0, plus(x0, "50mm"), y0, plus(y0, "50mm"), 0.0, under,
                         MEDIUM_FINE, FRAME))
    forms.append(box("drawer_box", f"{L} + 51mm", f"{R} - 51mm", "20mm", f"{D} - 41mm", box0, under,
                     MEDIUM_FINE, MAT))
    fz0, fz1 = f"{H} - 174mm", f"{H} - 28mm"
    forms += [
        box("drawer_front_left", f"{L} + 53mm", "-1mm", f"{D} - 40mm", f"{D} - 22mm", fz0, fz1, FINE, FRONT),
        box("drawer_front_right", "1mm", f"{R} - 53mm", f"{D} - 40mm", f"{D} - 22mm", fz0, fz1, FINE, FRONT),
        box("knob_left", "-Width / 4 - 10mm", "-Width / 4 + 10mm", f"{D} - 21mm", f"{D} - 2mm",
            f"{H} - 109mm", f"{H} - 93mm", FINE, HANDLE),
        box("knob_right", "Width / 4 - 10mm", "Width / 4 + 10mm", f"{D} - 21mm", f"{D} - 2mm",
            f"{H} - 109mm", f"{H} - 93mm", FINE, HANDLE),
    ]
    return package("writing_desk", "Writing Desk with Drawers", ((900, 1600), (450, 750), (720, 780)),
                   (1200, 600, 750), forms,
                   [(1000, 500, 750), (1100, 550, 750), (1200, 600, 750), (1400, 700, 750)])


def l_desk():
    part = "600mm"
    inner = f"{R} - {part}"
    shape = [[L, 0.0], [R, 0.0], [R, D], [inner, D], [inner, part], [L, part]]
    top0 = f"{H} - 25mm"
    under = f"{top0} - 1mm"
    m0, m1 = f"{H} - 426mm", f"{H} - 27mm"
    forms = [
        form("body", shape, 0.0, H, COARSE, MAT),
        form("top", shape, top0, H, MEDIUM_FINE, MAT),
        box("panel_left", L, f"{L} + 25mm", 0.0, part, 0.0, under, MEDIUM_FINE, FRAME),
        box("panel_return", inner, R, f"{D} - 25mm", D, 0.0, under, MEDIUM_FINE, FRAME),
        box("corner_leg", f"{R} - 60mm", R, 0.0, "60mm", 0.0, under, MEDIUM_FINE, FRAME),
        box("modesty_back", f"{L} + 26mm", f"{R} - 61mm", "20mm", "38mm", m0, m1, FINE, FRAME),
        box("modesty_side", f"{R} - 38mm", f"{R} - 20mm", "61mm", f"{D} - 26mm", m0, m1, FINE, FRAME),
    ]
    return package("l_desk", "L-Shaped Desk", ((1200, 2400), (1200, 2000), (720, 780)), (1600, 1600, 750),
                   forms, [(1400, 1400, 750), (1600, 1200, 750), (1600, 1600, 750), (1800, 1600, 750),
                           (2000, 1800, 750)])


# -------------------------------------------------------- bedside, nursery

def nightstand():
    mid = f"{H} / 2"
    forms = [
        outline(),
        box("carcass", L, R, 0.0, f"{D} - 21mm", "100mm", H, MEDIUM_FINE, MAT),
        box("drawer_front_lower", f"{L} + 2mm", f"{R} - 2mm", f"{D} - 20mm", D, "102mm", f"{mid} + 49mm",
            MEDIUM_FINE, FRONT),
        box("drawer_front_upper", f"{L} + 2mm", f"{R} - 2mm", f"{D} - 20mm", D, f"{mid} + 51mm", f"{H} - 2mm",
            MEDIUM_FINE, FRONT),
        box("handle_lower", "-50mm", "50mm", f"{D} + 1mm", f"{D} + 20mm", f"{H} / 4 + 67mm",
            f"{H} / 4 + 83mm", FINE, HANDLE),
        box("handle_upper", "-50mm", "50mm", f"{D} + 1mm", f"{D} + 20mm", f"0.75 * {H} + 16mm",
            f"0.75 * {H} + 32mm", FINE, HANDLE),
    ]
    for n, (x0, y0) in enumerate([(f"{L} + 10mm", "10mm"), (f"{R} - 40mm", "10mm"),
                                  (f"{L} + 10mm", f"{D} - 61mm"), (f"{R} - 40mm", f"{D} - 61mm")]):
        forms.append(box(f"leg_{n + 1}", x0, plus(x0, "30mm"), y0, plus(y0, "30mm"), 0.0, "99mm",
                         MEDIUM_FINE, FRAME))
    return package("nightstand", "Nightstand with Drawers", ((400, 700), (350, 500), (450, 700)),
                   (450, 400, 550), forms,
                   [(400, 400, 500), (450, 400, 550), (500, 400, 600), (600, 450, 600)])


def nightstand_open():
    t = "18mm"
    x0, x1 = f"{L} + {t} + 1mm", f"{R} - {t} - 1mm"
    forms = [
        outline(),
        box("side_left", L, f"{L} + {t}", 0.0, D, 0.0, f"{H} - {t} - 1mm", MEDIUM_FINE, MAT),
        box("side_right", f"{R} - {t}", R, 0.0, D, 0.0, f"{H} - {t} - 1mm", MEDIUM_FINE, MAT),
        box("top", L, R, 0.0, D, f"{H} - {t}", H, MEDIUM_FINE, MAT),
        box("bottom", x0, x1, "7mm", D, "80mm", "98mm", MEDIUM_FINE, MAT),
        box("shelf", x0, x1, "7mm", D, f"{H} / 2 - 9mm", f"{H} / 2 + 9mm", FINE, MAT),
        box("back_panel", x0, x1, 0.0, "6mm", "99mm", f"{H} - {t} - 2mm", FINE, MAT),
    ]
    return package("nightstand_open", "Open Nightstand", ((350, 600), (300, 450), (450, 650)),
                   (450, 400, 550), forms,
                   [(400, 350, 500), (450, 400, 550), (500, 400, 550), (550, 450, 600)])


def changing_table():
    t = "18mm"
    deck0 = f"{H} - 120mm"
    x0, x1 = f"{L} + {t} + 1mm", f"{R} - {t} - 1mm"
    forms = [
        outline(),
        box("side_left", L, f"{L} + {t}", 0.0, D, 0.0, f"{deck0} - 1mm", MEDIUM_FINE, MAT),
        box("side_right", f"{R} - {t}", R, 0.0, D, 0.0, f"{deck0} - 1mm", MEDIUM_FINE, MAT),
        box("deck", L, R, 0.0, D, deck0, f"{H} - 101mm", MEDIUM_FINE, MAT),
        box("guard_back", L, R, 0.0, t, f"{H} - 100mm", H, MEDIUM_FINE, MAT),
        box("guard_left", L, f"{L} + {t}", "19mm", D, f"{H} - 100mm", H, MEDIUM_FINE, MAT),
        box("guard_right", f"{R} - {t}", R, "19mm", D, f"{H} - 100mm", H, MEDIUM_FINE, MAT),
        box("bottom", x0, x1, "7mm", D, "60mm", "78mm", MEDIUM_FINE, MAT),
        box("shelf", x0, x1, "7mm", D, f"{H} / 2 - 69mm", f"{H} / 2 - 51mm", FINE, MAT),
        box("back_panel", x0, x1, 0.0, "6mm", "79mm", f"{deck0} - 2mm", FINE, MAT),
    ]
    return package("changing_table", "Changing Table", ((700, 1200), (450, 800), (900, 1050)),
                   (900, 600, 950), forms,
                   [(800, 500, 950), (900, 600, 950), (1000, 700, 1000)])


FAMILIES = [
    ("round_dining_table", round_dining_table),
    ("trestle_table", trestle_table),
    ("coffee_table", coffee_table),
    ("coffee_table_round", coffee_table_round),
    ("coffee_table_shelf", coffee_table_shelf),
    ("side_table", side_table),
    ("side_table_round", side_table_round),
    ("nightstand", nightstand),
    ("nightstand_open", nightstand_open),
    ("writing_desk", writing_desk),
    ("l_desk", l_desk),
    ("conference_table", conference_table),
    ("conference_table_racetrack", conference_table_racetrack),
    ("conference_table_round", conference_table_round),
    ("outdoor_table", outdoor_table),
    ("bistro_table", bistro_table),
    ("childrens_table", childrens_table),
    ("changing_table", changing_table),
    ("display_table", display_table),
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
        print("stale bundled tables (run scripts/gen_tables.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

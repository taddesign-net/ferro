#!/usr/bin/env python3
"""Write the bundled bathroom, support and utility objects (ADR 0039 wave 4).

Round pedal and swing-lid trash cans, a rectangular pedal trash can, bath
mat, soap dispenser, toothbrush tumbler, clothes rack, drying rack, floor
mirror, tiered plant stand, display pedestal, towel stand, valet stand,
patio umbrella and storage box with lid into
library/standard/furniture/<name>.ffa.

    python3 scripts/gen_utility.py           # write the files
    python3 scripts/gen_utility.py --check   # fail if a file is stale

The furniture frame and helpers of scripts/gen_tables.py: x the width
centred, the back at y = 0 and the depth to +y, z up from the host. Round
families (Diameter on ferro.family.width, no Depth) have their centre at
y = Diameter / 2. All are level families. The soap dispenser, the tumbler
and the storage box stand on a table top, counter or shelf by their Offset
(placing them on the top sets it), not by a face host: a face-hosted
instance on another family instance follows its host one regeneration late
(ADR 0039 §6 waits for that fix). The floor mirror leans: its
top rests on the wall at y = 0, its foot stands out at Depth. Coarse is one
box or cylinder, medium the main parts, fine the small ones (pedals, lid
hinges, castors, rails, rods, umbrella ribs, handles); a medium part that
fine splits shows at medium only. Parts stand 1 mm apart, curved neighbours
5 mm. Each form names a material parameter of the existing set. Types are
common nominal sizes in mm named by size, not checked against a standard;
Width, Depth (or Diameter) and Height have a min and max for flex all.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from gen_seating import radial_bar  # noqa: E402
from gen_storage import castors, split, xform  # noqa: E402
from gen_tables import (  # noqa: E402
    COARSE, D, FABRIC, FINE, FRAME, GLASS, H, HANDLE, K45, L, MAT, MEDIUM, MEDIUM_FINE, R, box, disc,
    form, g, minus, package, plus, times)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"

RAD, CY, DIA = "Diameter / 2", "Diameter / 2", "Diameter"


# ------------------------------------------------------------- helpers

def circle(cx, cy, r):
    """Four quarter arcs of radius `r` about (`cx`, `cy`)."""
    k = times(K45, r)
    return [
        {"at": [cx, minus(cy, r)], "through": [plus(cx, k), minus(cy, k)]},
        {"at": [plus(cx, r), cy], "through": [plus(cx, k), plus(cy, k)]},
        {"at": [cx, plus(cy, r)], "through": [minus(cx, k), plus(cy, k)]},
        {"at": [minus(cx, r), cy], "through": [minus(cx, k), minus(cy, k)]},
    ]


def cup_wall(name, cy, ri, ro, z0, z1, levels, material):
    """The wall of a round cup about (0, `cy`), from radius `ri` to `ro`:
    an annulus with a 1 mm slit at the back (-y) so it is one profile loop."""
    ko, ki = times(K45, ro), times(K45, ri)
    return form(name, [
        {"at": ["0.5mm", minus(cy, ro)], "through": [ko, minus(cy, ko)]},
        {"at": [ro, cy], "through": [ko, plus(cy, ko)]},
        {"at": ["0mm", plus(cy, ro)], "through": [minus(0.0, ko), plus(cy, ko)]},
        {"at": [minus(0.0, ro), cy], "through": [minus(0.0, ko), minus(cy, ko)]},
        ["-0.5mm", minus(cy, ro)],
        {"at": ["-0.5mm", minus(cy, ri)], "through": [minus(0.0, ki), minus(cy, ki)]},
        {"at": [minus(0.0, ri), cy], "through": [minus(0.0, ki), plus(cy, ki)]},
        {"at": ["0mm", plus(cy, ri)], "through": [ki, plus(cy, ki)]},
        {"at": [ri, cy], "through": [ki, minus(cy, ki)]},
        ["0.5mm", minus(cy, ri)],
    ], z0, z1, levels, material)


def cone(name, cy, r0, r1, z0, z1, levels, material):
    """A frustum about (0, `cy`): radius `r0` at `z0`, `r1` at `z1`."""
    return {"name": name, "kind": "blend", "normal": "z", "profile": circle(0.0, cy, r0),
            "top_profile": circle(0.0, cy, r1), "start": z0, "end": z1, "material": material,
            "detail": levels}


def rod_x(name, cy, cz, r, x0, x1, levels, material):
    """A round rod along x of radius `r` about (`cy`, `cz`), `x0` to `x1`."""
    return xform(name, circle(cy, cz, r), x0, x1, levels, material)


def octagon(x0, x1, y0, y1, c):
    """A rectangle with its corners chamfered `c`."""
    return [[plus(x0, c), y0], [minus(x1, c), y0], [x1, plus(y0, c)], [x1, minus(y1, c)],
            [minus(x1, c), y1], [plus(x0, c), y1], [x0, minus(y1, c)], [x0, plus(y0, c)]]


# ------------------------------------------------------------- trash cans

def trash_can_round_pedal():
    forms = [
        disc("body", 0.0, CY, RAD, 0.0, H, COARSE, MAT),
        disc("can", 0.0, CY, RAD, 0.0, f"{H} - 30mm", MEDIUM_FINE, MAT),
        disc("lid", 0.0, CY, RAD, f"{H} - 29mm", H, MEDIUM, MAT),
        disc("lid_cap", 0.0, CY, RAD, f"{H} - 24mm", H, FINE, MAT),
        box("hinge", "-30mm", "30mm", "10mm", "30mm", f"{H} - 29mm", f"{H} - 25mm", FINE, FRAME),
        box("pedal", "-50mm", "50mm", f"{DIA} + 1mm", f"{DIA} + 25mm", "15mm", "35mm", FINE, FRAME),
    ]
    return package("trash_can_round_pedal", "Round Pedal Trash Can", ((200, 450), (300, 800)),
                   (290, 470), forms, [(250, 400), (290, 470), (300, 650), (350, 700)])


def trash_can_round_swing():
    b = "0.7 * Height"
    forms = [
        disc("body", 0.0, CY, RAD, 0.0, H, COARSE, MAT),
        disc("bin", 0.0, CY, RAD, 0.0, b, MEDIUM_FINE, MAT),
        disc("top", 0.0, CY, RAD, f"{b} + 1mm", H, MEDIUM, MAT),
        disc("collar", 0.0, CY, RAD, f"{b} + 1mm", f"{b} + 40mm", FINE, MAT),
        cone("dome", CY, RAD, "0.275 * Diameter", f"{b} + 41mm", f"{H} - 16mm", FINE, MAT),
        box("flap", "-0.15 * Diameter", "0.15 * Diameter", f"{CY} - 0.15 * Diameter",
            f"{CY} + 0.15 * Diameter", f"{H} - 15mm", H, FINE, FRAME),
    ]
    return package("trash_can_round_swing", "Round Swing-Lid Trash Can", ((250, 450), (450, 900)),
                   (350, 700), forms, [(300, 600), (350, 700), (400, 750)])


def trash_can_rect_pedal():
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        box("can", L, R, 0.0, D, 0.0, f"{H} - 30mm", MEDIUM_FINE, MAT),
        box("lid", L, R, 0.0, D, f"{H} - 29mm", H, MEDIUM, MAT),
        box("lid_cap", L, R, 0.0, D, f"{H} - 24mm", H, FINE, MAT),
        box("hinge", "-30mm", "30mm", "5mm", "25mm", f"{H} - 29mm", f"{H} - 25mm", FINE, FRAME),
        box("pedal", "-60mm", "60mm", f"{D} + 1mm", f"{D} + 25mm", "15mm", "35mm", FINE, FRAME),
    ]
    return package("trash_can_rect_pedal", "Rectangular Pedal Trash Can",
                   ((200, 600), (150, 450), (300, 800)), (300, 250, 500), forms,
                   [(260, 200, 400), (300, 250, 500), (400, 300, 650), (500, 350, 700)])


# ------------------------------------------------------------- bathroom

def bath_mat():
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, FABRIC),
        form("mat", octagon(L, R, 0.0, D, "20mm"), 0.0, H, MEDIUM, FABRIC),
        form("backing", octagon(L, R, 0.0, D, "20mm"), 0.0, "3mm", FINE, FABRIC),
        form("pile", octagon(f"{L} + 10mm", f"{R} - 10mm", "10mm", f"{D} - 10mm", "20mm"), "4mm", H, FINE,
             FABRIC),
    ]
    return package("bath_mat", "Bath Mat", ((300, 1500), (200, 1000), (8, 30)), (800, 500, 15), forms,
                   [(600, 400, 12), (800, 500, 15), (900, 600, 15), (1200, 700, 20)])


def soap_dispenser():
    b = "0.7 * Height"
    stem0, head0 = f"{b} + 0.06 * Height + 1mm", "0.85 * Height"
    forms = [
        disc("body", 0.0, CY, RAD, 0.0, H, COARSE, MAT),
        disc("bottle", 0.0, CY, RAD, 0.0, b, MEDIUM_FINE, MAT),
        disc("pump", 0.0, CY, "0.15 * Diameter", f"{b} + 1mm", H, MEDIUM, HANDLE),
        disc("collar", 0.0, CY, "0.2 * Diameter", f"{b} + 1mm", f"{b} + 0.06 * Height", FINE, HANDLE),
        disc("stem", 0.0, CY, "0.06 * Diameter", stem0, f"{head0} - 1mm", FINE, HANDLE),
        box("head", "-0.1 * Diameter", "0.1 * Diameter", f"{CY} - 0.2 * Diameter", DIA, head0, H, FINE,
            HANDLE),
    ]
    return package("soap_dispenser", "Soap Dispenser", ((50, 120), (120, 300)), (80, 200),
                   forms, [(70, 180), (80, 200), (90, 220)])


def tumbler():
    forms = [
        disc("body", 0.0, CY, RAD, 0.0, H, COARSE, MAT),
        disc("base", 0.0, CY, RAD, 0.0, "6mm", MEDIUM_FINE, MAT),
        disc("cup", 0.0, CY, RAD, "7mm", H, MEDIUM, MAT),
        cup_wall("wall", CY, f"{RAD} - 3mm", RAD, "7mm", H, FINE, MAT),
    ]
    return package("tumbler", "Toothbrush Tumbler", ((55, 100), (80, 140)), (75, 110), forms,
                   [(70, 100), (75, 110), (80, 120)])


def towel_stand():
    forms = [box("body", L, R, 0.0, D, 0.0, H, COARSE, FRAME)]
    for side, x0, x1 in (("left", L, f"{L} + 30mm"), ("right", f"{R} - 30mm", R)):
        forms += [
            box(f"foot_{side}", x0, x1, 0.0, D, 0.0, "25mm", MEDIUM_FINE, FRAME),
            box(f"upright_{side}", x0, x1, f"{D} / 2 - 15mm", f"{D} / 2 + 15mm", "26mm", H, MEDIUM_FINE,
                FRAME),
        ]
    xa, xb, cy = f"{L} + 31mm", f"{R} - 31mm", f"{D} / 2"
    forms += [
        rod_x("bar_top", cy, f"{H} - 25mm", "12mm", xa, xb, MEDIUM_FINE, MAT),
        rod_x("bar_middle", cy, "0.65 * Height", "12mm", xa, xb, FINE, MAT),
        rod_x("bar_low", cy, "0.35 * Height", "12mm", xa, xb, FINE, MAT),
    ]
    return package("towel_stand", "Towel Stand", ((400, 1000), (250, 500), (700, 1100)), (700, 400, 900),
                   forms, [(600, 350, 850), (700, 400, 900), (800, 400, 950)])


# ------------------------------------------------------------- support and utility

def clothes_rack():
    top = "100mm"
    cy = f"{D} / 2"
    forms = [box("body", L, R, 0.0, D, 0.0, H, COARSE, FRAME)]
    for side, x0, x1 in (("left", L, f"{L} + 40mm"), ("right", f"{R} - 40mm", R)):
        forms += [
            box(f"foot_{side}", x0, x1, 0.0, D, "101mm", "141mm", MEDIUM_FINE, FRAME),
            box(f"upright_{side}", plus(x0, "5mm"), minus(x1, "5mm"), f"{cy} - 15mm", f"{cy} + 15mm",
                "142mm", H, MEDIUM_FINE, FRAME),
        ]
    xa, xb = f"{L} + 36mm", f"{R} - 36mm"
    forms += [
        rod_x("rail", cy, f"{H} - 40mm", "15mm", xa, xb, MEDIUM_FINE, FRAME),
        rod_x("lower_rail", cy, "250mm", "12mm", xa, xb, FINE, FRAME),
        *castors([f"{L} + 20mm", f"{R} - 20mm"], ["50mm", f"{D} - 50mm"], top),
    ]
    return package("clothes_rack", "Clothes Rack", ((800, 2000), (350, 700), (1200, 2000)),
                   (1500, 500, 1700), forms, [(1200, 450, 1600), (1500, 500, 1700), (1800, 550, 1800)])


def drying_rack():
    top = f"{H} - 21mm"
    leg_a = [[0.0, 0.0], ["30mm", 0.0], [D, top], [f"{D} - 30mm", top]]
    leg_b = [[f"{D} - 30mm", 0.0], [D, 0.0], ["30mm", top], [0.0, top]]
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, FRAME),
        xform("leg_1", leg_a, L, f"{L} + 20mm", MEDIUM_FINE, FRAME),
        xform("leg_2", leg_b, f"{L} + 21mm", f"{L} + 41mm", MEDIUM_FINE, FRAME),
        xform("leg_3", leg_b, f"{R} - 41mm", f"{R} - 21mm", MEDIUM_FINE, FRAME),
        xform("leg_4", leg_a, f"{R} - 20mm", R, MEDIUM_FINE, FRAME),
    ]
    xa, xb = f"{L} + 42mm", f"{R} - 42mm"
    forms += [
        box("rail_back", xa, xb, 0.0, "20mm", f"{H} - 20mm", H, MEDIUM_FINE, FRAME),
        box("rail_front", xa, xb, f"{D} - 20mm", D, f"{H} - 20mm", H, MEDIUM_FINE, FRAME),
    ]
    n = 8
    for k in range(n):
        c = "30mm" if k == 0 else f"30mm + {k} * ({D} - 60mm) / {n - 1}"
        forms.append(box(f"rod_{k + 1}", xa, xb, minus(c, "4mm"), plus(c, "4mm"), f"{H} - 14mm",
                         f"{H} - 6mm", FINE, FRAME))
    return package("drying_rack", "Drying Rack", ((600, 2000), (400, 800), (700, 1200)), (1400, 600, 950),
                   forms, [(1000, 550, 900), (1400, 600, 950), (1800, 650, 1000)])


def floor_mirror():
    def back(z):
        """y of the back face at height `z` (the top on the wall at y = 0)."""
        return f"({D} - 30mm) * (1 - {g(z)} / {H})"

    def front(z):
        return f"{back(z)} + 30mm"

    zb, zt = "61mm", f"{H} - 61mm"
    xa, xb = f"{L} + 41mm", f"{R} - 41mm"
    panel = [[f"{D} - 30mm", 0.0], [D, 0.0], ["30mm", H], [0.0, H]]
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        xform("stile_left", panel, L, f"{L} + 40mm", MEDIUM_FINE, MAT),
        xform("stile_right", panel, f"{R} - 40mm", R, MEDIUM_FINE, MAT),
        xform("rail_bottom", [[f"{D} - 30mm", 0.0], [D, 0.0], [front("60mm"), "60mm"], [back("60mm"), "60mm"]],
              xa, xb, MEDIUM_FINE, MAT),
        xform("rail_top", [[back(f"{H} - 60mm"), f"{H} - 60mm"], [front(f"{H} - 60mm"), f"{H} - 60mm"],
                           ["30mm", H], [0.0, H]], xa, xb, MEDIUM_FINE, MAT),
        xform("centre", [[back(zb), zb], [f"{back(zb)} + 25mm", zb], [f"{back(zt)} + 25mm", zt],
                         [back(zt), zt]], xa, xb, MEDIUM, GLASS),
        xform("backing", [[back(zb), zb], [f"{back(zb)} + 10mm", zb], [f"{back(zt)} + 10mm", zt],
                          [back(zt), zt]], xa, xb, FINE, MAT),
        xform("glass", [[f"{back(zb)} + 11mm", zb], [f"{back(zb)} + 25mm", zb], [f"{back(zt)} + 25mm", zt],
                        [f"{back(zt)} + 11mm", zt]], xa, xb, FINE, GLASS),
    ]
    return package("floor_mirror", "Floor Mirror", ((300, 1200), (150, 600), (1000, 2100)), (600, 400, 1700),
                   forms, [(400, 300, 1500), (500, 350, 1600), (600, 400, 1700), (800, 450, 1800)])


def plant_stand_tiered():
    d1, d2 = f"{D} / 3", f"2 * {D} / 3"
    h1, h2 = f"{H} / 3", f"2 * {H} / 3"
    side = [[0.0, 0.0], [D, 0.0], [D, h1], [d2, h1], [d2, h2], [d1, h2], [d1, H], [0.0, H]]
    xa, xb = f"{L} + 21mm", f"{R} - 21mm"
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        xform("side_left", side, L, f"{L} + 20mm", MEDIUM_FINE, FRAME),
        xform("side_right", side, f"{R} - 20mm", R, MEDIUM_FINE, FRAME),
    ]
    for k, (y0, y1, z) in enumerate(((d2, D, h1), (d1, d2, h2), (0.0, d1, H))):
        forms.append(box(f"shelf_{k + 1}", xa, xb, y0, y1, f"{z} - 18mm", z, MEDIUM, MAT))
        for j in range(3):
            a, b = split(y0, y1, 3, j, "4mm")
            forms.append(box(f"shelf_{k + 1}_slat_{j + 1}", xa, xb, a, b, f"{z} - 18mm", z, FINE, MAT))
    return package("plant_stand_tiered", "Tiered Plant Stand", ((400, 1200), (300, 700), (500, 1200)),
                   (800, 500, 900), forms, [(600, 450, 800), (800, 500, 900), (1000, 550, 1000)])


def display_pedestal():
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        box("column", L, R, 0.0, D, 0.0, f"{H} - 26mm", MEDIUM, MAT),
        box("plinth", f"{L} + 15mm", f"{R} - 15mm", "15mm", f"{D} - 15mm", 0.0, "80mm", FINE, FRAME),
        box("column_upper", L, R, 0.0, D, "81mm", f"{H} - 26mm", FINE, MAT),
        box("top", L, R, 0.0, D, f"{H} - 25mm", H, MEDIUM_FINE, MAT),
    ]
    return package("display_pedestal", "Display Pedestal", ((250, 1000), (250, 1000), (300, 1500)),
                   (400, 400, 1000), forms,
                   [(300, 300, 900), (400, 400, 1000), (500, 500, 1100), (600, 600, 750)])


def valet_stand():
    cy = f"{D} / 2"
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        box("base", "-0.35 * Width", "0.35 * Width", 0.0, D, 0.0, "40mm", MEDIUM_FINE, MAT),
        box("post", "-20mm", "20mm", f"{cy} - 20mm", f"{cy} + 20mm", "41mm", f"{H} - 61mm", MEDIUM_FINE, MAT),
        box("shoulders", L, R, f"{cy} - 25mm", f"{cy} + 25mm", f"{H} - 60mm", H, MEDIUM_FINE, MAT),
        rod_x("trouser_bar", f"{cy} + 33mm", "0.55 * Height", "12mm", "-0.35 * Width", "0.35 * Width", FINE,
              MAT),
        box("tray", "-0.3 * Width", "0.3 * Width", f"{cy} + 21mm", f"{cy} + 141mm", "0.75 * Height",
            "0.75 * Height + 20mm", FINE, MAT),
        box("tray_bracket", "-10mm", "10mm", f"{cy} + 21mm", f"{cy} + 121mm", "0.75 * Height - 40mm",
            "0.75 * Height - 1mm", FINE, MAT),
        box("trouser_bar_bracket", "-10mm", "10mm", f"{cy} + 21mm", f"{cy} + 45mm", "0.55 * Height - 50mm",
            "0.55 * Height - 13mm", FINE, MAT),
    ]
    return package("valet_stand", "Valet Stand", ((350, 600), (300, 500), (1000, 1300)), (480, 400, 1150),
                   forms, [(450, 350, 1100), (480, 400, 1150), (520, 400, 1200)])


def patio_umbrella():
    c0 = f"{H} - 40mm - 0.12 * Diameter"
    forms = [
        disc("body", 0.0, CY, RAD, 0.0, H, COARSE, FABRIC),
        disc("base", 0.0, CY, "250mm", 0.0, "80mm", MEDIUM_FINE, FRAME),
        disc("pole", 0.0, CY, "19mm", "81mm", f"{c0} - 1mm", MEDIUM_FINE, FRAME),
        cone("canopy", CY, RAD, "60mm", c0, f"{H} - 41mm", MEDIUM_FINE, FABRIC),
        disc("finial", 0.0, CY, "30mm", f"{H} - 40mm", H, MEDIUM_FINE, FRAME),
        box("crank", "24mm", "60mm", f"{CY} - 10mm", f"{CY} + 10mm", "1000mm", "1040mm", FINE, HANDLE),
    ]
    for k in range(8):
        forms.append(radial_bar(f"rib_{k + 1}", 0.0, CY, "30mm", f"{RAD} - 20mm", "6mm", 45 * k + 22.5,
                                f"{c0} - 14mm", f"{c0} - 4mm", FINE, FRAME))
    return package("patio_umbrella", "Patio Umbrella", ((1500, 3500), (2000, 3000)), (2700, 2450), forms,
                   [(2000, 2300), (2500, 2400), (2700, 2450), (3000, 2500)])


def storage_box():
    hz0, hz1 = f"{H} - 60mm", f"{H} - 40mm"
    hy0, hy1 = f"{D} / 2 - 50mm", f"{D} / 2 + 50mm"
    forms = [
        box("body", L, R, 0.0, D, 0.0, H, COARSE, MAT),
        box("bin", L, R, 0.0, D, 0.0, f"{H} - 26mm", MEDIUM_FINE, MAT),
        box("lid", L, R, 0.0, D, f"{H} - 25mm", H, MEDIUM_FINE, MAT),
        box("handle_left", f"{L} - 16mm", f"{L} - 1mm", hy0, hy1, hz0, hz1, FINE, HANDLE),
        box("handle_right", f"{R} + 1mm", f"{R} + 16mm", hy0, hy1, hz0, hz1, FINE, HANDLE),
    ]
    return package("storage_box", "Storage Box with Lid", ((200, 800), (150, 600), (100, 450)),
                   (400, 300, 200), forms,
                   [(300, 200, 150), (400, 300, 200), (500, 350, 250), (600, 400, 300)])


FAMILIES = [
    ("trash_can_round_pedal", trash_can_round_pedal),
    ("trash_can_round_swing", trash_can_round_swing),
    ("trash_can_rect_pedal", trash_can_rect_pedal),
    ("bath_mat", bath_mat),
    ("soap_dispenser", soap_dispenser),
    ("tumbler", tumbler),
    ("towel_stand", towel_stand),
    ("clothes_rack", clothes_rack),
    ("drying_rack", drying_rack),
    ("floor_mirror", floor_mirror),
    ("plant_stand_tiered", plant_stand_tiered),
    ("display_pedestal", display_pedestal),
    ("valet_stand", valet_stand),
    ("patio_umbrella", patio_umbrella),
    ("storage_box", storage_box),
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
        print("stale bundled utility objects (run scripts/gen_utility.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Write the bundled chairs and seating (ADR 0039 wave 3, ADR 0013 §12).

Loveseat, armchair, club chair, recliner, three modular sofa units, an
L-shaped sectional sofa, chaise longue, dining chair and armchair, office
task chair, bar, counter and low stools, three benches, ottoman, round
pouf, rocking chair and outdoor lounge chair into
library/standard/furniture/<name>.ffa. The sofa is scripts/gen_furniture.py's.

    python3 scripts/gen_seating.py           # write the files
    python3 scripts/gen_seating.py --check   # fail if a file is stale

The furniture frame and helpers of scripts/gen_tables.py: level families,
x the width centred, the back at y = 0 and the depth to +y, z up from the
floor. The Bar Stool, Low Stool and Round Pouf are round (Diameter, centre
at y = Diameter / 2); a stool's Height is its seat height. The Chaise
Longue's backrest is at y = 0 and its length is Depth. The Sectional Sofa
L-Shaped and the Modular Sofa One-Arm Unit are drawn one hand (the chaise
at +x, the arm at -x); the instance's Flip Hand gives the other. Coarse is
one box, medium the frame, legs or base, seat, back and arms, fine the
cushions, arm pads and fronts, piping, castor wheels and forks, aprons,
stretchers, slats and spindles; a medium part that fine splits shows at
medium only. Parts stand 1 mm apart. Material is the wooden seats, backs
and slats, Frame material the legs, bases, rockers and castors, Fabric
material the upholstery and cushions, Handle material the recliner lever
and the office chair's arm pads. Types are common nominal sizes in mm named
by size, not checked against a standard; Width, Depth (or Diameter) and
Height have a min and max for flex all.
"""

import json
import math
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from gen_storage import split, wheel, xform  # noqa: E402
from gen_tables import (  # noqa: E402
    COARSE, D, FABRIC, FINE, FRAME, H, HANDLE, L, MAT, MEDIUM, MEDIUM_FINE, R, box, disc, form, g,
    minus, package, plus, times)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"

RAD, CY = "Diameter / 2", "Diameter / 2"


# ------------------------------------------------------------- helpers

def coef(c):
    return f"{c:.8f}".rstrip("0").rstrip(".")


def lin(base, terms):
    """`base` plus each `c * e` of `terms`; zero terms are dropped."""
    s = base
    for c, e in terms:
        if abs(c) < 1e-9:
            continue
        t = e if abs(abs(c) - 1.0) < 1e-9 else times(coef(abs(c)), e)
        s = plus(s, t) if c > 0 else minus(s, t)
    return s


def radial_bar(name, cx, cy, r0, r1, w, deg, z0, z1, levels, mat):
    """A bar `2 w` wide from radius `r0` to `r1` about (`cx`, `cy`) at
    `deg` degrees from +x, from `z0` up to `z1`."""
    c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
    pt = lambda r, side: [lin(cx, [(c, r), (-side * s, w)]), lin(cy, [(s, r), (side * c, w)])]
    return form(name, [pt(r0, -1), pt(r1, -1), pt(r1, 1), pt(r0, 1)], z0, z1, levels, mat)


def half_ring(name, cx, cy, ri, ro, z0, z1, front, levels, mat):
    """Half an annulus about (`cx`, `cy`): the +y half when `front`, else
    the -y half; each is cut 1 mm off the centre line, so the halves stand
    2 mm apart and the ring still reaches `cy` ± `ro`."""
    if front:
        c = plus(cy, "1mm")
        prof = [{"at": [plus(cx, ro), c], "through": [cx, plus(cy, ro)]}, [minus(cx, ro), c],
                {"at": [minus(cx, ri), c], "through": [cx, plus(cy, ri)]}, [plus(cx, ri), c]]
    else:
        c = minus(cy, "1mm")
        prof = [{"at": [minus(cx, ro), c], "through": [cx, minus(cy, ro)]}, [plus(cx, ro), c],
                {"at": [plus(cx, ri), c], "through": [cx, minus(cy, ri)]}, [minus(cx, ri), c]]
    return form(name, prof, z0, z1, levels, mat)


def legs4(x0, x1, y0, y1, s, z0, z1, levels=MEDIUM_FINE, mat=FRAME, prefix="leg"):
    """Four square legs `s` wide in the corners of `x0`..`x1` × `y0`..`y1`."""
    out = []
    n = 0
    for ya, yb in ((y0, plus(y0, s)), (minus(y1, s), y1)):
        for xa, xb in ((x0, plus(x0, s)), (minus(x1, s), x1)):
            n += 1
            out.append(box(f"{prefix}_{n}", xa, xb, ya, yb, z0, z1, levels, mat))
    return out


def row(prefix, x0, x1, y0, y1, z0, z1, n, levels, mat, gap="2mm"):
    """`n` parts side by side along x, `gap` apart."""
    out = []
    for k in range(n):
        a, b = split(x0, x1, n, k, gap)
        out.append(box(f"{prefix}_{k + 1}", a, b, y0, y1, z0, z1, levels, mat))
    return out


def stack(prefix, x0, x1, y0, y1, z0, z1, n, levels, mat, gap="2mm"):
    """`n` parts stacked along z, `gap` apart."""
    out = []
    for k in range(n):
        a, b = split(z0, z1, n, k, gap)
        out.append(box(f"{prefix}_{k + 1}", x0, x1, y0, y1, a, b, levels, mat))
    return out


def coarse(mat=FABRIC):
    return box("body", L, R, 0.0, D, 0.0, H, COARSE, mat)


def round_coarse(mat):
    return disc("body", 0.0, CY, RAD, 0.0, H, COARSE, mat)


# ------------------------------------------------------------- upholstered

def arm(side, x0, x1, z0, z1):
    """An upholstered arm: one block at medium; a body, a front panel and a
    pad on top at fine."""
    return [box(f"arm_{side}", x0, x1, 0.0, D, z0, z1, MEDIUM, FABRIC),
            box(f"arm_{side}_body", x0, x1, 0.0, f"{D} - 41mm", z0, f"{z1} - 61mm", FINE, FABRIC),
            box(f"arm_{side}_front", x0, x1, f"{D} - 40mm", D, z0, f"{z1} - 61mm", FINE, FABRIC),
            box(f"arm_{side}_pad", x0, x1, 0.0, D, f"{z1} - 60mm", z1, FINE, FABRIC)]


def seat_and_back(xl, xr, z0, seat_h, back_d, seats):
    """A back across `xl`..`xr` at y = 0 and a seat in front of it; fine
    splits the seat into a base and `seats` cushions and adds as many back
    cushions."""
    yb = f"{back_d} + 1mm"
    yc = f"{back_d} + 151mm"
    zc = f"{seat_h} - 120mm"
    return [box("back", xl, xr, 0.0, back_d, z0, H, MEDIUM_FINE, FABRIC),
            box("seat", xl, xr, yb, D, z0, seat_h, MEDIUM, FABRIC),
            box("seat_base", xl, xr, yb, D, z0, f"{seat_h} - 121mm", FINE, FABRIC),
            *row("seat_cushion", xl, xr, yc, D, zc, seat_h, seats, FINE, FABRIC),
            *row("back_cushion", xl, xr, yb, f"{back_d} + 150mm", zc, f"{H} - 60mm", seats, FINE, FABRIC)]


def sofa_body(seats, arm_l, arm_r, arm_h, seat_h="430mm", back_d="200mm", leg_h="100mm"):
    """Legs, arms of width `arm_l` / `arm_r` (None for none), a back and a
    seat with `seats` cushions."""
    z0 = f"{leg_h} + 1mm"
    forms = [coarse(), *legs4(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 20mm", "40mm", 0.0, leg_h)]
    xl = f"{L} + {arm_l} + 1mm" if arm_l else L
    xr = f"{R} - {arm_r} - 1mm" if arm_r else R
    if arm_l:
        forms += arm("left", L, f"{L} + {arm_l}", z0, arm_h)
    if arm_r:
        forms += arm("right", f"{R} - {arm_r}", R, z0, arm_h)
    return forms + seat_and_back(xl, xr, z0, seat_h, back_d, seats)


def loveseat():
    return package("loveseat", "Loveseat", ((1200, 1800), (750, 1000), (750, 950)), (1500, 850, 850),
                   sofa_body(2, "150mm", "150mm", "620mm"),
                   [(1300, 850, 850), (1500, 850, 850), (1600, 900, 850), (1750, 950, 900)])


def armchair():
    return package("armchair", "Armchair", ((650, 1000), (700, 1000), (750, 1050)), (850, 850, 850),
                   sofa_body(1, "150mm", "150mm", "620mm"),
                   [(750, 800, 850), (850, 850, 850), (950, 900, 900)])


def club_chair():
    """Low and deep, with wide arms nearly as high as the back."""
    return package("club_chair", "Club Chair", ((750, 1100), (750, 1050), (650, 900)), (900, 900, 750),
                   sofa_body(1, "220mm", "220mm", f"{H} - 120mm", seat_h="400mm", leg_h="60mm"),
                   [(800, 850, 720), (900, 900, 750), (1000, 950, 780)])


def modular_armless():
    return package("modular_sofa_armless", "Modular Sofa Armless Unit", ((600, 1100), (800, 1100), (700, 950)),
                   (800, 950, 800), sofa_body(1, None, None, None),
                   [(700, 950, 800), (800, 950, 800), (900, 1000, 800)])


def modular_one_arm():
    return package("modular_sofa_one_arm", "Modular Sofa One-Arm Unit", ((750, 1250), (800, 1100), (700, 950)),
                   (950, 950, 800), sofa_body(1, "150mm", None, "620mm"),
                   [(850, 950, 800), (950, 950, 800), (1050, 1000, 800)])


def modular_corner():
    """A back along y = 0 and another along the -x side, one seat cushion
    and a back cushion against each back."""
    bd = "200mm"
    z0, seat_h = "101mm", "430mm"
    xs = f"{L} + {bd} + 1mm"
    yb = f"{bd} + 1mm"
    zc = f"{seat_h} - 120mm"
    forms = [coarse(), *legs4(f"{L} + 20mm", f"{R} - 20mm", "20mm", f"{D} - 20mm", "40mm", 0.0, "100mm"),
             box("back_side", L, f"{L} + {bd}", 0.0, D, z0, H, MEDIUM_FINE, FABRIC),
             box("back", xs, R, 0.0, bd, z0, H, MEDIUM_FINE, FABRIC),
             box("seat", xs, R, yb, D, z0, seat_h, MEDIUM, FABRIC),
             box("seat_base", xs, R, yb, D, z0, f"{seat_h} - 121mm", FINE, FABRIC),
             box("seat_cushion", f"{L} + {bd} + 151mm", R, f"{bd} + 151mm", D, zc, seat_h, FINE, FABRIC),
             box("back_cushion", f"{L} + {bd} + 151mm", R, yb, f"{bd} + 150mm", zc, f"{H} - 60mm", FINE,
                 FABRIC),
             box("back_cushion_side", xs, f"{L} + {bd} + 150mm", yb, D, zc, f"{H} - 60mm", FINE, FABRIC)]
    return package("modular_sofa_corner", "Modular Sofa Corner Unit", ((800, 1100), (800, 1100), (700, 950)),
                   (950, 950, 800), forms, [(900, 900, 800), (950, 950, 800), (1000, 1000, 800)])


def sectional():
    """A sofa with a chaise 800 mm wide at the +x end reaching Depth; the
    main seat is 950 mm deep. Flip Hand puts the chaise at -x."""
    a, bd, md, c = "150mm", "200mm", "950mm", "800mm"
    z0, seat_h = "101mm", "430mm"
    xl, xr = f"{L} + {a} + 1mm", f"{R} - {a} - 1mm"
    xc = f"{R} - {a} - {c}"
    yb, yc = f"{bd} + 1mm", f"{bd} + 151mm"
    zc = f"{seat_h} - 120mm"
    forms = [coarse()]
    for n, (x0, y0) in enumerate([(f"{L} + 20mm", "20mm"), (f"{R} - 60mm", "20mm"),
                                  (f"{L} + 20mm", f"{md} - 60mm"), (f"{R} - 60mm", f"{D} - 60mm"),
                                  (f"{xc} + 20mm", f"{D} - 60mm")]):
        forms.append(box(f"leg_{n + 1}", x0, plus(x0, "40mm"), y0, plus(y0, "40mm"), 0.0, "100mm",
                         MEDIUM_FINE, FRAME))
    forms += [
        box("arm_left", L, f"{L} + {a}", 0.0, md, z0, "620mm", MEDIUM, FABRIC),
        box("arm_left_body", L, f"{L} + {a}", 0.0, f"{md} - 41mm", z0, "559mm", FINE, FABRIC),
        box("arm_left_front", L, f"{L} + {a}", f"{md} - 40mm", md, z0, "559mm", FINE, FABRIC),
        box("arm_left_pad", L, f"{L} + {a}", 0.0, md, "560mm", "620mm", FINE, FABRIC),
        *arm("right", f"{R} - {a}", R, z0, "620mm"),
        box("back", xl, xr, 0.0, bd, z0, H, MEDIUM_FINE, FABRIC),
        box("seat", xl, f"{xc} - 1mm", yb, md, z0, seat_h, MEDIUM, FABRIC),
        box("seat_base", xl, f"{xc} - 1mm", yb, md, z0, f"{seat_h} - 121mm", FINE, FABRIC),
        *row("seat_cushion", xl, f"{xc} - 1mm", yc, md, zc, seat_h, 2, FINE, FABRIC),
        box("chaise", xc, xr, yb, D, z0, seat_h, MEDIUM, FABRIC),
        box("chaise_base", xc, xr, yb, D, z0, f"{seat_h} - 121mm", FINE, FABRIC),
        box("chaise_cushion", xc, xr, yc, D, zc, seat_h, FINE, FABRIC),
        *row("back_cushion", xl, xr, yb, f"{bd} + 150mm", zc, f"{H} - 60mm", 3, FINE, FABRIC),
    ]
    return package("sectional_sofa", "Sectional Sofa L-Shaped", ((2200, 3400), (1500, 1900), (750, 950)),
                   (2700, 1600, 850), forms,
                   [(2400, 1600, 850), (2700, 1600, 850), (3000, 1700, 850), (3300, 1800, 850)])


def recliner():
    """Arms and back to the floor, a plinth under the seat; fine adds a
    folded footrest panel, three stacked back cushions and a side lever."""
    a, bd = "180mm", "250mm"
    seat_h, arm_h = "470mm", "650mm"
    xl, xr = f"{L} + {a} + 1mm", f"{R} - {a} - 1mm"
    yb = f"{bd} + 1mm"
    zc = f"{seat_h} - 120mm"
    forms = [coarse(),
             *arm("left", L, f"{L} + {a}", 0.0, arm_h), *arm("right", f"{R} - {a}", R, 0.0, arm_h),
             box("back", xl, xr, 0.0, bd, 0.0, H, MEDIUM_FINE, FABRIC),
             box("plinth", f"{xl} + 20mm", f"{xr} - 20mm", yb, f"{D} - 80mm", 0.0, "59mm", MEDIUM_FINE, FRAME),
             box("seat", xl, xr, yb, D, "60mm", seat_h, MEDIUM, FABRIC),
             box("seat_base", xl, xr, yb, f"{D} - 61mm", "60mm", f"{seat_h} - 121mm", FINE, FABRIC),
             box("footrest", xl, xr, f"{D} - 60mm", D, "60mm", f"{seat_h} - 121mm", FINE, FABRIC),
             box("seat_cushion", xl, xr, f"{bd} + 151mm", D, zc, seat_h, FINE, FABRIC),
             *stack("back_cushion", xl, xr, yb, f"{bd} + 150mm", zc, f"{H} - 20mm", 3, FINE, FABRIC),
             box("lever", f"{R} + 1mm", f"{R} + 16mm", f"{D} - 260mm", f"{D} - 230mm", "300mm", "420mm", FINE,
                 HANDLE)]
    return package("recliner", "Recliner", ((750, 1050), (850, 1050), (950, 1150)), (900, 950, 1050), forms,
                   [(850, 900, 1000), (900, 950, 1050), (1000, 1000, 1100)])


def chaise_longue():
    """A base on legs, a raked backrest at y = 0; fine adds a mattress
    cushion and a head pillow on the backrest."""
    b = "351mm"
    forms = [coarse(), *legs4(f"{L} + 30mm", f"{R} - 30mm", "30mm", f"{D} - 30mm", "40mm", 0.0, "150mm"),
             box("base", L, R, 0.0, D, "151mm", "350mm", MEDIUM_FINE, FABRIC),
             xform("backrest", [[0.0, b], ["550mm", b], ["150mm", H], [0.0, H]], L, R, MEDIUM_FINE, FABRIC),
             box("cushion", f"{L} + 20mm", f"{R} - 20mm", "551mm", f"{D} - 20mm", b, "450mm", FINE, FABRIC)]
    face = lambda z: f"550mm - 400mm * ({z} - {b}) / (Height - {b})"
    za, zb = "Height - 250mm", "Height - 50mm"
    pillow = [[f"{face(za)} + 2mm", za], [f"{face(za)} + 82mm", za], [f"{face(zb)} + 82mm", zb],
              [f"{face(zb)} + 2mm", zb]]
    forms.append(xform("pillow", pillow, f"{L} + 60mm", f"{R} - 60mm", FINE, FABRIC))
    return package("chaise_longue", "Chaise Longue", ((600, 900), (1500, 2000), (750, 950)), (700, 1700, 850),
                   forms, [(650, 1600, 800), (700, 1700, 850), (800, 1800, 850)])


# ------------------------------------------------------------- chairs

def chair_frame(seat0, seat1):
    """Back posts the full height at y = 0, front legs to the seat, a seat
    and a backrest panel between the posts; fine splits the backrest into a
    top rail and three slats and adds aprons, side stretchers and a seat
    pad."""
    s = "35mm"
    xi0, xi1 = f"{L} + 36mm", f"{R} - 36mm"
    zb = f"{seat1} + 150mm"
    under = f"{seat0} - 1mm"
    a0 = f"{seat0} - 80mm"
    forms = [
        coarse(MAT),
        box("post_left", L, f"{L} + {s}", 0.0, s, 0.0, H, MEDIUM_FINE, MAT),
        box("post_right", f"{R} - {s}", R, 0.0, s, 0.0, H, MEDIUM_FINE, MAT),
        box("leg_left", L, f"{L} + {s}", f"{D} - {s}", D, 0.0, under, MEDIUM_FINE, MAT),
        box("leg_right", f"{R} - {s}", R, f"{D} - {s}", D, 0.0, under, MEDIUM_FINE, MAT),
        box("seat", L, R, "36mm", D, seat0, seat1, MEDIUM_FINE, MAT),
        box("backrest", xi0, xi1, "5mm", "30mm", zb, H, MEDIUM, MAT),
        box("top_rail", xi0, xi1, "5mm", "30mm", f"{H} - 80mm", H, FINE, MAT),
        *row("slat", f"{L} + 80mm", f"{R} - 80mm", "10mm", "25mm", zb, f"{H} - 81mm", 3, FINE, MAT, gap="40mm"),
        box("apron_back", xi0, xi1, "5mm", "30mm", a0, under, FINE, MAT),
        box("apron_front", xi0, xi1, f"{D} - 30mm", f"{D} - 5mm", a0, under, FINE, MAT),
        box("apron_left", f"{L} + 5mm", f"{L} + 30mm", "36mm", f"{D} - 36mm", a0, under, FINE, MAT),
        box("apron_right", f"{R} - 30mm", f"{R} - 5mm", "36mm", f"{D} - 36mm", a0, under, FINE, MAT),
        box("stretcher_left", f"{L} + 8mm", f"{L} + 27mm", "36mm", f"{D} - 36mm", "150mm", "175mm", FINE, MAT),
        box("stretcher_right", f"{R} - 27mm", f"{R} - 8mm", "36mm", f"{D} - 36mm", "150mm", "175mm", FINE, MAT),
    ]
    return forms


def dining_chair():
    seat0, seat1 = "420mm", "450mm"
    forms = chair_frame(seat0, seat1)
    forms.append(box("seat_pad", f"{L} + 20mm", f"{R} - 20mm", "50mm", f"{D} - 10mm", f"{seat1} + 1mm",
                     f"{seat1} + 30mm", FINE, FABRIC))
    return package("dining_chair", "Dining Chair", ((400, 550), (450, 620), (800, 1050)), (450, 520, 880),
                   forms, [(420, 500, 850), (450, 520, 880), (480, 550, 950)])


def dining_armchair():
    """The dining chair with arms on posts over the front legs."""
    seat0, seat1, arm_h = "420mm", "450mm", "650mm"
    forms = chair_frame(seat0, seat1)
    for side, (x0, x1, p0, p1) in (("left", (L, f"{L} + 50mm", f"{L} + 5mm", f"{L} + 30mm")),
                                   ("right", (f"{R} - 50mm", R, f"{R} - 30mm", f"{R} - 5mm"))):
        forms += [box(f"arm_post_{side}", p0, p1, f"{D} - 60mm", f"{D} - 35mm", f"{seat1} + 1mm",
                      f"{arm_h} - 1mm", MEDIUM_FINE, MAT),
                  box(f"armrest_{side}", x0, x1, "36mm", D, arm_h, f"{arm_h} + 25mm", MEDIUM_FINE, MAT),
                  box(f"arm_pad_{side}", plus(x0, "5mm"), minus(x1, "5mm"), "120mm", f"{D} - 60mm",
                      f"{arm_h} + 26mm", f"{arm_h} + 40mm", FINE, FABRIC)]
    forms.append(box("seat_pad", f"{L} + 35mm", f"{R} - 35mm", "50mm", f"{D} - 10mm", f"{seat1} + 1mm",
                     f"{seat1} + 30mm", FINE, FABRIC))
    return package("dining_armchair", "Dining Armchair", ((520, 650), (500, 640), (800, 1050)),
                   (580, 560, 900), forms, [(550, 540, 880), (580, 560, 900), (620, 600, 950)])


def castor(n, x, y):
    """A castor at (`x`, `y`): a block at medium, a wheel and a fork at
    fine, from the floor to 100 mm."""
    return [box(f"castor_{n}", minus(x, "15mm"), plus(x, "15mm"), minus(y, "35mm"), plus(y, "35mm"), 0.0,
                "100mm", MEDIUM, FRAME),
            wheel(f"wheel_{n}", x, y, "35mm", "12mm"),
            box(f"fork_{n}", minus(x, "15mm"), plus(x, "15mm"), minus(y, "20mm"), plus(y, "20mm"), "71mm",
                "100mm", FINE, FRAME)]


def office_task_chair():
    """A five-star base on castors (one arm to the front, its castor at
    Depth), a hub, gas column and seat mechanism, a seat, a backrest at
    y = 0 and arm rests at the sides; fine splits the seat and back into
    shell and cushion and adds the back spine."""
    rb = "0.42 * Depth"
    cy = f"Depth - {rb}"
    rt = f"{rb} - 35mm"
    r1 = f"{rb} - 15mm"
    seat0, seat1, arm_h, back0 = "420mm", "500mm", "700mm", "580mm"
    forms = [coarse(FABRIC)]
    for k in range(5):
        deg = 90 + 72 * k
        c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
        forms.append(radial_bar(f"base_arm_{k + 1}", 0.0, cy, "46mm", r1, "18mm", deg, "101mm", "131mm",
                                MEDIUM_FINE, FRAME))
        forms += castor(k + 1, lin(0.0, [(c, rt)]) if abs(c) > 1e-9 else "0mm", lin(cy, [(s, rt)]))
    forms += [
        disc("hub", 0.0, cy, "45mm", "101mm", "160mm", MEDIUM_FINE, FRAME),
        disc("column", 0.0, cy, "25mm", "161mm", f"{seat0} - 71mm", MEDIUM_FINE, FRAME),
        box("mechanism", "-100mm", "100mm", f"{cy} - 120mm", f"{cy} + 120mm", f"{seat0} - 70mm",
            f"{seat0} - 1mm", MEDIUM_FINE, FRAME),
        box("seat", f"{L} + 61mm", f"{R} - 61mm", "70mm", f"{D} - 40mm", seat0, seat1, MEDIUM, FABRIC),
        box("seat_shell", f"{L} + 61mm", f"{R} - 61mm", "70mm", f"{D} - 40mm", seat0, f"{seat0} + 20mm", FINE,
            MAT),
        box("seat_cushion", f"{L} + 66mm", f"{R} - 66mm", "75mm", f"{D} - 45mm", f"{seat0} + 21mm", seat1, FINE,
            FABRIC),
        box("backrest", f"{L} + 90mm", f"{R} - 90mm", 0.0, "50mm", back0, H, MEDIUM, FABRIC),
        box("back_shell", f"{L} + 90mm", f"{R} - 90mm", 0.0, "20mm", back0, H, FINE, FRAME),
        box("back_cushion", f"{L} + 100mm", f"{R} - 100mm", "21mm", "50mm", f"{back0} + 10mm", f"{H} - 10mm",
            FINE, FABRIC),
        box("spine", "-25mm", "25mm", "10mm", "40mm", f"{seat0} - 60mm", f"{back0} - 1mm", FINE, FRAME),
        box("spine_link", "-25mm", "25mm", "41mm", f"{cy} - 121mm", f"{seat0} - 60mm", f"{seat0} - 30mm", FINE,
            FRAME),
    ]
    for side, (p0, p1, a0, a1) in (("left", (f"{L} + 20mm", f"{L} + 50mm", L, f"{L} + 60mm")),
                                   ("right", (f"{R} - 50mm", f"{R} - 20mm", f"{R} - 60mm", R))):
        forms += [box(f"arm_post_{side}", p0, p1, f"{cy} - 30mm", f"{cy} + 30mm", seat0, f"{arm_h} - 1mm",
                      MEDIUM_FINE, FRAME),
                  box(f"arm_pad_{side}", a0, a1, f"{cy} - 150mm", f"{cy} + 150mm", arm_h, f"{arm_h} + 30mm",
                      MEDIUM_FINE, HANDLE)]
    return package("office_task_chair", "Office Task Chair", ((600, 760), (600, 760), (900, 1250)),
                   (650, 650, 1050), forms, [(600, 600, 950), (650, 650, 1050), (700, 700, 1150)])


def rocking_chair():
    """Two rockers (a flat top over an arc touching the floor) under the
    legs, a seat, arms on the front legs, a backrest between the back
    posts; fine splits the backrest into a top rail and spindles and adds
    side stretchers and a seat cushion."""
    s = "40mm"
    seat0, seat1, arm_h = "420mm", "450mm", "650mm"
    rocker = [{"at": [0.0, "60mm"], "through": [f"{D} / 2", 0.0]}, [D, "60mm"], [D, "100mm"], [0.0, "100mm"]]
    xi0, xi1 = f"{L} + 41mm", f"{R} - 41mm"
    zb = f"{seat1} + 80mm"
    forms = [coarse(MAT)]
    for side, (x0, x1) in (("left", (L, f"{L} + {s}")), ("right", (f"{R} - {s}", R))):
        forms += [xform(f"rocker_{side}", rocker, x0, x1, MEDIUM_FINE, FRAME),
                  box(f"post_{side}", x0, x1, "120mm", "160mm", "101mm", H, MEDIUM_FINE, MAT),
                  box(f"leg_{side}", x0, x1, f"{D} - 200mm", f"{D} - 160mm", "101mm", f"{arm_h} - 1mm",
                      MEDIUM_FINE, MAT),
                  box(f"arm_{side}", x0, x1, "161mm", f"{D} - 120mm", arm_h, f"{arm_h} + 25mm", MEDIUM_FINE, MAT),
                  box(f"stretcher_{side}", plus(x0, "8mm"), minus(x1, "8mm"), "161mm", f"{D} - 201mm", "250mm",
                      "280mm", FINE, MAT)]
    forms += [
        box("seat", xi0, xi1, "161mm", f"{D} - 150mm", seat0, seat1, MEDIUM_FINE, MAT),
        box("backrest", xi0, xi1, "125mm", "155mm", zb, H, MEDIUM, MAT),
        box("top_rail", xi0, xi1, "125mm", "155mm", f"{H} - 80mm", H, FINE, MAT),
        box("bottom_rail", xi0, xi1, "125mm", "155mm", zb, f"{zb} + 40mm", FINE, MAT),
        *row("spindle", f"{L} + 61mm", f"{R} - 61mm", "130mm", "150mm", f"{zb} + 41mm", f"{H} - 81mm", 5, FINE,
             MAT, gap="60mm"),
        box("seat_cushion", f"{L} + 60mm", f"{R} - 60mm", "170mm", f"{D} - 160mm", f"{seat1} + 1mm",
            f"{seat1} + 40mm", FINE, FABRIC),
    ]
    return package("rocking_chair", "Rocking Chair", ((560, 720), (750, 1000), (950, 1150)), (640, 880, 1050),
                   forms, [(600, 850, 1000), (640, 880, 1050), (700, 950, 1100)])


def outdoor_lounge_chair():
    """A low raked seat and a back leaning back to y = 0 between legs, wide
    flat arms; fine splits the seat into slats front to back and the back
    into upright slats and adds stretchers."""
    a = "580mm"
    xi0, xi1 = f"{L} + 51mm", f"{R} - 51mm"
    y0, y1 = "300mm", f"{D} - 60mm"
    zs = lambda y: f"300mm + ({y} - 300mm) * 70mm / (Depth - 360mm)"
    seat = lambda ya, yb: [[ya, zs(ya)], [yb, zs(yb)], [yb, f"{zs(yb)} + 30mm"], [ya, f"{zs(ya)} + 30mm"]]
    back = [["250mm", "300mm"], ["280mm", "300mm"], ["30mm", H], [0.0, H]]
    forms = [coarse(MAT), xform("seat", seat(y0, y1), xi0, xi1, MEDIUM, MAT),
             xform("back", back, xi0, xi1, MEDIUM, MAT)]
    for k in range(5):
        ya, yb = split(y0, y1, 5, k, gap="12mm")
        forms.append(xform(f"seat_slat_{k + 1}", seat(ya, yb), xi0, xi1, FINE, MAT))
        xa, xb = split(xi0, xi1, 5, k, gap="15mm")
        forms.append(xform(f"back_slat_{k + 1}", back, xa, xb, FINE, MAT))
    for side, (x0, x1, l0, l1) in (("left", (L, f"{L} + 90mm", f"{L} + 10mm", f"{L} + 50mm")),
                                   ("right", (f"{R} - 90mm", R, f"{R} - 50mm", f"{R} - 10mm"))):
        forms += [box(f"leg_back_{side}", l0, l1, "200mm", "250mm", 0.0, f"{a} - 1mm", MEDIUM_FINE, FRAME),
                  box(f"leg_front_{side}", l0, l1, f"{D} - 150mm", f"{D} - 100mm", 0.0, f"{a} - 1mm", MEDIUM_FINE,
                      FRAME),
                  box(f"arm_{side}", x0, x1, "200mm", D, a, f"{a} + 25mm", MEDIUM_FINE, MAT)]
    forms += [box("stretcher_back", xi0, xi1, "205mm", "245mm", "150mm", "190mm", FINE, FRAME),
              box("stretcher_front", xi0, xi1, f"{D} - 145mm", f"{D} - 105mm", "150mm", "190mm", FINE, FRAME)]
    return package("outdoor_lounge_chair", "Outdoor Lounge Chair", ((650, 820), (800, 1000), (850, 1050)),
                   (740, 900, 950), forms, [(700, 850, 900), (740, 900, 950), (800, 950, 1000)])


# ------------------------------------------------------------- stools

def bar_stool():
    """A round base, a gas column, a seat plate and a round seat; fine
    splits the column into two sleeves and the seat into shell and
    cushion, and adds a foot ring on two spokes."""
    ri, ro = "0.3 * Diameter", "0.3 * Diameter + 20mm"
    zr0, zr1 = f"{H} - 460mm", f"{H} - 440mm"
    sr = "0.43 * Diameter"
    forms = [
        round_coarse(FABRIC),
        disc("base", 0.0, CY, RAD, 0.0, "25mm", MEDIUM_FINE, FRAME),
        disc("column", 0.0, CY, "25mm", "26mm", f"{H} - 61mm", MEDIUM, FRAME),
        disc("column_lower", 0.0, CY, "25mm", "26mm", f"{H} - 301mm", FINE, FRAME),
        disc("column_upper", 0.0, CY, "20mm", f"{H} - 300mm", f"{H} - 91mm", FINE, FRAME),
        disc("seat_plate", 0.0, CY, "80mm", f"{H} - 90mm", f"{H} - 61mm", FINE, FRAME),
        disc("seat", 0.0, CY, sr, f"{H} - 60mm", H, MEDIUM, FABRIC),
        disc("seat_shell", 0.0, CY, sr, f"{H} - 60mm", f"{H} - 41mm", FINE, MAT),
        disc("seat_cushion", 0.0, CY, f"{sr} - 5mm", f"{H} - 40mm", H, FINE, FABRIC),
        half_ring("foot_ring_front", 0.0, CY, ri, ro, zr0, zr1, True, FINE, FRAME),
        half_ring("foot_ring_back", 0.0, CY, ri, ro, zr0, zr1, False, FINE, FRAME),
        box("spoke_left", f"-{g(ri)} + 6mm", "-26mm", f"{CY} - 8mm", f"{CY} + 8mm", zr0, zr1, FINE, FRAME),
        box("spoke_right", "26mm", f"{ri} - 6mm", f"{CY} - 8mm", f"{CY} + 8mm", zr0, zr1, FINE, FRAME),
    ]
    return package("bar_stool", "Bar Stool", ((360, 480), (700, 820)), (420, 760), forms,
                   [(380, 700), (420, 760), (450, 800)])


def counter_stool():
    """Four legs and a square seat; fine splits the seat into a board and
    a cushion and adds aprons and foot rails."""
    s = "35mm"
    under = f"{H} - 41mm"
    a0 = f"{H} - 120mm"
    forms = [coarse(MAT), *legs4(L, R, 0.0, D, s, 0.0, under, MEDIUM_FINE, MAT),
             box("seat", L, R, 0.0, D, f"{H} - 40mm", H, MEDIUM, MAT),
             box("seat_board", L, R, 0.0, D, f"{H} - 40mm", f"{H} - 21mm", FINE, MAT),
             box("seat_cushion", f"{L} + 10mm", f"{R} - 10mm", "10mm", f"{D} - 10mm", f"{H} - 20mm", H, FINE,
                 FABRIC)]
    xi0, xi1 = f"{L} + 36mm", f"{R} - 36mm"
    yi0, yi1 = "36mm", f"{D} - 36mm"
    for z0, z1, tag in ((a0, under, "apron"), ("250mm", "280mm", "foot_rail")):
        forms += [box(f"{tag}_back", xi0, xi1, "5mm", "30mm", z0, z1, FINE, MAT),
                  box(f"{tag}_front", xi0, xi1, f"{D} - 30mm", f"{D} - 5mm", z0, z1, FINE, MAT),
                  box(f"{tag}_left", f"{L} + 5mm", f"{L} + 30mm", yi0, yi1, z0, z1, FINE, MAT),
                  box(f"{tag}_right", f"{R} - 30mm", f"{R} - 5mm", yi0, yi1, z0, z1, FINE, MAT)]
    return package("counter_stool", "Counter Stool", ((360, 480), (360, 480), (580, 700)), (420, 420, 650),
                   forms, [(380, 380, 610), (420, 420, 650), (450, 450, 660)])


def low_stool():
    """A round seat on three legs; fine splits the seat into a board and a
    cushion and adds a hub and three braces to the legs."""
    rl = "0.32 * Diameter"
    forms = [round_coarse(MAT),
             disc("seat", 0.0, CY, RAD, f"{H} - 30mm", H, MEDIUM, MAT),
             disc("seat_board", 0.0, CY, RAD, f"{H} - 30mm", f"{H} - 16mm", FINE, MAT),
             disc("seat_cushion", 0.0, CY, f"{RAD} - 10mm", f"{H} - 15mm", H, FINE, FABRIC),
             disc("hub", 0.0, CY, "30mm", "120mm", "150mm", FINE, MAT)]
    for k, deg in enumerate((90, 210, 330)):
        c, s = math.cos(math.radians(deg)), math.sin(math.radians(deg))
        x = lin(0.0, [(c, rl)]) if abs(c) > 1e-9 else "0mm"
        forms += [disc(f"leg_{k + 1}", x, lin(CY, [(s, rl)]), "18mm", 0.0, f"{H} - 31mm", MEDIUM_FINE, MAT),
                  radial_bar(f"brace_{k + 1}", 0.0, CY, "31mm", f"{rl} - 19mm", "10mm", deg, "120mm", "150mm",
                             FINE, MAT)]
    return package("low_stool", "Low Stool", ((280, 450), (300, 480)), (350, 450), forms,
                   [(300, 350), (350, 450), (400, 460)])


# ------------------------------------------------------------- benches

def bench():
    """A top on four legs; fine splits the top into slats and adds aprons,
    end rails and a stretcher."""
    under = f"{H} - 41mm"
    forms = [coarse(MAT), box("top", L, R, 0.0, D, f"{H} - 40mm", H, MEDIUM, MAT)]
    for k in range(4):
        y0, y1 = split(0.0, D, 4, k, gap="8mm")
        forms.append(box(f"slat_{k + 1}", L, R, y0, y1, f"{H} - 40mm", H, FINE, MAT))
    forms += legs4(f"{L} + 50mm", f"{R} - 50mm", "20mm", f"{D} - 20mm", "50mm", 0.0, under, MEDIUM_FINE, FRAME)
    for side, (x0, x1) in (("left", (f"{L} + 55mm", f"{L} + 95mm")), ("right", (f"{R} - 95mm", f"{R} - 55mm"))):
        forms.append(box(f"end_rail_{side}", x0, x1, "71mm", f"{D} - 71mm", "100mm", "140mm", FINE, FRAME))
    forms += [
        box("stretcher", f"{L} + 101mm", f"{R} - 101mm", f"{D} / 2 - 20mm", f"{D} / 2 + 20mm", "100mm", "140mm",
            FINE, FRAME),
        box("apron_back", f"{L} + 101mm", f"{R} - 101mm", "25mm", "45mm", f"{H} - 120mm", under, FINE, FRAME),
        box("apron_front", f"{L} + 101mm", f"{R} - 101mm", f"{D} - 45mm", f"{D} - 25mm", f"{H} - 120mm", under,
            FINE, FRAME),
    ]
    return package("bench", "Bench", ((800, 2000), (300, 450), (400, 480)), (1200, 380, 450), forms,
                   [(900, 350, 450), (1200, 380, 450), (1500, 400, 450), (1800, 400, 450)])


def bench_with_back():
    """Two side frames (a back post, a seat rail and a front leg in one
    piece), a seat and a backrest between them; fine splits the seat and
    backrest into slats and adds lower side rails and a stretcher between
    them."""
    s0, s1 = "350mm", "450mm"
    side = [[0.0, 0.0], ["60mm", 0.0], ["60mm", s0], [f"{D} - 60mm", s0], [f"{D} - 60mm", 0.0], [D, 0.0],
            [D, s1], ["60mm", s1], ["60mm", H], [0.0, H]]
    xi0, xi1 = f"{L} + 51mm", f"{R} - 51mm"
    zb0, zb1 = f"{s1} + 80mm", f"{H} - 20mm"
    forms = [coarse(MAT), xform("side_left", side, L, f"{L} + 50mm", MEDIUM_FINE, FRAME),
             xform("side_right", side, f"{R} - 50mm", R, MEDIUM_FINE, FRAME),
             box("seat", xi0, xi1, "61mm", D, f"{s1} - 40mm", s1, MEDIUM, MAT),
             box("backrest", xi0, xi1, "15mm", "45mm", zb0, zb1, MEDIUM, MAT),
             *stack("back_slat", xi0, xi1, "15mm", "45mm", zb0, zb1, 3, FINE, MAT, gap="30mm"),
             box("lower_rail_left", L, f"{L} + 50mm", "61mm", f"{D} - 61mm", "120mm", "160mm", FINE, FRAME),
             box("lower_rail_right", f"{R} - 50mm", R, "61mm", f"{D} - 61mm", "120mm", "160mm", FINE, FRAME),
             box("stretcher", xi0, xi1, f"{D} / 2 - 20mm", f"{D} / 2 + 20mm", "120mm", "160mm", FINE, FRAME)]
    for k in range(4):
        y0, y1 = split("61mm", D, 4, k, gap="8mm")
        forms.append(box(f"seat_slat_{k + 1}", xi0, xi1, y0, y1, f"{s1} - 40mm", s1, FINE, MAT))
    return package("bench_with_back", "Bench with Back", ((1000, 1800), (450, 620), (750, 950)),
                   (1200, 520, 850), forms, [(1000, 500, 800), (1200, 520, 850), (1500, 550, 850)])


def outdoor_bench():
    """Back legs the full height, front legs up to the arms, seat rails and
    arms at each end, a slatted seat and back; fine adds a middle seat
    support, lower side rails and a stretcher between them."""
    s0, s1, a = "380mm", "440mm", "620mm"
    xi0, xi1 = f"{L} + 51mm", f"{R} - 51mm"
    zb0, zb1 = f"{s1} + 80mm", f"{H} - 10mm"
    forms = [coarse(MAT)]
    for side, (x0, x1) in (("left", (L, f"{L} + 50mm")), ("right", (f"{R} - 50mm", R))):
        forms += [box(f"leg_back_{side}", x0, x1, 0.0, "60mm", 0.0, H, MEDIUM_FINE, FRAME),
                  box(f"leg_front_{side}", x0, x1, f"{D} - 60mm", D, 0.0, f"{a} - 1mm", MEDIUM_FINE, FRAME),
                  box(f"seat_rail_{side}", x0, x1, "61mm", f"{D} - 61mm", s0, s1, MEDIUM_FINE, FRAME),
                  box(f"arm_{side}", x0, x1, "61mm", D, a, f"{a} + 30mm", MEDIUM_FINE, MAT),
                  box(f"lower_rail_{side}", x0, x1, "61mm", f"{D} - 61mm", "120mm", "160mm", FINE, FRAME)]
    forms += [box("seat", xi0, xi1, "61mm", f"{D} - 5mm", f"{s1} - 30mm", s1, MEDIUM, MAT),
              box("backrest", xi0, xi1, "10mm", "40mm", zb0, zb1, MEDIUM, MAT),
              *stack("back_slat", xi0, xi1, "10mm", "40mm", zb0, zb1, 4, FINE, MAT, gap="25mm"),
              box("seat_support", "-25mm", "25mm", "61mm", f"{D} - 61mm", s0, f"{s1} - 31mm", FINE, FRAME),
              box("stretcher", xi0, xi1, f"{D} / 2 - 20mm", f"{D} / 2 + 20mm", "120mm", "160mm", FINE, FRAME)]
    for k in range(5):
        y0, y1 = split("61mm", f"{D} - 5mm", 5, k, gap="10mm")
        forms.append(box(f"seat_slat_{k + 1}", xi0, xi1, y0, y1, f"{s1} - 30mm", s1, FINE, MAT))
    return package("outdoor_bench", "Outdoor Bench", ((1100, 1900), (550, 720), (800, 950)), (1500, 620, 880),
                   forms, [(1200, 600, 850), (1500, 620, 880), (1800, 650, 900)])


# ------------------------------------------------------------- ottomans

def ottoman():
    """An upholstered block on four legs; fine splits it into a core and a
    top cushion and adds piping round the seam."""
    zt = f"{H} - 100mm"
    forms = [coarse(), *legs4(f"{L} + 30mm", f"{R} - 30mm", "30mm", f"{D} - 30mm", "40mm", 0.0, "80mm"),
             box("upholstery", L, R, 0.0, D, "81mm", H, MEDIUM, FABRIC),
             box("core", f"{L} + 6mm", f"{R} - 6mm", "6mm", f"{D} - 6mm", "81mm", f"{zt} - 1mm", FINE, FABRIC),
             box("top_cushion", f"{L} + 6mm", f"{R} - 6mm", "6mm", f"{D} - 6mm", zt, H, FINE, FABRIC)]
    p0, p1 = f"{zt} - 8mm", f"{zt} + 8mm"
    forms += [box("piping_back", L, R, 0.0, "5mm", p0, p1, FINE, FABRIC),
              box("piping_front", L, R, f"{D} - 5mm", D, p0, p1, FINE, FABRIC),
              box("piping_left", L, f"{L} + 5mm", "6mm", f"{D} - 6mm", p0, p1, FINE, FABRIC),
              box("piping_right", f"{R} - 5mm", R, "6mm", f"{D} - 6mm", p0, p1, FINE, FABRIC)]
    return package("ottoman", "Ottoman", ((400, 1100), (400, 1100), (350, 480)), (600, 600, 420), forms,
                   [(450, 450, 420), (600, 600, 420), (800, 600, 420), (900, 900, 400)])


def round_pouf():
    """A round upholstered body on four feet; fine splits it into a core
    and a top cushion and adds piping round the seam."""
    zt = f"{H} - 100mm"
    rb = f"{RAD} - 12mm"
    forms = [round_coarse(FABRIC),
             disc("upholstery", 0.0, CY, RAD, "21mm", H, MEDIUM, FABRIC),
             disc("core", 0.0, CY, rb, "21mm", f"{zt} - 1mm", FINE, FABRIC),
             disc("top_cushion", 0.0, CY, rb, zt, H, FINE, FABRIC),
             half_ring("piping_front", 0.0, CY, f"{RAD} - 4mm", RAD, f"{zt} - 6mm", f"{zt} + 6mm", True, FINE,
                       FABRIC),
             half_ring("piping_back", 0.0, CY, f"{RAD} - 4mm", RAD, f"{zt} - 6mm", f"{zt} + 6mm", False, FINE,
                       FABRIC)]
    rf = "0.3 * Diameter"
    for k, (cx, cy) in enumerate([(0.0, minus(CY, rf)), (rf, CY), (0.0, plus(CY, rf)), (minus(0.0, rf), CY)]):
        forms.append(disc(f"foot_{k + 1}", cx, cy, "15mm", 0.0, "20mm", MEDIUM_FINE, FRAME))
    return package("round_pouf", "Round Pouf", ((350, 700), (300, 480)), (450, 420), forms,
                   [(400, 400), (450, 420), (550, 400)])


FAMILIES = [
    ("loveseat", loveseat),
    ("armchair", armchair),
    ("club_chair", club_chair),
    ("recliner", recliner),
    ("modular_sofa_armless", modular_armless),
    ("modular_sofa_one_arm", modular_one_arm),
    ("modular_sofa_corner", modular_corner),
    ("sectional_sofa", sectional),
    ("chaise_longue", chaise_longue),
    ("dining_chair", dining_chair),
    ("dining_armchair", dining_armchair),
    ("office_task_chair", office_task_chair),
    ("rocking_chair", rocking_chair),
    ("outdoor_lounge_chair", outdoor_lounge_chair),
    ("bar_stool", bar_stool),
    ("counter_stool", counter_stool),
    ("low_stool", low_stool),
    ("bench", bench),
    ("bench_with_back", bench_with_back),
    ("outdoor_bench", outdoor_bench),
    ("ottoman", ottoman),
    ("round_pouf", round_pouf),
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
        print("stale bundled chairs and seating (run scripts/gen_seating.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

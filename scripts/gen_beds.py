#!/usr/bin/env python3
"""Write the bundled beds and sleepers (ADR 0039 wave 2, ADR 0013 §12).

Platform, upholstered, bunk, loft, divan, toddler and day beds, a crib, a
sofa bed and a headboard into library/standard/furniture/<name>.ffa. The
plain bed is scripts/gen_furniture.py's.

    python3 scripts/gen_beds.py           # write the files
    python3 scripts/gen_beds.py --check   # fail if a file is stale

The furniture frame and helpers of scripts/gen_tables.py: level families,
x the width centred, the back at y = 0 and the depth to +y, z up from the
floor. A bed's head is at the back, so Width × Depth is the bed's size; a
daybed and a sofa bed stand with their long side on the wall, so their
Width is the long side. The headboard is a level family too: it stands
against the wall behind a bed like the others, and its Offset hangs it
on the wall. Height is the top of the tallest part (headboard, posts,
guard rail), the mattress top for a divan. Coarse is one box, medium the
main parts (frame, mattress, headboard, decks, posts, ladder), fine the
small ones (pillows, cushions, guard rails, slats, spindles, rungs,
drawer fronts); a medium part that fine splits shows at medium only.
Parts stand 1 mm apart. Material is the wooden frame, Frame material the ladders and legs,
Fabric material the mattresses, pillows and upholstery. Types are common
nominal mattress sizes in mm, named Width × Depth (Width × Depth × Height
for the headboard), not checked against a standard.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from gen_tables import (  # noqa: E402
    COARSE, D, FABRIC, FINE, FRAME, H, L, MAT, MEDIUM, MEDIUM_FINE, R, box, g, outline, package)

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"

BEDS = [(900, 2000), (1000, 2000), (1200, 2000), (1400, 2000), (1600, 2000), (1800, 2000),
        (2000, 2000)]


def bed_package(name, label, sizes, defaults, forms, types, by_size=True):
    """`package` with each type named Width × Depth when `by_size`."""
    doc = package(name, label, sizes, defaults, forms, types)
    if by_size:
        for t, row in zip(doc["types"], types):
            t["name"] = f"{row[0]} × {row[1]}"
    return doc


def pillows(y0, y1, z0, z1, inset):
    """Two pillows side by side, `inset` in from the sides, 20 mm apart."""
    return [box("pillow_left", f"{L} + {inset}", "-10mm", y0, y1, z0, z1, FINE, FABRIC),
            box("pillow_right", "10mm", f"{R} - {inset}", y0, y1, z0, z1, FINE, FABRIC)]


def platform_bed():
    forms = [
        box("body", L, R, 0.0, D, 0.0, "451mm", COARSE, MAT),
        box("headboard", L, R, 0.0, "40mm", 0.0, H, MEDIUM_FINE, MAT),
        box("platform", L, R, "41mm", D, "100mm", "250mm", MEDIUM_FINE, MAT),
        box("plinth", f"{L} + 100mm", f"{R} - 100mm", "141mm", f"{D} - 100mm", 0.0, "99mm", MEDIUM_FINE,
            MAT),
        box("mattress", f"{L} + 60mm", f"{R} - 60mm", "101mm", f"{D} - 60mm", "251mm", "451mm",
            MEDIUM_FINE, FABRIC),
        *pillows("141mm", "541mm", "452mm", "572mm", "80mm"),
    ]
    return bed_package("platform_bed", "Platform Bed", ((900, 2200), (1900, 2300), (600, 1200)),
                       (1600, 2000, 800), forms, [(w, d, 800) for w, d in BEDS])


def upholstered_bed():
    forms = [box("body", L, R, 0.0, D, 0.0, "581mm", COARSE, FABRIC),
             box("headboard", L, R, 0.0, "100mm", 0.0, H, MEDIUM_FINE, FABRIC),
             box("frame", L, R, "101mm", D, "80mm", "350mm", MEDIUM_FINE, FABRIC),
             box("mattress", f"{L} + 50mm", f"{R} - 50mm", "121mm", f"{D} - 50mm", "351mm", "581mm",
                 MEDIUM_FINE, FABRIC)]
    for n, (x0, y0) in enumerate([(f"{L} + 40mm", "141mm"), (f"{R} - 100mm", "141mm"),
                                  (f"{L} + 40mm", f"{D} - 100mm"), (f"{R} - 100mm", f"{D} - 100mm")]):
        forms.append(box(f"leg_{n + 1}", x0, f"{x0} + 60mm", y0, f"{y0} + 60mm", 0.0, "79mm", MEDIUM_FINE,
                         FRAME))
    forms += [box("headboard_cushion", f"{L} + 60mm", f"{R} - 60mm", "101mm", "119mm", "600mm",
                  f"{H} - 60mm", FINE, FABRIC),
              *pillows("141mm", "541mm", "582mm", "702mm", "80mm")]
    return bed_package("upholstered_bed", "Upholstered Headboard Bed",
                       ((900, 2200), (1900, 2300), (900, 1500)), (1600, 2000, 1200), forms,
                       [(w, d, 1200) for w, d in BEDS])


def posts():
    """Four corner posts, 60 mm square, the full height."""
    out = []
    for n, (x0, y0) in enumerate([(L, 0.0), (f"{R} - 60mm", 0.0), (L, f"{D} - 60mm"),
                                  (f"{R} - 60mm", f"{D} - 60mm")]):
        x1 = "-Width / 2 + 60mm" if x0 == L else R
        y1 = "60mm" if y0 == 0.0 else D
        out.append(box(f"post_{n + 1}", x0, x1, y0, y1, 0.0, H, MEDIUM_FINE, MAT))
    return out


def bunk(tag, z0, rail_top, rail_levels):
    """A deck from `z0` (100 mm), a mattress on it (150 mm), end rails up to
    `rail_top`; deck and mattress are medium, the rails `rail_levels`."""
    xi0, xi1 = f"{L} + 61mm", f"{R} - 61mm"
    deck1, mat1 = f"{z0} + 100mm", f"{z0} + 251mm"
    return [
        box(f"deck_{tag}", xi0, xi1, 0.0, D, z0, deck1, MEDIUM_FINE, MAT),
        box(f"mattress_{tag}", f"{L} + 70mm", f"{R} - 70mm", "70mm", f"{D} - 70mm", f"{z0} + 101mm", mat1,
            MEDIUM_FINE, FABRIC),
        box(f"head_rail_{tag}", xi0, xi1, "10mm", "40mm", f"{z0} + 101mm", rail_top, rail_levels, MAT),
        box(f"foot_rail_{tag}", xi0, xi1, f"{D} - 40mm", f"{D} - 10mm", f"{z0} + 101mm", rail_top,
            rail_levels, MAT),
        box(f"pillow_{tag}", f"{L} + 120mm", f"{R} - 120mm", "100mm", "450mm", f"{mat1} + 1mm",
            f"{mat1} + 121mm", FINE, FABRIC),
    ]


def ladder(top, rungs):
    """A ladder on the right side near the foot, up to `top`: one box at
    medium, two stiles and `rungs` rungs at fine."""
    x0, x1 = f"{R} - 40mm", R
    out = [box("ladder", x0, x1, f"{D} - 560mm", f"{D} - 160mm", 0.0, top, MEDIUM, FRAME),
           box("stile_head", x0, x1, f"{D} - 560mm", f"{D} - 520mm", 0.0, top, FINE, FRAME),
           box("stile_foot", x0, x1, f"{D} - 200mm", f"{D} - 160mm", 0.0, top, FINE, FRAME)]
    pitch = f"{g(top)} / {rungs + 1}"
    for k in range(1, rungs + 1):
        out.append(box(f"rung_{k}", f"{R} - 35mm", f"{R} - 5mm", f"{D} - 519mm", f"{D} - 201mm",
                       f"{k} * {pitch} - 15mm", f"{k} * {pitch} + 15mm", FINE, FRAME))
    return out


def guard_rails(z0):
    """Guard rails along the long sides from `z0` to Height, the right one
    stopping short of the ladder."""
    return [box("guard_left", f"{L} + 10mm", f"{L} + 40mm", "61mm", f"{D} - 61mm", z0, H, FINE, MAT),
            box("guard_right", f"{R} - 40mm", f"{R} - 10mm", "61mm", f"{D} - 601mm", z0, H, FINE, MAT)]


def bunk_bed():
    up = f"{H} - 600mm"
    forms = [outline(), *posts(),
             *bunk("lower", "200mm", "600mm", FINE),
             *bunk("upper", up, H, FINE),
             *ladder(f"{H} - 200mm", 4),
             *guard_rails(f"{up} + 101mm")]
    return bed_package("bunk_bed", "Bunk Bed", ((800, 1500), (1900, 2200), (1500, 1900)), (900, 2000, 1700),
                       forms, [(800, 1900, 1600), (900, 2000, 1700), (1000, 2000, 1700), (1200, 2000, 1700)])


def loft_bed():
    up = f"{H} - 550mm"
    xi0, xi1 = f"{L} + 61mm", f"{R} - 61mm"
    desk = [
        box("desk_top", xi0, xi1, "300mm", f"{D} - 700mm", "725mm", "750mm", MEDIUM_FINE, MAT),
        box("desk_panel_head", xi0, xi1, "280mm", "299mm", 0.0, "724mm", MEDIUM_FINE, MAT),
        box("desk_panel_foot", xi0, xi1, f"{D} - 699mm", f"{D} - 680mm", 0.0, "724mm", MEDIUM_FINE, MAT),
        box("desk_shelf", xi0, xi1, "300mm", "500mm", "751mm", "769mm", FINE, MAT),
    ]
    forms = [outline(), *posts(), *bunk("upper", up, H, FINE), *desk, *ladder(f"{H} - 150mm", 6),
             *guard_rails(f"{up} + 101mm")]
    return bed_package("loft_bed", "Loft Bed with Desk", ((800, 1500), (1900, 2200), (1700, 2100)),
                       (900, 2000, 1800), forms,
                       [(800, 1900, 1800), (900, 2000, 1800), (1000, 2000, 1800), (1200, 2000, 1900)])


def crib():
    xi0, xi1 = f"{L} + 41mm", f"{R} - 41mm"
    forms = [outline()]
    for n, (x0, y0) in enumerate([(L, 0.0), (f"{R} - 40mm", 0.0), (L, f"{D} - 40mm"),
                                  (f"{R} - 40mm", f"{D} - 40mm")]):
        x1 = "-Width / 2 + 40mm" if x0 == L else R
        y1 = "40mm" if y0 == 0.0 else D
        forms.append(box(f"post_{n + 1}", x0, x1, y0, y1, 0.0, H, MEDIUM_FINE, MAT))
    forms += [
        box("end_head", xi0, xi1, "10mm", "30mm", "150mm", f"{H} - 50mm", MEDIUM_FINE, MAT),
        box("end_foot", xi0, xi1, f"{D} - 30mm", f"{D} - 10mm", "150mm", f"{H} - 50mm", MEDIUM_FINE, MAT),
        box("base", xi0, xi1, "41mm", f"{D} - 41mm", "250mm", "270mm", MEDIUM_FINE, MAT),
        box("mattress", f"{L} + 45mm", f"{R} - 45mm", "45mm", f"{D} - 45mm", "271mm", "371mm", MEDIUM_FINE,
            FABRIC),
    ]
    slats = 14
    pitch = f"(Depth - 82mm) / {slats}"
    for side, (x0, x1) in (("left", (f"{L} + 10mm", f"{L} + 30mm")),
                           ("right", (f"{R} - 30mm", f"{R} - 10mm"))):
        forms += [
            box(f"side_{side}", x0, x1, "41mm", f"{D} - 41mm", "150mm", f"{H} - 50mm", MEDIUM, MAT),
            box(f"rail_{side}_lower", x0, x1, "41mm", f"{D} - 41mm", "150mm", "190mm", FINE, MAT),
            box(f"rail_{side}_upper", x0, x1, "41mm", f"{D} - 41mm", f"{H} - 90mm", f"{H} - 50mm", FINE, MAT),
        ]
        for k in range(slats):
            c = f"41mm + {k + 0.5} * {pitch}"
            forms.append(box(f"slat_{side}_{k + 1}", f"{x0} + 2mm", f"{x1} - 2mm", f"{c} - 12mm", f"{c} + 12mm",
                             "191mm", f"{H} - 91mm", FINE, MAT))
    return bed_package("crib", "Crib", ((560, 800), (1100, 1500), (800, 1100)), (600, 1200, 900), forms,
                       [(600, 1200, 900), (700, 1300, 900), (700, 1400, 900)])


def toddler_bed():
    """Corner posts (the foot pair lower), panels between them, side rails
    and a deck; fine adds a pillow and a short spindle guard rail on each
    side, from the head post along the side rail."""
    foot = f"{H} / 2 + 50mm"
    xi0, xi1 = f"{L} + 41mm", f"{R} - 41mm"
    forms = [outline()]
    for n, (x0, y0, top) in enumerate([(L, 0.0, H), (f"{R} - 40mm", 0.0, H), (L, f"{D} - 40mm", foot),
                                       (f"{R} - 40mm", f"{D} - 40mm", foot)]):
        x1 = "-Width / 2 + 40mm" if x0 == L else R
        y1 = "40mm" if y0 == 0.0 else D
        forms.append(box(f"post_{n + 1}", x0, x1, y0, y1, 0.0, top, MEDIUM_FINE, MAT))
    forms += [
        box("headboard", xi0, xi1, "5mm", "35mm", "150mm", f"{H} - 30mm", MEDIUM_FINE, MAT),
        box("footboard", xi0, xi1, f"{D} - 35mm", f"{D} - 5mm", "150mm", f"{foot} - 30mm", MEDIUM_FINE, MAT),
        box("deck", xi0, xi1, "41mm", f"{D} - 41mm", "100mm", "130mm", MEDIUM_FINE, MAT),
        box("mattress", f"{L} + 45mm", f"{R} - 45mm", "45mm", f"{D} - 45mm", "131mm", "251mm", MEDIUM_FINE,
            FABRIC),
        box("pillow", "-150mm", "150mm", "60mm", "360mm", "252mm", "352mm", FINE, FABRIC),
    ]
    spindles = 4
    span = f"(Depth / 2 - 41mm) / {spindles}"
    for side, (x0, x1) in (("left", (f"{L} + 5mm", f"{L} + 35mm")), ("right", (f"{R} - 35mm", f"{R} - 5mm"))):
        forms += [
            box(f"rail_{side}", x0, x1, "41mm", f"{D} - 41mm", "100mm", "250mm", MEDIUM_FINE, MAT),
            box(f"guard_{side}", x0, x1, "41mm", f"{D} / 2", f"{H} - 130mm", f"{H} - 100mm", FINE, MAT),
        ]
        for k in range(spindles):
            c = f"41mm + {k + 0.5} * {span}"
            forms.append(box(f"spindle_{side}_{k + 1}", f"{x0} + 5mm", f"{x1} - 5mm", f"{c} - 10mm",
                             f"{c} + 10mm", "251mm", f"{H} - 131mm", FINE, MAT))
    return bed_package("toddler_bed", "Toddler Bed", ((560, 900), (1100, 1700), (500, 800)), (700, 1400, 600),
                       forms, [(600, 1200, 600), (700, 1400, 600), (800, 1600, 600)])


def daybed():
    xi0, xi1 = f"{L} + 81mm", f"{R} - 81mm"
    forms = [
        outline(),
        box("back", L, R, 0.0, "80mm", 0.0, H, MEDIUM_FINE, MAT),
        box("arm_left", L, f"{L} + 80mm", "81mm", D, 0.0, f"{H} - 200mm", MEDIUM_FINE, MAT),
        box("arm_right", f"{R} - 80mm", R, "81mm", D, 0.0, f"{H} - 200mm", MEDIUM_FINE, MAT),
        box("base", xi0, xi1, "81mm", D, 0.0, "300mm", MEDIUM_FINE, MAT),
        box("mattress", f"{L} + 85mm", f"{R} - 85mm", "85mm", f"{D} - 5mm", "301mm", "451mm", MEDIUM_FINE,
            FABRIC),
    ]
    third = "(Width - 170mm) / 3"
    for k in range(3):
        x0 = f"{L} + 85mm + {k} * {third}" + (" + 1mm" if k else "")
        x1 = f"{L} + 85mm + {k + 1} * {third}" + (" - 1mm" if k < 2 else "")
        forms.append(box(f"cushion_{k + 1}", x0, x1, "86mm", "236mm", "452mm", f"{H} - 100mm", FINE, FABRIC))
    return bed_package("daybed", "Daybed", ((1800, 2300), (800, 1100), (750, 1000)), (2000, 900, 850), forms,
                       [(1900, 800, 850), (2000, 900, 850), (2100, 1000, 850)])


def sofa_bed():
    xi0, xi1 = f"{L} + 61mm", f"{R} - 61mm"
    forms = [
        outline(),
        box("arm_left", L, f"{L} + 60mm", 0.0, D, 0.0, f"{H} - 250mm", MEDIUM_FINE, MAT),
        box("arm_right", f"{R} - 60mm", R, 0.0, D, 0.0, f"{H} - 250mm", MEDIUM_FINE, MAT),
        box("back_frame", xi0, xi1, 0.0, "60mm", 0.0, H, MEDIUM_FINE, MAT),
        box("base", xi0, xi1, "61mm", D, "150mm", "300mm", MEDIUM_FINE, MAT),
        box("mattress_back", xi0, xi1, "61mm", "200mm", "301mm", f"{H} - 1mm", MEDIUM_FINE, FABRIC),
        box("mattress_seat", xi0, xi1, "201mm", D, "301mm", "451mm", MEDIUM_FINE, FABRIC),
        box("pillow_left", f"{L} + 100mm", f"{L} + 450mm", "201mm", "351mm", "452mm", f"{H} - 100mm", FINE,
            FABRIC),
        box("pillow_right", f"{R} - 450mm", f"{R} - 100mm", "201mm", "351mm", "452mm", f"{H} - 100mm", FINE,
            FABRIC),
    ]
    for side, (x0, x1) in (("left", (f"{L} + 120mm", f"{L} + 160mm")), ("right", (f"{R} - 160mm",
                                                                                 f"{R} - 120mm"))):
        forms.append(box(f"leg_{side}", x0, x1, f"{D} / 2 - 20mm", f"{D} / 2 + 20mm", 0.0, "149mm", FINE,
                         FRAME))
    return bed_package("sofa_bed", "Sofa Bed", ((1400, 2200), (800, 1100), (750, 950)), (1900, 900, 850),
                       forms, [(1500, 850, 850), (1900, 900, 850), (2100, 950, 850)])


def headboard():
    panels = 5
    forms = [
        outline(),
        box("backer", L, R, 0.0, "30mm", 0.0, H, MEDIUM_FINE, MAT),
        box("cushion", f"{L} + 20mm", f"{R} - 20mm", "31mm", D, "300mm", f"{H} - 20mm", MEDIUM, FABRIC),
    ]
    part = f"(Width - 40mm) / {panels}"
    for k in range(panels):
        x0 = f"{L} + 20mm + {k} * {part}" + (" + 1mm" if k else "")
        x1 = f"{L} + 20mm + {k + 1} * {part}" + (" - 1mm" if k < panels - 1 else "")
        forms.append(box(f"panel_{k + 1}", x0, x1, "31mm", D, "300mm", f"{H} - 20mm", FINE, FABRIC))
    return bed_package("headboard", "Headboard", ((900, 2200), (50, 150), (900, 1600)), (1600, 80, 1200),
                       forms, [(900, 80, 1100), (1200, 80, 1200), (1400, 80, 1200), (1600, 80, 1200),
                               (1800, 80, 1200), (2000, 80, 1200)], by_size=False)


def divan():
    base1 = f"{H} - 221mm"
    forms = [
        outline(),
        box("base", L, R, 0.0, D, 0.0, base1, MEDIUM, MAT),
        box("base_core", f"{L} + 21mm", f"{R} - 21mm", 0.0, D, 0.0, base1, FINE, MAT),
        box("mattress", f"{L} + 10mm", f"{R} - 10mm", "10mm", f"{D} - 10mm", f"{H} - 220mm", H, MEDIUM_FINE,
            FABRIC),
    ]
    spans = (("head", "21mm", f"{D} / 2 - 1mm"), ("foot", f"{D} / 2 + 1mm", f"{D} - 21mm"))
    for side, (x0, x1) in (("left", (L, f"{L} + 20mm")), ("right", (f"{R} - 20mm", R))):
        for end, y0, y1 in spans:
            forms.append(box(f"drawer_{side}_{end}", x0, x1, y0, y1, "21mm", f"{base1} - 21mm", FINE, MAT))
    return bed_package("divan", "Divan Bed", ((900, 2200), (1900, 2200), (400, 700)), (1600, 2000, 600),
                       forms, [(w, d, 600) for w, d in BEDS])


FAMILIES = [
    ("platform_bed", platform_bed),
    ("upholstered_bed", upholstered_bed),
    ("bunk_bed", bunk_bed),
    ("loft_bed", loft_bed),
    ("crib", crib),
    ("toddler_bed", toddler_bed),
    ("daybed", daybed),
    ("sofa_bed", sofa_bed),
    ("headboard", headboard),
    ("divan", divan),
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
        print("stale bundled beds (run scripts/gen_beds.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

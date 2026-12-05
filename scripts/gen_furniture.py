#!/usr/bin/env python3
"""Write the bundled furniture starter families (ADR 0013 §12).

Bed, sofa, dining table, desk, wardrobe and bookcase into
library/standard/furniture/<name>.ffa.

    python3 scripts/gen_furniture.py           # write the files
    python3 scripts/gen_furniture.py --check   # fail if a file is stale

All are level families (level elevation + `ferro.family.offset`, so a
floor face sets the level and the offset). Local x is the width, centred;
the back is at y = 0 and the depth runs to +y, so placing along a wall puts
the back on the wall face; z is up from the floor. Coarse is one box,
medium the main parts, fine the small ones (pillows, cushions, aprons,
handles, a back panel). Parts stand 1 mm apart: a family body is not
unioned, and touching shells are not a valid solid. Width, Depth and
Height have a min and max, so flex all (ADR 0013 §11) tries the extremes
as well as every catalog type. Types are common nominal sizes from the
starter library plan in docs/families/README.md, not checked against a
standard. Each family's uid is Uid::from_name("ferro.family.furniture.<name>").
Files are written in ferro-io's canonical form (ferro-io test
every_library_family_reads_and_writes_back_byte_identical). A file's
`preview` (written by scripts/gen_family_previews.py) is kept.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "furniture"
VERSION = 1

L, R, D, H = "-Width / 2", "Width / 2", "Depth", "Height"
COARSE, MEDIUM_FINE, FINE = ["coarse"], ["medium", "fine"], ["fine"]


def length(name, key, base, default, scope="type", lo=None, hi=None):
    p = {"name": name, "key": key}
    if not key.startswith("ferro."):
        p["uid"] = uid(f"{base}.{key}")
    p["scope"] = scope
    p["data_type"] = {"quantity": "length"}
    p["default"] = float(default)
    if lo is not None:
        p["min"] = float(lo)
    if hi is not None:
        p["max"] = float(hi)
    return p


def block(name, x0, x1, y0, y1, z0, z1, levels):
    """A box: x and y in plan, z from `z0` up to `z1`."""
    return {"name": name, "kind": "extrusion", "normal": "z",
            "profile": [[x0, y0], [x1, y0], [x1, y1], [x0, y1]],
            "start": z0, "end": z1, "detail": levels}


def outline():
    return block("body", L, R, 0.0, D, 0.0, H, COARSE)


def package(name, label, sizes, defaults, forms, types):
    """`sizes`: (lo, hi) of Width, Depth, Height; `defaults` likewise."""
    base = f"ferro.family.furniture.{name}"
    (w0, w1), (d0, d1), (h0, h1) = sizes
    w, d, h = defaults
    params = [
        length("Width", "ferro.family.width", base, w, lo=w0, hi=w1),
        length("Depth", "ferro.family.depth", base, d, lo=d0, hi=d1),
        length("Height", "ferro.family.height", base, h, lo=h0, hi=h1),
        length("Offset", "ferro.family.offset", base, 0, scope="instance"),
    ]
    out_types = []
    for t in types:
        values = {"Depth": float(t[1]), "Width": float(t[0])}
        if len(t) == 3:
            values["Height"] = float(t[2])
        out_types.append({"name": " × ".join(str(v) for v in t),
                          "values": dict(sorted(values.items()))})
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


def bed():
    pillow = lambda name, x0, x1: block(name, x0, x1, "101mm", "501mm", "501mm", "621mm", FINE)
    forms = [
        block("body", L, R, 0.0, D, 0.0, "500mm", COARSE),
        block("headboard", L, R, 0.0, "60mm", 0.0, H, MEDIUM_FINE),
        block("base", L, R, "61mm", D, 0.0, "300mm", MEDIUM_FINE),
        block("mattress", f"{L} + 20mm", f"{R} - 20mm", "81mm", f"{D} - 20mm", "301mm", "500mm", MEDIUM_FINE),
        pillow("pillow_left", f"{L} + 30mm", "-10mm"),
        pillow("pillow_right", "10mm", f"{R} - 30mm"),
    ]
    return package("bed", "Bed", ((900, 2200), (1900, 2200), (800, 1400)), (1600, 2000, 1000), forms,
                   [(1200, 2000), (1600, 2000), (1800, 2000)])


def sofa():
    arm = "150mm"
    inner_l, inner_r = f"{L} + {arm} + 1mm", f"{R} - {arm} - 1mm"
    forms = [
        outline(),
        block("arm_left", L, f"{L} + {arm}", 0.0, D, 0.0, "600mm", MEDIUM_FINE),
        block("arm_right", f"{R} - {arm}", R, 0.0, D, 0.0, "600mm", MEDIUM_FINE),
        block("back", inner_l, inner_r, 0.0, "200mm", 0.0, H, MEDIUM_FINE),
        block("seat", inner_l, inner_r, "201mm", D, 0.0, "400mm", MEDIUM_FINE),
        block("cushion_left", inner_l, "-1mm", "201mm", D, "401mm", "480mm", FINE),
        block("cushion_right", "1mm", inner_r, "201mm", D, "401mm", "480mm", FINE),
    ]
    return package("sofa", "Sofa", ((1200, 3000), (700, 1100), (700, 1000)), (2100, 850, 850), forms,
                   [(1500, 850), (2100, 850)])


def dining_table():
    top = f"{H} - 30mm"
    leg_top = f"{H} - 31mm"
    apron0, apron1 = f"{H} - 131mm", f"{H} - 32mm"
    leg = lambda name, x0, x1, y0, y1: block(name, x0, x1, y0, y1, 0.0, leg_top, MEDIUM_FINE)
    xl0, xl1 = f"{L} + 40mm", f"{L} + 100mm"
    xr0, xr1 = f"{R} - 100mm", f"{R} - 40mm"
    yf0, yf1 = "40mm", "100mm"
    yb0, yb1 = f"{D} - 100mm", f"{D} - 40mm"
    apron = lambda name, x0, x1, y0, y1: block(name, x0, x1, y0, y1, apron0, apron1, FINE)
    forms = [
        outline(),
        block("top", L, R, 0.0, D, top, H, MEDIUM_FINE),
        leg("leg_1", xl0, xl1, yf0, yf1), leg("leg_2", xr0, xr1, yf0, yf1),
        leg("leg_3", xl0, xl1, yb0, yb1), leg("leg_4", xr0, xr1, yb0, yb1),
        apron("apron_back", f"{xl1} + 1mm", f"{xr0} - 1mm", "45mm", "65mm"),
        apron("apron_front", f"{xl1} + 1mm", f"{xr0} - 1mm", f"{D} - 65mm", f"{D} - 45mm"),
        apron("apron_left", f"{L} + 45mm", f"{L} + 65mm", f"{yf1} + 1mm", f"{yb0} - 1mm"),
        apron("apron_right", f"{R} - 65mm", f"{R} - 45mm", f"{yf1} + 1mm", f"{yb0} - 1mm"),
    ]
    return package("dining_table", "Dining Table", ((800, 3000), (600, 1200), (700, 800)), (1600, 900, 750),
                   forms, [(1200, 800), (1600, 900), (2000, 1000)])


def desk():
    side = "25mm"
    forms = [
        outline(),
        block("top", L, R, 0.0, D, f"{H} - 25mm", H, MEDIUM_FINE),
        block("side_left", L, f"{L} + {side}", 0.0, D, 0.0, f"{H} - 26mm", MEDIUM_FINE),
        block("side_right", f"{R} - {side}", R, 0.0, D, 0.0, f"{H} - 26mm", MEDIUM_FINE),
        block("modesty_panel", f"{L} + {side} + 1mm", f"{R} - {side} - 1mm", "20mm", "38mm",
              f"{H} - 426mm", f"{H} - 27mm", FINE),
    ]
    return package("desk", "Desk", ((800, 2400), (500, 900), (700, 800)), (1200, 600, 750), forms,
                   [(1200, 600), (1400, 700), (1600, 800)])


def wardrobe():
    front = f"{D} - 20mm"
    door = lambda name, x0, x1: block(name, x0, x1, front, D, "2mm", f"{H} - 2mm", MEDIUM_FINE)
    handle = lambda name, x0, x1: block(name, x0, x1, f"{D} + 1mm", f"{D} + 25mm",
                                        f"{H} / 2 - 200mm", f"{H} / 2 + 200mm", FINE)
    forms = [
        outline(),
        block("carcass", L, R, 0.0, f"{D} - 21mm", 0.0, H, MEDIUM_FINE),
        door("door_left", f"{L} + 2mm", "-1mm"),
        door("door_right", "1mm", f"{R} - 2mm"),
        handle("handle_left", "-56mm", "-41mm"),
        handle("handle_right", "41mm", "56mm"),
    ]
    return package("wardrobe", "Wardrobe", ((800, 3000), (500, 700), (1800, 2600)), (1600, 600, 2200), forms,
                   [(1200, 600, 2200), (1600, 600, 2200), (2000, 600, 2200)])


def bookcase():
    t = "18mm"
    x0, x1 = f"{L} + {t} + 1mm", f"{R} - {t} - 1mm"
    board = lambda name, z0, z1: block(name, x0, x1, "7mm", D, z0, z1, MEDIUM_FINE)
    forms = [
        outline(),
        block("side_left", L, f"{L} + {t}", 0.0, D, 0.0, H, MEDIUM_FINE),
        block("side_right", f"{R} - {t}", R, 0.0, D, 0.0, H, MEDIUM_FINE),
        board("bottom", 0.0, t),
        board("top", f"{H} - {t}", H),
    ]
    forms += [board(f"shelf_{k}", f"{H} * {k} / 4 - 9mm", f"{H} * {k} / 4 + 9mm") for k in (1, 2, 3)]
    forms.append(block("back_panel", x0, x1, 0.0, "6mm", 0.0, H, FINE))
    return package("bookcase", "Bookcase", ((400, 1600), (250, 450), (800, 2400)), (800, 300, 1800), forms,
                   [(600, 300, 1200), (800, 300, 1800), (1000, 350, 2000)])


FAMILIES = [
    ("bed", bed),
    ("sofa", sofa),
    ("dining_table", dining_table),
    ("desk", desk),
    ("wardrobe", wardrobe),
    ("bookcase", bookcase),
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
        print("stale bundled furniture (run scripts/gen_furniture.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

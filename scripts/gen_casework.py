#!/usr/bin/env python3
"""Write the bundled casework starter families (ADR 0013 §12, ADR 0015 casework).

Base cabinet, wall cabinet, tall cabinet, drawer base and sink base into
library/standard/casework/<name>.ffa.

    python3 scripts/gen_casework.py           # write the files
    python3 scripts/gen_casework.py --check   # fail if a file is stale

The same frame as the furniture (scripts/gen_furniture.py): level families,
x the width centred, the back at y = 0 and the depth to +y (so a run along a
wall has its backs on the wall face), z up from the floor. A wall cabinet
hangs from the instance's Mounting height. One door below 600 mm wide, two
from 600 mm, by yes / no parameters with a formula. Coarse is one box,
medium the carcass, plinth, countertop and fronts, fine the handles. Types
are common nominal sizes from the starter library plan in
docs/families/README.md (widths 300 to 1200 in steps of 150), not checked
against a standard. Each family's uid is
Uid::from_name("ferro.family.casework.<name>"). Files are written in
ferro-io's canonical form (ferro-io test
every_library_family_reads_and_writes_back_byte_identical). A file's
`preview` (written by scripts/gen_family_previews.py) is kept.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402
from gen_furniture import COARSE, D, FINE, H, L, MEDIUM_FINE, R, block, length  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "casework"
VERSION = 1
WIDTHS = [300, 450, 600, 750, 900, 1050, 1200]
PLINTH, TOP = "100mm", "30mm"


def yes_no(name, key, base, formula):
    return {"name": name, "key": key, "uid": uid(f"{base}.{key}"), "scope": "type",
            "data_type": "bool", "formula": formula}


def shown(form, by):
    """`form` shown only while the yes / no parameter `by` is true (key before `detail`)."""
    levels = form.pop("detail")
    form["visible"] = by
    form["detail"] = levels
    return form


def fronts(z0, z1, handle_z0, handle_z1, single=True):
    """Doors on the front face from `z0` to `z1`, one or two by Width."""
    door = lambda name, x0, x1: block(name, x0, x1, f"{D} - 20mm", D, z0, z1, MEDIUM_FINE)
    handle = lambda name, x0, x1: block(name, x0, x1, f"{D} + 1mm", f"{D} + 25mm",
                                        handle_z0, handle_z1, FINE)
    pair = [
        door("door_left", f"{L} + 2mm", "-1mm"),
        door("door_right", "1mm", f"{R} - 2mm"),
        handle("handle_left", "-56mm", "-41mm"),
        handle("handle_right", "41mm", "56mm"),
    ]
    if not single:
        return pair
    one = [door("door", f"{L} + 2mm", f"{R} - 2mm"),
           handle("handle", f"{R} - 62mm", f"{R} - 47mm")]
    return [shown(f, "One door") for f in one] + [shown(f, "Two doors") for f in pair]


def floor_carcass(top=True):
    """Plinth, carcass and countertop of a floor-standing cabinet."""
    forms = [
        block("body", L, R, 0.0, D, 0.0, H, COARSE),
        block("plinth", f"{L} + 20mm", f"{R} - 20mm", 0.0, f"{D} - 71mm", 0.0, PLINTH, MEDIUM_FINE),
    ]
    if top:
        forms += [
            block("carcass", L, R, 0.0, f"{D} - 21mm", f"{PLINTH} + 1mm", f"{H} - {TOP} - 1mm", MEDIUM_FINE),
            block("countertop", L, R, 0.0, D, f"{H} - {TOP}", H, MEDIUM_FINE),
        ]
    else:
        forms.append(block("carcass", L, R, 0.0, f"{D} - 21mm", f"{PLINTH} + 1mm", H, MEDIUM_FINE))
    return forms


def package(name, label, sizes, defaults, forms, types, doors=True, extra=()):
    """`sizes`: (lo, hi) of Width, Depth, Height; `defaults` likewise."""
    base = f"ferro.family.casework.{name}"
    (w0, w1), (d0, d1), (h0, h1) = sizes
    w, d, h = defaults
    params = [
        length("Width", "ferro.family.width", base, w, lo=w0, hi=w1),
        length("Depth", "ferro.family.depth", base, d, lo=d0, hi=d1),
        length("Height", "ferro.family.height", base, h, lo=h0, hi=h1),
        length("Offset", "ferro.family.offset", base, 0, scope="instance"),
    ]
    params += [p(base) for p in extra]
    if doors:
        params += [yes_no("One door", "family.one_door", base, "Width < 600mm"),
                   yes_no("Two doors", "family.two_doors", base, "not (Width < 600mm)")]
    out_types = []
    for t in types:
        values = {"Depth": float(t[1]), "Height": float(t[2]), "Width": float(t[0])}
        out_types.append({"name": " × ".join(str(v) for v in t), "values": values})
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": {
            "uid": uid(base),
            "name": label,
            "category": "casework",
            "kind": "model",
            "host": "level",
            "version": VERSION,
            "parameters": params,
            "forms": forms,
        },
        "types": out_types,
    }


def base_cabinet():
    door_top = f"{H} - {TOP} - 3mm"
    forms = floor_carcass() + fronts(f"{PLINTH} + 2mm", door_top,
                                      f"{door_top} - 150mm", f"{door_top} - 30mm")
    return package("base_cabinet", "Base Cabinet", ((300, 1200), (450, 650), (750, 950)),
                   (600, 600, 850), forms, [(w, 600, 850) for w in WIDTHS])


def wall_cabinet():
    z0, z1 = "[Mounting height]", f"[Mounting height] + {H}"
    forms = [
        block("body", L, R, 0.0, D, z0, z1, COARSE),
        block("carcass", L, R, 0.0, f"{D} - 21mm", z0, z1, MEDIUM_FINE),
    ] + fronts(f"{z0} + 2mm", f"{z1} - 2mm", f"{z0} + 30mm", f"{z0} + 150mm")
    mount = lambda base: length("Mounting height", "family.mounting_height", base, 1450, scope="instance")
    return package("wall_cabinet", "Wall Cabinet", ((300, 1200), (250, 450), (300, 1000)),
                   (600, 350, 700), forms, [(w, 350, 700) for w in WIDTHS], extra=[mount])


def tall_cabinet():
    split = f"{PLINTH} + ({H} - {PLINTH}) * 0.6"
    door = lambda name, z0, z1: block(name, f"{L} + 2mm", f"{R} - 2mm", f"{D} - 20mm", D, z0, z1, MEDIUM_FINE)
    handle = lambda name, z0, z1: block(name, f"{R} - 62mm", f"{R} - 47mm", f"{D} + 1mm", f"{D} + 25mm",
                                        z0, z1, FINE)
    forms = floor_carcass(top=False) + [
        door("door_lower", f"{PLINTH} + 2mm", f"{split} - 1mm"),
        door("door_upper", f"{split} + 1mm", f"{H} - 2mm"),
        handle("handle_lower", f"{split} - 301mm", f"{split} - 101mm"),
        handle("handle_upper", f"{split} + 101mm", f"{split} + 301mm"),
    ]
    return package("tall_cabinet", "Tall Cabinet", ((300, 900), (450, 650), (1800, 2400)),
                   (600, 600, 2100), forms, [(450, 600, 2100), (600, 600, 2100)], doors=False)


def drawer_base():
    z0, z1 = f"{PLINTH} + 2mm", f"{H} - {TOP} - 3mm"
    step = f"(({z1}) - ({z0})) / 3"
    forms = floor_carcass()
    for k in range(3):
        a, b = f"{z0} + {step} * {k} + 1mm", f"{z0} + {step} * {k + 1} - 1mm"
        forms.append(block(f"drawer_{k + 1}", f"{L} + 2mm", f"{R} - 2mm", f"{D} - 20mm", D, a, b, MEDIUM_FINE))
        mid = f"{z0} + {step} * ({k} + 0.5)"
        forms.append(block(f"handle_{k + 1}", "-60mm", "60mm", f"{D} + 1mm", f"{D} + 25mm",
                           f"{mid} - 8mm", f"{mid} + 8mm", FINE))
    return package("drawer_base", "Drawer Base", ((300, 1200), (450, 650), (750, 950)),
                   (600, 600, 850), forms, [(w, 600, 850) for w in (450, 600, 900)], doors=False)


def sink_base():
    door_top = f"{H} - {TOP} - 3mm"
    forms = floor_carcass() + fronts(f"{PLINTH} + 2mm", door_top,
                                      f"{door_top} - 150mm", f"{door_top} - 30mm", single=False)
    return package("sink_base", "Sink Base", ((600, 1200), (450, 650), (750, 950)),
                   (900, 600, 850), forms, [(900, 600, 850), (1200, 600, 850)], doors=False)


FAMILIES = [
    ("base_cabinet", base_cabinet),
    ("wall_cabinet", wall_cabinet),
    ("tall_cabinet", tall_cabinet),
    ("drawer_base", drawer_base),
    ("sink_base", sink_base),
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
        print("stale bundled casework (run scripts/gen_casework.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

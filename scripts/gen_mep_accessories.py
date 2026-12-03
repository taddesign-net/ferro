#!/usr/bin/env python3
"""Write the bundled MEP accessory families (ADR 0019 §2, §12.3).

A gate valve and a ball valve (pipe accessories, DN 15 to 100) and a volume
damper for round and rectangular ducts (duct accessories), into
library/standard/mep/{pipe,duct}_accessories/<name>.ffa.

    python3 scripts/gen_mep_accessories.py           # write the files
    python3 scripts/gen_mep_accessories.py --check   # fail if a file is stale

Each accessory is a work-plane family placed without a host, so an explicit
up keeps it on a sloped run (ADR 0019 amendment 7). Connectors 0 and 1 sit
on local x at -Length / 2 and +Length / 2, facing out, which is what
snap-into needs: the run is split there and the piece between dropped
(amendment 6). The size is a type parameter, one type per catalog size;
other sizes are new types. Coarse is one body, medium adds the ends,
fine adds the stem and handle. Parts stand 1 mm apart: a family body is not
unioned, and touching shells are not a valid solid. Files are written in
ferro-io's canonical form (floats, sorted value keys), so the .ffa round
trip is byte-identical.
Each family's uid is Uid::from_name("ferro.mep.accessory.<name>"), as in
gen_mep_fittings.py. A file's `preview` (written by
scripts/gen_family_previews.py) is kept.
"""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "mep"
VERSION = 1
GAP = "1mm"
VALVE_DN = [15, 20, 25, 32, 40, 50, 65, 80, 100]
ROUND_DUCTS = [100, 125, 150, 200, 250, 300, 400]
RECT_DUCTS = [(200, 100), (300, 150), (400, 200), (500, 250), (600, 300), (800, 400)]


def uid(name):
    h = 0x6C62272E07BB014262B821756295C58D
    prime = 0x0000000001000000000000000000013B
    for b in name.encode("utf-8"):
        h = ((h ^ b) * prime) & ((1 << 128) - 1)
    h &= ~(0xF << 76)
    h &= ~(0b11 << 62)
    h |= 0x8 << 76
    h |= 0b10 << 62
    x = f"{h:032x}"
    return f"{x[0:8]}-{x[8:12]}-{x[12:16]}-{x[16:20]}-{x[20:32]}"


def size_param(name, key, default):
    return {"name": name, "key": key, "scope": "type",
            "data_type": {"quantity": "length"}, "default": float(default)}


def circle(d):
    """A round profile of diameter `d` about the form's axis."""
    r = f"({d}) / 2"
    return [{"at": [r, 0.0], "through": [0.0, r]},
            {"at": [f"-{r}", 0.0], "through": [0.0, f"-{r}"]}]


def rect(u0, u1, v0, v1):
    return [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]


def centred(w, h):
    return rect(f"-({w}) / 2", f"({w}) / 2", f"-({h}) / 2", f"({h}) / 2")


def form(name, normal, profile, start, end, levels):
    return {"name": name, "kind": "extrusion", "normal": normal, "profile": profile,
            "start": start, "end": end, "detail": levels}


COARSE, MEDIUM_FINE, FINE = ["coarse"], ["medium", "fine"], ["fine"]


def along(name, profile, start, end, levels):
    """A form along the run (local x)."""
    return form(name, "x", profile, start, end, levels)


def flanged_run(section, flange, length, thickness):
    """Coarse body plus medium / fine end flanges and the body between."""
    a, b = f"-({length}) / 2", f"({length}) / 2"
    return [
        along("body_coarse", flange, a, b, COARSE),
        along("end_1", flange, a, f"{a} + {thickness}", MEDIUM_FINE),
        along("end_2", flange, f"{b} - {thickness}", b, MEDIUM_FINE),
        along("body", section, f"{a} + {thickness} + {GAP}", f"{b} - {thickness} - {GAP}", MEDIUM_FINE),
    ]


def connectors(domain, shape, size, length):
    def c(name, x, d):
        return {"name": name, "domain": domain, "shape": shape,
                "origin": [x, 0.0, 0.0], "direction": d, "size": size, "flow": "bidirectional"}
    return [c("c1", f"-({length}) / 2", "-x"), c("c2", f"({length}) / 2", "+x")]


def gate_valve():
    d = "[Nominal diameter]"
    length = f"1.2 * {d} + 90mm"
    body = f"1.3 * {d} + 20mm"
    forms = flanged_run(circle(body), circle(f"1.6 * {d} + 40mm"), length, f"max(8mm, 0.15 * {d})")
    bonnet0 = f"({body}) / 2 + {GAP}"
    bonnet1 = f"{bonnet0} + 1.2 * {d} + 40mm"
    stem1 = f"{bonnet1} + {GAP} + 0.5 * {d} + 20mm"
    forms += [
        form("bonnet", "z", circle(f"0.9 * {d} + 16mm"), bonnet0, bonnet1, MEDIUM_FINE),
        form("stem", "z", circle(f"max(6mm, 0.12 * {d})"), f"{bonnet1} + {GAP}", stem1, FINE),
        form("handwheel", "z", circle(f"1.4 * {d} + 40mm"), f"{stem1} + {GAP}",
             f"{stem1} + {GAP} + max(6mm, 0.08 * {d})", FINE),
    ]
    return valve("gate_valve", "Ferro Gate Valve", forms, length)


def ball_valve():
    d = "[Nominal diameter]"
    length = f"{d} + 60mm"
    body = f"1.6 * {d} + 24mm"
    end = f"(0.3 * {d} + 10mm)"
    a, b = f"-({length}) / 2", f"({length}) / 2"
    stem0 = f"({body}) / 2 + {GAP}"
    stem1 = f"{stem0} + 0.3 * {d} + 15mm"
    half = f"max(5mm, 0.1 * {d})"
    forms = [
        along("body_coarse", circle(body), a, b, COARSE),
        along("end_1", circle(f"1.3 * {d} + 16mm"), a, f"{a} + {end}", MEDIUM_FINE),
        along("end_2", circle(f"1.3 * {d} + 16mm"), f"{b} - {end}", b, MEDIUM_FINE),
        along("body", circle(body), f"{a} + {end} + {GAP}", f"{b} - {end} - {GAP}", MEDIUM_FINE),
        form("stem", "z", circle(f"max(6mm, 0.12 * {d})"), stem0, stem1, FINE),
        form("lever", "z", rect(f"-{half}", f"2 * {d} + 80mm", f"-{half}", half),
             f"{stem1} + {GAP}", f"{stem1} + {GAP} + max(4mm, 0.06 * {d})", FINE),
    ]
    return valve("ball_valve", "Ferro Ball Valve", forms, length)


def valve(name, label, forms, length):
    size = {"diameter": "Nominal diameter"}
    return package(
        name, label, "pipe_accessories",
        [size_param("Nominal diameter", "ferro.mep.diameter", 50)],
        forms, connectors("piping", "round", size, length),
        [{"name": f"DN {dn}", "values": {"Nominal diameter": float(dn)}} for dn in VALVE_DN],
    )


def damper_handle(side):
    """Fine-only shaft and quadrant lever beyond the flanges on local +y."""
    shaft0 = f"{side} + 5mm + {GAP}"
    shaft1 = f"{shaft0} + 40mm"
    return [
        form("shaft", "y", circle("12mm"), shaft0, shaft1, FINE),
        form("lever", "y", rect("-8mm", f"0.3 * {side} + 60mm", "-8mm", "8mm"),
             f"{shaft1} + {GAP}", f"{shaft1} + {GAP} + 6mm", FINE),
    ]


def round_damper():
    d = "[Diameter]"
    length = f"max(150mm, 0.6 * {d})"
    forms = flanged_run(circle(f"{d} + 10mm"), circle(f"{d} + 60mm"), length, "10mm")
    forms += damper_handle(f"{d} / 2")
    return package(
        "round_volume_damper", "Ferro Round Volume Damper", "duct_accessories",
        [size_param("Diameter", "ferro.mep.diameter", 200)],
        forms, connectors("duct", "round", {"diameter": "Diameter"}, length),
        [{"name": f"Ø{d}", "values": {"Diameter": float(d)}} for d in ROUND_DUCTS],
    )


def rectangular_damper():
    w, h = "[Width]", "[Height]"
    length = f"max(150mm, 0.6 * {h})"
    forms = flanged_run(centred(f"{w} + 10mm", f"{h} + 10mm"),
                        centred(f"{w} + 60mm", f"{h} + 60mm"), length, "10mm")
    forms += damper_handle(f"{w} / 2")
    return package(
        "rectangular_volume_damper", "Ferro Rectangular Volume Damper", "duct_accessories",
        [size_param("Width", "ferro.mep.width", 400), size_param("Height", "ferro.mep.height", 200)],
        forms, connectors("duct", "rectangular", {"width": "Width", "height": "Height"}, length),
        [{"name": f"{a} × {b}", "values": {"Height": float(b), "Width": float(a)}}
         for a, b in RECT_DUCTS],
    )


def package(name, label, category, params, forms, conns, types):
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": {
            "uid": uid(f"ferro.mep.accessory.{name}"),
            "name": label,
            "category": category,
            "kind": "model",
            "host": "work_plane",
            "version": VERSION,
            "parameters": params,
            "forms": forms,
            "mep": {"connectors": conns},
        },
        "types": types,
    }


FAMILIES = [
    ("pipe_accessories", "gate_valve", gate_valve),
    ("pipe_accessories", "ball_valve", ball_valve),
    ("duct_accessories", "round_volume_damper", round_damper),
    ("duct_accessories", "rectangular_volume_damper", rectangular_damper),
]


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for folder, name, make in FAMILIES:
        path = OUT / folder / f"{name}.ffa"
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
            path.write_text(text, encoding="utf-8")
    if stale:
        print("stale bundled accessories (run scripts/gen_mep_accessories.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

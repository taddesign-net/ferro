#!/usr/bin/env python3
"""Write the Vietnam region pack (D-67, M7-7.12.12) into library/vn/.

    python3 scripts/gen_vn_pack.py           # write the files
    python3 scripts/gen_vn_pack.py --check   # fail if a file is stale

Each family is the bundled standard family of the same shape (geometry,
parameters, symbolic lines and host cut read from library/standard/), with
its own uid (Uid::from_name("ferro.family.vn.<folder>.<source name>")), a VN
name and file name (VN Single Door is single_door, from Basic Door),
version 1, the standards its types are checked against, and types that meet
them; the Width and Height defaults (the first type) and bounds meet them
too. No public TCVN gives a table of nominal door or window sizes, so the
types are common sizes checked against the limits the cited codes set:
QCVN 06:2022/BXD (escape door clear width at least 0.8 m, clear height at
least 1.9 m), QCVN 10:2024/BXD (accessible door clear width at least 800 mm,
900 mm at an entrance) and TCVN 9366-2:2012 (metal door at most 2000 × 2400,
metal window at most 1600 × 1800 and perimeter 8800). Sources:
docs/families/tcvn-sources.md. The test
vn_pack_types_meet_the_standards_their_family_names checks every type.
Files are written in ferro-io's canonical form, so the .ffa round trip is
byte-identical. A file's `preview` (scripts/gen_family_previews.py) is kept.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
STANDARD = ROOT / "library" / "standard"
OUT = ROOT / "library" / "vn"
VERSION = 1
QCVN_06 = "QCVN 06:2022/BXD"
QCVN_10 = "QCVN 10:2024/BXD"
TCVN_9366_2 = "TCVN 9366-2:2012"

PACK = {
    "id": "vn",
    "name": "Ferro Vietnam",
    "version": 1,
    "licence": "CC0-1.0",
    "standards": [QCVN_06, QCVN_10, TCVN_9366_2],
}

# (folder, source name, file name, VN name, standards, types as (width, height) mm,
#  Width and Height bounds as ((min, max), (min, max)) mm). The defaults are the first type.
# Door minimums keep the clear width >= 800 mm and the clear height >= 1900 mm
# (QCVN 06 §3.2.9, one opening leaf for a double door); metal maximums are
# TCVN 9366-2 §5.1.1.
DOOR_H = (1950, 3000)
WINDOW = ((400, 1600), (400, 1800))
FAMILIES = [
    ("doors", "basic_door", "single_door", "VN Single Door", [QCVN_06, QCVN_10],
     [(1000, 2200), (1100, 2200), (1000, 2400)], ((950, 1500), DOOR_H)),
    ("doors", "double_swing_door", "double_swing_door", "VN Double Swing Door", [QCVN_06, QCVN_10],
     [(1800, 2200), (2000, 2200), (2000, 2400)], ((1800, 3200), DOOR_H)),
    ("doors", "sliding_door", "sliding_door", "VN Aluminium Sliding Door", [QCVN_06, TCVN_9366_2],
     [(1800, 2200), (2000, 2200), (2000, 2400)], ((1800, 2000), (1950, 2400))),
    ("windows", "fixed_window", "fixed_window", "VN Aluminium Fixed Window", [TCVN_9366_2],
     [(600, 600), (1200, 1200), (1600, 1800)], WINDOW),
    ("windows", "casement_window", "casement_window", "VN Aluminium Casement Window", [TCVN_9366_2],
     [(1200, 1400), (1400, 1600), (1600, 1800)], WINDOW),
    ("windows", "sliding_window", "sliding_window", "VN Aluminium Sliding Window", [TCVN_9366_2],
     [(1200, 1200), (1400, 1400), (1600, 1600)], WINDOW),
]


def sized(p, default, lo, hi):
    """`p` with this default and bounds, keys in the struct's order."""
    out = {}
    for k in ("name", "key", "uid", "scope", "data_type"):
        if k in p:
            out[k] = p[k]
    out["default"], out["min"], out["max"] = float(default), float(lo), float(hi)
    for k in ("formula", "group"):
        if k in p:
            out[k] = p[k]
    return out


def derive(folder, source, label, standards, types, bounds):
    doc = json.loads((STANDARD / folder / f"{source}.ffa").read_text(encoding="utf-8"))
    doc.pop("preview", None)
    old = doc["family"]
    family = {}
    for k, v in old.items():
        if k == "uid":
            v = uid(f"ferro.family.vn.{folder}.{source}")
        elif k == "name":
            v = label
        elif k == "version":
            v = VERSION
        family[k] = v
        if k == "ifc" or (k == "host_cut" and "revit" not in old and "ifc" not in old):
            family["standards"] = list(standards)
    if "standards" not in family:
        raise SystemExit(f"{source}: no place for `standards` after host_cut / ifc")
    for p in family["parameters"]:
        if not p["key"].startswith("ferro.") and "uid" in p:
            p["uid"] = uid(f"ferro.family.vn.{folder}.{source}.{p['key']}")
    size = {"Width": (types[0][0], *bounds[0]), "Height": (types[0][1], *bounds[1])}
    family["parameters"] = [sized(p, *size[p["name"]]) if p["name"] in size else p
                            for p in family["parameters"]]
    doc["family"] = family
    doc["types"] = [{"name": f"{w} × {h}", "values": {"Height": float(h), "Width": float(w)}}
                    for w, h in types]
    return doc


def write(path, doc, check, stale):
    if path.exists() and path.suffix == ".ffa":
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


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    write(OUT / "pack.json", dict(PACK), check, stale)
    for folder, source, file, label, standards, types, bounds in FAMILIES:
        write(OUT / folder / f"{file}.ffa", derive(folder, source, label, standards, types, bounds),
              check, stale)
    if stale:
        print("stale Vietnam pack (run scripts/gen_vn_pack.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

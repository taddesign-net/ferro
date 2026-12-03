#!/usr/bin/env python3
"""Write the built-in MEP fitting families (ADR 0019 §4).

One family per set (pipe, round duct, rectangular duct, cable tray,
conduit) and part type (elbow, tee, cross, transition, union, cap) into
library/standard/mep/<set>/<part>.ffa. ferro-core compiles the same files
in, so the library and core copies are one file.

    python3 scripts/gen_mep_fittings.py           # write the files
    python3 scripts/gen_mep_fittings.py --check   # fail if a file is stale

Each family's uid is Uid::from_name("ferro.mep.fitting.<set>.<part>"): the
128-bit FNV-1a hash of the name with the UUID version 8 bits, as in
ferro-core. Fittings are work-plane families placed without a host; their
explicit up keeps their 3D point and orientation (ADR 0019 amendment 7).
A file's `preview` (written by scripts/gen_family_previews.py) is kept.
"""

import json
import math
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard" / "mep"

# set: (category, domain, connector shape, default sizes, label)
SETS = {
    "pipe": ("pipe_fittings", "piping", "round", {"d": 50.0}, "Pipe"),
    "round_duct": ("duct_fittings", "duct", "round", {"d": 200.0}, "Round Duct"),
    "rectangular_duct": ("duct_fittings", "duct", "rectangular", {"w": 400.0, "h": 200.0}, "Rectangular Duct"),
    "cable_tray": ("cable_tray_fittings", "cable_tray", "rectangular", {"w": 300.0, "h": 100.0}, "Cable Tray"),
    "conduit": ("conduit_fittings", "conduit", "round", {"d": 20.0}, "Conduit"),
}
PARTS = ["elbow", "tee", "cross", "transition", "union", "cap"]
TRAY_THICKNESS = "2mm"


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


def length_param(name, key, default=None, formula=None, base=None):
    p = {"name": name, "key": key}
    if not key.startswith("ferro."):
        p["uid"] = uid(f"{base}.{key}")
    p["scope"] = "instance"
    p["data_type"] = {"quantity": "length"}
    if default is not None:
        p["default"] = default
    if formula is not None:
        p["formula"] = formula
    return p


def round_profile(d, scale=1.0):
    r = f"[{d}] * {scale / 2}"
    return [
        {"at": [r, 0.0], "through": [0.0, r]},
        {"at": [f"-[{d}] * {scale / 2}", 0.0], "through": [0.0, f"-[{d}] * {scale / 2}"]},
    ]


def rect_profile(w, h, scale=1.0):
    hw, hh = f"[{w}] * {scale / 2}", f"[{h}] * {scale / 2}"
    return [[f"-{hw}", f"-{hh}"], [hw, f"-{hh}"], [hw, hh], [f"-{hw}", hh]]


def tray_profile(w, h, scale=1.0):
    hw, hh, t = f"[{w}] * {scale / 2}", f"[{h}] * {scale / 2}", TRAY_THICKNESS
    return [
        [f"-{hw}", f"-{hh}"],
        [hw, f"-{hh}"],
        [hw, hh],
        [f"{hw} - {t}", hh],
        [f"{hw} - {t}", f"-{hh} + {t}"],
        [f"-{hw} + {t}", f"-{hh} + {t}"],
        [f"-{hw} + {t}", hh],
        [f"-{hw}", hh],
    ]


class Sizes:
    """Parameter names of one connector size and how to draw it."""

    def __init__(self, set_name, suffix=""):
        self.set = set_name
        self.shape = SETS[set_name][2]
        self.suffix = suffix

    def names(self):
        s = self.suffix
        if self.shape == "round":
            return {"diameter": f"Nominal diameter{s}" if s != " branch" else "Branch diameter"}
        if s == " branch":
            return {"width": "Branch width", "height": "Branch height"}
        return {"width": f"Width{s}", "height": f"Height{s}"}

    def governing(self):
        n = self.names()
        return f"[{n['diameter']}]" if "diameter" in n else f"[{n['width']}]"

    def profile(self, scale=1.0, plate=False):
        n = self.names()
        if self.shape == "round":
            return round_profile(n["diameter"], scale)
        if self.set == "cable_tray" and not plate:
            return tray_profile(n["width"], n["height"], scale)
        return rect_profile(n["width"], n["height"], scale)

    def connector_size(self):
        return self.names()


def size_params(sz, base, defaults, primary):
    out = []
    n = sz.names()
    keys = {
        "diameter": "ferro.mep.diameter",
        "width": "ferro.mep.width",
        "height": "ferro.mep.height",
    }
    for side, name in n.items():
        default = defaults["d" if side == "diameter" else side[0]]
        if primary:
            key = keys[side]
        else:
            key = "family." + name.lower().replace(" ", "_")
        out.append(length_param(name, key, default=default, base=base))
    return out


def connector(name, set_name, sz, origin, direction):
    _, domain, shape, _, _ = SETS[set_name]
    return {
        "name": name,
        "domain": domain,
        "shape": shape,
        "origin": origin,
        "direction": direction,
        "size": sz.connector_size(),
        "flow": "bidirectional",
    }


def family(set_name, part):
    category, _, shape, defaults, label = SETS[set_name]
    base = f"ferro.mep.fitting.{set_name}.{part}"
    main = Sizes(set_name)
    s = main.governing()
    params = size_params(main, base, defaults, True)
    forms = []
    connectors = []
    mep = {"part_type": part}
    if part == "elbow":
        params.append({
            "name": "Angle", "key": "ferro.mep.angle", "scope": "instance",
            "data_type": {"quantity": "angle"}, "default": math.pi / 2,
            "min": 0.0175, "max": 3.0,
        })
        params += [
            length_param("Radius", "family.bend_radius", formula=f"max({s}, {s} * 30° / Angle)", base=base),
            length_param("Take off", "family.take_off", formula="Radius * tan(Angle / 2)", base=base),
            length_param("Cuff", "family.cuff", formula=f"{s} / 4", base=base),
            length_param("Leg", "family.leg", formula="[Take off] + Cuff", base=base),
        ]
        path = [["-Leg", 0.0, 0.0]]
        for k in range(7):
            path.append([
                f"-[Take off] + Radius * sin(Angle * {k} / 6)",
                f"Radius - Radius * cos(Angle * {k} / 6)",
                0.0,
            ])
        path.append(["Leg * cos(Angle)", "Leg * sin(Angle)", 0.0])
        forms.append({"name": "bend", "kind": "sweep", "normal": "x", "profile": main.profile(), "path": path})
        connectors = [
            connector("c1", set_name, main, ["-Leg", 0.0, 0.0], "-x"),
            connector("c2", set_name, main, ["Leg * cos(Angle)", "Leg * sin(Angle)", 0.0],
                      {"in_plane": "xy", "angle": "Angle"}),
        ]
        mep["angle"] = "Angle"
    elif part in ("tee", "cross"):
        branch = Sizes(set_name, " branch")
        params += size_params(branch, base, defaults, False)
        params.append(length_param("Leg", "family.leg", formula=f"max({s}, {branch.governing()})", base=base))
        forms.append({"name": "run", "kind": "extrusion", "normal": "x", "profile": main.profile(),
                      "start": "-Leg", "end": "Leg"})
        # Branches start just outside the run so the shells stay apart
        # (a family body is not unioned without the kernel).
        half = f"{s} / 2 + 0.5mm" if shape == "round" else f"[{main.names()['width']}] / 2 + 0.5mm"
        forms.append({"name": "branch", "kind": "extrusion", "normal": "y", "profile": branch.profile(),
                      "start": half, "end": "Leg"})
        if part == "cross":
            forms.append({"name": "branch_2", "kind": "extrusion", "normal": "y", "profile": branch.profile(),
                          "start": "-Leg", "end": f"-({half})"})
        connectors = [
            connector("c1", set_name, main, ["-Leg", 0.0, 0.0], "-x"),
            connector("c2", set_name, main, ["Leg", 0.0, 0.0], "+x"),
            connector("c3", set_name, branch, [0.0, "Leg", 0.0], "+y"),
        ]
        if part == "cross":
            connectors.append(connector("c4", set_name, branch, [0.0, "-Leg", 0.0], "-y"))
    elif part == "transition":
        other = Sizes(set_name, " 2")
        params += size_params(other, base, defaults, False)
        diffs = [f"abs([{a}] - [{b}])" for a, b in zip(main.names().values(), other.names().values())]
        spread = diffs[0] if len(diffs) == 1 else f"max({diffs[0]}, {diffs[1]})"
        params.append(length_param("Length", "family.length", formula=f"max({spread} * 1.5, 25mm)", base=base))
        forms.append({"name": "body", "kind": "blend", "normal": "x", "profile": main.profile(),
                      "top_profile": other.profile(), "start": "-Length / 2", "end": "Length / 2"})
        connectors = [
            connector("c1", set_name, main, ["-Length / 2", 0.0, 0.0], "-x"),
            connector("c2", set_name, other, ["Length / 2", 0.0, 0.0], "+x"),
        ]
    elif part == "union":
        forms.append({"name": "collar", "kind": "extrusion", "normal": "x", "profile": main.profile(1.2),
                      "start": f"-{s} / 4", "end": f"{s} / 4"})
        connectors = [
            connector("c1", set_name, main, [0.0, 0.0, 0.0], "-x"),
            connector("c2", set_name, main, [0.0, 0.0, 0.0], "+x"),
        ]
    elif part == "cap":
        forms.append({"name": "end", "kind": "extrusion", "normal": "x", "profile": main.profile(1.0, plate=True),
                      "start": 0.0, "end": f"{s} / 4"})
        connectors = [connector("c1", set_name, main, [0.0, 0.0, 0.0], "-x")]
    mep["connectors"] = connectors
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": {
            "uid": uid(base),
            "name": f"Ferro {label} {part.capitalize()}",
            "category": category,
            "kind": "model",
            "host": "work_plane",
            "version": 2,
            "parameters": params,
            "forms": forms,
            "mep": mep,
        },
        "types": [{"name": "Standard"}],
    }


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for set_name in SETS:
        for part in PARTS:
            path = OUT / set_name / f"{part}.ffa"
            doc = family(set_name, part)
            if path.exists():
                kept = json.loads(path.read_text(encoding="utf-8")).get("preview")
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
        print("stale built-in fittings (run scripts/gen_mep_fittings.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

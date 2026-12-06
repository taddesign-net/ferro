#!/usr/bin/env python3
"""Write the bundled door and window starter families (ADR 0013 §12).

Double Swing Door and Sliding Door into library/standard/doors/, Fixed,
Casement and Sliding Window into library/standard/windows/. Basic Door and
Basic Window are written by hand and only gain catalog types here.

    python3 scripts/gen_doors_windows.py           # write the files
    python3 scripts/gen_doors_windows.py --check   # fail if a file is stale

All are wall families with a rectangle host cut of Width x Height, like
Basic Door and Basic Window: coarse is one panel, medium adds the frame and
leaves or glass, fine adds handles, pulls or glazing beads. Parts stand
apart (a family body is not unioned, and touching shells are not a valid
solid). Width and Height have a min and max, so flex all (ADR 0013 §11)
tries the extremes as well as every catalog type. Sizes follow the
starter library plan in docs/families/README.md: common nominal sizes, not
checked against a standard (no `standards` key; TCVN is M7-7.12.12). Each
family's uid is Uid::from_name("ferro.family.<category>.<name>"). Files are written in
ferro-io's canonical form, so the .ffa round trip is byte-identical (ferro-io
test every_library_family_reads_and_writes_back_byte_identical). A file's
`preview` (written by scripts/gen_family_previews.py) is kept.
Symbolic lines (ADR 0013 amendment *symbolic lines*): Double Swing Door draws
two open leaves and arcs in plan, hinged at both jambs; Sliding Door an arrow
along the outer leaf's track in plan; Casement Window draws a
dashed triangle per sash in front, apex on the hinge jamb; Sliding Window an
arrow per pane towards the other. A family that gains lines bumps its version.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "library" / "standard"
VERSION = 1

L, R, H = "-Width / 2", "Width / 2", "Height"
F = "min(50mm, Width / 4, Height / 4)"
G = "min(3mm, Width / 20, Height / 20)"
COARSE, MEDIUM_FINE, FINE = ["coarse"], ["medium", "fine"], ["fine"]


def length(name, key, base, default=None, formula=None, scope="type", lo=None, hi=None):
    p = {"name": name, "key": key}
    if not key.startswith("ferro."):
        p["uid"] = uid(f"{base}.{key}")
    p["scope"] = scope
    p["data_type"] = {"quantity": "length"}
    if default is not None:
        p["default"] = float(default)
    if formula is not None:
        p["formula"] = formula
    if lo is not None:
        p["min"] = float(lo)
    if hi is not None:
        p["max"] = float(hi)
    return p


def box(u0, u1, v0, v1):
    return [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]


def form(name, normal, profile, start, end, levels):
    return {"name": name, "kind": "extrusion", "normal": normal, "profile": profile,
            "start": start, "end": end, "detail": levels}


def face(name, profile, y0, y1, levels):
    """A form drawn on the wall face (x, z), extruded through the wall (y)."""
    return form(name, "y", profile, y0, y1, levels)


def lever(name, edge, k, y_rose, y_lever, y_out, zc, half, a, b, c):
    """An L lever seen from above: a rose at `edge` - k a, a lever towards -k."""
    def x(off):
        return f"({edge}) - {off}" if k > 0 else f"({edge}) + {off}"
    outer = x(a)
    neck = x(f"({a} + {b})")
    end = x(f"({a} + {c})")
    profile = [[neck, y_rose], [outer, y_rose], [outer, y_out], [end, y_out],
               [end, y_lever], [neck, y_lever]]
    return form(name, "z", profile, f"{zc} - {half}", f"{zc} + {half}", FINE)


def u_frame(depth):
    """Jambs and head: the medium / fine frame of a door or window."""
    profile = [[L, 0.0], [f"{L} + {F}", 0.0], [f"{L} + {F}", f"{H} - {F}"],
               [f"{R} - {F}", f"{H} - {F}"], [f"{R} - {F}", 0.0], [R, 0.0], [R, H], [L, H]]
    return face("frame", profile, f"-{depth}", depth, MEDIUM_FINE)


def line(name, plane, points, closed=False, dashed=False):
    """A symbolic line (ADR 0013 amendment *symbolic lines*), at every level."""
    out = {"name": name, "plane": plane, "points": points}
    if closed:
        out["closed"] = True
    if dashed:
        out["dashed"] = True
    return out


def arrow(name, x_tail, x_tip, z, head, k, plane="front"):
    """An arrow along X pointing to +X (k = 1) or -X (k = -1), at v = `z`
    of `plane`: a shaft and an open head at the tip."""
    back = f"({x_tip}) - ({head})" if k > 0 else f"({x_tip}) + ({head})"
    return [
        line(name, plane, [[x_tail, z], [x_tip, z]]),
        line(f"{name}_head", plane,
             [[back, f"{z} + {head}"], [x_tip, z], [back, f"{z} - {head}"]]),
    ]


def swing(name, hinge, latch, k):
    """A door leaf open at 90° to +Y and its arc, in plan: hinged at
    `hinge`, closing on `latch`, which lies to +X (k = 1) or -X (k = -1)."""
    n = f"(({latch}) - ({hinge}))" if k > 0 else f"(({hinge}) - ({latch}))"
    through = f"({hinge}) + {n} * cos(45°)" if k > 0 else f"({hinge}) - {n} * cos(45°)"
    return [
        line(f"{name}_leaf", "plan", [[hinge, 0.0], [hinge, n]]),
        line(f"{name}_arc", "plan",
             [[hinge, n], {"at": [latch, 0.0], "through": [through, f"{n} * sin(45°)"]}]),
    ]


def package(category, name, label, params, forms, types, lines=(), version=VERSION):
    family = {
        "uid": uid(f"ferro.family.{category}.{name}"),
        "name": label,
        "category": category,
        "kind": "model",
        "host": "wall",
        "version": version,
        "parameters": params,
        "reference_planes": [
            {"name": "left", "normal": "x", "from": "center_lr", "value": "-Width / 2", "equal": "w"},
            {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2", "equal": "w"},
            {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"},
        ],
        "forms": forms,
    }
    if lines:
        family["symbolic_lines"] = list(lines)
    family["host_cut"] = {"kind": "rectangle", "left": "left", "right": "right",
                          "bottom": "ref_level", "top": "top"}
    return {
        "format": "ferro-family",
        "format_version": 2,
        "app_version": "0.1.0",
        "family": family,
        "types": [{"name": f"{w} × {h}", "values": {"Height": float(h), "Width": float(w)}}
                  for w, h in types],
    }


# Doors -------------------------------------------------------------------

T = "[Leaf thickness]"
DOOR_BOTTOM = "if([Offset] < 0.5mm, 0mm, Inset)"
LEAF_TOP = f"{H} - {F} - {G}"


def door_params(base, w, h, w_lo, w_hi):
    return [
        length("Width", "ferro.family.width", base, w, lo=w_lo, hi=w_hi),
        length("Height", "ferro.family.height", base, h, lo=1800, hi=3000),
        length("Offset", "ferro.family.offset", base, 0, scope="instance"),
        length("Leaf thickness", "family.leaf_thickness", base, 40),
        length("Inset", "family.inset", base, formula="if(Width > 40mm and Height > 40mm, 10mm, 0mm)"),
    ]


def door_panel():
    return face("panel", box(f"{L} + Inset", f"{R} - Inset", DOOR_BOTTOM, f"{H} - Inset"),
                f"-{T} / 2", f"{T} / 2", COARSE)


def door_levers(name, edge, k):
    """Levers on both faces of a leaf whose lock edge is `edge`."""
    zc, half = "min(1000mm, Height / 2)", "min(10mm, Height / 40)"
    a, b, c = "min(50mm, Width / 16)", "min(20mm, Width / 40)", "min(130mm, Width / 6)"
    out = []
    for side, s in (("front", ""), ("back", "-")):
        ys = [f"{s}({T} / 2 + {d})" for d in ("1mm", "40mm", "60mm")]
        out.append(lever(f"{name}_{side}", edge, k, *ys, zc, half, a, b, c))
    return out


def double_swing_door():
    base = "ferro.family.doors.double_swing_door"
    leaf = lambda x0, x1: box(x0, x1, DOOR_BOTTOM, LEAF_TOP)
    forms = [
        door_panel(),
        u_frame("50mm"),
        face("leaf_left", leaf(f"{L} + {F} + {G}", f"-{G}"), f"-{T} / 2", f"{T} / 2", MEDIUM_FINE),
        face("leaf_right", leaf(G, f"{R} - {F} - {G}"), f"-{T} / 2", f"{T} / 2", MEDIUM_FINE),
    ]
    forms += door_levers("handle_left", f"-{G}", 1) + door_levers("handle_right", G, -1)
    # Hinged at both jambs, the handles meet in the middle.
    lines = swing("swing_left", f"{L} + {F} + {G}", f"-{G}", 1) + \
        swing("swing_right", f"{R} - {F} - {G}", G, -1)
    return package("doors", "double_swing_door", "Double Swing Door",
                   door_params(base, 1400, 2200, 1000, 3200), forms,
                   [(1200, 2200), (1400, 2200), (1600, 2400)], lines, version=2)


def sliding_door():
    base = "ferro.family.doors.sliding_door"
    lap = "min(25mm, Width / 20)"
    leaf = lambda x0, x1: box(x0, x1, DOOR_BOTTOM, LEAF_TOP)
    zc, half = "min(1000mm, Height / 2)", "min(150mm, Height / 10)"
    a, w = "min(60mm, Width / 10)", "min(20mm, Width / 40)"
    left_pull = f"{L} + {F} + {G} + {a}"
    right_pull = f"{R} - {F} - {G} - {a}"
    forms = [
        door_panel(),
        u_frame("50mm"),
        face("leaf_inner", leaf(f"{L} + {F} + {G}", lap), f"-({T} + 1mm)", "-1mm", MEDIUM_FINE),
        face("leaf_outer", leaf(f"-{lap}", f"{R} - {F} - {G}"), "1mm", f"{T} + 1mm", MEDIUM_FINE),
        face("pull_inner", box(left_pull, f"{left_pull} + {w}", f"{zc} - {half}", f"{zc} + {half}"),
             f"-({T} + 22mm)", f"-({T} + 2mm)", FINE),
        face("pull_outer", box(f"{right_pull} - {w}", right_pull, f"{zc} - {half}", f"{zc} + {half}"),
             f"{T} + 2mm", f"{T} + 22mm", FINE),
    ]
    # The outer (facing side) leaf slides over the inner one: an arrow along
    # its track, towards -X; no arc.
    s_, head = "min(300mm, Width / 8)", "min(80mm, Width / 30)"
    lines = arrow("slide", f"Width / 4 + {s_}", f"Width / 4 - {s_}", f"({T} + 2mm) / 2",
                  head, -1, plane="plan")
    return package("doors", "sliding_door", "Sliding Door",
                   door_params(base, 1800, 2200, 1200, 4000), forms,
                   [(1600, 2200), (1800, 2200), (2400, 2200)], lines, version=2)


# Windows -----------------------------------------------------------------

P = "[Pane thickness]"
GLASS_BOTTOM, GLASS_TOP = f"{F} + {G}", f"{H} - {F} - {G}"


def window_params(base, w, h):
    return [
        length("Width", "ferro.family.width", base, w, lo=400, hi=3000),
        length("Height", "ferro.family.height", base, h, lo=400, hi=2400),
        length("Sill", "ferro.family.offset", base, 900, scope="instance"),
        length("Pane thickness", "family.pane_thickness", base, 20),
        length("Inset", "family.inset", base, formula="if(Width > 200mm and Height > 200mm, 50mm, 0mm)"),
    ]


def window_frame():
    """Coarse panel, medium / fine frame and sill rail."""
    rail = "min(1mm, Width / 20, Height / 20)"
    return [
        face("panel", box(f"{L} + Inset", f"{R} - Inset", "if([Sill] < 0.5mm, 0mm, Inset)",
                          f"{H} - Inset"), f"-{P} / 2", f"{P} / 2", COARSE),
        u_frame("35mm"),
        face("sill_rail", box(f"{L} + {F} + {rail}", f"{R} - {F} - {rail}", 0.0, F),
             "-35mm", "35mm", MEDIUM_FINE),
    ]


def glass(name, x0, x1, y0="-4mm", y1="4mm"):
    return face(name, box(x0, x1, GLASS_BOTTOM, GLASS_TOP), y0, y1, MEDIUM_FINE)


def fixed_window():
    base = "ferro.family.windows.fixed_window"
    x0, x1 = f"{L} + {F} + {G}", f"{R} - {F} - {G}"
    b = "min(15mm, Width / 20, Height / 20)"
    bead = lambda name, u0, u1, v0, v1: face(name, box(u0, u1, v0, v1), "-17mm", "-5mm", FINE)
    forms = window_frame() + [
        glass("glass", x0, x1),
        bead("bead_left", x0, f"{x0} + {b}", GLASS_BOTTOM, GLASS_TOP),
        bead("bead_right", f"{x1} - {b}", x1, GLASS_BOTTOM, GLASS_TOP),
        bead("bead_bottom", f"{x0} + {b} + 1mm", f"{x1} - {b} - 1mm", GLASS_BOTTOM, f"{GLASS_BOTTOM} + {b}"),
        bead("bead_top", f"{x0} + {b} + 1mm", f"{x1} - {b} - 1mm", f"{GLASS_TOP} - {b}", GLASS_TOP),
    ]
    return package("windows", "fixed_window", "Fixed Window", window_params(base, 1200, 1500), forms,
                   [(600, 600), (1200, 1500), (1400, 1600), (1800, 1600), (2400, 1800)])


def casement_window():
    base = "ferro.family.windows.casement_window"
    m = f"{F} / 2"
    zc, half = "Height / 2", "min(10mm, Height / 40)"
    a, b, c = "min(40mm, Width / 16)", "min(15mm, Width / 40)", "min(100mm, Width / 8)"
    ys = ("-5mm", "-45mm", "-65mm")
    forms = window_frame() + [
        face("mullion", box(f"-{m}", m, GLASS_BOTTOM, GLASS_TOP), "-35mm", "35mm", MEDIUM_FINE),
        glass("glass_left", f"{L} + {F} + {G}", f"-{m} - {G}"),
        glass("glass_right", f"{m} + {G}", f"{R} - {F} - {G}"),
        lever("handle_left", f"-{m} - {G}", 1, *ys, zc, half, a, b, c),
        lever("handle_right", f"{m} + {G}", -1, *ys, zc, half, a, b, c),
    ]
    # A dashed triangle per sash, apex at the mid-height of its hinge jamb;
    # the handles are at the mullion, so the hinges are at the outer jambs.
    zm = f"({GLASS_BOTTOM} + {GLASS_TOP}) / 2"
    sash = lambda name, hinge, latch: line(
        name, "front", [[latch, GLASS_BOTTOM], [hinge, zm], [latch, GLASS_TOP]],
        closed=True, dashed=True)
    lines = [
        sash("sash_left", f"{L} + {F} + {G}", f"-{m} - {G}"),
        sash("sash_right", f"{R} - {F} - {G}", f"{m} + {G}"),
    ]
    return package("windows", "casement_window", "Casement Window", window_params(base, 1400, 1600),
                   forms, [(1200, 1500), (1400, 1600), (1800, 1600)], lines, version=2)


def sliding_window():
    base = "ferro.family.windows.sliding_window"
    lap = "min(15mm, Width / 20)"
    zc, half = "Height / 2", "min(80mm, Height / 8)"
    a, w = "min(40mm, Width / 10)", "min(15mm, Width / 40)"
    x0, x1 = f"{L} + {F} + {G} + {a}", f"{R} - {F} - {G} - {a}"
    forms = window_frame() + [
        glass("pane_inner", f"{L} + {F} + {G}", lap, "-14mm", "-6mm"),
        glass("pane_outer", f"-{lap}", f"{R} - {F} - {G}", "6mm", "14mm"),
        face("pull_inner", box(x0, f"{x0} + {w}", f"{zc} - {half}", f"{zc} + {half}"),
             "-27mm", "-15mm", FINE),
        face("pull_outer", box(f"{x1} - {w}", x1, f"{zc} - {half}", f"{zc} + {half}"),
             "-5mm", "5mm", FINE),
    ]
    # An arrow per moving pane, each towards the other pane.
    s_, head = "min(200mm, Width / 10)", "min(60mm, Width / 30)"
    lines = arrow("arrow_inner", f"-Width / 4 - {s_}", f"-Width / 4 + {s_}", zc, head, 1) + \
        arrow("arrow_outer", f"Width / 4 + {s_}", f"Width / 4 - {s_}", zc, head, -1)
    return package("windows", "sliding_window", "Sliding Window", window_params(base, 1800, 1600),
                   forms, [(1200, 1500), (1400, 1600), (1800, 1600), (2400, 1800)], lines, version=2)


FAMILIES = [
    ("doors", "double_swing_door", double_swing_door),
    ("doors", "sliding_door", sliding_door),
    ("windows", "fixed_window", fixed_window),
    ("windows", "casement_window", casement_window),
    ("windows", "sliding_window", sliding_window),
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
            path.write_bytes(text.encode("utf-8"))  # LF on every OS (.gitattributes)
    if stale:
        print("stale bundled doors / windows (run scripts/gen_doors_windows.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

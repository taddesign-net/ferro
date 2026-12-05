#!/usr/bin/env python3
"""Write the bundled MEP terminal and fixture families (ADR 0019 §2, §4).

A supply diffuser and a return grille (air terminals), a pendent and an
upright sprinkler (sprinklers), a fan coil unit and an air handling unit
(mechanical equipment), a recessed panel light (lighting fixtures) and a
panel board (electrical equipment) into library/standard/mep/<folder>/, and
a sink, a WC and a floor drain (plumbing fixtures) into
library/standard/plumbing/.

    python3 scripts/gen_mep_terminals.py           # write the files
    python3 scripts/gen_mep_terminals.py --check   # fail if a file is stale

Air terminals and sprinklers are work-plane families: z = 0 is the
mounting plane (the ceiling for a diffuser, the pipe for a sprinkler) and
z is up, so placed without a host they sit at their level + Offset. A
diffuser's face hangs below z = 0 and its neck rises to the duct
connector; a pendent sprinkler hangs below its connector, an upright
stands above it. Fixtures are level families with the back at y = 0 and
the depth to +y, like furniture; a floor drain's grate is flush with the
floor and its body below. Equipment is a level family too (a fan coil
hangs at its Offset, a panel board's bottom at its Mounting height); the
panel light is a work-plane family like a diffuser, its trim below z = 0.
Electrical connectors have no section (`none`) and no flow direction. Connectors face out of the element, with the
flow and system classification the fixture fixes (a WC's outlet is
sanitary, out). Coarse is one body per part that carries a connector,
medium the main parts, fine the small ones. Parts stand 1 mm apart: a
family body is not unioned, and touching shells are not a valid solid.
Every size parameter has a min and max, so flex all tries the extremes;
Offset (instance) has none. Expressions write every parameter name in
brackets (`[Width]`, `[Outlet distance]`).
Types are common nominal sizes unless a family names a standard; the
sources are cited in docs/families/tcvn-sources.md. Each family's uid is
Uid::from_name("ferro.mep.terminal.<name>"). Files are written in
ferro-io's canonical form (floats, sorted value keys), so the .ffa round
trip is byte-identical. A file's `preview` (written by
scripts/gen_family_previews.py) is kept.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from family_uid import uid  # noqa: E402

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIBRARY = ROOT / "library" / "standard"
VERSION = 1
GAP = "1mm"
COARSE, MEDIUM_FINE, FINE = ["coarse"], ["medium", "fine"], ["fine"]
ALL = ["coarse", "medium", "fine"]
# Fixture drain diameters (sink 50, WC 100, floor drain 50 / 75 / 100): see
# docs/families/tcvn-sources.md. They connect to the drainage pipe type
# (PVC-U, `drainage_pipe_segment`); the steel default rounds 75 to 80.
# Supply sizes and plan sizes stay nominal.
DRAINAGE = ("TCVN 4474:1987",)


def length(base, name, key, default, lo, hi, scope="type"):
    """A length parameter; keys outside `ferro.` get a uid from the family."""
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


def offset(default=0):
    return {"name": "Offset", "key": "ferro.family.offset", "scope": "instance",
            "data_type": {"quantity": "length"}, "default": float(default)}


def circle(d, cx=None, cy=None):
    """A round profile of diameter `d`, centred on (`cx`, `cy`) or the origin."""
    r = f"({d}) / 2"
    if cx is None:
        return [{"at": [r, 0.0], "through": [0.0, r]},
                {"at": [f"-{r}", 0.0], "through": [0.0, f"-{r}"]}]
    return [{"at": [f"{cx} + {r}", cy], "through": [cx, f"{cy} + {r}"]},
            {"at": [f"{cx} - {r}", cy], "through": [cx, f"{cy} - {r}"]}]


def rect(u0, u1, v0, v1):
    return [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]


def centred(w, h):
    return rect(f"-({w}) / 2", f"({w}) / 2", f"-({h}) / 2", f"({h}) / 2")


def form(name, profile, start, end, levels, normal="z"):
    return {"name": name, "kind": "extrusion", "normal": normal, "profile": profile,
            "start": start, "end": end, "detail": levels}


def conn(name, domain, shape, origin, direction, size, flow, classification):
    c = {"name": name, "domain": domain, "shape": shape, "origin": origin,
         "direction": direction, "size": size, "flow": flow}
    if classification:
        c["classification"] = classification
    return c


def pipe(name, origin, direction, diameter, flow, classification):
    return conn(name, "piping", "round", origin, direction, {"diameter": diameter},
                flow, classification)


# ---------------------------------------------------------------- air terminals

NECK = "100mm"


def supply_diffuser():
    base = "ferro.mep.terminal.supply_diffuser"
    w, d = "[Face size]", "[Neck diameter]"
    forms = [
        form("body_coarse", centred(w, w), "-25mm", "-1mm", COARSE),
        form("face", centred(w, w), "-25mm", "-20mm", MEDIUM_FINE),
        form("cone", centred(f"0.7 * {w}", f"0.7 * {w}"), "-19mm", "-1mm", MEDIUM_FINE),
        form("core", centred(f"0.45 * {w}", f"0.45 * {w}"), "-31mm", "-26mm", FINE),
        form("neck", circle(d), "0mm", NECK, ALL),
    ]
    sizes = [(300, 150), (450, 200), (600, 250), (600, 300)]
    return package(
        "supply_diffuser", "Ferro Supply Diffuser", "air_terminals", "work_plane",
        [length(base, "Face size", "ferro.family.width", 600, 150, 1200),
         length(base, "Neck diameter", "ferro.mep.diameter", 250, 100, 600),
         offset()],
        forms,
        [conn("supply", "duct", "round", [0.0, 0.0, NECK], "+z",
              {"diameter": "Neck diameter"}, "in", "supply_air")],
        [{"name": f"{f} × {f} Ø{n}", "values": {"Face size": float(f), "Neck diameter": float(n)}}
         for f, n in sizes],
    )


def return_grille():
    base = "ferro.mep.terminal.return_grille"
    w, h = "[Neck width]", "[Neck height]"
    fw, fh = f"{w} + 100mm", f"{h} + 100mm"
    bar = f"min(10mm, {h} / 12)"
    forms = [
        form("body_coarse", centred(fw, fh), "-25mm", "-1mm", COARSE),
        form("frame", centred(fw, fh), "-25mm", "-20mm", MEDIUM_FINE),
        form("core", centred(w, h), "-19mm", "-1mm", MEDIUM_FINE),
    ]
    for i, k in enumerate(["-3", "-1", "1", "3"], start=1):
        y = f"({k}) * {h} / 8"
        forms.append(form(f"blade_{i}", rect(f"-({w}) / 2", f"({w}) / 2",
                                             f"{y} - ({bar}) / 2", f"{y} + ({bar}) / 2"),
                          "-31mm", "-26mm", FINE))
    forms.append(form("neck", centred(w, h), "0mm", NECK, ALL))
    sizes = [(300, 150), (400, 200), (600, 300), (600, 600), (1000, 300)]
    return package(
        "return_grille", "Ferro Return Grille", "air_terminals", "work_plane",
        [length(base, "Neck width", "ferro.mep.width", 600, 100, 2000),
         length(base, "Neck height", "ferro.mep.height", 300, 100, 1000),
         offset()],
        forms,
        [conn("return", "duct", "rectangular", [0.0, 0.0, NECK], "+z",
              {"width": "Neck width", "height": "Neck height"}, "out", "return_air")],
        [{"name": f"{a} × {b}", "values": {"Neck height": float(b), "Neck width": float(a)}}
         for a, b in sizes],
    )


# ------------------------------------------------------------------ sprinklers


def sprinkler(name, label, s):
    """Pendent (`s` = -1, below its connector) or upright (`s` = +1, above)."""
    base = f"ferro.mep.terminal.{name}"
    d = "[Nominal diameter]"
    a = f"0.8 * {d}"
    arm = f"0.8 * {d} + 10mm"

    def z(expr):
        return expr if s > 0 else f"-({expr})"

    def span(name_, profile, z0, z1, levels):
        lo, hi = (z(z0), z(z1)) if s > 0 else (z(z1), z(z0))
        return form(name_, profile, lo, hi, levels)

    x0, x1 = f"0.4 * {d} + 2mm", f"0.4 * {d} + 5mm"
    forms = [
        span("body_coarse", circle(f"1.4 * {d} + 8mm"), "0mm", f"{a} + 17mm + {arm}", COARSE),
        span("thread", circle(d), "0mm", a, MEDIUM_FINE),
        span("body", centred(f"1.4 * {d} + 8mm", f"1.4 * {d} + 8mm"),
             f"{a} + 1mm", f"{a} + 13mm", MEDIUM_FINE),
        span("arm_1", rect(f"-({x1})", f"-({x0})", "-2mm", "2mm"),
             f"{a} + 14mm", f"{a} + 14mm + {arm}", FINE),
        span("arm_2", rect(x0, x1, "-2mm", "2mm"), f"{a} + 14mm", f"{a} + 14mm + {arm}", FINE),
        span("bulb", circle("5mm"), f"{a} + 14mm", f"{a} + 14mm + {arm}", FINE),
        span("deflector", circle(f"2 * {d} + 15mm"),
             f"{a} + 15mm + {arm}", f"{a} + 17mm + {arm}", MEDIUM_FINE),
    ]
    return package(
        name, label, "sprinklers", "work_plane",
        [length(base, "Nominal diameter", "ferro.mep.diameter", 15, 10, 32), offset()],
        forms,
        [pipe("inlet", [0.0, 0.0, 0.0], "-z" if s > 0 else "+z", "Nominal diameter",
              "in", "fire_protection_wet")],
        [{"name": f"DN {dn}", "values": {"Nominal diameter": float(dn)}} for dn in (15, 20)],
    )


# ----------------------------------------------------------- plumbing fixtures

W, D = "[Width]", "[Depth]"
L, R = "-[Width] / 2", "[Width] / 2"


def box(name, x0, x1, y0, y1, z0, z1, levels):
    return form(name, rect(x0, x1, y0, y1), z0, z1, levels)


def sink():
    base = "ferro.mep.terminal.sink"
    top = "[Mounting height]"
    rim, deck, bowl = "40mm", "100mm", "200mm"
    deck_z = f"{top} - 10mm"
    forms = [
        box("deck", L, R, "0mm", deck, deck_z, top, ALL),
        box("body_coarse", L, R, f"{deck} + {GAP}", D, f"{top} - {bowl}", top, COARSE),
        box("rim_front", L, R, f"{D} - {rim}", D, deck_z, top, MEDIUM_FINE),
        box("rim_left", L, f"{L} + {rim}", f"{deck} + {GAP}", f"{D} - {rim} - {GAP}",
            deck_z, top, MEDIUM_FINE),
        box("rim_right", f"{R} - {rim}", R, f"{deck} + {GAP}", f"{D} - {rim} - {GAP}",
            deck_z, top, MEDIUM_FINE),
        box("bowl", f"{L} + {rim}", f"{R} - {rim}", f"{deck} + {GAP}", f"{D} - {rim} - {GAP}",
            f"{top} - {bowl}", f"{deck_z} - {GAP}", MEDIUM_FINE),
        form("tap", circle("40mm", "0mm", f"{deck} / 2"), f"{top} + {GAP}", f"{top} + 150mm", FINE),
        box("spout", "-10mm", "10mm", f"{deck} / 2 + 20mm + {GAP}", f"{deck} / 2 + 180mm",
            f"{top} + 130mm", f"{top} + 150mm", FINE),
    ]
    supply_y = f"{deck} / 2"
    return package(
        "sink", "Ferro Sink", "plumbing_fixtures", "level",
        [length(base, "Width", "ferro.family.width", 800, 400, 1200),
         length(base, "Depth", "ferro.family.depth", 500, 400, 650),
         length(base, "Mounting height", "family.mounting_height", 850, 700, 1000, "instance"),
         length(base, "Waste diameter", "plumbing.waste_diameter", 50, 32, 65),
         length(base, "Supply diameter", "plumbing.supply_diameter", 15, 10, 25),
         offset()],
        forms,
        [pipe("waste", [0.0, f"{D} / 2", f"{top} - {bowl}"], "-z", "Waste diameter",
              "out", "sanitary"),
         pipe("cold_water", ["-50mm", supply_y, deck_z], "-z", "Supply diameter",
              "in", "domestic_cold_water"),
         pipe("hot_water", ["50mm", supply_y, deck_z], "-z", "Supply diameter",
              "in", "domestic_hot_water")],
        [{"name": f"{w} × {d}", "values": {"Depth": float(d), "Width": float(w)}}
         for w, d in [(600, 450), (800, 500), (1000, 500)]],
        DRAINAGE,
    )


def wc():
    base = "ferro.mep.terminal.wc"
    h = "[Height]"
    seat = "400mm"
    cistern = "180mm"
    forms = [
        box("body_coarse", L, R, "0mm", D, "0mm", h, COARSE),
        box("pan", f"-0.45 * {W}", f"0.45 * {W}", "50mm", D, "0mm", seat, MEDIUM_FINE),
        box("cistern", L, R, "0mm", cistern, f"{seat} + {GAP}", h, MEDIUM_FINE),
        box("seat", L, R, f"{cistern} + {GAP}", f"{D} - 10mm",
            f"{seat} + {GAP}", f"{seat} + 21mm", FINE),
        form("flush_button", circle("40mm", "0mm", f"{cistern} / 2"),
             f"{h} + {GAP}", f"{h} + 8mm", FINE),
    ]
    return package(
        "wc", "Ferro WC", "plumbing_fixtures", "level",
        [length(base, "Width", "ferro.family.width", 380, 340, 450),
         length(base, "Depth", "ferro.family.depth", 700, 600, 800),
         length(base, "Height", "ferro.family.height", 780, 650, 900),
         length(base, "Outlet distance", "plumbing.outlet_distance", 305, 200, 400),
         length(base, "Waste diameter", "plumbing.waste_diameter", 100, 75, 110),
         length(base, "Supply diameter", "plumbing.supply_diameter", 15, 10, 25),
         offset()],
        forms,
        [pipe("waste", [0.0, "[Outlet distance]", 0.0], "-z", "Waste diameter", "out", "sanitary"),
         pipe("cold_water", [f"-({W}) / 2 + 60mm", 0.0, f"0.75 * {h}"], "-y", "Supply diameter",
              "in", "domestic_cold_water")],
        [{"name": f"{w} × {d}", "values": {"Depth": float(d), "Width": float(w)}}
         for w, d in [(360, 650), (380, 700), (400, 750)]],
        DRAINAGE,
    )


def floor_drain():
    base = "ferro.mep.terminal.floor_drain"
    w, d = "[Width]", "[Outlet diameter]"
    outlet = "-160mm"
    forms = [
        form("body_coarse", centred(w, w), "-60mm", "0mm", COARSE),
        form("grate", centred(w, w), "-8mm", "0mm", MEDIUM_FINE),
        form("body", centred(f"0.8 * {w}", f"0.8 * {w}"), "-60mm", "-9mm", MEDIUM_FINE),
        box("lug_1", f"-0.5 * {w}", f"-0.4 * {w} - {GAP}", f"-0.05 * {w}", f"0.05 * {w}",
            "-30mm", "-9mm", FINE),
        box("lug_2", f"0.4 * {w} + {GAP}", f"0.5 * {w}", f"-0.05 * {w}", f"0.05 * {w}",
            "-30mm", "-9mm", FINE),
        form("outlet", circle(d), outlet, "-61mm", ALL),
    ]
    return package(
        "floor_drain", "Ferro Floor Drain", "plumbing_fixtures", "level",
        [length(base, "Width", "ferro.family.width", 150, 80, 300),
         length(base, "Outlet diameter", "ferro.mep.diameter", 100, 40, 150),
         offset()],
        forms,
        [pipe("outlet", [0.0, 0.0, outlet], "-z", "Outlet diameter", "out", "sanitary")],
        [{"name": f"DN {dn} · {g} × {g}", "values": {"Outlet diameter": float(dn), "Width": float(g)}}
         for dn, g in [(50, 100), (75, 150), (100, 150), (100, 200)]],
        DRAINAGE,
    )


# ------------------------------------------------------------------- equipment


def electrical(name, origin, classification):
    return conn(name, "electrical", "none", origin, "+z", {}, "bidirectional", classification)


def duct_rect(name, origin, direction, flow, classification):
    return conn(name, "duct", "rectangular", origin, direction,
                {"width": "Duct width", "height": "Duct height"}, flow, classification)


def fan_coil_unit():
    base = "ferro.mep.terminal.fan_coil_unit"
    h = "[Height]"
    dw, dh = "[Duct width]", "[Duct height]"
    spigot = "60mm"
    side = f"{R} + {GAP}"
    forms = [
        box("body_coarse", L, R, "0mm", D, "0mm", h, COARSE),
        box("drain_pan", L, R, "0mm", D, "0mm", "39mm", MEDIUM_FINE),
        box("casing", L, R, "0mm", D, "40mm", h, MEDIUM_FINE),
        box("supply_spigot", f"-({dw}) / 2", f"({dw}) / 2", f"{D} + {GAP}", f"{D} + {spigot}",
            f"({h} - {dh}) / 2", f"({h} + {dh}) / 2", ALL),
        box("control_box", f"{L} - 120mm", f"{L} - {GAP}", f"0.2 * {D}", f"0.6 * {D}",
            f"0.2 * {h}", f"0.8 * {h}", FINE),
    ]
    for i, x in enumerate([f"{L} + 50mm", f"{R} - 80mm"], start=1):
        forms.append(box(f"hanger_{i}", x, f"{x} + 30mm", f"0.4 * {D}", f"0.4 * {D} + 30mm",
                         f"{h} + {GAP}", f"{h} + 40mm", FINE))
    pipe_d, drain_d = "Pipe diameter", "Drain diameter"
    sizes = [(900, 500, 250), (1100, 500, 250), (1300, 550, 270), (1500, 550, 270)]
    return package(
        "fan_coil_unit", "Ferro Fan Coil Unit", "mechanical_equipment", "level",
        [length(base, "Width", "ferro.family.width", 1100, 700, 1800),
         length(base, "Depth", "ferro.family.depth", 500, 400, 700),
         length(base, "Height", "ferro.family.height", 250, 200, 350),
         length(base, "Duct width", "ferro.mep.width", 900, 300, 1600),
         length(base, "Duct height", "ferro.mep.height", 180, 100, 250),
         length(base, "Pipe diameter", "ferro.mep.diameter", 20, 15, 32),
         length(base, "Drain diameter", "mechanical.drain_diameter", 20, 15, 32),
         offset(2800)],
        forms,
        [duct_rect("supply_air", [0.0, f"{D} + {spigot}", f"{h} / 2"], "+y", "out", "supply_air"),
         duct_rect("return_air", [0.0, 0.0, f"{h} / 2"], "-y", "in", "return_air"),
         pipe("chilled_water_supply", [R, f"0.3 * {D}", f"0.6 * {h}"], "+x", pipe_d,
              "in", "supply_hydronic"),
         pipe("chilled_water_return", [R, f"0.55 * {D}", f"0.6 * {h}"], "+x", pipe_d,
              "out", "return_hydronic"),
         pipe("condensate", [R, f"0.8 * {D}", "20mm"], "+x", drain_d,
              "out", "sanitary")],
        [{"name": f"{w} × {d} × {t}",
          "values": {"Depth": float(d), "Duct height": float(t - 70), "Duct width": float(w - 200),
                     "Height": float(t), "Width": float(w)}}
         for w, d, t in sizes],
    )


def air_handling_unit():
    base = "ferro.mep.terminal.air_handling_unit"
    h = "[Height]"
    dw = "[Duct width]"
    plinth = "100mm"
    x_duct = f"{R} - ({dw}) / 2 - 100mm"
    forms = [
        box("body_coarse", L, R, "0mm", D, "0mm", h, COARSE),
        box("plinth", L, R, "0mm", D, "0mm", plinth, MEDIUM_FINE),
        box("casing", L, R, "0mm", D, f"{plinth} + {GAP}", h, MEDIUM_FINE),
    ]
    for i, x in enumerate([f"-0.25 * {W}", "0mm", f"0.25 * {W}"], start=1):
        forms.append(box(f"handle_{i}", f"{x} - 15mm", f"{x} + 15mm", f"{D} + {GAP}",
                         f"{D} + 30mm", f"0.5 * {h}", f"0.5 * {h} + 150mm", FINE))
    sizes = [(2500, 1200, 1500, 800, 500), (3500, 1500, 1800, 1000, 600),
             (4500, 1800, 2100, 1200, 800)]
    return package(
        "air_handling_unit", "Ferro Air Handling Unit", "mechanical_equipment", "level",
        [length(base, "Width", "ferro.family.width", 3500, 2000, 6000),
         length(base, "Depth", "ferro.family.depth", 1500, 1000, 2400),
         length(base, "Height", "ferro.family.height", 1800, 1200, 2800),
         length(base, "Duct width", "ferro.mep.width", 1000, 400, 1600),
         length(base, "Duct height", "ferro.mep.height", 600, 300, 1000),
         length(base, "Pipe diameter", "ferro.mep.diameter", 50, 25, 100),
         length(base, "Drain diameter", "mechanical.drain_diameter", 32, 20, 50),
         offset()],
        forms,
        [duct_rect("supply_air", [x_duct, f"{D} / 2", h], "+z", "out", "supply_air"),
         duct_rect("return_air", [f"-({x_duct})", f"{D} / 2", h], "+z", "in", "return_air"),
         pipe("chilled_water_supply", [f"0.1 * {W}", D, f"0.3 * {h}"], "+y", "Pipe diameter",
              "in", "supply_hydronic"),
         pipe("chilled_water_return", [f"0.2 * {W}", D, f"0.3 * {h}"], "+y", "Pipe diameter",
              "out", "return_hydronic"),
         pipe("condensate", [f"0.3 * {W}", D, "200mm"], "+y", "Drain diameter",
              "out", "sanitary")],
        [{"name": f"{w} × {d} × {t}",
          "values": {"Depth": float(d), "Duct height": float(dh), "Duct width": float(dw_),
                     "Height": float(t), "Width": float(w)}}
         for w, d, t, dw_, dh in sizes],
    )


def recessed_panel_light():
    base = "ferro.mep.terminal.recessed_panel_light"
    h = "[Height]"
    forms = [
        box("body_coarse", L, R, f"-{D} / 2", f"{D} / 2", "-10mm", h, COARSE),
        box("trim", L, R, f"-{D} / 2", f"{D} / 2", "-10mm", f"-{GAP}", MEDIUM_FINE),
        box("housing", f"{L} + 10mm", f"{R} - 10mm", f"-{D} / 2 + 10mm", f"{D} / 2 - 10mm",
            "0mm", h, MEDIUM_FINE),
        box("lens", f"{L} + 30mm", f"{R} - 30mm", f"-{D} / 2 + 30mm", f"{D} / 2 - 30mm",
            "-14mm", "-11mm", FINE),
        box("driver", "-60mm", "60mm", "30mm", "80mm", f"{h} + {GAP}", f"{h} + 30mm", FINE),
    ]
    return package(
        "recessed_panel_light", "Ferro Recessed Panel Light", "lighting_fixtures", "work_plane",
        [length(base, "Width", "ferro.family.width", 600, 300, 1200),
         length(base, "Depth", "ferro.family.depth", 600, 300, 1200),
         length(base, "Height", "ferro.family.height", 80, 50, 150),
         offset()],
        forms,
        [electrical("power", ["0mm", "0mm", h], "lighting")],
        [{"name": f"{w} × {d}", "values": {"Depth": float(d), "Width": float(w)}}
         for w, d in [(600, 600), (1200, 300), (1200, 600)]],
    )


def panel_board():
    base = "ferro.mep.terminal.panel_board"
    z0 = "[Mounting height]"
    h = "[Height]"
    top = f"{z0} + {h}"
    forms = [
        box("body_coarse", L, R, "0mm", D, z0, top, COARSE),
        box("enclosure", L, R, "0mm", f"{D} - 11mm", z0, top, MEDIUM_FINE),
        box("door", f"{L} + 5mm", f"{R} - 5mm", f"{D} - 10mm", D, f"{z0} + 5mm", f"{top} - 5mm",
            MEDIUM_FINE),
        box("handle", f"{R} - 60mm", f"{R} - 40mm", f"{D} + {GAP}", f"{D} + 25mm",
            f"{z0} + 0.45 * {h}", f"{z0} + 0.55 * {h}", FINE),
    ]
    return package(
        "panel_board", "Ferro Panel Board", "electrical_equipment", "level",
        [length(base, "Width", "ferro.family.width", 600, 300, 1200),
         length(base, "Depth", "ferro.family.depth", 200, 100, 400),
         length(base, "Height", "ferro.family.height", 800, 400, 2000),
         length(base, "Mounting height", "family.mounting_height", 1200, 0, 2000, "instance"),
         offset()],
        forms,
        [electrical("power", ["0mm", f"{D} / 2", top], "power")],
        [{"name": f"{w} × {t} × {d}", "values": {"Depth": float(d), "Height": float(t), "Width": float(w)}}
         for w, t, d in [(400, 600, 150), (600, 800, 200), (800, 1200, 250)]],
    )


def package(name, label, category, host, params, forms, conns, types, standards=()):
    family = {
        "uid": uid(f"ferro.mep.terminal.{name}"),
        "name": label,
        "category": category,
        "kind": "model",
        "host": host,
        "version": VERSION,
        "parameters": params,
        "forms": forms,
    }
    if standards:
        family["standards"] = list(standards)
    family["mep"] = {"connectors": conns}
    return {
        "format": "ferro-family",
        "format_version": 1,
        "app_version": "0.1.0",
        "family": family,
        "types": types,
    }


FAMILIES = [
    ("mep/air_terminals", "supply_diffuser", supply_diffuser),
    ("mep/air_terminals", "return_grille", return_grille),
    ("mep/sprinklers", "pendent_sprinkler",
     lambda: sprinkler("pendent_sprinkler", "Ferro Pendent Sprinkler", -1)),
    ("mep/sprinklers", "upright_sprinkler",
     lambda: sprinkler("upright_sprinkler", "Ferro Upright Sprinkler", 1)),
    ("plumbing", "sink", sink),
    ("plumbing", "wc", wc),
    ("plumbing", "floor_drain", floor_drain),
    ("mep/mechanical_equipment", "fan_coil_unit", fan_coil_unit),
    ("mep/mechanical_equipment", "air_handling_unit", air_handling_unit),
    ("mep/lighting_fixtures", "recessed_panel_light", recessed_panel_light),
    ("mep/electrical_equipment", "panel_board", panel_board),
]


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for folder, name, make in FAMILIES:
        path = LIBRARY / folder / f"{name}.ffa"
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
        print("stale bundled terminals, fixtures and equipment (run scripts/gen_mep_terminals.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

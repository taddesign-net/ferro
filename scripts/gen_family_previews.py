#!/usr/bin/env python3
"""Write the preview PNG of every bundled library family (ADR 0013 §12).

Each family under library/ is loaded and placed by ferro-cli (on a wall, on
a box's top or side face, or at the origin, by its host) and exported as OBJ. The family
instance's mesh is then drawn here: an isometric view from the front right,
flat grey shading, crease and outline edges, a transparent background. The
PNG goes into the family file's `preview` key as a data URL.

    python3 scripts/gen_family_previews.py           # write the previews
    python3 scripts/gen_family_previews.py --check   # fail if one is stale

Headless and deterministic: no GPU and no window, the same pixels every run.
A preview whose pixels are unchanged is left as it is, so a different zlib
build never rewrites the files; a corrupt one counts as stale. ferro-cli is
built with cargo, or taken from --cli PATH; it reads library/ as the bundled
library (FERRO_LIBRARY), so families that are not compiled in load too.
"""

import base64
import json
import math
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIBRARY = ROOT / "library"
SIZE = 128
SUPER = 2
LIMIT = 64 * 1024
PREFIX = "data:image/png;base64,"
VIEW = (-1.0, 1.0, -0.8)
LIGHT = (-0.45, -0.75, 0.5)
CREASE_COS = math.cos(math.radians(30.0))
# Face-hosted families drawn hung on a wall face, not lying on a top face.
ON_WALL = {
    "standard/decor/arched_wall_mirror",
    "standard/decor/picture_frame",
    "standard/decor/round_wall_mirror",
    "standard/decor/wall_clock",
    "standard/decor/wall_mirror",
}


def norm(v):
    n = math.sqrt(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
    return (v[0] / n, v[1] / n, v[2] / n) if n > 0 else (0.0, 0.0, 0.0)


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def scene(library_id, family):
    """The ferro-cli script that places one instance of the family."""
    load = {"id": "f", "tool": "load_family", "args": {"library": library_id}}
    place = {"type": {"$ref": "f.result.types.0"}, "point": [0, 0, 0]}
    host = family.get("host", "level")
    steps = []
    if host == "wall":
        steps.append({"id": "h", "tool": "create_wall",
                      "args": {"start": [-5000, 0, 0], "end": [5000, 0, 0], "height": 4000}})
        place["host"] = {"element": {"$ref": "h.result.element"}}
    elif library_id in ON_WALL:
        # A wall box whose faces.2 looks to -y: local y is up, the front at the camera.
        steps.append({"id": "h", "tool": "create_box",
                      "args": {"origin": [-5000, 0, -5000], "width": 10000,
                               "depth": 200, "height": 10000}})
        steps.append({"id": "g", "tool": "get_element",
                      "args": {"element": {"$ref": "h.result.element"}}})
        place["host"] = {"element": {"$ref": "h.result.element"},
                         "face": {"$ref": "g.faces.2.face"}}
    elif host in ("face", "work_plane"):
        steps.append({"id": "h", "tool": "create_box",
                      "args": {"origin": [-5000, -5000, -200], "width": 10000,
                               "depth": 10000, "height": 200}})
        steps.append({"id": "g", "tool": "get_element",
                      "args": {"element": {"$ref": "h.result.element"}}})
        place["host"] = {"element": {"$ref": "h.result.element"},
                         "face": {"$ref": "g.faces.0.face"}}
        if host == "face":
            # Face-hosted decor faces +y like furniture: turn the front to the camera.
            place["rotation"] = 180  # degrees at the tool layer
    elif host == "level":
        # Level families face +y (their back goes on a wall): turn the front to the camera.
        place["rotation"] = 180  # degrees at the tool layer
    else:
        raise SystemExit(f"{library_id}: no preview scene for host {host!r}")
    steps += [load, {"tool": "place_family_instance", "args": place}]
    return steps


def instance_mesh(obj_text, category):
    """Triangles (Z-up, mm) of the OBJ object of the family instance."""
    verts, tris, take = [], [], False
    for line in obj_text.splitlines():
        if line.startswith("o "):
            take = line[2:].startswith(category + "_#")
        elif line.startswith("v "):
            x, y, z = (float(t) for t in line.split()[1:4])
            verts.append((x * 1000.0, -z * 1000.0, y * 1000.0))
        elif line.startswith("f ") and take:
            tris.append(tuple(int(t.split("/")[0]) - 1 for t in line.split()[1:4]))
    return [(verts[a], verts[b], verts[c]) for a, b, c in tris]


def edges(tris, view):
    """Crease and outline edges: one face, a sharp fold or a silhouette."""
    key = lambda p: (round(p[0], 3), round(p[1], 3), round(p[2], 3))
    faces = {}
    for t in tris:
        n = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])))
        for a, b in ((t[0], t[1]), (t[1], t[2]), (t[2], t[0])):
            ka, kb = key(a), key(b)
            e = (ka, kb) if ka <= kb else (kb, ka)
            faces.setdefault(e, (a, b, []))[2].append(n)
    out = []
    for a, b, ns in faces.values():
        if len(ns) != 2:
            out.append((a, b))
        elif dot(ns[0], ns[1]) < CREASE_COS:
            out.append((a, b))
        elif (dot(ns[0], view) < 0) != (dot(ns[1], view) < 0):
            out.append((a, b))
    return out


def render(tris):
    """Grey + alpha pixels (SIZE × SIZE, rows of 2 bytes per pixel)."""
    view = norm(VIEW)
    right = norm(cross(view, (0.0, 0.0, 1.0)))
    up = cross(right, view)
    light = norm(LIGHT)
    proj = lambda p: (dot(p, right), -dot(p, up), dot(p, view))
    pts = [proj(p) for t in tris for p in t]
    lo = [min(q[k] for q in pts) for k in range(2)]
    hi = [max(q[k] for q in pts) for k in range(2)]
    span = max(hi[0] - lo[0], hi[1] - lo[1])
    if span <= 1e-6:
        raise ValueError("empty geometry")
    n = SIZE * SUPER
    scale = n * 0.88 / span
    off = [(n - (hi[k] - lo[k]) * scale) / 2.0 for k in range(2)]
    screen = lambda p: (
        (proj(p)[0] - lo[0]) * scale + off[0],
        (proj(p)[1] - lo[1]) * scale + off[1],
        proj(p)[2],
    )
    depth = [math.inf] * (n * n)
    grey = [0] * (n * n)
    for t in tris:
        nrm = norm(cross(sub(t[1], t[0]), sub(t[2], t[0])))
        if dot(nrm, view) > 0:
            nrm = (-nrm[0], -nrm[1], -nrm[2])
        shade = int(round(150 + 95 * max(0.0, dot(nrm, light))))
        a, b, c = (screen(p) for p in t)
        area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
        if abs(area) < 1e-12:
            continue
        x0, x1 = max(0, int(min(a[0], b[0], c[0]))), min(n - 1, int(max(a[0], b[0], c[0])))
        y0, y1 = max(0, int(min(a[1], b[1], c[1]))), min(n - 1, int(max(a[1], b[1], c[1])))
        for y in range(y0, y1 + 1):
            py = y + 0.5
            for x in range(x0, x1 + 1):
                px = x + 0.5
                w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area
                w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area
                w2 = 1.0 - w0 - w1
                if w0 < 0 or w1 < 0 or w2 < 0:
                    continue
                z = w0 * a[2] + w1 * b[2] + w2 * c[2]
                i = y * n + x
                if z < depth[i]:
                    depth[i] = z
                    grey[i] = shade
    tol = span * 0.01
    for p, q in edges(tris, view):
        a, b = screen(p), screen(q)
        steps = max(1, int(math.ceil(max(abs(b[0] - a[0]), abs(b[1] - a[1])) * 2)))
        for s in range(steps + 1):
            u = s / steps
            x, y = a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u
            z = a[2] + (b[2] - a[2]) * u
            for dx, dy in ((0, 0), (1, 0), (0, 1), (1, 1)):
                xi, yi = int(x - 0.5) + dx, int(y - 0.5) + dy
                if 0 <= xi < n and 0 <= yi < n:
                    i = yi * n + xi
                    if z <= depth[i] + tol:
                        grey[i] = 70
                        depth[i] = min(depth[i], z)
    rows = []
    for y in range(SIZE):
        row = bytearray([0])
        for x in range(SIZE):
            g = a_sum = 0
            for sy in range(SUPER):
                for sx in range(SUPER):
                    i = (y * SUPER + sy) * n + x * SUPER + sx
                    if depth[i] < math.inf:
                        g += grey[i]
                        a_sum += 1
            alpha = a_sum * 255 // (SUPER * SUPER)
            row += bytes([g // a_sum if a_sum else 0, alpha])
        rows.append(bytes(row))
    return b"".join(rows)


def png(raw):
    """A grey + alpha PNG of SIZE × SIZE from filter-0 rows."""
    chunk = lambda kind, data: (struct.pack(">I", len(data)) + kind + data
                                + struct.pack(">I", zlib.crc32(kind + data)))
    ihdr = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 4, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr)
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def pixels(url):
    """The (width, height, raw rows) of a preview data URL, or None."""
    if not isinstance(url, str) or not url.startswith(PREFIX):
        return None
    try:
        data = base64.b64decode(url[len(PREFIX):], validate=True)
        if data[:8] != b"\x89PNG\r\n\x1a\n":
            return None
        pos, idat, size = 8, b"", None
        while pos < len(data):
            (length,) = struct.unpack(">I", data[pos:pos + 4])
            kind, body = data[pos + 4:pos + 8], data[pos + 8:pos + 8 + length]
            if kind == b"IHDR":
                size = struct.unpack(">II", body[:8])
            elif kind == b"IDAT":
                idat += body
            pos += 12 + length
        return size + (zlib.decompress(idat),) if size else None
    except (ValueError, struct.error, zlib.error):
        # A corrupt preview is stale, not a crash.
        return None


def ferro_cli(arg):
    """The ferro-cli executable: --cli, else built by cargo."""
    if arg:
        return arg
    subprocess.run(["cargo", "build", "--quiet", "-p", "ferro-cli"], cwd=ROOT, check=True)
    meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"],
                          cwd=ROOT, check=True, capture_output=True, text=True)
    exe = "ferro-cli.exe" if os.name == "nt" else "ferro-cli"
    return str(pathlib.Path(json.loads(meta.stdout)["target_directory"]) / "debug" / exe)


def preview(cli, path):
    """The raw pixels of the family file at `path`."""
    doc = json.loads(path.read_text(encoding="utf-8"))
    library_id = path.relative_to(LIBRARY).with_suffix("").as_posix()
    with tempfile.TemporaryDirectory() as tmp:
        script, obj = pathlib.Path(tmp) / "scene.json", pathlib.Path(tmp) / "scene.obj"
        script.write_text(json.dumps(scene(library_id, doc["family"])), encoding="utf-8")
        env = dict(os.environ, FERRO_LIBRARY=str(LIBRARY))
        run = subprocess.run([cli, "run", str(script), "--obj", str(obj)],
                             cwd=ROOT, capture_output=True, text=True, env=env)
        if run.returncode != 0 or not obj.exists():
            raise SystemExit(f"{library_id}: ferro-cli failed\n{run.stdout}{run.stderr}")
        tris = instance_mesh(obj.read_text(encoding="utf-8"), doc["family"]["category"])
    if not tris:
        raise SystemExit(f"{library_id}: the placed instance has no mesh")
    return doc, render(tris)


def main():
    args = sys.argv[1:]
    check = "--check" in args
    if "--cli" in args and args.index("--cli") + 1 >= len(args):
        raise SystemExit("--cli needs the path of a ferro-cli executable")
    cli = ferro_cli(args[args.index("--cli") + 1] if "--cli" in args else None)
    stale = []
    for path in sorted(LIBRARY.rglob("*.ffa")):
        doc, raw = preview(cli, path)
        name = str(path.relative_to(ROOT))
        if pixels(doc.get("preview")) == (SIZE, SIZE, raw):
            continue
        url = PREFIX + base64.b64encode(png(raw)).decode("ascii")
        if len(url) > LIMIT:
            raise SystemExit(f"{name}: preview is {len(url)} bytes, over {LIMIT}")
        if check:
            stale.append(name)
            continue
        doc["preview"] = url
        text = json.dumps(doc, indent=2, ensure_ascii=False) + "\n"
        path.write_bytes(text.encode("utf-8"))  # LF on every OS (.gitattributes)
        print(f"wrote {name} ({len(url)} bytes)")
    if stale:
        print("stale family previews (run scripts/gen_family_previews.py):")
        for s in stale:
            print("  " + s)
        sys.exit(1)


if __name__ == "__main__":
    main()

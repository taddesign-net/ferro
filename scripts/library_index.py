#!/usr/bin/env python3
"""Write library/index.json, the index of the bundled library (ADR 0013 §12).

    python3 scripts/library_index.py           # write library/index.json
    python3 scripts/library_index.py --check   # fail if it is stale

A pack is a folder library/<pack>/ with a pack.json (id, name, version,
licence, standards); its families are the .ffa files below it, hidden
entries skipped. library/templates/ holds family templates, not a pack.
Each family entry has the fields of ferro-io's LibraryFamily that do not
depend on a project: id (the `load_family` library id, the path without
`.ffa`), pack, uid, name, category, host, version, types with their key
sizes in mm (`ferro.family.width` / `ferro.family.height`, from the type's
value or the parameter default) and preview (the PNG data URL, if any).
Families are sorted by id and keys are sorted, so the output is the same on
every machine. A .ffa outside any pack, a file that is not JSON, a
pack.json without its keys, or a pack whose id is not its folder name is
an error (exit 1, one line each). Run it after a generator changes
library/; scripts/lint.py runs --check.
"""

import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIBRARY = ROOT / "library"
INDEX = LIBRARY / "index.json"
NOT_PACKS = {"templates"}
PACK_KEYS = ["id", "name", "version", "licence", "standards"]
SIZE_KEYS = [("width", "ferro.family.width"), ("height", "ferro.family.height")]


def visible(path, base):
    return not any(part.startswith(".") for part in path.relative_to(base).parts)


def key_size(family, values, key):
    """A length parameter's value of a type (or its default) in mm, if a number."""
    p = next((p for p in family.get("parameters", []) if p.get("key") == key), None)
    if p is None or p.get("data_type") != {"quantity": "length"}:
        return None
    v = values.get(p["name"], p.get("default"))
    return float(v) if isinstance(v, (int, float)) and not isinstance(v, bool) else None


def entry(pack, path):
    doc = json.loads(path.read_text(encoding="utf-8"))
    fam = doc["family"]
    types = []
    for t in doc.get("types", []):
        out = {"name": t["name"]}
        for field, key in SIZE_KEYS:
            size = key_size(fam, t.get("values", {}), key)
            if size is not None:
                out[field] = size
        types.append(out)
    e = {
        "id": path.relative_to(LIBRARY).with_suffix("").as_posix(),
        "pack": pack,
        "uid": fam["uid"],
        "name": fam["name"],
        "category": fam["category"],
        "host": fam["host"],
        "version": fam["version"],
        "types": types,
    }
    if doc.get("preview") is not None:
        e["preview"] = doc["preview"]
    return e


def build():
    """The index, and a list of problems."""
    problems, packs, families = [], [], []
    problems.extend(f"{f.relative_to(ROOT)}: not in a pack" for f in sorted(LIBRARY.glob("*.ffa")))
    for d in sorted(p for p in LIBRARY.iterdir() if p.is_dir() and visible(p, LIBRARY)):
        if d.name in NOT_PACKS:
            continue
        files = sorted(f for f in d.rglob("*.ffa") if visible(f, LIBRARY))
        meta = d / "pack.json"
        if not meta.exists():
            problems.extend(f"{f.relative_to(ROOT)}: not in a pack (no {meta.relative_to(ROOT)})" for f in files)
            continue
        try:
            pack = json.loads(meta.read_text(encoding="utf-8"))
        except ValueError as e:
            problems.append(f"{meta.relative_to(ROOT)}: not JSON ({e})")
            continue
        missing = [k for k in PACK_KEYS if k not in pack]
        if missing:
            problems.append(f"{meta.relative_to(ROOT)}: missing {', '.join(missing)}")
            continue
        if pack["id"] != d.name:
            problems.append(f"{meta.relative_to(ROOT)}: id {pack['id']!r} is not the folder name {d.name!r}")
            continue
        packs.append({k: pack[k] for k in PACK_KEYS})
        for f in files:
            try:
                families.append(entry(d.name, f))
            except (ValueError, KeyError, TypeError) as e:
                problems.append(f"{f.relative_to(ROOT)}: not a family package ({type(e).__name__}: {e})")
    families.sort(key=lambda e: e["id"])
    return {"packs": packs, "families": families}, problems


def main():
    check = "--check" in sys.argv[1:]
    index, problems = build()
    if problems:
        print("library index problems:")
        for p in problems:
            print("  " + p)
        sys.exit(1)
    text = json.dumps(index, indent=2, ensure_ascii=False, sort_keys=True) + "\n"
    if check:
        if not INDEX.exists() or INDEX.read_text(encoding="utf-8") != text:
            print("library/index.json is out of date (run scripts/library_index.py)")
            sys.exit(1)
        return
    with open(INDEX, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)


if __name__ == "__main__":
    main()

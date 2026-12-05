#!/usr/bin/env python3
"""Structural lints for Ferro (part of scripts/ferro-check, run in CI).

1. glossary  — public type names may not use a word the glossary forbids
               (docs/foundation/05-naming-conventions.md, "Don't use") or
               the banned suffixes (Manager, Utils, Helper, Entity, Object).
2. layers    — inside ferro-core a layer imports only layers below it:
               math → geom → topo → algo → model → ops (D-19).
3. deps      — ferro-core dependencies are an allow-list; a new one needs an ADR.
4. tasks     — docs/tasks/TREE.md: markers valid, claimed / done items have an
               owner, a done parent has only done children, ids are unique.
5. api       — docs/api/TREE.md is up to date (scripts/api_tree.py --check).
6. python    — python/ferro/_tools.py matches python/ferro/tools.json
               (scripts/gen_python.py --check, ADR 0005).
6b. library  — library/index.json is up to date
               (scripts/library_index.py --check, ADR 0013 §12).
6c. families — every .ffa under library/standard/ is one a scripts/gen_*.py
               generator lists (FAMILIES, or SETS × PARTS), or a hand-written
               family in HAND_WRITTEN_FAMILIES; a stray file is named.
7. secrets   — no private keys or payment secrets in tracked files (ADR 0010:
               service code and keys live only in the closed repository).

Exit code 1 and one line per problem when something is wrong.
"""

import importlib.util
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CORE = os.path.join(ROOT, "crates", "ferro-core")
LAYERS = ["math", "geom", "topo", "algo", "model", "ops"]
CORE_DEPS = {"serde", "serde_json", "robust", "earcutr", "imbl"}
BANNED_PARTS = ["Manager", "Utils", "Util", "Helper", "Entity", "Object"]

problems = []


def rel(p):
    return os.path.relpath(p, ROOT)


def rust_files(base):
    for d, _, files in os.walk(base):
        if "target" in d.split(os.sep):
            continue
        for f in files:
            if f.endswith(".rs"):
                yield os.path.join(d, f)


def glossary_banned():
    path = os.path.join(ROOT, "docs", "foundation", "05-naming-conventions.md")
    banned = set()
    with open(path, encoding="utf-8") as f:
        for line in f:
            cells = [c.strip() for c in line.strip().strip("|").split("|")]
            if len(cells) != 3 or cells[0] in ("Use", "---"):
                continue
            for word in cells[2].split(","):
                # "Floor (as a datum)": banned only in that sense, not checkable.
                if "(" in word:
                    continue
                w = word.strip().strip("`")
                # Multi-word phrases become PascalCase identifiers.
                ident = "".join(p[:1].upper() + p[1:] for p in w.split())
                if ident and ident.isidentifier():
                    banned.add(ident)
    return banned


def check_glossary():
    banned = glossary_banned()
    decl = re.compile(r"^\s*pub(?:\([^)]*\))?\s+(?:struct|enum|trait|type)\s+([A-Za-z_]\w*)")
    for path in rust_files(os.path.join(ROOT, "crates")):
        with open(path, encoding="utf-8") as f:
            for n, line in enumerate(f, 1):
                m = decl.match(line)
                if not m:
                    continue
                name = m.group(1)
                if name in banned:
                    problems.append(f"{rel(path)}:{n}: glossary forbids the name `{name}`")
                for part in BANNED_PARTS:
                    if re.search(rf"(^|[a-z]){part}($|[A-Z])", name):
                        problems.append(f"{rel(path)}:{n}: `{name}` uses banned word `{part}`")


def check_layers():
    src = os.path.join(CORE, "src")
    use = re.compile(r"\bcrate::(math|geom|topo|algo|model|ops)\b")
    for path in rust_files(src):
        parts = os.path.relpath(path, src).split(os.sep)
        if parts[0] not in LAYERS:
            continue
        own = LAYERS.index(parts[0])
        with open(path, encoding="utf-8") as f:
            for n, line in enumerate(f, 1):
                if line.lstrip().startswith("//"):
                    continue
                for m in use.finditer(line):
                    if LAYERS.index(m.group(1)) > own:
                        problems.append(
                            f"{rel(path)}:{n}: layer `{parts[0]}` imports `{m.group(1)}` (above it)"
                        )


def check_deps():
    path = os.path.join(CORE, "Cargo.toml")
    section = None
    with open(path, encoding="utf-8") as f:
        for line in f:
            s = line.strip()
            if s.startswith("["):
                section = s
                continue
            if section == "[dependencies]" and "=" in s and not s.startswith("#"):
                name = s.split("=")[0].strip().split(".")[0]
                if name not in CORE_DEPS:
                    problems.append(
                        f"crates/ferro-core/Cargo.toml: new dependency `{name}` needs an ADR (allow-list in scripts/lint.py)"
                    )


def check_tasks():
    path = os.path.join(ROOT, "docs", "tasks", "TREE.md")
    item = re.compile(r"^(\s*)- \[(.)\]\s+(.*)$")
    ident = re.compile(r"\b(M\d+(?:-\d+(?:\.\d+)*)?)\b")
    nodes = []
    seen = {}
    with open(path, encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            m = item.match(line)
            if not m:
                continue
            indent, mark, text = len(m.group(1)), m.group(2), m.group(3)
            if mark not in " ~x":
                problems.append(f"docs/tasks/TREE.md:{n}: unknown marker [{mark}]")
            if mark in "~x" and "@" not in text:
                problems.append(f"docs/tasks/TREE.md:{n}: claimed / done item has no @owner")
            i = ident.search(text.replace("*", ""))
            if i:
                key = i.group(1)
                if key in seen:
                    problems.append(f"docs/tasks/TREE.md:{n}: id {key} also on line {seen[key]}")
                seen[key] = n
            nodes.append((n, indent, mark))
    for k, (n, indent, mark) in enumerate(nodes):
        if mark != "x":
            continue
        for n2, indent2, mark2 in nodes[k + 1:]:
            if indent2 <= indent:
                break
            if mark2 != "x":
                problems.append(f"docs/tasks/TREE.md:{n}: done but child on line {n2} is not")
                break


def check_api():
    r = subprocess.run([sys.executable, os.path.join(ROOT, "scripts", "api_tree.py"), "--check"],
                       capture_output=True, text=True)
    if r.returncode != 0:
        problems.append(r.stdout.strip() or "docs/api/TREE.md is out of date")


def check_python():
    r = subprocess.run([sys.executable, os.path.join(ROOT, "scripts", "gen_python.py"), "--check"],
                       capture_output=True, text=True)
    if r.returncode != 0:
        problems.append(r.stdout.strip() or "python/ferro/_tools.py is out of date")


def check_library_index():
    r = subprocess.run([sys.executable, os.path.join(ROOT, "scripts", "library_index.py"), "--check"],
                       capture_output=True, text=True)
    if r.returncode != 0:
        problems.append(r.stdout.strip() or "library/index.json is out of date")


STANDARD = os.path.join(ROOT, "library", "standard")
# Bundled families written by hand (no generator), relative to library/standard.
HAND_WRITTEN_FAMILIES = {"doors/basic_door.ffa", "windows/basic_window.ffa"}


def generator_outputs(scripts, standard):
    """The .ffa files (relative to `standard`) that the scripts/gen_*.py
    generators writing into `standard` list, and the problems met reading
    them."""
    standard = os.path.realpath(standard)
    out, errs = set(), []
    sys.path.insert(0, scripts)
    sys.dont_write_bytecode = True
    try:
        for name in sorted(os.listdir(scripts)):
            if not (name.startswith("gen_") and name.endswith(".py")):
                continue
            path = os.path.join(scripts, name)
            with open(path, encoding="utf-8") as f:
                text = f.read()
            if "FAMILIES" not in text and "PARTS" not in text:
                continue
            try:
                spec = importlib.util.spec_from_file_location(f"_lint_{name[:-3]}", path)
                mod = importlib.util.module_from_spec(spec)
                spec.loader.exec_module(mod)
            except (Exception, SystemExit) as e:  # a problem, not a crash
                errs.append(f"{rel(path)}: cannot import ({e})")
                continue
            base = getattr(mod, "LIBRARY", None) or getattr(mod, "OUT", None)
            if base is None:
                continue
            base = os.path.realpath(str(base))
            if os.path.commonpath([base, standard]) != standard:
                continue
            files = []
            if hasattr(mod, "SETS") and hasattr(mod, "PARTS"):
                files += [os.path.join(s, f"{p}.ffa") for s in mod.SETS for p in mod.PARTS]
            for entry in getattr(mod, "FAMILIES", []):
                if isinstance(entry, tuple) and len(entry) == 3:
                    files.append(os.path.join(entry[0], f"{entry[1]}.ffa"))
                elif isinstance(entry, tuple) and len(entry) == 2:
                    files.append(f"{entry[0]}.ffa")
                else:
                    errs.append(f"{rel(path)}: FAMILIES entry {entry!r} is not (folder, name, make) or (name, make)")
            for f in files:
                out.add(os.path.relpath(os.path.join(base, f), standard).replace(os.sep, "/"))
    finally:
        sys.path.remove(scripts)
    return out, errs


def stray_families(scripts, standard, hand_written):
    """One problem line per .ffa under `standard` that no generator lists and
    that is not hand-written, and per hand-written entry that is missing or
    generated after all."""
    listed, errs = generator_outputs(scripts, standard)
    found = set()
    for d, dirs, files in os.walk(standard):
        dirs[:] = sorted(x for x in dirs if not x.startswith("."))
        for f in files:
            if f.endswith(".ffa") and not f.startswith("."):
                found.add(os.path.relpath(os.path.join(d, f), standard).replace(os.sep, "/"))
    shown = rel(standard)
    for f in sorted(found - listed - hand_written):
        errs.append(f"{shown}/{f}: no scripts/gen_*.py lists this family; add it to a generator "
                    "or remove it (hand-written families: HAND_WRITTEN_FAMILIES in scripts/lint.py)")
    for f in sorted(hand_written - found):
        errs.append(f"{shown}/{f}: listed in HAND_WRITTEN_FAMILIES but missing")
    for f in sorted(hand_written & listed):
        errs.append(f"{shown}/{f}: listed in HAND_WRITTEN_FAMILIES but a generator writes it")
    return errs


def check_stray_families():
    problems.extend(stray_families(os.path.join(ROOT, "scripts"), STANDARD, HAND_WRITTEN_FAMILIES))


SECRET_PATTERNS = [
    (re.compile(r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |ENCRYPTED )?PRIVATE KEY-----"), "a private key"),
    (re.compile(r"(?i)vnp_?hash_?secret[\"']?\s*[:=]\s*[\"'][A-Za-z0-9]{16,}[\"']"), "a VNPay hash secret"),
    (re.compile(r"(?i)(?:secret|private)_?key[\"']?\s*[:=]\s*[\"'][A-Za-z0-9+/=_-]{32,}[\"']"), "a secret key"),
]


def check_secrets():
    r = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, text=True)
    if r.returncode != 0:
        return
    for rel in r.stdout.split("\0"):
        if not rel or rel.startswith(("target", "spikes/")) or rel.endswith((".png", ".fro", ".zip")):
            continue
        try:
            with open(os.path.join(ROOT, rel), encoding="utf-8") as f:
                text = f.read()
        except (OSError, UnicodeDecodeError):
            continue
        for pat, what in SECRET_PATTERNS:
            m = pat.search(text)
            if m:
                line = text.count("\n", 0, m.start()) + 1
                problems.append(f"{rel}:{line}: looks like {what}; secrets never go in this repository (ADR 0010)")


def main():
    check_glossary()
    check_layers()
    check_deps()
    check_tasks()
    check_api()
    check_python()
    check_library_index()
    check_stray_families()
    check_secrets()
    for p in problems:
        print(p)
    if problems:
        print(f"lint: {len(problems)} problem(s)")
        return 1
    print("lint: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())

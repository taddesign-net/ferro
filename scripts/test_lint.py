"""Tests for scripts/lint.py: stray families under library/standard."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import lint  # noqa: E402

FOLDERS = """import pathlib
OUT = pathlib.Path({standard!r}) / "mep"
FAMILIES = [("pipe_accessories", "ball_valve", None), ("duct_accessories", "damper", None)]
"""
FLAT = """import pathlib
OUT = pathlib.Path({standard!r}) / "furniture"
FAMILIES = [("bed", None)]
"""
SETS = """import pathlib
OUT = pathlib.Path({standard!r}) / "mep"
SETS = {{"pipe": 1}}
PARTS = ["elbow", "cap"]
"""
ELSEWHERE = """import pathlib
OUT = pathlib.Path({standard!r}).parent / "vn"
FAMILIES = [("doors", "vn_door", None)]
"""
LISTED = [
    "mep/pipe_accessories/ball_valve.ffa",
    "mep/duct_accessories/damper.ffa",
    "furniture/bed.ffa",
    "mep/pipe/elbow.ffa",
    "mep/pipe/cap.ffa",
    "doors/basic_door.ffa",
]


class StrayFamilies(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = self.tmp.name
        self.scripts = os.path.join(root, "scripts")
        self.standard = os.path.join(root, "library", "standard")
        os.makedirs(self.scripts)
        for name, text in [("gen_folders", FOLDERS), ("gen_flat", FLAT), ("gen_sets", SETS),
                           ("gen_elsewhere", ELSEWHERE)]:
            self.script(name, text.format(standard=self.standard))
        self.script("gen_python", "raise SystemExit('never imported: no family list')\n")
        for f in LISTED:
            self.ffa(f)

    def tearDown(self):
        self.tmp.cleanup()

    def script(self, name, text):
        with open(os.path.join(self.scripts, f"{name}.py"), "w", encoding="utf-8") as f:
            f.write(text)

    def ffa(self, path):
        full = os.path.join(self.standard, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write("{}\n")

    def problems(self, hand_written=frozenset({"doors/basic_door.ffa"})):
        return lint.stray_families(self.scripts, self.standard, set(hand_written))

    def test_every_listed_or_hand_written_file_passes(self):
        self.assertEqual(self.problems(), [])

    def test_a_stray_file_is_named(self):
        self.ffa("mep/stray_valve.ffa")
        # Written by a generator whose output is outside library/standard.
        self.ffa("doors/vn_door.ffa")
        p = self.problems()
        self.assertEqual(len(p), 2, p)
        self.assertTrue(p[0].endswith("standard/doors/vn_door.ffa: no scripts/gen_*.py lists this family; "
                                      "add it to a generator or remove it (hand-written families: "
                                      "HAND_WRITTEN_FAMILIES in scripts/lint.py)"), p)
        self.assertIn("standard/mep/stray_valve.ffa: no scripts/gen_*.py", p[1])

    def test_hidden_files_and_other_extensions_are_skipped(self):
        self.ffa("mep/.stray.ffa")
        self.ffa(".cache/stray.ffa")
        self.ffa("mep/notes.json")
        self.assertEqual(self.problems(), [])

    def test_the_hand_written_list_stays_true(self):
        p = self.problems({"doors/basic_door.ffa", "doors/gone.ffa", "furniture/bed.ffa"})
        self.assertEqual(len(p), 2, p)
        self.assertIn("doors/gone.ffa: listed in HAND_WRITTEN_FAMILIES but missing", p[0])
        self.assertIn("furniture/bed.ffa: listed in HAND_WRITTEN_FAMILIES but a generator writes it", p[1])
        # Not hand-written any more: the hand-written door is a stray.
        p = self.problems(set())
        self.assertEqual(len(p), 1, p)
        self.assertIn("doors/basic_door.ffa: no scripts/gen_*.py", p[0])

    def test_a_broken_generator_is_a_problem_not_a_crash(self):
        self.script("gen_broken", "FAMILIES = [\n")
        self.script("gen_exits", "import sys\nFAMILIES = []\nsys.exit(3)\n")
        self.script("gen_odd", "import pathlib\nOUT = pathlib.Path({!r})\nFAMILIES = ['bed']\n"
                    .format(self.standard))
        p = self.problems()
        self.assertEqual(len(p), 3, p)
        self.assertIn("gen_broken.py: cannot import", p[0])
        self.assertIn("gen_exits.py: cannot import (3)", p[1])
        self.assertIn("gen_odd.py: FAMILIES entry 'bed' is not (folder, name, make) or (name, make)", p[2])

    def test_the_repository_library_is_clean(self):
        root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
        self.assertEqual(lint.stray_families(os.path.join(root, "scripts"), lint.STANDARD,
                                             lint.HAND_WRITTEN_FAMILIES), [])


if __name__ == "__main__":
    unittest.main()

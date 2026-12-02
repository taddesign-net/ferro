"""Tests for the generated tool functions (``scripts/gen_python.py``): a
schema default becomes the Python default and is always sent.

Run: python3 -m unittest discover -s python/tests
"""

import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))

from ferro import _tools  # noqa: E402


class DefaultsTest(unittest.TestCase):
    def test_push_pull_face_sends_new_start_face(self):
        with mock.patch.object(_tools, "_call", return_value={}) as call:
            _tools.push_pull_face(element=1, face=2, distance="50cm")
            _tools.push_pull_face(element=1, face=2, distance=10, new_start_face=True)
        self.assertEqual(call.call_args_list[0].args, (
            "push_pull_face", {"element": 1, "face": 2, "distance": "50cm", "new_start_face": False}))
        self.assertTrue(call.call_args_list[1].args[1]["new_start_face"])


if __name__ == "__main__":
    unittest.main()

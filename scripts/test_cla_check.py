"""Tests for scripts/cla_check.py."""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import cla_check  # noqa: E402

CLA = "text\n\n## Exempt (maintainers)\n\n- ktsdatpham\n"
LINE = cla_check.LINE


class ClaCheck(unittest.TestCase):
    def test_exempt_maintainer(self):
        self.assertTrue(cla_check.ok("ktsdatpham", "", CLA))
        self.assertTrue(cla_check.ok("KtsDatPham", "", CLA))

    def test_signed_with_own_login(self):
        self.assertTrue(cla_check.ok("student-1", f"{LINE} - student-1", CLA))
        self.assertTrue(cla_check.ok("student-1", f"x\n{LINE} — @Student-1\ny", CLA))

    def test_placeholder_or_other_login_fails(self):
        self.assertFalse(cla_check.ok("student-1", f"{LINE} - <your GitHub login>", CLA))
        self.assertFalse(cla_check.ok("student-1", f"{LINE} - student-2", CLA))
        self.assertFalse(cla_check.ok("student-1", LINE, CLA))
        self.assertFalse(cla_check.ok("student-1", "", CLA))

    def test_line_inside_html_comment_fails(self):
        self.assertFalse(cla_check.ok("student-1", f"<!-- {LINE} - student-1 -->", CLA))

    def test_bot_needs_a_human_login(self):
        self.assertTrue(cla_check.ok("ferro-agent[bot]", f"{LINE} - student-1", CLA))
        self.assertFalse(cla_check.ok("ferro-agent[bot]", f"{LINE} - <your GitHub login>", CLA))


if __name__ == "__main__":
    unittest.main()

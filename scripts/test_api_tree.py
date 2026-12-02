"""Tests for scripts/api_tree.py."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import api_tree  # noqa: E402

SRC = """//! A module.

#[cfg(test)]
fn log() -> u32 {
    1
}

#[cfg(test)]
use std::fmt;

/// Kept after a test-only fn.
pub fn record() {}

#[cfg(test)]
mod tests {
    pub fn hidden() {}
}
"""


class ScanFile(unittest.TestCase):
    def test_cfg_test_skips_only_the_next_item(self):
        with tempfile.NamedTemporaryFile("w", suffix=".rs", delete=False) as f:
            f.write(SRC)
        try:
            _, items = api_tree.scan_file(f.name)
        finally:
            os.unlink(f.name)
        self.assertEqual([i[1] for i in items], ["record"])


if __name__ == "__main__":
    unittest.main()

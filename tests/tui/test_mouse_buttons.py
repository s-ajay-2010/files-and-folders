"""The mouse's back and forward buttons."""

import os
import unittest

from tests.helpers import TempDirTest, make_tree
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte


@needs_pyte
class SideButtonTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("top"))                # docs/, src/ (src/util/), README.md
        self.write("top/notes.txt", "x")

    def fx(self):
        return FX(self.path("top"), config=VIM_CONFIG, home=self.path(".home"))

    def test_forward_under_pointer_then_back(self):
        with self.fx() as fx:
            fx.forward(4, 2)                       # row 2 is src/
            self.assertTrue(fx.wait_line(0, "/top/src"))
            fx.back()
            self.assertTrue(fx.wait_line(0, "/top"))
            self.assertNotIn("/src", fx.line(0))
            self.assertIn("2/", fx.line(fx.rows - 2))   # src/ selected again
            fx.forward(60, 10)                     # pointer over the preview: the selected folder
            self.assertTrue(fx.wait_line(0, "/top/src"))

    def test_forward_on_a_file_does_nothing(self):
        with self.fx() as fx:
            fx.press("G")                          # select a file
            fx.forward(4, 4)                       # pointer on a file row too
            fx.expect("Nothing to go into here")
            self.assertTrue(fx.line(0).rstrip().endswith("/top"))

    def test_back_leaves_tabs_reader_and_popups(self):
        with self.fx() as fx:
            fx.press("<tab>")
            fx.expect("Keymap: vim")
            fx.back()
            fx.expect("docs/")                     # Help -> Files
            fx.press("/").type("notes").press("<enter>", "v")
            fx.expect("notes.txt")
            fx.back()
            fx.expect("Files")                     # the reader closed
            fx.press("c", "T")
            fx.expect("themes")
            fx.back()
            self.assertNotIn("themes", fx.text())  # the popup was cancelled
            self.assertTrue(fx.alive())

    def test_clicks_still_work(self):
        with self.fx() as fx:
            fx.click(4, 2)
            fx.expect("util/")                     # preview of src/
            fx.click(4, 2, double=True)
            self.assertTrue(fx.wait_line(0, "/top/src"))


if __name__ == "__main__":
    unittest.main()

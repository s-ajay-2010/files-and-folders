"""The animated hover highlight in the file list."""

import os
import time
import unittest

from tests.helpers import TempDirTest, make_tree, simple_pdf
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte

GRUVBOX = VIM_CONFIG + "theme = gruvbox\n"   # hover: background 237 (3a3a3a), bar 214 (ffaf00)


@needs_pyte
class HoverTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)
        for i in range(5):
            self.write(f"f{i}.txt", "x")

    def fx(self, extra=""):
        return FX(self.tmp, config=GRUVBOX + extra, home=self.path(".home"))

    def test_bar_grows_and_row_highlights(self):
        with self.fx() as fx:
            fx.move(10, 4, wait=0.01)            # 4th row (f0.txt), not the cursor row
            first = fx.cell(4, 0).data
            fx.pump(0.3)
            self.assertIn(first, "▏▎")          # starts small...
            self.assertEqual(fx.cell(4, 0).data, "▌")   # ...ends full
            self.assertEqual(fx.cell(4, 0).fg, "ffaf00")
            self.assertEqual(fx.cell(4, 5).bg, "3a3a3a")   # the row's hover background
            self.assertEqual(fx.cell(1, 0).data, " ")       # the cursor row is untouched
            self.assertIn("1/", fx.line(fx.rows - 2))       # hover doesn't move the selection

    def test_leaving_animates_out(self):
        with self.fx() as fx:
            fx.move(10, 4, wait=0.3)
            fx.move(10, 6, wait=0.01)
            fx.pump(0.4)
            self.assertEqual(fx.cell(4, 0).data, " ")       # old row: bar gone
            self.assertNotEqual(fx.cell(4, 5).bg, "3a3a3a")  # and its background
            self.assertEqual(fx.cell(6, 0).data, "▌")
            fx.move(60, 4, wait=0.4)                         # over the preview: no hover
            self.assertEqual(fx.cell(6, 0).data, " ")

    def test_hover_selects(self):
        with self.fx("hover_selects = yes\n") as fx:
            fx.move(10, 5, wait=0.5)
            self.assertIn("5/", fx.line(fx.rows - 2))

    def test_motion_does_not_close_viewers(self):
        simple_pdf(self.path("doc.pdf"), "Greetings")
        with self.fx() as fx:
            fx.press("/").type("doc.pdf").press("<enter>", "<enter>")
            fx.expect("page 1/1")
            fx.move(10, 5).move(20, 8)
            self.assertIn("page 1/1", fx.text())            # still in the PDF viewer
            fx.press("q")

    def test_motion_paused_for_editor(self):
        with self.fx() as fx:
            fx.raw = b""
            fx.press("G", "e")                               # EDITOR=true returns at once
            fx.pump(0.5)
            off, on = fx.raw.find(b"\x1b[?1003l"), fx.raw.rfind(b"\x1b[?1003h")
            self.assertGreaterEqual(off, 0)
            self.assertGreater(on, off)                       # back on afterwards


if __name__ == "__main__":
    unittest.main()

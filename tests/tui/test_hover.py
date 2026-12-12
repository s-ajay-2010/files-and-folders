"""The animated hover highlight: the file list, tabs, Settings, Help, popups, the finder."""

import os
import time
import unittest

from tests.helpers import TempDirTest, make_png, make_tree, simple_pdf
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


    # ---------- the rest of the UI ----------
    def bar_and_background(self, fx, y, x_bar, x_text):
        fx.pump(0.3)
        return fx.cell(y, x_bar).data, fx.cell(y, x_bar).fg, fx.cell(y, x_text).bg

    def test_tabs(self):
        with self.fx() as fx:
            line = fx.line(0)
            x = line.index("Help")
            fx.move(x + 1, 0, wait=0.01)
            self.assertEqual(self.bar_and_background(fx, 0, x - 1, x + 1), ("▌", "ffaf00", "3a3a3a"))
            fx.move(x + 1, 10, wait=0.4)                     # away again: the tab goes back
            self.assertEqual(fx.line(0)[x - 1], " ")

    def find(self, fx, text):
        for y, line in enumerate(fx.lines()):
            if text in line:
                return y, line.index(text)
        self.fail(f"{text!r} not on screen")

    def test_settings_rows(self):
        with self.fx() as fx:
            fx.press(",")
            y, x = self.find(fx, "Delete moves to trash")
            fx.move(x + 3, y, wait=0.01)
            self.assertEqual(self.bar_and_background(fx, y, 2, x + 3), ("▌", "ffaf00", "3a3a3a"))
            fx.move(x + 3, y + 1, wait=0.4)
            self.assertNotEqual(fx.cell(y, x + 3).bg, "3a3a3a")  # moved on: old row back to normal

    def test_help_rows(self):
        with self.fx() as fx:
            fx.press("?")
            y, x = self.find(fx, "Move up")
            fx.move(x + 2, y, wait=0.01)
            self.assertEqual(self.bar_and_background(fx, y, 2, x + 2), ("▌", "ffaf00", "3a3a3a"))

    def test_popup_items(self):
        with self.fx() as fx:
            fx.press("S")
            y, x = self.find(fx, "Size (largest first)")
            fx.move(x + 2, y, wait=0.01)
            # the box's first column holds the bar; "  " (room for ●) comes before the label
            self.assertEqual(self.bar_and_background(fx, y, x - 3, x + 2), ("▌", "ffaf00", "3a3a3a"))
            fx.press("<esc>")
            self.assertNotIn("sort by", fx.text())

    def test_sort_label(self):
        with self.fx() as fx:
            y, x = self.find(fx, "sort:name")
            fx.move(x + 2, y, wait=0.01)
            fx.pump(0.3)
            self.assertEqual(fx.cell(y, x - 1).data, "▌")

    def test_finder_results(self):
        with self.fx() as fx:
            fx.press("<ctrl-p>")
            fx.type("f")  # f3.txt is listed, but not first (the selected result)
            fx.expect("f0.txt")
            y, x = self.find(fx, "f3.txt")
            fx.move(x + 1, y, wait=0.01)
            self.assertEqual(self.bar_and_background(fx, y, x - 1, x + 1), ("▌", "ffaf00", "3a3a3a"))
            fx.click(x + 1, y, double=True)
            self.assertIn("f3.txt", fx.line(fx.rows - 1) + fx.text())  # opened: back in Files

    def test_popup_hover_does_not_flicker(self):
        """Hovering in a popup repaints only the popup: the screen behind it
        (and a picture there) is not sent again for every animation frame."""
        make_png(self.path("a.png"), 64, 48, (200, 30, 40))
        cfg = "[options]\nkeymap = vim\ntheme = gruvbox\nimage_renderer = sixel\n"
        with FX(self.tmp, config=cfg, home=self.path(".home")) as fx:
            fx.press("/").type("a.png").press("<enter>")
            fx.pump(1.0)
            self.assertIn(b"\x1bP", fx.raw)          # the picture is up
            fx.press("S")
            y, x = self.find(fx, "Size (largest first)")
            fx.raw = b""
            for k in range(6):
                fx.move(x + 2, y + k % 3, wait=0.2)
            self.assertNotIn(b"\x1bP", fx.raw)       # not re-sent while hovering
            self.assertLess(len(fx.raw), 10_000)     # just the popup's rows
            fx.raw = b""
            fx.press("<esc>", wait=0.6)
            self.assertIn(b"\x1bP", fx.raw)          # back once the popup closes


if __name__ == "__main__":
    unittest.main()

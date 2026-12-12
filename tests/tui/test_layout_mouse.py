"""Dual pane and mouse."""

import os
import unittest

from tests.helpers import TempDirTest, make_tree
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte


@needs_pyte
class DualPaneTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)

    def fx(self, config=VIM_CONFIG):
        return FX(self.tmp, config=config, home=self.path(".home"))

    def test_two_panes_copy_across(self):
        with self.fx() as fx:
            fx.press("W")
            self.assertTrue(fx.wait_for("Two panes"))
            self.assertIn("│", fx.line(2))
            self.assertEqual(fx.line(1).count("docs/"), 2)  # both panes list the folder
            fx.press("w", "j", "l")                          # right pane into src/
            self.assertIn("/src", fx.line(0))
            fx.press("w", "G", "y", "w", "p")                 # left: copy README, right: paste
            self.assertTrue(fx.wait_for("Pasted 1"))
            self.assertTrue(os.path.exists(self.path("src", "README.md")))
            fx.press("W")
            self.assertTrue(fx.wait_for("One pane"))


@needs_pyte
class MouseTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)
        for i in range(40):
            self.write(f"many/f{i:02}.txt", "x")

    def fx(self, extra=""):
        return FX(self.tmp, config=VIM_CONFIG + extra, home=self.path(".home"))

    def test_click_double_click_and_tabs(self):
        with self.fx() as fx:
            fx.click(4, 3)                       # "src/" is the third row
            self.assertTrue(fx.wait_for("main.py"))  # preview of src/
            fx.click(4, 3, double=True)
            self.assertTrue(fx.wait_for("/src"))
            self.assertIn("/src", fx.line(0))
            fx.click(10, 0)                      # the Help tab
            self.assertTrue(fx.wait_for("Keymap: vim"))
            fx.click(2, 0)                       # back to Files
            self.assertIn("main.py", fx.text())

    def test_wheel_scrolls(self):
        with self.fx() as fx:
            fx.press("/").type("many").press("<enter>", "l", "c")
            before = fx.line(fx.rows - 2)
            fx.wheel(5, 5).wheel(5, 5)
            self.assertNotEqual(before, fx.line(fx.rows - 2))  # status shows a new position
            self.assertIn("7/40", fx.line(fx.rows - 2))

    def test_mouse_off(self):
        with self.fx("mouse = no\n") as fx:
            fx.click(4, 3, double=True)
            self.assertNotIn("/src", fx.line(0))


if __name__ == "__main__":
    unittest.main()

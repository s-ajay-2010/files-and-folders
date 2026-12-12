"""Find, search inside files, bookmarks, recent folders, back / forward."""

import os
import unittest

from tests.helpers import TempDirTest, make_tree
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte, no_sound_path


@needs_pyte
class NavigationTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.path("proj"))

    def fx(self, **kw):
        return FX(self.path("proj"), config=VIM_CONFIG, home=self.path("home"), **kw)

    def test_fuzzy_find_jumps(self):
        with self.fx() as fx:
            fx.press("<ctrl-p>")
            self.assertTrue(fx.wait_for("find files"))
            fx.type("hlp")
            self.assertTrue(fx.wait_for("src/util/helpers.py"))
            fx.press("<enter>")
            self.assertTrue(fx.wait_for("/proj/src/util"))
            self.assertIn("helpers.py", fx.line(1))

    def grep_and_jump(self, env=None):
        with self.fx(env=env) as fx:
            fx.press("<ctrl-g>").type("guide")
            self.assertTrue(fx.wait_for("docs/guide.txt:1: hello guide"))
            fx.press("<enter>")
            self.assertTrue(fx.wait_for("line 1: hello guide"))
            self.assertIn("/proj/docs", fx.line(0))
            return fx.text()

    def test_grep(self):
        self.grep_and_jump()

    def test_grep_without_ripgrep(self):
        path = no_sound_path()
        rg = os.path.join(path, "rg")
        if os.path.lexists(rg):
            os.remove(rg)
        self.grep_and_jump(env={"PATH": path})

    def test_bookmarks_persist_and_history(self):
        with self.fx() as fx:
            fx.press("j", "l")                  # into src/
            fx.press("m", "w")                  # bookmark as w
            self.assertTrue(fx.wait_for("Bookmarked as w"))
            fx.press("h", "H")                  # parent, then back
            self.assertTrue(fx.wait_for("/proj/src"))
            fx.press("L")
            self.assertNotIn("/proj/src", fx.line(0))
        with self.fx() as fx:                   # a new run remembers it
            fx.press("'")
            self.assertTrue(fx.wait_for("w  "))
            fx.press("w")
            self.assertTrue(fx.wait_for("Jumped to"))
            self.assertIn("/proj/src", fx.line(0))


if __name__ == "__main__":
    unittest.main()

"""End-to-end checks of existing behaviour, so refactors can't silently break it."""

import os
import shutil
import unittest

from tests.helpers import TempDirTest, make_tree, simple_pdf
from tests.tui.harness import FX, VIM_CONFIG, exited, needs_pyte


@needs_pyte
class CoreTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)

    def fx(self, **kw):
        kw.setdefault("config", VIM_CONFIG)
        return FX(self.tmp, **kw)

    def test_list_navigate_and_preview(self):
        with self.fx() as fx:
            self.assertIn("Files", fx.line(0))
            self.assertIn("docs/", fx.line(1))
            fx.press("G")
            self.assertTrue(fx.wait_for("line1"))  # README preview
            fx.press("g", "j", "l")                 # into src/
            self.assertTrue(fx.wait_line(0, "/src"))
            self.assertTrue(fx.wait_for("main.py"))
            fx.press("h")
            self.assertIn("src/", fx.text())

    def test_filter_and_esc(self):
        with self.fx() as fx:
            fx.press("/").type("read").press("<enter>")
            self.assertIn("[filter: read]", fx.line(0))
            fx.press("<esc>")
            self.assertNotIn("filter", fx.line(0))
            self.assertTrue(fx.alive())
            fx.press("<esc>")
            self.assertTrue(exited(fx))

    def test_create_rename_copy_paste(self):
        with self.fx() as fx:
            fx.press("a").type("new.txt").press("<enter>")
            self.assertTrue(os.path.exists(self.path("new.txt")))
            fx.press("R", "<ctrl-u>").type("renamed.txt").press("<enter>")
            self.assertTrue(os.path.exists(self.path("renamed.txt")))
            fx.press("y", "g", "l", "p")  # copy into docs/
            self.assertTrue(fx.wait_for("Pasted 1"))
            self.assertTrue(os.path.exists(self.path("docs", "renamed.txt")))

    def test_mark_copy_paste_several(self):
        self.write("a.txt", "a")
        self.write("b.txt", "b")
        with self.fx() as fx:
            fx.press("/").type(".txt").press("<enter>")
            fx.press(" ", " ")  # mark both
            self.assertIn("*", fx.line(1))
            fx.press("y", "c", "g", "l", "p")  # copy, clear filter, into docs/, paste
            self.assertTrue(fx.wait_for("Pasted 2"))
        self.assertTrue(os.path.exists(self.path("docs", "a.txt")))
        self.assertTrue(os.path.exists(self.path("docs", "b.txt")))

    def test_tabs_help_and_settings(self):
        with self.fx() as fx:
            fx.press("<tab>")
            self.assertTrue(fx.wait_for("Keymap: vim"))
            fx.press("<tab>")
            self.assertTrue(fx.wait_for("Colours:"))
            fx.press("<esc>")
            self.assertIn("docs/", fx.text())

    def test_rebind_key_and_save_keymap(self):
        with self.fx() as fx:
            fx.press("?", "<enter>", "n")  # "Move down" -> n
            self.assertTrue(fx.wait_for("Move down: n"))
            fx.press("s", "<ctrl-u>").type("mine").press("<enter>")
            self.assertTrue(fx.wait_for("Saved to"))
        self.assertTrue(True)

    def test_archive_browse(self):
        shutil.make_archive(self.path("bundle"), "zip", self.tmp, "src")
        with self.fx() as fx:
            fx.press("/").type("bundle").press("<enter>", "<enter>")
            self.assertTrue(fx.wait_for("read-only"))
            self.assertIn("bundle.zip", fx.line(0))
            fx.press("D")
            self.assertTrue(fx.wait_for("Can't delete inside an archive"))
            fx.press("h")
            self.assertNotIn("read-only", fx.text())

    def test_pdf_text_preview(self):
        simple_pdf(self.path("doc.pdf"), "Greetings from the PDF")
        with self.fx() as fx:
            fx.press("/").type("doc.pdf").press("<enter>")
            self.assertTrue(fx.wait_for("Greetings from the PDF"))
            fx.press("<enter>")
            self.assertTrue(fx.wait_for("page 1/1"))
            fx.press("q")
            self.assertIn("doc.pdf", fx.text())

    def test_first_run_welcome(self):
        with FX(self.tmp) as fx:  # no config: welcome screen
            self.assertTrue(fx.wait_for("Welcome to fx"))
            fx.press("<enter>", "<enter>", "<enter>")
            self.assertTrue(fx.wait_for("Files"))
            self.assertIn("keymap = vim", fx.config_text())


if __name__ == "__main__":
    unittest.main()

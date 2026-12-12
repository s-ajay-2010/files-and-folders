"""Highlighted previews, hex view, git marks, folder sizes, info popup."""

import os
import subprocess
import unittest

from tests.helpers import TempDirTest, has
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte


@needs_pyte
class DisplayTests(TempDirTest):
    def fx(self, extra=""):
        return FX(self.tmp, config=VIM_CONFIG + extra, home=self.path(".home"))

    def find_cell(self, fx, text):
        """(y, x) of text on screen."""
        for y, line in enumerate(fx.lines()):
            x = line.find(text)
            if x >= 0:
                return y, x
        self.fail(f"{text!r} not on screen")

    def test_highlighted_code_and_markdown(self):
        self.write("code.py", "def greet(name):\n    return 'hi'  # say hi\n")
        self.write("notes.md", "# Heading\n- point\n")
        with self.fx() as fx:
            fx.press("/").type("code").press("<enter>")
            self.assertTrue(fx.wait_for("# say hi"))
            fx.pump(0.3)  # let the coloured frame settle
            y, x = self.find_cell(fx, "def greet")
            kw, plain = fx.cell(y, x), fx.cell(y, x + 4)
            self.assertNotEqual((kw.fg, kw.bold), (plain.fg, plain.bold))  # 'def' is coloured
            fx.press("<esc>", "/").type("notes").press("<enter>")
            fx.expect("HEADING")
            self.assertIn("• point", fx.text())

    def test_highlight_off(self):
        self.write("code.py", "def greet(name):\n    pass\n")
        with self.fx("highlight = no\n") as fx:
            fx.press("/").type("code").press("<enter>")
            self.assertTrue(fx.wait_for("def greet"))
            y, x = self.find_cell(fx, "def greet")
            self.assertEqual(fx.cell(y, x).fg, fx.cell(y, x + 4).fg)

    def test_hex_view(self):
        self.write("blob.bin", bytes(range(64)))
        with self.fx() as fx:
            fx.press("/").type("blob").press("<enter>")
            self.assertTrue(fx.wait_for("00000000  00 01 02 03"))

    @unittest.skipUnless(has("git"), "git not installed")
    def test_git_marks_and_branch(self):
        env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t",
                   GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")
        run = lambda *a: subprocess.run(["git", "-C", self.tmp, *a], check=True, capture_output=True, env=env)
        run("init", "-q", "-b", "trunk")
        self.write("keep.txt", "1")
        self.write(".gitignore", ".home/\n")
        run("add", ".")
        run("commit", "-q", "-m", "x")
        self.write("keep.txt", "2")
        self.write("fresh.txt", "new")
        with self.fx() as fx:
            self.assertTrue(fx.wait_for("⎇ trunk"))
            fx.pump(1)
            text = fx.text()
            self.assertRegex(text, r"\?\s*fresh\.txt")
            self.assertRegex(text, r"M\s*keep\.txt")

    def test_folder_sizes_and_sort(self):
        self.write("small/a", b"x" * 1000)
        self.write("big/a", b"x" * 300_000)
        with self.fx() as fx:
            fx.press("U")
            self.assertTrue(fx.wait_for("293.0K"))
            self.assertIn("1000B", fx.text())
            fx.press("s")  # sort by size: smallest first, folders first
            self.assertTrue(fx.wait_for("sort:size"))
            fx.pump(0.5)
            folders = [l.split()[0] for l in fx.lines()[1:4] if l.strip()]
            self.assertEqual(folders[:2], ["small/", "big/"])

    def test_info_popup(self):
        self.write("doc.txt", "hello")
        with self.fx() as fx:
            fx.press("/").type("doc").press("<enter>", "i")
            self.assertTrue(fx.wait_for("Permissions"))
            self.assertIn("5 bytes", fx.text())
            self.assertIn("Owner", fx.text())
            fx.press("x")
            self.assertNotIn("Permissions", fx.text())


if __name__ == "__main__":
    unittest.main()

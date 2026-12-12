"""Trash, undo, bulk rename, paste jobs and compress, end to end."""

import os
import stat
import unittest
import zipfile

from tests.helpers import TempDirTest
from tests.tui.harness import FX, VIM_CONFIG, needs_pyte


@needs_pyte
class FileOpsTests(TempDirTest):
    def setUp(self):
        super().setUp()
        os.mkdir(self.path("work"))
        for n in ("a.txt", "b.txt", "c.txt"):
            self.write(os.path.join("work", n), n)
        os.mkdir(self.path("work", "out"))

    def fx(self, **kw):
        return FX(self.path("work"), config=VIM_CONFIG, home=self.path("home"), **kw)

    def trash_files(self):
        d = self.path("home", "data", "Trash", "files")
        return sorted(os.listdir(d)) if os.path.isdir(d) else []

    def test_trash_and_undo(self):
        with self.fx() as fx:
            fx.press("/").type("a.txt").press("<enter>", "D")
            self.assertTrue(fx.wait_for("Moved 1 item(s) to trash"))
            self.assertFalse(os.path.exists(self.path("work", "a.txt")))
            self.assertEqual(self.trash_files(), ["a.txt"])
            fx.press("u")
            self.assertTrue(fx.wait_for("Undid: trash 1 item(s)"))
        self.assertTrue(os.path.exists(self.path("work", "a.txt")))
        self.assertEqual(self.trash_files(), [])

    def test_delete_forever_asks(self):
        with self.fx() as fx:
            fx.press("/").type("b.txt").press("<enter>", "X")
            self.assertTrue(fx.wait_for("can't be undone"))
            fx.type("y").press("<enter>")
            self.assertTrue(fx.wait_for("Deleted 1 item(s)"))
        self.assertFalse(os.path.exists(self.path("work", "b.txt")))
        self.assertEqual(self.trash_files(), [])

    def test_bulk_rename_swap_and_undo(self):
        editor = self.write("swap.sh", "#!/bin/sh\nprintf 'b.txt\\na.txt\\nC.TXT\\n' > \"$1\"\n", 0o755)
        with self.fx(env={"EDITOR": editor}) as fx:
            fx.press("/").type(".txt").press("<enter>", " ", " ", " ", "R")
            self.assertTrue(fx.wait_for("Renamed 3 item(s)"))
            self.assertEqual(open(self.path("work", "a.txt")).read(), "b.txt")
            self.assertTrue(os.path.exists(self.path("work", "C.TXT")))
            fx.press("u")
            self.assertTrue(fx.wait_for("Undid: rename 3 items"))
        self.assertEqual(open(self.path("work", "a.txt")).read(), "a.txt")
        self.assertTrue(os.path.exists(self.path("work", "c.txt")))

    def test_paste_job_and_undo(self):
        with self.fx() as fx:
            fx.press("/").type("c.txt").press("<enter>", "y", "c", "g", "l", "p")
            self.assertTrue(fx.wait_for("Pasted 1 item(s)"))
            self.assertTrue(os.path.exists(self.path("work", "out", "c.txt")))
            fx.press("u")
            self.assertTrue(fx.wait_for("Undid: paste 1 item(s)"))
        self.assertFalse(os.path.exists(self.path("work", "out", "c.txt")))

    def test_compress(self):
        with self.fx() as fx:
            fx.press("/").type(".txt").press("<enter>", " ", " ", "z", "<ctrl-u>").type("pack.zip")
            fx.press("<enter>")
            self.assertTrue(fx.wait_for("Created pack.zip"))
        with zipfile.ZipFile(self.path("work", "pack.zip")) as z:
            self.assertEqual(sorted(z.namelist()), ["a.txt", "b.txt"])


if __name__ == "__main__":
    unittest.main()

import os
import time
import unittest
from unittest import mock

from tests.helpers import TempDirTest, make_tree
from fx import search
from fx.bookmarks import Bookmarks


class ScoreTests(unittest.TestCase):
    def test_subsequence_and_ranking(self):
        self.assertIsNone(search.score("xyz", "src/main.py"))
        paths = ["docs/maintenance/notes.txt", "src/main.py", "src/util/helpers.py"]
        best = search.rank("main", paths)[0]
        self.assertEqual(best[0][1], "src/main.py")  # name match beats folder match
        self.assertEqual(search.rank("hlp", paths)[0][0][1], "src/util/helpers.py")

    def test_narrowing_matches_full_scan(self):
        paths = [f"dir{i}/file{i}.txt" for i in range(500)]
        _, first = search.rank("fil", paths)
        narrowed, _ = search.rank("file1", paths, first)
        full, _ = search.rank("file1", paths)
        self.assertEqual(narrowed, full)


class IndexGrepTests(TempDirTest):
    def setUp(self):
        super().setUp()
        make_tree(self.tmp)
        os.makedirs(self.path("node_modules", "pkg"))
        self.write("node_modules/pkg/skip.js", "hello guide")

    def test_index_skips_noise_and_hidden(self):
        idx = search.Index(self.tmp)
        deadline = time.time() + 5
        while not idx.done and time.time() < deadline:
            time.sleep(0.01)
        self.assertIn("src/util/helpers.py", idx.paths)
        self.assertIn("src/", idx.paths)
        self.assertFalse(any("node_modules" in p or ".hidden" in p for p in idx.paths))

    def check_grep(self):
        hits, how = search.grep(self.tmp, "guide")
        self.assertEqual([(h.path, h.line) for h in hits], [("docs/guide.txt", 1)])
        hits, _ = search.grep(self.tmp, "GUIDE")  # capitals: case-sensitive
        self.assertEqual(hits, [])
        return how

    @unittest.skipUnless(search.shutil.which("rg"), "ripgrep not installed")
    def test_grep_ripgrep(self):
        self.assertEqual(self.check_grep(), "ripgrep")

    def test_grep_builtin(self):
        with mock.patch.object(search.shutil, "which", return_value=None):
            self.assertEqual(self.check_grep(), "built-in")


class BookmarkTests(TempDirTest):
    def test_persist(self):
        p = self.path("state.json")
        b = Bookmarks(p)
        b.set("w", "/tmp/work")
        b.set("x", "/tmp/work")  # one key per folder
        for folder in ("/a", "/b", "/a"):
            b.visit(folder)
        again = Bookmarks(p)
        self.assertEqual(again.marks, {"x": "/tmp/work"})
        self.assertEqual(again.recent, ["/a", "/b"])
        self.assertEqual(again.remove_folder("/tmp/work"), ["x"])

    def test_corrupt_file_ignored(self):
        p = self.write("state.json", "{not json")
        self.assertEqual(Bookmarks(p).marks, {})


if __name__ == "__main__":
    unittest.main()
